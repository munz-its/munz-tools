// SPDX-License-Identifier: GPL-3.0-only
//! Verschlüsselter Tresor.
//!
//! Aufbau:
//! - Ein zufälliger Tresor-Schlüssel (256 Bit) verschlüsselt alle Daten mit AES-256-GCM.
//! - Der Tresor-Schlüssel liegt zweimal verpackt in der Datei:
//!   1. mit einem Schlüssel aus einer Windows-Hello-Signatur (TPM-gebunden, braucht Fingerabdruck/PIN)
//!      und seit 2.0.0 zusätzlich einem Zufallswert, den Windows DPAPI an die Anmeldung bindet (Slot v2)
//!   2. mit einem Schlüssel aus dem Wiederherstellungsschlüssel (Argon2id)
//!
//! Warum Slot v2: Die Hello-Signatur ist RSA und deterministisch. Mit einem Quantenrechner
//! ließe sie sich aus dem öffentlichen Hello-Schlüssel nachbauen. Der DPAPI-Wert hängt an
//! symmetrischen Schlüsseln der Windows-Anmeldung und bleibt dann trotzdem geheim.
//! Ein Tresor mit Slot v1 wird beim nächsten Entsperren per Hello auf v2 umgestellt.
//! - Im Speicher liegt der Tresor-Schlüssel nur, solange der Tresor entsperrt ist.

use std::fs;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use hkdf::Hkdf;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::error::{AppError, AppResult};

pub const VAULT_FILE: &str = "vault.json";
pub const VAULT_BACKUP: &str = "vault.bak.json";
// Interne Kennungen aus der Zeit vor der Umbenennung in Munz SSH. Sie bleiben, sonst
// ließen sich vorhandene Tresore nicht mehr öffnen. Sie sind nirgends sichtbar.
const FORMAT: &str = "mits-ssh-vault";
const VERSION: u32 = 1;

const AAD_DATA: &[u8] = b"mits-ssh/v1/data";
const AAD_HELLO: &[u8] = b"mits-ssh/v1/kek-hello";
const AAD_RECOVERY: &[u8] = b"mits-ssh/v1/kek-recovery";
const HKDF_INFO: &[u8] = b"mits-ssh/v1/hello-kek";
// Slot v2 (seit 2.0.0): Hello-Signatur plus DPAPI-Geheimnis
const AAD_HELLO_V2: &[u8] = b"munz-ssh/v2/kek-hello";
const HKDF_INFO_V2: &[u8] = b"munz-ssh/v2/hello-kek";

pub(crate) const ARGON_M: u32 = 64 * 1024; // 64 MiB
pub(crate) const ARGON_T: u32 = 3;
pub(crate) const ARGON_P: u32 = 1;

// ---------------------------------------------------------------------------
// Datenmodell (liegt verschlüsselt im Tresor)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AuthMethod {
    Password,
    Key,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: AuthMethod,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub key_id: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub tag_ids: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub notes: String,
    pub created_at: i64,
    #[serde(default)]
    pub last_used: Option<i64>,
    /// Startordner im SFTP-Tab (leer = Home)
    #[serde(default)]
    pub sftp_start_dir: String,
    /// In der Status-Übersicht zeigen
    #[serde(default)]
    pub status_enabled: bool,
    /// systemd-Dienste für die Status-Übersicht, z. B. nginx
    #[serde(default)]
    pub systemd_units: Vec<String>,
    #[serde(default)]
    pub tunnels: Vec<Tunnel>,
}

/// Port-Weiterleitung über einen Server.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Tunnel {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// local | socks
    pub kind: String,
    pub local_port: u16,
    /// Ziel aus Sicht des Servers (nur bei local)
    #[serde(default)]
    pub remote_host: String,
    #[serde(default)]
    pub remote_port: u16,
    /// Automatisch mit dem ersten Terminal des Servers starten
    #[serde(default)]
    pub auto: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Group {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub order: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SshKey {
    pub id: String,
    pub name: String,
    pub private_key: String,
    #[serde(default)]
    pub passphrase: Option<String>,
    pub public_key: String,
    pub fingerprint: String,
    pub algorithm: String,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct KnownHost {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
    pub public_key: String,
    pub added_at: i64,
}

/// Eintrag für den Verlauf "Zuletzt".
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Activity {
    pub ts: i64,
    /// terminal | sftp | upload | download | edit | hostkey
    pub kind: String,
    #[serde(default)]
    pub server_id: Option<String>,
    pub text: String,
}

/// Für welche Server ein Snippet gilt.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct SnippetScope {
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub group_ids: Vec<String>,
    #[serde(default)]
    pub server_ids: Vec<String>,
}

/// Gespeicherter Befehl mit Platzhaltern wie {{app}} oder {{app:standard}}.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub scope: SnippetScope,
    pub created_at: i64,
    #[serde(default)]
    pub last_used: Option<i64>,
    /// Zuletzt genutzte Werte der Platzhalter: Server-ID (oder "*") zu Name und Wert
    #[serde(default)]
    pub values: std::collections::HashMap<String, std::collections::HashMap<String, String>>,
}

/// Ordner-Sync zwischen einem lokalen Ordner und einem Ordner auf dem Server.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SyncDef {
    pub id: String,
    pub name: String,
    pub server_id: String,
    pub local_dir: String,
    pub remote_dir: String,
    /// "both" | "up" | "down"
    pub direction: String,
    /// Automatisch: lokal sofort, Server im Abstand `interval_secs`
    pub auto: bool,
    pub interval_secs: u32,
    #[serde(default)]
    pub excludes: Vec<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct VaultData {
    #[serde(default)]
    pub servers: Vec<Server>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub tags: Vec<Tag>,
    #[serde(default)]
    pub keys: Vec<SshKey>,
    #[serde(default)]
    pub known_hosts: Vec<KnownHost>,
    #[serde(default)]
    pub activity: Vec<Activity>,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    #[serde(default)]
    pub syncs: Vec<SyncDef>,
    /// Schlüsseltausch pro Server (Post-Quanten-Stand und gelesene Warnungen)
    #[serde(default)]
    pub kex_hosts: Vec<crate::pqc::KexHost>,
}

impl Drop for VaultData {
    fn drop(&mut self) {
        for s in &mut self.servers {
            if let Some(p) = s.password.as_mut() {
                p.zeroize();
            }
        }
        for sn in &mut self.snippets {
            for m in sn.values.values_mut() {
                for v in m.values_mut() {
                    v.zeroize();
                }
            }
        }
        for k in &mut self.keys {
            k.private_key.zeroize();
            if let Some(p) = k.passphrase.as_mut() {
                p.zeroize();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dateiformat
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Sealed {
    pub nonce: String,
    pub ct: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HelloSlot {
    pub credential: String,
    pub challenge: String,
    pub wrapped: Sealed,
    /// Slot v2: 32-Byte-Zufallswert, mit DPAPI (CurrentUser) geschützt, Base64.
    /// Fehlt bei Tresoren aus Versionen vor 2.0.0 (Slot v1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpapi: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RecoverySlot {
    pub salt: String,
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
    pub wrapped: Sealed,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VaultFile {
    pub format: String,
    pub version: u32,
    pub hello: HelloSlot,
    pub recovery: RecoverySlot,
    pub data: Sealed,
    pub updated_at: i64,
}

// ---------------------------------------------------------------------------
// Krypto-Hilfen
// ---------------------------------------------------------------------------

type Key32 = Zeroizing<[u8; 32]>;

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

pub(crate) fn seal(key: &[u8; 32], plaintext: &[u8], aad: &[u8]) -> Sealed {
    let cipher = Aes256Gcm::new_from_slice(key).expect("32-Byte-Schlüssel");
    let nonce = random_bytes::<12>();
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plaintext, aad })
        .expect("AES-GCM-Verschlüsselung");
    Sealed { nonce: B64.encode(nonce), ct: B64.encode(ct) }
}

pub(crate) fn open(key: &[u8; 32], s: &Sealed, aad: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let nonce = B64.decode(&s.nonce).ok()?;
    if nonce.len() != 12 {
        return None;
    }
    let ct = B64.decode(&s.ct).ok()?;
    cipher
        .decrypt(Nonce::from_slice(&nonce), Payload { msg: &ct, aad })
        .ok()
        .map(Zeroizing::new)
}

fn to_key32(v: &[u8]) -> Option<Key32> {
    if v.len() != 32 {
        return None;
    }
    let mut k = Zeroizing::new([0u8; 32]);
    k.copy_from_slice(v);
    Some(k)
}

/// Schlüssel aus der Windows-Hello-Signatur ableiten (Slot v1, nur noch zum Öffnen alter Tresore).
pub fn kek_from_signature(signature: &[u8], challenge: &[u8]) -> Key32 {
    let hk = Hkdf::<Sha256>::new(Some(challenge), signature);
    let mut out = Zeroizing::new([0u8; 32]);
    hk.expand(HKDF_INFO, out.as_mut()).expect("HKDF-Länge");
    out
}

/// Slot v2: Schlüssel aus Hello-Signatur und DPAPI-Geheimnis. Beide Teile sind nötig.
pub fn kek_from_signature_v2(signature: &[u8], secret: &[u8], challenge: &[u8]) -> Key32 {
    let mut ikm = Zeroizing::new(Vec::with_capacity(signature.len() + secret.len() + 8));
    // Längen voranstellen, damit die Grenze zwischen den Teilen eindeutig ist
    ikm.extend_from_slice(&(signature.len() as u32).to_be_bytes());
    ikm.extend_from_slice(signature);
    ikm.extend_from_slice(&(secret.len() as u32).to_be_bytes());
    ikm.extend_from_slice(secret);
    let hk = Hkdf::<Sha256>::new(Some(challenge), &ikm);
    let mut out = Zeroizing::new([0u8; 32]);
    hk.expand(HKDF_INFO_V2, out.as_mut()).expect("HKDF-Länge");
    out
}

/// Argon2-Werte aus Dateien nur in sinnvollen Grenzen annehmen (Befund N2, F-05).
/// Speicher 8 bis 256 MiB (das Vierfache des eigenen Werts), 1 bis 10 Durchläufe, 1 bis 8 Threads.
/// Die Werte stehen unverschlüsselt in der Datei und werden vor der Passwortprüfung benutzt.
/// Eine präparierte Datei darf deshalb keine Rechnung mit 1 GiB auslösen.
pub(crate) const ARGON_M_MAX: u32 = 4 * ARGON_M;

pub(crate) fn argon_params_ok(m: u32, t: u32, p: u32) -> bool {
    (8 * 1024..=ARGON_M_MAX).contains(&m) && (1..=10).contains(&t) && (1..=8).contains(&p)
}

/// Schlüssel aus dem Wiederherstellungsschlüssel ableiten (Argon2id).
fn kek_from_recovery(recovery: &str, salt: &[u8], m: u32, t: u32, p: u32) -> AppResult<Key32> {
    if !argon_params_ok(m, t, p) {
        return Err(AppError::Corrupt);
    }
    let normalized = Zeroizing::new(normalize_recovery_key(recovery));
    let params = argon2::Params::new(m, t, p, Some(32))
        .map_err(|e| AppError::Invalid(format!("Argon2-Parameter: {e}")))?;
    let a2 = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    a2.hash_password_into(normalized.as_bytes(), salt, out.as_mut())
        .map_err(|e| AppError::Invalid(format!("Argon2: {e}")))?;
    Ok(out)
}

/// Neuer Wiederherstellungsschlüssel: 160 Bit, Base32, 8 Blöcke à 4 Zeichen.
pub fn generate_recovery_key() -> String {
    let raw = Zeroizing::new(random_bytes::<20>());
    let enc = Zeroizing::new(data_encoding::BASE32_NOPAD.encode(raw.as_ref()));
    enc.as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect::<Vec<_>>()
        .join("-")
}

pub fn normalize_recovery_key(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

// ---------------------------------------------------------------------------
// Tresor
// ---------------------------------------------------------------------------

struct Unlocked {
    key: Key32,
    data: VaultData,
}

pub struct Vault {
    dir: PathBuf,
    file: Option<VaultFile>,
    unlocked: Option<Unlocked>,
}

impl Vault {
    pub fn load(dir: &Path) -> AppResult<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(VAULT_FILE);
        let parse = |p: &Path| -> Option<VaultFile> {
            let vf: VaultFile = serde_json::from_slice(&fs::read(p).ok()?).ok()?;
            (vf.format == FORMAT && vf.version == VERSION).then_some(vf)
        };
        let file = if path.exists() {
            match parse(&path) {
                Some(vf) => Some(vf),
                None => {
                    // vault.json ist beschädigt: Sicherung nehmen, die kaputte Datei bleibt daneben liegen
                    let bak = dir.join(VAULT_BACKUP);
                    let vf = parse(&bak).ok_or(AppError::Corrupt)?;
                    log::warn!("vault.json war beschädigt, die Sicherung wurde wiederhergestellt");
                    fs::copy(&path, dir.join("vault.corrupt.json"))?;
                    fs::copy(&bak, &path)?;
                    Some(vf)
                }
            }
        } else {
            None
        };
        Ok(Self { dir: dir.to_path_buf(), file, unlocked: None })
    }

    pub fn is_initialized(&self) -> bool {
        self.file.is_some()
    }

    pub fn is_unlocked(&self) -> bool {
        self.unlocked.is_some()
    }

    /// Daten für die Hello-Anfrage: (Credential-Name, Challenge).
    pub fn hello_params(&self) -> AppResult<(String, Vec<u8>)> {
        let f = self.file.as_ref().ok_or(AppError::NotInitialized)?;
        let ch = B64.decode(&f.hello.challenge).map_err(|_| AppError::Corrupt)?;
        Ok((f.hello.credential.clone(), ch))
    }

    /// Neue Challenge für Einrichtung oder Neu-Verknüpfung von Windows Hello.
    pub fn new_challenge() -> Vec<u8> {
        random_bytes::<32>().to_vec()
    }

    /// Tresor neu anlegen. Gibt den Wiederherstellungsschlüssel zurück (nur einmal sichtbar).
    pub fn create(&mut self, credential: &str, challenge: &[u8], signature: &[u8]) -> AppResult<String> {
        if self.file.is_some() {
            return Err(AppError::AlreadyInitialized);
        }
        let vault_key: Key32 = Zeroizing::new(random_bytes::<32>());
        let hello = Self::make_hello_slot(&vault_key, credential, challenge, signature)?;
        let recovery_key = generate_recovery_key();
        let recovery = Self::make_recovery_slot(&vault_key, &recovery_key)?;
        let data = VaultData::default();
        let sealed = Self::seal_data(&vault_key, &data)?;
        self.file = Some(VaultFile {
            format: FORMAT.into(),
            version: VERSION,
            hello,
            recovery,
            data: sealed,
            updated_at: now(),
        });
        self.unlocked = Some(Unlocked { key: vault_key, data });
        self.write_file()?;
        Ok(recovery_key)
    }

    pub fn unlock_with_signature(&mut self, signature: &[u8]) -> AppResult<()> {
        let f = self.file.as_ref().ok_or(AppError::NotInitialized)?;
        let challenge = B64.decode(&f.hello.challenge).map_err(|_| AppError::Corrupt)?;
        let wrong = || AppError::Hello(crate::i18n::tr("rust.vault.hello_anderer_schluessel"));
        let (raw, v1) = match &f.hello.dpapi {
            Some(blob) => {
                let blob = B64.decode(blob).map_err(|_| AppError::Corrupt)?;
                // Schlägt fehl, wenn die Windows-Anmeldung eine andere ist (z. B. Passwort zurückgesetzt)
                let secret = crate::dpapi::unprotect(&blob)
                    .map_err(|_| AppError::Hello(crate::i18n::tr("rust.vault.dpapi_fehlt")))?;
                let kek = kek_from_signature_v2(signature, &secret, &challenge);
                (open(&kek, &f.hello.wrapped, AAD_HELLO_V2).ok_or_else(wrong)?, false)
            }
            None => {
                let kek = kek_from_signature(signature, &challenge);
                (open(&kek, &f.hello.wrapped, AAD_HELLO).ok_or_else(wrong)?, true)
            }
        };
        let key = to_key32(&raw).ok_or(AppError::Corrupt)?;
        self.finish_unlock(key)?;
        if v1 {
            self.upgrade_hello_slot(&challenge, signature);
        }
        Ok(())
    }

    /// Slot v1 auf v2 umstellen. Klappt das nicht, bleibt v1 und der Tresor ist trotzdem offen.
    /// Nach erfolgreicher Umstellung wird die Sicherung gelöscht, sie enthält noch Slot v1.
    fn upgrade_hello_slot(&mut self, challenge: &[u8], signature: &[u8]) {
        let Some(u) = self.unlocked.as_ref() else { return };
        let Some(credential) = self.file.as_ref().map(|f| f.hello.credential.clone()) else { return };
        let slot = match Self::make_hello_slot(&u.key, &credential, challenge, signature) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("Windows-Hello-Zugang bleibt auf v1, DPAPI nicht verfügbar: {e}");
                return;
            }
        };
        // Neuen Slot vor dem Schreiben prüfen
        let ok = (|| {
            let blob = B64.decode(slot.dpapi.as_ref()?).ok()?;
            let secret = crate::dpapi::unprotect(&blob).ok()?;
            let kek = kek_from_signature_v2(signature, &secret, challenge);
            let raw = open(&kek, &slot.wrapped, AAD_HELLO_V2)?;
            (raw.as_slice() == u.key.as_ref()).then_some(())
        })()
        .is_some();
        if !ok {
            log::warn!("Windows-Hello-Zugang v2 ließ sich nicht prüfen, bleibt auf v1");
            return;
        }
        let Some(f) = self.file.as_mut() else { return };
        let old = std::mem::replace(&mut f.hello, slot);
        match self.write_file() {
            Ok(()) => {
                self.drop_backup();
                log::info!("Windows-Hello-Zugang auf v2 (mit DPAPI) umgestellt");
            }
            Err(e) => {
                if let Some(f) = self.file.as_mut() {
                    f.hello = old;
                }
                log::warn!("Windows-Hello-Zugang v2 konnte nicht gespeichert werden: {e}");
            }
        }
    }

    /// Version des Windows-Hello-Zugangs (1 oder 2).
    #[cfg(test)]
    pub fn hello_slot_version(&self) -> Option<u32> {
        self.file.as_ref().map(|f| if f.hello.dpapi.is_some() { 2 } else { 1 })
    }

    pub fn unlock_with_recovery(&mut self, recovery_key: &str) -> AppResult<()> {
        let f = self.file.as_ref().ok_or(AppError::NotInitialized)?;
        let r = &f.recovery;
        let salt = B64.decode(&r.salt).map_err(|_| AppError::Corrupt)?;
        let kek = kek_from_recovery(recovery_key, &salt, r.m_cost, r.t_cost, r.p_cost)?;
        let raw = open(&kek, &r.wrapped, AAD_RECOVERY).ok_or(AppError::WrongRecoveryKey)?;
        let key = to_key32(&raw).ok_or(AppError::Corrupt)?;
        self.finish_unlock(key)
    }

    fn finish_unlock(&mut self, key: Key32) -> AppResult<()> {
        let f = self.file.as_ref().ok_or(AppError::NotInitialized)?;
        let plain = open(&key, &f.data, AAD_DATA).ok_or(AppError::Corrupt)?;
        let data: VaultData = serde_json::from_slice(&plain).map_err(|_| AppError::Corrupt)?;
        self.unlocked = Some(Unlocked { key, data });
        Ok(())
    }

    pub fn lock(&mut self) {
        // Drop von Unlocked löscht Schlüssel und Geheimnisse aus dem Speicher.
        self.unlocked = None;
    }

    /// Windows Hello neu verknüpfen (z. B. nach Neuinstallation). Tresor muss entsperrt sein.
    pub fn rebind_hello(&mut self, credential: &str, challenge: &[u8], signature: &[u8]) -> AppResult<()> {
        let u = self.unlocked.as_ref().ok_or(AppError::Locked)?;
        let slot = Self::make_hello_slot(&u.key, credential, challenge, signature)?;
        let f = self.file.as_mut().ok_or(AppError::NotInitialized)?;
        f.hello = slot;
        self.write_file()?;
        self.drop_backup();
        Ok(())
    }

    /// Neuen Wiederherstellungsschlüssel erzeugen. Der alte wird ungültig.
    pub fn rotate_recovery(&mut self) -> AppResult<String> {
        let u = self.unlocked.as_ref().ok_or(AppError::Locked)?;
        let recovery_key = generate_recovery_key();
        let slot = Self::make_recovery_slot(&u.key, &recovery_key)?;
        let f = self.file.as_mut().ok_or(AppError::NotInitialized)?;
        f.recovery = slot;
        self.write_file()?;
        // Die Sicherung enthält noch die alte Verpackung. Sonst öffnete ein alter
        // Wiederherstellungsschlüssel weiterhin die Sicherungsdatei.
        self.drop_backup();
        Ok(recovery_key)
    }

    fn drop_backup(&self) {
        let _ = fs::remove_file(self.dir.join(VAULT_BACKUP));
    }

    pub fn data(&self) -> AppResult<&VaultData> {
        self.unlocked.as_ref().map(|u| &u.data).ok_or(AppError::Locked)
    }

    /// Daten ändern und sofort verschlüsselt speichern.
    pub fn update<R>(&mut self, f: impl FnOnce(&mut VaultData) -> AppResult<R>) -> AppResult<R> {
        let u = self.unlocked.as_mut().ok_or(AppError::Locked)?;
        let r = f(&mut u.data)?;
        let sealed = Self::seal_data(&u.key, &u.data)?;
        let file = self.file.as_mut().ok_or(AppError::NotInitialized)?;
        file.data = sealed;
        self.write_file()?;
        Ok(r)
    }

    /// Neuer Windows-Hello-Zugang, immer Slot v2 (Hello-Signatur plus DPAPI-Geheimnis).
    fn make_hello_slot(vault_key: &Key32, credential: &str, challenge: &[u8], signature: &[u8]) -> AppResult<HelloSlot> {
        let secret = Zeroizing::new(random_bytes::<32>());
        let blob = crate::dpapi::protect(secret.as_ref())?;
        let kek = kek_from_signature_v2(signature, secret.as_ref(), challenge);
        Ok(HelloSlot {
            credential: credential.to_string(),
            challenge: B64.encode(challenge),
            wrapped: seal(&kek, vault_key.as_ref(), AAD_HELLO_V2),
            dpapi: Some(B64.encode(blob)),
        })
    }

    fn make_recovery_slot(vault_key: &Key32, recovery_key: &str) -> AppResult<RecoverySlot> {
        let salt = random_bytes::<16>();
        let kek = kek_from_recovery(recovery_key, &salt, ARGON_M, ARGON_T, ARGON_P)?;
        Ok(RecoverySlot {
            salt: B64.encode(salt),
            m_cost: ARGON_M,
            t_cost: ARGON_T,
            p_cost: ARGON_P,
            wrapped: seal(&kek, vault_key.as_ref(), AAD_RECOVERY),
        })
    }

    fn seal_data(key: &Key32, data: &VaultData) -> AppResult<Sealed> {
        let plain = Zeroizing::new(serde_json::to_vec(data)?);
        Ok(seal(key, &plain, AAD_DATA))
    }

    /// Atomar schreiben: erst temporäre Datei, alte Version als Sicherung behalten, dann umbenennen.
    fn write_file(&mut self) -> AppResult<()> {
        let f = self.file.as_mut().ok_or(AppError::NotInitialized)?;
        f.updated_at = now();
        let json = serde_json::to_vec_pretty(f)?;
        let path = self.dir.join(VAULT_FILE);
        let tmp = self.dir.join(format!("{VAULT_FILE}.tmp"));
        {
            use std::io::Write;
            // F-22: Temp-Datei immer neu anlegen, Reste vorher entfernen. Liegt dort eine
            // Verknüpfung, entfernt remove_file nur die Verknüpfung, nie ihr Ziel.
            let _ = fs::remove_file(&tmp);
            let mut fh = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            fh.write_all(&json)?;
            fh.sync_all()?;
        }
        if path.exists() {
            let _ = fs::copy(&path, self.dir.join(VAULT_BACKUP));
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_sig(challenge: &[u8]) -> Vec<u8> {
        let mut v = challenge.to_vec();
        v.extend_from_slice(b"signature");
        v
    }

    #[test]
    fn create_lock_unlock_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path()).unwrap();
        let ch = Vault::new_challenge();
        let rk = v.create("test", &ch, &fake_sig(&ch)).unwrap();
        assert_eq!(rk.len(), 32 + 7);
        v.update(|d| {
            d.groups.push(Group { id: "g1".into(), name: "Intern".into(), order: 0 });
            Ok(())
        })
        .unwrap();
        v.lock();
        assert!(v.data().is_err());

        // Neu laden wie nach App-Neustart
        let mut v2 = Vault::load(dir.path()).unwrap();
        assert!(v2.is_initialized());
        assert!(v2.unlock_with_signature(b"falsch").is_err());
        v2.unlock_with_signature(&fake_sig(&ch)).unwrap();
        assert_eq!(v2.data().unwrap().groups[0].name, "Intern");
        v2.lock();

        // Wiederherstellungsschlüssel, auch klein geschrieben und ohne Bindestriche
        let messy = rk.to_lowercase().replace('-', " ");
        assert!(matches!(v2.unlock_with_recovery("AAAA-BBBB"), Err(AppError::WrongRecoveryKey)));
        v2.unlock_with_recovery(&messy).unwrap();
        assert_eq!(v2.data().unwrap().groups.len(), 1);

        // Hello neu verknüpfen
        let ch2 = Vault::new_challenge();
        v2.rebind_hello("test2", &ch2, &fake_sig(&ch2)).unwrap();
        v2.lock();
        assert!(v2.unlock_with_signature(&fake_sig(&ch)).is_err());
        v2.unlock_with_signature(&fake_sig(&ch2)).unwrap();

        // Neuer Wiederherstellungsschlüssel macht den alten ungültig
        let rk2 = v2.rotate_recovery().unwrap();
        v2.lock();
        assert!(v2.unlock_with_recovery(&rk).is_err());
        v2.unlock_with_recovery(&rk2).unwrap();
        assert!(!dir.path().join(VAULT_BACKUP).exists(), "alte Verpackung darf nicht in der Sicherung bleiben");
        v2.update(|_| Ok(())).unwrap();
        assert!(dir.path().join(VAULT_BACKUP).exists());
    }

    #[test]
    fn tampering_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path()).unwrap();
        let ch = Vault::new_challenge();
        v.create("test", &ch, &fake_sig(&ch)).unwrap();
        let path = dir.path().join(VAULT_FILE);
        let mut vf: VaultFile = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut ct = B64.decode(&vf.data.ct).unwrap();
        ct[0] ^= 1;
        vf.data.ct = B64.encode(ct);
        fs::write(&path, serde_json::to_vec(&vf).unwrap()).unwrap();
        let mut v2 = Vault::load(dir.path()).unwrap();
        assert!(matches!(v2.unlock_with_signature(&fake_sig(&ch)), Err(AppError::Corrupt)));
    }

    #[test]
    fn corrupt_vault_falls_back_to_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let mut v = Vault::load(&dir).unwrap();
        let ch = Vault::new_challenge();
        v.create("test", &ch, &fake_sig(&ch)).unwrap();
        let good = fs::read(dir.join(VAULT_FILE)).unwrap();
        fs::write(dir.join(VAULT_BACKUP), &good).unwrap();
        fs::write(dir.join(VAULT_FILE), b"{kaputt").unwrap();
        let v2 = Vault::load(&dir).unwrap();
        assert!(v2.is_initialized());
        assert_eq!(fs::read(dir.join(VAULT_FILE)).unwrap(), good);
        assert_eq!(fs::read(dir.join("vault.corrupt.json")).unwrap(), b"{kaputt");
    }

    // -----------------------------------------------------------------------
    // Windows-Hello-Zugang v2 (DPAPI)
    // -----------------------------------------------------------------------

    /// Legt einen Tresor an und baut den Hello-Zugang auf das alte Format v1 zurück,
    /// so wie ihn Munz SSH bis 1.1.0 geschrieben hat.
    fn make_v1_vault(dir: &Path, ch: &[u8]) -> String {
        let mut v = Vault::load(dir).unwrap();
        let rk = v.create("test", ch, &fake_sig(ch)).unwrap();
        v.update(|d| {
            d.groups.push(Group { id: "g1".into(), name: "Alt".into(), order: 0 });
            Ok(())
        })
        .unwrap();
        let key = v.unlocked.as_ref().unwrap().key.clone();
        let kek = kek_from_signature(&fake_sig(ch), ch);
        let f = v.file.as_mut().unwrap();
        f.hello = HelloSlot {
            credential: "test".into(),
            challenge: B64.encode(ch),
            wrapped: seal(&kek, key.as_ref(), AAD_HELLO),
            dpapi: None,
        };
        v.write_file().unwrap();
        rk
    }

    #[test]
    fn new_vault_uses_hello_v2() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path()).unwrap();
        let ch = Vault::new_challenge();
        v.create("test", &ch, &fake_sig(&ch)).unwrap();
        assert_eq!(v.hello_slot_version(), Some(2));
        let raw = fs::read_to_string(dir.path().join(VAULT_FILE)).unwrap();
        assert!(raw.contains("\"dpapi\""));
        // Die Signatur allein reicht nicht mehr: v1-Ableitung öffnet den Slot nicht
        let f = v.file.as_ref().unwrap();
        assert!(open(&kek_from_signature(&fake_sig(&ch), &ch), &f.hello.wrapped, AAD_HELLO).is_none());
        assert!(open(&kek_from_signature(&fake_sig(&ch), &ch), &f.hello.wrapped, AAD_HELLO_V2).is_none());
        v.lock();
        let mut v2 = Vault::load(dir.path()).unwrap();
        assert!(v2.unlock_with_signature(b"falsch").is_err());
        v2.unlock_with_signature(&fake_sig(&ch)).unwrap();
    }

    #[test]
    fn v1_vault_is_upgraded_on_hello_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let ch = Vault::new_challenge();
        make_v1_vault(dir.path(), &ch);
        assert!(dir.path().join(VAULT_BACKUP).exists());

        let mut v = Vault::load(dir.path()).unwrap();
        assert_eq!(v.hello_slot_version(), Some(1));
        v.unlock_with_signature(&fake_sig(&ch)).unwrap();
        assert_eq!(v.data().unwrap().groups[0].name, "Alt");
        assert_eq!(v.hello_slot_version(), Some(2));
        // Die Sicherung enthielt noch Slot v1 und ist weg
        assert!(!dir.path().join(VAULT_BACKUP).exists());
        v.lock();

        // Nach Neustart: v2 aus der Datei, Daten unverändert
        let mut v2 = Vault::load(dir.path()).unwrap();
        assert_eq!(v2.hello_slot_version(), Some(2));
        v2.unlock_with_signature(&fake_sig(&ch)).unwrap();
        assert_eq!(v2.data().unwrap().groups[0].name, "Alt");
    }

    #[test]
    fn v1_vault_recovery_unlock_keeps_working() {
        let dir = tempfile::tempdir().unwrap();
        let ch = Vault::new_challenge();
        let rk = make_v1_vault(dir.path(), &ch);
        let mut v = Vault::load(dir.path()).unwrap();
        v.unlock_with_recovery(&rk).unwrap();
        // Ohne Hello-Signatur lässt sich v2 nicht bauen, der Zugang bleibt v1
        assert_eq!(v.hello_slot_version(), Some(1));
    }

    #[test]
    fn broken_dpapi_blob_falls_back_to_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path()).unwrap();
        let ch = Vault::new_challenge();
        let rk = v.create("test", &ch, &fake_sig(&ch)).unwrap();
        // Wie nach einem zurückgesetzten Windows-Passwort: DPAPI kann den Wert nicht mehr öffnen
        v.file.as_mut().unwrap().hello.dpapi = Some(B64.encode(b"nicht mehr lesbar"));
        v.write_file().unwrap();
        v.lock();
        let mut v2 = Vault::load(dir.path()).unwrap();
        let err = v2.unlock_with_signature(&fake_sig(&ch)).unwrap_err().to_string();
        assert!(err.contains("Wiederherstellungsschlüssel") || err.contains("recovery"), "{err}");
        v2.unlock_with_recovery(&rk).unwrap();
        // Neu verknüpfen baut wieder einen gültigen v2-Zugang
        let ch2 = Vault::new_challenge();
        v2.rebind_hello("test", &ch2, &fake_sig(&ch2)).unwrap();
        assert_eq!(v2.hello_slot_version(), Some(2));
        v2.lock();
        let mut v3 = Vault::load(dir.path()).unwrap();
        v3.unlock_with_signature(&fake_sig(&ch2)).unwrap();
    }

    #[test]
    fn v2_file_still_parses_for_older_reader() {
        // Ältere Versionen kennen das Feld dpapi nicht. serde ignoriert unbekannte Felder,
        // die Datei bleibt lesbar und der Wiederherstellungsschlüssel öffnet sie weiter.
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct OldHelloSlot {
            credential: String,
            challenge: String,
            wrapped: Sealed,
        }
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::load(dir.path()).unwrap();
        let ch = Vault::new_challenge();
        v.create("test", &ch, &fake_sig(&ch)).unwrap();
        let raw = fs::read(dir.path().join(VAULT_FILE)).unwrap();
        let val: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        let _: OldHelloSlot = serde_json::from_value(val["hello"].clone()).unwrap();
        assert_eq!(val["version"], 1);
    }
}

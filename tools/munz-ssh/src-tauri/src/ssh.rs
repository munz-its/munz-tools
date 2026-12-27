// SPDX-License-Identifier: GPL-3.0-only
//! SSH-Kern mit russh: Verbindung, Host-Key-Prüfung, Login, Terminal.
//!
//! Der Kern kennt Tauri nicht. Alles, was nach außen geht (Status, Ausgabe,
//! Host-Key-Rückfrage, Speichern), läuft über das Trait `SessionHost`.
//! So lässt sich der Kern gegen einen echten OpenSSH-Server testen.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::ssh_key::{Algorithm, EcdsaCurve, HashAlg, PublicKey};
use russh::keys::{decode_secret_key, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{ChannelMsg, Disconnect};
use serde::Serialize;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::vault::KnownHost;

/// Host-Key-Algorithmen ohne ssh-rsa mit SHA-1 (Befund N3, wie OpenSSH seit 8.8).
const HOST_KEY_ALGOS: &[Algorithm] = &[
    Algorithm::Ed25519,
    Algorithm::Ecdsa { curve: EcdsaCurve::NistP256 },
    Algorithm::Ecdsa { curve: EcdsaCurve::NistP384 },
    Algorithm::Ecdsa { curve: EcdsaCurve::NistP521 },
    Algorithm::Rsa { hash: Some(HashAlg::Sha512) },
    Algorithm::Rsa { hash: Some(HashAlg::Sha256) },
];

/// Schlüsseltausch in fester Reihenfolge, unabhängig von den Vorgaben der Bibliothek.
/// Zuerst die hybriden Post-Quanten-Verfahren. Sie verbinden ein PQC-Verfahren mit einem
/// klassischen, sind also nie schwächer als der klassische Teil allein.
/// sntrup761 deckt Server mit OpenSSH 9.0 bis 9.8 ab, die noch kein ML-KEM können.
/// Danach klassisch wie bis 1.1.0 (X25519 und Diffie-Hellman mit SHA-2), damit ältere Router
/// und NAS erreichbar bleiben. Gegen Quantenrechner hilft keins davon, dafür gibt es die Warnung.
pub const KEX_ALGOS: &[russh::kex::Name] = &[
    russh::kex::MLKEM768X25519_SHA256,
    russh::kex::SNTRUP761X25519_SHA512,
    russh::kex::SNTRUP761X25519_SHA512_OPENSSH,
    russh::kex::MLKEM768NISTP256_SHA256,
    russh::kex::MLKEM1024NISTP384_SHA384,
    russh::kex::CURVE25519,
    russh::kex::CURVE25519_PRE_RFC_8731,
    russh::kex::DH_GEX_SHA256,
    russh::kex::DH_G18_SHA512,
    russh::kex::DH_G17_SHA512,
    russh::kex::DH_G16_SHA512,
    russh::kex::DH_G15_SHA512,
    russh::kex::DH_G14_SHA256,
    russh::kex::EXTENSION_SUPPORT_AS_CLIENT,
    russh::kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
];

/// Verschlüsselung: AES-GCM zuerst. Es läuft auf praktisch jedem PC mit AES-Befehlen des
/// Prozessors (AES-NI) deutlich schneller als ChaCha20 und ist ebenso sicher (AEAD).
/// ChaCha20-Poly1305 für Server ohne GCM, AES-CTR nur als letzte Wahl.
const CIPHER_ALGOS: &[russh::cipher::Name] = &[
    russh::cipher::AES_256_GCM,
    russh::cipher::AES_128_GCM,
    russh::cipher::CHACHA20_POLY1305,
    russh::cipher::AES_256_CTR,
    russh::cipher::AES_192_CTR,
    russh::cipher::AES_128_CTR,
];

/// Hybride Post-Quanten-Verfahren aus `KEX_ALGOS`.
const PQC_KEX: &[russh::kex::Name] = &[
    russh::kex::MLKEM768X25519_SHA256,
    russh::kex::SNTRUP761X25519_SHA512,
    russh::kex::SNTRUP761X25519_SHA512_OPENSSH,
    russh::kex::MLKEM768NISTP256_SHA256,
    russh::kex::MLKEM1024NISTP384_SHA384,
];

/// `true`, wenn der Schlüsseltausch einen Post-Quanten-Anteil hat.
pub fn is_pqc_kex(name: &str) -> bool {
    PQC_KEX.iter().any(|n| n.as_ref() == name)
}

/// Was beim Schlüsseltausch ausgehandelt wurde. Nur Namen, keine Geheimnisse.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct KexInfo {
    pub kex: String,
    pub cipher: String,
    pub host_key: String,
    pub pqc: bool,
}

impl KexInfo {
    fn from_names(n: &russh::Names) -> Self {
        let kex = n.kex.as_ref().to_string();
        Self {
            pqc: is_pqc_kex(&kex),
            kex,
            cipher: n.client_cipher.as_ref().to_string(),
            host_key: n.key.to_string(),
        }
    }
}

pub enum SessionCmd {
    Data(Vec<u8>),
    Resize(u32, u32),
    Close,
}

#[derive(Clone)]
pub enum Auth {
    Password(Zeroizing<String>),
    Key { pem: Zeroizing<String>, passphrase: Option<Zeroizing<String>> },
}

/// Ziel einer Verbindung inklusive Zugangsdaten.
#[derive(Clone)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: Auth,
}

pub struct ConnectParams {
    pub target: Target,
    pub cols: u32,
    pub rows: u32,
}

#[derive(Serialize, Clone, Debug)]
pub struct HostKeyQuestion {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
    /// "new" oder "changed"
    pub kind: &'static str,
    pub old_fingerprint: Option<String>,
}

pub trait SessionHost: Send + Sync + 'static {
    /// connecting | hostkey | authenticating | connected
    fn status(&self, state: &'static str);
    /// Terminal-Ausgabe. `false` heißt: niemand hört mehr zu.
    fn output(&self, bytes: Vec<u8>) -> bool;
    /// Bekannter Host-Key. `Err` heißt: Tresor gesperrt.
    fn known_host(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()>;
    /// Nutzer fragen. `true` = Schlüssel vertrauen.
    fn confirm_host_key(&self, q: HostKeyQuestion) -> impl Future<Output = bool> + Send;
    /// `expected`: Fingerabdruck vor der Rückfrage (None = kein Eintrag). Ist der Eintrag
    /// inzwischen ein anderer, wird nicht gespeichert (F-06).
    fn save_known_host(&self, kh: KnownHost, expected: Option<&str>) -> bool;
    /// Login war erfolgreich.
    fn authenticated(&self);
    /// Fingerprint, den der Server gerade vorgezeigt hat.
    fn presented_key(&self, _fingerprint: &str) {}
    /// Schlüsseltausch ist fertig (auch bei jedem späteren Neuverhandeln).
    fn kex_negotiated(&self, _host: &str, _port: u16, _info: &KexInfo) {}
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

// ---------------------------------------------------------------------------
// Host-Key-Prüfung
// ---------------------------------------------------------------------------

pub struct Client<H: SessionHost> {
    host: Arc<H>,
    hostname: String,
    port: u16,
    /// Läuft gerade die Host-Key-Rückfrage? Diese Zeit zählt nicht zum Zeitlimit (F-07).
    asking: Arc<AtomicBool>,
}

/// Zeitlimit für den SSH-Handshake ohne die Zeit, in der der Nutzer den Host-Key prüft (F-07).
const HANDSHAKE_SECS: u32 = 30;
/// Zeitlimit für die Anmeldung. Sie läuft ohne Rückfragen an den Nutzer.
const AUTH_SECS: u64 = 60;

impl<H: SessionHost> client::Handler for Client<H> {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        // Bei Host-Zertifikaten wird der Schlüssel des Zertifikats gepinnt.
        let key: PublicKey = key.public_key();
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let algorithm = key.algorithm().to_string();
        self.host.presented_key(&fingerprint);

        let existing = match self.host.known_host(&self.hostname, self.port) {
            Ok(e) => e,
            Err(()) => return Ok(false),
        };
        let expected = existing.as_ref().map(|k| k.fingerprint.clone());
        let (kind, old) = match existing {
            Some(k) if k.fingerprint == fingerprint => return Ok(true),
            Some(k) => ("changed", Some(k.fingerprint)),
            None => ("new", None),
        };

        self.host.status("hostkey");
        self.asking.store(true, Ordering::SeqCst);
        let accept = self
            .host
            .confirm_host_key(HostKeyQuestion {
                host: self.hostname.clone(),
                port: self.port,
                algorithm: algorithm.clone(),
                fingerprint: fingerprint.clone(),
                kind,
                old_fingerprint: old,
            })
            .await;
        self.asking.store(false, Ordering::SeqCst);
        if !accept {
            return Ok(false);
        }
        Ok(self.host.save_known_host(
            KnownHost {
                host: self.hostname.clone(),
                port: self.port,
                algorithm,
                fingerprint,
                public_key: key.to_openssh().unwrap_or_default(),
                added_at: now_secs(),
            },
            expected.as_deref(),
        ))
    }

    async fn kex_done(
        &mut self,
        _shared_secret: Option<&[u8]>,
        names: &russh::Names,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        self.host.kex_negotiated(&self.hostname, self.port, &KexInfo::from_names(names));
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Sitzung
// ---------------------------------------------------------------------------

pub fn ssh_err(e: russh::Error) -> String {
    match e {
        russh::Error::UnknownKey => crate::i18n::tr("rust.ssh.host_schluessel_abgelehnt_verbindung_abg"),
        russh::Error::ConnectionTimeout | russh::Error::KeepaliveTimeout => {
            crate::i18n::tr("rust.ssh.zeitueberschreitung_der_server_antwortet")
        }
        russh::Error::Disconnect => crate::i18n::tr("rust.ssh.der_server_hat_die_verbindung"),
        russh::Error::IO(e) => crate::i18n::trf("rust.ssh.netzwerkfehler", &[("err", e.to_string())]),
        other => other.to_string(),
    }
}

/// Wartet auf `fut`, bricht aber nach `secs` Sekunden ab. Sekunden, in denen `paused` gesetzt
/// ist (Nutzer prüft den Host-Key), zählen nicht mit.
async fn with_idle_limit<T>(
    fut: impl std::future::Future<Output = T>,
    paused: &AtomicBool,
    secs: u32,
    err: impl FnOnce() -> String,
) -> Result<T, String> {
    tokio::pin!(fut);
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.tick().await;
    let mut waited = 0u32;
    loop {
        tokio::select! {
            r = &mut fut => return Ok(r),
            _ = tick.tick() => {
                if !paused.load(Ordering::SeqCst) {
                    waited += 1;
                    if waited >= secs {
                        return Err(err());
                    }
                }
            }
        }
    }
}

/// TCP-Verbindung, Handshake mit Host-Key-Prüfung und Login.
pub async fn connect<H: SessionHost>(host: Arc<H>, t: &Target) -> Result<Handle<Client<H>>, String> {
    let stream = tokio::time::timeout(
        Duration::from_secs(15),
        TcpStream::connect((t.host.as_str(), t.port)),
    )
    .await
    .map_err(|_| crate::i18n::trf("rust.ssh.keine_antwort_von_nach_15", &[("v1", t.host.to_string()), ("v2", t.port.to_string())]))?
    .map_err(|e| crate::i18n::trf("rust.ssh.verbindung_zu_fehlgeschlagen", &[("v1", t.host.to_string()), ("v2", t.port.to_string()), ("e", e.to_string())]))?;
    let _ = stream.set_nodelay(true);

    let config = Arc::new(client::Config {
        inactivity_timeout: None,
        keepalive_interval: Some(Duration::from_secs(15)),
        keepalive_max: 3,
        // Größeres Fenster für schnelle Dateiübertragungen
        window_size: 8 * 1024 * 1024,
        preferred: russh::Preferred {
            kex: std::borrow::Cow::Borrowed(KEX_ALGOS),
            key: std::borrow::Cow::Borrowed(HOST_KEY_ALGOS),
            cipher: std::borrow::Cow::Borrowed(CIPHER_ALGOS),
            ..Default::default()
        },
        ..Default::default()
    });
    let asking = Arc::new(AtomicBool::new(false));
    let handler = Client { host: host.clone(), hostname: t.host.clone(), port: t.port, asking: asking.clone() };
    let mut handle =
        with_idle_limit(client::connect_stream(config, stream, handler), &asking, HANDSHAKE_SECS, || {
            crate::i18n::trf("rust.ssh.handshake_zeitueberschreitung", &[("v1", t.host.to_string()), ("v2", t.port.to_string())])
        })
        .await?
        .map_err(ssh_err)?;

    host.status("authenticating");
    tokio::time::timeout(Duration::from_secs(AUTH_SECS), authenticate(&mut handle, &t.username, &t.auth))
        .await
        .map_err(|_| crate::i18n::trf("rust.ssh.handshake_zeitueberschreitung", &[("v1", t.host.to_string()), ("v2", t.port.to_string())]))??;
    host.authenticated();
    Ok(handle)
}

/// Baut die Verbindung auf und betreibt das Terminal bis zum Ende.
/// Ok = normales Ende mit Text, Err = Fehlertext.
pub async fn run<H: SessionHost>(
    host: Arc<H>,
    p: ConnectParams,
    mut rx: mpsc::UnboundedReceiver<SessionCmd>,
) -> Result<String, String> {
    host.status("connecting");
    let handle = connect(host.clone(), &p.target).await?;
    drop(p.target);

    let mut channel = handle.channel_open_session().await.map_err(ssh_err)?;
    channel
        .request_pty(false, "xterm-256color", p.cols, p.rows, 0, 0, &[])
        .await
        .map_err(ssh_err)?;
    channel.request_shell(false).await.map_err(ssh_err)?;
    host.status("connected");

    let mut exit_code: Option<u32> = None;
    let reason = loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(SessionCmd::Data(bytes)) => {
                    if let Err(e) = channel.data(&bytes[..]).await {
                        break Err(ssh_err(e));
                    }
                }
                Some(SessionCmd::Resize(c, r)) => {
                    let _ = channel.window_change(c, r, 0, 0).await;
                }
                Some(SessionCmd::Close) | None => {
                    let _ = channel.eof().await;
                    break Ok(crate::i18n::tr("rust.ssh.sitzung_geschlossen"));
                }
            },
            msg = channel.wait() => match msg {
                Some(ChannelMsg::Data { data }) => {
                    if !host.output(data.to_vec()) {
                        break Ok(crate::i18n::tr("rust.ssh.fenster_geschlossen"));
                    }
                }
                Some(ChannelMsg::ExtendedData { data, .. }) => {
                    host.output(data.to_vec());
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => {
                    exit_code = Some(exit_status);
                }
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) => {
                    break Ok(match exit_code {
                        Some(0) | None => crate::i18n::tr("rust.ssh.sitzung_beendet"),
                        Some(c) => crate::i18n::trf("rust.ssh.sitzung_beendet_exit_code", &[("c", c.to_string())]),
                    });
                }
                None => {
                    break if exit_code.is_some() {
                        Ok(crate::i18n::tr("rust.ssh.sitzung_beendet"))
                    } else {
                        Err(crate::i18n::tr("rust.ssh.verbindung_getrennt"))
                    };
                }
                _ => {}
            },
        }
    };

    let _ = handle.disconnect(Disconnect::ByApplication, "", "de").await;
    reason
}

async fn authenticate<H: SessionHost>(
    handle: &mut Handle<Client<H>>,
    user: &str,
    auth: &Auth,
) -> Result<(), String> {
    match auth {
        Auth::Password(pw) => {
            let r = handle
                .authenticate_password(user, pw.as_str())
                .await
                .map_err(ssh_err)?;
            if matches!(r, AuthResult::Success) {
                return Ok(());
            }
            // Manche Server erlauben Passwörter nur über "keyboard-interactive".
            let mut resp = handle
                .authenticate_keyboard_interactive_start(user, None::<String>)
                .await
                .map_err(ssh_err)?;
            for _ in 0..4 {
                match resp {
                    KeyboardInteractiveAuthResponse::Success => return Ok(()),
                    KeyboardInteractiveAuthResponse::Failure { .. } => break,
                    KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                        let answers = prompts
                            .iter()
                            .map(|pr| if pr.echo { String::new() } else { pw.to_string() })
                            .collect();
                        resp = handle
                            .authenticate_keyboard_interactive_respond(answers)
                            .await
                            .map_err(ssh_err)?;
                    }
                }
            }
            Err(crate::i18n::tr("rust.ssh.anmeldung_fehlgeschlagen_benutzername_od"))
        }
        Auth::Key { pem, passphrase } => {
            let key = decode_secret_key(pem.as_str(), passphrase.as_ref().map(|s| s.as_str()))
                .map_err(|e| crate::i18n::trf("rust.ssh.key_kann_nicht_gelesen_werden", &[("e", e.to_string())]))?;
            let hash = handle
                .best_supported_rsa_hash()
                .await
                .map_err(ssh_err)?
                .flatten();
            let r = handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
                .await
                .map_err(ssh_err)?;
            if matches!(r, AuthResult::Success) {
                Ok(())
            } else {
                Err(crate::i18n::tr("rust.ssh.anmeldung_fehlgeschlagen_der_server_akze"))
            }
        }
    }
}

/// Repariert eingefügte Keys: CRLF, fehlende oder zusätzliche Zeilenumbrüche, Leerzeichen.
pub fn normalize_pem(input: &str) -> String {
    let t = input.trim().replace("\r\n", "\n").replace('\r', "\n");
    let Some(b) = t.find("-----BEGIN ") else { return t + "\n" };
    let Some(h_rel) = t[b + 11..].find("-----") else { return t + "\n" };
    let header_end = b + 11 + h_rel + 5;
    let Some(f_rel) = t[header_end..].find("-----END ") else { return t + "\n" };
    let footer_start = header_end + f_rel;
    let Some(fe_rel) = t[footer_start + 9..].find("-----") else { return t + "\n" };
    let footer_end = footer_start + 9 + fe_rel + 5;
    let header = &t[b..header_end];
    let footer = &t[footer_start..footer_end];
    let body = &t[header_end..footer_start];
    if body.contains(':') {
        // Altes PEM mit Kopfzeilen (z. B. Proc-Type): nur Ränder säubern
        return format!("{header}\n{}\n{footer}\n", body.trim());
    }
    let clean: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let width = if header.contains("OPENSSH") { 70 } else { 64 };
    let lines: Vec<&str> = clean
        .as_bytes()
        .chunks(width)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect();
    format!("{header}\n{}\n{footer}\n", lines.join("\n"))
}

fn key_meta(public: &PublicKey) -> Result<(String, String, String), String> {
    let openssh = public.to_openssh().map_err(|e| e.to_string())?;
    let fp = public.fingerprint(HashAlg::Sha256).to_string();
    let algo = public.algorithm().to_string();
    Ok((openssh, fp, algo))
}

/// Key prüfen und Metadaten auslesen: (Public Key im OpenSSH-Format, Fingerprint, Algorithmus).
pub fn inspect_key(pem: &str, passphrase: Option<&str>) -> Result<(String, String, String), String> {
    let passphrase = passphrase.filter(|p| !p.is_empty());
    if let Ok(k) = russh::keys::ssh_key::PrivateKey::from_openssh(pem) {
        if k.is_encrypted() {
            let p = passphrase.ok_or_else(|| {
                crate::i18n::tr("rust.ssh.der_key_ist_mit_einer")
            })?;
            let dk = k.decrypt(p).map_err(|_| crate::i18n::tr("rust.ssh.die_passphrase_ist_falsch"))?;
            return key_meta(dk.public_key());
        }
        return key_meta(k.public_key());
    }
    // Andere Formate (PEM, PKCS#8)
    let key = decode_secret_key(pem, passphrase).map_err(|e| crate::i18n::trf("rust.ssh.kein_gueltiger_openssh_key", &[("e", e.to_string())]))?;
    key_meta(key.public_key())
}

#[cfg(test)]
pub(crate) mod tests {
    //! Live-Tests gegen einen lokalen OpenSSH-Server.
    //! Laufen nur, wenn MUNZ_TEST_SSH_PORT gesetzt ist.
    use super::*;

    /// F-07: Ein Server, der nach TCP nicht mehr antwortet, hält den Aufbau nicht endlos fest.
    #[tokio::test]
    async fn idle_limit_cuts_silent_handshake() {
        let flag = AtomicBool::new(false);
        let t0 = std::time::Instant::now();
        let r = with_idle_limit(std::future::pending::<()>(), &flag, 1, || "zu lange".into()).await;
        assert_eq!(r, Err("zu lange".to_string()));
        assert!(t0.elapsed() < Duration::from_secs(4));
    }

    /// Die Zeit der Host-Key-Rückfrage zählt nicht mit.
    #[tokio::test]
    async fn idle_limit_pauses_while_asking() {
        let flag = AtomicBool::new(true);
        let r = tokio::time::timeout(
            Duration::from_millis(2500),
            with_idle_limit(std::future::pending::<()>(), &flag, 1, || "zu lange".into()),
        )
        .await;
        assert!(r.is_err(), "darf während der Rückfrage nicht abbrechen");
        let r = with_idle_limit(async { 7 }, &flag, 1, String::new).await;
        assert_eq!(r, Ok(7));
    }
    use std::sync::Mutex;

    pub(crate) struct TestHost {
        accept: bool,
        known: Mutex<Vec<KnownHost>>,
        asked: Mutex<Vec<HostKeyQuestion>>,
        out: Mutex<Vec<u8>>,
        statuses: Mutex<Vec<&'static str>>,
        pub(crate) kex: Mutex<Vec<KexInfo>>,
    }

    impl TestHost {
        pub(crate) fn new(accept: bool, known: Vec<KnownHost>) -> Arc<Self> {
            Arc::new(Self {
                accept,
                known: Mutex::new(known),
                asked: Mutex::new(vec![]),
                out: Mutex::new(vec![]),
                statuses: Mutex::new(vec![]),
                kex: Mutex::new(vec![]),
            })
        }
        fn output_text(&self) -> String {
            String::from_utf8_lossy(&self.out.lock().unwrap()).to_string()
        }
    }

    impl SessionHost for TestHost {
        fn status(&self, s: &'static str) {
            self.statuses.lock().unwrap().push(s);
        }
        fn output(&self, b: Vec<u8>) -> bool {
            self.out.lock().unwrap().extend_from_slice(&b);
            true
        }
        fn known_host(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
            Ok(self.known.lock().unwrap().iter().find(|k| k.host == host && k.port == port).cloned())
        }
        async fn confirm_host_key(&self, q: HostKeyQuestion) -> bool {
            self.asked.lock().unwrap().push(q);
            self.accept
        }
        fn save_known_host(&self, kh: KnownHost, expected: Option<&str>) -> bool {
            crate::session::replace_known(&mut self.known.lock().unwrap(), kh, expected)
        }
        fn authenticated(&self) {}
        fn kex_negotiated(&self, _host: &str, _port: u16, info: &KexInfo) {
            self.kex.lock().unwrap().push(info.clone());
        }
    }

    pub(crate) fn port() -> Option<u16> {
        std::env::var("MUNZ_TEST_SSH_PORT").ok().and_then(|p| p.parse().ok())
    }
    pub(crate) fn dir() -> String {
        std::env::var("MUNZ_TEST_SSH_DIR").unwrap_or_else(|_| "/tmp/sshtest".into())
    }
    fn params(auth: Auth) -> ConnectParams {
        ConnectParams {
            target: Target { host: "127.0.0.1".into(), port: port().unwrap(), username: "tester".into(), auth },
            cols: 100,
            rows: 30,
        }
    }
    pub(crate) fn pw(p: &str) -> Auth {
        Auth::Password(Zeroizing::new(p.into()))
    }

    async fn wait_for(h: &TestHost, needle: &str) -> bool {
        for _ in 0..100 {
            if h.output_text().contains(needle) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    /// Verbindet, führt einen Befehl aus, beendet die Shell mit exit.
    async fn roundtrip(h: Arc<TestHost>, auth: Auth) -> Result<String, String> {
        let (tx, rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(h.clone(), params(auth), rx));
        // Warten bis verbunden oder fertig
        for _ in 0..200 {
            if h.statuses.lock().unwrap().contains(&"connected") || task.is_finished() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        if h.statuses.lock().unwrap().contains(&"connected") {
            tx.send(SessionCmd::Resize(120, 40)).unwrap();
            tx.send(SessionCmd::Data(b"stty size; echo ergebnis-$((40+2))\n".to_vec())).unwrap();
            assert!(wait_for(&h, "ergebnis-42").await, "Ausgabe fehlt: {}", h.output_text());
            assert!(h.output_text().contains("40 120"), "Resize fehlt: {}", h.output_text());
            tx.send(SessionCmd::Data(b"exit 0\n".to_vec())).unwrap();
        }
        tokio::time::timeout(Duration::from_secs(10), task).await.expect("Zeitüberschreitung").unwrap()
    }

    #[tokio::test]
    async fn live_password_hostkey_flow() {
        if port().is_none() {
            eprintln!("übersprungen: MUNZ_TEST_SSH_PORT fehlt");
            return;
        }
        // 1. Unbekannter Host: Rückfrage, akzeptieren, speichern, Login per Passwort
        let h = TestHost::new(true, vec![]);
        let r = roundtrip(h.clone(), pw("Geheim-123!")).await;
        assert_eq!(r, Ok("Sitzung beendet.".to_string()));
        let asked = h.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].kind, "new");
        assert!(asked[0].fingerprint.starts_with("SHA256:"));
        let known = h.known.lock().unwrap().clone();
        assert_eq!(known.len(), 1);
        assert_eq!(
            h.statuses.lock().unwrap().clone(),
            vec!["connecting", "hostkey", "authenticating", "connected"]
        );

        // 2. Bekannter Host: keine Rückfrage
        let h2 = TestHost::new(false, known.clone());
        assert!(roundtrip(h2.clone(), pw("Geheim-123!")).await.is_ok());
        assert!(h2.asked.lock().unwrap().is_empty());

        // 3. Geänderter Host-Key: Warnung, ablehnen, Abbruch
        let mut fake = known[0].clone();
        fake.fingerprint = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into();
        let h3 = TestHost::new(false, vec![fake]);
        let r3 = roundtrip(h3.clone(), pw("Geheim-123!")).await;
        assert!(r3.unwrap_err().contains("abgelehnt"));
        let asked3 = h3.asked.lock().unwrap().clone();
        assert_eq!(asked3[0].kind, "changed");
        assert!(asked3[0].old_fingerprint.is_some());

        // 4. Falsches Passwort
        let h4 = TestHost::new(true, known.clone());
        let r4 = roundtrip(h4, pw("falsch")).await;
        assert!(r4.unwrap_err().contains("Anmeldung fehlgeschlagen"));
    }

    #[tokio::test]
    async fn live_key_auth() {
        if port().is_none() {
            return;
        }
        let ed = std::fs::read_to_string(format!("{}/user_ed25519", dir())).unwrap();
        let rsa = std::fs::read_to_string(format!("{}/user_rsa", dir())).unwrap();

        // Verschlüsselter ed25519-Key mit Passphrase
        let h = TestHost::new(true, vec![]);
        let r = roundtrip(
            h,
            Auth::Key { pem: Zeroizing::new(ed.clone()), passphrase: Some(Zeroizing::new("pass-phrase".into())) },
        )
        .await;
        assert_eq!(r, Ok("Sitzung beendet.".to_string()));

        // RSA-Key (rsa-sha2-256/512)
        let h = TestHost::new(true, vec![]);
        let r = roundtrip(h, Auth::Key { pem: Zeroizing::new(rsa), passphrase: None }).await;
        assert_eq!(r, Ok("Sitzung beendet.".to_string()));

        // Key-Prüfung beim Import
        assert!(inspect_key(&ed, None).unwrap_err().contains("Passphrase"));
        assert_eq!(inspect_key(&ed, Some("falsch")).unwrap_err(), "Die Passphrase ist falsch.");
        let (pubkey, fp, algo) = inspect_key(&ed, Some("pass-phrase")).unwrap();
        assert!(pubkey.starts_with("ssh-ed25519 "));
        assert!(fp.starts_with("SHA256:"));
        assert_eq!(algo, "ssh-ed25519");
        assert!(inspect_key("kein key", None).unwrap_err().contains("Kein gültiger"));
    }

    #[test]
    fn pasted_keys_are_repaired() {
        let path = format!("{}/user_rsa", dir());
        let Ok(rsa) = std::fs::read_to_string(&path) else { return };
        let squashed = rsa.replace('\n', "");
        let crlf = rsa.replace('\n', "\r\n");
        let spaced = format!("   {}   ", rsa.replace('\n', " \n "));
        let (_, fp, _) = inspect_key(&rsa, None).unwrap();
        for variant in [squashed, crlf, spaced] {
            let fixed = normalize_pem(&variant);
            assert_eq!(inspect_key(&fixed, None).unwrap().1, fp);
        }
    }

    #[tokio::test]
    async fn unreachable_host_reports_error() {
        let h = TestHost::new(true, vec![]);
        let (_tx, rx) = mpsc::unbounded_channel();
        let p = ConnectParams {
            target: Target { host: "127.0.0.1".into(), port: 1, username: "x".into(), auth: pw("x") },
            cols: 80,
            rows: 24,
        };
        let r = run(h, p, rx).await;
        assert!(r.unwrap_err().contains("fehlgeschlagen"));
    }

    // -----------------------------------------------------------------------
    // Schlüsseltausch gegen einen russh-Server im selben Prozess.
    // Läuft immer, auch ohne OpenSSH-Testserver.
    // -----------------------------------------------------------------------

    struct PwServer;
    impl russh::server::Handler for PwServer {
        type Error = russh::Error;
        async fn auth_password(&mut self, _user: &str, password: &str) -> Result<russh::server::Auth, Self::Error> {
            Ok(if password == "pw" { russh::server::Auth::Accept } else { russh::server::Auth::reject() })
        }
    }

    /// Startet einen Server, der nur die angegebenen Schlüsseltausch-Verfahren kann.
    async fn kex_server(kex: Vec<russh::kex::Name>) -> u16 {
        use russh::keys::ssh_key::private::{Ed25519Keypair, PrivateKey};
        let key = PrivateKey::from(Ed25519Keypair::from_seed(&[7u8; 32]));
        let config = Arc::new(russh::server::Config {
            keys: vec![key],
            preferred: russh::Preferred { kex: std::borrow::Cow::Owned(kex), ..Default::default() },
            ..Default::default()
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(s) = russh::server::run_stream(config, socket, PwServer).await {
                        let _ = s.await;
                    }
                });
            }
        });
        port
    }

    async fn negotiate(server_kex: Vec<russh::kex::Name>) -> Result<KexInfo, String> {
        let port = kex_server(server_kex).await;
        let h = TestHost::new(true, vec![]);
        let t = Target { host: "127.0.0.1".into(), port, username: "u".into(), auth: pw("pw") };
        let handle = connect(h.clone(), &t).await?;
        let _ = handle.disconnect(Disconnect::ByApplication, "", "de").await;
        let k = h.kex.lock().unwrap();
        assert!(!k.is_empty(), "kex_done wurde nicht aufgerufen");
        Ok(k[0].clone())
    }

    /// Schutz gegen den Feature-Stolperstein in russh 0.66: Ohne die Features
    /// kex-mlkem, kex-sntrup und kex-mlkem-nistp fehlen die Verfahren still.
    #[test]
    fn pqc_kex_compiled() {
        for n in PQC_KEX {
            assert!(russh::kex::ALL_KEX_ALGORITHMS.contains(&n), "{} fehlt in russh, Features prüfen", n.as_ref());
            assert!(KEX_ALGOS.contains(n), "{} fehlt in KEX_ALGOS", n.as_ref());
        }
        // PQC immer vor dem ersten klassischen Verfahren
        let first_classic = KEX_ALGOS.iter().position(|n| !is_pqc_kex(n.as_ref())).unwrap();
        assert!(KEX_ALGOS[..first_classic].iter().all(|n| is_pqc_kex(n.as_ref())));
        assert_eq!(first_classic, PQC_KEX.len());
        // Kein SHA-1
        for n in KEX_ALGOS {
            assert!(!n.as_ref().contains("sha1"), "{}", n.as_ref());
        }
    }

    #[tokio::test]
    async fn kex_prefers_mlkem() {
        let all = KEX_ALGOS.iter().copied().filter(|n| !n.as_ref().starts_with("ext-") && !n.as_ref().starts_with("kex-strict")).collect();
        let k = negotiate(all).await.unwrap();
        assert_eq!(k.kex, "mlkem768x25519-sha256");
        assert!(k.pqc);
        assert_eq!(k.host_key, "ssh-ed25519");
    }

    #[tokio::test]
    async fn kex_sntrup_for_openssh_9() {
        // OpenSSH 9.0 bis 9.8 bietet nur diesen Namen an
        let k = negotiate(vec![russh::kex::SNTRUP761X25519_SHA512_OPENSSH, russh::kex::CURVE25519]).await.unwrap();
        assert_eq!(k.kex, "sntrup761x25519-sha512@openssh.com");
        assert!(k.pqc);
        let k = negotiate(vec![russh::kex::SNTRUP761X25519_SHA512]).await.unwrap();
        assert!(k.pqc);
    }

    #[tokio::test]
    async fn kex_mlkem_nist_curves() {
        let k = negotiate(vec![russh::kex::MLKEM768NISTP256_SHA256]).await.unwrap();
        assert_eq!(k.kex, "mlkem768nistp256-sha256");
        assert!(k.pqc);
        let k = negotiate(vec![russh::kex::MLKEM1024NISTP384_SHA384]).await.unwrap();
        assert!(k.pqc);
    }

    #[tokio::test]
    async fn kex_classic_fallback_is_reported() {
        let k = negotiate(vec![russh::kex::CURVE25519]).await.unwrap();
        assert_eq!(k.kex, "curve25519-sha256");
        assert!(!k.pqc);
    }

    #[tokio::test]
    async fn kex_old_devices_still_connect() {
        // Ältere Router und NAS mit nur group14-sha256 bleiben erreichbar, aber klassisch
        let k = negotiate(vec![russh::kex::DH_G14_SHA256]).await.unwrap();
        assert!(!k.pqc);
    }

    /// Gegen den OpenSSH-Testserver: Ab OpenSSH 9.9 muss ML-KEM kommen,
    /// darunter sntrup761 (GitHub-Runner mit Ubuntu 24.04 hat 9.6).
    #[tokio::test]
    async fn live_openssh_negotiates_pqc() {
        let Some(port) = port() else { return };
        let h = TestHost::new(true, vec![]);
        let t = Target { host: "127.0.0.1".into(), port, username: "tester".into(), auth: pw("Geheim-123!") };
        let handle = connect(h.clone(), &t).await.unwrap();
        let _ = handle.disconnect(Disconnect::ByApplication, "", "de").await;
        let k = h.kex.lock().unwrap()[0].clone();
        assert!(k.pqc, "OpenSSH-Testserver handelte {} aus", k.kex);
    }
}

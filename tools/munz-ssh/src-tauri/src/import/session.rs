// SPDX-License-Identifier: GPL-3.0-only
//! Ablauf der Umstiegshilfe: Quellen sammeln, Vorschau zeigen, Auswahl in den Tresor übernehmen.
//!
//! Die Rohquellen (mit den Passwörtern) bleiben im Backend unter einem Token. Die Oberfläche
//! bekommt nur Namen und Kennzeichen, nie Klartext-Passwörter.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::State;

use super::{parse_source, ImpKnownHost, RawSource, Scan};
use crate::error::{AppError, AppResult};
use crate::state::{now_secs, AppState};
use crate::vault::{AuthMethod, Group, KnownHost, Server, SshKey, Tunnel, VaultData};

fn pending() -> &'static Mutex<BTreeMap<String, Vec<RawSource>>> {
    static P: OnceLock<Mutex<BTreeMap<String, Vec<RawSource>>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(BTreeMap::new()))
}

// ---------------------------------------------------------------------------
// Vorschau für die Oberfläche
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone, Debug, Default)]
pub struct MigratePreview {
    pub token: String,
    pub sources: Vec<SourcePreview>,
    pub needs_master_password: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct SourcePreview {
    pub source: String,
    pub servers: Vec<ServerItem>,
    pub keys: Vec<KeyItem>,
    pub known_hosts: Vec<KnownHostItem>,
    pub skipped: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ServerItem {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub has_password: bool,
    pub password_locked: bool,
    pub uses_key: bool,
    pub group: Option<String>,
    pub tunnels: usize,
    pub duplicate: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct KeyItem {
    pub id: String,
    pub label: String,
    pub encrypted: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct KnownHostItem {
    pub id: String,
    pub host: String,
    pub port: u16,
    pub duplicate: bool,
}

fn build_preview(token: String, sources: &[RawSource], master: Option<&str>, d: &VaultData) -> MigratePreview {
    let mut out = MigratePreview {
        token,
        sources: Vec::new(),
        needs_master_password: false,
    };
    for (si, raw) in sources.iter().enumerate() {
        let scan = parse_source(raw, master);
        if scan.is_empty() && scan.skipped.is_empty() {
            continue;
        }
        out.needs_master_password |= scan.needs_master_password;
        let servers = scan
            .servers
            .iter()
            .enumerate()
            .map(|(i, s)| ServerItem {
                id: format!("{si}:s:{i}"),
                name: s.name.clone(),
                host: s.host.clone(),
                port: s.port,
                username: s.username.clone(),
                has_password: s.password.is_some(),
                password_locked: s.password_locked,
                uses_key: s.key_ref.is_some(),
                group: s.group.clone(),
                tunnels: s.tunnels.len(),
                duplicate: server_exists(d, &s.host, s.port, &s.username),
            })
            .collect();
        let keys = scan
            .keys
            .iter()
            .enumerate()
            .map(|(i, k)| KeyItem {
                id: format!("{si}:k:{i}"),
                label: k.label.clone(),
                encrypted: k.encrypted,
            })
            .collect();
        let known_hosts = scan
            .known_hosts
            .iter()
            .enumerate()
            .map(|(i, h)| KnownHostItem {
                id: format!("{si}:h:{i}"),
                host: h.host.clone(),
                port: h.port,
                duplicate: d.known_hosts.iter().any(|e| e.host.eq_ignore_ascii_case(&h.host) && e.port == h.port),
            })
            .collect();
        out.sources.push(SourcePreview {
            source: scan.source,
            servers,
            keys,
            known_hosts,
            skipped: scan.skipped,
        });
    }
    out
}

fn server_exists(d: &VaultData, host: &str, port: u16, user: &str) -> bool {
    d.servers
        .iter()
        .any(|e| e.host.eq_ignore_ascii_case(host) && e.port == port && e.username.eq_ignore_ascii_case(user))
}

// ---------------------------------------------------------------------------
// Übernehmen
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
pub struct MigrateSelection {
    pub token: String,
    /// Ausgewählte Einträge (IDs aus der Vorschau).
    pub ids: Vec<String>,
    pub master_password: Option<String>,
    /// Passphrase je Key-ID.
    #[serde(default)]
    pub passphrases: BTreeMap<String, String>,
    /// Key-IDs, deren Passphrase gespeichert werden soll.
    #[serde(default)]
    pub save_passphrases: Vec<String>,
}

#[derive(Serialize, Default, Debug)]
pub struct MigrateReport {
    pub servers: usize,
    pub keys: usize,
    pub groups: usize,
    pub known_hosts: usize,
    pub duplicates: usize,
    pub notes: Vec<String>,
}

/// Übernimmt die ausgewählten Einträge in den Tresor. Parst die Rohquellen (mit Master-Passwort).
fn apply(d: &mut VaultData, sources: &[RawSource], sel: &MigrateSelection) -> Result<MigrateReport, String> {
    let master = sel.master_password.as_deref();
    let scans: Vec<Scan> = sources.iter().map(|s| parse_source(s, master)).collect();
    apply_inner(d, &scans, sel)
}

/// Übernimmt die ausgewählten Einträge aus fertigen Scans.
fn apply_inner(d: &mut VaultData, scans: &[Scan], sel: &MigrateSelection) -> Result<MigrateReport, String> {
    let chosen: BTreeSet<&str> = sel.ids.iter().map(String::as_str).collect();
    let save_pp: BTreeSet<&str> = sel.save_passphrases.iter().map(String::as_str).collect();
    let mut report = MigrateReport::default();

    // Zuerst die ausgewählten Keys übernehmen, damit Server darauf zeigen können.
    // source_ref -> (key_id im Tresor)
    let mut key_map: BTreeMap<String, String> = BTreeMap::new();
    for (si, scan) in scans.iter().enumerate() {
        for (i, k) in scan.keys.iter().enumerate() {
            let id = format!("{si}:k:{i}");
            if !chosen.contains(id.as_str()) {
                continue;
            }
            add_key(d, k, sel.passphrases.get(&id).map(String::as_str), save_pp.contains(id.as_str()), &mut key_map, &mut report)?;
        }
    }

    for (si, scan) in scans.iter().enumerate() {
        // Server
        for (i, s) in scan.servers.iter().enumerate() {
            let id = format!("{si}:s:{i}");
            if !chosen.contains(id.as_str()) {
                continue;
            }
            if server_exists(d, &s.host, s.port, &s.username) {
                report.duplicates += 1;
                continue;
            }
            let group_id = s.group.as_ref().map(|g| ensure_group(d, g, &mut report));
            let mut key_id = None;
            let mut auth = AuthMethod::Password;
            if let Some(kref) = &s.key_ref {
                if let Some(mapped) = key_map.get(kref) {
                    key_id = Some(mapped.clone());
                    auth = AuthMethod::Key;
                } else if let Some((_, k)) = find_key_by_ref(scans, kref) {
                    // Server nutzt einen Key, der nicht einzeln angehakt war: trotzdem mitnehmen.
                    add_key(d, k, None, false, &mut key_map, &mut report).ok();
                    if let Some(mapped) = key_map.get(kref) {
                        key_id = Some(mapped.clone());
                        auth = AuthMethod::Key;
                    }
                } else {
                    report.notes.push(crate::i18n::trf("rust.import.key_von_hand", &[("name", s.name.clone()), ("path", short_path(kref))]));
                }
            }
            let tunnels: Vec<Tunnel> = s
                .tunnels
                .iter()
                .map(|t| Tunnel {
                    id: new_id(),
                    name: t.name.clone(),
                    kind: t.kind.clone(),
                    local_port: t.local_port,
                    remote_host: t.remote_host.clone(),
                    remote_port: t.remote_port,
                    auto: false,
                })
                .collect();
            d.servers.push(Server {
                id: new_id(),
                name: unique_server_name(d, &s.name, &s.host),
                host: s.host.clone(),
                port: s.port,
                username: s.username.clone(),
                auth,
                password: s.password.clone().filter(|_| auth == AuthMethod::Password),
                key_id,
                group_id,
                tag_ids: Vec::new(),
                favorite: false,
                notes: s.note.clone(),
                created_at: now_secs(),
                last_used: None,
                sftp_start_dir: String::new(),
                status_enabled: false,
                systemd_units: Vec::new(),
                tunnels,
            });
            report.servers += 1;
        }
        // Bekannte Host-Keys
        for (i, h) in scan.known_hosts.iter().enumerate() {
            let id = format!("{si}:h:{i}");
            if !chosen.contains(id.as_str()) {
                continue;
            }
            if add_known_host(d, h) {
                report.known_hosts += 1;
            }
        }
    }

    Ok(report)
}

fn add_key(
    d: &mut VaultData,
    k: &super::ImpKey,
    passphrase: Option<&str>,
    save_passphrase: bool,
    key_map: &mut BTreeMap<String, String>,
    report: &mut MigrateReport,
) -> Result<(), String> {
    if key_map.contains_key(&k.source_ref) {
        return Ok(());
    }
    let pem = crate::ssh::normalize_pem(&k.private_key);
    let (public_key, fingerprint, algorithm) = match crate::ssh::inspect_key(&pem, passphrase) {
        Ok(v) => v,
        Err(e) => {
            if k.encrypted && passphrase.is_none() {
                report.notes.push(crate::i18n::trf("rust.import_session.key_uebersprungen_passphrase_fehlt", &[("v1", k.label.to_string())]));
                return Ok(());
            }
            return Err(format!("Key \"{}\": {e}", k.label));
        }
    };
    if let Some(existing) = d.keys.iter().find(|e| e.fingerprint == fingerprint) {
        key_map.insert(k.source_ref.clone(), existing.id.clone());
        return Ok(());
    }
    let id = new_id();
    d.keys.push(SshKey {
        id: id.clone(),
        name: unique_key_name(d, &k.label, &algorithm),
        private_key: pem,
        passphrase: passphrase.filter(|_| save_passphrase).map(str::to_string),
        public_key,
        fingerprint,
        algorithm,
        created_at: now_secs(),
    });
    key_map.insert(k.source_ref.clone(), id);
    report.keys += 1;
    Ok(())
}

fn find_key_by_ref<'a>(scans: &'a [Scan], kref: &str) -> Option<(usize, &'a super::ImpKey)> {
    for (si, scan) in scans.iter().enumerate() {
        if let Some(k) = scan.keys.iter().find(|k| &k.source_ref == kref) {
            return Some((si, k));
        }
    }
    None
}

fn ensure_group(d: &mut VaultData, name: &str, report: &mut MigrateReport) -> String {
    if let Some(g) = d.groups.iter().find(|g| g.name.eq_ignore_ascii_case(name)) {
        return g.id.clone();
    }
    let id = new_id();
    let order = d.groups.iter().map(|g| g.order).max().unwrap_or(0) + 1;
    d.groups.push(Group {
        id: id.clone(),
        name: name.to_string(),
        order,
    });
    report.groups += 1;
    id
}

fn add_known_host(d: &mut VaultData, h: &ImpKnownHost) -> bool {
    if d.known_hosts.iter().any(|e| e.host.eq_ignore_ascii_case(&h.host) && e.port == h.port) {
        return false;
    }
    let Some((algorithm, fingerprint)) = host_key_meta(&h.public_key) else {
        return false;
    };
    d.known_hosts.push(KnownHost {
        host: h.host.clone(),
        port: h.port,
        algorithm,
        fingerprint,
        public_key: h.public_key.clone(),
        added_at: now_secs(),
    });
    true
}

/// (Algorithmus, SHA256-Fingerprint) eines öffentlichen Host-Keys im OpenSSH-Format.
fn host_key_meta(line: &str) -> Option<(String, String)> {
    use russh::keys::ssh_key::{HashAlg, PublicKey};
    let key = PublicKey::from_openssh(line).ok()?;
    Some((key.algorithm().to_string(), key.fingerprint(HashAlg::Sha256).to_string()))
}

fn unique_server_name(d: &VaultData, name: &str, host: &str) -> String {
    let base = if name.trim().is_empty() { host.to_string() } else { name.to_string() };
    unique(&base, |n| d.servers.iter().any(|s| s.name == n))
}

fn unique_key_name(d: &VaultData, label: &str, algorithm: &str) -> String {
    let base = if label.trim().is_empty() { algorithm.to_string() } else { label.to_string() };
    unique(&base, |n| d.keys.iter().any(|k| k.name == n))
}

fn unique(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    for n in 2.. {
        let cand = format!("{base} ({n})");
        if !taken(&cand) {
            return cand;
        }
    }
    base.to_string()
}

fn short_path(p: &str) -> String {
    p.replace('\\', "/").rsplit('/').next().unwrap_or(p).to_string()
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

// ---------------------------------------------------------------------------
// Befehle
// ---------------------------------------------------------------------------

/// Startet eine Umstiegshilfe: sucht auf dem Rechner nach bekannten Programmen (nur Windows)
/// und gibt die Vorschau zurück.
#[tauri::command]
pub fn migrate_begin(state: State<'_, AppState>) -> AppResult<MigratePreview> {
    let sources = detect_sources();
    let token = new_id();
    let d_guard = state.vault.lock().unwrap();
    let d = d_guard.data()?;
    let preview = build_preview(token.clone(), &sources, None, d);
    drop(d_guard);
    pending().lock().unwrap().insert(token, sources);
    Ok(preview)
}

/// Fügt eine ausgewählte Datei als weitere Quelle hinzu. Die Datei wird im Backend gelesen.
#[tauri::command]
pub fn migrate_add_file(state: State<'_, AppState>, token: String, path: String) -> AppResult<MigratePreview> {
    let contents = read_text_file(&path)?;
    let src = super::classify_file(&path, &contents).map_err(AppError::Invalid)?;
    let mut map = pending().lock().unwrap();
    let sources = map.entry(token.clone()).or_default();
    sources.push(src);
    let sources = sources.clone();
    drop(map);
    let d_guard = state.vault.lock().unwrap();
    let d = d_guard.data()?;
    Ok(build_preview(token, &sources, None, d))
}

/// Nach Eingabe des Master-Passworts die Vorschau neu aufbauen (sperrt WinSCP-Passwörter auf).
#[tauri::command]
pub fn migrate_unlock(state: State<'_, AppState>, token: String, master_password: String) -> AppResult<MigratePreview> {
    let sources = pending().lock().unwrap().get(&token).cloned().unwrap_or_default();
    let d_guard = state.vault.lock().unwrap();
    let d = d_guard.data()?;
    Ok(build_preview(token, &sources, Some(&master_password), d))
}

/// Übernimmt die Auswahl in den Tresor und gibt einen Bericht zurück.
#[tauri::command]
pub fn migrate_apply(state: State<'_, AppState>, selection: MigrateSelection) -> AppResult<MigrateReport> {
    let sources = pending()
        .lock()
        .unwrap()
        .get(&selection.token)
        .cloned()
        .ok_or_else(|| AppError::Invalid(crate::i18n::tr("rust.import_session.die_umstiegshilfe_ist_abgelaufen_bitte")))?;
    state.touch();
    let report = state.vault.lock().unwrap().update(|d| apply(d, &sources, &selection).map_err(AppError::Invalid))?;
    pending().lock().unwrap().remove(&selection.token);
    Ok(report)
}

/// Bricht die Umstiegshilfe ab und löscht die Rohdaten aus dem Speicher.
#[tauri::command]
pub fn migrate_cancel(token: String) {
    pending().lock().unwrap().remove(&token);
}

/// Eine Textdatei lesen, UTF-16 (z. B. .reg aus reg export) und UTF-8 werden erkannt.
fn read_text_file(path: &str) -> AppResult<String> {
    let meta = std::fs::metadata(path).map_err(|_| AppError::Invalid(crate::i18n::tr("rust.import_session.die_datei_wurde_nicht_gefunden")))?;
    if meta.len() > 8 * 1024 * 1024 {
        return Err(AppError::Invalid(crate::i18n::tr("rust.import_session.die_datei_ist_zu_gross")));
    }
    let bytes = std::fs::read(path).map_err(|_| AppError::Invalid(crate::i18n::tr("rust.import_session.die_datei_konnte_nicht_gelesen")))?;
    Ok(decode_text(&bytes))
}

fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        // UTF-16 LE (reg export)
        let u16s: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u16s);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let u16s: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u16s);
    }
    let start = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
    String::from_utf8_lossy(&bytes[start..]).to_string()
}

/// Sucht auf dem Rechner nach Daten bekannter Programme. Nur Windows; sonst leer.
/// Für Tests außerhalb von Windows kann über MUNZ_MIGRATE_DIR ein Ordner mit Beispieldateien
/// vorgegeben werden (config, WinSCP.ini, sitemanager.xml, *.reg, Keys).
fn detect_sources() -> Vec<RawSource> {
    #[cfg(windows)]
    {
        super::scan::detect()
    }
    #[cfg(not(windows))]
    {
        detect_from_dir()
    }
}

#[cfg(not(windows))]
fn detect_from_dir() -> Vec<RawSource> {
    let Some(dir) = std::env::var_os("MUNZ_MIGRATE_DIR") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut config = String::new();
    let mut known_hosts = String::new();
    let mut keys = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for e in entries.flatten() {
        let path = e.path();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        match name.as_str() {
            "config" => config = text,
            "known_hosts" => known_hosts = text,
            _ if name.ends_with(".pub") => {}
            _ => match super::classify_file(&name, &text) {
                Ok(RawSource::OpenSsh { keys: k, .. }) => keys.extend(k),
                Ok(src) => out.push(src),
                Err(_) => {}
            },
        }
    }
    if !config.is_empty() || !known_hosts.is_empty() || !keys.is_empty() {
        out.push(RawSource::OpenSsh { config, keys, known_hosts });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::ImpServer;

    /// Unverschlüsselter Ed25519-Key aus festem Seed, wird nur im Test erzeugt (kein Key im Repo).
    fn test_key() -> String {
        use russh::keys::ssh_key::{private::Ed25519Keypair, LineEnding, PrivateKey};
        let key = PrivateKey::from(Ed25519Keypair::from_seed(&[7u8; 32]));
        key.to_openssh(LineEnding::LF).unwrap().to_string()
    }

    fn scan_with(server: ImpServer) -> Scan {
        Scan {
            source: "Test".into(),
            servers: vec![server],
            ..Default::default()
        }
    }

    #[test]
    fn apply_adds_server_and_group() {
        let mut d = VaultData::default();
        let scan = scan_with(ImpServer {
            name: "web".into(),
            host: "10.0.0.9".into(),
            port: 22,
            username: "deploy".into(),
            password: Some("geheim".into()),
            group: Some("Kunden".into()),
            ..Default::default()
        });
        let sel = MigrateSelection {
            ids: vec!["0:s:0".into()],
            ..Default::default()
        };
        let report = apply_inner(&mut d, &[scan], &sel).unwrap();
        assert_eq!(report.servers, 1);
        assert_eq!(report.groups, 1);
        assert_eq!(d.servers[0].host, "10.0.0.9");
        assert_eq!(d.servers[0].password.as_deref(), Some("geheim"));
        assert_eq!(d.groups[0].name, "Kunden");
    }

    #[test]
    fn apply_skips_unselected_and_existing() {
        let mut d = VaultData::default();
        d.servers.push(Server {
            id: "x".into(),
            name: "da".into(),
            host: "10.0.0.9".into(),
            port: 22,
            username: "deploy".into(),
            auth: AuthMethod::Password,
            password: None,
            key_id: None,
            group_id: None,
            tag_ids: vec![],
            favorite: false,
            notes: String::new(),
            created_at: 0,
            last_used: None,
            sftp_start_dir: String::new(),
            status_enabled: false,
            systemd_units: vec![],
            tunnels: vec![],
        });
        let scan = scan_with(ImpServer {
            name: "web".into(),
            host: "10.0.0.9".into(),
            port: 22,
            username: "deploy".into(),
            ..Default::default()
        });
        let sel = MigrateSelection {
            ids: vec!["0:s:0".into()],
            ..Default::default()
        };
        let report = apply_inner(&mut d, &[scan], &sel).unwrap();
        assert_eq!(report.servers, 0);
        assert_eq!(report.duplicates, 1);
    }

    #[test]
    fn apply_imports_key_and_links_server() {
        let src = RawSource::OpenSsh {
            config: "Host web\n  HostName 10.0.0.9\n  User deploy\n  IdentityFile ~/.ssh/id\n".into(),
            keys: vec![("id".into(), test_key())],
            known_hosts: String::new(),
        };
        let scans = vec![parse_source(&src, None)];
        assert_eq!(scans[0].keys.len(), 1);
        let mut d = VaultData::default();
        let sel = MigrateSelection {
            ids: vec!["0:s:0".into(), "0:k:0".into()],
            ..Default::default()
        };
        let report = apply_inner(&mut d, &scans, &sel).unwrap();
        assert_eq!(report.keys, 1);
        assert_eq!(report.servers, 1);
        assert_eq!(d.servers[0].auth, AuthMethod::Key);
        assert_eq!(d.servers[0].key_id.as_deref(), Some(d.keys[0].id.as_str()));
    }
}

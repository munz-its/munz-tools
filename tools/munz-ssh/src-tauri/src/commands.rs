// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};
use crate::hello;
use crate::settings::Settings;
use crate::session;
use crate::ssh::{self, ConnectParams, SessionCmd};
use crate::commands_p3::target_for;
use crate::state::{lock_vault, now_secs, AppState, SessionLog};
use crate::vault::{Activity, AuthMethod, Group, KnownHost, Server, Snippet, SshKey, SyncDef, Tag, Tunnel, Vault};

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Invalid(crate::i18n::trf("rust.commands.interner_fehler", &[("e", e.to_string())])))?
}

// ---------------------------------------------------------------------------
// Tresor
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct VaultStatus {
    initialized: bool,
    unlocked: bool,
    hello_supported: bool,
}

#[tauri::command]
pub async fn vault_status(state: State<'_, AppState>) -> AppResult<VaultStatus> {
    let (initialized, unlocked) = {
        let v = state.vault.lock().unwrap();
        (v.is_initialized(), v.is_unlocked())
    };
    let hello_supported = match state.hello_supported.get() {
        Some(v) => *v,
        None => {
            let v = blocking(|| Ok(hello::is_supported())).await?;
            let _ = state.hello_supported.set(v);
            v
        }
    };
    Ok(VaultStatus { initialized, unlocked, hello_supported })
}

/// Erste Einrichtung: Windows-Hello-Schlüssel anlegen, Tresor erstellen.
/// Gibt den Wiederherstellungsschlüssel zurück.
#[tauri::command]
pub async fn vault_setup(app: AppHandle) -> AppResult<String> {
    {
        let state = app.state::<AppState>();
        if state.vault.lock().unwrap().is_initialized() {
            return Err(AppError::AlreadyInitialized);
        }
    }
    let challenge = Vault::new_challenge();
    let ch = challenge.clone();
    let sig = Zeroizing::new(blocking(move || hello::create_and_sign(hello::CREDENTIAL_NAME, &ch)).await?);
    let state = app.state::<AppState>();
    let rk = state
        .vault
        .lock()
        .unwrap()
        .create(hello::CREDENTIAL_NAME, &challenge, &sig)?;
    state.touch();
    Ok(rk)
}

#[tauri::command]
pub async fn vault_unlock_hello(app: AppHandle) -> AppResult<()> {
    let (name, challenge) = app.state::<AppState>().vault.lock().unwrap().hello_params()?;
    let sig = Zeroizing::new(blocking(move || hello::sign(&name, &challenge)).await?);
    let state = app.state::<AppState>();
    state.vault.lock().unwrap().unlock_with_signature(&sig)?;
    state.touch();
    Ok(())
}

#[tauri::command]
pub async fn vault_unlock_recovery(app: AppHandle, recovery_key: String) -> AppResult<()> {
    let rk = Zeroizing::new(recovery_key);
    let a = app.clone();
    // Argon2id braucht etwas Rechenzeit, deshalb im Hintergrund.
    blocking(move || {
        let state = a.state::<AppState>();
        let mut v = state.vault.lock().unwrap();
        v.unlock_with_recovery(&rk)
    })
    .await?;
    app.state::<AppState>().touch();
    Ok(())
}

#[tauri::command]
pub async fn vault_rebind_hello(app: AppHandle) -> AppResult<()> {
    if !app.state::<AppState>().vault.lock().unwrap().is_unlocked() {
        return Err(AppError::Locked);
    }
    let challenge = Vault::new_challenge();
    let ch = challenge.clone();
    let sig = Zeroizing::new(blocking(move || hello::create_and_sign(hello::CREDENTIAL_NAME, &ch)).await?);
    let state = app.state::<AppState>();
    state
        .vault
        .lock()
        .unwrap()
        .rebind_hello(hello::CREDENTIAL_NAME, &challenge, &sig)?;
    state.touch();
    Ok(())
}

/// Wiederherstellungsschlüssel als Textdatei speichern (statt Kopieren, Befund M1).
/// Schreibt nur gültige Schlüssel, damit der Befehl keine beliebigen Inhalte ablegt.
#[tauri::command]
pub fn recovery_key_save(path: String, key: String) -> AppResult<()> {
    let key = zeroize::Zeroizing::new(key);
    let norm = zeroize::Zeroizing::new(crate::vault::normalize_recovery_key(&key));
    if norm.len() != 32 || !norm.chars().all(|c| c.is_ascii_uppercase() || ('2'..='7').contains(&c)) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.das_ist_kein_wiederherstellungsschluesse")));
    }
    let text = zeroize::Zeroizing::new(crate::i18n::trf("rust.commands.munz_ssh_wiederherstellungsschluessel_be", &[("v1", key.as_str().to_string())]));
    std::fs::write(&path, text.as_bytes()).map_err(|e| AppError::Invalid(crate::i18n::trf("rust.commands.speichern_nicht_moeglich", &[("e", e.to_string())])))
}

#[tauri::command]
pub async fn vault_rotate_recovery(app: AppHandle) -> AppResult<String> {
    let a = app.clone();
    blocking(move || a.state::<AppState>().vault.lock().unwrap().rotate_recovery()).await
}

#[tauri::command]
pub fn vault_lock(app: AppHandle) {
    lock_vault(&app, "manual");
}

#[tauri::command]
pub fn activity_ping(state: State<'_, AppState>) {
    state.touch();
}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ServerDto {
    id: String,
    name: String,
    host: String,
    port: u16,
    username: String,
    auth: AuthMethod,
    has_password: bool,
    key_id: Option<String>,
    group_id: Option<String>,
    tag_ids: Vec<String>,
    favorite: bool,
    notes: String,
    created_at: i64,
    last_used: Option<i64>,
    sftp_start_dir: String,
    status_enabled: bool,
    systemd_units: Vec<String>,
    tunnels: Vec<Tunnel>,
}

impl From<&Server> for ServerDto {
    fn from(s: &Server) -> Self {
        Self {
            id: s.id.clone(),
            name: s.name.clone(),
            host: s.host.clone(),
            port: s.port,
            username: s.username.clone(),
            auth: s.auth,
            has_password: s.password.as_deref().is_some_and(|p| !p.is_empty()),
            key_id: s.key_id.clone(),
            group_id: s.group_id.clone(),
            tag_ids: s.tag_ids.clone(),
            favorite: s.favorite,
            notes: s.notes.clone(),
            created_at: s.created_at,
            last_used: s.last_used,
            sftp_start_dir: s.sftp_start_dir.clone(),
            status_enabled: s.status_enabled,
            systemd_units: s.systemd_units.clone(),
            tunnels: s.tunnels.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct KeyDto {
    id: String,
    name: String,
    public_key: String,
    fingerprint: String,
    algorithm: String,
    has_passphrase: bool,
    created_at: i64,
}

impl From<&SshKey> for KeyDto {
    fn from(k: &SshKey) -> Self {
        Self {
            id: k.id.clone(),
            name: k.name.clone(),
            public_key: k.public_key.clone(),
            fingerprint: k.fingerprint.clone(),
            algorithm: k.algorithm.clone(),
            has_passphrase: k.passphrase.as_deref().is_some_and(|p| !p.is_empty()),
            created_at: k.created_at,
        }
    }
}

#[derive(Serialize)]
pub struct Library {
    servers: Vec<ServerDto>,
    groups: Vec<Group>,
    tags: Vec<Tag>,
    keys: Vec<KeyDto>,
    known_hosts: Vec<KnownHost>,
    activity: Vec<Activity>,
    snippets: Vec<Snippet>,
    syncs: Vec<SyncDef>,
}

#[tauri::command]
pub fn library_get(state: State<'_, AppState>) -> AppResult<Library> {
    state.touch();
    let v = state.vault.lock().unwrap();
    let d = v.data()?;
    let mut groups = d.groups.clone();
    groups.sort_by(|a, b| a.order.cmp(&b.order).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(Library {
        servers: d.servers.iter().map(ServerDto::from).collect(),
        groups,
        tags: d.tags.clone(),
        keys: d.keys.iter().map(KeyDto::from).collect(),
        known_hosts: d.known_hosts.clone(),
        activity: d.activity.iter().rev().take(40).cloned().collect(),
        snippets: d.snippets.clone(),
        syncs: d.syncs.clone(),
    })
}

/// Eintrag in den Verlauf "Zuletzt" schreiben (höchstens 200 Einträge).
#[tauri::command]
pub fn activity_add(state: State<'_, AppState>, kind: String, server_id: Option<String>, text: String) -> AppResult<()> {
    let kind = kind.chars().take(20).collect::<String>();
    let text = text.chars().take(200).collect::<String>();
    state.vault.lock().unwrap().update(|d| {
        d.activity.push(Activity { ts: now_secs(), kind, server_id, text });
        let n = d.activity.len();
        if n > 200 {
            d.activity.drain(0..n - 200);
        }
        Ok(())
    })
}

/// Millisekunden seit dem Start des Prozesses (für die Startzeit-Messung).
#[tauri::command]
pub fn startup_ms(state: State<'_, AppState>) -> u64 {
    state.started.elapsed().as_millis() as u64
}

#[derive(Deserialize)]
pub struct ServerInput {
    id: Option<String>,
    name: String,
    host: String,
    port: u16,
    username: String,
    auth: AuthMethod,
    /// None = unverändert lassen
    password: Option<String>,
    key_id: Option<String>,
    group_id: Option<String>,
    tag_ids: Vec<String>,
    favorite: bool,
    notes: String,
    #[serde(default)]
    sftp_start_dir: String,
    #[serde(default)]
    status_enabled: bool,
    #[serde(default)]
    systemd_units: Vec<String>,
    #[serde(default)]
    tunnels: Vec<Tunnel>,
}

/// Tunnel prüfen und bereinigen.
fn clean_tunnels(list: &[Tunnel]) -> AppResult<Vec<Tunnel>> {
    let mut out: Vec<Tunnel> = Vec::new();
    for t in list {
        if t.local_port == 0 {
            return Err(AppError::Invalid(crate::i18n::tr("rust.commands.jeder_tunnel_braucht_einen_lokalen")));
        }
        if out.iter().any(|o| o.local_port == t.local_port) {
            return Err(AppError::Invalid(crate::i18n::trf("rust.commands.der_lokale_port_kommt_doppelt", &[("v1", t.local_port.to_string())])));
        }
        let kind = if t.kind == "socks" { "socks" } else { "local" };
        let remote_host = t.remote_host.trim().to_string();
        if kind == "local" && (remote_host.is_empty() || t.remote_port == 0) {
            return Err(AppError::Invalid(crate::i18n::trf("rust.commands.tunnel_auf_port_ziel_und", &[("v1", t.local_port.to_string())])));
        }
        out.push(Tunnel {
            id: if t.id.is_empty() { new_id() } else { t.id.clone() },
            name: t.name.trim().to_string(),
            kind: kind.into(),
            local_port: t.local_port,
            remote_host,
            remote_port: t.remote_port,
            auto: t.auto,
        });
    }
    Ok(out)
}

#[tauri::command]
pub fn server_save(state: State<'_, AppState>, input: ServerInput) -> AppResult<String> {
    state.touch();
    let mut input = input;
    let host = input.host.trim().to_string();
    let username = input.username.trim().to_string();
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.bitte_eine_gueltige_adresse_ohne")));
    }
    if username.is_empty() {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.bitte_einen_benutzernamen_eintragen")));
    }
    if input.port == 0 {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.der_port_muss_zwischen_1")));
    }
    let name = if input.name.trim().is_empty() { host.clone() } else { input.name.trim().to_string() };
    let password = input.password.take().map(Zeroizing::new);
    let tunnels = clean_tunnels(&input.tunnels)?;
    let units: Vec<String> = input
        .systemd_units
        .iter()
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty() && u.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:".contains(c)))
        .collect();

    let mut v = state.vault.lock().unwrap();
    v.update(|d| {
        if input.auth == AuthMethod::Key {
            let kid = input.key_id.as_deref().unwrap_or_default();
            if !d.keys.iter().any(|k| k.id == kid) {
                return Err(AppError::Invalid(crate::i18n::tr("rust.commands.bitte_einen_ssh_key_auswaehlen")));
            }
        }
        if let Some(g) = &input.group_id {
            if !d.groups.iter().any(|x| &x.id == g) {
                input.group_id = None;
            }
        }
        input.tag_ids.retain(|t| d.tags.iter().any(|x| &x.id == t));

        let existing_pw = input
            .id
            .as_ref()
            .and_then(|id| d.servers.iter().find(|s| &s.id == id))
            .and_then(|s| s.password.clone());
        let new_pw = match &password {
            Some(p) => Some(p.to_string()),
            None => existing_pw,
        };
        if input.auth == AuthMethod::Password && new_pw.as_deref().unwrap_or("").is_empty() {
            return Err(AppError::Invalid(crate::i18n::tr("rust.commands.bitte_ein_passwort_eintragen")));
        }

        let id = input.id.clone().unwrap_or_else(new_id);
        let (created_at, last_used) = d
            .servers
            .iter()
            .find(|s| s.id == id)
            .map(|s| (s.created_at, s.last_used))
            .unwrap_or((now_secs(), None));
        let server = Server {
            id: id.clone(),
            name: name.clone(),
            host: host.clone(),
            port: input.port,
            username: username.clone(),
            auth: input.auth,
            password: if input.auth == AuthMethod::Password { new_pw } else { None },
            key_id: if input.auth == AuthMethod::Key { input.key_id.clone() } else { None },
            group_id: input.group_id.clone(),
            tag_ids: input.tag_ids.clone(),
            favorite: input.favorite,
            notes: input.notes.clone(),
            created_at,
            last_used,
            sftp_start_dir: input.sftp_start_dir.trim().to_string(),
            status_enabled: input.status_enabled,
            systemd_units: units.clone(),
            tunnels: tunnels.clone(),
        };
        if let Some(pos) = d.servers.iter().position(|s| s.id == id) {
            d.servers[pos] = server;
        } else {
            d.servers.push(server);
        }
        Ok(id)
    })
}

#[tauri::command]
pub fn server_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        d.servers.retain(|s| s.id != id);
        crate::sync::stop_for_server(&id);
        d.syncs.retain(|s| s.server_id != id);
        d.activity.retain(|a| a.server_id.as_deref() != Some(&id));
        for sn in d.snippets.iter_mut() {
            sn.scope.server_ids.retain(|x| x != &id);
            sn.values.remove(&id);
        }
        Ok(())
    })
}

#[tauri::command]
pub fn server_favorite(state: State<'_, AppState>, id: String, favorite: bool) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        let s = d
            .servers
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.server")))?;
        s.favorite = favorite;
        Ok(())
    })
}

#[tauri::command]
pub fn server_duplicate(state: State<'_, AppState>, id: String) -> AppResult<String> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        let mut copy = d
            .servers
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.server")))?;
        copy.id = new_id();
        copy.name = format!("{} (Kopie)", copy.name);
        copy.created_at = now_secs();
        copy.last_used = None;
        copy.favorite = false;
        // Tunnel der Kopie nicht automatisch starten, sonst kollidieren die Ports
        for t in copy.tunnels.iter_mut() {
            t.id = new_id();
            t.auto = false;
        }
        let nid = copy.id.clone();
        d.servers.push(copy);
        Ok(nid)
    })
}

// ---------------------------------------------------------------------------
// Gruppen und Tags
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct GroupInput {
    id: Option<String>,
    name: String,
}

#[tauri::command]
pub fn group_save(state: State<'_, AppState>, input: GroupInput) -> AppResult<String> {
    state.touch();
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.bitte_einen_gruppennamen_eintragen")));
    }
    state.vault.lock().unwrap().update(|d| {
        if let Some(id) = &input.id {
            let g = d
                .groups
                .iter_mut()
                .find(|g| &g.id == id)
                .ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.gruppe")))?;
            g.name = name;
            return Ok(id.clone());
        }
        let id = new_id();
        let order = d.groups.iter().map(|g| g.order).max().unwrap_or(0) + 1;
        d.groups.push(Group { id: id.clone(), name, order });
        Ok(id)
    })
}

#[tauri::command]
pub fn group_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        d.groups.retain(|g| g.id != id);
        for s in d.servers.iter_mut().filter(|s| s.group_id.as_deref() == Some(&id)) {
            s.group_id = None;
        }
        for sn in d.snippets.iter_mut() {
            sn.scope.group_ids.retain(|x| x != &id);
        }
        Ok(())
    })
}

#[derive(Deserialize)]
pub struct TagInput {
    id: Option<String>,
    name: String,
    color: String,
}

#[tauri::command]
pub fn tag_save(state: State<'_, AppState>, input: TagInput) -> AppResult<String> {
    state.touch();
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.bitte_einen_tag_namen_eintragen")));
    }
    let color = input.color.trim().to_string();
    let valid_color = color.len() == 7
        && color.starts_with('#')
        && color[1..].chars().all(|c| c.is_ascii_hexdigit());
    if !valid_color {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.ungueltige_farbe")));
    }
    state.vault.lock().unwrap().update(|d| {
        if let Some(id) = &input.id {
            let t = d
                .tags
                .iter_mut()
                .find(|t| &t.id == id)
                .ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.tag")))?;
            t.name = name;
            t.color = color;
            return Ok(id.clone());
        }
        let id = new_id();
        d.tags.push(Tag { id: id.clone(), name, color });
        Ok(id)
    })
}

#[tauri::command]
pub fn tag_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        d.tags.retain(|t| t.id != id);
        for s in d.servers.iter_mut() {
            s.tag_ids.retain(|t| t != &id);
        }
        Ok(())
    })
}

// ---------------------------------------------------------------------------
// SSH-Keys
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn key_read_file(path: String) -> AppResult<String> {
    let meta = std::fs::metadata(&path)?;
    if meta.len() > 64 * 1024 {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.die_datei_ist_zu_gross")));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|_| AppError::Invalid(crate::i18n::tr("rust.commands.die_datei_ist_keine_textdatei")))?;
    if text.contains("PuTTY-User-Key-File") {
        return Err(AppError::Invalid(
            crate::i18n::tr("rust.commands.das_ist_ein_putty_key"),
        ));
    }
    Ok(text)
}

#[derive(Deserialize)]
pub struct KeyInput {
    name: String,
    private_key: String,
    passphrase: Option<String>,
}

#[tauri::command]
pub async fn key_import(app: AppHandle, input: KeyInput) -> AppResult<String> {
    let pem = Zeroizing::new(ssh::normalize_pem(&input.private_key));
    let pass = input.passphrase.filter(|p| !p.is_empty()).map(Zeroizing::new);
    let (p2, pass2) = (pem.clone(), pass.clone());
    let (public_key, fingerprint, algorithm) = blocking(move || {
        ssh::inspect_key(&p2, pass2.as_ref().map(|s| s.as_str())).map_err(AppError::Invalid)
    })
    .await?;
    let name = if input.name.trim().is_empty() { algorithm.clone() } else { input.name.trim().to_string() };
    let state = app.state::<AppState>();
    state.touch();
    let mut v = state.vault.lock().unwrap();
    v.update(|d| {
        if let Some(k) = d.keys.iter().find(|k| k.fingerprint == fingerprint) {
            return Err(AppError::Invalid(crate::i18n::trf("rust.commands.dieser_key_ist_schon_als", &[("v1", k.name.to_string())])));
        }
        let id = new_id();
        d.keys.push(SshKey {
            id: id.clone(),
            name,
            private_key: pem.to_string(),
            passphrase: pass.as_ref().map(|p| p.to_string()),
            public_key,
            fingerprint,
            algorithm,
            created_at: now_secs(),
        });
        Ok(id)
    })
}

#[tauri::command]
pub fn key_rename(state: State<'_, AppState>, id: String, name: String) -> AppResult<()> {
    state.touch();
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands.bitte_einen_namen_eintragen")));
    }
    state.vault.lock().unwrap().update(|d| {
        let k = d
            .keys
            .iter_mut()
            .find(|k| k.id == id)
            .ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.key")))?;
        k.name = name;
        Ok(())
    })
}

#[tauri::command]
pub fn key_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        let users: Vec<String> = d
            .servers
            .iter()
            .filter(|s| s.key_id.as_deref() == Some(&id))
            .map(|s| s.name.clone())
            .collect();
        if !users.is_empty() {
            return Err(AppError::Invalid(crate::i18n::trf("rust.commands.der_key_wird_noch_genutzt", &[("v1", users.join(", ").to_string())])));
        }
        d.keys.retain(|k| k.id != id);
        Ok(())
    })
}

#[tauri::command]
pub fn known_host_delete(state: State<'_, AppState>, host: String, port: u16) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        d.known_hosts.retain(|k| !(k.host == host && k.port == port));
        crate::pqc::forget(&mut d.kex_hosts, &host, port);
        Ok(())
    })
}

/// Stand des Schlüsseltauschs pro Server für die Oberfläche.
#[derive(serde::Serialize)]
pub struct KexHostView {
    pub host: String,
    pub port: u16,
    pub kex: String,
    pub pqc: bool,
    pub last_seen: i64,
    pub warning_ack: Option<i64>,
}

#[tauri::command]
pub fn kex_hosts(state: State<'_, AppState>) -> AppResult<Vec<KexHostView>> {
    let v = state.vault.lock().unwrap();
    Ok(v.data()?
        .kex_hosts
        .iter()
        .map(|e| KexHostView {
            host: e.host.clone(),
            port: e.port,
            kex: e.last_kex.clone(),
            pqc: e.pqc(),
            last_seen: e.last_seen,
            warning_ack: e.warning_ack,
        })
        .collect())
}

/// Nutzer hat die Warnung zum klassischen Schlüsseltausch gelesen.
#[tauri::command]
pub fn pqc_warning_ack(state: State<'_, AppState>, host: String, port: u16) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        crate::pqc::ack(&mut d.kex_hosts, &host, port, crate::state::now_secs());
        Ok(())
    })
}

// ---------------------------------------------------------------------------
// SSH-Sitzungen
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn ssh_connect(
    app: AppHandle,
    server_id: String,
    session_id: String,
    cols: u32,
    rows: u32,
    on_data: Channel<InvokeResponseBody>,
) -> AppResult<()> {
    let state = app.state::<AppState>();
    state.touch();
    let (params, label, shown) = {
        let v = state.vault.lock().unwrap();
        let d = v.data()?;
        let (target, s) = target_for(d, &server_id)?;
        let label = s.name.clone();
        let shown = format!("{}@{}:{}", s.username, s.host, s.port);
        (ConnectParams { target, cols: cols.clamp(10, 1000), rows: rows.clamp(5, 500) }, label, shown)
    };
    let (tx, rx) = mpsc::unbounded_channel();
    {
        // F-12: Eine belegte Sitzungs-ID nie überschreiben. Sonst räumt das Ende der alten
        // Sitzung den Eintrag der neuen ab.
        let mut sessions = state.sessions.lock().unwrap();
        if sessions.contains_key(&session_id) {
            return Err(AppError::Invalid(crate::i18n::tr("rust.commands.sitzung_laeuft_schon")));
        }
        sessions.insert(session_id.clone(), tx);
    }
    let slot: session::LogSlot = Default::default();
    state.logs.lock().unwrap().insert(session_id.clone(), SessionLog { slot: slot.clone(), label, target: shown });
    session::spawn(app.clone(), session_id, Some(server_id), params, on_data, rx, slot);
    Ok(())
}

#[tauri::command]
pub fn ssh_write(state: State<'_, AppState>, session_id: String, data: String) {
    state.touch();
    if let Some(tx) = state.sessions.lock().unwrap().get(&session_id) {
        let _ = tx.send(SessionCmd::Data(data.into_bytes()));
    }
}

#[tauri::command]
pub fn ssh_resize(state: State<'_, AppState>, session_id: String, cols: u32, rows: u32) {
    if let Some(tx) = state.sessions.lock().unwrap().get(&session_id) {
        let _ = tx.send(SessionCmd::Resize(cols.clamp(10, 1000), rows.clamp(5, 500)));
    }
}

#[tauri::command]
pub fn ssh_close(state: State<'_, AppState>, session_id: String) {
    if let Some(tx) = state.sessions.lock().unwrap().remove(&session_id) {
        let _ = tx.send(SessionCmd::Close);
    }
}

#[tauri::command]
pub fn hostkey_decide(state: State<'_, AppState>, request_id: String, accept: bool) {
    state.touch();
    if let Some(tx) = state.hostkey_waiters.lock().unwrap().remove(&request_id) {
        let _ = tx.send(accept);
    }
}

// ---------------------------------------------------------------------------
// Einstellungen
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
pub fn settings_save(state: State<'_, AppState>, settings: Settings) -> AppResult<Settings> {
    state.touch();
    let s = settings.sanitized();
    s.save(&state.data_dir)?;
    crate::i18n::set_language(&s.language);
    *state.settings.lock().unwrap() = s.clone();
    Ok(s)
}

/// Meldet, wie viel gerade läuft. Nur dann fragt das Schließen nach.
#[tauri::command]
pub fn set_busy(count: u32) {
    crate::BUSY.store(count, std::sync::atomic::Ordering::SeqCst);
}

/// Beendet die App nach der Abfrage beim Schließen.
#[tauri::command]
pub fn app_quit(app: tauri::AppHandle) {
    crate::QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
    log::info!("Beendet");
    app.exit(0);
}

/// Öffnet den Ordner mit den Protokollen im Explorer.
#[tauri::command]
pub fn logs_open(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let dir = crate::logging::dir(&state.data_dir);
    std::fs::create_dir_all(&dir)?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| crate::error::AppError::Invalid(e.to_string()))
}

/// Meldung der Oberfläche ins Protokoll (nur Fehler und Warnungen, gekürzt).
#[tauri::command]
pub fn log_write(level: String, message: String) {
    if !ui_log_allowed(std::time::Instant::now()) {
        return;
    }
    let msg = clean_ui_log(&message);
    match level.as_str() {
        "error" => log::error!(target: "munz_ssh::ui", "{msg}"),
        _ => log::warn!(target: "munz_ssh::ui", "{msg}"),
    }
}

/// F-19: Meldung der Oberfläche einzeilig und gekürzt. Zeilenumbrüche und Steuerzeichen
/// würden sonst eigene, gefälschte Protokollzeilen erlauben.
fn clean_ui_log(message: &str) -> String {
    message.chars().take(500).map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// F-19: Höchstens 60 Meldungen der Oberfläche pro Minute, damit das Protokoll nicht vollläuft.
fn ui_log_allowed(now: std::time::Instant) -> bool {
    static WINDOW: std::sync::Mutex<Option<(std::time::Instant, u32)>> = std::sync::Mutex::new(None);
    let mut w = WINDOW.lock().unwrap();
    match w.as_mut() {
        Some((start, n)) if now.duration_since(*start) < std::time::Duration::from_secs(60) => {
            *n += 1;
            *n <= 60
        }
        _ => {
            *w = Some((now, 1));
            true
        }
    }
}

#[derive(Serialize)]
pub struct AppInfo {
    version: String,
    data_dir: String,
}

#[tauri::command]
pub fn app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: state.data_dir.display().to_string(),
    }
}

#[cfg(test)]
mod ui_log_tests {
    use super::*;

    #[test]
    fn ui_log_is_one_line_and_short() {
        let m = clean_ui_log("echt\n2026-12-21 [ERROR] gefälscht\r\x1b[31m");
        assert!(!m.contains('\n') && !m.contains('\r') && !m.contains('\x1b'));
        assert_eq!(clean_ui_log(&"x".repeat(2000)).len(), 500);
    }

    #[test]
    fn ui_log_rate_limit() {
        let t = std::time::Instant::now();
        let ok = (0..100).filter(|_| ui_log_allowed(t)).count();
        assert_eq!(ok, 60);
        assert!(ui_log_allowed(t + std::time::Duration::from_secs(61)));
    }
}

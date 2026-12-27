// SPDX-License-Identifier: GPL-3.0-only
//! Tauri-Befehle für SFTP, lokale Dateien, Übertragungen und VS Code.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use crate::edit::{self, EditEvents};
use crate::error::{AppError, AppResult};
use crate::group::SftpGroup;
use crate::localfs::{self, LocalListing};
use crate::session;
use crate::sftp::{BoxFut, RemoteEntry, Verifier};
use crate::ssh::{Auth, HostKeyQuestion, Target};
use crate::state::AppState;
use crate::transfer::{Direction, EngineConfig, PlanSummary, ProgressSink, Snapshot, SourceSpec};
use crate::vault::{AuthMethod, KnownHost};

// ---------------------------------------------------------------------------
// Brücken zur Oberfläche
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
struct SftpStatus {
    tab_id: String,
    state: &'static str,
    message: Option<String>,
}

struct TauriVerifier {
    app: AppHandle,
    tab_id: String,
}

impl Verifier for TauriVerifier {
    fn status(&self, state: &'static str) {
        let _ = self.app.emit("sftp-status", SftpStatus { tab_id: self.tab_id.clone(), state, message: None });
    }
    fn known(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
        session::known_host(&self.app, host, port)
    }
    fn confirm(&self, q: HostKeyQuestion) -> BoxFut<'_, bool> {
        Box::pin(session::ask_host_key(&self.app, &self.tab_id, q))
    }
    fn save(&self, kh: KnownHost, expected: Option<&str>) -> bool {
        session::save_known_host(&self.app, kh, expected)
    }
    fn kex(&self, host: &str, port: u16, info: &crate::ssh::KexInfo) {
        session::record_kex(&self.app, host, port, info);
    }
}

#[derive(Serialize, Clone)]
struct ProgressEvent {
    tab_id: String,
    #[serde(flatten)]
    snap: Snapshot,
}

struct TauriSink {
    app: AppHandle,
    tab_id: String,
}

impl ProgressSink for TauriSink {
    fn progress(&self, snap: Snapshot) {
        let _ = self.app.emit("transfer-progress", ProgressEvent { tab_id: self.tab_id.clone(), snap });
    }
}

#[derive(Serialize, Clone)]
struct EditEvent {
    tab_id: String,
    /// "uploaded" | "error" | "conflict"
    kind: &'static str,
    remote: String,
    message: Option<String>,
    request_id: Option<String>,
}

struct TauriEdits {
    app: AppHandle,
    tab_id: String,
}

impl EditEvents for TauriEdits {
    fn uploaded(&self, remote: &str) {
        let _ = self.app.emit(
            "edit-event",
            EditEvent { tab_id: self.tab_id.clone(), kind: "uploaded", remote: remote.into(), message: None, request_id: None },
        );
    }
    fn failed(&self, remote: &str, err: String) {
        let _ = self.app.emit(
            "edit-event",
            EditEvent { tab_id: self.tab_id.clone(), kind: "error", remote: remote.into(), message: Some(err), request_id: None },
        );
    }
    fn confirm_overwrite(&self, remote: &str) -> BoxFut<'_, bool> {
        let remote = remote.to_string();
        Box::pin(async move {
            let state = self.app.state::<AppState>();
            let id = uuid::Uuid::new_v4().to_string();
            let (tx, rx) = oneshot::channel();
            state.edit_waiters.lock().unwrap().insert(id.clone(), tx);
            let _ = self.app.emit(
                "edit-event",
                EditEvent { tab_id: self.tab_id.clone(), kind: "conflict", remote, message: None, request_id: Some(id.clone()) },
            );
            let ok = matches!(tokio::time::timeout(Duration::from_secs(600), rx).await, Ok(Ok(true)));
            state.edit_waiters.lock().unwrap().remove(&id);
            ok
        })
    }
}

fn group(state: &AppState, tab_id: &str) -> AppResult<Arc<SftpGroup>> {
    state
        .sftp
        .lock()
        .unwrap()
        .get(tab_id)
        .cloned()
        .ok_or_else(|| AppError::Invalid(crate::i18n::tr("rust.commands_sftp.der_sftp_tab_ist_nicht")))
}

fn engine_config(state: &AppState) -> EngineConfig {
    let s = state.settings.lock().unwrap();
    EngineConfig {
        auto: s.transfer_auto,
        max_conns: s.transfer_connections as usize,
        split_bytes: s.transfer_split_mb as u64 * 1024 * 1024,
        chunk_bytes: s.transfer_chunk_mb as u64 * 1024 * 1024,
        verify: true,
    }
}

// ---------------------------------------------------------------------------
// SFTP-Sitzung
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct SftpOpened {
    home: String,
    start: String,
}

#[tauri::command]
pub async fn sftp_open(app: AppHandle, tab_id: String, server_id: String) -> AppResult<SftpOpened> {
    let state = app.state::<AppState>();
    state.touch();
    let (target, start_dir) = {
        let v = state.vault.lock().unwrap();
        let d = v.data()?;
        let s = d
            .servers
            .iter()
            .find(|s| s.id == server_id)
            .ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.server")))?;
        let auth = match s.auth {
            AuthMethod::Password => Auth::Password(Zeroizing::new(s.password.clone().unwrap_or_default())),
            AuthMethod::Key => {
                let k = d
                    .keys
                    .iter()
                    .find(|k| Some(&k.id) == s.key_id.as_ref())
                    .ok_or_else(|| AppError::Invalid(crate::i18n::tr("rust.commands_sftp.der_ssh_key_dieses_servers")))?;
                Auth::Key { pem: Zeroizing::new(k.private_key.clone()), passphrase: k.passphrase.clone().map(Zeroizing::new) }
            }
        };
        (Target { host: s.host.clone(), port: s.port, username: s.username.clone(), auth }, s.sftp_start_dir.clone())
    };
    let verifier = Arc::new(TauriVerifier { app: app.clone(), tab_id: tab_id.clone() });
    let sink = Arc::new(TauriSink { app: app.clone(), tab_id: tab_id.clone() });
    let g = SftpGroup::new(tab_id.clone(), crate::creds::Creds::from_vault(&app, &server_id, target), verifier, sink);
    verifier_status(&app, &tab_id, "connecting", None);
    let c = match g.conn().await {
        Ok(c) => c,
        Err(e) => {
            verifier_status(&app, &tab_id, "error", Some(e.clone()));
            return Err(AppError::Invalid(e));
        }
    };
    let home = c.realpath(".").await.map_err(AppError::Invalid)?;
    let start = if start_dir.trim().is_empty() {
        home.clone()
    } else {
        c.realpath(start_dir.trim()).await.unwrap_or_else(|_| home.clone())
    };
    state.sftp.lock().unwrap().insert(tab_id.clone(), g);
    verifier_status(&app, &tab_id, "connected", None);
    Ok(SftpOpened { home, start })
}

fn verifier_status(app: &AppHandle, tab_id: &str, state: &'static str, message: Option<String>) {
    let _ = app.emit("sftp-status", SftpStatus { tab_id: tab_id.into(), state, message });
}

#[tauri::command]
pub async fn sftp_close(state: State<'_, AppState>, tab_id: String) -> AppResult<()> {
    let g = state.sftp.lock().unwrap().remove(&tab_id);
    if let Some(g) = g {
        g.close().await;
    }
    Ok(())
}

#[derive(Serialize)]
pub struct RemoteListing {
    path: String,
    entries: Vec<RemoteEntry>,
}

#[tauri::command]
pub async fn sftp_list(state: State<'_, AppState>, tab_id: String, path: String) -> AppResult<RemoteListing> {
    state.touch();
    let g = group(&state, &tab_id)?;
    let c = g.conn().await.map_err(AppError::Invalid)?;
    let real = c.realpath(&path).await.map_err(AppError::Invalid)?;
    let entries = c.list(&real).await.map_err(AppError::Invalid)?;
    Ok(RemoteListing { path: real, entries })
}

#[tauri::command]
pub async fn sftp_mkdir(state: State<'_, AppState>, tab_id: String, path: String) -> AppResult<()> {
    let g = group(&state, &tab_id)?;
    let c = g.conn().await.map_err(AppError::Invalid)?;
    if c.stat(&path).await.map_err(AppError::Invalid)?.is_some() {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands_sftp.ein_ordner_oder_eine_datei")));
    }
    c.mkdir(&path).await.map_err(AppError::Invalid)
}

#[tauri::command]
pub async fn sftp_touch(state: State<'_, AppState>, tab_id: String, path: String) -> AppResult<()> {
    let g = group(&state, &tab_id)?;
    g.conn().await.map_err(AppError::Invalid)?.touch(&path).await.map_err(AppError::Invalid)
}

#[tauri::command]
pub async fn sftp_rename(state: State<'_, AppState>, tab_id: String, from: String, to: String) -> AppResult<()> {
    let g = group(&state, &tab_id)?;
    g.conn().await.map_err(AppError::Invalid)?.rename(&from, &to, false).await.map_err(AppError::Invalid)
}

#[tauri::command]
pub async fn sftp_delete(state: State<'_, AppState>, tab_id: String, paths: Vec<String>) -> AppResult<()> {
    state.touch();
    let g = group(&state, &tab_id)?;
    let c = g.conn().await.map_err(AppError::Invalid)?;
    for p in paths {
        c.delete_recursive(&p).await.map_err(|e| AppError::Invalid(crate::i18n::trf("rust.commands_sftp.text", &[("p", p.to_string()), ("e", e.to_string())])))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn sftp_chmod(state: State<'_, AppState>, tab_id: String, paths: Vec<String>, mode: u32) -> AppResult<()> {
    let g = group(&state, &tab_id)?;
    let c = g.conn().await.map_err(AppError::Invalid)?;
    for p in paths {
        c.chmod(&p, mode).await.map_err(|e| AppError::Invalid(crate::i18n::trf("rust.commands_sftp.text", &[("p", p.to_string()), ("e", e.to_string())])))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Lokal
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn local_list(path: String) -> AppResult<LocalListing> {
    tauri::async_runtime::spawn_blocking(move || localfs::list(&path))
        .await
        .map_err(|e| AppError::Invalid(e.to_string()))?
        .map_err(AppError::Invalid)
}

#[derive(Serialize)]
pub struct LocalPlaces {
    home: String,
    drives: Vec<String>,
    downloads: String,
    desktop: String,
}

#[tauri::command]
pub fn local_places() -> LocalPlaces {
    let home = localfs::home();
    LocalPlaces {
        downloads: home.join("Downloads").to_string_lossy().into(),
        desktop: home.join("Desktop").to_string_lossy().into(),
        home: home.to_string_lossy().into(),
        drives: localfs::drives(),
    }
}

/// Für Pfade aus dem Explorer: Ordner oder Datei?
#[tauri::command]
pub fn local_is_dir(paths: Vec<String>) -> Vec<bool> {
    paths.iter().map(|p| std::path::Path::new(p).is_dir()).collect()
}

#[tauri::command]
pub fn local_mkdir(path: String) -> AppResult<()> {
    localfs::mkdir(&path).map_err(AppError::Invalid)
}

#[tauri::command]
pub fn local_touch(path: String) -> AppResult<()> {
    localfs::touch(&path).map_err(AppError::Invalid)
}

#[tauri::command]
pub fn local_rename(from: String, to: String) -> AppResult<()> {
    localfs::rename(&from, &to).map_err(AppError::Invalid)
}

#[tauri::command]
pub async fn local_delete(paths: Vec<String>) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || localfs::delete(&paths))
        .await
        .map_err(|e| AppError::Invalid(e.to_string()))?
        .map_err(AppError::Invalid)
}

// ---------------------------------------------------------------------------
// Übertragungen
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn transfer_plan(
    state: State<'_, AppState>,
    tab_id: String,
    direction: Direction,
    sources: Vec<SourceSpec>,
    dest: String,
) -> AppResult<PlanSummary> {
    state.touch();
    let g = group(&state, &tab_id)?;
    g.plan(direction, sources, dest).await.map_err(AppError::Invalid)
}

#[tauri::command]
pub async fn transfer_commit(
    state: State<'_, AppState>,
    tab_id: String,
    batch_id: String,
    decisions: HashMap<String, String>,
) -> AppResult<usize> {
    state.touch();
    let g = group(&state, &tab_id)?;
    let cfg = engine_config(&state);
    g.commit(&batch_id, decisions, cfg).await.map_err(AppError::Invalid)
}

#[tauri::command]
pub fn transfer_discard(state: State<'_, AppState>, tab_id: String, batch_id: String) -> AppResult<()> {
    group(&state, &tab_id)?.discard_plan(&batch_id);
    Ok(())
}

#[tauri::command]
pub fn transfer_cancel(state: State<'_, AppState>, tab_id: String, ids: Vec<String>) -> AppResult<()> {
    if let Some(e) = group(&state, &tab_id)?.engine_if_started() {
        e.cancel(&ids);
        e.emit();
    }
    Ok(())
}

#[tauri::command]
pub fn transfer_clear(state: State<'_, AppState>, tab_id: String) -> AppResult<()> {
    if let Some(e) = group(&state, &tab_id)?.engine_if_started() {
        e.clear_finished();
    }
    Ok(())
}

#[tauri::command]
pub fn transfer_busy(state: State<'_, AppState>, tab_id: String) -> bool {
    group(&state, &tab_id)
        .ok()
        .and_then(|g| g.engine_if_started())
        .is_some_and(|e| !e.is_idle())
}

// ---------------------------------------------------------------------------
// VS Code
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn sftp_edit(app: AppHandle, tab_id: String, path: String) -> AppResult<String> {
    let state = app.state::<AppState>();
    state.touch();
    let custom = state.settings.lock().unwrap().vscode_path.clone();
    let code = edit::find_vscode(&custom).ok_or_else(|| {
        AppError::Invalid(crate::i18n::tr("rust.vscode.nicht_gefunden"))
    })?;
    let g = group(&state, &tab_id)?;
    let events = Arc::new(TauriEdits { app: app.clone(), tab_id: tab_id.clone() });
    let local = g.edits.open(&g, &path, events).await.map_err(AppError::Invalid)?;
    edit::launch_vscode(&code, &local).map_err(AppError::Invalid)?;
    Ok(local.to_string_lossy().into())
}

#[tauri::command]
pub fn edit_decide(state: State<'_, AppState>, request_id: String, upload: bool) {
    if let Some(tx) = state.edit_waiters.lock().unwrap().remove(&request_id) {
        let _ = tx.send(upload);
    }
}

#[tauri::command]
pub fn vscode_detect(state: State<'_, AppState>) -> Option<String> {
    let custom = state.settings.lock().unwrap().vscode_path.clone();
    edit::find_vscode(&custom).map(|p| p.to_string_lossy().into())
}

// SPDX-License-Identifier: GPL-3.0-only
//! Phase 3: Mitschnitt, Snippets und Ausführung auf mehreren Servern.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Deserialize;
use tauri::{AppHandle, Manager, State};
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};
use crate::ssh::{Auth, Target};
use crate::state::{now_secs, AppState};
use crate::termlog::LogWriter;
use crate::vault::{AuthMethod, Server, Snippet, SnippetScope, VaultData};

/// Zugangsdaten eines Servers als Verbindungsziel.
pub fn target_for<'a>(d: &'a VaultData, server_id: &str) -> AppResult<(Target, &'a Server)> {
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
                .ok_or_else(|| AppError::Invalid(crate::i18n::tr("rust.commands_p3.der_ssh_key_dieses_servers")))?;
            Auth::Key { pem: Zeroizing::new(k.private_key.clone()), passphrase: k.passphrase.clone().map(Zeroizing::new) }
        }
    };
    Ok((Target { host: s.host.clone(), port: s.port, username: s.username.clone(), auth }, s))
}

// ---------------------------------------------------------------------------
// Mitschnitt
// ---------------------------------------------------------------------------

/// Ordner für Mitschnitte: eigene Einstellung oder Dokumente/Munz SSH/Logs.
pub fn log_dir(app: &AppHandle) -> PathBuf {
    let state = app.state::<AppState>();
    let custom = state.settings.lock().unwrap().log_dir.trim().to_string();
    if !custom.is_empty() {
        return PathBuf::from(custom);
    }
    app.path()
        .document_dir()
        .unwrap_or_else(|_| state.data_dir.clone())
        .join("Munz SSH")
        .join("Logs")
}

#[tauri::command]
pub fn ssh_log_start(app: AppHandle, session_id: String) -> AppResult<String> {
    let state = app.state::<AppState>();
    state.touch();
    let dir = log_dir(&app);
    let logs = state.logs.lock().unwrap();
    let entry = logs
        .get(&session_id)
        .ok_or_else(|| AppError::Invalid(crate::i18n::tr("rust.commands_p3.die_sitzung_ist_nicht_mehr")))?;
    let mut slot = entry.slot.lock().unwrap();
    if let Some(w) = slot.as_ref() {
        return Ok(w.path().to_string_lossy().into_owned());
    }
    let w = LogWriter::create(&dir, &entry.label, &entry.target)
        .map_err(|e| AppError::Invalid(crate::i18n::trf("rust.commands_p3.mitschnitt_in_nicht_moeglich", &[("v1", dir.display().to_string()), ("e", e.to_string())])))?;
    let path = w.path().to_string_lossy().into_owned();
    *slot = Some(w);
    Ok(path)
}

#[tauri::command]
pub fn ssh_log_stop(state: State<'_, AppState>, session_id: String) -> Option<String> {
    state.touch();
    let logs = state.logs.lock().unwrap();
    let entry = logs.get(&session_id)?;
    let w = entry.slot.lock().unwrap().take();
    w.map(|mut w| w.finish().to_string_lossy().into_owned())
}

#[tauri::command]
pub fn log_dir_get(app: AppHandle) -> String {
    log_dir(&app).to_string_lossy().into_owned()
}

// ---------------------------------------------------------------------------
// Snippets
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct SnippetInput {
    id: Option<String>,
    name: String,
    command: String,
    #[serde(default)]
    description: String,
    scope: SnippetScope,
}

#[tauri::command]
pub fn snippet_save(state: State<'_, AppState>, input: SnippetInput) -> AppResult<String> {
    state.touch();
    let command = input.command.trim_end().to_string();
    if command.trim().is_empty() {
        return Err(AppError::Invalid(crate::i18n::tr("rust.commands_p3.der_befehl_ist_leer")));
    }
    let name = match input.name.trim() {
        "" => command.lines().next().unwrap_or("Snippet").trim().chars().take(40).collect(),
        n => n.to_string(),
    };
    let description = input.description.trim().to_string();
    let mut out = String::new();
    state.vault.lock().unwrap().update(|d| {
        match input.id.as_ref().and_then(|id| d.snippets.iter_mut().find(|s| &s.id == id)) {
            Some(sn) => {
                sn.name = name.clone();
                sn.command = command.clone();
                sn.description = description.clone();
                sn.scope = input.scope.clone();
                out = sn.id.clone();
            }
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                d.snippets.push(Snippet {
                    id: id.clone(),
                    name: name.clone(),
                    command: command.clone(),
                    description: description.clone(),
                    scope: input.scope.clone(),
                    created_at: now_secs(),
                    last_used: None,
                    values: Default::default(),
                });
                out = id;
            }
        }
        Ok(())
    })?;
    Ok(out)
}

#[tauri::command]
pub fn snippet_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        d.snippets.retain(|s| s.id != id);
        Ok(())
    })
}

/// Werte der Platzhalter merken, pro Server und als letzter Stand ("*").
#[tauri::command]
pub fn snippet_remember(
    state: State<'_, AppState>,
    id: String,
    server_ids: Vec<String>,
    values: HashMap<String, String>,
) -> AppResult<()> {
    state.touch();
    state.vault.lock().unwrap().update(|d| {
        let sn = d
            .snippets
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.snippet")))?;
        sn.last_used = Some(now_secs());
        if !values.is_empty() {
            for sid in server_ids.iter().map(String::as_str).chain(std::iter::once("*")) {
                sn.values.insert(sid.to_string(), values.clone());
            }
        }
        Ok(())
    })
}

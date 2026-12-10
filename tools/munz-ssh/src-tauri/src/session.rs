// SPDX-License-Identifier: GPL-3.0-only
//! Verbindet den SSH-Kern mit Tauri: Events, Datenkanal, Tresor.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot};

use crate::ssh::{self, ConnectParams, HostKeyQuestion, KexInfo, SessionCmd, SessionHost};
use crate::state::{now_secs, AppState};
use crate::termlog::LogWriter;
use crate::vault::KnownHost;

#[derive(Serialize, Clone)]
pub struct StatusEvent {
    pub session_id: String,
    /// connecting | hostkey | authenticating | connected | closed | error
    pub state: &'static str,
    pub message: Option<String>,
}

/// Schlüsseltausch einer Terminal-Sitzung (für die Statusleiste).
#[derive(Serialize, Clone)]
pub struct KexEvent {
    pub session_id: String,
    #[serde(flatten)]
    pub info: KexInfo,
}

/// Warnung bei klassischem Schlüsseltausch (einmal pro Server, siehe pqc.rs).
#[derive(Serialize, Clone)]
pub struct PqcWarningEvent {
    pub host: String,
    pub port: u16,
    pub kex: String,
    pub kind: crate::pqc::Warning,
}

#[derive(Serialize, Clone)]
pub struct HostKeyPrompt {
    pub request_id: String,
    pub session_id: String,
    #[serde(flatten)]
    pub question: HostKeyQuestion,
}

/// Mitschnitt einer Sitzung. Leer, solange keiner läuft.
pub type LogSlot = Arc<Mutex<Option<LogWriter>>>;

#[derive(Serialize, Clone)]
pub struct LogEvent {
    pub session_id: String,
    /// Pfad der Datei, sobald der Mitschnitt beendet ist
    pub path: Option<String>,
    pub active: bool,
}

struct TauriHost {
    app: AppHandle,
    session_id: String,
    server_id: Option<String>,
    out: Channel<InvokeResponseBody>,
    log: LogSlot,
}

impl TauriHost {
    fn emit(&self, state: &'static str, message: Option<String>) {
        let _ = self.app.emit(
            "ssh-status",
            StatusEvent { session_id: self.session_id.clone(), state, message },
        );
    }
}

impl SessionHost for TauriHost {
    fn status(&self, state: &'static str) {
        self.emit(state, None);
    }

    fn output(&self, bytes: Vec<u8>) -> bool {
        if let Some(w) = self.log.lock().unwrap().as_mut() {
            w.feed(&bytes);
        }
        self.out.send(InvokeResponseBody::Raw(bytes)).is_ok()
    }

    fn known_host(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
        known_host(&self.app, host, port)
    }

    async fn confirm_host_key(&self, q: HostKeyQuestion) -> bool {
        ask_host_key(&self.app, &self.session_id, q).await
    }

    fn save_known_host(&self, kh: KnownHost) -> bool {
        save_known_host(&self.app, kh)
    }

    fn kex_negotiated(&self, host: &str, port: u16, info: &KexInfo) {
        let _ = self.app.emit("ssh-kex", KexEvent { session_id: self.session_id.clone(), info: info.clone() });
        record_kex(&self.app, host, port, info);
    }

    fn authenticated(&self) {
        if let Some(id) = &self.server_id {
            let state = self.app.state::<AppState>();
            let mut v = state.vault.lock().unwrap();
            let _ = v.update(|d| {
                if let Some(s) = d.servers.iter_mut().find(|s| &s.id == id) {
                    s.last_used = Some(now_secs());
                }
                Ok(())
            });
        }
    }
}

pub fn spawn(
    app: AppHandle,
    session_id: String,
    server_id: Option<String>,
    params: ConnectParams,
    out: Channel<InvokeResponseBody>,
    rx: mpsc::UnboundedReceiver<SessionCmd>,
    log: LogSlot,
) {
    let host = Arc::new(TauriHost { app: app.clone(), session_id: session_id.clone(), server_id, out, log: log.clone() });
    tauri::async_runtime::spawn(async move {
        match ssh::run(host.clone(), params, rx).await {
            Ok(msg) => host.emit("closed", Some(msg)),
            Err(msg) => host.emit("error", Some(msg)),
        }
        let state = app.state::<AppState>();
        state.sessions.lock().unwrap().remove(&session_id);
        state.logs.lock().unwrap().remove(&session_id);
        // Laufenden Mitschnitt mit der Sitzung beenden
        let finished = log.lock().unwrap().take().map(|mut w| w.finish());
        if let Some(path) = finished {
            let _ = app.emit(
                "ssh-log",
                LogEvent { session_id, path: Some(path.to_string_lossy().into_owned()), active: false },
            );
        }
    });
}

// ---------------------------------------------------------------------------
// Gemeinsame Helfer für Terminal und SFTP
// ---------------------------------------------------------------------------

pub fn known_host(app: &AppHandle, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
    let state = app.state::<AppState>();
    let v = state.vault.lock().unwrap();
    let d = v.data().map_err(|_| ())?;
    Ok(d.known_hosts
        .iter()
        .find(|k| k.host.eq_ignore_ascii_case(host) && k.port == port)
        .cloned())
}

pub async fn ask_host_key(app: &AppHandle, session_id: &str, q: HostKeyQuestion) -> bool {
    let state = app.state::<AppState>();
    let request_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = oneshot::channel();
    state.hostkey_waiters.lock().unwrap().insert(request_id.clone(), tx);
    let _ = app.emit(
        "hostkey-prompt",
        HostKeyPrompt { request_id: request_id.clone(), session_id: session_id.to_string(), question: q },
    );
    let accept = matches!(
        tokio::time::timeout(Duration::from_secs(300), rx).await,
        Ok(Ok(true))
    );
    state.hostkey_waiters.lock().unwrap().remove(&request_id);
    accept
}

pub fn save_known_host(app: &AppHandle, kh: KnownHost) -> bool {
    let state = app.state::<AppState>();
    let mut v = state.vault.lock().unwrap();
    v.update(|d| {
        d.known_hosts
            .retain(|k| !(k.host.eq_ignore_ascii_case(&kh.host) && k.port == kh.port));
        d.known_hosts.push(kh);
        Ok(())
    })
    .is_ok()
}

/// Schlüsseltausch im Tresor festhalten und bei Bedarf die Warnung auslösen.
/// Bei gesperrtem Tresor passiert nichts (Hintergrund-Verbindungen laufen weiter).
pub fn record_kex(app: &AppHandle, host: &str, port: u16, info: &KexInfo) {
    let state = app.state::<AppState>();
    let warning = {
        let mut v = state.vault.lock().unwrap();
        let Ok(d) = v.data() else { return };
        // Erst auf einer Kopie rechnen. Gespeichert wird nur, wenn sich am Stand etwas
        // ändert, nicht bei jeder Verbindung (die Zeit allein zählt nicht).
        let mut list = d.kex_hosts.clone();
        let w = crate::pqc::record(&mut list, host, port, info, now_secs());
        let strip = |l: &[crate::pqc::KexHost]| -> Vec<crate::pqc::KexHost> {
            l.iter().cloned().map(|mut e| { e.last_seen = 0; e }).collect()
        };
        if strip(&list) != strip(&d.kex_hosts) {
            let _ = v.update(|d| {
                d.kex_hosts = list;
                Ok(())
            });
        }
        w
    };
    if !info.pqc {
        log::info!("Klassischer Schlüsseltausch: {}", info.kex);
    }
    if let Some(kind) = warning {
        let _ = app.emit(
            "pqc-warning",
            PqcWarningEvent { host: host.to_string(), port, kex: info.kex.clone(), kind },
        );
    }
}

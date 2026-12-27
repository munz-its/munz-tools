// SPDX-License-Identifier: GPL-3.0-only
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot};

use crate::settings::Settings;
use crate::ssh::SessionCmd;
use crate::vault::Vault;

pub struct AppState {
    pub data_dir: PathBuf,
    pub vault: Mutex<Vault>,
    pub settings: Mutex<Settings>,
    pub last_activity: AtomicI64,
    pub sessions: Mutex<HashMap<String, mpsc::UnboundedSender<SessionCmd>>>,
    pub hostkey_waiters: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    pub sftp: Mutex<HashMap<String, std::sync::Arc<crate::group::SftpGroup>>>,
    /// Ergebnis der Windows-Hello-Prüfung, einmal pro Start
    pub hello_supported: std::sync::OnceLock<bool>,
    pub started: std::time::Instant,
    pub edit_waiters: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    /// Mitschnitt pro Terminal-Sitzung
    pub logs: Mutex<HashMap<String, SessionLog>>,
    /// Laufende Snippet-Ausführungen (zum Abbrechen)
    pub runs: Mutex<HashMap<String, Vec<tauri::async_runtime::JoinHandle<()>>>>,
}

pub struct SessionLog {
    pub slot: crate::session::LogSlot,
    pub label: String,
    pub target: String,
}

#[derive(Serialize, Clone)]
pub struct LockEvent {
    pub reason: &'static str,
}

pub fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

impl AppState {
    pub fn new(data_dir: PathBuf, vault: Vault, settings: Settings) -> Self {
        Self {
            data_dir,
            vault: Mutex::new(vault),
            settings: Mutex::new(settings),
            last_activity: AtomicI64::new(now_secs()),
            sessions: Mutex::new(HashMap::new()),
            hostkey_waiters: Mutex::new(HashMap::new()),
            sftp: Mutex::new(HashMap::new()),
            edit_waiters: Mutex::new(HashMap::new()),
            logs: Mutex::new(HashMap::new()),
            runs: Mutex::new(HashMap::new()),
            hello_supported: std::sync::OnceLock::new(),
            started: std::time::Instant::now(),
        }
    }

    pub fn touch(&self) {
        self.last_activity.store(now_secs(), Ordering::Relaxed);
    }

    /// Läuft gerade eine Aufgabe, die eine Sperre abbrechen würde?
    /// Übertragungen, Ordner-Syncs und Befehlsläufe. Offene Terminals und Tabs zählen nicht.
    pub fn tasks_running(&self) -> bool {
        let groups: Vec<_> = self.sftp.lock().unwrap().values().cloned().collect();
        if groups.iter().any(|g| g.engine_if_started().is_some_and(|e| !e.is_idle())) {
            return true;
        }
        if self.runs.lock().unwrap().values().any(|hs| hs.iter().any(|h| !h.inner().is_finished())) {
            return true;
        }
        crate::sync::any_running()
    }
}

/// Windows wurde gesperrt, während eine Aufgabe lief: Zeitpunkt, 0 = nichts vorgemerkt.
static WIN_LOCK_PENDING: AtomicI64 = AtomicI64::new(0);
/// Sperre wegen laufender Aufgabe aufgeschoben (nur für das Protokoll)
static DEFERRED: AtomicBool = AtomicBool::new(false);

fn defer_note(reason: &str) {
    if !DEFERRED.swap(true, Ordering::SeqCst) {
        log::info!("Automatische Sperre ({reason}) aufgeschoben, bis laufende Aufgaben fertig sind");
    }
}

/// Tresor sperren und die Oberfläche informieren. SSH-Sitzungen laufen weiter.
pub fn lock_vault(app: &AppHandle, reason: &'static str) {
    let state = app.state::<AppState>();
    let was_unlocked = {
        let mut v = state.vault.lock().unwrap();
        let was = v.is_unlocked();
        v.lock();
        crate::export::import_discard();
        crate::creds::forget_all();
        was
    };
    // Offene Host-Key-Rückfragen ablehnen, sie brauchen den entsperrten Tresor.
    for (_, tx) in state.hostkey_waiters.lock().unwrap().drain() {
        let _ = tx.send(false);
    }
    if was_unlocked {
        let _ = app.emit("vault-locked", LockEvent { reason });
    }
}

/// Prüft regelmäßig auf Inaktivität und auf eine Windows-Sperre.
pub fn spawn_watchers(app: AppHandle) {
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let state = a.state::<AppState>();
            let unlocked = state.vault.lock().unwrap().is_unlocked();
            if !unlocked {
                WIN_LOCK_PENDING.store(0, Ordering::SeqCst);
                DEFERRED.store(false, Ordering::SeqCst);
                continue;
            }
            // Während Übertragungen, Syncs oder Befehlsläufen wird nicht gesperrt, danach sofort
            let busy = state.tasks_running();
            let pending = WIN_LOCK_PENDING.load(Ordering::SeqCst);
            if pending != 0 {
                if state.last_activity.load(Ordering::Relaxed) > pending {
                    // Nutzer ist zurück und arbeitet wieder: Vormerkung verfällt
                    WIN_LOCK_PENDING.store(0, Ordering::SeqCst);
                } else if busy {
                    defer_note("windows");
                    continue;
                } else {
                    WIN_LOCK_PENDING.store(0, Ordering::SeqCst);
                    DEFERRED.store(false, Ordering::SeqCst);
                    lock_vault(&a, "windows");
                    continue;
                }
            }
            let limit = state.settings.lock().unwrap().lock_minutes as i64 * 60;
            // 0 = nie automatisch sperren (Windows-Sperre gilt weiter)
            if limit == 0 {
                continue;
            }
            let idle = now_secs() - state.last_activity.load(Ordering::Relaxed);
            if idle >= limit {
                if busy {
                    defer_note("inactivity");
                    continue;
                }
                DEFERRED.store(false, Ordering::SeqCst);
                lock_vault(&a, "inactivity");
            }
        }
    });

    #[cfg(windows)]
    {
        let a = app.clone();
        std::thread::spawn(move || {
            let mut was_locked = false;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                let locked = crate::winlock::session_locked().unwrap_or(false);
                if locked && !was_locked {
                    if a.state::<AppState>().tasks_running() {
                        // Erst nach dem Ende der laufenden Aufgaben sperren (Prüfung alle 5 s oben)
                        WIN_LOCK_PENDING.store(now_secs(), Ordering::SeqCst);
                    } else {
                        lock_vault(&a, "windows");
                    }
                }
                was_locked = locked;
            }
        });
    }
}

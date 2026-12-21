// SPDX-License-Identifier: GPL-3.0-only
//! Snippets im Hintergrund auf mehreren Servern ausführen.
//! Pro Server eine eigene Verbindung, die Ausgabe kommt als Event zurück.

use std::sync::Arc;
use std::time::{Duration, Instant};

use russh::ChannelMsg;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Semaphore;

use crate::commands_p3::target_for;
use crate::error::{AppError, AppResult};
use crate::session;
use crate::ssh::{self, HostKeyQuestion, SessionHost, Target};
use crate::state::AppState;
use crate::vault::KnownHost;

/// Gleichzeitige Verbindungen einer Ausführung.
const PARALLEL: usize = 8;
/// Höchstens so viel Ausgabe pro Server (der Rest wird abgeschnitten).
const MAX_OUTPUT: usize = 512 * 1024;

#[derive(Deserialize)]
pub struct ExecJob {
    server_id: String,
    command: String,
}

#[derive(Serialize, Clone)]
pub struct ExecEvent {
    pub run_id: String,
    pub server_id: String,
    /// connecting | hostkey | authenticating | running | done | failed
    pub state: &'static str,
    /// Neue Ausgabe seit dem letzten Event
    pub output: Option<String>,
    pub exit_code: Option<u32>,
    pub error: Option<String>,
    pub ms: u64,
}

struct ExecHost {
    app: AppHandle,
    run_id: String,
    server_id: String,
    started: Instant,
}

impl ExecHost {
    fn emit(&self, state: &'static str, output: Option<String>, exit_code: Option<u32>, error: Option<String>) {
        let _ = self.app.emit(
            "exec-event",
            ExecEvent {
                run_id: self.run_id.clone(),
                server_id: self.server_id.clone(),
                state,
                output,
                exit_code,
                error,
                ms: self.started.elapsed().as_millis() as u64,
            },
        );
    }
}

impl SessionHost for ExecHost {
    fn status(&self, state: &'static str) {
        self.emit(state, None, None, None);
    }
    fn output(&self, _bytes: Vec<u8>) -> bool {
        true
    }
    fn known_host(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
        session::known_host(&self.app, host, port)
    }
    async fn confirm_host_key(&self, q: HostKeyQuestion) -> bool {
        session::ask_host_key(&self.app, &format!("{}:{}", self.run_id, self.server_id), q).await
    }
    fn save_known_host(&self, kh: KnownHost, expected: Option<&str>) -> bool {
        session::save_known_host(&self.app, kh, expected)
    }
    fn kex_negotiated(&self, host: &str, port: u16, info: &crate::ssh::KexInfo) {
        session::record_kex(&self.app, host, port, info);
    }
    fn authenticated(&self) {}
}

async fn run_one(host: Arc<ExecHost>, target: Target, command: String) {
    host.emit("connecting", None, None, None);
    let handle = match ssh::connect(host.clone(), &target).await {
        Ok(h) => h,
        Err(e) => return host.emit("failed", None, None, Some(e)),
    };
    drop(target);
    let mut ch = match handle.channel_open_session().await {
        Ok(c) => c,
        Err(e) => return host.emit("failed", None, None, Some(ssh::ssh_err(e))),
    };
    if let Err(e) = ch.exec(true, command.as_bytes()).await {
        return host.emit("failed", None, None, Some(ssh::ssh_err(e)));
    }
    host.emit("running", None, None, None);

    let mut buf: Vec<u8> = Vec::new();
    let mut total = 0usize;
    let mut cut = false;
    let mut code = None;
    let mut last = Instant::now();
    let flush = |buf: &mut Vec<u8>, host: &ExecHost| {
        if !buf.is_empty() {
            // Nur vollständige UTF-8-Zeichen senden
            let valid = match std::str::from_utf8(buf) {
                Ok(_) => buf.len(),
                Err(e) if e.error_len().is_none() => e.valid_up_to(),
                Err(_) => buf.len(),
            };
            let rest = buf.split_off(valid);
            let text = String::from_utf8_lossy(buf).into_owned();
            *buf = rest;
            host.emit("running", Some(text), None, None);
        }
    };
    loop {
        let msg = tokio::time::timeout(Duration::from_millis(150), ch.wait()).await;
        match msg {
            Err(_) => {}
            Ok(None) => break,
            Ok(Some(ChannelMsg::Data { data })) | Ok(Some(ChannelMsg::ExtendedData { data, .. })) => {
                if total < MAX_OUTPUT {
                    let take = data.len().min(MAX_OUTPUT - total);
                    buf.extend_from_slice(&data[..take]);
                    total += take;
                    if take < data.len() {
                        cut = true;
                    }
                } else {
                    cut = true;
                }
            }
            Ok(Some(ChannelMsg::ExitStatus { exit_status })) => code = Some(exit_status),
            Ok(Some(ChannelMsg::Close)) => break,
            Ok(Some(_)) => {}
        }
        if last.elapsed() >= Duration::from_millis(120) {
            flush(&mut buf, &host);
            last = Instant::now();
        }
    }
    if !buf.is_empty() {
        let text = String::from_utf8_lossy(&buf).into_owned();
        host.emit("running", Some(text), None, None);
    }
    if cut {
        host.emit("running", Some("\n[Ausgabe nach 512 KB abgeschnitten]\n".into()), None, None);
    }
    let _ = handle.disconnect(russh::Disconnect::ByApplication, "", "de").await;
    match code {
        Some(c) => host.emit("done", None, Some(c), None),
        None => host.emit("failed", None, None, Some(crate::i18n::tr("rust.exec.der_server_hat_keinen_exit"))),
    }
}

/// Höchstzahl gleichzeitiger Verbindungen aller Ausführungen zusammen (F-10).
const PARALLEL_TOTAL: usize = 16;

fn global_limit() -> &'static Semaphore {
    static S: std::sync::OnceLock<Semaphore> = std::sync::OnceLock::new();
    S.get_or_init(|| Semaphore::new(PARALLEL_TOTAL))
}

/// Führt `job` aus, sobald die Grenze dieser Ausführung und die Grenze über alle
/// Ausführungen (F-10) es erlauben.
async fn limited(run: Arc<Semaphore>, job: impl std::future::Future<Output = ()>) {
    let Ok(_run) = run.acquire_owned().await else { return };
    let Ok(_all) = global_limit().acquire().await else { return };
    job.await;
}

#[tauri::command]
pub fn exec_run(app: AppHandle, run_id: String, jobs: Vec<ExecJob>) -> AppResult<()> {
    let state = app.state::<AppState>();
    state.touch();
    if jobs.is_empty() {
        return Err(AppError::Invalid(crate::i18n::tr("rust.exec.kein_server_ausgewaehlt")));
    }
    // Zugangsdaten jetzt lesen, der Tresor kann später gesperrt werden
    let targets: Vec<(String, Target, String)> = {
        let v = state.vault.lock().unwrap();
        let d = v.data()?;
        jobs.into_iter()
            .map(|j| target_for(d, &j.server_id).map(|(t, _)| (j.server_id, t, j.command)))
            .collect::<AppResult<_>>()?
    };
    // Sperre über die ganze Anlage, damit kein zweiter Aufruf dazwischen dieselbe ID belegt
    let mut runs = state.runs.lock().unwrap();
    runs.retain(|_, hs| hs.iter().any(|h| !h.inner().is_finished()));
    // F-11: Eine noch laufende Ausführung wird nie verdrängt, sonst wäre sie nicht mehr abbrechbar
    if runs.contains_key(&run_id) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.exec.laeuft_schon")));
    }
    let sem = Arc::new(Semaphore::new(PARALLEL));
    let started = Instant::now();
    let mut handles = Vec::new();
    for (server_id, target, command) in targets {
        let host = Arc::new(ExecHost { app: app.clone(), run_id: run_id.clone(), server_id, started });
        let sem = sem.clone();
        handles.push(tauri::async_runtime::spawn(limited(sem, run_one(host, target, command))));
    }
    runs.insert(run_id, handles);
    Ok(())
}

/// Laufende Ausführung abbrechen. Offene Verbindungen werden geschlossen.
#[tauri::command]
pub fn exec_cancel(state: State<'_, AppState>, run_id: String) {
    if let Some(hs) = state.runs.lock().unwrap().remove(&run_id) {
        for h in hs {
            h.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::tests::{port, pw};

    /// Führt einen Befehl über dieselbe Logik aus, ohne Tauri.
    #[tokio::test]
    async fn exec_collects_output_and_exit_code() {
        let Some(port) = port() else { return };
        let t = Target { host: "127.0.0.1".into(), port, username: "tester".into(), auth: pw("Geheim-123!") };
        let h = crate::ssh::tests::TestHost::new(true, vec![]);
        let handle = ssh::connect(h, &t).await.unwrap();
        let mut ch = handle.channel_open_session().await.unwrap();
        ch.exec(true, "echo grüß; echo fehler >&2; exit 3").await.unwrap();
        let mut out = Vec::new();
        let mut code = None;
        while let Some(m) = ch.wait().await {
            match m {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => out.extend_from_slice(&data),
                ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("grüß") && text.contains("fehler"));
        assert_eq!(code, Some(3));
    }
}

#[cfg(test)]
mod limit_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// F-10: Mehrere Ausführungen zusammen überschreiten die Gesamtgrenze nicht.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn global_limit_across_runs() {
        let now = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut hs = Vec::new();
        for _ in 0..4 {
            let sem = Arc::new(Semaphore::new(PARALLEL));
            for _ in 0..PARALLEL {
                let (now, peak) = (now.clone(), peak.clone());
                hs.push(tokio::spawn(limited(sem.clone(), async move {
                    let n = now.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(n, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    now.fetch_sub(1, Ordering::SeqCst);
                })));
            }
        }
        for h in hs {
            h.await.unwrap();
        }
        let p = peak.load(Ordering::SeqCst);
        assert!(p <= PARALLEL_TOTAL, "{p} gleichzeitig");
        assert!(p > PARALLEL, "Grenze pro Ausführung allein hätte {PARALLEL} ergeben, gemessen {p}");
    }
}

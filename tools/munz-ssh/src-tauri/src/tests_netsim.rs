// SPDX-License-Identifier: GPL-3.0-only
//! Tests mit nachgebildeter Leitung: ein TCP-Proxy vor dem lokalen OpenSSH-Testserver.
//! Er drosselt die Bandbreite (alle Verbindungen teilen sich eine Leitung, wie DSL)
//! und kann Verbindungen nach einer Datenmenge hart trennen.
//! Laufen nur mit MUNZ_TEST_SSH_PORT (siehe scripts/test-sshd.sh).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rand::RngCore;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

use crate::group::SftpGroup;
use crate::sftp::{BoxFut, Verifier};
use crate::ssh::{Auth, HostKeyQuestion, Target};
use crate::transfer::{Direction, EngineConfig, JobState, ProgressSink, Snapshot, SourceSpec};
use crate::vault::KnownHost;

struct TestVerifier;
impl Verifier for TestVerifier {
    fn status(&self, _s: &'static str) {}
    fn known(&self, _h: &str, _p: u16) -> Result<Option<KnownHost>, ()> {
        Ok(None)
    }
    fn confirm(&self, _q: HostKeyQuestion) -> BoxFut<'_, bool> {
        Box::pin(async { true })
    }
    fn save(&self, _kh: KnownHost, _expected: Option<&str>) -> bool {
        true
    }
}

#[derive(Default)]
pub struct TestSink {
    last: Mutex<Snapshot>,
}
impl ProgressSink for TestSink {
    fn progress(&self, snap: Snapshot) {
        *self.last.lock().unwrap() = snap;
    }
}

fn port() -> Option<u16> {
    std::env::var("MUNZ_TEST_SSH_PORT").ok().and_then(|p| p.parse().ok())
}

/// Gemeinsame Leitung in eine Richtung: Token-Bucket mit `rate` Byte pro Sekunde.
struct Line {
    rate: f64,
    state: tokio::sync::Mutex<(f64, Instant)>,
}

impl Line {
    fn new(rate: u64) -> Arc<Self> {
        Arc::new(Self { rate: rate as f64, state: tokio::sync::Mutex::new((0.0, Instant::now())) })
    }
    async fn take(&self, n: usize) {
        let mut s = self.state.lock().await;
        let now = Instant::now();
        // Höchstens 50 ms Guthaben ansparen, sonst gäbe es Spitzen über der Rate
        s.0 = (s.0 + now.duration_since(s.1).as_secs_f64() * self.rate).min(self.rate * 0.05);
        s.1 = now;
        s.0 -= n as f64;
        if s.0 < 0.0 {
            let wait = Duration::from_secs_f64(-s.0 / self.rate);
            tokio::time::sleep(wait).await;
        }
    }
}

pub struct Proxy {
    pub port: u16,
    /// Gesamtzahl Bytes Server -> Client
    pub down_bytes: Arc<AtomicU64>,
    /// Gesamtzahl Bytes Client -> Server
    pub up_bytes: Arc<AtomicU64>,
    /// Nächste Verbindung nach so vielen Bytes (beide Richtungen) hart trennen, 0 = nie
    pub cut_after: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Proxy starten. `down`/`up`: Byte pro Sekunde der gemeinsamen Leitung.
pub async fn proxy(target_port: u16, down: u64, up: u64) -> Proxy {
    proxy_with_delay(target_port, down, up, Duration::ZERO).await
}

/// Wie `proxy`, zusätzlich `delay` Laufzeit pro Richtung (Ping = 2 × delay).
pub async fn proxy_with_delay(target_port: u16, down: u64, up: u64, delay: Duration) -> Proxy {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let down_line = Line::new(down);
    let up_line = Line::new(up);
    let down_bytes = Arc::new(AtomicU64::new(0));
    let up_bytes = Arc::new(AtomicU64::new(0));
    let cut_after = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let p = Proxy { port, down_bytes: down_bytes.clone(), up_bytes: up_bytes.clone(), cut_after: cut_after.clone(), stop: stop.clone() };
    tokio::spawn(async move {
        loop {
            let Ok((client, _)) = listener.accept().await else { break };
            if stop.load(Ordering::SeqCst) {
                break;
            }
            let Ok(server) = TcpStream::connect(("127.0.0.1", target_port)).await else { continue };
            let _ = client.set_nodelay(true);
            let _ = server.set_nodelay(true);
            // Trennen gilt jeweils für eine Verbindung, danach wieder aus
            let cut = cut_after.swap(0, Ordering::SeqCst);
            let conn_bytes = Arc::new(AtomicU64::new(0));
            let killed = Arc::new(tokio::sync::Notify::new());
            let (cr, cw) = client.into_split();
            let (sr, sw) = server.into_split();
            tokio::spawn(pump(cr, sw, up_line.clone(), up_bytes.clone(), conn_bytes.clone(), cut, killed.clone(), stop.clone(), delay));
            tokio::spawn(pump(sr, cw, down_line.clone(), down_bytes.clone(), conn_bytes, cut, killed, stop.clone(), delay));
        }
    });
    p
}

#[allow(clippy::too_many_arguments)]
async fn pump(
    mut r: tokio::net::tcp::OwnedReadHalf,
    mut w: tokio::net::tcp::OwnedWriteHalf,
    line: Arc<Line>,
    total: Arc<AtomicU64>,
    conn_bytes: Arc<AtomicU64>,
    cut: u64,
    killed: Arc<tokio::sync::Notify>,
    stop: Arc<AtomicBool>,
    delay: Duration,
) {
    // Lesen und Schreiben getrennt: die Laufzeit verzögert, ohne das Tempo zu senken
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    let k2 = killed.clone();
    let reader = tokio::spawn(async move {
        let mut buf = vec![0u8; 8 * 1024];
        loop {
            let n = tokio::select! {
                r = r.read(&mut buf) => match r { Ok(0) | Err(_) => break, Ok(n) => n },
                _ = k2.notified() => break,
            };
            if tx.send((Instant::now() + delay, buf[..n].to_vec())).is_err() {
                break;
            }
        }
    });
    loop {
        let item = tokio::select! {
            i = rx.recv() => match i { Some(i) => i, None => break },
            _ = killed.notified() => break,
        };
        if stop.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep_until(item.0.into()).await;
        let n = item.1.len();
        line.take(n).await;
        if w.write_all(&item.1).await.is_err() {
            break;
        }
        total.fetch_add(n as u64, Ordering::Relaxed);
        let sofar = conn_bytes.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
        if cut > 0 && sofar >= cut {
            killed.notify_waiters();
            break;
        }
    }
    reader.abort();
    let _ = w.shutdown().await;
    killed.notify_waiters();
}

fn target(port: u16) -> Target {
    Target {
        host: "127.0.0.1".into(),
        port,
        username: "tester".into(),
        auth: Auth::Password(Zeroizing::new("Geheim-123!".into())),
    }
}

pub fn group_on(port: u16) -> (Arc<SftpGroup>, Arc<TestSink>) {
    let (g, sink, _) = group_with_creds(port);
    (g, sink)
}

fn group_with_creds(port: u16) -> (Arc<SftpGroup>, Arc<TestSink>, Arc<crate::creds::Creds>) {
    let sink = Arc::new(TestSink::default());
    let creds = crate::creds::Creds::fixed(target(port));
    let g = SftpGroup::new(uuid::Uuid::new_v4().to_string(), creds.clone(), Arc::new(TestVerifier), sink.clone());
    (g, sink, creds)
}

fn job_view(g: &SftpGroup, name: &str) -> crate::transfer::JobView {
    g.engine_if_started().unwrap().snapshot().jobs.into_iter().find(|j| j.name == name).unwrap()
}

fn random_file(path: &std::path::Path, size: usize) {
    let mut data = vec![0u8; size];
    rand::thread_rng().fill_bytes(&mut data);
    std::fs::write(path, data).unwrap();
}

async fn wait_idle_for(g: &SftpGroup, secs: u64) {
    for _ in 0..secs * 10 {
        if g.engine_if_started().is_some_and(|e| e.is_idle()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("Engine wurde nicht fertig");
}

/// Datei direkt auf dem Testserver ablegen (schnell, ohne Proxy).
async fn put_direct(local: &std::path::Path, remote_dir: &str) {
    let (g, _) = group_on(port().unwrap());
    let c = g.conn().await.unwrap();
    c.mkdir_p(remote_dir).await.unwrap();
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: local.to_string_lossy().into(), recursive: false }], remote_dir.to_string())
        .await
        .unwrap();
    g.commit(&plan.batch_id, HashMap::new(), EngineConfig { auto: false, max_conns: 4, split_bytes: 1 << 40, chunk_bytes: 1 << 30, verify: false })
        .await
        .unwrap();
    wait_idle_for(&g, 60).await;
    g.close().await;
}

async fn cleanup(dir: &str) {
    let (g, _) = group_on(port().unwrap());
    let c = g.conn().await.unwrap();
    let _ = c.delete_recursive(dir).await;
    g.close().await;
}

/// Langsame Leitung (256 KiB/s geteilt, ca. 2 Mbit/s) mit 8 Verbindungen.
/// Bis 2.0.1 liefen hier Anfragen ins 60-s-Zeitlimit und der Download scheiterte.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netsim_slow_line_download_does_not_abort() {
    let Some(p) = port() else { return };
    let src = tempfile::tempdir().unwrap();
    let f = src.path().join("langsam.bin");
    random_file(&f, 20 * 1024 * 1024);
    let dir = format!("/home/tester/netsim-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    put_direct(&f, &dir).await;

    let px = proxy(p, 256 * 1024, 256 * 1024).await;
    let (g, sink) = group_on(px.port);
    g.conn().await.unwrap();
    let back = tempfile::tempdir().unwrap();
    let plan = g
        .plan(
            Direction::Down,
            vec![SourceSpec { path: format!("{dir}/langsam.bin"), recursive: false }],
            back.path().to_string_lossy().into(),
        )
        .await
        .unwrap();
    let cfg = EngineConfig { auto: false, max_conns: 8, split_bytes: 8 * 1024 * 1024, chunk_bytes: 2560 * 1024, verify: true };
    let t = Instant::now();
    g.commit(&plan.batch_id, HashMap::new(), cfg).await.unwrap();
    wait_idle_for(&g, 400).await;
    let secs = t.elapsed().as_secs_f64();
    let _ = sink;
    let job = job_view(&g, "langsam.bin");
    eprintln!(
        "Download 20 MiB über 256 KiB/s: {secs:.0} s, Zustand {:?}, Fehler {:?}, Bytes über die Leitung {}",
        job.state,
        job.error,
        px.down_bytes.load(Ordering::Relaxed)
    );
    g.close().await;
    cleanup(&dir).await;
    assert_eq!(job.state, JobState::Done, "Fehler: {:?}", job.error);
    assert_eq!(std::fs::read(back.path().join("langsam.bin")).unwrap(), std::fs::read(&f).unwrap());
}

/// Upload über eine langsame Leitung mit 8 Verbindungen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netsim_slow_line_upload_does_not_abort() {
    let Some(p) = port() else { return };
    let src = tempfile::tempdir().unwrap();
    let f = src.path().join("hoch.bin");
    random_file(&f, 12 * 1024 * 1024);
    let dir = format!("/home/tester/netsim-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    cleanup(&dir).await;
    {
        let (g, _) = group_on(p);
        g.conn().await.unwrap().mkdir_p(&dir).await.unwrap();
        g.close().await;
    }
    let px = proxy(p, 256 * 1024, 256 * 1024).await;
    let (g, _) = group_on(px.port);
    g.conn().await.unwrap();
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: f.to_string_lossy().into(), recursive: false }], dir.clone())
        .await
        .unwrap();
    let cfg = EngineConfig { auto: false, max_conns: 8, split_bytes: 4 * 1024 * 1024, chunk_bytes: 1536 * 1024, verify: true };
    let t = Instant::now();
    g.commit(&plan.batch_id, HashMap::new(), cfg).await.unwrap();
    wait_idle_for(&g, 400).await;
    let job = job_view(&g, "hoch.bin");
    eprintln!(
        "Upload 12 MiB über 256 KiB/s: {:.0} s, Zustand {:?}, Fehler {:?}, Bytes über die Leitung {}",
        t.elapsed().as_secs_f64(),
        job.state,
        job.error,
        px.up_bytes.load(Ordering::Relaxed)
    );
    let c = g.conn().await.unwrap();
    let ok = c.sha256(&format!("{dir}/hoch.bin"), 0).await.unwrap() == Some(crate::transfer::sha256_file(&f).unwrap());
    g.close().await;
    cleanup(&dir).await;
    assert_eq!(job.state, JobState::Done, "Fehler: {:?}", job.error);
    assert!(ok, "Inhalt auf dem Server weicht ab");
}

/// Verbindung reißt mitten in der Übertragung ab: es geht an der bestätigten Stelle weiter.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netsim_resume_after_connection_cut() {
    let Some(p) = port() else { return };
    let src = tempfile::tempdir().unwrap();
    let f = src.path().join("abriss.bin");
    random_file(&f, 8 * 1024 * 1024);
    let dir = format!("/home/tester/netsim-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    put_direct(&f, &dir).await;
    let px = proxy(p, 1 << 30, 1 << 30).await;
    // Nur eine Verbindung, nicht teilen: ohne Fortsetzen würde alles neu übertragen
    let one = EngineConfig { auto: false, max_conns: 1, split_bytes: 1 << 40, chunk_bytes: 1 << 30, verify: true };

    // Download
    let (g, _) = group_on(px.port);
    g.conn().await.unwrap();
    let back = tempfile::tempdir().unwrap();
    let plan = g
        .plan(Direction::Down, vec![SourceSpec { path: format!("{dir}/abriss.bin"), recursive: false }], back.path().to_string_lossy().into())
        .await
        .unwrap();
    let before = px.down_bytes.load(Ordering::Relaxed);
    px.cut_after.store(3 * 1024 * 1024, Ordering::SeqCst);
    g.commit(&plan.batch_id, HashMap::new(), one.clone()).await.unwrap();
    wait_idle_for(&g, 120).await;
    let job = job_view(&g, "abriss.bin");
    let moved = px.down_bytes.load(Ordering::Relaxed) - before;
    eprintln!("Download mit Abriss: {:?}, {} Wiederholungen, {moved} Bytes", job.state, job.retries);
    assert_eq!(job.state, JobState::Done, "Fehler: {:?}", job.error);
    assert!(job.retries >= 1);
    assert!(moved < 11 * 1024 * 1024, "zu viel neu übertragen: {moved}");
    assert_eq!(std::fs::read(back.path().join("abriss.bin")).unwrap(), std::fs::read(&f).unwrap());

    // Upload unter neuem Namen, mit neuer Gruppe, damit der Abriss den neuen Worker trifft
    g.close().await;
    let (g, _) = group_on(px.port);
    g.conn().await.unwrap();
    let f2 = src.path().join("abriss2.bin");
    std::fs::copy(&f, &f2).unwrap();
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: f2.to_string_lossy().into(), recursive: false }], dir.clone())
        .await
        .unwrap();
    let before = px.up_bytes.load(Ordering::Relaxed);
    px.cut_after.store(3 * 1024 * 1024, Ordering::SeqCst);
    g.commit(&plan.batch_id, HashMap::new(), one).await.unwrap();
    wait_idle_for(&g, 120).await;
    let job = job_view(&g, "abriss2.bin");
    let moved = px.up_bytes.load(Ordering::Relaxed) - before;
    eprintln!("Upload mit Abriss: {:?}, {} Wiederholungen, {moved} Bytes", job.state, job.retries);
    let c = g.conn().await.unwrap();
    let remote = c.sha256(&format!("{dir}/abriss2.bin"), 0).await.unwrap();
    g.close().await;
    cleanup(&dir).await;
    assert_eq!(job.state, JobState::Done, "Fehler: {:?}", job.error);
    assert!(job.retries >= 1);
    assert!(moved < 11 * 1024 * 1024, "zu viel neu übertragen: {moved}");
    assert_eq!(remote, Some(crate::transfer::sha256_file(&f).unwrap()));
}

/// Kleine Dateien, die während einer großen Übertragung dazukommen, warten nicht auf sie.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netsim_small_files_do_not_wait_for_big_one() {
    let Some(p) = port() else { return };
    let src = tempfile::tempdir().unwrap();
    let big = src.path().join("gross.bin");
    random_file(&big, 16 * 1024 * 1024);
    let small = src.path().join("klein");
    std::fs::create_dir(&small).unwrap();
    for i in 0..20 {
        random_file(&small.join(format!("k{i}.txt")), 2000);
    }
    let dir = format!("/home/tester/netsim-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    {
        let (g, _) = group_on(p);
        g.conn().await.unwrap().mkdir_p(&dir).await.unwrap();
        g.close().await;
    }
    let px = proxy(p, 512 * 1024, 512 * 1024).await;
    let (g, _) = group_on(px.port);
    g.conn().await.unwrap();
    let cfg = EngineConfig { auto: false, max_conns: 8, split_bytes: 8 * 1024 * 1024, chunk_bytes: 2 * 1024 * 1024, verify: true };
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: big.to_string_lossy().into(), recursive: false }], dir.clone())
        .await
        .unwrap();
    g.commit(&plan.batch_id, HashMap::new(), cfg.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: small.to_string_lossy().into(), recursive: true }], dir.clone())
        .await
        .unwrap();
    g.commit(&plan.batch_id, HashMap::new(), cfg).await.unwrap();
    // Die kleinen Dateien sind fertig, solange die große noch läuft
    let mut small_done_while_big_running = false;
    for _ in 0..600 {
        let snap = g.engine_if_started().unwrap().snapshot();
        let smalls = snap.jobs.iter().filter(|j| j.name.starts_with('k')).collect::<Vec<_>>();
        let big_job = snap.jobs.iter().find(|j| j.name == "gross.bin").unwrap();
        if smalls.len() == 20 && smalls.iter().all(|j| j.state == JobState::Done) {
            small_done_while_big_running = big_job.state != JobState::Done;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    wait_idle_for(&g, 300).await;
    let big_job = job_view(&g, "gross.bin");
    g.close().await;
    cleanup(&dir).await;
    assert!(small_done_while_big_running, "kleine Dateien haben auf die große gewartet");
    assert_eq!(big_job.state, JobState::Done, "Fehler: {:?}", big_job.error);
}

/// Tresor gesperrt: die Warteschlange pausiert und läuft nach dem Entsperren weiter.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netsim_locked_vault_pauses_queue() {
    let Some(p) = port() else { return };
    let src = tempfile::tempdir().unwrap();
    let f = src.path().join("pause.bin");
    random_file(&f, 1024 * 1024);
    let dir = format!("/home/tester/netsim-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    put_direct(&f, &dir).await;
    let (g, _, creds) = group_with_creds(p);
    g.conn().await.unwrap();
    let back = tempfile::tempdir().unwrap();
    let plan = g
        .plan(Direction::Down, vec![SourceSpec { path: format!("{dir}/pause.bin"), recursive: false }], back.path().to_string_lossy().into())
        .await
        .unwrap();
    creds.forget_for_test();
    g.commit(&plan.batch_id, HashMap::new(), EngineConfig { auto: false, max_conns: 2, split_bytes: 1 << 40, chunk_bytes: 1 << 30, verify: true })
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    let snap = g.engine_if_started().unwrap().snapshot();
    assert!(snap.paused, "nicht pausiert");
    assert_eq!(snap.failed, 0);
    creds.restore_for_test(target(p));
    wait_idle_for(&g, 60).await;
    let job = job_view(&g, "pause.bin");
    assert!(!g.engine_if_started().unwrap().snapshot().paused);
    g.close().await;
    cleanup(&dir).await;
    assert_eq!(job.state, JobState::Done, "Fehler: {:?}", job.error);
}

/// Befehle schließen die Eingabe (kein Hängen bei erzwungenem Befehl) und haben ein Zeitlimit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netsim_exec_sends_eof_and_times_out() {
    let Some(p) = port() else { return };
    let (g, _) = group_on(p);
    let c = g.conn().await.unwrap();
    // cat wartet auf Eingabe, wie ein erzwungener SFTP-Server. Mit EOF endet es sofort.
    let t = Instant::now();
    let (code, out) = c.exec_timeout("cat", Duration::from_secs(10)).await.unwrap();
    assert_eq!(code, Some(0));
    assert!(out.is_empty());
    assert!(t.elapsed() < Duration::from_secs(5));
    let t = Instant::now();
    assert!(c.exec_timeout("sleep 30", Duration::from_secs(2)).await.is_err());
    assert!(t.elapsed() < Duration::from_secs(6));
    // Verbindung bleibt nutzbar
    assert_eq!(c.exec("echo ok").await.unwrap().1.trim(), "ok");
    g.close().await;
}

/// Viele kleine Dateien über eine Leitung mit 60 ms Ping: Eine Verbindung überträgt
/// mehrere Dateien gleichzeitig, statt auf jede Antwort einzeln zu warten.
/// Nacheinander wären es bei 2 Verbindungen rund 300 / 2 × 5 × 60 ms = 45 s allein an Wartezeit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netsim_many_small_files_with_latency() {
    let Some(p) = port() else { return };
    let src = tempfile::tempdir().unwrap();
    let small = src.path().join("viele");
    std::fs::create_dir(&small).unwrap();
    for i in 0..300 {
        random_file(&small.join(format!("d{i}.txt")), 1500);
    }
    let dir = format!("/home/tester/netsim-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    {
        let (g, _) = group_on(p);
        g.conn().await.unwrap().mkdir_p(&dir).await.unwrap();
        g.close().await;
    }
    let px = proxy_with_delay(p, 1 << 30, 1 << 30, Duration::from_millis(30)).await;
    let (g, _) = group_on(px.port);
    g.conn().await.unwrap();
    let cfg = EngineConfig { auto: false, max_conns: 2, split_bytes: 1 << 40, chunk_bytes: 1 << 30, verify: true };
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: small.to_string_lossy().into(), recursive: true }], dir.clone())
        .await
        .unwrap();
    let t = Instant::now();
    g.commit(&plan.batch_id, HashMap::new(), cfg.clone()).await.unwrap();
    wait_idle_for(&g, 120).await;
    let up = t.elapsed().as_secs_f64();
    let snap = g.engine_if_started().unwrap().snapshot();
    // Und zurück
    let back = tempfile::tempdir().unwrap();
    let plan = g
        .plan(Direction::Down, vec![SourceSpec { path: format!("{dir}/viele"), recursive: true }], back.path().to_string_lossy().into())
        .await
        .unwrap();
    let t = Instant::now();
    g.commit(&plan.batch_id, HashMap::new(), cfg).await.unwrap();
    wait_idle_for(&g, 120).await;
    let down = t.elapsed().as_secs_f64();
    let snap2 = g.engine_if_started().unwrap().snapshot();
    eprintln!("300 kleine Dateien, 60 ms Ping, 2 Verbindungen: hoch {up:.1} s, runter {down:.1} s");
    g.close().await;
    cleanup(&dir).await;
    assert_eq!(snap.done, 300, "hoch: {} fertig, {} Fehler", snap.done, snap.failed);
    assert_eq!(snap2.failed, 0);
    for i in [0, 150, 299] {
        let name = format!("d{i}.txt");
        assert_eq!(std::fs::read(back.path().join("viele").join(&name)).unwrap(), std::fs::read(small.join(&name)).unwrap());
    }
    assert!(up < 15.0, "Upload zu langsam: {up:.1} s");
    assert!(down < 15.0, "Download zu langsam: {down:.1} s");
}

/// Automatik: viele kleine Dateien und eine große, ohne Vorgaben. Alles kommt an,
/// die große Datei hat höchstens 32 Teile.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn netsim_auto_mode() {
    let Some(p) = port() else { return };
    let src = tempfile::tempdir().unwrap();
    let mix = src.path().join("mix");
    std::fs::create_dir(&mix).unwrap();
    for i in 0..200 {
        random_file(&mix.join(format!("a{i}.txt")), 2500);
    }
    random_file(&mix.join("gross.bin"), 96 * 1024 * 1024);
    let dir = format!("/home/tester/netsim-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    {
        let (g, _) = group_on(p);
        g.conn().await.unwrap().mkdir_p(&dir).await.unwrap();
        g.close().await;
    }
    let px = proxy_with_delay(p, 1 << 30, 1 << 30, Duration::from_millis(15)).await;
    let (g, _) = group_on(px.port);
    g.conn().await.unwrap();
    let cfg = EngineConfig { auto: true, max_conns: 1, split_bytes: 1 << 40, chunk_bytes: 1 << 30, verify: true };
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: mix.to_string_lossy().into(), recursive: true }], dir.clone())
        .await
        .unwrap();
    let t = Instant::now();
    g.commit(&plan.batch_id, HashMap::new(), cfg).await.unwrap();
    let mut peak = 0;
    for _ in 0..1200 {
        let s = g.engine_if_started().unwrap().snapshot();
        peak = peak.max(s.connections);
        if g.engine_if_started().unwrap().is_idle() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    wait_idle_for(&g, 120).await;
    let snap = g.engine_if_started().unwrap().snapshot();
    let big = job_view(&g, "gross.bin");
    eprintln!("Automatik: {:.1} s, Verbindungen in Spitze {peak}, Teile der großen Datei {}", t.elapsed().as_secs_f64(), big.chunks);
    let c = g.conn().await.unwrap();
    let remote = c.sha256(&format!("{dir}/mix/gross.bin"), 0).await.unwrap();
    g.close().await;
    cleanup(&dir).await;
    assert_eq!(snap.done, 201, "{} fertig, {} Fehler", snap.done, snap.failed);
    assert!(big.chunks > 1 && big.chunks <= 32, "Teile: {}", big.chunks);
    assert!(peak >= 2, "Verbindungen: {peak}");
    assert_eq!(remote, Some(crate::transfer::sha256_file(&mix.join("gross.bin")).unwrap()));
}

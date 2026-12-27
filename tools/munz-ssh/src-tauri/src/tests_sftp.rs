// SPDX-License-Identifier: GPL-3.0-only
//! Live-Tests für SFTP, Engine und Bearbeitung gegen einen lokalen OpenSSH-Server.
//! Laufen nur mit MUNZ_TEST_SSH_PORT (siehe scripts/test-sshd.sh).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rand::RngCore;
use zeroize::Zeroizing;

use crate::edit::EditEvents;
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
struct TestSink {
    last: Mutex<Snapshot>,
}
impl ProgressSink for TestSink {
    fn progress(&self, snap: Snapshot) {
        *self.last.lock().unwrap() = snap;
    }
}

#[derive(Default)]
struct TestEdits {
    uploaded: Mutex<Vec<String>>,
    asked: Mutex<Vec<String>>,
}
impl EditEvents for TestEdits {
    fn uploaded(&self, remote: &str) {
        self.uploaded.lock().unwrap().push(remote.into());
    }
    fn failed(&self, remote: &str, err: String) {
        panic!("Upload {remote} fehlgeschlagen: {err}");
    }
    fn confirm_overwrite(&self, remote: &str) -> BoxFut<'_, bool> {
        self.asked.lock().unwrap().push(remote.into());
        Box::pin(async { false })
    }
}

fn port() -> Option<u16> {
    std::env::var("MUNZ_TEST_SSH_PORT").ok().and_then(|p| p.parse().ok())
}

fn group() -> (Arc<SftpGroup>, Arc<TestSink>) {
    let target = Target {
        host: "127.0.0.1".into(),
        port: port().unwrap(),
        username: "tester".into(),
        auth: Auth::Password(Zeroizing::new("Geheim-123!".into())),
    };
    let sink = Arc::new(TestSink::default());
    let g = SftpGroup::new(uuid::Uuid::new_v4().to_string(), crate::creds::Creds::fixed(target), Arc::new(TestVerifier), sink.clone());
    (g, sink)
}

fn cfg() -> EngineConfig {
    // Kleine Werte, damit auch Testdateien aufgeteilt werden
    EngineConfig { auto: false, max_conns: 8, split_bytes: 8 * 1024 * 1024, chunk_bytes: 3 * 1024 * 1024, verify: true }
}

fn random_file(path: &std::path::Path, size: usize) {
    let mut data = vec![0u8; size];
    rand::thread_rng().fill_bytes(&mut data);
    std::fs::write(path, data).unwrap();
}

async fn wait_idle(g: &SftpGroup) {
    for _ in 0..600 {
        if g.engine_if_started().is_some_and(|e| e.is_idle()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("Engine wurde nicht fertig");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_remote_operations() {
    if port().is_none() {
        return;
    }
    let (g, _) = group();
    let c = g.conn().await.unwrap();
    let home = c.realpath(".").await.unwrap();
    assert_eq!(home, "/home/tester");
    let base = format!("{home}/ops-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    c.mkdir_p(&format!("{base}/a/b")).await.unwrap();
    c.touch(&format!("{base}/a/datei.txt")).await.unwrap();
    assert!(c.touch(&format!("{base}/a/datei.txt")).await.unwrap_err().contains("existiert schon"));
    c.rename(&format!("{base}/a/datei.txt"), &format!("{base}/a/neu.txt"), false).await.unwrap();
    c.chmod(&format!("{base}/a/neu.txt"), 0o640).await.unwrap();
    let list = c.list(&format!("{base}/a")).await.unwrap();
    let neu = list.iter().find(|e| e.name == "neu.txt").unwrap();
    assert_eq!(neu.mode, Some(0o640));
    assert_eq!(neu.kind, "file");
    assert!(list.iter().any(|e| e.name == "b" && e.kind == "dir"));
    c.delete_recursive(&base).await.unwrap();
    assert!(c.stat(&base).await.unwrap().is_none());
    g.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_parallel_transfer_roundtrip() {
    if port().is_none() {
        return;
    }
    let local = tempfile::tempdir().unwrap();
    let src = local.path().join("projekt");
    std::fs::create_dir_all(src.join("sub/tief")).unwrap();
    random_file(&src.join("gross.bin"), 25 * 1024 * 1024 + 12345);
    random_file(&src.join("mittel.bin"), 1024 * 1024 + 7);
    std::fs::write(src.join("leer.txt"), b"").unwrap();
    std::fs::write(src.join("sub/tief/notiz.txt"), "Hallo Welt äöü").unwrap();

    let (g, sink) = group();
    let c = g.conn().await.unwrap();
    let base = format!("/home/tester/xfer-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    c.mkdir_p(&base).await.unwrap();

    // Hochladen mit Unterordnern
    let t0 = std::time::Instant::now();
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: src.to_string_lossy().into(), recursive: true }], base.clone())
        .await
        .unwrap();
    assert_eq!(plan.files, 4);
    assert!(plan.conflicts.is_empty());
    g.commit(&plan.batch_id, HashMap::new(), cfg()).await.unwrap();
    wait_idle(&g).await;
    let up_secs = t0.elapsed().as_secs_f64();
    let snap = g.engine_if_started().unwrap().snapshot();
    assert_eq!(snap.done, 4, "{:?}", snap.jobs);
    let big = snap.jobs.iter().find(|j| j.name == "gross.bin").unwrap();
    assert_eq!(big.chunks, 9);
    assert_eq!(big.note.as_deref(), Some("SHA-256 geprüft"));
    let local_hash = crate::transfer::sha256_file(&src.join("gross.bin")).unwrap();
    assert_eq!(c.sha256(&format!("{base}/projekt/gross.bin"), 0).await.unwrap().unwrap(), local_hash);
    let remote_list = c.list(&format!("{base}/projekt/sub/tief")).await.unwrap();
    assert_eq!(remote_list.len(), 1);
    // Keine Temp-Dateien übrig
    assert!(!c.list(&format!("{base}/projekt")).await.unwrap().iter().any(|e| e.name.contains("munz-part")));
    eprintln!("Upload 26 MB: {up_secs:.2} s, Verbindungen in Spitze: {}", sink.last.lock().unwrap().connections);

    // Herunterladen in einen anderen Ordner
    let back = tempfile::tempdir().unwrap();
    let plan = g
        .plan(
            Direction::Down,
            vec![SourceSpec { path: format!("{base}/projekt"), recursive: true }],
            back.path().to_string_lossy().into(),
        )
        .await
        .unwrap();
    g.commit(&plan.batch_id, HashMap::new(), cfg()).await.unwrap();
    wait_idle(&g).await;
    for f in ["gross.bin", "mittel.bin", "leer.txt", "sub/tief/notiz.txt"] {
        let a = crate::transfer::sha256_file(&src.join(f)).unwrap();
        let b = crate::transfer::sha256_file(&back.path().join("projekt").join(f)).unwrap();
        assert_eq!(a, b, "{f} unterscheidet sich");
    }
    assert!(!std::fs::read_dir(back.path().join("projekt")).unwrap().flatten().any(|e| e
        .file_name()
        .to_string_lossy()
        .contains("munz-part")));

    // Ohne Unterordner: nur die Dateien direkt im Ordner
    let flat = tempfile::tempdir().unwrap();
    let plan = g
        .plan(
            Direction::Down,
            vec![SourceSpec { path: format!("{base}/projekt"), recursive: false }],
            flat.path().to_string_lossy().into(),
        )
        .await
        .unwrap();
    assert_eq!(plan.files, 3);
    g.commit(&plan.batch_id, HashMap::new(), cfg()).await.unwrap();
    wait_idle(&g).await;
    assert!(!flat.path().join("projekt/sub").exists());

    c.delete_recursive(&base).await.unwrap();
    g.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_conflicts_keep_permissions_and_cancel() {
    if port().is_none() {
        return;
    }
    let (g, _) = group();
    let c = g.conn().await.unwrap();
    let base = format!("/home/tester/konf-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    c.mkdir_p(&base).await.unwrap();
    // Server-Datei mit besonderen Rechten
    c.touch(&format!("{base}/deploy.sh")).await.unwrap();
    c.chmod(&format!("{base}/deploy.sh"), 0o750).await.unwrap();

    let local = tempfile::tempdir().unwrap();
    let f = local.path().join("deploy.sh");
    std::fs::write(&f, "#!/bin/sh\necho neu\n").unwrap();
    let spec = || vec![SourceSpec { path: f.to_string_lossy().into(), recursive: false }];

    // Konflikt wird erkannt
    let plan = g.plan(Direction::Up, spec(), base.clone()).await.unwrap();
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].name, "deploy.sh");

    // Überspringen ändert nichts
    g.commit(&plan.batch_id, HashMap::new(), cfg()).await.unwrap();
    wait_idle(&g).await;
    assert_eq!(c.stat(&format!("{base}/deploy.sh")).await.unwrap().unwrap().size, Some(0));

    // Überschreiben behält die Rechte 0750
    let plan = g.plan(Direction::Up, spec(), base.clone()).await.unwrap();
    let mut d = HashMap::new();
    d.insert(plan.conflicts[0].file_id.clone(), "overwrite".to_string());
    g.commit(&plan.batch_id, d, cfg()).await.unwrap();
    wait_idle(&g).await;
    let a = c.stat(&format!("{base}/deploy.sh")).await.unwrap().unwrap();
    assert_eq!(a.size, Some(19));
    assert_eq!(a.permissions.unwrap() & 0o7777, 0o750);

    // Umbenennen legt "deploy (2).sh" an
    let plan = g.plan(Direction::Up, spec(), base.clone()).await.unwrap();
    let mut d = HashMap::new();
    d.insert(plan.conflicts[0].file_id.clone(), "rename".to_string());
    g.commit(&plan.batch_id, d, cfg()).await.unwrap();
    wait_idle(&g).await;
    assert!(c.stat(&format!("{base}/deploy (2).sh")).await.unwrap().is_some());

    // Abbrechen einer großen Übertragung hinterlässt keine Temp-Datei
    let big = local.path().join("abbruch.bin");
    random_file(&big, 40 * 1024 * 1024);
    let plan = g
        .plan(Direction::Up, vec![SourceSpec { path: big.to_string_lossy().into(), recursive: false }], base.clone())
        .await
        .unwrap();
    let slow = EngineConfig { auto: false, max_conns: 2, split_bytes: 8 * 1024 * 1024, chunk_bytes: 1024 * 1024, verify: true };
    g.commit(&plan.batch_id, HashMap::new(), slow).await.unwrap();
    // Abbrechen, sobald die ersten Bytes laufen. Eine feste Wartezeit war auf schnellen
    // Rechnern zu lang: Die Übertragung war schon fertig, bevor abgebrochen wurde.
    let started = std::time::Instant::now();
    loop {
        let snap = g.engine_if_started().unwrap().snapshot();
        let job = snap.jobs.iter().find(|j| j.name == "abbruch.bin");
        if job.is_some_and(|j| j.bytes > 0 || j.state == JobState::Running) {
            break;
        }
        assert!(!job.is_some_and(|j| matches!(j.state, JobState::Done | JobState::Failed)), "fertig vor dem Abbruch");
        assert!(started.elapsed() < Duration::from_secs(30), "Übertragung startet nicht");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    g.engine_if_started().unwrap().cancel(&[plan.batch_id.clone()]);
    wait_idle(&g).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let snap = g.engine_if_started().unwrap().snapshot();
    let job = snap.jobs.iter().find(|j| j.name == "abbruch.bin").unwrap();
    assert_eq!(job.state, JobState::Canceled);
    let names: Vec<String> = c.list(&base).await.unwrap().into_iter().map(|e| e.name).collect();
    assert!(!names.iter().any(|n| n.contains("abbruch")), "Reste: {names:?}");

    c.delete_recursive(&base).await.unwrap();
    g.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_edit_sync() {
    if port().is_none() {
        return;
    }
    let (g, _) = group();
    let c = g.conn().await.unwrap();
    let base = format!("/home/tester/edit-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    c.mkdir_p(&base).await.unwrap();
    let remote = format!("{base}/app.env");
    c.exec(&format!("printf 'A=1\\n' > '{remote}' && chmod 600 '{remote}'")).await.unwrap();

    let events = Arc::new(TestEdits::default());
    let local = g.edits.open(&g, &remote, events.clone()).await.unwrap();
    assert_eq!(std::fs::read_to_string(&local).unwrap(), "A=1\n");

    // Speichern in "VS Code" lädt automatisch hoch, Rechte bleiben 0600
    std::fs::write(&local, "A=2\n").unwrap();
    for _ in 0..50 {
        if !events.uploaded.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(events.uploaded.lock().unwrap().len(), 1);
    assert_eq!(c.exec(&format!("cat '{remote}'")).await.unwrap().1, "A=2\n");
    assert_eq!(c.stat(&remote).await.unwrap().unwrap().permissions.unwrap() & 0o777, 0o600);

    // Jemand ändert die Datei auf dem Server: Rückfrage, Test lehnt ab
    tokio::time::sleep(Duration::from_millis(1100)).await;
    c.exec(&format!("printf 'A=server\\n' > '{remote}'")).await.unwrap();
    std::fs::write(&local, "A=3\n").unwrap();
    for _ in 0..50 {
        if !events.asked.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(events.asked.lock().unwrap().len(), 1);
    assert_eq!(c.exec(&format!("cat '{remote}'")).await.unwrap().1, "A=server\n");

    g.close().await;
    assert!(!local.exists(), "Temp-Kopie muss beim Schließen gelöscht werden");
    let (g2, _) = group();
    g2.conn().await.unwrap().delete_recursive(&base).await.unwrap();
}

/// Befund H1: Ein Server liefert Namen mit Backslash, `..`-Teilen und Windows-Gerätenamen.
/// Die Planung überspringt sie und meldet sie, gute Dateien kommen trotzdem.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_malicious_names_are_skipped() {
    if port().is_none() {
        return;
    }
    let base = format!("/home/tester/evil-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    // Direkt auf dem Testserver anlegen (Tests laufen als root auf derselben Maschine)
    std::fs::create_dir_all(format!("{base}/ordner/sub")).unwrap();
    for n in [r"..\..\Startup\boese.bat", r"C:\Windows\evil.dll", "CON", "nul.txt", "ende.", "gut.txt"] {
        std::fs::write(format!("{base}/ordner/{n}"), "x").unwrap();
    }
    std::fs::write(format!("{base}/ordner/sub/auch-gut.txt"), "y").unwrap();
    let _ = std::process::Command::new("chown").args(["-R", "tester:tester", &base]).status();

    let (g, _) = group();
    let local = tempfile::tempdir().unwrap();
    let plan = g
        .plan(
            Direction::Down,
            vec![SourceSpec { path: format!("{base}/ordner"), recursive: true }],
            local.path().to_string_lossy().into(),
        )
        .await
        .unwrap();
    assert_eq!(plan.files, 2, "nur gut.txt und sub/auch-gut.txt");
    assert_eq!(plan.skipped.len(), 5, "{:?}", plan.skipped);
    assert!(plan.skipped.iter().all(|s| s.starts_with("Unzulässiger Dateiname")));
    g.commit(&plan.batch_id, HashMap::new(), cfg()).await.unwrap();
    wait_idle(&g).await;
    assert!(local.path().join("ordner/gut.txt").exists());
    assert!(local.path().join("ordner/sub/auch-gut.txt").exists());
    // Nichts außerhalb des Zielordners
    let parent = local.path().parent().unwrap();
    assert!(!parent.join("Startup").exists());

    // Ein einzelner Download mit bösem Namen wird ebenfalls übersprungen
    let plan = g
        .plan(
            Direction::Down,
            vec![SourceSpec { path: format!("{base}/ordner/{}", r"..\..\Startup\boese.bat"), recursive: false }],
            local.path().to_string_lossy().into(),
        )
        .await
        .unwrap();
    assert_eq!(plan.files, 0);
    assert_eq!(plan.skipped.len(), 1);

    // Bearbeiten in VS Code lehnt den Namen ab
    let events: Arc<dyn EditEvents> = Arc::new(NoEvents);
    let err = g.edits.open(&g, &format!("{base}/ordner/CON"), events).await.err().unwrap_or_default();
    assert!(err.contains("Unzulässiger Dateiname"), "{err}");
    std::fs::remove_dir_all(&base).unwrap();
}

struct NoEvents;
impl EditEvents for NoEvents {
    fn uploaded(&self, _remote: &str) {}
    fn failed(&self, _remote: &str, _err: String) {}
    fn confirm_overwrite(&self, _remote: &str) -> BoxFut<'_, bool> {
        Box::pin(async { false })
    }
}

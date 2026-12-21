// SPDX-License-Identifier: GPL-3.0-only
//! Tests für den Ordner-Sync. Der Live-Test läuft nur mit MUNZ_TEST_SSH_PORT (scripts/test-sshd.sh).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use zeroize::Zeroizing;

use crate::sftp::{BoxFut, Conn, SftpHost, Verifier};
use crate::ssh::{Auth, HostKeyQuestion, Target};
use crate::sync::*;
use crate::vault::{KnownHost, SyncDef};

fn m(size: u64, mtime: i64) -> Meta {
    Meta { size, mtime }
}

fn scan(files: &[(&str, u64, i64)], dirs: &[&str]) -> Scan {
    Scan {
        files: files.iter().map(|(p, s, t)| (p.to_string(), m(*s, *t))).collect(),
        dirs: dirs.iter().map(|d| d.to_string()).collect(),
        skipped: Vec::new(),
    }
}

fn base(files: &[(&str, u64, i64)], dirs: &[&str]) -> Base {
    Base {
        files: files.iter().map(|(p, s, t)| (p.to_string(), BaseEntry { size: *s, lm: *t, rm: *t })).collect(),
        dirs: dirs.iter().map(|d| d.to_string()).collect(),
    }
}

#[test]
fn plan_cases() {
    let b = base(&[("same", 1, 10), ("lch", 1, 10), ("rch", 1, 10), ("both", 1, 10), ("ldel", 1, 10), ("rdel", 1, 10), ("gone", 1, 10)], &[]);
    let l = scan(&[("same", 1, 10), ("lch", 2, 20), ("rch", 1, 10), ("both", 2, 20), ("rdel", 1, 10), ("newl", 5, 30)], &[]);
    let r = scan(&[("same", 1, 10), ("lch", 1, 10), ("rch", 3, 30), ("both", 4, 40), ("ldel", 1, 10), ("newr", 6, 30)], &[]);
    let p = plan("both", &l, &r, &b);
    assert!(p.ops.contains(&Op::Upload("lch".into())));
    assert!(p.ops.contains(&Op::Download("rch".into())));
    assert!(p.ops.contains(&Op::Upload("newl".into())));
    assert!(p.ops.contains(&Op::Download("newr".into())));
    assert!(p.ops.contains(&Op::Forget("gone".into())));
    assert!(!p.ops.iter().any(|o| matches!(o, Op::Upload(x) | Op::Download(x) if x == "same")));
    let keys: Vec<&str> = p.pending.iter().map(|x| x.key.as_str()).collect();
    assert_eq!(keys, vec!["c:both", "d:ldel", "d:rdel"]);
    assert_eq!(p.pending.iter().find(|x| x.key == "d:ldel").unwrap().side, "remote");
    assert_eq!(p.pending.iter().find(|x| x.key == "d:rdel").unwrap().side, "local");

    // Nur hoch: nichts vom Server holen, auf dem Server Gelöschtes wieder hochladen
    let p = plan("up", &l, &r, &b);
    assert!(!p.ops.iter().any(|o| matches!(o, Op::Download(_))));
    assert!(p.ops.contains(&Op::Upload("rdel".into())));
    // Nur runter: lokal Gelöschtes wieder holen
    let p = plan("down", &l, &r, &b);
    assert!(!p.ops.iter().any(|o| matches!(o, Op::Upload(_))));
    assert!(p.ops.contains(&Op::Download("ldel".into())));
}

#[test]
fn plan_first_run_and_dirs() {
    // Erster Lauf: gleiche Größe und Zeit gleich, gleiche Größe mit anderer Zeit prüfen, sonst Konflikt
    let l = scan(&[("a", 3, 10), ("b", 3, 10), ("c", 3, 10)], &["neu"]);
    let r = scan(&[("a", 3, 11), ("b", 3, 99), ("c", 4, 10)], &[]);
    let p = plan("both", &l, &r, &Base::default());
    assert!(p.ops.contains(&Op::Equal("a".into())));
    assert!(p.ops.contains(&Op::Check("b".into())));
    assert!(p.ops.contains(&Op::MkdirRemote("neu".into())));
    assert_eq!(p.pending.len(), 1);
    assert_eq!(p.pending[0].key, "c:c");

    // Ordner lokal gelöscht: ein Punkt für den ganzen Ordner
    let b = base(&[("x/1", 1, 1), ("x/y/2", 1, 1)], &["x", "x/y"]);
    let l = scan(&[], &[]);
    let r = scan(&[("x/1", 1, 1), ("x/y/2", 1, 1)], &["x", "x/y"]);
    let p = plan("both", &l, &r, &b);
    assert_eq!(p.pending.len(), 1, "{:?}", p.pending);
    assert!(p.pending[0].is_dir);
    assert_eq!(p.pending[0].path, "x");
    assert_eq!(p.pending[0].side, "remote");
    assert_eq!(p.pending[0].files, 2);

    // Eine Datei im Ordner auf dem Server geändert: keine Ordner-Löschung, sondern Konflikt
    let r2 = scan(&[("x/1", 9, 9), ("x/y/2", 1, 1)], &["x", "x/y"]);
    let p = plan("both", &l, &r2, &b);
    assert!(!p.pending.iter().any(|x| x.is_dir));
    assert!(p.pending.iter().any(|x| x.key == "c:x/1"));
}

#[test]
fn excludes() {
    let ex = Excludes::new(&["node_modules".into(), "*.log".into(), "build/out".into()]);
    assert!(ex.hit("node_modules"));
    assert!(ex.hit("app/node_modules"));
    assert!(ex.hit("logs/app.LOG"));
    assert!(ex.hit("build/out"));
    assert!(!ex.hit("x/build/out"));
    assert!(!ex.hit("src/main.rs"));
    assert!(ex.hit(".datei.txt.munz-sync"));
    assert!(ex.hit(".datei.txt.mits-sync"));
    assert!(ex.hit("datei.txt.munz-part"));
}

// ---------------------------------------------------------------------------
// Live gegen den Test-Server
// ---------------------------------------------------------------------------

struct Yes;
impl Verifier for Yes {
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

fn port() -> Option<u16> {
    std::env::var("MUNZ_TEST_SSH_PORT").ok().and_then(|p| p.parse().ok())
}

fn write(p: &Path, text: &str, mtime: i64) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
    filetime::set_file_mtime(p, filetime::FileTime::from_unix_time(mtime, 0)).unwrap();
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_sync() {
    let Some(port) = port() else { return };
    let target = Target {
        host: "127.0.0.1".into(),
        port,
        username: "tester".into(),
        auth: Auth::Password(Zeroizing::new("Geheim-123!".into())),
    };
    let c = Conn::open(SftpHost::first(Arc::new(Yes)), &target).await.unwrap();
    let rdir = format!("/home/tester/sync-{}", uuid::Uuid::new_v4());
    c.mkdir(&rdir).await.unwrap();
    let rp = |rel: &str| Path::new(&rdir).join(rel);
    let tmp = tempfile::tempdir().unwrap();
    let ldir = tmp.path().join("lokal");
    let lp = |rel: &str| ldir.join(rel);
    let base_file = tmp.path().join("stand.json");
    let cancel = AtomicBool::new(false);
    let none = |_: usize, _: usize, _: &str| {};

    write(&lp("a.txt"), "A", 1_700_000_000);
    write(&lp("sub/b.txt"), "B", 1_700_000_000);
    write(&lp("node_modules/x.js"), "X", 1_700_000_000);
    write(&lp("same.txt"), "gleich", 1_700_000_000);
    // Auf dem Server als tester anlegen (über SFTP), damit Rechte stimmen
    let up = |rel: &'static str, text: &'static str| {
        let c = &c;
        let rdir = rdir.clone();
        async move {
            let src = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(src.path(), text).unwrap();
            let dst = format!("{rdir}/{rel}");
            c.create_empty(&dst).await.unwrap();
            c.upload_range(src.path(), &dst, 0, text.len() as u64, &|_| {}, &AtomicBool::new(false)).await.unwrap();
        }
    };
    up("c.txt", "C").await;
    up("same.txt", "gleich").await;

    let mut def = SyncDef {
        id: "t".into(),
        name: "Test".into(),
        server_id: "s".into(),
        local_dir: ldir.to_string_lossy().into_owned(),
        remote_dir: rdir.clone(),
        direction: "both".into(),
        auto: false,
        interval_secs: 120,
        excludes: DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
        created_at: 0,
    };

    // 1. Erster Lauf
    let (r, pending) = run_once(&c, &def, &base_file, &cancel, &none).await.unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!((r.uploaded, r.downloaded, r.equal), (2, 1, 1), "{r:?}");
    assert!(pending.is_empty(), "{pending:?}");
    assert_eq!(read(&rp("sub/b.txt")), "B");
    assert_eq!(read(&lp("c.txt")), "C");
    assert!(!rp("node_modules").exists());
    let secs = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (lm, rm) = (secs(&lp("c.txt")), secs(&rp("c.txt")));
    assert_eq!(lm, rm, "Änderungszeit gleich nach dem Download");

    // 2. Nichts geändert
    let (r, pending) = run_once(&c, &def, &base_file, &cancel, &none).await.unwrap();
    assert_eq!((r.uploaded, r.downloaded, pending.len()), (0, 0, 0), "{r:?}");

    // 3. Eine Seite geändert
    write(&lp("a.txt"), "A2", 1_700_000_100);
    let (r, _) = run_once(&c, &def, &base_file, &cancel, &none).await.unwrap();
    assert_eq!(r.uploaded, 1);
    assert_eq!(read(&rp("a.txt")), "A2");

    // 4. Beide geändert: Konflikt, beide behalten
    write(&lp("a.txt"), "lokal neu", 1_700_000_200);
    std::fs::write(rp("a.txt"), "server neu!!").unwrap();
    let (_, pending) = run_once(&c, &def, &base_file, &cancel, &none).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].key, "c:a.txt");
    let (r, done) = resolve(&c, &def, &base_file, &pending, &[Decision { key: "c:a.txt".into(), action: "both".into() }], &cancel).await;
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(done, vec!["c:a.txt".to_string()]);
    assert_eq!(read(&rp("a.txt")), "lokal neu");
    let copy = std::fs::read_dir(&ldir)
        .unwrap()
        .filter_map(|e| e.ok())
        .find(|e| e.file_name().to_string_lossy().starts_with("a (Server "))
        .expect("Kopie der Server-Fassung");
    assert_eq!(read(&copy.path()), "server neu!!");
    std::fs::remove_file(copy.path()).unwrap();

    // 5. Ordner lokal gelöscht: ein Punkt, Löschen auf dem Server
    std::fs::remove_dir_all(lp("sub")).unwrap();
    let (_, pending) = run_once(&c, &def, &base_file, &cancel, &none).await.unwrap();
    let d = pending.iter().find(|p| p.is_dir).expect("Ordner-Löschung");
    assert_eq!((d.path.as_str(), d.side, d.files), ("sub", "remote", 1));
    // F-13: Kommt zwischen Planen und Entscheiden eine Datei dazu, wird der Ordner nicht gelöscht
    write(&rp("sub/neu.txt"), "neu", 1_700_000_500);
    let (r, done) = resolve(&c, &def, &base_file, &pending, &[Decision { key: d.key.clone(), action: "delete".into() }], &cancel).await;
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    assert!(done.is_empty());
    assert_eq!(read(&rp("sub/neu.txt")), "neu");
    // Ebenso bei einer geänderten Datei darin
    std::fs::remove_file(rp("sub/neu.txt")).unwrap();
    let inner = std::fs::read_dir(rp("sub")).unwrap().next().unwrap().unwrap().path();
    let before = std::fs::read(&inner).unwrap();
    let before_mtime = filetime::FileTime::from_last_modification_time(&std::fs::metadata(&inner).unwrap());
    write(&inner, "geaendert und laenger", 1_700_000_600);
    let (r, _) = resolve(&c, &def, &base_file, &pending, &[Decision { key: d.key.clone(), action: "delete".into() }], &cancel).await;
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    assert!(rp("sub").exists());
    // Wieder wie beim Planen: jetzt wird gelöscht
    std::fs::write(&inner, &before).unwrap();
    filetime::set_file_mtime(&inner, before_mtime).unwrap();
    let (r, _) = resolve(&c, &def, &base_file, &pending, &[Decision { key: d.key.clone(), action: "delete".into() }], &cancel).await;
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(!rp("sub").exists());

    // 6. Auf dem Server gelöscht: wiederherstellen lädt wieder hoch
    std::fs::remove_file(rp("c.txt")).unwrap();
    let (_, pending) = run_once(&c, &def, &base_file, &cancel, &none).await.unwrap();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!((pending[0].key.as_str(), pending[0].side), ("d:c.txt", "local"));
    let (r, _) = resolve(&c, &def, &base_file, &pending, &[Decision { key: "d:c.txt".into(), action: "restore".into() }], &cancel).await;
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(read(&rp("c.txt")), "C");
    let (_, pending) = run_once(&c, &def, &base_file, &cancel, &none).await.unwrap();
    assert!(pending.is_empty(), "{pending:?}");

    // 7. Nur hoch: neue Datei auf dem Server bleibt dort
    def.direction = "up".into();
    up("nur-server.txt", "S").await;
    let (r, _) = run_once(&c, &def, &base_file, &cancel, &none).await.unwrap();
    assert_eq!(r.downloaded, 0);
    assert!(!lp("nur-server.txt").exists());

    let _ = c.delete_recursive(&rdir).await;
}

// SPDX-License-Identifier: GPL-3.0-only
//! Ordner-Sync zwischen einem lokalen Ordner und einem Ordner auf dem Server.
//!
//! - Abgleich über einen Stand vom letzten Lauf (Größe und Änderungszeit pro Datei, beide Seiten).
//!   Nur so lässt sich "gelöscht" von "neu" und "beide geändert" von "eine Seite geändert" trennen.
//! - Gleiche Größe, andere Zeit: SHA-256 auf beiden Seiten entscheidet, ob es wirklich ein Konflikt ist.
//! - Nach jeder Übertragung bekommen beide Seiten dieselbe Änderungszeit.
//! - Löschungen und Konflikte passieren nie von selbst. Sie landen als offene Punkte beim Nutzer.
//! - Lokale Löschungen gehen in den Papierkorb.
//! - Automatisch: lokale Änderungen nach 2 Sekunden Ruhe, der Server im eingestellten Abstand.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::commands_p3::target_for;
use crate::error::{AppError, AppResult};
use crate::session;
use crate::sftp::{self, BoxFut, Conn, SftpHost, Verifier, CANCELED};
use crate::ssh::HostKeyQuestion;
use crate::state::{now_secs, AppState};
use crate::vault::{KnownHost, SyncDef};

pub const DEFAULT_EXCLUDES: &[&str] = &["node_modules", ".git", ".DS_Store", "Thumbs.db", "*.log"];
const TMP_SUFFIX: &str = ".munz-sync";
/// Bis zu dieser Größe vergleicht der Sync gleich große Dateien per SHA-256.
const HASH_LIMIT: u64 = 256 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Bestand und Stand vom letzten Lauf
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meta {
    pub size: u64,
    pub mtime: i64,
}

#[derive(Default, Debug, Clone)]
pub struct Scan {
    pub files: BTreeMap<String, Meta>,
    pub dirs: BTreeSet<String>,
    /// Dateien mit unzulässigem Namen vom Server, übersprungen (Befund H1)
    pub skipped: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct BaseEntry {
    pub size: u64,
    /// Änderungszeit lokal und auf dem Server beim letzten Abgleich
    pub lm: i64,
    pub rm: i64,
}

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub struct Base {
    pub files: BTreeMap<String, BaseEntry>,
    pub dirs: BTreeSet<String>,
}

fn changed(m: &Meta, size: u64, mtime: i64) -> bool {
    m.size != size || (m.mtime - mtime).abs() > 1
}

// ---------------------------------------------------------------------------
// Ausnahmen
// ---------------------------------------------------------------------------

/// Einfaches Glob: `*` beliebig viele Zeichen, `?` genau eines. Groß und klein gleich.
fn glob(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0, 0, None::<usize>, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub struct Excludes(Vec<String>);

impl Excludes {
    pub fn new(list: &[String]) -> Self {
        Self(list.iter().map(|s| s.trim().trim_matches('/').to_string()).filter(|s| !s.is_empty()).collect())
    }
    /// `rel` ist der Pfad ab dem Sync-Ordner mit `/`.
    pub fn hit(&self, rel: &str) -> bool {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        if name.ends_with(TMP_SUFFIX) || name.ends_with(".munz-part") || name.ends_with(".mits-sync") || name.ends_with(".mits-part") {
            return true;
        }
        self.0.iter().any(|p| if p.contains('/') { glob(p, rel) } else { glob(p, name) })
    }
}

// ---------------------------------------------------------------------------
// Plan
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Upload(String),
    Download(String),
    /// Gleiche Größe, andere Zeit: Inhalt vergleichen
    Check(String),
    Equal(String),
    Forget(String),
    MkdirRemote(String),
    MkdirLocal(String),
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Pending {
    /// Eindeutig pro Punkt: Art und Pfad
    pub key: String,
    /// "delete" | "conflict"
    pub kind: &'static str,
    pub path: String,
    pub is_dir: bool,
    /// Bei Löschungen: Seite, auf der gelöscht würde ("local" | "remote")
    pub side: &'static str,
    /// Bei Ordnern: Anzahl Dateien darin
    pub files: usize,
    pub local: Option<Meta>,
    pub remote: Option<Meta>,
    pub reason: String,
}

#[derive(Default, Debug)]
pub struct Plan {
    pub ops: Vec<Op>,
    pub pending: Vec<Pending>,
}

fn under(path: &str, dir: &str) -> bool {
    path.len() > dir.len() && path.starts_with(dir) && path.as_bytes()[dir.len()] == b'/'
}

fn conflict(path: &str, l: Option<Meta>, r: Option<Meta>, reason: &str) -> Pending {
    Pending {
        key: format!("c:{path}"),
        kind: "conflict",
        path: path.to_string(),
        is_dir: false,
        side: "",
        files: 0,
        local: l,
        remote: r,
        reason: reason.to_string(),
    }
}

fn deletion(path: &str, side: &'static str, l: Option<Meta>, r: Option<Meta>) -> Pending {
    Pending {
        key: format!("d:{path}"),
        kind: "delete",
        path: path.to_string(),
        is_dir: false,
        side,
        files: 1,
        local: l,
        remote: r,
        reason: if side == "remote" { crate::i18n::tr("rust.sync.lokal_geloescht") } else { crate::i18n::tr("rust.sync.auf_dem_server_geloescht") },
    }
}

/// Entscheidet pro Datei und Ordner, was zu tun ist. `direction`: "both" | "up" | "down".
pub fn plan(direction: &str, local: &Scan, remote: &Scan, base: &Base) -> Plan {
    let up = direction != "down";
    let down = direction != "up";
    let mut out = Plan::default();
    let paths: BTreeSet<&String> = local.files.keys().chain(remote.files.keys()).chain(base.files.keys()).collect();

    for p in paths {
        let l = local.files.get(p).copied();
        let r = remote.files.get(p).copied();
        let b = base.files.get(p);
        let lch = match (&l, b) {
            (Some(l), Some(b)) => changed(l, b.size, b.lm),
            (None, None) => false,
            _ => true,
        };
        let rch = match (&r, b) {
            (Some(r), Some(b)) => changed(r, b.size, b.rm),
            (None, None) => false,
            _ => true,
        };
        match (l, r, b) {
            (Some(lm), Some(rm), None) => {
                if lm.size == rm.size && (lm.mtime - rm.mtime).abs() <= 1 {
                    out.ops.push(Op::Equal(p.clone()));
                } else if lm.size == rm.size {
                    out.ops.push(Op::Check(p.clone()));
                } else {
                    out.pending.push(conflict(p, l, r, &crate::i18n::tr("rust.sync.beide_verschieden")));
                }
            }
            (Some(lm), Some(rm), Some(_)) => match (lch, rch) {
                (false, false) => {}
                (true, false) => {
                    if up {
                        out.ops.push(Op::Upload(p.clone()))
                    }
                }
                (false, true) => {
                    if down {
                        out.ops.push(Op::Download(p.clone()))
                    }
                }
                (true, true) => {
                    if lm.size == rm.size {
                        out.ops.push(Op::Check(p.clone()));
                    } else {
                        out.pending.push(conflict(p, l, r, &crate::i18n::tr("rust.sync.beide_geaendert")));
                    }
                }
            },
            (Some(_), None, None) => {
                if up {
                    out.ops.push(Op::Upload(p.clone()))
                }
            }
            (None, Some(_), None) => {
                if down {
                    out.ops.push(Op::Download(p.clone()))
                }
            }
            // Auf dem Server weg
            (Some(_), None, Some(_)) => {
                if !down {
                    out.ops.push(Op::Upload(p.clone()));
                } else if lch {
                    out.pending.push(conflict(p, l, None, &crate::i18n::tr("rust.sync.lokal_geaendert_server_geloescht")));
                } else {
                    out.pending.push(deletion(p, "local", l, None));
                }
            }
            // Lokal weg
            (None, Some(_), Some(_)) => {
                if !up {
                    out.ops.push(Op::Download(p.clone()));
                } else if rch {
                    out.pending.push(conflict(p, None, r, &crate::i18n::tr("rust.sync.server_geaendert_lokal_geloescht")));
                } else {
                    out.pending.push(deletion(p, "remote", None, r));
                }
            }
            (None, None, Some(_)) => out.ops.push(Op::Forget(p.clone())),
            (None, None, None) => {}
        }
    }

    // Ordner: neue anlegen, verschwundene als Löschung (zusammengefasst) anbieten
    let mut dir_dels: Vec<(String, &'static str)> = Vec::new();
    let dirs: BTreeSet<&String> = local.dirs.iter().chain(remote.dirs.iter()).collect();
    for d in dirs {
        let (inl, inr, inb) = (local.dirs.contains(d), remote.dirs.contains(d), base.dirs.contains(d));
        match (inl, inr, inb) {
            (true, false, false) if up => out.ops.push(Op::MkdirRemote(d.clone())),
            (false, true, false) if down => out.ops.push(Op::MkdirLocal(d.clone())),
            (true, false, true) => {
                if down {
                    dir_dels.push((d.clone(), "local"))
                } else {
                    out.ops.push(Op::MkdirRemote(d.clone()))
                }
            }
            (false, true, true) => {
                if up {
                    dir_dels.push((d.clone(), "remote"))
                } else {
                    out.ops.push(Op::MkdirLocal(d.clone()))
                }
            }
            _ => {}
        }
    }
    // Nur oberste Ordner, deren Dateien alle reine Löschungen sind
    let tops: Vec<(String, &'static str)> =
        dir_dels.iter().filter(|(d, _)| !dir_dels.iter().any(|(o, _)| under(d, o))).cloned().collect();
    for (d, side) in tops {
        let tree = if side == "local" { local } else { remote };
        let inside: Vec<&String> = tree.files.keys().filter(|f| under(f, &d)).collect();
        let all_del = inside
            .iter()
            .all(|f| out.pending.iter().any(|p| p.kind == "delete" && &&p.path == f && p.side == side));
        let blocked = out.ops.iter().any(|o| match o {
            Op::Upload(f) | Op::Download(f) | Op::Check(f) => under(f, &d),
            _ => false,
        });
        if !all_del || blocked {
            continue;
        }
        out.pending.retain(|p| !(p.kind == "delete" && under(&p.path, &d)));
        out.pending.push(Pending {
            key: format!("d:{d}"),
            kind: "delete",
            path: d.clone(),
            is_dir: true,
            side,
            files: inside.len(),
            local: None,
            remote: None,
            reason: if side == "remote" { crate::i18n::tr("rust.sync.ordner_lokal_geloescht") } else { crate::i18n::tr("rust.sync.ordner_auf_dem_server_geloescht") },
        });
    }
    out.pending.sort_by(|a, b| a.kind.cmp(b.kind).then(a.path.cmp(&b.path)));
    out
}

// ---------------------------------------------------------------------------
// Einlesen
// ---------------------------------------------------------------------------

fn local_mtime(md: &std::fs::Metadata) -> i64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn scan_local(root: &Path, ex: &Excludes) -> Result<Scan, String> {
    if !root.is_dir() {
        return Err(crate::i18n::trf("rust.sync.der_lokale_ordner_fehlt", &[("v1", root.display().to_string())]));
    }
    let mut s = Scan::default();
    let mut it = walkdir::WalkDir::new(root).follow_links(false).into_iter();
    while let Some(e) = it.next() {
        let e = match e {
            Ok(e) => e,
            Err(err) => return Err(crate::i18n::trf("rust.sync.lokaler_ordner", &[("err", err.to_string())])),
        };
        if e.depth() == 0 {
            continue;
        }
        let rel = e
            .path()
            .strip_prefix(root)
            .map_err(|_| crate::i18n::tr("rust.sync.pfad_ausserhalb_des_ordners"))?
            .to_string_lossy()
            .replace('\\', "/");
        if ex.hit(&rel) {
            if e.file_type().is_dir() {
                it.skip_current_dir();
            }
            continue;
        }
        let ft = e.file_type();
        if ft.is_dir() {
            s.dirs.insert(rel);
        } else if ft.is_file() {
            let md = e.metadata().map_err(|err| crate::i18n::trf("rust.sync.text", &[("rel", rel.to_string()), ("err", err.to_string())]))?;
            s.files.insert(rel, Meta { size: md.len(), mtime: local_mtime(&md) });
        }
    }
    Ok(s)
}

pub async fn scan_remote(c: &Conn, root: &str, ex: &Excludes) -> Result<Scan, String> {
    match c.stat(root).await? {
        Some(a) if a.is_dir() => {}
        Some(_) => return Err(crate::i18n::trf("rust.sync.kein_ordner", &[("path", root.to_string())])),
        None => return Err(crate::i18n::trf("rust.sync.der_ordner_fehlt_auf_dem", &[("root", root.to_string())])),
    }
    let mut s = Scan::default();
    let mut stack = vec![String::new()];
    while let Some(rel_dir) = stack.pop() {
        let abs = if rel_dir.is_empty() { root.to_string() } else { sftp::join(root, &rel_dir) };
        for e in c.list(&abs).await? {
            if let Err(why) = crate::safename::check(&e.name) {
                s.skipped.push(crate::i18n::trf("rust.sync.uebersprungen", &[("why", why.to_string())]));
                continue;
            }
            let rel = if rel_dir.is_empty() { e.name.clone() } else { format!("{rel_dir}/{}", e.name) };
            if ex.hit(&rel) {
                continue;
            }
            match e.kind {
                "dir" => {
                    s.dirs.insert(rel.clone());
                    stack.push(rel);
                }
                "file" => {
                    s.files.insert(rel, Meta { size: e.size, mtime: e.mtime.unwrap_or(0) as i64 });
                }
                _ => {}
            }
        }
    }
    Ok(s)
}

// ---------------------------------------------------------------------------
// Einzelne Schritte
// ---------------------------------------------------------------------------

/// Lokaler Pfad zu einem relativen Pfad. Jedes Stück wird geprüft (Befund H1).
fn lpath(root: &Path, rel: &str) -> Result<PathBuf, String> {
    crate::safename::join_rel(root, rel)
}

fn rpath(root: &str, rel: &str) -> String {
    sftp::join(root, rel)
}

fn tmp_name(name: &str) -> String {
    format!(".{name}{TMP_SUFFIX}")
}

async fn upload(c: &Conn, local_root: &Path, remote_root: &str, rel: &str, cancel: &AtomicBool) -> Result<Meta, String> {
    let src = lpath(local_root, rel)?;
    let md = std::fs::metadata(&src).map_err(|e| crate::i18n::trf("rust.sync.text_2", &[("rel", rel.to_string()), ("e", e.to_string())]))?;
    let meta = Meta { size: md.len(), mtime: local_mtime(&md) };
    let dst = rpath(remote_root, rel);
    let dir = sftp::parent(&dst);
    c.mkdir_p(&dir).await?;
    let tmp = sftp::join(&dir, &tmp_name(&sftp::file_name(&dst)));
    let old_mode = c.stat(&dst).await?.and_then(|a| a.permissions).map(|p| p & 0o7777);
    c.create_empty(&tmp).await?;
    let res = async {
        if meta.size > 0 {
            c.upload_range(&src, &tmp, 0, meta.size, &|_| {}, cancel).await?;
        }
        if let Some(m) = old_mode {
            c.chmod(&tmp, m).await?;
        }
        c.set_mtime(&tmp, meta.mtime.max(0) as u32).await?;
        c.rename(&tmp, &dst, true).await
    }
    .await;
    if res.is_err() {
        let _ = c.remove_file(&tmp).await;
    }
    res.map(|_| meta)
}

async fn download(c: &Conn, local_root: &Path, remote_root: &str, rel: &str, cancel: &AtomicBool) -> Result<Meta, String> {
    download_to(c, local_root, remote_root, rel, rel, cancel).await
}

/// Lädt `rel` vom Server nach `dst_rel` im lokalen Ordner.
async fn download_to(
    c: &Conn,
    local_root: &Path,
    remote_root: &str,
    rel: &str,
    dst_rel: &str,
    cancel: &AtomicBool,
) -> Result<Meta, String> {
    let src = rpath(remote_root, rel);
    let a = c.stat(&src).await?.ok_or_else(|| crate::i18n::trf("rust.sync.fehlt_auf_server", &[("path", rel.to_string())]))?;
    let meta = Meta { size: a.size.unwrap_or(0), mtime: a.mtime.unwrap_or(0) as i64 };
    let dst = lpath(local_root, dst_rel)?;
    let dir = dst.parent().map(Path::to_path_buf).unwrap_or_else(|| local_root.to_path_buf());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join(tmp_name(&dst.file_name().unwrap_or_default().to_string_lossy()));
    // F-22: Temp-Datei immer neu anlegen. Reste eines abgebrochenen Laufs vorher entfernen,
    // aber nie durch eine Verknüpfung hindurch schreiben.
    if crate::safename::is_link(&tmp) {
        return Err(crate::i18n::trf("rust.safename.verknuepfung", &[("v1", tmp.display().to_string())]));
    }
    let _ = std::fs::remove_file(&tmp);
    std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let res = async {
        if meta.size > 0 {
            c.download_range(&src, &tmp, 0, meta.size, &|_| {}, cancel).await?;
        }
        let len = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        if len != meta.size {
            return Err(crate::i18n::trf("rust.sync.groesse_stimmt_nicht_statt", &[("rel", rel.to_string()), ("len", len.to_string()), ("v1", meta.size.to_string())]));
        }
        filetime::set_file_mtime(&tmp, filetime::FileTime::from_unix_time(meta.mtime, 0))
            .map_err(|e| crate::i18n::trf("rust.sync.text_2", &[("rel", rel.to_string()), ("e", e.to_string())]))?;
        std::fs::rename(&tmp, &dst).map_err(|e| crate::i18n::trf("rust.sync.text_2", &[("rel", rel.to_string()), ("e", e.to_string())]))
    }
    .await;
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map(|_| meta)
}

async fn same_content(c: &Conn, local_root: &Path, remote_root: &str, rel: &str, size: u64) -> Result<bool, String> {
    if size > HASH_LIMIT {
        return Ok(false);
    }
    let lp = lpath(local_root, rel)?;
    let lh = tokio::task::spawn_blocking(move || crate::transfer::sha256_file(&lp))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| crate::i18n::trf("rust.sync.text_2", &[("rel", rel.to_string()), ("e", e.to_string())]))?;
    Ok(c.sha256(&rpath(remote_root, rel), size).await?.is_some_and(|rh| rh == lh))
}

/// Lokal löschen: in den Papierkorb.
fn delete_local(root: &Path, rel: &str) -> Result<(), String> {
    let p = lpath(root, rel)?;
    if !p.exists() {
        return Ok(());
    }
    trash::delete(&p).map_err(|e| crate::i18n::trf("rust.sync.text_2", &[("rel", rel.to_string()), ("e", e.to_string())]))
}

// ---------------------------------------------------------------------------
// Ein Lauf
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone, Debug, Default)]
pub struct RunResult {
    pub uploaded: usize,
    pub downloaded: usize,
    pub deleted: usize,
    pub equal: usize,
    pub errors: Vec<String>,
}

/// Fortschritt: (erledigt, gesamt, aktuelle Datei)
pub type Progress<'a> = &'a (dyn Fn(usize, usize, &str) + Sync);

pub fn base_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

pub fn load_base(path: &Path) -> Base {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_base(path: &Path, base: &Base) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(base).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Kennzeichnung für "Verbindung weg, Lauf abgebrochen". Der Aufrufer verbindet neu und
/// startet den Lauf noch einmal (ein Sync plant jedes Mal neu, das ist sicher).
const CONN_LOST: &str = "\u{1}conn-lost\u{1}";

fn conn_lost(e: String) -> String {
    format!("{CONN_LOST}{e}")
}

pub fn is_conn_lost(e: &str) -> bool {
    e.starts_with(CONN_LOST)
}

pub fn strip_conn_lost(e: String) -> String {
    e.strip_prefix(CONN_LOST).map(str::to_string).unwrap_or(e)
}

pub async fn run_once(
    c: &Conn,
    def: &SyncDef,
    base_file: &Path,
    cancel: &AtomicBool,
    progress: Progress<'_>,
) -> Result<(RunResult, Vec<Pending>), String> {
    let ex = Excludes::new(&def.excludes);
    let root = PathBuf::from(&def.local_dir);
    let ex2 = Excludes::new(&def.excludes);
    let root2 = root.clone();
    let local = tokio::task::spawn_blocking(move || scan_local(&root2, &ex2))
        .await
        .map_err(|e| e.to_string())??;
    let remote = scan_remote(c, &def.remote_dir, &ex).await?;
    let mut base = load_base(base_file);
    let mut p = plan(&def.direction, &local, &remote, &base);
    let mut res = RunResult::default();
    res.errors.extend(remote.skipped.iter().cloned());

    let work = p.ops.iter().filter(|o| matches!(o, Op::Upload(_) | Op::Download(_) | Op::Check(_))).count();
    let mut done = 0;
    for op in &p.ops {
        match op {
            Op::MkdirRemote(d) => {
                if let Err(e) = c.mkdir_p(&rpath(&def.remote_dir, d)).await {
                    res.errors.push(crate::i18n::trf("rust.sync.text_3", &[("d", d.to_string()), ("e", e.to_string())]));
                }
            }
            Op::MkdirLocal(d) => {
                if let Err(e) = lpath(&root, d).and_then(|p| std::fs::create_dir_all(p).map_err(|e| e.to_string())) {
                    res.errors.push(crate::i18n::trf("rust.sync.text_3", &[("d", d.to_string()), ("e", e.to_string())]));
                }
            }
            _ => {}
        }
    }
    for op in std::mem::take(&mut p.ops) {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELED.into());
        }
        match op {
            Op::Equal(f) => {
                let (l, r) = (local.files[&f], remote.files[&f]);
                base.files.insert(f, BaseEntry { size: l.size, lm: l.mtime, rm: r.mtime });
                res.equal += 1;
            }
            Op::Forget(f) => {
                base.files.remove(&f);
            }
            Op::Check(f) => {
                progress(done, work, &f);
                done += 1;
                let (l, r) = (local.files[&f], remote.files[&f]);
                match same_content(c, &root, &def.remote_dir, &f, l.size).await {
                    Ok(true) => {
                        base.files.insert(f, BaseEntry { size: l.size, lm: l.mtime, rm: r.mtime });
                        res.equal += 1;
                    }
                    Ok(false) => p.pending.push(conflict(
                        &f,
                        Some(l),
                        Some(r),
                        &crate::i18n::tr(if base.files.contains_key(&f) { "rust.sync.beide_geaendert" } else { "rust.sync.beide_verschieden" }),
                    )),
                    Err(e) => {
                        if c.is_closed() {
                            let _ = save_base(base_file, &base);
                            return Err(conn_lost(e));
                        }
                        res.errors.push(e)
                    }
                }
            }
            Op::Upload(f) => {
                progress(done, work, &f);
                done += 1;
                match upload(c, &root, &def.remote_dir, &f, cancel).await {
                    Ok(m) => {
                        base.files.insert(f, BaseEntry { size: m.size, lm: m.mtime, rm: m.mtime });
                        res.uploaded += 1;
                    }
                    Err(e) if e == CANCELED => return Err(e),
                    Err(e) => {
                        if c.is_closed() {
                            let _ = save_base(base_file, &base);
                            return Err(conn_lost(e));
                        }
                        res.errors.push(e)
                    }
                }
            }
            Op::Download(f) => {
                progress(done, work, &f);
                done += 1;
                match download(c, &root, &def.remote_dir, &f, cancel).await {
                    Ok(m) => {
                        base.files.insert(f, BaseEntry { size: m.size, lm: m.mtime, rm: m.mtime });
                        res.downloaded += 1;
                    }
                    Err(e) if e == CANCELED => return Err(e),
                    Err(e) => {
                        if c.is_closed() {
                            let _ = save_base(base_file, &base);
                            return Err(conn_lost(e));
                        }
                        res.errors.push(e)
                    }
                }
            }
            Op::MkdirLocal(_) | Op::MkdirRemote(_) => {}
        }
    }
    progress(work, work, "");

    // Ordner im Stand: auf beiden Seiten vorhanden (oder neu angelegt), verschwundene bleiben bis zur Entscheidung
    let now_local: BTreeSet<String> =
        local.dirs.iter().cloned().chain(remote.dirs.iter().filter(|_| def.direction != "up").cloned()).collect();
    let now_remote: BTreeSet<String> =
        remote.dirs.iter().cloned().chain(local.dirs.iter().filter(|_| def.direction != "down").cloned()).collect();
    let pending_dirs: BTreeSet<&String> = p.pending.iter().filter(|x| x.is_dir).map(|x| &x.path).collect();
    base.dirs = now_local
        .intersection(&now_remote)
        .cloned()
        .chain(base.dirs.iter().filter(|d| pending_dirs.contains(d)).cloned())
        .collect();
    save_base(base_file, &base)?;
    p.pending.sort_by(|a, b| a.kind.cmp(b.kind).then(a.path.cmp(&b.path)));
    Ok((res, p.pending))
}

// ---------------------------------------------------------------------------
// Entscheidungen zu offenen Punkten
// ---------------------------------------------------------------------------

#[derive(Deserialize, Clone, Debug)]
pub struct Decision {
    pub key: String,
    /// Löschung: "delete" | "restore". Konflikt: "local" | "remote" | "both"
    pub action: String,
}

fn both_name(rel: &str) -> String {
    let (dir, name) = match rel.rfind('/') {
        Some(i) => (&rel[..=i], &rel[i + 1..]),
        None => ("", rel),
    };
    let stamp = chrono::Local::now().format("%Y-%m-%d %H%M");
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{dir}{} (Server {stamp}){}", &name[..i], &name[i..]),
        _ => format!("{dir}{name} (Server {stamp})"),
    }
}

async fn now_meta(c: &Conn, root: &Path, remote_root: &str, rel: &str) -> Result<(Option<Meta>, Option<Meta>), String> {
    let l = std::fs::metadata(lpath(root, rel)?).ok().filter(|m| m.is_file()).map(|m| Meta { size: m.len(), mtime: local_mtime(&m) });
    let r = c
        .stat(&rpath(remote_root, rel))
        .await?
        .filter(|a| !a.is_dir())
        .map(|a| Meta { size: a.size.unwrap_or(0), mtime: a.mtime.unwrap_or(0) as i64 });
    Ok((l, r))
}

/// Befund F-13: Ein Ordner wird nur gelöscht, wenn er noch genau so ist wie beim Planen.
/// Auf der anderen Seite weiterhin weg, darin nur Dateien und Ordner aus dem letzten Abgleich,
/// keine neue, keine geänderte. Sonst bleibt die Entscheidung offen und der nächste Lauf plant neu.
async fn dir_still_deletable(c: &Conn, def: &SyncDef, root: &Path, base: &Base, p: &Pending) -> Result<(), String> {
    let rel = p.path.as_str();
    let moved = || crate::i18n::trf("rust.sync.hat_sich_inzwischen_geaendert_und", &[("rel", rel.to_string())]);
    let ex = Excludes::new(&def.excludes);
    let (scan, other_side) = if p.side == "local" {
        let s = scan_local(&lpath(root, rel)?, &ex).map_err(|_| moved())?;
        (s, c.stat(&rpath(&def.remote_dir, rel)).await?.is_some())
    } else {
        let s = scan_remote(c, &rpath(&def.remote_dir, rel), &ex).await.map_err(|_| moved())?;
        (s, lpath(root, rel)?.exists())
    };
    if other_side || !scan.skipped.is_empty() || scan.files.len() != p.files {
        return Err(moved());
    }
    for (f, m) in &scan.files {
        let Some(b) = base.files.get(&format!("{rel}/{f}")) else { return Err(moved()) };
        let then = if p.side == "local" { b.lm } else { b.rm };
        if changed(m, b.size, then) {
            return Err(moved());
        }
    }
    if scan.dirs.iter().any(|d| !base.dirs.contains(&format!("{rel}/{d}"))) {
        return Err(moved());
    }
    Ok(())
}

/// Führt die Entscheidungen aus. Hat sich eine Datei inzwischen geändert, bleibt sie offen.
pub async fn resolve(
    c: &Conn,
    def: &SyncDef,
    base_file: &Path,
    pending: &[Pending],
    decisions: &[Decision],
    cancel: &AtomicBool,
) -> (RunResult, Vec<String>) {
    let root = PathBuf::from(&def.local_dir);
    let mut base = load_base(base_file);
    let mut res = RunResult::default();
    let mut done_keys = Vec::new();
    for d in decisions {
        let Some(p) = pending.iter().find(|p| p.key == d.key) else { continue };
        let rel = p.path.as_str();
        let step: Result<(), String> = async {
            if p.is_dir {
                if d.action == "delete" {
                    // F-13: Ordner nur löschen, wenn er noch so ist wie beim Planen
                    dir_still_deletable(c, def, &root, &base, p).await?;
                }
                match (p.side, d.action.as_str()) {
                    ("local", "delete") => delete_local(&root, rel)?,
                    ("remote", "delete") => c.delete_recursive(&rpath(&def.remote_dir, rel)).await?,
                    ("local", "restore") => c.mkdir_p(&rpath(&def.remote_dir, rel)).await?,
                    ("remote", "restore") => std::fs::create_dir_all(lpath(&root, rel)?).map_err(|e| e.to_string())?,
                    _ => return Err(crate::i18n::tr("rust.sync.unbekannte_aktion")),
                }
                base.files.retain(|f, _| !under(f, rel));
                base.dirs.retain(|x| x != rel && !under(x, rel));
                if d.action == "delete" {
                    res.deleted += p.files;
                }
                return Ok(());
            }
            // Datei: nur handeln, wenn sie noch so ist wie beim Planen
            let (l, r) = now_meta(c, &root, &def.remote_dir, rel).await?;
            if l != p.local || r != p.remote {
                return Err(crate::i18n::trf("rust.sync.hat_sich_inzwischen_geaendert_und", &[("rel", rel.to_string())]));
            }
            // Ziel der Entscheidung: die lokale oder die Server-Fassung soll gelten
            let keep_local = match (p.kind, d.action.as_str()) {
                ("delete", "delete") => {
                    if p.side == "local" {
                        delete_local(&root, rel)?;
                    } else {
                        c.remove_file(&rpath(&def.remote_dir, rel)).await?;
                    }
                    base.files.remove(rel);
                    res.deleted += 1;
                    return Ok(());
                }
                // Wiederherstellen: die vorhandene Seite gilt
                ("delete", "restore") => p.side == "local",
                ("conflict", "local") => true,
                ("conflict", "remote") => false,
                ("conflict", "both") => {
                    if l.is_some() && r.is_some() {
                        // Server-Fassung lokal als Kopie ablegen, dann die lokale hochladen
                        download_to(c, &root, &def.remote_dir, rel, &both_name(rel), cancel).await?;
                        res.downloaded += 1;
                        true
                    } else {
                        // Eine Seite fehlt: die vorhandene auf beide Seiten bringen
                        l.is_some()
                    }
                }
                _ => return Err(crate::i18n::tr("rust.sync.unbekannte_aktion")),
            };
            if keep_local {
                if l.is_none() {
                    c.remove_file(&rpath(&def.remote_dir, rel)).await?;
                    base.files.remove(rel);
                    res.deleted += 1;
                } else {
                    let m = upload(c, &root, &def.remote_dir, rel, cancel).await?;
                    base.files.insert(rel.into(), BaseEntry { size: m.size, lm: m.mtime, rm: m.mtime });
                    res.uploaded += 1;
                }
            } else if r.is_none() {
                delete_local(&root, rel)?;
                base.files.remove(rel);
                res.deleted += 1;
            } else {
                let m = download(c, &root, &def.remote_dir, rel, cancel).await?;
                base.files.insert(rel.into(), BaseEntry { size: m.size, lm: m.mtime, rm: m.mtime });
                res.downloaded += 1;
            }
            Ok(())
        }
        .await;
        match step {
            Ok(()) => done_keys.push(p.key.clone()),
            Err(e) => res.errors.push(e),
        }
    }
    let _ = save_base(base_file, &base);
    (res, done_keys)
}

// ---------------------------------------------------------------------------
// App: ein Worker pro Sync
// ---------------------------------------------------------------------------

struct SyncVerifier {
    app: AppHandle,
    sync_id: String,
}

impl Verifier for SyncVerifier {
    fn status(&self, _state: &'static str) {}
    fn known(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
        session::known_host(&self.app, host, port)
    }
    fn confirm(&self, q: HostKeyQuestion) -> BoxFut<'_, bool> {
        Box::pin(async move {
            let key = format!("sync:{}", self.sync_id);
            session::ask_host_key(&self.app, &key, q).await
        })
    }
    fn save(&self, kh: KnownHost, expected: Option<&str>) -> bool {
        session::save_known_host(&self.app, kh, expected)
    }
    fn kex(&self, host: &str, port: u16, info: &crate::ssh::KexInfo) {
        session::record_kex(&self.app, host, port, info);
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct SyncStatus {
    pub sync_id: String,
    /// "idle" | "connecting" | "scanning" | "syncing" | "error"
    pub state: &'static str,
    pub error: Option<String>,
    pub done: usize,
    pub total: usize,
    pub current: String,
    pub last_run: Option<i64>,
    pub last: Option<RunResult>,
    pub pending: Vec<Pending>,
    pub auto_active: bool,
}

struct Worker {
    id: String,
    def: Mutex<SyncDef>,
    conn: tokio::sync::Mutex<Option<Conn>>,
    /// Nur ein Lauf oder eine Entscheidung gleichzeitig
    busy: tokio::sync::Mutex<()>,
    status: Mutex<SyncStatus>,
    cancel: AtomicBool,
    auto: Mutex<Option<AutoHandle>>,
    /// Zähler für das Schließen einer ungenutzten Verbindung
    gen: std::sync::atomic::AtomicU64,
}

struct AutoHandle {
    stop: Arc<tokio::sync::Notify>,
    _watcher: Option<notify::RecommendedWatcher>,
}

fn workers() -> &'static Mutex<HashMap<String, Arc<Worker>>> {
    static W: OnceLock<Mutex<HashMap<String, Arc<Worker>>>> = OnceLock::new();
    W.get_or_init(Default::default)
}

fn base_dir(app: &AppHandle) -> PathBuf {
    app.state::<AppState>().data_dir.join("sync")
}

fn emit(app: &AppHandle, w: &Worker) {
    let s = w.status.lock().unwrap().clone();
    let _ = app.emit("sync-event", s);
}

fn set_state(app: &AppHandle, w: &Worker, f: impl FnOnce(&mut SyncStatus)) {
    f(&mut w.status.lock().unwrap());
    emit(app, w);
}

fn worker(app: &AppHandle, id: &str) -> AppResult<Arc<Worker>> {
    if let Some(w) = workers().lock().unwrap().get(id) {
        return Ok(w.clone());
    }
    let state = app.state::<AppState>();
    let def = {
        let v = state.vault.lock().unwrap();
        v.data()?.syncs.iter().find(|s| s.id == id).cloned().ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.sync")))?
    };
    let w = Arc::new(Worker {
        id: id.to_string(),
        status: Mutex::new(SyncStatus {
            sync_id: id.to_string(),
            state: "idle",
            error: None,
            done: 0,
            total: 0,
            current: String::new(),
            last_run: None,
            last: None,
            pending: Vec::new(),
            auto_active: false,
        }),
        def: Mutex::new(def),
        conn: tokio::sync::Mutex::new(None),
        busy: tokio::sync::Mutex::new(()),
        cancel: AtomicBool::new(false),
        auto: Mutex::new(None),
        gen: Default::default(),
    });
    // F-02: Hat ein anderer Aufruf inzwischen einen Worker angelegt, gilt dieser.
    // So gibt es pro Sync immer genau einen Worker und damit eine `busy`-Sperre.
    Ok(workers().lock().unwrap().entry(id.to_string()).or_insert(w).clone())
}

/// Läuft gerade ein Sync (Verbinden, Einlesen oder Übertragen)?
pub fn any_running() -> bool {
    let ws: Vec<_> = workers().lock().unwrap().values().cloned().collect();
    ws.iter().any(|w| matches!(w.status.lock().unwrap().state, "connecting" | "scanning" | "syncing"))
}

/// Verbindung holen oder aufbauen. Zugangsdaten kommen beim ersten Mal aus dem Tresor.
async fn conn<'a>(app: &AppHandle, w: &'a Worker) -> Result<tokio::sync::MutexGuard<'a, Option<Conn>>, String> {
    let mut g = w.conn.lock().await;
    if g.as_ref().is_some_and(|c| !c.is_closed()) {
        return Ok(g);
    }
    *g = None;
    let target = {
        let server_id = w.def.lock().unwrap().server_id.clone();
        let state = app.state::<AppState>();
        let v = state.vault.lock().unwrap();
        match v.data() {
            Ok(d) => target_for(d, &server_id).map_err(|e| e.to_string())?.0,
            Err(_) => return Err(crate::i18n::tr("rust.sync.der_tresor_ist_gesperrt_der")),
        }
    };
    set_state(app, w, |s| {
        s.state = "connecting";
        s.error = None;
    });
    let verifier = Arc::new(SyncVerifier { app: app.clone(), sync_id: w.id.clone() });
    let c = Conn::open(SftpHost::first(verifier), &target).await?;
    *g = Some(c);
    Ok(g)
}

/// Ungenutzte Verbindung nach 2 Minuten schließen (nicht bei automatischen Syncs).
fn close_later(w: Arc<Worker>) {
    let gen = w.gen.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        if w.gen.load(Ordering::SeqCst) != gen || w.auto.lock().unwrap().is_some() {
            return;
        }
        if let Some(c) = w.conn.lock().await.take() {
            c.close().await;
        }
    });
}

async fn run_worker(app: &AppHandle, w: &Arc<Worker>) -> Result<(), String> {
    let _busy = w.busy.lock().await;
    w.cancel.store(false, Ordering::SeqCst);
    let def = w.def.lock().unwrap().clone();
    let file = base_path(&base_dir(app), &def.id);
    let result = async {
        // Bricht die Verbindung mitten im Lauf ab: einmal neu verbinden und neu starten
        let mut tries = 0;
        loop {
            tries += 1;
            let g = conn(app, w).await?;
            let c = g.as_ref().unwrap();
            set_state(app, w, |s| {
                s.state = "scanning";
                s.error = None;
                s.done = 0;
                s.total = 0;
                s.current.clear();
            });
            let app2 = app.clone();
            let w2 = w.clone();
            let progress = move |done: usize, total: usize, cur: &str| {
                set_state(&app2, &w2, |s| {
                    s.state = "syncing";
                    s.done = done;
                    s.total = total;
                    s.current = cur.to_string();
                });
            };
            let r = run_once(c, &def, &file, &w.cancel, &progress).await;
            let closed = c.is_closed();
            if r.is_err() && closed {
                drop(g);
                if let Some(old) = w.conn.lock().await.take() {
                    old.close().await;
                }
            }
            match r {
                Err(e) if (is_conn_lost(&e) || closed) && tries < 2 && !w.cancel.load(Ordering::SeqCst) => {
                    log::warn!("Sync: Verbindung verloren, neuer Versuch ({})", strip_conn_lost(e));
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                r => break r.map_err(strip_conn_lost),
            }
        }
    }
    .await;
    match result {
        Ok((res, pending)) => {
            set_state(app, w, |s| {
                s.state = "idle";
                s.error = None;
                s.current.clear();
                s.last_run = Some(now_secs());
                s.last = Some(res);
                s.pending = pending;
            });
        }
        Err(e) => {
            set_state(app, w, |s| {
                s.state = if e == CANCELED { "idle" } else { "error" };
                s.error = if e == CANCELED { None } else { Some(e.clone()) };
                s.current.clear();
            });
            return Err(e);
        }
    }
    if w.auto.lock().unwrap().is_none() {
        close_later(w.clone());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Automatik
// ---------------------------------------------------------------------------

fn stop_auto(w: &Worker) {
    if let Some(h) = w.auto.lock().unwrap().take() {
        h.stop.notify_one();
    }
    w.status.lock().unwrap().auto_active = false;
}

fn start_auto(app: &AppHandle, w: &Arc<Worker>) {
    stop_auto(w);
    let def = w.def.lock().unwrap().clone();
    let stop = Arc::new(tokio::sync::Notify::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let ex = Excludes::new(&def.excludes);
    let root = PathBuf::from(&def.local_dir);
    let root2 = root.clone();
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(ev) = res else { return };
        if matches!(ev.kind, notify::EventKind::Access(_)) {
            return;
        }
        let relevant = ev.paths.iter().any(|p| {
            p.strip_prefix(&root2)
                .ok()
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .is_some_and(|rel| !rel.is_empty() && !rel.split('/').scan(String::new(), |acc, part| {
                    if !acc.is_empty() {
                        acc.push('/');
                    }
                    acc.push_str(part);
                    Some(acc.clone())
                }).any(|prefix| ex.hit(&prefix)))
        });
        if relevant {
            let _ = tx.send(());
        }
    })
    .and_then(|mut wt| {
        use notify::Watcher;
        wt.watch(&root, notify::RecursiveMode::Recursive).map(|_| wt)
    })
    .ok();
    *w.auto.lock().unwrap() = Some(AutoHandle { stop: stop.clone(), _watcher: watcher });
    w.status.lock().unwrap().auto_active = true;
    emit(app, w);

    let app = app.clone();
    let w = w.clone();
    let every = Duration::from_secs(def.interval_secs.clamp(30, 3600) as u64);
    tauri::async_runtime::spawn(async move {
        loop {
            let _ = run_worker(&app, &w).await;
            // Was während des Laufs passiert ist (auch eigene Downloads), zählt nicht
            while rx.try_recv().is_ok() {}
            tokio::select! {
                _ = stop.notified() => break,
                _ = tokio::time::sleep(every) => {}
                Some(_) = rx.recv() => {
                    // 2 Sekunden Ruhe abwarten
                    loop {
                        tokio::select! {
                            _ = stop.notified() => return,
                            r = tokio::time::timeout(Duration::from_secs(2), rx.recv()) => {
                                if r.is_err() { break; }
                            }
                        }
                    }
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Befehle
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct SyncInput {
    id: Option<String>,
    name: String,
    server_id: String,
    local_dir: String,
    remote_dir: String,
    direction: String,
    auto: bool,
    interval_secs: u32,
    excludes: Vec<String>,
}

#[tauri::command]
pub fn sync_defaults() -> Vec<&'static str> {
    DEFAULT_EXCLUDES.to_vec()
}

#[tauri::command]
pub fn sync_save(app: AppHandle, input: SyncInput) -> AppResult<String> {
    let state = app.state::<AppState>();
    state.touch();
    let local_dir = input.local_dir.trim().trim_end_matches(['/', '\\']).to_string();
    let remote_dir = input.remote_dir.trim().to_string();
    let remote_dir = if remote_dir.len() > 1 { remote_dir.trim_end_matches('/').to_string() } else { remote_dir };
    if local_dir.is_empty() || !Path::new(&local_dir).is_dir() {
        return Err(AppError::Invalid(crate::i18n::tr("rust.sync.den_lokalen_ordner_gibt_es")));
    }
    if !remote_dir.starts_with('/') {
        return Err(AppError::Invalid(crate::i18n::tr("rust.sync.der_ordner_auf_dem_server")));
    }
    if !["both", "up", "down"].contains(&input.direction.as_str()) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.sync.unbekannte_richtung")));
    }
    let mut excludes: Vec<String> = Vec::new();
    for e in input.excludes.iter().map(|e| e.trim().to_string()).filter(|e| !e.is_empty()) {
        if !excludes.contains(&e) {
            excludes.push(e);
        }
    }
    let name = match input.name.trim() {
        "" => Path::new(&local_dir).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Sync".into()),
        n => n.to_string(),
    };
    let mut out = String::new();
    let mut reset = false;
    state.vault.lock().unwrap().update(|d| {
        if !d.servers.iter().any(|s| s.id == input.server_id) {
            return Err(AppError::NotFound(crate::i18n::tr("rust.what.server")));
        }
        let def = SyncDef {
            id: input.id.clone().unwrap_or_default(),
            name: name.clone(),
            server_id: input.server_id.clone(),
            local_dir: local_dir.clone(),
            remote_dir: remote_dir.clone(),
            direction: input.direction.clone(),
            auto: input.auto,
            interval_secs: input.interval_secs.clamp(30, 3600),
            excludes: excludes.clone(),
            created_at: now_secs(),
        };
        match input.id.as_ref().and_then(|id| d.syncs.iter_mut().find(|s| &s.id == id)) {
            Some(s) => {
                // Anderer Ordner oder Server: der alte Stand passt nicht mehr
                reset = s.server_id != def.server_id || s.local_dir != def.local_dir || s.remote_dir != def.remote_dir;
                *s = SyncDef { created_at: s.created_at, id: s.id.clone(), ..def };
                out = s.id.clone();
            }
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                d.syncs.push(SyncDef { id: id.clone(), ..def });
                out = id;
            }
        }
        Ok(())
    })?;
    if reset {
        let _ = std::fs::remove_file(base_path(&base_dir(&app), &out));
    }
    let def = state.vault.lock().unwrap().data()?.syncs.iter().find(|s| s.id == out).cloned();
    if let Some(def) = def {
        let w = worker(&app, &out)?;
        let server_changed = w.def.lock().unwrap().server_id != def.server_id;
        *w.def.lock().unwrap() = def.clone();
        if reset {
            w.status.lock().unwrap().pending.clear();
        }
        if server_changed {
            let w2 = w.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(c) = w2.conn.lock().await.take() {
                    c.close().await;
                }
            });
        }
        if def.auto {
            start_auto(&app, &w);
        } else {
            stop_auto(&w);
            emit(&app, &w);
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn sync_delete(app: AppHandle, id: String) -> AppResult<()> {
    let state = app.state::<AppState>();
    state.touch();
    let w = workers().lock().unwrap().remove(&id);
    if let Some(w) = w {
        stop_auto(&w);
        w.cancel.store(true, Ordering::SeqCst);
        if let Some(c) = w.conn.lock().await.take() {
            c.close().await;
        }
    }
    let _ = std::fs::remove_file(base_path(&base_dir(&app), &id));
    let r = state.vault.lock().unwrap().update(|d| {
        d.syncs.retain(|s| s.id != id);
        Ok(())
    });
    r
}

#[tauri::command]
pub async fn sync_run(app: AppHandle, id: String) -> AppResult<SyncStatus> {
    app.state::<AppState>().touch();
    let w = worker(&app, &id)?;
    run_worker(&app, &w).await.map_err(AppError::Invalid)?;
    let s = w.status.lock().unwrap().clone();
    Ok(s)
}

#[tauri::command]
pub fn sync_cancel(id: String) {
    if let Some(w) = workers().lock().unwrap().get(&id) {
        w.cancel.store(true, Ordering::SeqCst);
    }
}

#[tauri::command]
pub async fn sync_resolve(app: AppHandle, id: String, decisions: Vec<Decision>) -> AppResult<SyncStatus> {
    app.state::<AppState>().touch();
    let w = worker(&app, &id)?;
    let res = {
        let _busy = w.busy.lock().await;
        w.cancel.store(false, Ordering::SeqCst);
        let def = w.def.lock().unwrap().clone();
        let file = base_path(&base_dir(&app), &def.id);
        let pending = w.status.lock().unwrap().pending.clone();
        set_state(&app, &w, |s| {
            s.state = "syncing";
            s.current.clear();
        });
        let g = conn(&app, &w).await.map_err(|e| {
            set_state(&app, &w, |s| {
                s.state = "error";
                s.error = Some(e.clone());
            });
            AppError::Invalid(e)
        })?;
        let (res, done) = resolve(g.as_ref().unwrap(), &def, &file, &pending, &decisions, &w.cancel).await;
        set_state(&app, &w, |s| {
            s.state = "idle";
            s.pending.retain(|p| !done.contains(&p.key));
        });
        res
    };
    if w.auto.lock().unwrap().is_none() {
        close_later(w.clone());
    }
    if !res.errors.is_empty() {
        return Err(AppError::Invalid(res.errors.join("\n")));
    }
    let s = w.status.lock().unwrap().clone();
    Ok(s)
}

/// Stand aller Syncs für die Oberfläche. Startet dabei automatische Syncs, die noch nicht laufen.
#[tauri::command]
pub fn sync_status(app: AppHandle) -> AppResult<Vec<SyncStatus>> {
    let defs = {
        let state = app.state::<AppState>();
        let v = state.vault.lock().unwrap();
        v.data()?.syncs.clone()
    };
    let mut out = Vec::new();
    for def in defs {
        let w = worker(&app, &def.id)?;
        if def.auto && w.auto.lock().unwrap().is_none() {
            start_auto(&app, &w);
        }
        let s = w.status.lock().unwrap().clone();
        out.push(s);
    }
    Ok(out)
}

/// Läuft gerade ein automatischer Sync zu diesem Server? Für den Hinweis beim Löschen.
pub fn stop_for_server(server_id: &str) {
    let list: Vec<Arc<Worker>> = workers().lock().unwrap().values().cloned().collect();
    for w in list {
        if w.def.lock().unwrap().server_id == server_id {
            stop_auto(&w);
            workers().lock().unwrap().remove(&w.id);
        }
    }
}

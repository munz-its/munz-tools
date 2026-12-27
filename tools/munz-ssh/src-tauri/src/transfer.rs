// SPDX-License-Identifier: GPL-3.0-only
//! Übertragungs-Engine.
//!
//! - Planen: Quellen aufklappen (Ordner mit oder ohne Unterordner), Konflikte am Ziel finden.
//! - Ausführen: bis zu N Worker, jeder mit eigener SFTP-Verbindung (gestaffelter Aufbau).
//!   Kleine Dateien laufen am Stück, große werden in Stücke geteilt und über alle Worker verteilt.
//!   Stücke großer Dateien belegen höchstens die Hälfte der Verbindungen, solange kleine warten.
//! - Sicherheit: Jede Datei landet zuerst in einer Temp-Datei (.munz-part). Erst nach der
//!   Prüfung (Größe, bei geteilten Dateien SHA-256) ersetzt sie das Ziel.
//! - Fehler: Vorübergehende Fehler (Leitung, Verbindung) werden mit steigender Pause wiederholt
//!   und setzen an der bestätigten Stelle fort. Endgültige Fehler (Rechte, fehlt, voll) sofort.
//! - Tresor gesperrt: Die Warteschlange pausiert und läuft nach dem Entsperren weiter.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, Semaphore};

use crate::sftp::{self, Conn, ErrKind, Hooks, RangeTask, SftpHost, UploadOpts, XferError};

/// Versuche ohne Fortschritt bei vorübergehenden Fehlern. Kommt ein Versuch voran, zählt er nicht.
const MAX_ATTEMPTS: u32 = 6;
/// Pause vor dem n-ten Versuch in Sekunden
const BACKOFF: [u64; 6] = [0, 1, 2, 4, 8, 16];
const IDLE_CLOSE: Duration = Duration::from_secs(60);
/// So viele fertige Aufträge bleiben in der Liste, ältere fallen heraus
const KEEP_FINISHED: usize = 2000;
/// Gleichzeitige Anfragen beim Einlesen von Ordnern und Anlegen
const PREP_PARALLEL: usize = 16;
/// Ab dieser Größe wird eine Datei geteilt, wenn sonst Verbindungen frei blieben
const DYN_SPLIT_MIN: u64 = 16 * 1024 * 1024;
const DYN_CHUNK_MIN: u64 = 4 * 1024 * 1024;
/// Höchstzahl Verbindungen (Automatik und manuell)
pub const MAX_CONNS: usize = 16;
/// Automatik: Startwert und Untergrenze
const AUTO_START: usize = 4;
const AUTO_MIN: usize = 2;
/// Automatik: Schritt beim Hinzufügen, Messfenster, Pause nach einem Rückschritt
const AUTO_STEP: usize = 2;
const AUTO_WINDOW: Duration = Duration::from_secs(4);
const AUTO_HOLD: Duration = Duration::from_secs(20);
/// Mehr Verbindungen gelten nur als Gewinn, wenn das Tempo um mindestens so viel steigt
const AUTO_GAIN: f64 = 1.10;
/// Automatik: ab dieser Größe wird geteilt
const AUTO_SPLIT: u64 = 64 * 1024 * 1024;
/// Automatik: Teile pro möglicher Verbindung und Grenzen der Teilgröße
const AUTO_PARTS_PER_CONN: u64 = 2;
const AUTO_CHUNK_MIN: u64 = 16 * 1024 * 1024;
const AUTO_CHUNK_MAX: u64 = 1024 * 1024 * 1024;
/// Gleichzeitige Dateien pro Verbindung (kleine Dateien)
const FILES_PER_CONN: usize = 32;

// ---------------------------------------------------------------------------
// Verbindungen für Worker
// ---------------------------------------------------------------------------

pub struct ConnFactory {
    target: Arc<crate::creds::Creds>,
    pinned: String,
    /// Höchstens 2 Verbindungen gleichzeitig im Aufbau (MaxStartups, fail2ban)
    connecting: Semaphore,
}

impl ConnFactory {
    pub fn new(target: Arc<crate::creds::Creds>, pinned: String) -> Self {
        Self { target, pinned, connecting: Semaphore::new(2) }
    }
    pub async fn open(&self) -> Result<Conn, OpenError> {
        // Zuerst die Zugangsdaten: bei gesperrtem Tresor gar nicht erst ans Netz
        let target = self.target.get().map_err(|e| {
            if e == crate::creds::locked() {
                OpenError::Locked
            } else {
                OpenError::Failed(e)
            }
        })?;
        let _permit = self.connecting.acquire().await.map_err(|_| OpenError::Failed("Beendet.".to_string()))?;
        Conn::open(SftpHost::pinned(self.pinned.clone()), &target).await.map_err(OpenError::Failed)
    }
}

#[derive(Debug)]
pub enum OpenError {
    /// Tresor gesperrt: warten, nicht als Fehlversuch zählen
    Locked,
    Failed(String),
}

// ---------------------------------------------------------------------------
// Planung
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Up,
    Down,
}

#[derive(Deserialize, Clone, Debug)]
pub struct SourceSpec {
    pub path: String,
    /// Bei Ordnern: Unterordner mitnehmen
    pub recursive: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Conflict {
    pub file_id: String,
    pub name: String,
    pub dst: String,
    pub src_size: u64,
    pub src_mtime: Option<i64>,
    pub dst_size: u64,
    pub dst_mtime: Option<i64>,
    pub dst_is_dir: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct PlanSummary {
    pub batch_id: String,
    pub files: usize,
    pub bytes: u64,
    pub dirs: usize,
    pub conflicts: Vec<Conflict>,
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug)]
struct PlannedFile {
    id: String,
    src: String,
    dst: String,
    size: u64,
    mtime: Option<i64>,
}

#[derive(Clone, Debug)]
struct DstInfo {
    is_dir: bool,
    size: u64,
    mtime: Option<i64>,
    mode: Option<u32>,
}

/// Inhalt eines Zielordners: Ordner und Name -> Info
type Listed = (String, HashMap<String, DstInfo>);

pub struct Plan {
    dir: Direction,
    dirs: Vec<String>,
    files: Vec<PlannedFile>,
    /// Inhalt der Zielordner: Ordner -> Name -> Info
    listing: HashMap<String, HashMap<String, DstInfo>>,
    /// Dateien mit unzulässigem Namen vom Server, übersprungen (Befund H1)
    skipped: Vec<String>,
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn local_mtime(meta: &std::fs::Metadata) -> Option<i64> {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
}

fn local_join(dir: &str, name: &str) -> String {
    Path::new(dir).join(name).to_string_lossy().to_string()
}

fn local_parent(p: &str) -> String {
    Path::new(p).parent().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
}

fn local_name(p: &str) -> String {
    Path::new(p).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
}

/// Quellen aufklappen und Konflikte am Ziel finden.
pub async fn plan(conn: &Conn, dir: Direction, sources: Vec<SourceSpec>, dest_dir: String) -> Result<Plan, String> {
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    match dir {
        Direction::Up => {
            let dest = dest_dir.clone();
            let (d, f) = tokio::task::spawn_blocking(move || plan_local_sources(sources, &dest))
                .await
                .map_err(|e| e.to_string())??;
            dirs = d;
            files = f;
        }
        Direction::Down => {
            for s in sources {
                let attrs = conn
                    .stat(&s.path)
                    .await?
                    .ok_or_else(|| crate::i18n::trf("rust.transfer.existiert_nicht_mehr", &[("path", s.path.clone())]))?;
                let name = sftp::file_name(&s.path);
                let base = match crate::safename::join_nolink(Path::new(&dest_dir), &name) {
                    Ok(p) => p.to_string_lossy().to_string(),
                    Err(why) => {
                        skipped.push(crate::i18n::trf("rust.transfer.uebersprungen", &[("why", why.to_string())]));
                        continue;
                    }
                };
                if attrs.is_dir() {
                    dirs.push(base.clone());
                    // Ordner ebenenweise parallel einlesen (ohne Symlink-Ordnern zu folgen, gegen Schleifen)
                    let mut level = vec![(s.path.clone(), base)];
                    while !level.is_empty() {
                        let listed: Vec<_> = stream::iter(std::mem::take(&mut level))
                            .map(|(rdir, ldir)| async move { conn.list(&rdir).await.map(|l| (rdir, ldir, l)) })
                            .buffered(PREP_PARALLEL)
                            .collect()
                            .await;
                        for item in listed {
                          let (rdir, ldir, entries) = item?;
                          for e in entries {
                            let rp = sftp::join(&rdir, &e.name);
                            let lp = match crate::safename::join_nolink(Path::new(&ldir), &e.name) {
                                Ok(p) => p.to_string_lossy().to_string(),
                                Err(why) => {
                                    skipped.push(crate::i18n::trf("rust.transfer.uebersprungen", &[("why", why.to_string())]));
                                    continue;
                                }
                            };
                            match e.kind {
                                "dir" => {
                                    if s.recursive {
                                        dirs.push(lp.clone());
                                        level.push((rp, lp));
                                    }
                                }
                                "link" if e.link_dir => {}
                                _ => files.push(PlannedFile {
                                    id: new_id(),
                                    src: rp,
                                    dst: lp,
                                    size: e.size,
                                    mtime: e.mtime.map(|m| m as i64),
                                }),
                            }
                          }
                        }
                    }
                } else {
                    files.push(PlannedFile {
                        id: new_id(),
                        src: s.path.clone(),
                        dst: base,
                        size: attrs.size.unwrap_or(0),
                        mtime: attrs.mtime.map(|m| m as i64),
                    });
                }
            }
        }
    }

    // Zielordner einmal auflisten statt jede Datei einzeln abzufragen
    let mut listing: HashMap<String, HashMap<String, DstInfo>> = HashMap::new();
    let parents: HashSet<String> = files
        .iter()
        .map(|f| match dir {
            Direction::Up => sftp::parent(&f.dst),
            Direction::Down => local_parent(&f.dst),
        })
        .collect();
    if dir == Direction::Up {
        let listed: Vec<Result<Listed, String>> = stream::iter(parents)
            .map(|p| async move {
                let mut m = HashMap::new();
                if conn.stat(&p).await?.is_some_and(|a| a.is_dir()) {
                    for e in conn.list(&p).await? {
                        m.insert(
                            e.name.clone(),
                            DstInfo {
                                is_dir: e.kind == "dir" || e.link_dir,
                                size: e.size,
                                mtime: e.mtime.map(|x| x as i64),
                                mode: e.mode,
                            },
                        );
                    }
                }
                Ok((p, m))
            })
            .buffer_unordered(PREP_PARALLEL)
            .collect()
            .await;
        for r in listed {
            let (p, m) = r?;
            listing.insert(p, m);
        }
        return Ok(Plan { dir, dirs, files, listing, skipped });
    }
    for p in parents {
        let mut m = HashMap::new();
        match dir {
            Direction::Up => unreachable!(),
            Direction::Down => {
                if let Ok(rd) = std::fs::read_dir(&p) {
                    for e in rd.flatten() {
                        if let Ok(meta) = e.metadata() {
                            m.insert(
                                e.file_name().to_string_lossy().to_string(),
                                DstInfo { is_dir: meta.is_dir(), size: meta.len(), mtime: local_mtime(&meta), mode: None },
                            );
                        }
                    }
                }
            }
        }
        listing.insert(p, m);
    }
    Ok(Plan { dir, dirs, files, listing, skipped })
}

fn plan_local_sources(sources: Vec<SourceSpec>, dest_dir: &str) -> Result<(Vec<String>, Vec<PlannedFile>), String> {
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for s in sources {
        let src = PathBuf::from(&s.path);
        let meta = std::fs::metadata(&src).map_err(|e| format!("{}: {e}", s.path))?;
        let name = local_name(&s.path);
        if meta.is_dir() {
            let base = sftp::join(dest_dir, &name);
            dirs.push(base.clone());
            let walker = walkdir::WalkDir::new(&src)
                .min_depth(1)
                .max_depth(if s.recursive { usize::MAX } else { 1 })
                .follow_links(false);
            for entry in walker {
                let entry = entry.map_err(|e| e.to_string())?;
                let rel = entry.path().strip_prefix(&src).map_err(|e| e.to_string())?;
                let rel_unix = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("/");
                let dst = sftp::join(&base, &rel_unix);
                let ft = entry.file_type();
                if ft.is_dir() {
                    dirs.push(dst);
                } else if ft.is_file() {
                    let m = entry.metadata().map_err(|e| e.to_string())?;
                    files.push(PlannedFile {
                        id: new_id(),
                        src: entry.path().to_string_lossy().to_string(),
                        dst,
                        size: m.len(),
                        mtime: local_mtime(&m),
                    });
                }
            }
        } else {
            files.push(PlannedFile {
                id: new_id(),
                src: s.path.clone(),
                dst: sftp::join(dest_dir, &name),
                size: meta.len(),
                mtime: local_mtime(&meta),
            });
        }
    }
    Ok((dirs, files))
}

impl Plan {
    pub fn summary(&self, batch_id: &str) -> PlanSummary {
        let mut conflicts = Vec::new();
        for f in &self.files {
            if let Some(info) = self.dst_info(f) {
                conflicts.push(Conflict {
                    file_id: f.id.clone(),
                    name: self.name_of(&f.dst),
                    dst: f.dst.clone(),
                    src_size: f.size,
                    src_mtime: f.mtime,
                    dst_size: info.size,
                    dst_mtime: info.mtime,
                    dst_is_dir: info.is_dir,
                });
            }
        }
        PlanSummary {
            batch_id: batch_id.to_string(),
            files: self.files.len(),
            bytes: self.files.iter().map(|f| f.size).sum(),
            dirs: self.dirs.len(),
            conflicts,
            skipped: self.skipped.clone(),
        }
    }

    fn parent_of(&self, p: &str) -> String {
        match self.dir {
            Direction::Up => sftp::parent(p),
            Direction::Down => local_parent(p),
        }
    }
    fn name_of(&self, p: &str) -> String {
        match self.dir {
            Direction::Up => sftp::file_name(p),
            Direction::Down => local_name(p),
        }
    }
    fn dst_info(&self, f: &PlannedFile) -> Option<&DstInfo> {
        self.listing.get(&self.parent_of(&f.dst)).and_then(|m| m.get(&self.name_of(&f.dst)))
    }

    /// Freien Namen nach dem Muster "name (2).ext" finden.
    fn free_name(&mut self, dst: &str) -> String {
        let parent = self.parent_of(dst);
        let name = self.name_of(dst);
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
            _ => (name.clone(), String::new()),
        };
        let taken = self.listing.entry(parent.clone()).or_default();
        let mut n = 2;
        loop {
            let candidate = format!("{stem} ({n}){ext}");
            if !taken.contains_key(&candidate) {
                taken.insert(
                    candidate.clone(),
                    DstInfo { is_dir: false, size: 0, mtime: None, mode: None },
                );
                return match self.dir {
                    Direction::Up => sftp::join(&parent, &candidate),
                    Direction::Down => local_join(&parent, &candidate),
                };
            }
            n += 1;
        }
    }
}

// ---------------------------------------------------------------------------
// Aufträge
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Queued,
    Running,
    Verifying,
    Done,
    Failed,
    Canceled,
}

impl JobState {
    fn is_final(self) -> bool {
        matches!(self, JobState::Done | JobState::Failed | JobState::Canceled)
    }
}

pub struct Job {
    pub id: String,
    pub batch: String,
    pub dir: Direction,
    pub src: String,
    pub dst: String,
    pub name: String,
    pub size: u64,
    mtime: Option<i64>,
    /// Rechte der überschriebenen Server-Datei, damit z. B. 0600 oder 0755 bleibt
    keep_mode: Option<u32>,
    tmp: String,
    bytes: AtomicU64,
    cancel: AtomicBool,
    chunks_total: AtomicU32,
    chunks_left: AtomicU32,
    /// Stückgröße dieses Auftrags, beim Teilen festgelegt (Befund N1)
    chunk_bytes: AtomicU64,
    /// Ungeteilter Upload: alle Bytes bestätigt, Rechte und Zeit schon gesetzt
    fast_done: AtomicBool,
    /// Zahl der Wiederholungen
    retries: AtomicU32,
    state: Mutex<JobState>,
    error: Mutex<Option<String>>,
    note: Mutex<Option<String>>,
    started: Mutex<Option<Instant>>,
    finished: Mutex<Option<Instant>>,
}

impl Job {
    pub fn state(&self) -> JobState {
        *self.state.lock().unwrap()
    }
    fn set_state(&self, s: JobState) {
        let mut st = self.state.lock().unwrap();
        if !st.is_final() {
            *st = s;
        }
    }
    /// Setzt einen Endzustand genau einmal. `true`, wenn dieser Aufruf ihn gesetzt hat.
    fn finish(&self, s: JobState, error: Option<String>) -> bool {
        let mut st = self.state.lock().unwrap();
        if st.is_final() {
            return false;
        }
        *st = s;
        *self.error.lock().unwrap() = error;
        *self.finished.lock().unwrap() = Some(Instant::now());
        true
    }
    fn chunk_range(&self, idx: u32) -> (u64, u64) {
        let chunk = self.chunk_bytes.load(Ordering::SeqCst).max(1);
        let start = idx as u64 * chunk;
        (start.min(self.size), (start + chunk).min(self.size))
    }
}

/// Arbeitseinheit. `attempt` zählt Fehlversuche ohne Fortschritt, `from` ist die Stelle zum Fortsetzen.
#[derive(Clone)]
enum Unit {
    /// Erste Einheit eines Auftrags: entscheidet über Teilen oder überträgt ganz
    Start(Arc<Job>, u32),
    /// Ganze Datei ab `from` (Fortsetzung eines ungeteilten Auftrags)
    Whole(Arc<Job>, u32, u64),
    /// Stück `idx` ab `from`
    Chunk(Arc<Job>, u32, u32, u64),
    /// Alle Stücke fertig, Prüfung und Umbenennen stehen aus
    Finalize(Arc<Job>, u32),
}

impl Unit {
    fn job(&self) -> &Arc<Job> {
        match self {
            Unit::Start(j, _) | Unit::Whole(j, _, _) | Unit::Chunk(j, _, _, _) | Unit::Finalize(j, _) => j,
        }
    }
    fn attempt(&self) -> u32 {
        match self {
            Unit::Start(_, a) | Unit::Whole(_, a, _) | Unit::Chunk(_, _, a, _) | Unit::Finalize(_, a) => *a,
        }
    }
    fn with_attempt(&self, a: u32) -> Unit {
        match self.clone() {
            Unit::Start(j, _) => Unit::Start(j, a),
            Unit::Whole(j, _, f) => Unit::Whole(j, a, f),
            Unit::Chunk(j, i, _, f) => Unit::Chunk(j, i, a, f),
            Unit::Finalize(j, _) => Unit::Finalize(j, a),
        }
    }
    fn is_part(&self) -> bool {
        matches!(self, Unit::Chunk(..))
    }
}

/// Fehler einer Einheit mit den Einheiten, die fortgesetzt werden sollen.
struct Failure {
    err: XferError,
    retry: Vec<Unit>,
    /// Der Versuch kam voran: zählt nicht als Fehlversuch
    progressed: bool,
}

impl Failure {
    fn of(err: XferError, unit: Unit) -> Self {
        Self { err, retry: vec![unit], progressed: false }
    }
}

#[derive(Clone, Debug)]
pub struct EngineConfig {
    /// Automatik: Verbindungen nach gemessenem Tempo, Teilung nach Verbindungen
    pub auto: bool,
    /// Verbindungen im manuellen Modus
    pub max_conns: usize,
    pub split_bytes: u64,
    pub chunk_bytes: u64,
    pub verify: bool,
}

/// Teilgröße im Automatikmodus: etwa zwei Teile pro möglicher Verbindung,
/// mindestens 16 MB und höchstens 1 GB pro Teil.
pub fn auto_chunk(size: u64, conns: usize) -> u64 {
    size.div_ceil(conns as u64 * AUTO_PARTS_PER_CONN).clamp(AUTO_CHUNK_MIN, AUTO_CHUNK_MAX)
}

/// Regelt im Automatikmodus die Zahl der Verbindungen (Bergsteigen):
/// eine Stufe mehr probieren, behalten wenn das Tempo spürbar steigt, sonst zurück und eine Weile warten.
#[derive(Debug)]
pub struct AutoTune {
    last: Instant,
    last_bytes: u64,
    prev_rate: f64,
    probing: bool,
    hold_until: Option<Instant>,
}

impl AutoTune {
    pub fn new(now: Instant, bytes: u64) -> Self {
        Self { last: now, last_bytes: bytes, prev_rate: 0.0, probing: false, hold_until: None }
    }

    /// Neuer Zielwert für die Verbindungen. `demand`: es warten Einheiten, mehr Verbindungen hätten zu tun.
    /// `cap`: Obergrenze (16 oder weniger, wenn der Server keine weiteren zulässt).
    pub fn step(&mut self, now: Instant, bytes: u64, demand: bool, target: usize, cap: usize) -> usize {
        let dt = now.duration_since(self.last);
        if dt < AUTO_WINDOW {
            return target;
        }
        let rate = bytes.saturating_sub(self.last_bytes) as f64 / dt.as_secs_f64();
        self.last = now;
        self.last_bytes = bytes;
        let cap = cap.clamp(1, MAX_CONNS);
        let mut t = target.min(cap);
        if !demand {
            self.probing = false;
            self.prev_rate = rate;
            return t;
        }
        if self.probing {
            self.probing = false;
            if rate < self.prev_rate * AUTO_GAIN {
                // Die letzte Stufe hat nichts gebracht: zurück und eine Weile so lassen
                t = t.saturating_sub(AUTO_STEP).max(AUTO_MIN.min(cap));
                self.hold_until = Some(now + AUTO_HOLD);
                self.prev_rate = rate;
                return t;
            }
        }
        if self.hold_until.is_some_and(|h| now < h) {
            self.prev_rate = rate;
            return t;
        }
        if t < cap {
            t = (t + AUTO_STEP).min(cap);
            self.probing = true;
        }
        self.prev_rate = rate;
        t
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct JobView {
    pub id: String,
    pub batch: String,
    pub dir: Direction,
    pub name: String,
    pub src: String,
    pub dst: String,
    pub size: u64,
    pub bytes: u64,
    pub state: JobState,
    pub error: Option<String>,
    pub note: Option<String>,
    pub chunks: u32,
    pub retries: u32,
    pub seconds: f64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Snapshot {
    pub jobs: Vec<JobView>,
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub speed: f64,
    pub running: usize,
    pub queued: usize,
    pub done: usize,
    pub failed: usize,
    pub canceled: usize,
    /// Verbindungen, die gerade übertragen
    pub connections: usize,
    /// Tresor gesperrt: Warteschlange wartet auf das Entsperren
    pub paused: bool,
}

pub trait ProgressSink: Send + Sync + 'static {
    fn progress(&self, snap: Snapshot);
}

#[derive(Default)]
struct Queues {
    /// Start-, Ganz- und Abschluss-Einheiten
    files: VecDeque<Unit>,
    /// Stücke geteilter Dateien
    parts: VecDeque<Unit>,
}

impl Queues {
    fn len(&self) -> usize {
        self.files.len() + self.parts.len()
    }
    fn push_back(&mut self, u: Unit) {
        if u.is_part() {
            self.parts.push_back(u)
        } else {
            self.files.push_back(u)
        }
    }
    fn push_front(&mut self, u: Unit) {
        if u.is_part() {
            self.parts.push_front(u)
        } else {
            self.files.push_front(u)
        }
    }
}

pub struct Engine {
    factory: Arc<ConnFactory>,
    cfg: Mutex<EngineConfig>,
    queue: Mutex<Queues>,
    jobs: Mutex<Vec<Arc<Job>>>,
    workers: AtomicUsize,
    /// Worker mit einer Einheit in Arbeit
    busy: AtomicUsize,
    /// davon mit Stücken
    busy_parts: AtomicUsize,
    notify: Notify,
    sink: Arc<dyn ProgressSink>,
    ticker: AtomicBool,
    closed: AtomicBool,
    paused: AtomicBool,
    /// Worker mit offener Verbindung
    live: AtomicUsize,
    /// Automatik: aktueller Zielwert und Obergrenze
    target: AtomicUsize,
    auto_cap: AtomicUsize,
    tune: Mutex<Option<AutoTune>>,
}

impl Engine {
    pub fn new(factory: Arc<ConnFactory>, cfg: EngineConfig, sink: Arc<dyn ProgressSink>) -> Arc<Self> {
        Arc::new(Self {
            factory,
            cfg: Mutex::new(cfg),
            queue: Mutex::new(Queues::default()),
            jobs: Mutex::new(Vec::new()),
            workers: AtomicUsize::new(0),
            busy: AtomicUsize::new(0),
            busy_parts: AtomicUsize::new(0),
            notify: Notify::new(),
            sink,
            ticker: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            live: AtomicUsize::new(0),
            target: AtomicUsize::new(AUTO_START),
            auto_cap: AtomicUsize::new(MAX_CONNS),
            tune: Mutex::new(None),
        })
    }

    pub fn set_config(&self, cfg: EngineConfig) {
        *self.cfg.lock().unwrap() = cfg;
    }

    fn cfg(&self) -> EngineConfig {
        self.cfg.lock().unwrap().clone()
    }

    /// Verbindungen, die gerade erlaubt sind (Automatik: aktueller Zielwert).
    fn max_conns(&self) -> usize {
        let cfg = self.cfg();
        if cfg.auto {
            self.target.load(Ordering::SeqCst).clamp(1, MAX_CONNS)
        } else {
            cfg.max_conns.clamp(1, MAX_CONNS)
        }
    }

    /// Obergrenze für die Teilung: so viele Verbindungen kann es höchstens geben.
    fn conn_ceiling(&self) -> usize {
        let cfg = self.cfg();
        if cfg.auto {
            self.auto_cap.load(Ordering::SeqCst).clamp(1, MAX_CONNS)
        } else {
            cfg.max_conns.clamp(1, MAX_CONNS)
        }
    }

    /// Automatik nachregeln (aus dem Ticker, etwa alle 4 s wirksam).
    fn auto_tune(self: &Arc<Self>, done_bytes: u64) {
        if !self.cfg().auto {
            return;
        }
        let demand = self.queue.lock().unwrap().len() > 0;
        let now = Instant::now();
        let cur = self.target.load(Ordering::SeqCst);
        let cap = self.auto_cap.load(Ordering::SeqCst);
        let next = {
            let mut t = self.tune.lock().unwrap();
            let tune = t.get_or_insert_with(|| AutoTune::new(now, done_bytes));
            tune.step(now, done_bytes, demand, cur, cap)
        };
        if next != cur {
            log::info!("Automatik: {cur} -> {next} Verbindungen");
            self.target.store(next, Ordering::SeqCst);
            if next > cur {
                self.wake();
            }
        }
    }

    /// Plan mit Entscheidungen zu Konflikten übernehmen und starten.
    /// `decisions`: file_id -> "overwrite" | "skip" | "rename". Fehlt eine Entscheidung, wird übersprungen.
    pub async fn commit(
        self: &Arc<Self>,
        conn: &Conn,
        batch_id: &str,
        mut plan: Plan,
        decisions: HashMap<String, String>,
    ) -> Result<usize, String> {
        // Ordner anlegen
        let mut dirs = plan.dirs.clone();
        dirs.sort();
        dirs.dedup();
        match plan.dir {
            Direction::Up => make_remote_dirs(conn, &dirs).await?,
            Direction::Down => {
                let d2 = dirs.clone();
                tokio::task::spawn_blocking(move || {
                    for d in d2 {
                        std::fs::create_dir_all(&d).map_err(|e| crate::i18n::trf("rust.transfer.text", &[("d", d.to_string()), ("e", e.to_string())]))?;
                    }
                    Ok::<_, String>(())
                })
                .await
                .map_err(|e| e.to_string())??;
            }
        }

        let files = std::mem::take(&mut plan.files);
        let mut jobs = Vec::new();
        for f in files {
            let existing = plan.dst_info(&f).cloned();
            let mut dst = f.dst.clone();
            let mut keep_mode = None;
            if let Some(info) = existing {
                match decisions.get(&f.id).map(|s| s.as_str()) {
                    Some("overwrite") => {
                        if info.is_dir {
                            continue;
                        }
                        keep_mode = info.mode;
                    }
                    Some("rename") => dst = plan.free_name(&f.dst),
                    _ => continue,
                }
            }
            let name = plan.name_of(&dst);
            let tmp = match plan.dir {
                Direction::Up => sftp::join(&sftp::parent(&dst), &format!(".{name}.munz-part")),
                Direction::Down => format!("{dst}.munz-part"),
            };
            jobs.push(Arc::new(Job {
                id: f.id,
                batch: batch_id.to_string(),
                dir: plan.dir,
                src: f.src,
                dst,
                name,
                size: f.size,
                mtime: f.mtime,
                keep_mode,
                tmp,
                bytes: AtomicU64::new(0),
                cancel: AtomicBool::new(false),
                chunks_total: AtomicU32::new(1),
                chunks_left: AtomicU32::new(1),
                chunk_bytes: AtomicU64::new(0),
                fast_done: AtomicBool::new(false),
                retries: AtomicU32::new(0),
                state: Mutex::new(JobState::Queued),
                error: Mutex::new(None),
                note: Mutex::new(None),
                started: Mutex::new(None),
                finished: Mutex::new(None),
            }));
        }
        let n = jobs.len();
        {
            let mut q = self.queue.lock().unwrap();
            for j in &jobs {
                q.push_back(Unit::Start(j.clone(), 0));
            }
        }
        {
            let mut all = self.jobs.lock().unwrap();
            all.extend(jobs);
            prune_finished(&mut all);
        }
        self.wake();
        Ok(n)
    }

    /// Worker starten, solange Einheiten warten und keiner frei ist, und schlafende wecken.
    fn wake(self: &Arc<Self>) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let max = self.max_conns();
        loop {
            let queued = self.queue.lock().unwrap().len();
            let cur = self.workers.load(Ordering::SeqCst);
            let idle = cur.saturating_sub(self.busy.load(Ordering::SeqCst));
            if cur >= max || idle >= queued {
                break;
            }
            if self
                .workers
                .compare_exchange(cur, cur + 1, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                let me = self.clone();
                tokio::spawn(async move { me.worker().await });
            }
        }
        self.notify.notify_waiters();
        self.start_ticker();
    }

    /// Nächste Einheit. Stücke belegen höchstens die Hälfte der Verbindungen, solange
    /// ganze Dateien warten, damit eine große Datei kleine nicht ausbremst.
    /// `room`: Der Worker hat schon Dateien in Arbeit. Dann nur eine weitere ganze Datei,
    /// deren Rest in `room` Bytes passt (kleine Dateien laufen gleichzeitig über eine Verbindung).
    fn pop(&self, room: Option<u64>) -> Option<Unit> {
        let mut q = self.queue.lock().unwrap();
        let unit = if let Some(room) = room {
            let fits = match q.files.front() {
                Some(Unit::Finalize(..)) => true,
                Some(u) => {
                    let j = u.job();
                    j.size.saturating_sub(j.bytes.load(Ordering::Relaxed)) <= room
                }
                None => false,
            };
            if fits {
                q.files.pop_front()
            } else {
                None
            }
        } else {
            let max = self.max_conns();
            let parts_cap = if q.files.is_empty() { max } else { max.div_ceil(2) };
            if !q.parts.is_empty() && self.busy_parts.load(Ordering::SeqCst) < parts_cap {
                q.parts.pop_front()
            } else if let Some(u) = q.files.pop_front() {
                Some(u)
            } else {
                q.parts.pop_front()
            }
        };
        if let Some(u) = &unit {
            self.busy.fetch_add(1, Ordering::SeqCst);
            if u.is_part() {
                self.busy_parts.fetch_add(1, Ordering::SeqCst);
            }
        }
        unit
    }

    fn release(&self, was_part: bool) {
        self.busy.fetch_sub(1, Ordering::SeqCst);
        if was_part {
            self.busy_parts.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Worker beenden, wenn es mehr gibt als erlaubt (Automatik hat heruntergeregelt).
    fn too_many_workers(&self) -> bool {
        let max = self.max_conns();
        loop {
            let cur = self.workers.load(Ordering::SeqCst);
            if cur <= max {
                return false;
            }
            if self.workers.compare_exchange(cur, cur - 1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                return true;
            }
        }
    }

    /// Nächstes wartendes Stück derselben Datei, damit die Pipeline ohne Pause weiterläuft.
    fn pop_part_of(&self, job: &Arc<Job>) -> Option<(u32, u32, u64)> {
        let mut q = self.queue.lock().unwrap();
        let pos = q.parts.iter().position(|u| matches!(u, Unit::Chunk(j, ..) if Arc::ptr_eq(j, job)))?;
        match q.parts.remove(pos) {
            Some(Unit::Chunk(_, idx, attempt, from)) => Some((idx, attempt, from)),
            _ => None,
        }
    }

    async fn worker(self: Arc<Self>) {
        let mut conn: Option<Arc<Conn>> = None;
        // Einheiten in Arbeit auf dieser Verbindung: mehrere kleine Dateien oder ein Stück
        let mut running = futures::stream::FuturesUnordered::new();
        let mut running_bytes: u64 = 0;
        let mut running_part = false;
        let mut reconnect = false;
        let mut counted_exit = false;
        loop {
            if self.closed.load(Ordering::SeqCst) && running.is_empty() {
                break;
            }
            if running.is_empty() && self.too_many_workers() {
                counted_exit = true;
                break;
            }
            // Verbindung erneuern erst, wenn nichts mehr auf der alten läuft
            if running.is_empty() && (reconnect || conn.as_ref().is_some_and(|c| c.is_closed())) {
                reconnect = false;
                if let Some(old) = conn.take() {
                    self.live.fetch_sub(1, Ordering::SeqCst);
                    old.close().await;
                }
            }
            let notified = self.notify.notified();
            // Weitere Einheit holen, solange Platz ist
            let usable = !reconnect && !running_part && !self.closed.load(Ordering::SeqCst);
            let room = if running.is_empty() {
                None
            } else {
                let budget = conn.as_ref().map(|c| c.pacer.budget()).unwrap_or(0);
                Some(budget.saturating_sub(running_bytes))
            };
            let next = if usable && running.len() < FILES_PER_CONN { self.pop(room) } else { None };
            if let Some(unit) = next {
                let part = unit.is_part();
                let job = unit.job().clone();
                if job.state().is_final() {
                    self.release(part);
                    continue;
                }
                if conn.is_none() {
                    match self.factory.open().await {
                        Ok(c) => {
                            conn = Some(Arc::new(c));
                            self.live.fetch_add(1, Ordering::SeqCst);
                            self.paused.store(false, Ordering::SeqCst);
                        }
                        Err(OpenError::Locked) => {
                            // Tresor gesperrt: Einheit zurück, warten, kein Fehlversuch
                            if !self.paused.swap(true, Ordering::SeqCst) {
                                log::info!("Übertragungen pausiert: Tresor gesperrt");
                            }
                            self.queue.lock().unwrap().push_front(unit);
                            self.release(part);
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            continue;
                        }
                        Err(OpenError::Failed(e)) => {
                            self.release(part);
                            let live = self.live.load(Ordering::SeqCst);
                            if self.cfg().auto && live > 0 {
                                // Server lässt keine weitere Verbindung zu: bei der aktuellen Zahl bleiben
                                log::info!("Automatik: Server lehnt weitere Verbindung ab, bleibe bei {live} ({e})");
                                self.auto_cap.store(live.max(1), Ordering::SeqCst);
                                self.target.store(live.max(1), Ordering::SeqCst);
                                self.queue.lock().unwrap().push_front(unit);
                                self.workers.fetch_sub(1, Ordering::SeqCst);
                                self.wake();
                                return;
                            }
                            self.retry_or_fail(Failure::of(XferError::transient(e), unit));
                            continue;
                        }
                    }
                }
                let c = conn.clone().unwrap();
                let bytes = job.size.saturating_sub(job.bytes.load(Ordering::Relaxed));
                running_bytes += bytes;
                running_part |= part;
                let me = self.clone();
                running.push(async move {
                    let r = me.process(&c, unit).await;
                    (r, job, part, bytes, c)
                });
                continue;
            }
            if running.is_empty() {
                tokio::select! {
                    _ = notified => continue,
                    _ = tokio::time::sleep(IDLE_CLOSE) => break,
                }
            }
            // Auf das Ende einer Einheit warten, oder auf neue Arbeit, wenn noch Platz ist
            let more_possible = usable && running.len() < FILES_PER_CONN;
            let done = if more_possible {
                tokio::select! {
                    d = running.next() => d,
                    _ = notified => continue,
                }
            } else {
                running.next().await
            };
            let Some((r, job, part, bytes, c)) = done else { continue };
            running_bytes = running_bytes.saturating_sub(bytes);
            if part {
                running_part = false;
            }
            self.release(part);
            if let Err(f) = r {
                if f.err.kind == ErrKind::Canceled || job.cancel.load(Ordering::SeqCst) {
                    self.cancel_cleanup(&c, &job).await;
                } else {
                    if f.err.kind == ErrKind::Transient {
                        // Verbindung neu aufbauen, sie war wahrscheinlich die Ursache
                        reconnect = true;
                    }
                    self.retry_or_fail(f);
                }
            }
        }
        if let Some(c) = conn {
            self.live.fetch_sub(1, Ordering::SeqCst);
            c.close().await;
        }
        if !counted_exit {
            self.workers.fetch_sub(1, Ordering::SeqCst);
        }
        // Falls während des Beendens neue Arbeit kam
        if self.queue.lock().unwrap().len() > 0 {
            self.wake();
        }
    }

    /// Wiederholen mit Pause oder den Auftrag beenden.
    fn retry_or_fail(self: &Arc<Self>, f: Failure) {
        let Some(job) = f.retry.first().map(|u| u.job().clone()) else { return };
        if job.state().is_final() {
            return;
        }
        let permanent = f.err.kind == ErrKind::Permanent;
        let mut next = Vec::new();
        let mut give_up = permanent;
        for u in &f.retry {
            let a = if f.progressed { u.attempt() } else { u.attempt() + 1 };
            if a >= MAX_ATTEMPTS {
                give_up = true;
            }
            next.push(u.with_attempt(a));
        }
        if give_up {
            log::warn!("Übertragung von {} fehlgeschlagen: {}", job.name, f.err.msg);
            self.fail_job(&job, f.err.msg);
            return;
        }
        let n = job.retries.fetch_add(1, Ordering::SeqCst) + 1;
        let attempt = next.iter().map(|u| u.attempt()).max().unwrap_or(0) as usize;
        let delay = if f.progressed { 1 } else { BACKOFF[attempt.min(BACKOFF.len() - 1)] };
        log::warn!("Übertragung von {}: Wiederholung {n} in {delay} s ({})", job.name, f.err.msg);
        if delay == 0 {
            let mut q = self.queue.lock().unwrap();
            for u in next.into_iter().rev() {
                q.push_front(u);
            }
            drop(q);
            self.wake();
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            {
                let mut q = me.queue.lock().unwrap();
                for u in next.into_iter().rev() {
                    q.push_front(u);
                }
            }
            me.wake();
        });
    }

    fn fail_job(self: &Arc<Self>, job: &Arc<Job>, err: String) {
        // Andere Stücke derselben Datei stoppen
        job.cancel.store(true, Ordering::SeqCst);
        if !job.finish(JobState::Failed, Some(err)) {
            return;
        }
        if job.dir == Direction::Down {
            let _ = std::fs::remove_file(&job.tmp);
        } else {
            let me = self.clone();
            let j = job.clone();
            tokio::spawn(async move {
                if let Ok(c) = me.factory.open().await {
                    let _ = c.remove_file(&j.tmp).await;
                    c.close().await;
                }
            });
        }
    }

    /// Temp-Datei lokal in voller Größe anlegen (Download).
    async fn prepare_local_tmp(job: &Arc<Job>) -> Result<(), XferError> {
        let tmp = job.tmp.clone();
        let size = job.size;
        tokio::task::spawn_blocking(move || {
            // F-22: Liegt an der Stelle eine Verknüpfung, nicht durch sie hindurch schreiben
            if crate::safename::is_link(std::path::Path::new(&tmp)) {
                return Err(std::io::Error::other(crate::i18n::trf("rust.safename.verknuepfung", &[("v1", tmp.to_string())])));
            }
            let f = std::fs::File::create(&tmp)?;
            f.set_len(size)
        })
        .await
        .map_err(|e| XferError::local(e.to_string()))?
        .map_err(|e| XferError::local(crate::i18n::trf("rust.transfer.lokale_datei", &[("e", e.to_string())])))
    }

    async fn cancel_cleanup(&self, c: &Conn, job: &Arc<Job>) {
        if job.finish(JobState::Canceled, None) {
            match job.dir {
                Direction::Down => {
                    let _ = tokio::fs::remove_file(&job.tmp).await;
                }
                Direction::Up => {
                    let _ = tokio::time::timeout(Duration::from_secs(15), c.remove_file(&job.tmp)).await;
                }
            }
        }
    }

    async fn process(self: &Arc<Self>, c: &Conn, unit: Unit) -> Result<(), Failure> {
        let job = unit.job().clone();
        if job.cancel.load(Ordering::SeqCst) {
            return Err(Failure::of(XferError::canceled(), unit));
        }
        match unit.clone() {
            Unit::Start(job, attempt) => {
                job.set_state(JobState::Running);
                job.started.lock().unwrap().get_or_insert_with(Instant::now);
                let cfg = self.cfg();
                let ceiling = self.conn_ceiling();
                // Teilen ab der Grenze, oder kleiner, wenn sonst Verbindungen frei blieben
                let spare = self.queue.lock().unwrap().files.is_empty();
                let chunk = if ceiling <= 1 {
                    None
                } else if cfg.auto {
                    if job.size >= AUTO_SPLIT || (spare && job.size >= DYN_SPLIT_MIN) {
                        Some(auto_chunk(job.size, ceiling).max(DYN_CHUNK_MIN).min(job.size.div_ceil(2).max(DYN_CHUNK_MIN)))
                    } else {
                        None
                    }
                } else if cfg.chunk_bytes > 0 && job.size >= cfg.split_bytes {
                    Some(cfg.chunk_bytes)
                } else if cfg.chunk_bytes > 0 && spare && job.size >= DYN_SPLIT_MIN {
                    Some(job.size.div_ceil(ceiling as u64).clamp(DYN_CHUNK_MIN, cfg.chunk_bytes.max(DYN_CHUNK_MIN)))
                } else {
                    None
                };
                let Some(chunk) = chunk else {
                    return self.run_whole(c, &job, attempt, 0).await;
                };
                let prep = match job.dir {
                    Direction::Down => Self::prepare_local_tmp(&job).await,
                    Direction::Up => c.create_empty(&job.tmp).await.map_err(XferError::transient),
                };
                prep.map_err(|e| Failure::of(e, unit.clone()))?;
                job.chunk_bytes.store(chunk, Ordering::SeqCst);
                let n = job.size.div_ceil(chunk) as u32;
                job.chunks_total.store(n, Ordering::SeqCst);
                job.chunks_left.store(n, Ordering::SeqCst);
                {
                    let mut q = self.queue.lock().unwrap();
                    for i in 0..n {
                        let (start, _) = job.chunk_range(i);
                        q.parts.push_back(Unit::Chunk(job.clone(), i, 0, start));
                    }
                }
                self.wake();
                Ok(())
            }
            Unit::Whole(job, attempt, from) => self.run_whole(c, &job, attempt, from).await,
            Unit::Chunk(job, idx, attempt, from) => self.run_chunks(c, &job, idx, attempt, from).await,
            Unit::Finalize(job, attempt) => {
                self.finalize(c, &job).await.map_err(|e| Failure::of(e, Unit::Finalize(job.clone(), attempt)))
            }
        }
    }

    /// Ungeteilte Datei ab `from`.
    async fn run_whole(self: &Arc<Self>, c: &Conn, job: &Arc<Job>, attempt: u32, from: u64) -> Result<(), Failure> {
        job.set_state(JobState::Running);
        let fresh = from == 0;
        let progress = |n: u64| {
            job.bytes.fetch_add(n, Ordering::Relaxed);
        };
        let mut none = || None;
        let hooks = Hooks { progress: &progress, cancel: &job.cancel, next: &mut none };
        let range = RangeTask { id: 0, start: from, end: job.size };
        let r = match job.dir {
            Direction::Down => {
                if fresh {
                    Self::prepare_local_tmp(job).await.map_err(|e| Failure::of(e, Unit::Whole(job.clone(), attempt, 0)))?;
                }
                if job.size == 0 {
                    Ok(vec![0])
                } else {
                    c.download_ranges(&job.src, Path::new(&job.tmp), range, hooks).await
                }
            }
            Direction::Up => {
                // Anlegen, Daten, Rechte und Zeit über ein Handle: spart Anfragen bei kleinen Dateien
                let attrs = sftp::attrs_for(job.keep_mode, job.mtime.map(|t| t.max(0) as u32));
                let opts = UploadOpts { create: fresh, attrs };
                c.upload_ranges(Path::new(&job.src), &job.tmp, range, opts, hooks).await
            }
        };
        match r {
            Ok(_) => {
                if job.dir == Direction::Up {
                    job.fast_done.store(true, Ordering::SeqCst);
                }
                self.finalize(c, job).await.map_err(|e| Failure::of(e, Unit::Finalize(job.clone(), 0)))
            }
            Err(rf) => {
                job.bytes.fetch_sub(rf.uncounted.min(job.bytes.load(Ordering::Relaxed)), Ordering::Relaxed);
                let retry = rf.open.iter().map(|t| Unit::Whole(job.clone(), attempt, t.start)).collect::<Vec<_>>();
                let retry = if retry.is_empty() { vec![Unit::Whole(job.clone(), attempt, 0)] } else { retry };
                Err(Failure { err: rf.err, retry, progressed: rf.progressed })
            }
        }
    }

    /// Stück `idx` und danach weitere wartende Stücke derselben Datei über dieselbe Verbindung.
    async fn run_chunks(self: &Arc<Self>, c: &Conn, job: &Arc<Job>, idx: u32, attempt: u32, from: u64) -> Result<(), Failure> {
        let (_, end) = job.chunk_range(idx);
        let first = RangeTask { id: idx, start: from, end };
        let attempts: Mutex<HashMap<u32, u32>> = Mutex::new(HashMap::from([(idx, attempt)]));
        let progress = |n: u64| {
            job.bytes.fetch_add(n, Ordering::Relaxed);
        };
        let mut next = || {
            let (i, a, f) = self.pop_part_of(job)?;
            attempts.lock().unwrap().insert(i, a);
            let (_, e) = job.chunk_range(i);
            Some(RangeTask { id: i, start: f, end: e })
        };
        let hooks = Hooks { progress: &progress, cancel: &job.cancel, next: &mut next };
        let r = match job.dir {
            Direction::Down => c.download_ranges(&job.src, Path::new(&job.tmp), first, hooks).await,
            Direction::Up => c.upload_ranges(Path::new(&job.src), &job.tmp, first, UploadOpts::default(), hooks).await,
        };
        let (completed, failure) = match r {
            Ok(done) => (done, None),
            Err(rf) => {
                job.bytes.fetch_sub(rf.uncounted.min(job.bytes.load(Ordering::Relaxed)), Ordering::Relaxed);
                let att = attempts.lock().unwrap();
                let retry = rf
                    .open
                    .iter()
                    .map(|t| Unit::Chunk(job.clone(), t.id, att.get(&t.id).copied().unwrap_or(0), t.start))
                    .collect::<Vec<_>>();
                (rf.completed.clone(), Some(Failure { err: rf.err, retry, progressed: rf.progressed }))
            }
        };
        let mut last = false;
        for _ in &completed {
            if job.chunks_left.fetch_sub(1, Ordering::SeqCst) == 1 {
                last = true;
            }
        }
        match failure {
            None if last => self.finalize(c, job).await.map_err(|e| Failure::of(e, Unit::Finalize(job.clone(), 0))),
            None => Ok(()),
            Some(mut f) => {
                if last {
                    // Alles übertragen, aber die Verbindung ist gestört: Abschluss über eine andere
                    f.retry.push(Unit::Finalize(job.clone(), 0));
                }
                if f.retry.is_empty() {
                    return Ok(());
                }
                Err(f)
            }
        }
    }

    async fn finalize(&self, c: &Conn, job: &Arc<Job>) -> Result<(), XferError> {
        if job.state().is_final() {
            return Ok(());
        }
        if job.cancel.load(Ordering::SeqCst) {
            return Err(XferError::canceled());
        }
        job.set_state(JobState::Verifying);
        let cfg = self.cfg();

        // 1. Größe prüfen. Ungeteilter Upload: alle Schreibzugriffe wurden bestätigt.
        let size = match job.dir {
            Direction::Down => tokio::fs::metadata(&job.tmp).await.map_err(|e| XferError::local(e.to_string()))?.len(),
            Direction::Up if job.fast_done.load(Ordering::SeqCst) => job.size,
            Direction::Up => c.stat(&job.tmp).await.map_err(XferError::transient)?.and_then(|a| a.size).unwrap_or(u64::MAX),
        };
        if size != job.size {
            let e = crate::i18n::trf("rust.transfer.groesse_stimmt_nicht_erwartet_erhalten", &[("v1", job.size.to_string()), ("size", size.to_string())]);
            return Err(XferError::permanent(e));
        }

        // 2. Prüfsumme bei geteilten Dateien
        if cfg.verify && job.chunks_total.load(Ordering::SeqCst) > 1 {
            let (local_path, remote_path) = match job.dir {
                Direction::Down => (job.tmp.clone(), job.src.clone()),
                Direction::Up => (job.src.clone(), job.tmp.clone()),
            };
            let local = tokio::task::spawn_blocking(move || sha256_file(Path::new(&local_path)));
            let remote = c.sha256(&remote_path, job.size);
            let (l, r) = tokio::join!(local, remote);
            let l = l
                .map_err(|e| XferError::local(e.to_string()))?
                .map_err(|e| XferError::local(crate::i18n::trf("rust.transfer.pruefsumme_lokal", &[("e", e.to_string())])))?;
            match r {
                Ok(Some(r)) if r != l => {
                    return Err(XferError::permanent(crate::i18n::tr("rust.transfer.pruefsumme_stimmt_nicht_ueberein_datei")));
                }
                Ok(Some(_)) => *job.note.lock().unwrap() = Some(crate::i18n::tr("rust.transfer.sha_256_geprueft")),
                Ok(None) => *job.note.lock().unwrap() = Some(crate::i18n::tr("rust.transfer.sha_256_nicht_moeglich_sha256sum")),
                // Befehl nicht möglich oder Zeitlimit: Daten sind nach Größe geprüft, nur Hinweis
                Err(e) => {
                    log::info!("SHA-256 für {} nicht möglich: {e}", job.name);
                    *job.note.lock().unwrap() = Some(crate::i18n::tr("rust.transfer.sha_256_nicht_moeglich_server"));
                }
            }
        }

        // 3. Rechte und Zeit übernehmen, dann Temp-Datei an ihren Platz
        match job.dir {
            Direction::Up => {
                if !job.fast_done.load(Ordering::SeqCst) {
                    let _ = c.set_attrs(&job.tmp, job.keep_mode, job.mtime.map(|t| t.max(0) as u32)).await;
                }
                c.rename(&job.tmp, &job.dst, true).await.map_err(XferError::transient)?;
            }
            Direction::Down => {
                let (tmp, dst, mt) = (job.tmp.clone(), job.dst.clone(), job.mtime);
                tokio::task::spawn_blocking(move || {
                    if let Some(t) = mt {
                        let _ = std::fs::File::options()
                            .write(true)
                            .open(&tmp)
                            .and_then(|f| f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(t.max(0) as u64)));
                    }
                    std::fs::rename(&tmp, &dst)
                })
                .await
                .map_err(|e| XferError::local(e.to_string()))?
                .map_err(|e| XferError::local(crate::i18n::trf("rust.transfer.umbenennen", &[("err", e.to_string())])))?;
            }
        }
        job.finish(JobState::Done, None);
        Ok(())
    }

    pub fn cancel(&self, ids: &[String]) {
        let jobs = self.jobs.lock().unwrap();
        for j in jobs.iter() {
            if ids.contains(&j.id) || ids.contains(&j.batch) || ids.iter().any(|x| x == "*") {
                if j.state().is_final() {
                    continue;
                }
                j.cancel.store(true, Ordering::SeqCst);
                if j.state() == JobState::Queued {
                    j.finish(JobState::Canceled, None);
                }
            }
        }
    }

    pub fn clear_finished(&self) {
        self.jobs.lock().unwrap().retain(|j| !j.state().is_final());
        self.emit();
    }

    pub fn close(&self) {
        self.cancel(&["*".to_string()]);
        self.closed.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_idle(&self) -> bool {
        self.jobs.lock().unwrap().iter().all(|j| j.state().is_final())
    }

    fn start_ticker(self: &Arc<Self>) {
        if self.ticker.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            // Startwert ist der aktuelle Stand, sonst zählen fertige Aufträge als Tempo
            let mut last = (Instant::now(), me.snapshot().done_bytes);
            let mut speed = 0.0f64;
            loop {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let mut snap = me.snapshot();
                let now = Instant::now();
                let dt = now.duration_since(last.0).as_secs_f64().max(0.001);
                let inst = snap.done_bytes.saturating_sub(last.1) as f64 / dt;
                speed = if speed == 0.0 { inst } else { speed * 0.7 + inst * 0.3 };
                last = (now, snap.done_bytes);
                snap.speed = speed;
                me.auto_tune(snap.done_bytes);
                let active = snap.running + snap.queued > 0;
                me.sink.progress(snap);
                if !active || me.closed.load(Ordering::SeqCst) {
                    me.ticker.store(false, Ordering::SeqCst);
                    prune_finished(&mut me.jobs.lock().unwrap());
                    // Neue Arbeit nach dem Ende? Dann weiterlaufen.
                    if !me.is_idle() && !me.closed.load(Ordering::SeqCst) {
                        me.start_ticker();
                    }
                    break;
                }
            }
        });
    }

    pub fn emit(&self) {
        let snap = self.snapshot();
        self.sink.progress(snap);
    }

    pub fn snapshot(&self) -> Snapshot {
        let jobs = self.jobs.lock().unwrap();
        let mut s = Snapshot {
            connections: self.live.load(Ordering::SeqCst),
            paused: self.paused.load(Ordering::SeqCst),
            ..Default::default()
        };
        // Erst zählen und sortieren, Texte nur für die angezeigten 400 kopieren
        let mut order: Vec<(u8, usize)> = Vec::with_capacity(jobs.len());
        for (i, j) in jobs.iter().enumerate() {
            let st = j.state();
            let bytes = j.bytes.load(Ordering::Relaxed).min(j.size);
            s.total_bytes += j.size;
            s.done_bytes += if st == JobState::Done { j.size } else { bytes };
            match st {
                JobState::Queued => s.queued += 1,
                JobState::Running | JobState::Verifying => s.running += 1,
                JobState::Done => s.done += 1,
                JobState::Failed => s.failed += 1,
                JobState::Canceled => s.canceled += 1,
            }
            // Laufende zuerst, dann Fehler, dann wartende, dann der Rest
            let rank = match st {
                JobState::Running | JobState::Verifying => 0,
                JobState::Failed => 1,
                JobState::Queued => 2,
                _ => 3,
            };
            order.push((rank, i));
        }
        order.sort_by_key(|(r, _)| *r);
        order.truncate(400);
        s.jobs = order
            .into_iter()
            .map(|(_, i)| {
                let j = &jobs[i];
                let st = j.state();
                let started = *j.started.lock().unwrap();
                let finished = *j.finished.lock().unwrap();
                let seconds = match (started, finished) {
                    (Some(a), Some(b)) => b.duration_since(a).as_secs_f64(),
                    (Some(a), None) => a.elapsed().as_secs_f64(),
                    _ => 0.0,
                };
                let bytes = j.bytes.load(Ordering::Relaxed).min(j.size);
                JobView {
                    id: j.id.clone(),
                    batch: j.batch.clone(),
                    dir: j.dir,
                    name: j.name.clone(),
                    src: j.src.clone(),
                    dst: j.dst.clone(),
                    size: j.size,
                    bytes: if st == JobState::Done { j.size } else { bytes },
                    state: st,
                    error: j.error.lock().unwrap().clone(),
                    note: j.note.lock().unwrap().clone(),
                    chunks: j.chunks_total.load(Ordering::Relaxed),
                    retries: j.retries.load(Ordering::Relaxed),
                    seconds,
                }
            })
            .collect();
        s
    }
}

/// Höchstens `KEEP_FINISHED` fertige Aufträge behalten, die ältesten fallen heraus.
fn prune_finished(jobs: &mut Vec<Arc<Job>>) {
    let finished = jobs.iter().filter(|j| j.state().is_final()).count();
    if finished <= KEEP_FINISHED {
        return;
    }
    let mut drop = finished - KEEP_FINISHED;
    jobs.retain(|j| {
        if drop > 0 && j.state().is_final() {
            drop -= 1;
            false
        } else {
            true
        }
    });
}

/// Ordner auf dem Server anlegen. Ebenenweise parallel; ist der Elternordner bekannt,
/// reicht eine Anfrage statt einer Prüfung jedes Pfadteils.
async fn make_remote_dirs(conn: &Conn, dirs: &[String]) -> Result<(), String> {
    let mut by_depth: std::collections::BTreeMap<usize, Vec<String>> = Default::default();
    for d in dirs {
        let depth = d.trim_end_matches('/').matches('/').count();
        by_depth.entry(depth).or_default().push(d.clone());
    }
    let known: Mutex<HashSet<String>> = Mutex::new(HashSet::new());
    for (_, level) in by_depth {
        let results: Vec<Result<String, String>> = stream::iter(level)
            .map(|d| {
                let known = &known;
                async move {
                    let parent_known = known.lock().unwrap().contains(&sftp::parent(&d));
                    if parent_known {
                        if conn.mkdir(&d).await.is_err() && !conn.stat(&d).await?.is_some_and(|a| a.is_dir()) {
                            return Err(crate::i18n::trf("rust.sftp.datei_kein_ordner", &[("path", d.clone())]));
                        }
                    } else {
                        conn.mkdir_p(&d).await?;
                    }
                    Ok(d)
                }
            })
            .buffer_unordered(PREP_PARALLEL)
            .collect()
            .await;
        for r in results {
            known.lock().unwrap().insert(r?);
        }
    }
    Ok(())
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::io::BufReader::with_capacity(1024 * 1024, std::fs::File::open(path)?);
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod engine_tests {
    use super::*;

    fn job(size: u64) -> Job {
        Job {
            id: "j".into(),
            batch: "b".into(),
            dir: Direction::Down,
            src: String::new(),
            dst: String::new(),
            name: "x".into(),
            size,
            mtime: None,
            keep_mode: None,
            tmp: String::new(),
            bytes: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
            chunks_total: AtomicU32::new(1),
            chunks_left: AtomicU32::new(1),
            chunk_bytes: AtomicU64::new(0),
            fast_done: AtomicBool::new(false),
            retries: AtomicU32::new(0),
            state: Mutex::new(JobState::Queued),
            error: Mutex::new(None),
            note: Mutex::new(None),
            started: Mutex::new(None),
            finished: Mutex::new(None),
        }
    }

    /// Befund N1: Die Bereiche hängen an der Stückgröße des Auftrags, nicht an den Einstellungen.
    #[test]
    fn chunk_ranges_use_job_chunk_size() {
        let j = job(100);
        j.chunk_bytes.store(16, Ordering::SeqCst);
        let n = j.size.div_ceil(16) as u32;
        let mut covered = 0;
        for i in 0..n {
            let (s, e) = j.chunk_range(i);
            assert_eq!(s, covered);
            covered = e;
        }
        assert_eq!(covered, 100);
        assert_eq!(j.chunk_range(n), (100, 100));
    }

    #[test]
    fn auto_chunk_sizes() {
        let mb: u64 = 1024 * 1024;
        // 4,5 GB bei bis zu 16 Verbindungen: 32 Teile statt 280
        let size = 4608 * mb;
        assert_eq!(size.div_ceil(auto_chunk(size, 16)), 32);
        // 100 MB: Teile nicht kleiner als 16 MB
        assert_eq!(auto_chunk(100 * mb, 16), 16 * mb);
        // 100 GB: Teile höchstens 1 GB
        assert_eq!(auto_chunk(100 * 1024 * mb, 16), 1024 * mb);
    }

    #[test]
    fn auto_tune_climbs_while_it_helps_and_backs_off() {
        let t0 = Instant::now();
        let s = |n: u64| t0 + Duration::from_secs(n);
        let mb: u64 = 1024 * 1024;
        let mut a = AutoTune::new(t0, 0);
        // Zu früh: nichts ändern
        assert_eq!(a.step(s(1), 10 * mb, true, 4, 16), 4);
        // Erste Messung: eine Stufe probieren
        assert_eq!(a.step(s(4), 40 * mb, true, 4, 16), 6);
        // Tempo +50 %: behalten, nächste Stufe
        assert_eq!(a.step(s(8), 40 * mb + 60 * mb, true, 6, 16), 8);
        // Kein Gewinn mehr: zurück auf 6 und warten
        assert_eq!(a.step(s(12), 100 * mb + 61 * mb, true, 8, 16), 6);
        assert_eq!(a.step(s(16), 161 * mb + 60 * mb, true, 6, 16), 6);
        // Nach der Pause wieder probieren
        assert_eq!(a.step(s(40), 221 * mb + 360 * mb, true, 6, 16), 8);
        // Ohne wartende Arbeit nichts ändern, Obergrenze des Servers zählt
        assert_eq!(a.step(s(44), 600 * mb, false, 8, 16), 8);
        assert_eq!(a.step(s(48), 700 * mb, true, 8, 5), 5);
    }

    #[test]
    fn prune_keeps_running_and_newest_finished() {
        let mut jobs: Vec<Arc<Job>> = Vec::new();
        for i in 0..(KEEP_FINISHED + 10) {
            let j = job(1);
            j.finish(JobState::Done, None);
            let mut j = j;
            j.id = i.to_string();
            jobs.push(Arc::new(j));
        }
        jobs.push(Arc::new(job(1)));
        prune_finished(&mut jobs);
        assert_eq!(jobs.len(), KEEP_FINISHED + 1);
        assert_eq!(jobs[0].id, "10");
        assert_eq!(jobs.last().unwrap().state(), JobState::Queued);
    }
}

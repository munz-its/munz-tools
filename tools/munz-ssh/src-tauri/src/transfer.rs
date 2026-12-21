// SPDX-License-Identifier: GPL-3.0-only
//! Übertragungs-Engine.
//!
//! - Planen: Quellen aufklappen (Ordner mit oder ohne Unterordner), Konflikte am Ziel finden.
//! - Ausführen: bis zu N Worker, jeder mit eigener SFTP-Verbindung (gestaffelter Aufbau).
//!   Kleine Dateien laufen am Stück, große werden in Stücke geteilt und über alle Worker verteilt.
//! - Sicherheit: Jede Datei landet zuerst in einer Temp-Datei (.munz-part). Erst nach der
//!   Prüfung (Größe, bei geteilten Dateien SHA-256) ersetzt sie das Ziel.
//! - Fehler: Ein Stück wird bis zu 3-mal über eine neue Verbindung wiederholt.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, Semaphore};

use crate::sftp::{self, Conn, SftpHost, CANCELED};

const MAX_ATTEMPTS: u32 = 3;
const IDLE_CLOSE: Duration = Duration::from_secs(60);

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
    pub async fn open(&self) -> Result<Conn, String> {
        let _permit = self.connecting.acquire().await.map_err(|_| "Beendet.".to_string())?;
        let target = self.target.get()?;
        Conn::open(SftpHost::pinned(self.pinned.clone()), &target).await
    }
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
                    // Ordner abarbeiten (ohne Symlink-Ordnern zu folgen, gegen Schleifen)
                    let mut stack = vec![(s.path.clone(), base)];
                    while let Some((rdir, ldir)) = stack.pop() {
                        for e in conn.list(&rdir).await? {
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
                                        stack.push((rp, lp));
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
    for p in parents {
        let mut m = HashMap::new();
        match dir {
            Direction::Up => {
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
            }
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
        *self.state.lock().unwrap() = s;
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
}

#[derive(Clone)]
enum Unit {
    Start(Arc<Job>),
    Whole(Arc<Job>, u32),
    Chunk(Arc<Job>, u32, u32),
}

impl Unit {
    fn job(&self) -> &Arc<Job> {
        match self {
            Unit::Start(j) | Unit::Whole(j, _) | Unit::Chunk(j, _, _) => j,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub max_conns: usize,
    pub split_bytes: u64,
    pub chunk_bytes: u64,
    pub verify: bool,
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
    pub connections: usize,
}

pub trait ProgressSink: Send + Sync + 'static {
    fn progress(&self, snap: Snapshot);
}

pub struct Engine {
    factory: Arc<ConnFactory>,
    cfg: Mutex<EngineConfig>,
    queue: Mutex<VecDeque<Unit>>,
    jobs: Mutex<Vec<Arc<Job>>>,
    workers: AtomicUsize,
    notify: Notify,
    sink: Arc<dyn ProgressSink>,
    ticker: AtomicBool,
    closed: AtomicBool,
}

impl Engine {
    pub fn new(factory: Arc<ConnFactory>, cfg: EngineConfig, sink: Arc<dyn ProgressSink>) -> Arc<Self> {
        Arc::new(Self {
            factory,
            cfg: Mutex::new(cfg),
            queue: Mutex::new(VecDeque::new()),
            jobs: Mutex::new(Vec::new()),
            workers: AtomicUsize::new(0),
            notify: Notify::new(),
            sink,
            ticker: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        })
    }

    pub fn set_config(&self, cfg: EngineConfig) {
        *self.cfg.lock().unwrap() = cfg;
    }

    fn cfg(&self) -> EngineConfig {
        self.cfg.lock().unwrap().clone()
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
            Direction::Up => {
                for d in &dirs {
                    conn.mkdir_p(d).await?;
                }
            }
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
                q.push_back(Unit::Start(j.clone()));
            }
        }
        self.jobs.lock().unwrap().extend(jobs);
        self.wake(n);
        Ok(n)
    }

    /// Worker starten (bis zur Höchstzahl) und schlafende Worker wecken.
    fn wake(self: &Arc<Self>, units: usize) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let max = self.cfg().max_conns.clamp(1, 8);
        let queued = self.queue.lock().unwrap().len().max(units);
        loop {
            let cur = self.workers.load(Ordering::SeqCst);
            if cur >= max || cur >= queued {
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

    async fn worker(self: Arc<Self>) {
        let mut conn: Option<Conn> = None;
        loop {
            if self.closed.load(Ordering::SeqCst) {
                break;
            }
            let notified = self.notify.notified();
            let unit = self.queue.lock().unwrap().pop_front();
            let Some(unit) = unit else {
                tokio::select! {
                    _ = notified => continue,
                    _ = tokio::time::sleep(IDLE_CLOSE) => break,
                }
            };
            let job = unit.job().clone();
            if job.state().is_final() {
                continue;
            }
            if conn.as_ref().is_none_or(|c| c.is_closed()) {
                match self.factory.open().await {
                    Ok(c) => conn = Some(c),
                    Err(e) => {
                        self.retry_or_fail(unit, e);
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                }
            }
            let c = conn.as_ref().unwrap();
            if let Err(e) = self.process(c, unit.clone()).await {
                if e == CANCELED || job.cancel.load(Ordering::SeqCst) {
                    self.cancel_cleanup(c, &job).await;
                } else {
                    // Verbindung neu aufbauen, falls sie die Ursache war
                    if let Some(old) = conn.take() {
                        old.close().await;
                    }
                    self.retry_or_fail(unit, e);
                }
            }
        }
        if let Some(c) = conn {
            c.close().await;
        }
        self.workers.fetch_sub(1, Ordering::SeqCst);
        // Falls während des Beendens neue Arbeit kam
        if !self.queue.lock().unwrap().is_empty() {
            self.wake(0);
        }
    }

    fn retry_or_fail(self: &Arc<Self>, unit: Unit, err: String) {
        let job = unit.job().clone();
        let next = match &unit {
            // Start = Vorbereitung bzw. ganze Datei: weiter als Wiederholung der ganzen Datei
            Unit::Start(j) => Some(Unit::Whole(j.clone(), 1)),
            Unit::Whole(j, a) if a + 1 < MAX_ATTEMPTS => Some(Unit::Whole(j.clone(), a + 1)),
            Unit::Chunk(j, i, a) if a + 1 < MAX_ATTEMPTS => Some(Unit::Chunk(j.clone(), *i, a + 1)),
            _ => None,
        };
        match next {
            Some(u) => {
                self.queue.lock().unwrap().push_front(u);
                self.wake(1);
            }
            None => {
                // Andere Stücke derselben Datei stoppen
                job.cancel.store(true, Ordering::SeqCst);
                job.finish(JobState::Failed, Some(err));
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
        }
    }

    /// Temp-Datei anlegen: lokal in voller Größe, auf dem Server leer.
    async fn prepare_tmp(&self, c: &Conn, job: &Arc<Job>) -> Result<(), String> {
        match job.dir {
            Direction::Down => {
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
                .map_err(|e| e.to_string())?
                .map_err(|e| crate::i18n::trf("rust.transfer.lokale_datei", &[("e", e.to_string())]))
            }
            Direction::Up => c.create_empty(&job.tmp).await,
        }
    }

    /// Abschluss. Fehler hier werden nicht wiederholt, sondern beenden den Auftrag.
    async fn finish_job(&self, c: &Conn, job: &Arc<Job>) -> Result<(), String> {
        match self.finalize(c, job).await {
            Err(e) if e != CANCELED => {
                self.fail_now(c, job, e).await;
                Ok(())
            }
            r => r,
        }
    }

    async fn cancel_cleanup(&self, c: &Conn, job: &Arc<Job>) {
        if job.finish(JobState::Canceled, None) {
            match job.dir {
                Direction::Down => {
                    let _ = tokio::fs::remove_file(&job.tmp).await;
                }
                Direction::Up => {
                    let _ = c.remove_file(&job.tmp).await;
                }
            }
        }
    }

    async fn process(self: &Arc<Self>, c: &Conn, unit: Unit) -> Result<(), String> {
        let cfg = self.cfg();
        match unit {
            Unit::Start(job) => {
                if job.cancel.load(Ordering::SeqCst) {
                    return Err(CANCELED.into());
                }
                job.set_state(JobState::Running);
                job.started.lock().unwrap().get_or_insert_with(Instant::now);
                self.prepare_tmp(c, &job).await?;
                let split = job.size >= cfg.split_bytes && cfg.max_conns > 1 && cfg.chunk_bytes > 0;
                if split {
                    let n = job.size.div_ceil(cfg.chunk_bytes) as u32;
                    job.chunks_total.store(n, Ordering::SeqCst);
                    job.chunks_left.store(n, Ordering::SeqCst);
                    {
                        let mut q = self.queue.lock().unwrap();
                        for i in (0..n).rev() {
                            q.push_front(Unit::Chunk(job.clone(), i, 0));
                        }
                    }
                    self.wake(n as usize);
                    Ok(())
                } else {
                    self.run_range(c, &job, 0, job.size).await?;
                    self.finish_job(c, &job).await
                }
            }
            Unit::Whole(job, _) => {
                if job.cancel.load(Ordering::SeqCst) {
                    return Err(CANCELED.into());
                }
                job.set_state(JobState::Running);
                self.prepare_tmp(c, &job).await?;
                self.run_range(c, &job, 0, job.size).await?;
                self.finish_job(c, &job).await
            }
            Unit::Chunk(job, idx, _) => {
                if job.cancel.load(Ordering::SeqCst) {
                    return Err(CANCELED.into());
                }
                let chunk = cfg.chunk_bytes.max(1);
                let start = idx as u64 * chunk;
                let end = (start + chunk).min(job.size);
                self.run_range(c, &job, start, end).await?;
                if job.chunks_left.fetch_sub(1, Ordering::SeqCst) == 1 {
                    self.finish_job(c, &job).await?;
                }
                Ok(())
            }
        }
    }

    /// Einen Bereich übertragen. Bei Fehlern wird der Fortschritt dieses Versuchs zurückgerechnet.
    async fn run_range(&self, c: &Conn, job: &Arc<Job>, start: u64, end: u64) -> Result<(), String> {
        if start >= end {
            return Ok(());
        }
        let attempt = AtomicU64::new(0);
        let progress = |n: u64| {
            job.bytes.fetch_add(n, Ordering::Relaxed);
            attempt.fetch_add(n, Ordering::Relaxed);
        };
        let r = match job.dir {
            Direction::Down => {
                c.download_range(&job.src, Path::new(&job.tmp), start, end, &progress, &job.cancel)
                    .await
            }
            Direction::Up => {
                c.upload_range(Path::new(&job.src), &job.tmp, start, end, &progress, &job.cancel)
                    .await
            }
        };
        if r.is_err() {
            job.bytes.fetch_sub(attempt.load(Ordering::Relaxed), Ordering::Relaxed);
        }
        r
    }

    async fn finalize(&self, c: &Conn, job: &Arc<Job>) -> Result<(), String> {
        if job.state().is_final() {
            return Ok(());
        }
        if job.cancel.load(Ordering::SeqCst) {
            return Err(CANCELED.into());
        }
        job.set_state(JobState::Verifying);
        let cfg = self.cfg();

        // 1. Größe prüfen
        let size = match job.dir {
            Direction::Down => tokio::fs::metadata(&job.tmp).await.map_err(|e| e.to_string())?.len(),
            Direction::Up => c.stat(&job.tmp).await?.and_then(|a| a.size).unwrap_or(u64::MAX),
        };
        if size != job.size {
            let e = crate::i18n::trf("rust.transfer.groesse_stimmt_nicht_erwartet_erhalten", &[("v1", job.size.to_string()), ("size", size.to_string())]);
            self.fail_now(c, job, e.clone()).await;
            return Ok(());
        }

        // 2. Prüfsumme bei geteilten Dateien
        if cfg.verify && job.chunks_total.load(Ordering::SeqCst) > 1 {
            let (local_path, remote_path) = match job.dir {
                Direction::Down => (job.tmp.clone(), job.src.clone()),
                Direction::Up => (job.src.clone(), job.tmp.clone()),
            };
            let local = tokio::task::spawn_blocking(move || sha256_file(Path::new(&local_path)));
            let remote = c.sha256(&remote_path);
            let (l, r) = tokio::join!(local, remote);
            let l = l.map_err(|e| e.to_string())?.map_err(|e| crate::i18n::trf("rust.transfer.pruefsumme_lokal", &[("e", e.to_string())]))?;
            match r? {
                Some(r) if r != l => {
                    self.fail_now(c, job, crate::i18n::tr("rust.transfer.pruefsumme_stimmt_nicht_ueberein_datei")).await;
                    return Ok(());
                }
                Some(_) => *job.note.lock().unwrap() = Some(crate::i18n::tr("rust.transfer.sha_256_geprueft")),
                None => {
                    *job.note.lock().unwrap() = Some(crate::i18n::tr("rust.transfer.sha_256_nicht_moeglich_sha256sum"))
                }
            }
        }

        // 3. Rechte und Zeit übernehmen, dann Temp-Datei an ihren Platz
        match job.dir {
            Direction::Up => {
                if let Some(m) = job.keep_mode {
                    let _ = c.chmod(&job.tmp, m).await;
                }
                if let Some(t) = job.mtime {
                    let _ = c.set_mtime(&job.tmp, t as u32).await;
                }
                c.rename(&job.tmp, &job.dst, true).await?;
            }
            Direction::Down => {
                let (tmp, dst, mt) = (job.tmp.clone(), job.dst.clone(), job.mtime);
                tokio::task::spawn_blocking(move || {
                    if let Some(t) = mt {
                        let _ = filetime::set_file_mtime(&tmp, filetime::FileTime::from_unix_time(t, 0));
                    }
                    std::fs::rename(&tmp, &dst)
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| crate::i18n::trf("rust.transfer.umbenennen", &[("err", e.to_string())]))?;
            }
        }
        job.finish(JobState::Done, None);
        Ok(())
    }

    async fn fail_now(&self, c: &Conn, job: &Arc<Job>, err: String) {
        job.cancel.store(true, Ordering::SeqCst);
        if job.finish(JobState::Failed, Some(err)) {
            match job.dir {
                Direction::Down => {
                    let _ = tokio::fs::remove_file(&job.tmp).await;
                }
                Direction::Up => {
                    let _ = c.remove_file(&job.tmp).await;
                }
            }
        }
    }

    pub fn cancel(&self, ids: &[String]) {
        let jobs = self.jobs.lock().unwrap();
        for j in jobs.iter() {
            if ids.contains(&j.id) || ids.contains(&j.batch) || ids.iter().any(|x| x == "*") {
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
            let mut last = (Instant::now(), 0u64);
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
                let active = snap.running + snap.queued > 0;
                me.sink.progress(snap);
                if !active || me.closed.load(Ordering::SeqCst) {
                    me.ticker.store(false, Ordering::SeqCst);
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
        let mut s = Snapshot { connections: self.workers.load(Ordering::SeqCst), ..Default::default() };
        let mut views = Vec::new();
        for j in jobs.iter() {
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
            let started = *j.started.lock().unwrap();
            let finished = *j.finished.lock().unwrap();
            let seconds = match (started, finished) {
                (Some(a), Some(b)) => b.duration_since(a).as_secs_f64(),
                (Some(a), None) => a.elapsed().as_secs_f64(),
                _ => 0.0,
            };
            views.push(JobView {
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
                seconds,
            });
        }
        // Laufende zuerst, dann Fehler, dann der Rest. Höchstens 400 Einträge.
        let rank = |v: &JobView| match v.state {
            JobState::Running | JobState::Verifying => 0,
            JobState::Failed => 1,
            JobState::Queued => 2,
            _ => 3,
        };
        views.sort_by_key(rank);
        views.truncate(400);
        s.jobs = views;
        s
    }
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

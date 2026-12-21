// SPDX-License-Identifier: GPL-3.0-only
//! Server-Dateien in VS Code bearbeiten.
//!
//! Ablauf: Datei in eine Temp-Kopie laden, VS Code öffnen, Kopie beobachten.
//! Beim Speichern lädt Munz SSH die Datei automatisch hoch. Hat sich die Datei auf dem
//! Server inzwischen geändert, fragt Munz SSH vorher nach.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify::{EventKind, RecursiveMode, Watcher};
use tokio::sync::mpsc;

use crate::group::SftpGroup;
use crate::sftp::{self, BoxFut};
use crate::transfer::sha256_file;

/// Rückmeldungen an die Oberfläche.
pub trait EditEvents: Send + Sync + 'static {
    fn uploaded(&self, remote: &str);
    fn failed(&self, remote: &str, err: String);
    /// Server-Datei wurde seit dem Öffnen geändert: trotzdem hochladen?
    fn confirm_overwrite(&self, remote: &str) -> BoxFut<'_, bool>;
}

struct Entry {
    remote: String,
    mtime: Option<u32>,
    size: u64,
    mode: Option<u32>,
    hash: String,
}

pub struct EditManager {
    root: PathBuf,
    entries: Mutex<HashMap<PathBuf, Entry>>,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    counter: AtomicU64,
    busy: AtomicBool,
}

/// Oberordner aller Temp-Kopien.
pub fn base_dir() -> PathBuf {
    std::env::temp_dir().join("munz-ssh-edit")
}

/// Reste vom letzten Lauf oder beim Beenden löschen.
pub fn cleanup_all() {
    let _ = std::fs::remove_dir_all(base_dir());
    // Ordner aus der Zeit vor der Umbenennung
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("mits-ssh-edit"));
}

impl EditManager {
    pub fn new(group_id: &str) -> Self {
        Self {
            root: base_dir().join(group_id),
            entries: Mutex::new(HashMap::new()),
            watcher: Mutex::new(None),
            counter: AtomicU64::new(0),
            busy: AtomicBool::new(false),
        }
    }

    /// Lädt die Datei herunter und gibt den lokalen Pfad zurück.
    pub async fn open(
        &self,
        group: &Arc<SftpGroup>,
        remote: &str,
        events: Arc<dyn EditEvents>,
    ) -> Result<PathBuf, String> {
        let c = group.conn().await?;
        let attrs = c.stat(remote).await?.ok_or_else(|| crate::i18n::tr("rust.edit.datei_existiert_nicht_mehr"))?;
        if attrs.is_dir() {
            return Err(crate::i18n::tr("rust.edit.ordner_lassen_sich_nicht_bearbeiten"));
        }
        let size = attrs.size.unwrap_or(0);
        if size > 100 * 1024 * 1024 {
            return Err(crate::i18n::tr("rust.edit.die_datei_ist_groesser_als"));
        }

        // Bereits geöffnet? Dann dieselbe Kopie nehmen.
        if let Some((p, _)) = self.entries.lock().unwrap().iter().find(|(_, e)| e.remote == remote) {
            return Ok(p.clone());
        }

        // Name vom Server prüfen, sonst landet die Kopie außerhalb des Temp-Ordners (Befund H1)
        crate::safename::check(&sftp::file_name(remote))?;
        let n = self.counter.fetch_add(1, Ordering::SeqCst);
        let dir = self.root.join(n.to_string());
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let local = crate::safename::join_nolink(&dir, &sftp::file_name(remote))?;
        {
            let f = std::fs::File::create(&local).map_err(|e| e.to_string())?;
            f.set_len(size).map_err(|e| e.to_string())?;
        }
        let no_cancel = AtomicBool::new(false);
        c.download_range(remote, &local, 0, size, &|_| {}, &no_cancel).await?;
        let l2 = local.clone();
        let hash = tokio::task::spawn_blocking(move || sha256_file(&l2))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        self.entries.lock().unwrap().insert(
            local.clone(),
            Entry { remote: remote.to_string(), mtime: attrs.mtime, size, mode: attrs.permissions.map(|m| m & 0o7777), hash },
        );
        self.ensure_watcher(group.clone(), events)?;
        Ok(local)
    }

    fn ensure_watcher(&self, group: Arc<SftpGroup>, events: Arc<dyn EditEvents>) -> Result<(), String> {
        let mut w = self.watcher.lock().unwrap();
        if w.is_some() {
            return Ok(());
        }
        let (tx, mut rx) = mpsc::unbounded_channel::<PathBuf>();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                if matches!(ev.kind, EventKind::Modify(_) | EventKind::Create(_)) {
                    for p in ev.paths {
                        let _ = tx.send(p);
                    }
                }
            }
        })
        .map_err(|e| crate::i18n::trf("rust.edit.dateiueberwachung", &[("e", e.to_string())]))?;
        watcher
            .watch(&self.root, RecursiveMode::Recursive)
            .map_err(|e| crate::i18n::trf("rust.edit.dateiueberwachung", &[("e", e.to_string())]))?;
        *w = Some(watcher);

        // Änderungen sammeln und nach kurzer Ruhe hochladen
        tokio::spawn(async move {
            let mut pending: HashSet<PathBuf> = HashSet::new();
            loop {
                let first = if pending.is_empty() {
                    match rx.recv().await {
                        Some(p) => Some(p),
                        None => break,
                    }
                } else {
                    match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
                        Ok(Some(p)) => Some(p),
                        Ok(None) => break,
                        Err(_) => None,
                    }
                };
                match first {
                    Some(p) => {
                        pending.insert(p);
                    }
                    None => {
                        for p in pending.drain() {
                            group.edits.sync(&group, &p, events.clone()).await;
                        }
                    }
                }
            }
        });
        Ok(())
    }

    /// Geänderte Kopie hochladen.
    pub async fn sync(&self, group: &Arc<SftpGroup>, local: &Path, events: Arc<dyn EditEvents>) {
        let (remote, mtime, size, mode, old_hash) = {
            let entries = self.entries.lock().unwrap();
            let Some(e) = entries.get(local) else { return };
            (e.remote.clone(), e.mtime, e.size, e.mode, e.hash.clone())
        };
        // Nur hochladen, wenn sich der Inhalt wirklich geändert hat
        let l2 = local.to_path_buf();
        let Ok(Ok(hash)) = tokio::task::spawn_blocking(move || sha256_file(&l2)).await else { return };
        if hash == old_hash {
            return;
        }
        while self.busy.swap(true, Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let result = async {
            let c = group.conn().await?;
            let now = c.stat(&remote).await?;
            let changed = match &now {
                Some(a) => a.mtime != mtime || a.size.unwrap_or(0) != size,
                None => false,
            };
            if changed && !events.confirm_overwrite(&remote).await {
                return Ok(false);
            }
            let local_size = std::fs::metadata(local).map_err(|e| e.to_string())?.len();
            let tmp = sftp::join(&sftp::parent(&remote), &format!(".{}.munz-part", sftp::file_name(&remote)));
            c.create_empty(&tmp).await?;
            let no_cancel = AtomicBool::new(false);
            if let Err(e) = c.upload_range(local, &tmp, 0, local_size, &|_| {}, &no_cancel).await {
                let _ = c.remove_file(&tmp).await;
                return Err(e);
            }
            if let Some(m) = mode.or(now.as_ref().and_then(|a| a.permissions.map(|p| p & 0o7777))) {
                let _ = c.chmod(&tmp, m).await;
            }
            c.rename(&tmp, &remote, true).await?;
            let after = c.stat(&remote).await?;
            let mut entries = self.entries.lock().unwrap();
            if let Some(e) = entries.get_mut(local) {
                e.mtime = after.as_ref().and_then(|a| a.mtime);
                e.size = after.as_ref().and_then(|a| a.size).unwrap_or(local_size);
                e.hash = hash.clone();
            }
            Ok::<_, String>(true)
        }
        .await;
        self.busy.store(false, Ordering::SeqCst);
        match result {
            Ok(true) => events.uploaded(&remote),
            Ok(false) => {}
            Err(e) => events.failed(&remote, e),
        }
    }

    /// Beobachtung beenden und Temp-Kopien löschen.
    pub fn close(&self) {
        *self.watcher.lock().unwrap() = None;
        self.entries.lock().unwrap().clear();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

// ---------------------------------------------------------------------------
// VS Code finden und starten
// ---------------------------------------------------------------------------

pub fn find_vscode(custom: &str) -> Option<PathBuf> {
    let custom = custom.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        return p.exists().then_some(p);
    }
    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(PathBuf::from(&l).join(r"Programs\Microsoft VS Code\Code.exe"));
        }
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(p) = std::env::var_os(var) {
                candidates.push(PathBuf::from(p).join(r"Microsoft VS Code\Code.exe"));
            }
        }
        if let Some(found) = candidates.into_iter().find(|p| p.exists()) {
            return Some(found);
        }
    }
    // Im PATH suchen
    let names: &[&str] = if cfg!(windows) { &["code.cmd", "code.exe"] } else { &["code"] };
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .flat_map(|d| names.iter().map(move |n| d.join(n)))
            .find(|p| p.exists())
    })
}

pub fn launch_vscode(code: &Path, file: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(code);
    cmd.arg(file);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Kein Konsolenfenster für code.cmd
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().map(|_| ()).map_err(|e| crate::i18n::trf("rust.edit.vscode_startet_nicht", &[("err", e.to_string())]))
}

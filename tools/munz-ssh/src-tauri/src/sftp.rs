// SPDX-License-Identifier: GPL-3.0-only
//! SFTP-Kern: Verbindungen, Dateioperationen auf dem Server, pipelined Lesen/Schreiben.
//!
//! Wie viele Daten pro Verbindung gleichzeitig angefragt sind, regelt ein Byte-Budget nach
//! dem gemessenen Tempo (`Pacer`). Damit hängt das Tempo nicht an der Ping-Zeit pro Block,
//! und auf langsamen Leitungen läuft keine Anfrage ins Zeitlimit.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream::{FuturesOrdered, FuturesUnordered, StreamExt};
use russh::client::Handle;
use russh::ChannelMsg;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::rawsession::Limits;
use russh_sftp::client::RawSftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags, SftpHandle, StatusCode};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::ssh::{self, Client, HostKeyQuestion, SessionHost, Target};
use crate::vault::KnownHost;

/// Größte Blockgröße pro Anfrage. Die Grenzen des Servers (limits@openssh.com) verkleinern sie,
/// das Budget auf langsamen Leitungen ebenfalls.
const BLOCK_MAX: u32 = 256 * 1024;
/// Ohne Angabe des Servers nur die garantierten 32 KB.
const BLOCK_SAFE: u32 = 32 * 1024;
/// Zeitlimit der Bibliothek pro Anfrage. Nur ein Sicherheitsnetz, Hängen erkennt `STALL`.
const REQUEST_TIMEOUT_SECS: u64 = 180;
/// So lange ohne jede Antwort: die Verbindung gilt als hängend.
pub const STALL: Duration = Duration::from_secs(60);
/// Zeitlimit für einfache Befehle auf dem Server.
const EXEC_TIMEOUT: Duration = Duration::from_secs(60);

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// ---------------------------------------------------------------------------
// Host-Prüfung für SFTP-Verbindungen
// ---------------------------------------------------------------------------

/// Entscheidet über unbekannte Host-Keys (in der App: Tresor + Rückfrage).
pub trait Verifier: Send + Sync + 'static {
    fn status(&self, state: &'static str);
    fn known(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()>;
    fn confirm(&self, q: HostKeyQuestion) -> BoxFut<'_, bool>;
    /// `expected`: Fingerabdruck, der vor der Rückfrage gespeichert war (None = keiner).
    fn save(&self, kh: KnownHost, expected: Option<&str>) -> bool;
    /// Ausgehandelter Schlüsseltausch der ersten Verbindung
    fn kex(&self, _host: &str, _port: u16, _info: &ssh::KexInfo) {}
}

/// Host für SFTP-Verbindungen. Die erste Verbindung prüft normal.
/// Alle weiteren akzeptieren nur exakt den Schlüssel der ersten (gepinnt).
pub struct SftpHost {
    verifier: Option<Arc<dyn Verifier>>,
    pinned: Option<String>,
    presented: Mutex<Option<String>>,
}

impl SftpHost {
    pub fn first(verifier: Arc<dyn Verifier>) -> Arc<Self> {
        Arc::new(Self { verifier: Some(verifier), pinned: None, presented: Mutex::new(None) })
    }
    pub fn pinned(fingerprint: String) -> Arc<Self> {
        Arc::new(Self { verifier: None, pinned: Some(fingerprint), presented: Mutex::new(None) })
    }
    pub fn presented(&self) -> Option<String> {
        self.presented.lock().unwrap().clone()
    }
}

impl SessionHost for SftpHost {
    fn status(&self, state: &'static str) {
        if let Some(v) = &self.verifier {
            v.status(state);
        }
    }
    fn output(&self, _bytes: Vec<u8>) -> bool {
        true
    }
    fn known_host(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
        if let Some(fp) = &self.pinned {
            return Ok(Some(KnownHost {
                host: host.into(),
                port,
                algorithm: String::new(),
                fingerprint: fp.clone(),
                public_key: String::new(),
                added_at: 0,
            }));
        }
        match &self.verifier {
            Some(v) => v.known(host, port),
            None => Err(()),
        }
    }
    async fn confirm_host_key(&self, q: HostKeyQuestion) -> bool {
        if self.pinned.is_some() {
            return false;
        }
        match &self.verifier {
            Some(v) => v.confirm(q).await,
            None => false,
        }
    }
    fn save_known_host(&self, kh: KnownHost, expected: Option<&str>) -> bool {
        match (&self.pinned, &self.verifier) {
            (None, Some(v)) => v.save(kh, expected),
            _ => false,
        }
    }
    fn authenticated(&self) {}
    fn presented_key(&self, fingerprint: &str) {
        *self.presented.lock().unwrap() = Some(fingerprint.to_string());
    }
    fn kex_negotiated(&self, host: &str, port: u16, info: &ssh::KexInfo) {
        // Gepinnte Zusatzverbindungen gehören zum selben Server, sie zählen nicht extra
        if self.pinned.is_none() {
            if let Some(v) = &self.verifier {
                v.kex(host, port, info);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Verbindung
// ---------------------------------------------------------------------------

pub struct Conn {
    handle: Handle<Client<SftpHost>>,
    pub raw: RawSftpSession,
    pub read_len: u32,
    pub write_len: u32,
    /// Byte-Budget für gleichzeitige Anfragen
    pub pacer: Pacer,
    /// Der SFTP-Kanal hat versagt (Zeitlimit, Kanal weg), auch wenn SSH noch steht
    broken: AtomicBool,
}

#[derive(Serialize, Clone, Debug)]
pub struct RemoteEntry {
    pub name: String,
    /// "dir" | "file" | "link"
    pub kind: &'static str,
    /// Bei Symlinks: zeigt auf einen Ordner
    pub link_dir: bool,
    pub size: u64,
    pub mtime: Option<u32>,
    pub mode: Option<u32>,
    pub owner: Option<String>,
}

pub fn sftp_err(e: SftpError) -> String {
    match e {
        SftpError::Status(s) => match s.status_code {
            StatusCode::NoSuchFile => crate::i18n::tr("rust.sftp.datei_oder_ordner_nicht_gefunden"),
            StatusCode::PermissionDenied => crate::i18n::tr("rust.sftp.keine_berechtigung"),
            StatusCode::Failure if !s.error_message.is_empty() => crate::i18n::trf("rust.sftp.fehlgeschlagen", &[("err", s.error_message.clone())]),
            StatusCode::Failure => crate::i18n::tr("rust.sftp.vorgang_fehlgeschlagen_ordner_nicht_leer"),
            StatusCode::Eof => crate::i18n::tr("rust.sftp.unerwartetes_dateiende"),
            StatusCode::NoConnection | StatusCode::ConnectionLost => crate::i18n::tr("rust.sftp.verbindung_verloren"),
            other => crate::i18n::trf("rust.sftp.text", &[("other", other.to_string()), ("v1", s.error_message.to_string())]),
        },
        SftpError::Timeout => crate::i18n::tr("rust.sftp.zeitueberschreitung_bei_der_sftp_anfrage"),
        other => other.to_string(),
    }
}

fn is_status(e: &SftpError, code: StatusCode) -> bool {
    matches!(e, SftpError::Status(s) if s.status_code == code)
}

pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

pub fn parent(path: &str) -> String {
    match path.trim_end_matches('/').rfind('/') {
        Some(0) => "/".into(),
        Some(i) => path[..i].to_string(),
        None => ".".into(),
    }
}

pub fn file_name(path: &str) -> String {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_string()
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

impl Conn {
    pub async fn open(host: Arc<SftpHost>, target: &Target) -> Result<Self, String> {
        let handle = ssh::connect(host, target).await?;
        let mut ch = handle.channel_open_session().await.map_err(ssh::ssh_err)?;
        ch.request_subsystem(true, "sftp").await.map_err(ssh::ssh_err)?;
        // Auf die Antwort des Servers warten, sonst hängt init() bei fehlendem SFTP
        let reply = tokio::time::timeout(std::time::Duration::from_secs(15), async {
            loop {
                match ch.wait().await {
                    Some(ChannelMsg::Success) => return Ok(()),
                    Some(ChannelMsg::Failure) => {
                        return Err(crate::i18n::tr("rust.sftp.der_server_bietet_kein_sftp"))
                    }
                    Some(ChannelMsg::Close) | Some(ChannelMsg::Eof) | None => {
                        return Err(crate::i18n::tr("rust.sftp.der_server_hat_den_sftp"))
                    }
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| crate::i18n::tr("rust.sftp.keine_antwort_auf_die_sftp"))?;
        reply?;
        let cfg = russh_sftp::client::Config { request_timeout_secs: REQUEST_TIMEOUT_SECS, ..Default::default() };
        let mut raw = RawSftpSession::new_with_config(ch.into_stream(), cfg);
        tokio::time::timeout(STALL, raw.init())
            .await
            .map_err(|_| crate::i18n::tr("rust.sftp.keine_antwort_auf_die_sftp"))?
            .map_err(|e| crate::i18n::trf("rust.sftp.startet_nicht", &[("err", sftp_err(e))]))?;
        let (mut read_len, mut write_len) = (BLOCK_MAX, BLOCK_MAX);
        if let Ok(Ok(l)) = tokio::time::timeout(STALL, raw.limits()).await {
            if l.max_read_len > 0 {
                read_len = read_len.min(l.max_read_len as u32);
            }
            if l.max_write_len > 0 {
                write_len = write_len.min(l.max_write_len as u32);
            }
            raw.set_limits(Limits {
                packet_len: (l.max_packet_len > 0).then_some(l.max_packet_len),
                read_len: (l.max_read_len > 0).then_some(l.max_read_len),
                write_len: (l.max_write_len > 0).then_some(l.max_write_len),
                open_handles: (l.max_open_handles > 0).then_some(l.max_open_handles),
            });
        } else {
            // Ohne Angabe nur die garantierten 32 KB nutzen
            read_len = BLOCK_SAFE;
            write_len = BLOCK_SAFE;
        }
        Ok(Self { handle, raw, read_len, write_len, pacer: Pacer::default(), broken: AtomicBool::new(false) })
    }

    /// Verbindung nicht mehr nutzbar: SSH getrennt oder SFTP-Kanal hat versagt.
    pub fn is_closed(&self) -> bool {
        self.handle.is_closed() || self.broken.load(Ordering::SeqCst)
    }

    pub async fn close(&self) {
        let _ = self.raw.close_session();
        let _ = self
            .handle
            .disconnect(russh::Disconnect::ByApplication, "", "de")
            .await;
    }

    pub async fn realpath(&self, path: &str) -> Result<String, String> {
        let n = self.raw.realpath(path).await.map_err(sftp_err)?;
        n.files
            .first()
            .map(|f| f.filename.to_string())
            .ok_or_else(|| crate::i18n::tr("rust.sftp.pfad_nicht_aufloesbar"))
    }

    pub async fn stat(&self, path: &str) -> Result<Option<FileAttributes>, String> {
        match self.raw.stat(path).await {
            Ok(a) => Ok(Some(a.attrs)),
            Err(e) if is_status(&e, StatusCode::NoSuchFile) => Ok(None),
            Err(e) => Err(sftp_err(e)),
        }
    }

    pub async fn list(&self, path: &str) -> Result<Vec<RemoteEntry>, String> {
        let h = self.raw.opendir(path).await.map_err(sftp_err)?;
        let mut out = Vec::new();
        loop {
            match self.raw.readdir(h.handle.clone()).await {
                Ok(name) => {
                    for f in name.files {
                        let n = f.filename.to_string();
                        if n == "." || n == ".." {
                            continue;
                        }
                        let a = &f.attrs;
                        let kind = if a.is_symlink() {
                            "link"
                        } else if a.is_dir() {
                            "dir"
                        } else {
                            "file"
                        };
                        out.push(RemoteEntry {
                            name: n,
                            kind,
                            link_dir: false,
                            size: a.size.unwrap_or(0),
                            mtime: a.mtime,
                            mode: a.permissions.map(|p| p & 0o7777),
                            owner: a.user.clone().or_else(|| owner_from_longname(&f.longname)),
                        });
                    }
                }
                Err(e) if is_status(&e, StatusCode::Eof) => break,
                Err(e) => {
                    let _ = self.raw.close(h.handle).await;
                    return Err(sftp_err(e));
                }
            }
        }
        let _ = self.raw.close(h.handle).await;

        // Symlinks: Ziel prüfen, damit Ordner-Links öffnen (parallel)
        let mut stats = FuturesUnordered::new();
        for (i, e) in out.iter().enumerate() {
            if e.kind == "link" {
                let p = join(path, &e.name);
                stats.push(async move { (i, self.raw.stat(p).await) });
            }
        }
        while let Some((i, r)) = stats.next().await {
            if let Ok(a) = r {
                out[i].link_dir = a.attrs.is_dir();
                if !out[i].link_dir {
                    out[i].size = a.attrs.size.unwrap_or(0);
                }
            }
        }
        Ok(out)
    }

    pub async fn mkdir(&self, path: &str) -> Result<(), String> {
        self.raw
            .mkdir(path, FileAttributes::empty())
            .await
            .map(|_| ())
            .map_err(sftp_err)
    }

    /// Wie `mkdir -p`
    pub async fn mkdir_p(&self, path: &str) -> Result<(), String> {
        if self.stat(path).await?.is_some_and(|a| a.is_dir()) {
            return Ok(());
        }
        let mut cur = String::new();
        for part in path.split('/') {
            if part.is_empty() {
                if cur.is_empty() {
                    cur.push('/');
                }
                continue;
            }
            cur = if cur.is_empty() || cur == "/" { format!("{cur}{part}") } else { format!("{cur}/{part}") };
            match self.stat(&cur).await? {
                Some(a) if a.is_dir() => {}
                Some(_) => return Err(crate::i18n::trf("rust.sftp.datei_kein_ordner", &[("path", cur.to_string())])),
                None => self.mkdir(&cur).await?,
            }
        }
        Ok(())
    }

    pub async fn touch(&self, path: &str) -> Result<(), String> {
        let h = self
            .raw
            .open(path, OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE, FileAttributes::empty())
            .await
            .map_err(|e| {
                if is_status(&e, StatusCode::Failure) {
                    crate::i18n::tr("rust.sftp.eine_datei_mit_diesem_namen")
                } else {
                    sftp_err(e)
                }
            })?;
        self.raw.close(h.handle).await.map_err(sftp_err)?;
        Ok(())
    }

    /// Umbenennen. Mit `overwrite` ersetzt das Ziel atomar (posix-rename@openssh.com).
    pub async fn rename(&self, from: &str, to: &str, overwrite: bool) -> Result<(), String> {
        if overwrite {
            if self.raw.posix_rename(from, to).await.is_ok() {
                return Ok(());
            }
            if self.stat(to).await?.is_some() {
                self.raw.remove(to).await.map_err(sftp_err)?;
            }
        } else if self.stat(to).await?.is_some() {
            return Err(crate::i18n::tr("rust.sftp.am_ziel_existiert_schon_eine"));
        }
        self.raw.rename(from, to).await.map(|_| ()).map_err(sftp_err)
    }

    pub async fn chmod(&self, path: &str, mode: u32) -> Result<(), String> {
        let attrs = FileAttributes { permissions: Some(mode & 0o7777), ..FileAttributes::empty() };
        self.raw.setstat(path, attrs).await.map(|_| ()).map_err(sftp_err)
    }

    pub async fn set_mtime(&self, path: &str, mtime: u32) -> Result<(), String> {
        let attrs = FileAttributes { atime: Some(mtime), mtime: Some(mtime), ..FileAttributes::empty() };
        self.raw.setstat(path, attrs).await.map(|_| ()).map_err(sftp_err)
    }

    /// Rechte und Änderungszeit in einer Anfrage setzen.
    pub async fn set_attrs(&self, path: &str, mode: Option<u32>, mtime: Option<u32>) -> Result<(), String> {
        let Some(attrs) = attrs_for(mode, mtime) else { return Ok(()) };
        self.raw.setstat(path, attrs).await.map(|_| ()).map_err(sftp_err)
    }

    pub async fn remove_file(&self, path: &str) -> Result<(), String> {
        self.raw.remove(path).await.map(|_| ()).map_err(sftp_err)
    }

    /// Datei oder Ordner samt Inhalt löschen.
    pub fn delete_recursive<'a>(&'a self, path: &'a str) -> BoxFut<'a, Result<(), String>> {
        Box::pin(async move {
            let attrs = self.raw.lstat(path).await.map_err(sftp_err)?.attrs;
            if attrs.is_dir() {
                for e in self.list(path).await? {
                    let child = join(path, &e.name);
                    self.delete_recursive(&child).await?;
                }
                self.raw.rmdir(path).await.map(|_| ()).map_err(sftp_err)
            } else {
                self.remove_file(path).await
            }
        })
    }

    /// Befehl auf dem Server ausführen: (Exit-Code, Ausgabe). Höchstens 60 s.
    #[cfg_attr(not(test), allow(dead_code))]
    pub async fn exec(&self, cmd: &str) -> Result<(Option<u32>, String), String> {
        self.exec_timeout(cmd, EXEC_TIMEOUT).await
    }

    /// Befehl mit Zeitlimit. Die Eingabe wird sofort geschlossen (EOF): Erzwingt der Server
    /// einen anderen Befehl (z. B. `ForceCommand internal-sftp`), endet dieser statt zu warten.
    pub async fn exec_timeout(&self, cmd: &str, limit: Duration) -> Result<(Option<u32>, String), String> {
        let open = async {
            let ch = self.handle.channel_open_session().await.map_err(ssh::ssh_err)?;
            ch.exec(true, cmd).await.map_err(ssh::ssh_err)?;
            let _ = ch.eof().await;
            Ok::<_, String>(ch)
        };
        let mut ch = tokio::time::timeout(EXEC_TIMEOUT, open)
            .await
            .map_err(|_| crate::i18n::tr("rust.sftp.befehl_zeitlimit"))??;
        let run = async {
            let mut out = Vec::new();
            let mut code = None;
            while let Some(msg) = ch.wait().await {
                match msg {
                    ChannelMsg::Data { data } => {
                        // Mehr als 1 MB Ausgabe braucht hier niemand
                        if out.len() < 1024 * 1024 {
                            out.extend_from_slice(&data);
                        }
                    }
                    ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                    ChannelMsg::Close => break,
                    _ => {}
                }
            }
            (code, String::from_utf8_lossy(&out).to_string())
        };
        match tokio::time::timeout(limit, run).await {
            Ok(r) => Ok(r),
            Err(_) => {
                let _ = ch.close().await;
                Err(crate::i18n::tr("rust.sftp.befehl_zeitlimit"))
            }
        }
    }

    /// SHA-256 einer Datei auf dem Server. `None`, wenn sha256sum fehlt oder der Server
    /// keine Befehle zulässt. Zeitlimit wächst mit der Dateigröße (mindestens 10 MB/s).
    pub async fn sha256(&self, path: &str, size: u64) -> Result<Option<String>, String> {
        let limit = Duration::from_secs(60 + size / (10 * 1024 * 1024));
        let (code, out) = self.exec_timeout(&format!("sha256sum -- {}", shell_quote(path)), limit).await?;
        if code != Some(0) {
            return Ok(None);
        }
        Ok(out.split_whitespace().next().filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).map(|h| h.to_lowercase()))
    }

    // -----------------------------------------------------------------------
    // Pipelined Übertragung von Bereichen
    //
    // - Wie viel unterwegs ist, regelt das Byte-Budget des `Pacer` (gemessenes Tempo × 4 s).
    //   Langsame Leitungen bekommen wenig, schnelle viel. So läuft keine Anfrage ins Zeitlimit,
    //   nur weil viele andere vor ihr in der Leitung stecken.
    // - Hängen erkennt die Wartezeit auf die nächste Antwort (`STALL`), nicht ein Limit pro Anfrage.
    // - Ein Aufruf kann mehrere Bereiche hintereinander übertragen (`next`), ohne dass die
    //   Pipeline dazwischen leerläuft und ohne die Datei neu zu öffnen.
    // - Bei Fehlern meldet die Funktion für jeden offenen Bereich, ab wo er fortgesetzt werden kann.
    // -----------------------------------------------------------------------

    fn block_for(&self, max: u32) -> u64 {
        let budget = self.pacer.budget();
        (budget / 8).clamp(BLOCK_SAFE.min(max) as u64, max as u64)
    }

    fn mark_broken(&self, e: &XferError) {
        if e.kind == ErrKind::Transient {
            self.broken.store(true, Ordering::SeqCst);
        }
    }

    /// Liest Bereiche aus `remote` und schreibt sie an dieselbe Stelle in `local` (Datei muss existieren).
    pub async fn download_ranges(
        &self,
        remote: &str,
        local: &std::path::Path,
        first: RangeTask,
        hooks: Hooks<'_>,
    ) -> Result<Vec<u32>, RangeFail> {
        let mut st = RangeSet::new(first);
        let h = match self.raw.open(remote, OpenFlags::READ, FileAttributes::empty()).await {
            Ok(h) => h.handle,
            Err(e) => return Err(st.fail(XferError::sftp(e))),
        };
        let r = self.download_inner(&h, local, &mut st, hooks).await;
        // Schließen ohne auf die Antwort zu warten: spart eine Laufzeit pro Datei bzw. Stück
        self.close_nowait(h);
        match r {
            Ok(()) => Ok(st.completed),
            Err(e) => {
                self.mark_broken(&e);
                Err(st.fail(e))
            }
        }
    }

    async fn download_inner(
        &self,
        handle: &SftpHandle,
        local: &std::path::Path,
        st: &mut RangeSet,
        mut hooks: Hooks<'_>,
    ) -> Result<(), XferError> {
        let lerr = |e: std::io::Error| XferError::local(crate::i18n::trf("rust.sftp.lokale_datei", &[("e", e.to_string())]));
        let file = tokio::fs::OpenOptions::new().write(true).open(local).await.map_err(lerr)?;
        let mut file = tokio::io::BufWriter::with_capacity(1024 * 1024, file);
        let mut pos: Option<u64> = None;
        let mut max_block = self.read_len;
        let mut inflight = FuturesOrdered::new();
        let mut inflight_bytes = 0u64;
        self.pacer.begin();
        let result: Result<(), XferError> = async {
            loop {
                // Auffüllen bis zum Budget
                while inflight_bytes < self.pacer.budget() {
                    let Some(ri) = st.feeding(&mut hooks) else { break };
                    let r = &mut st.ranges[ri];
                    let len = self.block_for(max_block).min(r.end - r.next);
                    let off = r.next;
                    r.next += len;
                    let hd = handle.clone();
                    inflight.push_back(async move { (ri, off, len, self.raw.read(hd, off, len as u32).await) });
                    inflight_bytes += len;
                }
                if inflight.is_empty() {
                    break;
                }
                let next = tokio::time::timeout(STALL, inflight.next()).await.map_err(|_| XferError::stall())?;
                let Some((ri, off, len, res)) = next else { break };
                inflight_bytes -= len;
                if hooks.cancel.load(Ordering::Relaxed) {
                    return Err(XferError::canceled());
                }
                let mut data = match res {
                    Ok(d) => d.data,
                    Err(e) if is_status(&e, StatusCode::Eof) => Vec::new(),
                    Err(e) => return Err(XferError::sftp(e)),
                };
                // Kurze Antwort: Rest nachfordern und künftig kleinere Blöcke anfragen
                if (data.len() as u64) < len && !data.is_empty() {
                    let got = (data.len() as u32 / 4096 * 4096).max(4096);
                    max_block = max_block.min(got);
                }
                while (data.len() as u64) < len {
                    let got = data.len() as u64;
                    let more = tokio::time::timeout(STALL, self.raw.read(handle.clone(), off + got, (len - got) as u32))
                        .await
                        .map_err(|_| XferError::stall())?;
                    match more {
                        Ok(d) if !d.data.is_empty() => data.extend_from_slice(&d.data),
                        Ok(_) => return Err(XferError::permanent(crate::i18n::tr("rust.sftp.die_datei_wurde_waehrend_der"))),
                        Err(e) if is_status(&e, StatusCode::Eof) => {
                            return Err(XferError::permanent(crate::i18n::tr("rust.sftp.die_datei_wurde_waehrend_der")))
                        }
                        Err(e) => return Err(XferError::sftp(e)),
                    }
                }
                if pos != Some(off) {
                    file.seek(std::io::SeekFrom::Start(off)).await.map_err(lerr)?;
                }
                file.write_all(&data).await.map_err(lerr)?;
                pos = Some(off + len);
                self.pacer.record(len);
                (hooks.progress)(len);
                st.acked(ri, off, len, true);
            }
            Ok(())
        }
        .await;
        // Was im Puffer steht, gilt erst nach dem Schreiben als bestätigt
        if file.flush().await.is_err() {
            st.reset_unflushed();
            return Err(result.err().unwrap_or_else(|| XferError::local(crate::i18n::tr("rust.sftp.lokale_datei_schreiben"))));
        }
        result
    }

    /// Schreibt Bereiche aus `local` an dieselbe Stelle in `remote`.
    /// `opts.create`: Datei anlegen bzw. leeren (nur wenn ab Byte 0 übertragen wird).
    /// `opts.attrs`: Rechte und Zeit über das offene Handle setzen, bevor es geschlossen wird.
    pub async fn upload_ranges(
        &self,
        local: &std::path::Path,
        remote: &str,
        first: RangeTask,
        opts: UploadOpts,
        hooks: Hooks<'_>,
    ) -> Result<Vec<u32>, RangeFail> {
        let mut st = RangeSet::new(first);
        let flags = if opts.create {
            OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE
        } else {
            OpenFlags::WRITE
        };
        let h = match self.raw.open(remote, flags, FileAttributes::empty()).await {
            Ok(h) => h.handle,
            Err(e) => return Err(st.fail(XferError::sftp(e))),
        };
        let r = self.upload_inner(&h, local, &mut st, hooks).await;
        let r = match r {
            Ok(()) => {
                if let Some(a) = opts.attrs {
                    let _ = tokio::time::timeout(STALL, self.raw.fsetstat(h.clone(), a)).await;
                }
                // Beim Upload zählt das Schließen: erst danach sind die Daten sicher beim Server
                match tokio::time::timeout(STALL, self.raw.close(h)).await {
                    Ok(Ok(_)) => Ok(()),
                    Ok(Err(e)) => Err(XferError::sftp(e)),
                    Err(_) => Err(XferError::stall()),
                }
            }
            Err(e) => {
                self.close_nowait(h);
                Err(e)
            }
        };
        match r {
            Ok(()) => Ok(st.completed),
            Err(e) => {
                self.mark_broken(&e);
                // Ohne bestätigtes Schließen gilt beim Upload nichts als sicher geschrieben
                if st.ranges.iter().all(|r| r.confirmed >= r.end) {
                    st.completed.clear();
                    st.reset_all();
                }
                Err(st.fail(e))
            }
        }
    }

    async fn upload_inner(
        &self,
        handle: &SftpHandle,
        local: &std::path::Path,
        st: &mut RangeSet,
        mut hooks: Hooks<'_>,
    ) -> Result<(), XferError> {
        let lerr = |e: std::io::Error| XferError::local(crate::i18n::trf("rust.sftp.lokale_datei", &[("e", e.to_string())]));
        let file = tokio::fs::File::open(local).await.map_err(lerr)?;
        let mut file = tokio::io::BufReader::with_capacity(1024 * 1024, file);
        let mut pos: Option<u64> = None;
        let mut inflight = FuturesUnordered::new();
        let mut inflight_bytes = 0u64;
        self.pacer.begin();
        loop {
            if hooks.cancel.load(Ordering::Relaxed) {
                return Err(XferError::canceled());
            }
            while inflight_bytes < self.pacer.budget() {
                let Some(ri) = st.feeding(&mut hooks) else { break };
                let r = &mut st.ranges[ri];
                let len = self.block_for(self.write_len).min(r.end - r.next);
                let off = r.next;
                if pos != Some(off) {
                    file.seek(std::io::SeekFrom::Start(off)).await.map_err(lerr)?;
                }
                let mut buf = vec![0u8; len as usize];
                file.read_exact(&mut buf).await.map_err(lerr)?;
                pos = Some(off + len);
                // write_nowait schickt sofort, ohne auf das Abfragen der Zukunft zu warten
                let pending = self.raw.write_nowait(handle, off, &buf).map_err(XferError::sftp)?;
                let r = &mut st.ranges[ri];
                r.next += len;
                r.outstanding.insert(off);
                inflight.push(async move { (ri, off, len, pending.await) });
                inflight_bytes += len;
            }
            if inflight.is_empty() {
                return Ok(());
            }
            let next = tokio::time::timeout(STALL, inflight.next()).await.map_err(|_| XferError::stall())?;
            let Some((ri, off, len, res)) = next else { return Ok(()) };
            inflight_bytes -= len;
            res.map_err(XferError::sftp)?;
            self.pacer.record(len);
            (hooks.progress)(len);
            st.acked(ri, off, len, false);
        }
    }

    fn close_nowait(&self, handle: SftpHandle) {
        // Das Paket geht beim ersten Abfragen hinaus, die Antwort wird nicht abgewartet
        use futures::FutureExt;
        let _ = self.raw.close(handle).now_or_never();
    }

    /// Ein Bereich `[start, end)` in eine vorhandene lokale Datei (Sync, Bearbeiten).
    pub async fn download_range(
        &self,
        remote: &str,
        local: &std::path::Path,
        start: u64,
        end: u64,
        progress: &(dyn Fn(u64) + Sync),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        if start >= end {
            return Ok(());
        }
        let mut none = || None;
        let hooks = Hooks { progress, cancel, next: &mut none };
        self.download_ranges(remote, local, RangeTask { id: 0, start, end }, hooks)
            .await
            .map(|_| ())
            .map_err(|f| f.err.msg)
    }

    /// Ein Bereich `[start, end)` in eine vorhandene Server-Datei (Sync, Bearbeiten).
    pub async fn upload_range(
        &self,
        local: &std::path::Path,
        remote: &str,
        start: u64,
        end: u64,
        progress: &(dyn Fn(u64) + Sync),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        if start >= end {
            return Ok(());
        }
        let mut none = || None;
        let hooks = Hooks { progress, cancel, next: &mut none };
        self.upload_ranges(local, remote, RangeTask { id: 0, start, end }, UploadOpts::default(), hooks)
            .await
            .map(|_| ())
            .map_err(|f| f.err.msg)
    }

    /// Leere Datei anlegen oder kürzen (Ziel für Uploads).
    pub async fn create_empty(&self, path: &str) -> Result<(), String> {
        let h = self
            .raw
            .open(path, OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE, FileAttributes::empty())
            .await
            .map_err(sftp_err)?;
        self.raw.close(h.handle).await.map_err(sftp_err)?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Fehler, Bereiche, Tempo-Regelung
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrKind {
    /// Leitung, Zeit, Verbindung: neuer Versuch kann helfen
    Transient,
    /// Antwort des Servers (Rechte, fehlt, voll) oder lokaler Fehler: Wiederholen hilft nicht
    Permanent,
    Canceled,
}

#[derive(Debug, Clone)]
pub struct XferError {
    pub msg: String,
    pub kind: ErrKind,
}

impl XferError {
    pub fn transient(msg: String) -> Self {
        Self { msg, kind: ErrKind::Transient }
    }
    pub fn permanent(msg: String) -> Self {
        Self { msg, kind: ErrKind::Permanent }
    }
    pub fn local(msg: String) -> Self {
        Self::permanent(msg)
    }
    pub fn canceled() -> Self {
        Self { msg: CANCELED.to_string(), kind: ErrKind::Canceled }
    }
    pub fn stall() -> Self {
        Self::transient(crate::i18n::trf("rust.sftp.keine_antwort_seit", &[("s", STALL.as_secs().to_string())]))
    }
    pub fn sftp(e: SftpError) -> Self {
        let kind = match &e {
            SftpError::Status(s) => match s.status_code {
                StatusCode::NoConnection | StatusCode::ConnectionLost => ErrKind::Transient,
                _ => ErrKind::Permanent,
            },
            SftpError::Limited(_) => ErrKind::Permanent,
            _ => ErrKind::Transient,
        };
        Self { msg: sftp_err(e), kind }
    }
}

/// Ein Bereich `[start, end)` einer Datei. `id` gehört dem Aufrufer (z. B. Stücknummer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeTask {
    pub id: u32,
    pub start: u64,
    pub end: u64,
}

#[derive(Debug, Clone, Default)]
pub struct UploadOpts {
    pub create: bool,
    pub attrs: Option<FileAttributes>,
}

pub struct Hooks<'a> {
    pub progress: &'a (dyn Fn(u64) + Sync),
    pub cancel: &'a AtomicBool,
    /// Nächsten Bereich derselben Datei holen, sobald der aktuelle vollständig angefragt ist
    pub next: &'a mut (dyn FnMut() -> Option<RangeTask> + Send),
}

/// Fehler mit allem, was zum Fortsetzen nötig ist.
#[derive(Debug)]
pub struct RangeFail {
    pub err: XferError,
    /// Fertig übertragene Bereiche
    pub completed: Vec<u32>,
    /// Nicht fertige Bereiche, `start` = ab hier fortsetzen
    pub open: Vec<RangeTask>,
    /// Gemeldeter Fortschritt, der nicht in einem bestätigten Teil liegt (abziehen)
    pub uncounted: u64,
    /// In diesem Versuch kam der bestätigte Teil voran
    pub progressed: bool,
}

struct RangeState {
    id: u32,
    begin: u64,
    end: u64,
    /// Nächstes anzufragendes Byte
    next: u64,
    /// Bis hier lückenlos bestätigt
    confirmed: u64,
    /// Gemeldeter Fortschritt in diesem Aufruf
    counted: u64,
    /// Offene Anfragen (Upload, Antworten kommen in beliebiger Reihenfolge)
    outstanding: std::collections::BTreeSet<u64>,
}

struct RangeSet {
    ranges: Vec<RangeState>,
    completed: Vec<u32>,
    exhausted: bool,
}

impl RangeSet {
    fn new(first: RangeTask) -> Self {
        let mut s = Self { ranges: Vec::new(), completed: Vec::new(), exhausted: false };
        s.add(first);
        s
    }

    fn add(&mut self, t: RangeTask) {
        self.ranges.push(RangeState {
            id: t.id,
            begin: t.start,
            end: t.end,
            next: t.start,
            confirmed: t.start,
            counted: 0,
            outstanding: Default::default(),
        });
        if t.start >= t.end {
            self.completed.push(t.id);
        }
    }

    /// Index des Bereichs, aus dem als Nächstes angefragt wird. Holt bei Bedarf einen neuen.
    fn feeding(&mut self, hooks: &mut Hooks<'_>) -> Option<usize> {
        loop {
            let last = self.ranges.len() - 1;
            if self.ranges[last].next < self.ranges[last].end {
                return Some(last);
            }
            if self.exhausted {
                return None;
            }
            match (hooks.next)() {
                Some(t) => self.add(t),
                None => {
                    self.exhausted = true;
                    return None;
                }
            }
        }
    }

    /// Antwort bestätigt. `ordered`: Antworten kommen in Dateireihenfolge (Download).
    fn acked(&mut self, ri: usize, off: u64, len: u64, ordered: bool) {
        let r = &mut self.ranges[ri];
        r.counted += len;
        if ordered {
            r.confirmed = off + len;
        } else {
            r.outstanding.remove(&off);
            r.confirmed = match r.outstanding.first() {
                Some(&o) => o,
                None => r.next,
            };
        }
        if r.confirmed >= r.end && !self.completed.contains(&r.id) {
            self.completed.push(r.id);
        }
    }

    /// Lokales Schreiben fehlgeschlagen: nichts aus diesem Aufruf gilt als sicher.
    fn reset_unflushed(&mut self) {
        self.reset_all();
        self.completed.retain(|_| false);
    }

    fn reset_all(&mut self) {
        for r in &mut self.ranges {
            r.confirmed = r.begin;
        }
    }

    fn fail(&mut self, err: XferError) -> RangeFail {
        let mut open = Vec::new();
        let mut uncounted = 0;
        let mut progressed = false;
        for r in &self.ranges {
            let kept = r.confirmed - r.begin;
            if kept > 0 {
                progressed = true;
            }
            uncounted += r.counted.saturating_sub(kept);
            if !self.completed.contains(&r.id) {
                open.push(RangeTask { id: r.id, start: r.confirmed, end: r.end });
            }
        }
        RangeFail { err, completed: std::mem::take(&mut self.completed), open, uncounted, progressed }
    }
}

const BUDGET_MIN: u64 = 256 * 1024;
const BUDGET_MAX: u64 = 8 * 1024 * 1024;
const BUDGET_START: u64 = 1024 * 1024;
/// Unterwegs höchstens so viele Sekunden Daten beim gemessenen Tempo
const BUDGET_SECS: f64 = 4.0;

/// Regelt pro Verbindung, wie viele Bytes gleichzeitig angefragt sein dürfen.
pub struct Pacer {
    inner: Mutex<PacerState>,
}

struct PacerState {
    budget: u64,
    rate: f64,
    since: std::time::Instant,
    bytes: u64,
    last: std::time::Instant,
}

impl Default for Pacer {
    fn default() -> Self {
        let now = std::time::Instant::now();
        Self { inner: Mutex::new(PacerState { budget: BUDGET_START, rate: 0.0, since: now, bytes: 0, last: now }) }
    }
}

impl Pacer {
    pub fn budget(&self) -> u64 {
        self.inner.lock().unwrap().budget
    }

    /// Beginn einer Übertragung: Pausen davor zählen nicht ins Tempo. Laufen schon andere
    /// Übertragungen auf der Verbindung (mehrere kleine Dateien), läuft die Messung weiter.
    fn begin(&self) {
        let mut s = self.inner.lock().unwrap();
        if s.last.elapsed() > Duration::from_secs(1) {
            s.since = std::time::Instant::now();
            s.bytes = 0;
        }
    }

    fn record(&self, n: u64) {
        let mut s = self.inner.lock().unwrap();
        s.last = std::time::Instant::now();
        s.bytes += n;
        let dt = s.since.elapsed().as_secs_f64();
        if dt >= 0.5 {
            let r = s.bytes as f64 / dt;
            s.rate = if s.rate == 0.0 { r } else { s.rate * 0.7 + r * 0.3 };
            s.budget = ((s.rate * BUDGET_SECS) as u64).clamp(BUDGET_MIN, BUDGET_MAX);
            s.since = std::time::Instant::now();
            s.bytes = 0;
        }
    }

}

pub const CANCELED: &str = "Abgebrochen.";

fn owner_from_longname(longname: &str) -> Option<String> {
    // Format: "-rw-r--r--    1 user group  size date name"
    longname.split_whitespace().nth(2).map(|s| s.to_string())
}

/// Attribute für Rechte und Zeit, `None` wenn nichts zu setzen ist.
pub fn attrs_for(mode: Option<u32>, mtime: Option<u32>) -> Option<FileAttributes> {
    if mode.is_none() && mtime.is_none() {
        return None;
    }
    Some(FileAttributes { permissions: mode.map(|m| m & 0o7777), atime: mtime, mtime, ..FileAttributes::empty() })
}

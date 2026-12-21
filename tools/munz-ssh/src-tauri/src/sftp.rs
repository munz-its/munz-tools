// SPDX-License-Identifier: GPL-3.0-only
//! SFTP-Kern: Verbindungen, Dateioperationen auf dem Server, pipelined Lesen/Schreiben.
//!
//! Jede Verbindung hält bis zu `PIPELINE` Anfragen gleichzeitig offen, wie OpenSSH.
//! Damit hängt das Tempo nicht mehr an der Ping-Zeit pro Block.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use futures::stream::{FuturesOrdered, FuturesUnordered, StreamExt};
use russh::client::Handle;
use russh::ChannelMsg;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::rawsession::Limits;
use russh_sftp::client::RawSftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags, StatusCode};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::ssh::{self, Client, HostKeyQuestion, SessionHost, Target};
use crate::vault::KnownHost;

/// Gleichzeitig offene Anfragen pro Verbindung.
pub const PIPELINE: usize = 64;
/// Blockgröße pro Anfrage (wird an die Server-Grenzen angepasst).
const BLOCK: u32 = 64 * 1024;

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
        let cfg = russh_sftp::client::Config { request_timeout_secs: 60, ..Default::default() };
        let mut raw = RawSftpSession::new_with_config(ch.into_stream(), cfg);
        raw.init().await.map_err(|e| crate::i18n::trf("rust.sftp.startet_nicht", &[("err", sftp_err(e))]))?;
        let (mut read_len, mut write_len) = (BLOCK, BLOCK);
        if let Ok(l) = raw.limits().await {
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
            read_len = 32 * 1024;
            write_len = 32 * 1024;
        }
        Ok(Self { handle, raw, read_len, write_len })
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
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

    /// Befehl auf dem Server ausführen: (Exit-Code, Ausgabe).
    pub async fn exec(&self, cmd: &str) -> Result<(Option<u32>, String), String> {
        let mut ch = self.handle.channel_open_session().await.map_err(ssh::ssh_err)?;
        ch.exec(true, cmd).await.map_err(ssh::ssh_err)?;
        let mut out = Vec::new();
        let mut code = None;
        while let Some(msg) = ch.wait().await {
            match msg {
                ChannelMsg::Data { data } => out.extend_from_slice(&data),
                ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        Ok((code, String::from_utf8_lossy(&out).to_string()))
    }

    /// SHA-256 einer Datei auf dem Server. `None`, wenn sha256sum fehlt.
    pub async fn sha256(&self, path: &str) -> Result<Option<String>, String> {
        let (code, out) = self.exec(&format!("sha256sum -- {}", shell_quote(path))).await?;
        if code != Some(0) {
            return Ok(None);
        }
        Ok(out.split_whitespace().next().filter(|h| h.len() == 64).map(|h| h.to_lowercase()))
    }

    // -----------------------------------------------------------------------
    // Pipelined Übertragung eines Bereichs [start, end)
    // -----------------------------------------------------------------------

    /// Liest `[start, end)` aus `remote` und schreibt es an dieselbe Stelle in `local`.
    pub async fn download_range(
        &self,
        remote: &str,
        local: &std::path::Path,
        start: u64,
        end: u64,
        progress: &(dyn Fn(u64) + Sync),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let h = self
            .raw
            .open(remote, OpenFlags::READ, FileAttributes::empty())
            .await
            .map_err(sftp_err)?;
        let handle = h.handle;
        let result = async {
            let mut file = tokio::fs::OpenOptions::new()
                .write(true)
                .open(local)
                .await
                .map_err(|e| crate::i18n::trf("rust.sftp.lokale_datei", &[("e", e.to_string())]))?;
            file.seek(std::io::SeekFrom::Start(start)).await.map_err(|e| e.to_string())?;
            let mut file = tokio::io::BufWriter::with_capacity(1024 * 1024, file);
            let block = self.read_len as u64;
            let mut next = start;
            let mut inflight = FuturesOrdered::new();
            while next < end || !inflight.is_empty() {
                while inflight.len() < PIPELINE && next < end {
                    let len = block.min(end - next);
                    let off = next;
                    let hd = handle.clone();
                    inflight.push_back(async move { (off, len, self.raw.read(hd, off, len as u32).await) });
                    next += len;
                }
                let Some((off, len, res)) = inflight.next().await else { break };
                if cancel.load(Ordering::Relaxed) {
                    return Err(CANCELED.to_string());
                }
                let mut data = match res {
                    Ok(d) => d.data,
                    Err(e) if is_status(&e, StatusCode::Eof) => Vec::new(),
                    Err(e) => return Err(sftp_err(e)),
                };
                // Kurze Antworten auffüllen
                while (data.len() as u64) < len {
                    let got = data.len() as u64;
                    match self.raw.read(handle.clone(), off + got, (len - got) as u32).await {
                        Ok(d) if !d.data.is_empty() => data.extend_from_slice(&d.data),
                        Ok(_) => return Err(crate::i18n::tr("rust.sftp.die_datei_wurde_waehrend_der")),
                        Err(e) if is_status(&e, StatusCode::Eof) => {
                            return Err(crate::i18n::tr("rust.sftp.die_datei_wurde_waehrend_der"))
                        }
                        Err(e) => return Err(sftp_err(e)),
                    }
                }
                file.write_all(&data).await.map_err(|e| crate::i18n::trf("rust.sftp.lokale_datei", &[("e", e.to_string())]))?;
                progress(len);
            }
            file.flush().await.map_err(|e| crate::i18n::trf("rust.sftp.lokale_datei", &[("e", e.to_string())]))?;
            Ok(())
        }
        .await;
        let _ = self.raw.close(handle).await;
        result
    }

    /// Schreibt `[start, end)` aus `local` an dieselbe Stelle in `remote` (Datei muss existieren).
    pub async fn upload_range(
        &self,
        local: &std::path::Path,
        remote: &str,
        start: u64,
        end: u64,
        progress: &(dyn Fn(u64) + Sync),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let h = self
            .raw
            .open(remote, OpenFlags::WRITE, FileAttributes::empty())
            .await
            .map_err(sftp_err)?;
        let handle = h.handle;
        let result = async {
            let file = tokio::fs::File::open(local).await.map_err(|e| crate::i18n::trf("rust.sftp.lokale_datei", &[("e", e.to_string())]))?;
            let mut file = tokio::io::BufReader::with_capacity(1024 * 1024, file);
            file.seek(std::io::SeekFrom::Start(start)).await.map_err(|e| e.to_string())?;
            let block = self.write_len as u64;
            let mut off = start;
            let mut inflight = FuturesUnordered::new();
            while off < end {
                if cancel.load(Ordering::Relaxed) {
                    return Err(CANCELED.to_string());
                }
                let len = block.min(end - off);
                let mut buf = vec![0u8; len as usize];
                file.read_exact(&mut buf).await.map_err(|e| crate::i18n::trf("rust.sftp.lokale_datei", &[("e", e.to_string())]))?;
                if inflight.len() >= PIPELINE {
                    let (l, r): (u64, Result<_, SftpError>) = inflight.next().await.unwrap();
                    r.map_err(sftp_err)?;
                    progress(l);
                }
                let hd = handle.clone();
                let o = off;
                inflight.push(async move { (len, self.raw.write(hd, o, buf).await) });
                off += len;
            }
            while let Some((l, r)) = inflight.next().await {
                r.map_err(sftp_err)?;
                progress(l);
            }
            Ok(())
        }
        .await;
        let _ = self.raw.close(handle).await;
        result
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

pub const CANCELED: &str = "Abgebrochen.";

fn owner_from_longname(longname: &str) -> Option<String> {
    // Format: "-rw-r--r--    1 user group  size date name"
    longname.split_whitespace().nth(2).map(|s| s.to_string())
}

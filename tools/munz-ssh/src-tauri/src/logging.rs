// SPDX-License-Identifier: GPL-3.0-only
//! Protokoll der App unter %APPDATA%\de.munzits.munzssh\logs\.
//!
//! Regeln: höchstens 5 Dateien zu je 1 MB (munz-ssh.log, munz-ssh.1.log … munz-ssh.4.log),
//! keine Passwörter, Schlüssel oder Passphrasen, Server nur über ihre interne Id, kein Upload.
//! Zur Sicherheit entfernt `scrub` private Schlüssel und alles nach "password=" o. Ä.,
//! falls doch einmal etwas durchrutscht.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use log::{LevelFilter, Log, Metadata, Record};

pub const LOG_DIR: &str = "logs";
const FILE: &str = "munz-ssh";
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_FILES: usize = 5;

struct Logger {
    dir: PathBuf,
    file: Mutex<Option<File>>,
}

fn path(dir: &Path, n: usize) -> PathBuf {
    if n == 0 {
        dir.join(format!("{FILE}.log"))
    } else {
        dir.join(format!("{FILE}.{n}.log"))
    }
}

/// Schiebt munz-ssh.log → .1 → .2 …, die älteste fällt weg.
fn rotate(dir: &Path) {
    let _ = fs::remove_file(path(dir, MAX_FILES - 1));
    for n in (0..MAX_FILES - 1).rev() {
        let _ = fs::rename(path(dir, n), path(dir, n + 1));
    }
}

fn open(dir: &Path) -> Option<File> {
    OpenOptions::new().create(true).append(true).open(path(dir, 0)).ok()
}

/// Entfernt Geheimnisse aus einer Logzeile.
pub fn scrub(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    // Private Schlüssel als Block
    while let Some(i) = rest.find("-----BEGIN") {
        out.push_str(&rest[..i]);
        out.push_str("[Schlüssel entfernt]");
        match rest[i..].find("PRIVATE KEY-----").and_then(|a| rest[i + a + 16..].find("-----").map(|b| i + a + 16 + b + 5)) {
            Some(end) => rest = &rest[end..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    // Werte nach typischen Feldnamen
    let lower = out.to_lowercase();
    for word in ["password", "passwort", "passphrase", "secret", "token"] {
        if let Some(i) = lower.find(word) {
            let after = &lower[i + word.len()..];
            if after.starts_with('=') || after.starts_with(':') || after.starts_with("\":") {
                return format!("{}{word}=[entfernt]", &out[..i]);
            }
        }
    }
    out
}

impl Log for Logger {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= LevelFilter::Info && (m.target().starts_with("munz_ssh") || m.level() <= log::Level::Warn)
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let line = format!(
            "{} {:<5} {}: {}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            r.level(),
            r.target(),
            scrub(&r.args().to_string())
        );
        let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let too_big = fs::metadata(path(&self.dir, 0)).map(|m| m.len() + line.len() as u64 > MAX_BYTES).unwrap_or(false);
        if too_big {
            *guard = None;
            rotate(&self.dir);
        }
        if guard.is_none() {
            *guard = open(&self.dir);
        }
        if let Some(f) = guard.as_mut() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Some(f) = self.file.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = f.flush();
        }
    }
}

/// Startet das Protokoll. Fehler (z. B. kein Schreibrecht) bleiben still, die App läuft ohne Log weiter.
pub fn init(data_dir: &Path) {
    let dir = data_dir.join(LOG_DIR);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let logger = Logger { file: Mutex::new(open(&dir)), dir };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
}

pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join(LOG_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_removes_secrets() {
        assert_eq!(scrub("verbunden mit Server 3"), "verbunden mit Server 3");
        assert!(!scrub("x -----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY----- y").contains("abc"));
        assert_eq!(scrub("fehler password=hunter2"), "fehler password=[entfernt]");
        assert_eq!(scrub("{\"passphrase\":\"x\"}"), "{\"passphrase=[entfernt]");
    }

    #[test]
    fn rotation_keeps_five_files() {
        let dir = std::env::temp_dir().join(format!("munz-log-rot-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for n in 0..8 {
            fs::write(path(&dir, 0), format!("{n}")).unwrap();
            rotate(&dir);
        }
        let count = fs::read_dir(&dir).unwrap().count();
        assert_eq!(count, MAX_FILES - 1 + 0);
        assert_eq!(fs::read_to_string(path(&dir, 1)).unwrap(), "7");
        let _ = fs::remove_dir_all(&dir);
    }
}

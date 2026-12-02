// SPDX-License-Identifier: GPL-3.0-only
//! Lokale Dateioperationen für die linke SFTP-Spalte.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
pub struct LocalEntry {
    pub name: String,
    /// "dir" | "file" | "link"
    pub kind: &'static str,
    pub size: u64,
    pub mtime: Option<i64>,
    pub hidden: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct LocalListing {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<LocalEntry>,
}

fn is_hidden(name: &str, _meta: &std::fs::Metadata) -> bool {
    if name.starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM
        if _meta.file_attributes() & 0x6 != 0 {
            return true;
        }
    }
    false
}

pub fn list(path: &str) -> Result<LocalListing, String> {
    let p = if path.is_empty() { home() } else { PathBuf::from(path) };
    let canon = dunce_canonical(&p)?;
    let rd = std::fs::read_dir(&canon).map_err(|e| format!("{}: {e}", canon.display()))?;
    let mut entries = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(lmeta) = e.metadata() else { continue };
        let ft = lmeta.file_type();
        // Bei Links das Ziel ansehen
        let meta = if ft.is_symlink() { std::fs::metadata(e.path()).unwrap_or(lmeta.clone()) } else { lmeta.clone() };
        let kind = if meta.is_dir() { "dir" } else if ft.is_symlink() && !meta.is_file() { "link" } else { "file" };
        entries.push(LocalEntry {
            hidden: is_hidden(&name, &lmeta),
            name,
            kind,
            size: if meta.is_dir() { 0 } else { meta.len() },
            mtime: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64),
        });
    }
    Ok(LocalListing {
        parent: canon.parent().map(|x| x.to_string_lossy().to_string()),
        path: canon.to_string_lossy().to_string(),
        entries,
    })
}

/// Kanonischer Pfad ohne das "\\?\"-Präfix von Windows.
fn dunce_canonical(p: &Path) -> Result<PathBuf, String> {
    let c = std::fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let s = c.to_string_lossy().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return Ok(PathBuf::from(format!(r"\\{rest}")));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return Ok(PathBuf::from(rest));
    }
    Ok(c)
}

pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn drives() -> Vec<String> {
    #[cfg(windows)]
    {
        (b'A'..=b'Z')
            .map(|c| format!("{}:\\", c as char))
            .filter(|d| Path::new(d).exists())
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec!["/".into()]
    }
}

pub fn mkdir(path: &str) -> Result<(), String> {
    std::fs::create_dir(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => crate::i18n::tr("rust.localfs.ein_ordner_oder_eine_datei"),
        _ => e.to_string(),
    })
}

pub fn touch(path: &str) -> Result<(), String> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| ())
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => crate::i18n::tr("rust.localfs.eine_datei_mit_diesem_namen"),
            _ => e.to_string(),
        })
}

pub fn rename(from: &str, to: &str) -> Result<(), String> {
    if Path::new(to).exists() && !from.eq_ignore_ascii_case(to) {
        return Err(crate::i18n::tr("rust.localfs.am_ziel_existiert_schon_eine"));
    }
    std::fs::rename(from, to).map_err(|e| e.to_string())
}

/// In den Papierkorb verschieben.
pub fn delete(paths: &[String]) -> Result<(), String> {
    trash::delete_all(paths).map_err(|e| crate::i18n::trf("rust.localfs.papierkorb", &[("err", e.to_string())]))
}

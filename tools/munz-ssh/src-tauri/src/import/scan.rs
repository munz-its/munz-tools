// SPDX-License-Identifier: GPL-3.0-only
//! Nur Windows: sucht auf dem Rechner nach Daten bekannter SSH-Programme und baut daraus Rohquellen.
//!
//! Registry und Dateien werden defensiv gelesen. Fehlt ein Programm oder ein Pfad, wird die Quelle
//! einfach ausgelassen. Diese Datei wird nur unter Windows kompiliert und lässt sich in der
//! Linux-Umgebung nicht testen.

use std::path::{Path, PathBuf};

use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use super::{RegDump, RegValue, RawSource};

/// Alle gefundenen Quellen zusammentragen.
pub fn detect() -> Vec<RawSource> {
    let mut out = Vec::new();
    if let Some(s) = openssh() {
        out.push(s);
    }
    if let Some(s) = putty() {
        out.push(s);
    }
    out.extend(winscp());
    if let Some(s) = filezilla() {
        out.push(s);
    }
    out
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}
fn appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

fn read(path: &Path) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    // UTF-8 bevorzugt, sonst Latin-1 als Rückfall (Registry-Exporte sind UTF-16, kommen hier nicht vor)
    Some(match String::from_utf8(data.clone()) {
        Ok(s) => s,
        Err(_) => data.iter().map(|&b| b as char).collect(),
    })
}

// --- OpenSSH ---------------------------------------------------------------

fn openssh() -> Option<RawSource> {
    let ssh = home()?.join(".ssh");
    if !ssh.exists() {
        return None;
    }
    let config = read(&ssh.join("config")).unwrap_or_default();
    let known_hosts = read(&ssh.join("known_hosts")).unwrap_or_default();
    let mut keys = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&ssh) {
        for e in entries.flatten() {
            let path = e.path();
            if !path.is_file() {
                continue;
            }
            let name = path.file_name()?.to_string_lossy().to_string();
            if name.ends_with(".pub") || name == "config" || name == "known_hosts" || name == "authorized_keys" {
                continue;
            }
            if let Some(text) = read(&path) {
                if super::openssh::looks_like_private_key(&text) {
                    keys.push((name, text));
                }
            }
        }
    }
    if config.is_empty() && known_hosts.is_empty() && keys.is_empty() {
        return None;
    }
    Some(RawSource::OpenSsh {
        config,
        keys,
        known_hosts,
    })
}

// --- PuTTY / KiTTY ---------------------------------------------------------

fn putty() -> Option<RawSource> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    // PuTTY und KiTTY teilen sich das gleiche Format; KiTTY liegt unter 9bis.com\KiTTY.
    let mut dump = RegDump::default();
    read_tree(&hkcu, r"Software\SimonTatham\PuTTY", "SimonTatham/PuTTY", &mut dump);
    read_tree(&hkcu, r"Software\9bis.com\KiTTY", "SimonTatham/PuTTY", &mut dump);
    if dump.keys.is_empty() {
        return None;
    }
    Some(RawSource::PuttyReg(super::putty::rebase(&dump)))
}

// --- WinSCP ----------------------------------------------------------------

fn winscp() -> Vec<RawSource> {
    let mut out = Vec::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut dump = RegDump::default();
    read_tree(&hkcu, r"Software\Martin Prikryl\WinSCP 2", "Martin Prikryl/WinSCP 2", &mut dump);
    if !dump.keys.is_empty() {
        out.push(RawSource::WinscpReg(super::winscp::rebase(&dump)));
    }
    // WinSCP.ini neben der portablen exe oder in %APPDATA%
    for cand in [appdata().map(|p| p.join("WinSCP.ini"))].into_iter().flatten() {
        if let Some(text) = read(&cand) {
            if text.contains("[Sessions") {
                out.push(RawSource::WinscpIni(text));
            }
        }
    }
    out
}

// --- FileZilla -------------------------------------------------------------

fn filezilla() -> Option<RawSource> {
    let path = appdata()?.join("FileZilla").join("sitemanager.xml");
    let text = read(&path)?;
    if !text.contains("<FileZilla3") {
        return None;
    }
    Some(RawSource::FileZilla(text))
}

// --- Registry in RegDump lesen --------------------------------------------

/// Liest den Teilbaum unter `base_path` rekursiv in `dump`. Die Schlüssel werden als
/// "{prefix}/{relativer Pfad}" abgelegt, passend zu den rebase-Funktionen der Parser.
fn read_tree(root: &RegKey, base_path: &str, prefix: &str, dump: &mut RegDump) {
    let Ok(base) = root.open_subkey(base_path) else {
        return;
    };
    read_key(&base, prefix, dump, 0);
}

fn read_key(key: &RegKey, path: &str, dump: &mut RegDump, depth: u32) {
    if depth > 8 {
        return; // Schutz vor zu tiefen Bäumen
    }
    let mut values = std::collections::BTreeMap::new();
    for item in key.enum_values().flatten() {
        let (name, val) = item;
        let v = match val.vtype {
            winreg::enums::RegType::REG_DWORD => {
                let b = &val.bytes;
                if b.len() < 4 {
                    continue;
                }
                RegValue::Dword(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            }
            winreg::enums::RegType::REG_SZ | winreg::enums::RegType::REG_EXPAND_SZ => RegValue::Str(val.to_string()),
            winreg::enums::RegType::REG_BINARY => RegValue::Bin(val.bytes.clone()),
            _ => continue,
        };
        values.insert(name, v);
    }
    dump.keys.insert(path.to_string(), values);
    let sub: Vec<String> = key.enum_keys().flatten().collect();
    for name in sub {
        if let Ok(child) = key.open_subkey(&name) {
            read_key(&child, &format!("{path}/{name}"), dump, depth + 1);
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! Updates und Übergang von 1.0.0 auf den Installer.
//!
//! Die Update-Prüfung selbst macht tauri-plugin-updater (Endpunkt und öffentlicher Schlüssel in
//! tauri.conf.json, Ablauf in src/update/update.ts). Hier liegt nur, was der Rust-Kern beim Start
//! erledigt:
//!
//! 1.0.0 war eine einzelne exe und hat selbst `Munz SSH.lnk` im Startmenü angelegt, die auf den
//! Ort der exe zeigte (z. B. Downloads). Seit 1.1.0 legt der Installer einen Eintrag mit demselben
//! Namen an. Beim ersten Start von 1.1.0 wird der alte Eintrag nur gelöscht, wenn sein Ziel
//! sicher außerhalb des Installationsordners liegt. Im Zweifel bleibt er.

use std::fs;
use std::path::{Path, PathBuf};

/// Merkt sich, dass die Prüfung gelaufen ist
const MARKER: &str = "legacy-startmenu.done";
const LINK_NAME: &str = "Munz SSH.lnk";

/// Beim Start aufrufen. Läuft nur in der fertigen Windows-App und nur einmal.
pub fn cleanup_legacy_startmenu(data_dir: &Path) {
    // Markierung aus 1.0.0
    let _ = fs::remove_file(data_dir.join("startmenu.txt"));
    if !cfg!(all(windows, not(debug_assertions))) {
        return;
    }
    let marker = data_dir.join(MARKER);
    if marker.exists() {
        return;
    }
    let (Ok(exe), Some(appdata)) = (std::env::current_exe(), std::env::var_os("APPDATA")) else {
        return;
    };
    let Some(install_dir) = exe.parent() else { return };
    let link = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs").join(LINK_NAME);
    match decide(&link, install_dir) {
        Decision::Remove => match fs::remove_file(&link) {
            Ok(()) => log::info!("Alten Startmenü-Eintrag aus 1.0.0 entfernt"),
            Err(e) => log::warn!("Alter Startmenü-Eintrag ließ sich nicht entfernen: {e}"),
        },
        Decision::Keep => {}
    }
    let _ = fs::write(marker, "1");
}

#[derive(Debug, PartialEq)]
enum Decision {
    Remove,
    Keep,
}

fn decide(link: &Path, install_dir: &Path) -> Decision {
    let Ok(raw) = fs::read(link) else { return Decision::Keep };
    match lnk_target(&raw) {
        Some(target) if !is_inside(&target, install_dir) => Decision::Remove,
        _ => Decision::Keep,
    }
}

/// Liegt `target` im Ordner `dir`? Windows-Pfade, ohne Groß- und Kleinschreibung.
fn is_inside(target: &str, dir: &Path) -> bool {
    let norm = |s: &str| {
        let s = s.strip_prefix(r"\\?\").unwrap_or(s);
        s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
    };
    let t = norm(target);
    let d = norm(&dir.to_string_lossy());
    t == d || t.starts_with(&format!("{d}\\"))
}

/// Ziel einer Verknüpfung (.lnk, Format MS-SHLLINK) lesen. Nur sichere Fälle: Unicode-Pfad aus
/// LinkInfo, sonst ein reiner ASCII-Pfad, sonst der Arbeitsordner aus StringData. Alles andere
/// ergibt None, dann bleibt der Eintrag stehen.
fn lnk_target(b: &[u8]) -> Option<String> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    if u32_at(0)? != 0x4C {
        return None;
    }
    let flags = u32_at(0x14)?;
    let unicode = flags & 0x80 != 0;
    let mut pos = 0x4C;
    if flags & 0x01 != 0 {
        pos += 2 + u16_at(pos)?;
    }
    let mut from_info = None;
    if flags & 0x02 != 0 {
        let start = pos;
        let size = u32_at(start)?;
        let header = u32_at(start + 4)?;
        let info_flags = u32_at(start + 8)?;
        if info_flags & 0x01 != 0 {
            let suffix_off = u32_at(start + 24)?;
            if header >= 0x24 {
                let base_u = u32_at(start + 28)?;
                let suffix_u = u32_at(start + 32)?;
                let base = wide_z(b, start + base_u)?;
                let suffix = if suffix_u > 0 { wide_z(b, start + suffix_u).unwrap_or_default() } else { String::new() };
                from_info = Some(join(&base, &suffix));
            } else {
                // ANSI-Pfad nur, wenn er reines ASCII ist. Sonst unten den Arbeitsordner nehmen.
                let base_off = u32_at(start + 16)?;
                if let (Some(base), Some(suffix)) = (ascii_z(b, start + base_off), ascii_z(b, start + suffix_off)) {
                    from_info = Some(join(&base, &suffix));
                }
            }
        }
        pos = start + size;
    }
    if from_info.is_some() {
        return from_info;
    }
    // StringData: NAME, RELATIVE_PATH, WORKING_DIR (jeweils nur, wenn das Flag gesetzt ist)
    for (bit, is_workdir) in [(0x04, false), (0x08, false), (0x10, true)] {
        if flags & bit == 0 {
            continue;
        }
        let count = u16_at(pos)?;
        pos += 2;
        let len = if unicode { count * 2 } else { count };
        let raw = b.get(pos..pos + len)?;
        if is_workdir {
            let dir = if unicode {
                String::from_utf16(&raw.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).ok()?
            } else if raw.is_ascii() {
                String::from_utf8(raw.to_vec()).ok()?
            } else {
                return None;
            };
            // 1.0.0 hat den Ordner der exe als Arbeitsordner gesetzt
            return Some(join(&dir, "munz-ssh.exe"));
        }
        pos += len;
    }
    None
}

fn join(base: &str, suffix: &str) -> String {
    if suffix.is_empty() {
        base.to_string()
    } else if base.ends_with('\\') {
        format!("{base}{suffix}")
    } else {
        format!("{base}\\{suffix}")
    }
}

/// Nullterminierte UTF-16-Zeichenkette
fn wide_z(b: &[u8], at: usize) -> Option<String> {
    let mut v = Vec::new();
    let mut i = at;
    loop {
        let c = u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]);
        if c == 0 {
            break;
        }
        v.push(c);
        i += 2;
    }
    String::from_utf16(&v).ok()
}

/// Nullterminierte Zeichenkette in der ANSI-Codepage. Nur reines ASCII wird angenommen, sonst
/// ist der Pfad nicht sicher lesbar.
fn ascii_z(b: &[u8], at: usize) -> Option<String> {
    let end = at + b.get(at..)?.iter().position(|&c| c == 0)?;
    let raw = &b[at..end];
    raw.is_ascii().then(|| String::from_utf8_lossy(raw).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect()
    }

    /// Verknüpfung wie von IShellLink: LinkInfo mit Unicode-Pfad und Arbeitsordner
    fn lnk_unicode(target: &str, workdir: &str) -> Vec<u8> {
        let mut b = vec![0u8; 0x4C];
        b[0..4].copy_from_slice(&0x4Cu32.to_le_bytes());
        b[0x14..0x18].copy_from_slice(&(0x02u32 | 0x10 | 0x80).to_le_bytes());
        // LinkInfo
        let header = 0x24u32;
        let base_ascii = b"?\0";
        let base_u = wide(target);
        let base_off = header;
        let suffix_off = base_off + base_ascii.len() as u32;
        let base_u_off = suffix_off + 1;
        let suffix_u_off = base_u_off + base_u.len() as u32;
        let size = suffix_u_off + 2;
        let mut info = Vec::new();
        for v in [size, header, 1, 0, base_off, 0, suffix_off, base_u_off, suffix_u_off] {
            info.extend_from_slice(&v.to_le_bytes());
        }
        info.extend_from_slice(base_ascii);
        info.push(0);
        info.extend_from_slice(&base_u);
        info.extend_from_slice(&[0, 0]);
        b.extend(info);
        let w: Vec<u16> = workdir.encode_utf16().collect();
        b.extend_from_slice(&(w.len() as u16).to_le_bytes());
        b.extend(w.iter().flat_map(|c| c.to_le_bytes()));
        b
    }

    #[test]
    fn reads_unicode_target() {
        let b = lnk_unicode(r"C:\Users\Jürgen\Downloads\munz-ssh.exe", r"C:\Users\Jürgen\Downloads");
        assert_eq!(lnk_target(&b).as_deref(), Some(r"C:\Users\Jürgen\Downloads\munz-ssh.exe"));
    }

    #[test]
    fn keeps_installer_link_and_removes_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(LINK_NAME);
        let install = Path::new(r"C:\Users\Jürgen\AppData\Local\Munz SSH");
        fs::write(&link, lnk_unicode(r"C:\Users\Jürgen\AppData\Local\Munz SSH\munz-ssh.exe", "")).unwrap();
        assert_eq!(decide(&link, install), Decision::Keep);
        fs::write(&link, lnk_unicode(r"C:\Users\Jürgen\Downloads\munz-ssh.exe", "")).unwrap();
        assert_eq!(decide(&link, install), Decision::Remove);
        // Groß- und Kleinschreibung zählt unter Windows nicht
        fs::write(&link, lnk_unicode(r"c:\users\jürgen\appdata\local\munz ssh\MUNZ-SSH.EXE", "")).unwrap();
        assert_eq!(decide(&link, install), Decision::Keep);
    }

    #[test]
    fn unknown_or_broken_links_stay() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(LINK_NAME);
        let install = Path::new(r"C:\Programme\Munz SSH");
        assert_eq!(decide(&link, install), Decision::Keep); // fehlt
        fs::write(&link, b"kaputt").unwrap();
        assert_eq!(decide(&link, install), Decision::Keep);
        let mut b = lnk_unicode(r"C:\x\munz-ssh.exe", "");
        b.truncate(0x60);
        fs::write(&link, b).unwrap();
        assert_eq!(decide(&link, install), Decision::Keep);
    }

    #[test]
    fn similar_folder_name_is_outside() {
        assert!(!is_inside(r"C:\Apps\Munz SSH alt\munz-ssh.exe", Path::new(r"C:\Apps\Munz SSH")));
        assert!(is_inside(r"\\?\C:\Apps\Munz SSH\munz-ssh.exe", Path::new(r"C:\Apps\Munz SSH\")));
    }
}

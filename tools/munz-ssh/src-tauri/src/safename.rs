// SPDX-License-Identifier: GPL-3.0-only
//! Dateinamen vom Server prüfen, bevor sie auf diesem PC zu Pfaden werden.
//!
//! Befund H1 im Sicherheitscheck 1.0.0: Ein bösartiger Server kann Namen wie
//! `..\..\AppData\Roaming\...\Startup\x.bat` liefern. Unter Linux ist `\` ein normales
//! Zeichen, Windows liest es als Ordnertrenner. Ohne Prüfung landet die Datei beim
//! Herunterladen, beim Sync oder beim Bearbeiten außerhalb des Zielordners
//! (vgl. CVE-2026-72903 bei Tabby, CVE-2016-5725 bei JSch).

use std::path::{Component, Path, PathBuf};

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Name lesbar machen für Meldungen (Steuerzeichen sichtbar).
pub fn shown(name: &str) -> String {
    name.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

/// Ist der Name als einzelner Datei- oder Ordnername auf Windows erlaubt und harmlos?
pub fn check(name: &str) -> Result<(), String> {
    let bad = |why: &str| Err(crate::i18n::trf("rust.safename.unzulaessiger_dateiname_vom_server", &[("v1", shown(name).to_string()), ("why", why.to_string())]));
    if name.is_empty() || name == "." || name == ".." {
        return bad(&crate::i18n::tr("rust.safename.verweis_auf_ordner"));
    }
    if let Some(c) = name.chars().find(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        let why = match c {
            '\\' | '/' => crate::i18n::tr("rust.safename.enthaelt_einen_pfadtrenner"),
            ':' => crate::i18n::tr("rust.safename.enthaelt_einen_doppelpunkt"),
            c if c.is_control() => crate::i18n::tr("rust.safename.enthaelt_steuerzeichen"),
            c => crate::i18n::trf("rust.safename.enthaelt_das_zeichen", &[("c", c.to_string())]),
        };
        return bad(&why);
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return bad("endet mit Punkt oder Leerzeichen");
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        return bad("reservierter Windows-Name");
    }
    Ok(())
}

/// Ordner und geprüften Namen verbinden. Das Ergebnis liegt garantiert direkt im Ordner.
pub fn join(dir: &Path, name: &str) -> Result<PathBuf, String> {
    check(name)?;
    let p = dir.join(name);
    if p.parent() != Some(dir) || !matches!(p.components().next_back(), Some(Component::Normal(_))) {
        return Err(crate::i18n::trf("rust.safename.unzulaessiger_dateiname_vom_server_2", &[("v1", shown(name).to_string())]));
    }
    Ok(p)
}

/// Ist der Pfad eine Verknüpfung (Symlink, unter Windows auch Junction)? Fehlt er, nein.
pub fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// Wie [`join`], lehnt aber ab, wenn das Ergebnis schon als Verknüpfung existiert.
/// Befund F-01: Sonst könnte ein Download oder Sync durch einen Symlink oder Junction-Ordner
/// im Zielordner außerhalb davon schreiben. Der Sync folgt Verknüpfungen auch beim Einlesen nicht.
pub fn join_nolink(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = join(dir, name)?;
    if is_link(&p) {
        return Err(crate::i18n::trf("rust.safename.verknuepfung", &[("v1", p.display().to_string())]));
    }
    Ok(p)
}

/// Relativen Pfad mit `/` (z. B. aus dem Sync) unter einen Ordner hängen, jedes Stück geprüft.
/// Kein Stück darf eine Verknüpfung sein (F-01).
pub fn join_rel(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let mut p = root.to_path_buf();
    for part in rel.split('/') {
        p = join_nolink(&p, part)?;
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn good_names_pass() {
        for n in ["build.zip", ".env", "docker-compose.yml", "Bericht 2026.pdf", "ä ö ü ß.txt", "a..b", "con1.txt", "nul-file"] {
            assert!(check(n).is_ok(), "{n}");
        }
    }

    #[test]
    fn traversal_and_windows_tricks_fail() {
        for n in [
            "..",
            ".",
            "",
            r"..\..\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\x.bat",
            r"..\x",
            r"C:\Windows\System32\evil.dll",
            "C:evil",
            "a/b",
            "datei\u{0007}",
            "CON",
            "con.txt",
            "LPT1.log",
            "name.",
            "name ",
            "a*b",
            "frage?",
            "x|y",
        ] {
            assert!(check(n).is_err(), "{n:?}");
        }
    }

    #[test]
    fn join_stays_inside() {
        let d = Path::new("/tmp/ziel");
        assert_eq!(join(d, "a.txt").unwrap(), PathBuf::from("/tmp/ziel/a.txt"));
        assert!(join(d, r"..\a.txt").is_err());
        assert!(join_rel(d, "src/main.rs").is_ok());
        assert!(join_rel(d, "src/../../x").is_err());
        assert!(join_rel(d, r"src/..\x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_refused() {
        let dir = std::env::temp_dir().join(format!("munz-safename-{}", std::process::id()));
        let outside = dir.join("draussen");
        let root = dir.join("ziel");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        assert!(join_rel(&root, "link/x.txt").is_err());
        assert!(join_rel(&root, "link").is_err());
        assert!(join_nolink(&root, "link").is_err());
        assert!(join_rel(&root, "normal/x.txt").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

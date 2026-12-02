// SPDX-License-Identifier: GPL-3.0-only
//! Umzug der Daten nach der Umbenennung von mits-ssh in Munz SSH.
//!
//! Bis 0.6.1 lagen Tresor, Einstellungen und Sync-Stände in `%APPDATA%\de.munzits.sshtool`.
//! Seit 0.6.2 heißt die App-Kennung `de.munzits.munzssh`. Beim ersten Start zieht die App
//! den alten Ordner um. Ein vorhandener Tresor am neuen Ort wird nie überschrieben.

use std::fs;
use std::path::Path;

pub const OLD_ID: &str = "de.munzits.sshtool";

/// `new_dir` ist der Datenordner der neuen Kennung.
pub fn from_old_id(new_dir: &Path) {
    let Some(parent) = new_dir.parent() else { return };
    let old = parent.join(OLD_ID);
    if let Err(e) = migrate(&old, new_dir) {
        log::warn!("Umzug der Daten aus dem alten Ordner fehlgeschlagen: {e}");
    }
}

fn migrate(old: &Path, new_dir: &Path) -> std::io::Result<()> {
    if !old.is_dir() || old == new_dir || new_dir.join("vault.json").exists() {
        return Ok(());
    }
    // Normalfall: neuer Ordner fehlt, alter wird einfach umbenannt
    if !new_dir.exists() && fs::rename(old, new_dir).is_ok() {
        return Ok(());
    }
    // Sonst Inhalt einzeln übernehmen, Vorhandenes am neuen Ort bleibt
    copy_missing(old, new_dir)?;
    // Alten Ordner erst löschen, wenn alles angekommen ist
    if new_dir.join("vault.json").exists() || !old.join("vault.json").exists() {
        let _ = fs::remove_dir_all(old);
    }
    Ok(())
}

fn copy_missing(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_missing(&e.path(), &target)?;
        } else if !target.exists() {
            fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("munz-migrate-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn moves_old_folder() {
        let base = tmp();
        let old = base.join(OLD_ID);
        fs::create_dir_all(old.join("sync")).unwrap();
        fs::write(old.join("vault.json"), "alt").unwrap();
        fs::write(old.join("sync/a.json"), "s").unwrap();
        let new = base.join("de.munzits.munzssh");
        from_old_id(&new);
        assert_eq!(fs::read_to_string(new.join("vault.json")).unwrap(), "alt");
        assert_eq!(fs::read_to_string(new.join("sync/a.json")).unwrap(), "s");
        assert!(!old.exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn merges_into_existing_empty_folder() {
        let base = tmp();
        let old = base.join(OLD_ID);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("vault.json"), "alt").unwrap();
        fs::write(old.join("settings.json"), "alt").unwrap();
        let new = base.join("de.munzits.munzssh");
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join("settings.json"), "neu").unwrap();
        from_old_id(&new);
        assert_eq!(fs::read_to_string(new.join("vault.json")).unwrap(), "alt");
        assert_eq!(fs::read_to_string(new.join("settings.json")).unwrap(), "neu");
        assert!(!old.exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn never_overwrites_new_vault() {
        let base = tmp();
        let old = base.join(OLD_ID);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("vault.json"), "alt").unwrap();
        let new = base.join("de.munzits.munzssh");
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join("vault.json"), "neu").unwrap();
        from_old_id(&new);
        assert_eq!(fs::read_to_string(new.join("vault.json")).unwrap(), "neu");
        assert!(old.join("vault.json").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn nothing_to_do_without_old_folder() {
        let base = tmp();
        let new = base.join("de.munzits.munzssh");
        from_old_id(&new);
        assert!(!new.exists());
        fs::remove_dir_all(base).unwrap();
    }
}

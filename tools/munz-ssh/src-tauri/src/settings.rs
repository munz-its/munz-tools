// SPDX-License-Identifier: GPL-3.0-only
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::AppResult;

pub const SETTINGS_FILE: &str = "settings.json";
/// Sicherung der letzten gültigen Fassung
pub const SETTINGS_BAK: &str = "settings.bak.json";

/// Einstellungen ohne Geheimnisse. Liegen unverschlüsselt neben dem Tresor.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Minuten ohne Nutzung bis zur automatischen Sperre, 0 = nie.
    pub lock_minutes: u32,
    pub theme: String,
    pub terminal_font_size: u16,
    pub terminal_scrollback: u32,
    pub cursor_style: String,
    pub cursor_blink: bool,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub confirm_close_tab: bool,
    /// Übertragungen automatisch regeln: Verbindungen nach Tempo (bis 16), Teilung nach Verbindungen
    pub transfer_auto: bool,
    /// Gleichzeitige Verbindungen für Übertragungen im manuellen Modus (1 bis 16)
    pub transfer_connections: u32,
    /// Dateien ab dieser Größe (MB) werden aufgeteilt
    pub transfer_split_mb: u32,
    /// Größe eines Stücks (MB)
    pub transfer_chunk_mb: u32,
    pub sftp_show_hidden: bool,
    /// Zuletzt genutzter lokaler Ordner
    pub local_last_dir: String,
    /// Eigener Pfad zu VS Code (leer = automatisch suchen)
    pub vscode_path: String,
    /// Ordner für Mitschnitte (leer = Dokumente\Munz SSH\Logs)
    pub log_dir: String,
    /// Sekunden zwischen zwei Abfragen der Status-Übersicht
    pub status_interval: u32,
    /// Sprache: "auto" (Systemsprache), "de" oder "en"
    pub language: String,
    /// Eigene Tastenkürzel (Id → Kombination). Fehlt ein Eintrag, gilt der Standard, "" = aus
    pub shortcuts: BTreeMap<String, String>,
    /// Beim Start und alle 6 Stunden nach Updates suchen
    pub update_check: bool,
    /// Vor dem Schließen fragen, wenn noch etwas läuft
    pub confirm_quit: bool,
    /// Bewegung: "system" folgt Windows, sonst "on" oder "off"
    pub motion: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lock_minutes: 15,
            theme: "basalt".into(),
            terminal_font_size: 14,
            terminal_scrollback: 10_000,
            cursor_style: "block".into(),
            cursor_blink: true,
            copy_on_select: false,
            right_click_paste: true,
            confirm_close_tab: true,
            transfer_auto: true,
            transfer_connections: 8,
            transfer_split_mb: 64,
            transfer_chunk_mb: 16,
            sftp_show_hidden: true,
            local_last_dir: String::new(),
            vscode_path: String::new(),
            log_dir: String::new(),
            status_interval: 5,
            language: "auto".into(),
            shortcuts: BTreeMap::new(),
            update_check: true,
            confirm_quit: true,
            motion: "system".into(),
        }
    }
}

impl Settings {
    /// Lädt settings.json. Ist sie kaputt oder fehlt sie, gilt die Sicherung, sonst der Standard.
    pub fn load(dir: &Path) -> Self {
        let read = |name: &str| {
            fs::read(dir.join(name))
                .ok()
                .and_then(|raw| serde_json::from_slice::<Settings>(&raw).ok())
        };
        read(SETTINGS_FILE).or_else(|| read(SETTINGS_BAK)).unwrap_or_default().sanitized()
    }

    /// Atomar speichern: erst in eine Temp-Datei, die bisherige Fassung wird zur Sicherung,
    /// dann umbenennen.
    pub fn save(&self, dir: &Path) -> AppResult<()> {
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{SETTINGS_FILE}.tmp"));
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        let cur = dir.join(SETTINGS_FILE);
        if cur.exists() {
            let _ = fs::copy(&cur, dir.join(SETTINGS_BAK));
        }
        fs::rename(tmp, cur)?;
        Ok(())
    }

    pub fn sanitized(mut self) -> Self {
        // 0 = nie, sonst 1 Minute bis 24 Stunden
        if self.lock_minutes != 0 {
            self.lock_minutes = self.lock_minutes.clamp(1, 1440);
        }
        self.terminal_font_size = self.terminal_font_size.clamp(9, 32);
        self.terminal_scrollback = self.terminal_scrollback.clamp(1_000, 200_000);
        self.transfer_connections = self.transfer_connections.clamp(1, crate::transfer::MAX_CONNS as u32);
        self.status_interval = self.status_interval.clamp(2, 300);
        self.transfer_split_mb = self.transfer_split_mb.clamp(8, 8192);
        self.transfer_chunk_mb = self.transfer_chunk_mb.clamp(4, 1024).min(self.transfer_split_mb);
        // Verfügbare Designs. Alles andere wird zu Basalt.
        if !crate::effects::DESIGNS.contains(&self.theme.as_str()) {
            self.theme = "basalt".into();
        }
        if !["block", "bar", "underline"].contains(&self.cursor_style.as_str()) {
            self.cursor_style = "block".into();
        }
        if !["auto", "de", "en"].contains(&self.language.as_str()) {
            self.language = "auto".into();
        }
        if !["system", "on", "off"].contains(&self.motion.as_str()) {
            self.motion = "system".into();
        }
        // Kürzel: nur kurze, druckbare Kombinationen
        self.shortcuts.retain(|k, v| k.len() <= 40 && v.len() <= 40 && !v.chars().any(char::is_control));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_keeps_backup_and_load_falls_back() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut s = Settings::default();
        s.save(dir).unwrap();
        s.lock_minutes = 30;
        s.save(dir).unwrap();
        assert!(dir.join(SETTINGS_BAK).exists());
        fs::write(dir.join(SETTINGS_FILE), b"{kaputt").unwrap();
        // Sicherung hat den Stand vor dem letzten Speichern
        assert_eq!(Settings::load(dir).lock_minutes, 15);
        assert_eq!(Settings::load(dir).language, "auto");
    }
}

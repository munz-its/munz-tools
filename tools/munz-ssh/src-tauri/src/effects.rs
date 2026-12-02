// SPDX-License-Identifier: GPL-3.0-only
//! Fenstereffekte für die Designs Liquid Glass (Acryl) und Windows 11 nativ (Mica).
//! Nur unter Windows 11. Unter Windows 10 und Linux bleibt das Fenster deckend.

use tauri::window::{Color, Effect, EffectsBuilder};
use tauri::WebviewWindow;

/// Alle gültigen Designs. Muss zu `src/theme.ts` passen.
pub const DESIGNS: [&str; 7] = ["basalt", "werkbank", "leitstand", "konsole", "glass", "win11", "hell"];

/// Setzt den Effekt für das Fenster. `kind`: "mica", "acrylic" oder "none". `bg` ist die
/// deckende Farbe des Designs (#rrggbb), die ohne Effekt gilt.
/// Antwort: ob der Effekt wirklich aktiv ist (sonst zeigt die Oberfläche deckende Farben).
#[tauri::command]
pub fn window_effect(window: WebviewWindow, kind: String, bg: String) -> bool {
    let effect = match kind.as_str() {
        "mica" => Some(Effect::Mica),
        "acrylic" => Some(Effect::Acrylic),
        _ => None,
    };
    match effect {
        Some(e) if supported() => {
            // Webview durchsichtig, Fenster ohne eigene Farbe, sonst deckt es den Effekt zu
            let _ = window.set_background_color(Some(Color(0, 0, 0, 0)));
            let _ = window.as_ref().window().set_background_color(None);
            let _ = window.set_effects(EffectsBuilder::new().effect(e).build());
            true
        }
        _ => {
            let _ = window.set_effects(None);
            let _ = window.set_background_color(Some(parse_hex(&bg).unwrap_or(Color(0x17, 0x18, 0x1B, 255))));
            false
        }
    }
}

fn parse_hex(s: &str) -> Option<Color> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(Color((v >> 16) as u8, (v >> 8) as u8, v as u8, 255))
}

#[cfg(windows)]
fn supported() -> bool {
    use std::sync::OnceLock;
    static WIN11: OnceLock<bool> = OnceLock::new();
    *WIN11.get_or_init(|| windows_build().is_some_and(|b| b >= 22000))
}

#[cfg(not(windows))]
fn supported() -> bool {
    false
}

/// Build-Nummer von Windows aus der Registry, ohne Konsolenfenster.
#[cfg(windows)]
fn windows_build() -> Option<u32> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("reg")
        .args(["query", r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "/v", "CurrentBuildNumber"])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    parse_build(&String::from_utf8_lossy(&out.stdout))
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn parse_build(text: &str) -> Option<u32> {
    text.lines().find(|l| l.contains("CurrentBuildNumber"))?.split_whitespace().last()?.parse().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_reg_output() {
        let t = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\r\n    CurrentBuildNumber    REG_SZ    22631\r\n\r\n";
        assert_eq!(super::parse_build(t), Some(22631));
        assert_eq!(super::parse_build("Fehler"), None);
    }

    #[test]
    fn parses_hex() {
        let c = super::parse_hex("#17181B").unwrap();
        assert_eq!((c.0, c.1, c.2, c.3), (0x17, 0x18, 0x1B, 255));
        assert!(super::parse_hex("blau").is_none());
    }
}

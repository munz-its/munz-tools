// SPDX-License-Identifier: GPL-3.0-only
//! Texte aus dem Rust-Kern (Fehlermeldungen, Dateien, Dialoge). Nutzt dieselben Sprachdateien wie
//! die Oberfläche (`src/i18n/de.json`, `en.json`). Die Sprache folgt der Einstellung, bei
//! "Automatisch" der Systemsprache von Windows.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static DE: OnceLock<HashMap<String, String>> = OnceLock::new();
static EN: OnceLock<HashMap<String, String>> = OnceLock::new();
/// 0 = Deutsch, 1 = Englisch
static LANG: AtomicU8 = AtomicU8::new(0);

fn de() -> &'static HashMap<String, String> {
    DE.get_or_init(|| serde_json::from_str(include_str!("../../src/i18n/de.json")).unwrap_or_default())
}
fn en() -> &'static HashMap<String, String> {
    EN.get_or_init(|| serde_json::from_str(include_str!("../../src/i18n/en.json")).unwrap_or_default())
}

/// Englisch nur, wenn jeder deutsche Schlüssel übersetzt ist (wie in der Oberfläche).
pub fn english_complete() -> bool {
    let en = en();
    de().keys().all(|k| en.get(k).is_some_and(|v| !v.trim().is_empty()))
}

/// Sprache aus der Einstellung setzen: "auto", "de" oder "en".
pub fn set_language(pref: &str) {
    let english = match pref {
        "en" => english_complete(),
        "de" => false,
        _ => {
            let sys = sys_locale::get_locale().unwrap_or_default().to_lowercase();
            !sys.starts_with("de") && english_complete()
        }
    };
    LANG.store(u8::from(english), Ordering::Relaxed);
}

/// Aktuelle Sprache als Kürzel
pub fn current() -> &'static str {
    if LANG.load(Ordering::Relaxed) == 1 {
        "en"
    } else {
        "de"
    }
}

/// Text zu einem Schlüssel. Fehlt er, gilt Deutsch, sonst der Schlüssel selbst.
pub fn tr(key: &str) -> String {
    let dict = if LANG.load(Ordering::Relaxed) == 1 { en() } else { de() };
    dict.get(key).or_else(|| de().get(key)).cloned().unwrap_or_else(|| key.to_string())
}

/// Text mit Platzhaltern {name}.
pub fn trf(key: &str, vars: &[(&str, String)]) -> String {
    let mut s = tr(key);
    for (name, value) in vars {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_keys_in_both_files() {
        // Englisch darf fehlen, solange es nicht angeboten wird. Ist es vollständig, müssen
        // beide Dateien genau dieselben Schlüssel haben.
        if english_complete() {
            let mut a: Vec<_> = de().keys().collect();
            let mut b: Vec<_> = en().keys().collect();
            a.sort();
            b.sort();
            assert_eq!(a, b);
        }
    }

    #[test]
    fn placeholders() {
        assert_eq!(trf("nicht.vorhanden.{x}", &[("x", "1".into())]), "nicht.vorhanden.1");
    }
}

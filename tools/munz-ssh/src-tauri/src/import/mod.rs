// SPDX-License-Identifier: GPL-3.0-only
//! Umstiegshilfe: findet Daten anderer SSH-Programme und übernimmt Server, Keys und bekannte Host-Keys.
//!
//! Aufbau: Die Parser (openssh, putty, winscp, filezilla, …) arbeiten auf Dateiinhalten oder einem
//! Registry-Abbild (`RegDump`) und sind damit plattformunabhängig testbar. Das Suchen der Dateien und
//! das Lesen der echten Windows-Registry steht in `scan` (nur Windows). So liegt die heikle Logik
//! (Entschlüsseln, Parsen) im getesteten Kern, nicht im Windows-Teil.

mod filezilla;
mod openssh;
mod putty;
mod winscp;
pub mod session;

#[cfg(windows)]
mod scan;

use serde::{Deserialize, Serialize};

/// Ein gefundener Server, noch nicht im Tresor.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ImpServer {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    /// Klartext-Passwort, falls vorhanden und entschlüsselbar.
    #[serde(default)]
    pub password: Option<String>,
    /// Verweis auf einen Key: `source_ref` eines ImpKey oder ein Dateipfad.
    #[serde(default)]
    pub key_ref: Option<String>,
    /// Gruppe/Ordner aus dem Quellprogramm.
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub tunnels: Vec<ImpTunnel>,
    #[serde(default)]
    pub note: String,
    /// Ein Passwort ist vorhanden, aber ohne Master-Passwort nicht lesbar.
    #[serde(default)]
    pub password_locked: bool,
}

/// Port-Weiterleitung aus dem Quellprogramm.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ImpTunnel {
    pub name: String,
    /// "local" oder "socks"
    pub kind: String,
    pub local_port: u16,
    #[serde(default)]
    pub remote_host: String,
    #[serde(default)]
    pub remote_port: u16,
}

/// Ein gefundener privater Key.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ImpKey {
    pub label: String,
    /// Privater Key im OpenSSH-/PEM-Format.
    pub private_key: String,
    /// Mit Passphrase geschützt (muss beim Übernehmen abgefragt werden).
    pub encrypted: bool,
    /// Kennung, über die Server auf diesen Key zeigen (Pfad oder Name).
    pub source_ref: String,
}

/// Ein bekannter Host-Key, der ohne Nachfrage vertraut werden soll.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ImpKnownHost {
    pub host: String,
    pub port: u16,
    /// Öffentlicher Schlüssel im OpenSSH-Format, z. B. "ssh-ed25519 AAAA…".
    pub public_key: String,
}

/// Ergebnis eines Parsers.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Scan {
    pub source: String,
    #[serde(default)]
    pub servers: Vec<ImpServer>,
    #[serde(default)]
    pub keys: Vec<ImpKey>,
    #[serde(default)]
    pub known_hosts: Vec<ImpKnownHost>,
    /// Mindestens ein Passwort ist durch ein Master-Passwort geschützt.
    #[serde(default)]
    pub needs_master_password: bool,
    /// Übersprungene Einträge mit Grund, z. B. "server1: FTP wird nicht unterstützt".
    #[serde(default)]
    pub skipped: Vec<String>,
}

impl Scan {
    fn new(source: &str) -> Self {
        Scan {
            source: source.to_string(),
            ..Default::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.servers.is_empty() && self.keys.is_empty() && self.known_hosts.is_empty()
    }
}

/// Ein einfaches Abbild eines Registry-Teilbaums. Schlüssel sind Pfade unter dem Startpunkt
/// ("" = Startpunkt selbst, "Sessions/web01" = Unterschlüssel), Werte sind Name→Inhalt.
#[derive(Debug, Default, Clone)]
pub struct RegDump {
    pub keys: std::collections::BTreeMap<String, std::collections::BTreeMap<String, RegValue>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RegValue {
    Str(String),
    Dword(u32),
    /// Rohdaten (REG_BINARY)
    Bin(Vec<u8>),
}

impl RegDump {
    pub fn str(&self, key: &str, name: &str) -> Option<&str> {
        match self.keys.get(key)?.get(name)? {
            RegValue::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn dword(&self, key: &str, name: &str) -> Option<u32> {
        match self.keys.get(key)?.get(name)? {
            RegValue::Dword(n) => Some(*n),
            _ => None,
        }
    }
    /// Direkte Unterschlüssel von `parent` (nur eine Ebene tiefer), als deren letzter Pfadteil.
    pub fn children(&self, parent: &str) -> Vec<String> {
        let prefix = if parent.is_empty() { String::new() } else { format!("{parent}/") };
        let mut out = Vec::new();
        for key in self.keys.keys() {
            if let Some(rest) = key.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('/') {
                    out.push(rest.to_string());
                }
            }
        }
        out
    }
}

/// Eine Quelle, aus der importiert werden kann. Hält die Rohdaten, damit mit einem später
/// eingegebenen Master-Passwort erneut entschlüsselt werden kann.
#[derive(Clone, Debug)]
pub enum RawSource {
    OpenSsh {
        config: String,
        keys: Vec<(String, String)>,
        known_hosts: String,
    },
    PuttyReg(RegDump),
    WinscpReg(RegDump),
    WinscpIni(String),
    FileZilla(String),
}

/// Eine Rohquelle parsen. `master` entschlüsselt Master-Passwort-geschützte Einträge (nur WinSCP).
pub fn parse_source(src: &RawSource, master: Option<&str>) -> Scan {
    match src {
        RawSource::OpenSsh { config, keys, known_hosts } => {
            let key_files: Vec<openssh::KeyFile> = keys
                .iter()
                .map(|(name, contents)| openssh::KeyFile {
                    name: name.clone(),
                    contents: contents.clone(),
                })
                .collect();
            let mut scan = openssh::parse_config(config, &key_files);
            scan.known_hosts = openssh::parse_known_hosts(known_hosts);
            scan
        }
        RawSource::PuttyReg(d) => putty::from_regdump(d),
        RawSource::WinscpReg(d) => winscp::from_regdump(d, master),
        RawSource::WinscpIni(t) => winscp::from_ini_master(t, master),
        RawSource::FileZilla(t) => filezilla::parse(t).unwrap_or_else(|_| Scan::new("FileZilla")),
    }
}

/// Eine Datei am Inhalt/Namen erkennen (Knopf "Datei importieren"). Für die Registry-Formate muss
/// es eine .reg-Datei sein, da die echte Registry nur unter Windows gelesen wird.
pub fn classify_file(path: &str, contents: &str) -> Result<RawSource, String> {
    let lower = path.to_lowercase();
    if lower.ends_with(".reg") || contents.starts_with("Windows Registry Editor") {
        let dump = parse_reg_file(contents);
        if dump.keys.keys().any(|k| k.contains("SimonTatham")) {
            return Ok(RawSource::PuttyReg(putty::rebase(&dump)));
        }
        if dump.keys.keys().any(|k| k.contains("Martin Prikryl")) {
            return Ok(RawSource::WinscpReg(winscp::rebase(&dump)));
        }
        return Err(crate::i18n::tr("rust.import_mod.die_reg_datei_enthaelt_keine"));
    }
    if lower.ends_with("sitemanager.xml") || contents.contains("<FileZilla3") {
        return Ok(RawSource::FileZilla(contents.to_string()));
    }
    if lower.ends_with(".ini") || contents.contains("[Configuration\\Security]") || contents.contains("[Sessions") {
        return Ok(RawSource::WinscpIni(contents.to_string()));
    }
    if openssh::looks_like_private_key(contents) {
        let name = path.replace('\\', "/").rsplit('/').next().unwrap_or("key").to_string();
        return Ok(RawSource::OpenSsh {
            config: String::new(),
            keys: vec![(name, contents.to_string())],
            known_hosts: String::new(),
        });
    }
    if lower.ends_with("known_hosts") {
        return Ok(RawSource::OpenSsh {
            config: String::new(),
            keys: Vec::new(),
            known_hosts: contents.to_string(),
        });
    }
    if contents.contains("Host ") || contents.contains("HostName") {
        return Ok(RawSource::OpenSsh {
            config: contents.to_string(),
            keys: Vec::new(),
            known_hosts: String::new(),
        });
    }
    Err(crate::i18n::tr("rust.import_mod.dieses_dateiformat_wird_nicht_erkannt"))
}

/// Textabbild einer .reg-Datei (reg export) in ein RegDump umwandeln.
/// Erwartet UTF-16- oder UTF-8-Text; Aufrufer liefert bereits dekodierten Text.
pub fn parse_reg_file(text: &str) -> RegDump {
    let mut dump = RegDump::default();
    let mut cur: Option<String> = None;
    let mut lines = text.lines().peekable();
    while let Some(raw) = lines.next() {
        let mut line = raw.trim_end_matches(['\r', '\n']).to_string();
        // Fortsetzungszeilen (binär/Dword) enden mit Backslash
        while line.trim_end().ends_with('\\') {
            let next = lines.next().unwrap_or("");
            line = format!("{}{}", line.trim_end().trim_end_matches('\\'), next.trim_start());
        }
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            cur = Some(t[1..t.len() - 1].replace('\\', "/"));
            dump.keys.entry(cur.clone().unwrap()).or_default();
            continue;
        }
        let Some(key) = &cur else { continue };
        let Some((name, val)) = split_reg_value(t) else { continue };
        if let Some(v) = parse_reg_value(val) {
            dump.keys.entry(key.clone()).or_default().insert(name, v);
        }
    }
    dump
}

fn split_reg_value(line: &str) -> Option<(String, &str)> {
    if !line.starts_with('"') {
        return None;
    }
    // "name"=value  — den schließenden Namens-Anführer finden (einfacher Fall ohne Escapes im Namen)
    let rest = &line[1..];
    let end = rest.find("\"=")?;
    let name = rest[..end].replace("\\\\", "\\").replace("\\\"", "\"");
    Some((name, &rest[end + 2..]))
}

fn parse_reg_value(val: &str) -> Option<RegValue> {
    if let Some(s) = val.strip_prefix('"') {
        let s = s.strip_suffix('"').unwrap_or(s);
        return Some(RegValue::Str(unescape_reg(s)));
    }
    if let Some(hex) = val.strip_prefix("dword:") {
        return u32::from_str_radix(hex.trim(), 16).ok().map(RegValue::Dword);
    }
    if let Some(hex) = val.strip_prefix("hex:").or_else(|| {
        // hex(2):, hex(7): usw. — Typ ignorieren, Bytes nehmen
        val.find("):").map(|i| &val[i + 2..]).filter(|_| val.starts_with("hex("))
    }) {
        let bytes: Vec<u8> = hex
            .split(',')
            .filter_map(|b| u8::from_str_radix(b.trim(), 16).ok())
            .collect();
        return Some(RegValue::Bin(bytes));
    }
    None
}

fn unescape_reg(s: &str) -> String {
    s.replace("\\\\", "\\").replace("\\\"", "\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reg_file_parses_keys_and_values() {
        let text = concat!(
            "Windows Registry Editor Version 5.00\r\n",
            "\r\n",
            "[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\web01]\r\n",
            "\"HostName\"=\"10.0.0.5\"\r\n",
            "\"PortNumber\"=dword:00000016\r\n",
            "\"UserName\"=\"deploy\"\r\n",
        );
        let d = parse_reg_file(text);
        let key = "HKEY_CURRENT_USER/Software/SimonTatham/PuTTY/Sessions/web01";
        assert_eq!(d.str(key, "HostName"), Some("10.0.0.5"));
        assert_eq!(d.dword(key, "PortNumber"), Some(22));
        assert_eq!(d.str(key, "UserName"), Some("deploy"));
    }

    #[test]
    fn children_lists_one_level() {
        let text = concat!(
            "[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions]\r\n",
            "[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\web01]\r\n",
            "\"HostName\"=\"a\"\r\n",
            "[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\web02]\r\n",
            "\"HostName\"=\"b\"\r\n",
        );
        let d = parse_reg_file(text);
        let mut kids = d.children("HKEY_CURRENT_USER/Software/SimonTatham/PuTTY/Sessions");
        kids.sort();
        assert_eq!(kids, vec!["web01", "web02"]);
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! Post-Quanten-Schlüsseltausch: Stand pro Server und einmalige Warnung.
//!
//! Regeln (Entscheidung 10.12.2026):
//! - Handelt ein Server nur klassisch aus, warnt Munz SSH einmal. Der Nutzer bestätigt
//!   mit "Gelesen", danach bleibt es still. Die Verantwortung liegt dann beim Nutzer.
//! - Hat ein Server schon einmal PQC ausgehandelt und kommt dann klassisch, warnt
//!   Munz SSH erneut (Rückfall). Das kann ein Umbau am Server sein oder ein Angriff.
//!
//! Der Stand hängt an Adresse und Port, wie die bekannten Hosts. Gespeichert wird
//! nur der Name des Verfahrens, nie ein Schlüssel.

use serde::{Deserialize, Serialize};

use crate::ssh::{is_pqc_kex, KexInfo};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct KexHost {
    pub host: String,
    pub port: u16,
    /// Zuletzt ausgehandelter Schlüsseltausch
    pub last_kex: String,
    pub last_seen: i64,
    /// Dieser Server hat seit der letzten Bestätigung PQC ausgehandelt
    #[serde(default)]
    pub pqc_seen: bool,
    /// Zeitpunkt, an dem der Nutzer die Warnung als gelesen bestätigt hat
    #[serde(default)]
    pub warning_ack: Option<i64>,
}

impl KexHost {
    pub fn pqc(&self) -> bool {
        is_pqc_kex(&self.last_kex)
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Warning {
    /// Server kann nur klassisch, Warnung noch nicht gelesen
    Classic,
    /// Server konnte schon PQC und kommt jetzt klassisch
    Downgrade,
}

fn same(e: &KexHost, host: &str, port: u16) -> bool {
    e.host.eq_ignore_ascii_case(host) && e.port == port
}

#[cfg(test)]
pub fn find<'a>(list: &'a [KexHost], host: &str, port: u16) -> Option<&'a KexHost> {
    list.iter().find(|e| same(e, host, port))
}

/// Ergebnis eines Schlüsseltauschs eintragen. Gibt eine Warnung zurück, wenn eine fällig ist.
pub fn record(list: &mut Vec<KexHost>, host: &str, port: u16, info: &KexInfo, now: i64) -> Option<Warning> {
    let idx = match list.iter().position(|e| same(e, host, port)) {
        Some(i) => i,
        None => {
            list.push(KexHost { host: host.to_string(), port, ..Default::default() });
            list.len() - 1
        }
    };
    let e = &mut list[idx];
    e.last_kex = info.kex.clone();
    e.last_seen = now;
    if info.pqc {
        e.pqc_seen = true;
        return None;
    }
    if e.pqc_seen {
        // Bleibt gesetzt, bis der Nutzer bestätigt. So warnt jede Verbindung bis dahin.
        return Some(Warning::Downgrade);
    }
    if e.warning_ack.is_none() {
        return Some(Warning::Classic);
    }
    None
}

/// Nutzer hat die Warnung gelesen. `false`, wenn der Server unbekannt ist.
pub fn ack(list: &mut [KexHost], host: &str, port: u16, now: i64) -> bool {
    let Some(e) = list.iter_mut().find(|e| same(e, host, port)) else { return false };
    e.warning_ack = Some(now);
    // Den klassischen Stand als bekannt übernehmen. Ein späterer Wechsel zu PQC
    // und wieder zurück löst die Rückfall-Warnung erneut aus.
    e.pqc_seen = e.pqc();
    true
}

/// Stand eines Servers vergessen (zusammen mit dem bekannten Host).
pub fn forget(list: &mut Vec<KexHost>, host: &str, port: u16) {
    list.retain(|e| !same(e, host, port));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(kex: &str) -> KexInfo {
        KexInfo { kex: kex.into(), cipher: "aes256-gcm@openssh.com".into(), host_key: "ssh-ed25519".into(), pqc: is_pqc_kex(kex) }
    }
    const PQ: &str = "mlkem768x25519-sha256";
    const CL: &str = "curve25519-sha256";

    #[test]
    fn pqc_never_warns() {
        let mut l = vec![];
        assert_eq!(record(&mut l, "h", 22, &info(PQ), 1), None);
        assert_eq!(record(&mut l, "h", 22, &info("sntrup761x25519-sha512@openssh.com"), 2), None);
        assert!(l[0].pqc_seen && l[0].pqc());
    }

    #[test]
    fn classic_warns_until_ack_then_silent() {
        let mut l = vec![];
        assert_eq!(record(&mut l, "h", 22, &info(CL), 1), Some(Warning::Classic));
        assert_eq!(record(&mut l, "h", 22, &info(CL), 2), Some(Warning::Classic));
        assert!(ack(&mut l, "H", 22, 3));
        assert_eq!(record(&mut l, "h", 22, &info(CL), 4), None);
        assert_eq!(l[0].warning_ack, Some(3));
    }

    #[test]
    fn downgrade_warns_again_after_ack() {
        let mut l = vec![];
        record(&mut l, "h", 22, &info(CL), 1);
        ack(&mut l, "h", 22, 2);
        // Server wird aktualisiert und kann PQC
        assert_eq!(record(&mut l, "h", 22, &info(PQ), 3), None);
        // Danach wieder klassisch: Rückfall
        assert_eq!(record(&mut l, "h", 22, &info(CL), 4), Some(Warning::Downgrade));
        assert_eq!(record(&mut l, "h", 22, &info(CL), 5), Some(Warning::Downgrade));
        ack(&mut l, "h", 22, 6);
        assert_eq!(record(&mut l, "h", 22, &info(CL), 7), None);
    }

    #[test]
    fn downgrade_without_prior_ack() {
        let mut l = vec![];
        record(&mut l, "h", 22, &info(PQ), 1);
        assert_eq!(record(&mut l, "h", 22, &info(CL), 2), Some(Warning::Downgrade));
    }

    #[test]
    fn hosts_are_separate() {
        let mut l = vec![];
        record(&mut l, "a", 22, &info(CL), 1);
        ack(&mut l, "a", 22, 2);
        assert_eq!(record(&mut l, "a", 2222, &info(CL), 3), Some(Warning::Classic));
        assert_eq!(record(&mut l, "b", 22, &info(CL), 3), Some(Warning::Classic));
        forget(&mut l, "a", 22);
        assert!(find(&l, "a", 22).is_none());
        assert!(!ack(&mut l, "x", 22, 4));
    }

    #[test]
    fn old_vault_without_field_loads() {
        let v: crate::vault::VaultData = serde_json::from_str("{}").unwrap();
        assert!(v.kex_hosts.is_empty());
    }
}

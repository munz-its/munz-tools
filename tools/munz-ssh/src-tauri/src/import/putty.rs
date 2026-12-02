// SPDX-License-Identifier: GPL-3.0-only
//! PuTTY und KiTTY: Sitzungen in der Registry (HKCU\Software\SimonTatham\PuTTY\Sessions).
//! PuTTY speichert keine Passwörter. Port-Weiterleitungen werden zu Tunneln. Host-Keys liegen in
//! einem PuTTY-eigenen Format vor und werden nicht übernommen (nur gezählt).

use super::{ImpServer, ImpTunnel, RegDump, Scan};

/// Schneidet den Pfad bis einschließlich "…/PuTTY" ab, sodass "Sessions/<name>" übrig bleibt.
/// So ist der Parser unabhängig davon, ob aus der echten Registry oder einer .reg-Datei gelesen wird.
pub fn rebase(dump: &RegDump) -> RegDump {
    rebase_at(dump, "SimonTatham/PuTTY")
}

fn rebase_at(dump: &RegDump, marker: &str) -> RegDump {
    let mut out = RegDump::default();
    for (key, vals) in &dump.keys {
        if let Some(idx) = key.find(marker) {
            let rest = key[idx + marker.len()..].trim_start_matches('/').to_string();
            out.keys.insert(rest, vals.clone());
        }
    }
    out
}

pub fn from_regdump(dump: &RegDump) -> Scan {
    let mut scan = Scan::new("PuTTY");
    for raw in dump.children("Sessions") {
        let key = format!("Sessions/{raw}");
        let name = unescape_session(&raw);
        let host = dump.str(&key, "HostName").unwrap_or("").trim().to_string();
        if host.is_empty() {
            continue;
        }
        let protocol = dump.str(&key, "Protocol").unwrap_or("ssh").to_lowercase();
        if protocol != "ssh" {
            scan.skipped.push(crate::i18n::trf("rust.import_putty.wird_nicht_unterstuetzt", &[("name", name.to_string()), ("protocol", protocol.to_string())]));
            continue;
        }
        let mut server = ImpServer {
            name,
            host,
            port: dump.dword(&key, "PortNumber").unwrap_or(22) as u16,
            username: dump.str(&key, "UserName").unwrap_or("").to_string(),
            ..Default::default()
        };
        if let Some(kf) = dump.str(&key, "PublicKeyFile").filter(|s| !s.is_empty()) {
            // PuTTY verweist auf eine .ppk-Datei. Die wandelt das Backend beim Übernehmen um.
            server.key_ref = Some(kf.to_string());
        }
        if let Some(fw) = dump.str(&key, "PortForwardings").filter(|s| !s.is_empty()) {
            server.tunnels = parse_forwardings(fw);
        }
        scan.servers.push(server);
    }

    // Host-Keys zählen (PuTTY-Format, nicht übernehmbar)
    let hk = dump.children("SshHostKeys");
    let count: usize = dump.keys.get("SshHostKeys").map(|m| m.len()).unwrap_or(0) + hk.len();
    if count > 0 {
        scan.skipped.push(crate::i18n::trf("rust.import_putty.bekannte_host_keys_aus_putty", &[("count", count.to_string())]));
    }
    scan
}

/// PuTTY-Portweiterleitungen: Einträge der Form "L8080=localhost:80", "D1080=", "R2200=10.0.0.1:22".
/// Der Trennzeichen-Blob kann je nach Quelle unterschiedlich zusammengesetzt sein, deshalb werden
/// mehrere Trenner akzeptiert.
fn parse_forwardings(raw: &str) -> Vec<ImpTunnel> {
    let mut out = Vec::new();
    for entry in raw.split(['\t', ',', '\n', '\0']).map(str::trim).filter(|e| !e.is_empty()) {
        let Some((spec, target)) = entry.split_once('=') else { continue };
        let mut chars = spec.chars();
        let dir = chars.next().unwrap_or('L').to_ascii_uppercase();
        let port_part: String = chars.collect();
        // Quell-IP vor dem Port möglich (z. B. L127.0.0.1:8080) — nur den Port nehmen
        let local_port: u16 = port_part.rsplit(':').next().unwrap_or("").parse().unwrap_or(0);
        if local_port == 0 {
            continue;
        }
        match dir {
            'L' => {
                let (rhost, rport) = target.rsplit_once(':').unwrap_or((target, "0"));
                out.push(ImpTunnel {
                    name: format!("{rhost}:{rport}"),
                    kind: "local".into(),
                    local_port,
                    remote_host: rhost.to_string(),
                    remote_port: rport.parse().unwrap_or(0),
                });
            }
            'D' => out.push(ImpTunnel {
                name: "SOCKS".into(),
                kind: "socks".into(),
                local_port,
                ..Default::default()
            }),
            // Entfernte Weiterleitungen (R) kennt Munz SSH nicht
            _ => {}
        }
    }
    out
}

/// PuTTY ersetzt in Sitzungsnamen Sonderzeichen durch %XX. Rückgängig machen.
fn unescape_session(s: &str) -> String {
    let mut out = String::new();
    let mut bytes = s.bytes().peekable();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let h: String = (&mut bytes).take(2).map(|c| c as char).collect();
            if let Ok(n) = u8::from_str_radix(&h, 16) {
                out.push(n as char);
                continue;
            }
            out.push('%');
            out.push_str(&h);
        } else {
            out.push(b as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::parse_reg_file;

    #[test]
    fn parses_sessions_and_tunnels() {
        let text = concat!(
            "[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\web01]\r\n",
            "\"HostName\"=\"10.0.0.5\"\r\n",
            "\"PortNumber\"=dword:0000002a\r\n",
            "\"UserName\"=\"deploy\"\r\n",
            "\"Protocol\"=\"ssh\"\r\n",
            "\"PortForwardings\"=\"L8080=localhost:80,D1080=\"\r\n",
            "[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\serielle%20Konsole]\r\n",
            "\"HostName\"=\"COM3\"\r\n",
            "\"Protocol\"=\"serial\"\r\n",
        );
        let scan = from_regdump(&rebase(&parse_reg_file(text)));
        assert_eq!(scan.servers.len(), 1);
        let s = &scan.servers[0];
        assert_eq!(s.name, "web01");
        assert_eq!(s.host, "10.0.0.5");
        assert_eq!(s.port, 42);
        assert_eq!(s.username, "deploy");
        assert_eq!(s.tunnels.len(), 2);
        assert_eq!(s.tunnels[0].kind, "local");
        assert_eq!(s.tunnels[0].local_port, 8080);
        assert_eq!(s.tunnels[0].remote_port, 80);
        assert_eq!(s.tunnels[1].kind, "socks");
        assert_eq!(s.tunnels[1].local_port, 1080);
        assert!(scan.skipped.iter().any(|m| m.contains("serial")));
    }
}

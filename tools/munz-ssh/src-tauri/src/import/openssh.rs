// SPDX-License-Identifier: GPL-3.0-only
//! OpenSSH: ~/.ssh/config, Key-Dateien und known_hosts.

use super::{ImpKey, ImpKnownHost, ImpServer, Scan};
use base64::Engine;

/// Ein in ~/.ssh gefundenes Key-Paar (Dateiname und Inhalt der privaten Datei).
pub struct KeyFile {
    pub name: String,
    pub contents: String,
}

#[derive(Default, Clone)]
struct Block {
    patterns: Vec<String>,
    hostname: Option<String>,
    port: Option<u16>,
    user: Option<String>,
    identity: Option<String>,
}

/// Parst eine ssh_config. `keys` sind die in ~/.ssh gefundenen privaten Keys, damit IdentityFile
/// darauf zeigen kann. Hosts mit Mustern (`*`, `?`, `!`) werden übersprungen.
pub fn parse_config(config: &str, keys: &[KeyFile]) -> Scan {
    let mut scan = Scan::new("OpenSSH");
    let mut blocks: Vec<Block> = Vec::new();
    let mut cur: Option<Block> = None;

    for raw in config.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((kw, val)) = split_kv(line) else { continue };
        match kw.as_str() {
            "host" => {
                if let Some(b) = cur.take() {
                    blocks.push(b);
                }
                cur = Some(Block {
                    patterns: val.split_whitespace().map(str::to_string).collect(),
                    ..Default::default()
                });
            }
            "hostname" => {
                if let Some(b) = cur.as_mut() {
                    b.hostname = Some(val.to_string());
                }
            }
            "port" => {
                if let Some(b) = cur.as_mut() {
                    b.port = val.parse().ok();
                }
            }
            "user" => {
                if let Some(b) = cur.as_mut() {
                    b.user = Some(val.to_string());
                }
            }
            "identityfile" => {
                if let Some(b) = cur.as_mut() {
                    b.identity = Some(val.to_string());
                }
            }
            _ => {}
        }
    }
    if let Some(b) = cur.take() {
        blocks.push(b);
    }

    let mut used_keys: std::collections::BTreeSet<String> = Default::default();
    for b in blocks {
        let Some(name) = b.patterns.iter().find(|p| !p.contains(['*', '?', '!'])).cloned() else {
            continue;
        };
        let mut server = ImpServer {
            name: name.clone(),
            host: b.hostname.unwrap_or_else(|| name.clone()),
            port: b.port.unwrap_or(22),
            username: b.user.unwrap_or_default(),
            ..Default::default()
        };
        if let Some(id) = &b.identity {
            let base = basename(id);
            if let Some(k) = keys.iter().find(|k| k.name == base) {
                server.key_ref = Some(k.name.clone());
                used_keys.insert(k.name.clone());
            } else {
                server.key_ref = Some(id.clone());
            }
        }
        scan.servers.push(server);
    }

    for k in keys {
        if !looks_like_private_key(&k.contents) {
            continue;
        }
        scan.keys.push(ImpKey {
            label: k.name.clone(),
            private_key: k.contents.clone(),
            encrypted: key_is_encrypted(&k.contents),
            source_ref: k.name.clone(),
        });
    }
    let _ = used_keys;
    scan
}

fn split_kv(line: &str) -> Option<(String, &str)> {
    let (k, v) = line.split_once([' ', '\t', '='])?;
    let v = v.trim().trim_start_matches('=').trim().trim_matches('"');
    Some((k.trim().to_lowercase(), v))
}

/// known_hosts in eine Liste bekannter Host-Keys umwandeln. Gehashte Zeilen werden übersprungen,
/// weil der Hostname daraus nicht lesbar ist.
pub fn parse_known_hosts(text: &str) -> Vec<ImpKnownHost> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('@') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(hosts), Some(kind), Some(key)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if hosts.starts_with("|1|") {
            continue;
        }
        let first = hosts.split(',').next().unwrap_or(hosts);
        let (host, port) = split_host_port(first);
        out.push(ImpKnownHost {
            host,
            port,
            public_key: format!("{kind} {key}"),
        });
    }
    out
}

fn split_host_port(s: &str) -> (String, u16) {
    if let Some(rest) = s.strip_prefix('[') {
        if let Some((h, p)) = rest.split_once("]:") {
            return (h.to_string(), p.parse().unwrap_or(22));
        }
        return (rest.trim_end_matches(']').to_string(), 22);
    }
    (s.to_string(), 22)
}

fn basename(path: &str) -> String {
    path.replace('\\', "/").rsplit('/').next().unwrap_or(path).to_string()
}

pub fn looks_like_private_key(text: &str) -> bool {
    text.contains("PRIVATE KEY-----")
}

/// Ob der private Key eine Passphrase braucht.
pub fn key_is_encrypted(text: &str) -> bool {
    // Klassisches PEM
    if text.contains("Proc-Type: 4,ENCRYPTED") || text.contains("DEK-Info:") {
        return true;
    }
    // OpenSSH-Format: Base64 dekodieren und den Cipher-Namen lesen ("none" = unverschlüsselt)
    if let Some(cipher) = openssh_cipher(text) {
        return cipher != "none";
    }
    false
}

/// Liest den Cipher-Namen aus einem OpenSSH-Key (openssh-key-v1).
fn openssh_cipher(text: &str) -> Option<String> {
    let start = text.find("BEGIN OPENSSH PRIVATE KEY-----")?;
    let after = &text[start..];
    let b64: String = after
        .lines()
        .skip(1)
        .take_while(|l| !l.contains("END OPENSSH PRIVATE KEY"))
        .collect::<Vec<_>>()
        .concat();
    let data = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    // Aufbau: "openssh-key-v1\0" + string ciphername + ...
    let magic = b"openssh-key-v1\0";
    let rest = data.strip_prefix(&magic[..])?;
    if rest.len() < 4 {
        return None;
    }
    let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
    let name = rest.get(4..4 + len)?;
    Some(String::from_utf8_lossy(name).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "\
Host *
  ServerAliveInterval 30

Host web01
  HostName 10.0.0.5
  Port 2222
  User deploy
  IdentityFile ~/.ssh/id_ed25519

Host db
  HostName db.intern
  User postgres
";

    #[test]
    fn parses_hosts_and_links_key() {
        let keys = [KeyFile {
            name: "id_ed25519".into(),
            contents: "-----BEGIN OPENSSH PRIVATE KEY-----\nx\n-----END OPENSSH PRIVATE KEY-----".into(),
        }];
        let s = parse_config(CONFIG, &keys);
        assert_eq!(s.servers.len(), 2); // "Host *" übersprungen
        let web = &s.servers[0];
        assert_eq!(web.name, "web01");
        assert_eq!(web.host, "10.0.0.5");
        assert_eq!(web.port, 2222);
        assert_eq!(web.username, "deploy");
        assert_eq!(web.key_ref.as_deref(), Some("id_ed25519"));
        let db = &s.servers[1];
        assert_eq!(db.host, "db.intern");
        assert_eq!(db.port, 22);
        assert_eq!(s.keys.len(), 1);
    }

    #[test]
    fn known_hosts_skips_hashed() {
        let text = "\
[10.0.0.5]:2222 ssh-ed25519 AAAAC3Nz
example.com ssh-rsa AAAAB3Nz
|1|abcd|efgh= ssh-ed25519 AAAAC3xx
";
        let hosts = parse_known_hosts(text);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].host, "10.0.0.5");
        assert_eq!(hosts[0].port, 2222);
        assert_eq!(hosts[1].host, "example.com");
        assert_eq!(hosts[1].port, 22);
    }
}

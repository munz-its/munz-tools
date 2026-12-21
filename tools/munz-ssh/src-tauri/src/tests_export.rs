// SPDX-License-Identifier: GPL-3.0-only
//! Tests für Export und Import.

use std::collections::HashMap;

use crate::export::*;
use crate::settings::Settings;
use crate::vault::{AuthMethod, Group, KnownHost, Server, Snippet, SnippetScope, SshKey, SyncDef, Tag, Tunnel, VaultData};

fn server(id: &str, name: &str, host: &str, pw: &str) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        host: host.into(),
        port: 22,
        username: "root".into(),
        auth: AuthMethod::Password,
        password: Some(pw.into()),
        key_id: None,
        group_id: None,
        tag_ids: vec![],
        favorite: false,
        notes: String::new(),
        created_at: 1,
        last_used: None,
        sftp_start_dir: String::new(),
        status_enabled: false,
        systemd_units: vec![],
        tunnels: vec![],
    }
}

fn key(id: &str, fp: &str) -> SshKey {
    SshKey {
        id: id.into(),
        name: format!("Key {id}"),
        private_key: "-----BEGIN-----".into(),
        passphrase: None,
        public_key: "ssh-ed25519 AAAA".into(),
        fingerprint: fp.into(),
        algorithm: "ed25519".into(),
        created_at: 1,
    }
}

fn snippet(id: &str, name: &str, cmd: &str) -> Snippet {
    Snippet {
        id: id.into(),
        name: name.into(),
        command: cmd.into(),
        description: String::new(),
        scope: SnippetScope { all: true, group_ids: vec![], server_ids: vec![] },
        created_at: 1,
        last_used: None,
        values: HashMap::new(),
    }
}

fn all() -> Parts {
    Parts { servers: true, passwords: true, keys: true, snippets: true, syncs: true, known_hosts: true, settings: true }
}

fn source() -> VaultData {
    let mut d = VaultData::default();
    d.groups.push(Group { id: "g1".into(), name: "Kunden".into(), order: 0 });
    d.tags.push(Tag { id: "t1".into(), name: "prod".into(), color: "red".into() });
    d.keys.push(key("k1", "SHA256:aaa"));
    let mut a = server("s1", "Web", "web.example.de", "pw1");
    a.group_id = Some("g1".into());
    a.tag_ids = vec!["t1".into()];
    a.tunnels.push(Tunnel {
        id: "tu1".into(),
        name: "DB".into(),
        kind: "local".into(),
        local_port: 3307,
        remote_host: "127.0.0.1".into(),
        remote_port: 3306,
        auto: true,
    });
    let mut b = server("s2", "Mail", "mail.example.de", "pw2");
    b.auth = AuthMethod::Key;
    b.key_id = Some("k1".into());
    d.servers.push(a);
    d.servers.push(b);
    let mut sn = snippet("n1", "Neustart", "systemctl restart nginx");
    sn.scope = SnippetScope { all: false, group_ids: vec!["g1".into()], server_ids: vec!["s2".into()] };
    d.snippets.push(sn);
    d.syncs.push(SyncDef {
        id: "y1".into(),
        name: "App".into(),
        server_id: "s1".into(),
        local_dir: "/gibt/es/nicht".into(),
        remote_dir: "/var/www".into(),
        direction: "both".into(),
        auto: true,
        interval_secs: 120,
        excludes: vec![],
        created_at: 1,
    });
    d.known_hosts.push(KnownHost {
        host: "web.example.de".into(),
        port: 22,
        algorithm: "ed25519".into(),
        fingerprint: "SHA256:host1".into(),
        public_key: String::new(),
        added_at: 1,
    });
    d.kex_hosts.push(crate::pqc::KexHost {
        host: "web.example.de".into(),
        port: 22,
        last_kex: "mlkem768x25519-sha256".into(),
        last_seen: 1,
        pqc_seen: true,
        warning_ack: None,
    });
    d
}

#[test]
fn roundtrip_and_wrong_password() {
    let d = source();
    let data = collect(&d, &Settings::default(), all(), "0.6.1");
    let bytes = encrypt(&data, "geheim-123").unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("pw1"), "Passwort im Klartext");
    let back = decrypt(&bytes, "geheim-123").unwrap();
    assert_eq!(back.servers.len(), 2);
    assert_eq!(back.servers[0].password.as_deref(), Some("pw1"));
    assert!(back.settings.is_some());
    let err = decrypt(&bytes, "falsch-123").err().unwrap().to_string();
    assert!(err.contains("Passwort"), "{err}");
    assert!(decrypt(b"{\"x\":1}", "egal").is_err());
}

#[test]
fn export_without_passwords_and_keys() {
    let d = source();
    let parts = Parts { keys: false, passwords: false, ..all() };
    let data = collect(&d, &Settings::default(), parts, "0.6.1");
    assert!(data.servers.iter().all(|s| s.password.is_none()));
    assert!(data.keys.is_empty());
    assert_eq!(data.key_refs.get("k1").map(String::as_str), Some("SHA256:aaa"));
}

#[test]
fn import_into_empty_remaps_everything() {
    let src = collect(&source(), &Settings::default(), all(), "0.6.1");
    let mut d = VaultData::default();
    let r = merge(&mut d, &src, all(), &HashMap::new());
    assert_eq!(d.servers.len(), 2);
    assert_eq!(d.keys.len(), 1);
    // Neue IDs, Verweise passen
    let web = d.servers.iter().find(|s| s.name == "Web").unwrap();
    let mail = d.servers.iter().find(|s| s.name == "Mail").unwrap();
    assert_ne!(web.id, "s1");
    assert_eq!(web.group_id.as_ref(), Some(&d.groups[0].id));
    assert_eq!(web.tag_ids, vec![d.tags[0].id.clone()]);
    assert_eq!(mail.key_id.as_ref(), Some(&d.keys[0].id));
    assert_eq!(d.snippets[0].scope.server_ids, vec![mail.id.clone()]);
    assert_eq!(d.snippets[0].scope.group_ids, vec![d.groups[0].id.clone()]);
    assert_eq!(d.syncs[0].server_id, web.id);
    // Ordner fehlt: nicht automatisch, Hinweis
    assert!(!d.syncs[0].auto);
    assert!(r.notes.iter().any(|n| n.contains("/gibt/es/nicht")), "{:?}", r.notes);
    assert_eq!(d.known_hosts.len(), 1);
    // PQC-Stand kommt mit, damit ein Rückfall auch auf dem neuen PC erkannt wird
    assert_eq!(d.kex_hosts.len(), 1);
    assert!(d.kex_hosts[0].pqc_seen);
}

#[test]
fn old_export_without_kex_hosts_imports() {
    // Export aus 1.1.0: gleiche Hülle, nur ohne das Feld kex_hosts
    let mut v = serde_json::to_value(crate::export::ExportData::default()).unwrap();
    v.as_object_mut().unwrap().remove("kex_hosts");
    let e: crate::export::ExportData = serde_json::from_value(v).unwrap();
    assert!(e.kex_hosts.is_empty());
}

#[test]
fn import_twice_is_silent_and_dups_are_asked() {
    let src = collect(&source(), &Settings::default(), all(), "0.6.1");
    let mut d = VaultData::default();
    merge(&mut d, &src, all(), &HashMap::new());
    // Gleiche Datei noch einmal: alles gleich, keine Fragen, nichts doppelt
    let p = preview(&d, &src, "t".into());
    assert!(p.dups.is_empty(), "{:?}", p.dups);
    assert_eq!(p.same.servers, 2);
    let r = merge(&mut d, &src, all(), &HashMap::new());
    assert_eq!(r.added, 0, "{r:?}");
    assert_eq!(d.servers.len(), 2);

    // Lokal geändert: Server und Snippet kommen als Frage
    d.servers.iter_mut().find(|s| s.name == "Web").unwrap().password = Some("neu".into());
    d.snippets[0].command = "reboot".into();
    let mut kh = d.known_hosts[0].clone();
    kh.fingerprint = "SHA256:anders".into();
    d.known_hosts[0] = kh;
    let p = preview(&d, &src, "t".into());
    let kinds: Vec<&str> = p.dups.iter().map(|x| x.kind).collect();
    assert_eq!(kinds, vec!["server", "snippet", "known_host"], "{:?}", p.dups);

    // Server ersetzen, Snippet beide behalten, Host-Key behalten
    let mut dec = HashMap::new();
    dec.insert("server:s1".to_string(), "replace".to_string());
    dec.insert("snippet:n1".to_string(), "both".to_string());
    let r = merge(&mut d, &src, all(), &dec);
    assert_eq!(d.servers.len(), 2);
    assert_eq!(d.servers.iter().find(|s| s.name == "Web").unwrap().password.as_deref(), Some("pw1"));
    assert_eq!(d.snippets.len(), 2);
    assert!(d.snippets.iter().any(|s| s.name == "Neustart (Import)"));
    assert_eq!(d.known_hosts[0].fingerprint, "SHA256:anders");
    assert!(r.replaced >= 1);
}

#[test]
fn both_keeps_ports_unique() {
    let src = collect(&source(), &Settings::default(), all(), "0.6.1");
    let mut d = VaultData::default();
    merge(&mut d, &src, all(), &HashMap::new());
    d.servers.iter_mut().find(|s| s.name == "Web").unwrap().notes = "lokal".into();
    let mut dec = HashMap::new();
    dec.insert("server:s1".to_string(), "both".to_string());
    let r = merge(&mut d, &src, all(), &dec);
    let copy = d.servers.iter().find(|s| s.name == "Web (Import)").expect("Kopie");
    assert_eq!(copy.tunnels[0].local_port, 3308);
    assert!(!copy.tunnels[0].auto);
    assert!(r.notes.iter().any(|n| n.contains("3307")), "{:?}", r.notes);
}

#[test]
fn import_without_password_keeps_local_one() {
    let mut d = VaultData::default();
    merge(&mut d, &collect(&source(), &Settings::default(), all(), "x"), all(), &HashMap::new());
    let no_pw = collect(&source(), &Settings::default(), Parts { passwords: false, ..all() }, "x");
    // Ohne Passwort in der Datei gilt der Server als gleich
    let p = preview(&d, &no_pw, "t".into());
    assert!(p.dups.is_empty(), "{:?}", p.dups);
    d.servers.iter_mut().find(|s| s.name == "Web").unwrap().notes = "x".into();
    let mut dec = HashMap::new();
    dec.insert("server:s1".to_string(), "replace".to_string());
    merge(&mut d, &no_pw, all(), &dec);
    assert_eq!(d.servers.iter().find(|s| s.name == "Web").unwrap().password.as_deref(), Some("pw1"));
}

#[test]
fn settings_keep_local_paths() {
    let local = Settings { log_dir: "D:\\Logs".into(), ..Settings::default() };
    let src = Settings { theme: "leitstand".into(), log_dir: "C:\\Fremd".into(), terminal_font_size: 16, ..Settings::default() };
    let m = merge_settings(&local, &src);
    assert_eq!(m.theme, "leitstand");
    assert_eq!(m.terminal_font_size, 16);
    assert_eq!(m.log_dir, "D:\\Logs");
}

#[test]
fn export_password_rules() {
    use crate::export::password_problem;
    for bad in ["kurz", "Gruene-Wie", "passwort-ganz-lang-2026", "aaaaaaaaaaaaaaaaaaaaaa", "gruenewiesehaus", "Qwertz-Haus-77!", "Munz-SSH-2026-x"] {
        assert!(password_problem(bad).is_some(), "{bad}");
    }
    for good in ["Gruene-Wiese-2026!", "gruene wiese am alten bahnhof", "Tannen7Bach#Licht"] {
        assert!(password_problem(good).is_none(), "{good}: {:?}", password_problem(good));
    }
}

#[test]
fn import_rejects_absurd_argon_params() {
    let data = collect(&source(), &Settings::default(), all(), "1.0.0");
    let bytes = encrypt(&data, "Gruene-Wiese-2026!").unwrap();
    let mut env: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    env["m_cost"] = serde_json::json!(4u64 * 1024 * 1024);
    let bad = serde_json::to_vec(&env).unwrap();
    let err = decrypt(&bad, "Gruene-Wiese-2026!").err().unwrap().to_string();
    assert!(err.contains("beschädigt"), "{err}");
    // F-05: Auch 1 GiB (bisher erlaubt) und mehr als 10 Durchläufe werden vor jeder Rechnung abgelehnt
    for (field, value) in [("m_cost", 1024u64 * 1024), ("m_cost", 512 * 1024), ("t_cost", 11), ("p_cost", 9)] {
        let mut env: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        env[field] = serde_json::json!(value);
        let t0 = std::time::Instant::now();
        let err = decrypt(&serde_json::to_vec(&env).unwrap(), "Gruene-Wiese-2026!").err().unwrap().to_string();
        assert!(err.contains("beschädigt"), "{field}={value}: {err}");
        assert!(t0.elapsed() < std::time::Duration::from_millis(200), "{field}={value} wurde gerechnet");
    }
}

/// F-05: Übergroße Import-Dateien werden nicht in den Speicher gelesen.
#[test]
fn import_rejects_huge_file() {
    let dir = std::env::temp_dir().join(format!("munz-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("riesig.munzssh");
    let f = std::fs::File::create(&p).unwrap();
    f.set_len(crate::export::IMPORT_MAX_BYTES + 1).unwrap();
    let err = crate::export::read_import(p.to_str().unwrap()).err().unwrap().to_string();
    assert!(err.contains("zu groß"), "{err}");
    std::fs::write(&p, b"{}").unwrap();
    assert_eq!(crate::export::read_import(p.to_str().unwrap()).unwrap(), b"{}");
    let _ = std::fs::remove_dir_all(&dir);
}

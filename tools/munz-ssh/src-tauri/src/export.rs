// SPDX-License-Identifier: GPL-3.0-only
//! Export und Import: eine verschlüsselte Datei (.munzssh, früher .mitsx) zum Umziehen auf einen anderen PC.
//!
//! Aufbau: JSON-Hülle mit Argon2id-Parametern und AES-256-GCM-Inhalt. Der Schlüssel kommt
//! nur aus dem Export-Passwort. Der Inhalt ist der gewählte Teil des Tresors plus Einstellungen.
//!
//! Import: Datei öffnen, Vorschau mit Anzahl und doppelten Einträgen zeigen, dann zusammenführen.
//! Doppelt heißt: gleicher Inhalt (Server: Host, Port, Benutzer. Keys: Fingerabdruck.
//! Snippets, Gruppen, Tags: Name. Syncs: Server und Ordner. Bekannte Hosts: Host und Port).
//! Völlig gleiche Einträge werden still übersprungen, nur echte Unterschiede kommen zur Frage.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use zeroize::{Zeroize, Zeroizing};

use crate::error::{AppError, AppResult};
use crate::settings::Settings;
use crate::state::{now_secs, AppState};
use crate::vault::{
    self, Group, KnownHost, Sealed, Server, Snippet, SshKey, SyncDef, Tag, VaultData, ARGON_M, ARGON_P, ARGON_T,
};

// Interne Kennungen bleiben, damit ältere Exporte (.mitsx) weiter importierbar sind.
const FORMAT: &str = "mits-ssh-export";
const AAD: &[u8] = b"mits-ssh-export-v1";
pub const MIN_PASSWORD: usize = 12;

/// Befund M3: mindestens 12 Zeichen, unter 20 Zeichen drei Zeichenarten, keine Allerweltsmuster.
/// Gleiche Regeln wie `passwordProblem` in `src/views/Backup.tsx`.
pub fn password_problem(pw: &str) -> Option<String> {
    let n = pw.chars().count();
    if n < MIN_PASSWORD {
        return Some(crate::i18n::trf("rust.export.das_passwort_braucht_mindestens_zeichen", &[("MIN_PASSWORD", MIN_PASSWORD.to_string())]));
    }
    let lower = pw.to_lowercase();
    let distinct = pw.chars().collect::<std::collections::HashSet<_>>().len();
    const COMMON: [&str; 9] = ["passwort", "password", "123456", "654321", "qwertz", "qwerty", "abcdef", "munzssh", "munz-ssh"];
    if distinct < 6 || COMMON.iter().any(|w| lower.contains(w)) {
        return Some(crate::i18n::tr("rust.export.das_passwort_ist_zu_leicht"));
    }
    let kinds = [
        pw.chars().any(|c| c.is_lowercase()),
        pw.chars().any(|c| c.is_uppercase()),
        pw.chars().any(|c| c.is_ascii_digit()),
        pw.chars().any(|c| !c.is_alphanumeric()),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    if n < 20 && kinds < 3 {
        return Some(crate::i18n::tr("rust.export.nimm_mindestens_drei_zeichenarten_klein"));
    }
    None
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    format: String,
    version: u32,
    created_at: i64,
    salt: String,
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
    data: Sealed,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct ExportData {
    pub created_at: i64,
    pub app_version: String,
    #[serde(default)]
    pub servers: Vec<Server>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub tags: Vec<Tag>,
    #[serde(default)]
    pub keys: Vec<SshKey>,
    /// Fingerabdruck der Keys, auf die Server zeigen (auch wenn die Keys selbst fehlen)
    #[serde(default)]
    pub key_refs: HashMap<String, String>,
    #[serde(default)]
    pub known_hosts: Vec<KnownHost>,
    /// Stand des Schlüsseltauschs (PQC oder klassisch, gelesene Warnungen). Fehlt in Exporten vor 2.0.0
    #[serde(default)]
    pub kex_hosts: Vec<crate::pqc::KexHost>,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    #[serde(default)]
    pub syncs: Vec<SyncDef>,
    #[serde(default)]
    pub settings: Option<Settings>,
}

impl Drop for ExportData {
    fn drop(&mut self) {
        for s in &mut self.servers {
            if let Some(p) = s.password.as_mut() {
                p.zeroize();
            }
        }
        for k in &mut self.keys {
            k.private_key.zeroize();
            if let Some(p) = k.passphrase.as_mut() {
                p.zeroize();
            }
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default)]
pub struct Parts {
    pub servers: bool,
    pub passwords: bool,
    pub keys: bool,
    pub snippets: bool,
    pub syncs: bool,
    pub known_hosts: bool,
    pub settings: bool,
}

// ---------------------------------------------------------------------------
// Verschlüsseln
// ---------------------------------------------------------------------------

fn kdf(password: &str, salt: &[u8], m: u32, t: u32, p: u32) -> AppResult<Zeroizing<[u8; 32]>> {
    if !vault::argon_params_ok(m, t, p) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.export.die_datei_ist_beschaedigt")));
    }
    let params = argon2::Params::new(m, t, p, Some(32)).map_err(|e| AppError::Invalid(format!("Argon2: {e}")))?;
    let a2 = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    a2.hash_password_into(password.as_bytes(), salt, out.as_mut())
        .map_err(|e| AppError::Invalid(format!("Argon2: {e}")))?;
    Ok(out)
}

pub fn encrypt(data: &ExportData, password: &str) -> AppResult<Vec<u8>> {
    let salt = vault::random_bytes::<16>();
    let key = kdf(password, &salt, ARGON_M, ARGON_T, ARGON_P)?;
    let plain = Zeroizing::new(serde_json::to_vec(data)?);
    let env = Envelope {
        format: FORMAT.into(),
        version: 1,
        created_at: data.created_at,
        salt: B64.encode(salt),
        m_cost: ARGON_M,
        t_cost: ARGON_T,
        p_cost: ARGON_P,
        data: vault::seal(&key, &plain, AAD),
    };
    Ok(serde_json::to_vec_pretty(&env)?)
}

pub fn decrypt(raw: &[u8], password: &str) -> AppResult<ExportData> {
    let env: Envelope =
        serde_json::from_slice(raw).map_err(|_| AppError::Invalid(crate::i18n::tr("rust.export.das_ist_keine_export_datei")))?;
    if env.format != FORMAT {
        return Err(AppError::Invalid(crate::i18n::tr("rust.export.das_ist_keine_export_datei")));
    }
    if env.version > 1 {
        return Err(AppError::Invalid(crate::i18n::tr("rust.export.die_datei_stammt_aus_einer")));
    }
    // Keine absurden Parameter aus einer fremden Datei annehmen
    if !vault::argon_params_ok(env.m_cost, env.t_cost, env.p_cost) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.export.die_datei_ist_beschaedigt")));
    }
    let salt = B64.decode(&env.salt).map_err(|_| AppError::Invalid(crate::i18n::tr("rust.export.die_datei_ist_beschaedigt")))?;
    let key = kdf(password, &salt, env.m_cost, env.t_cost, env.p_cost)?;
    let plain = vault::open(&key, &env.data, AAD).ok_or_else(|| AppError::Invalid(crate::i18n::tr("rust.export.das_passwort_stimmt_nicht")))?;
    serde_json::from_slice(&plain).map_err(|_| AppError::Invalid(crate::i18n::tr("rust.export.die_datei_ist_beschaedigt")))
}

/// Gewählten Teil des Tresors einpacken.
pub fn collect(d: &VaultData, settings: &Settings, parts: Parts, version: &str) -> ExportData {
    let mut out = ExportData::default();
    out.created_at = now_secs();
    out.app_version = version.into();
    if parts.servers {
        out.servers = d.servers.clone();
        if !parts.passwords {
            for s in &mut out.servers {
                s.password = None;
            }
        }
        for s in &mut out.servers {
            s.last_used = None;
        }
        out.key_refs = d.keys.iter().map(|k| (k.id.clone(), k.fingerprint.clone())).collect();
    }
    if parts.servers || parts.snippets {
        out.groups = d.groups.clone();
        out.tags = d.tags.clone();
    }
    if parts.keys {
        out.keys = d.keys.clone();
    }
    if parts.snippets {
        out.snippets = d.snippets.clone();
    }
    if parts.syncs && parts.servers {
        out.syncs = d.syncs.clone();
    }
    if parts.known_hosts {
        out.known_hosts = d.known_hosts.clone();
        out.kex_hosts = d.kex_hosts.clone();
    }
    if parts.settings {
        out.settings = Some(settings.clone());
    }
    out
}

// ---------------------------------------------------------------------------
// Vorschau und Zusammenführen
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone, Debug, Default)]
pub struct Counts {
    pub servers: usize,
    pub keys: usize,
    pub snippets: usize,
    pub syncs: usize,
    pub known_hosts: usize,
}

#[derive(Serialize, Clone, Debug)]
pub struct Dup {
    /// Art und ID im Import, z. B. "server:abc"
    pub key: String,
    /// "server" | "snippet" | "sync" | "known_host"
    pub kind: &'static str,
    pub name: String,
    /// Was sich unterscheidet
    pub detail: String,
    /// "Beide behalten" möglich
    pub both: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Preview {
    pub token: String,
    pub created_at: i64,
    pub app_version: String,
    pub counts: Counts,
    /// Davon schon genau so vorhanden
    pub same: Counts,
    pub has_settings: bool,
    pub has_passwords: bool,
    pub dups: Vec<Dup>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Report {
    pub added: usize,
    pub replaced: usize,
    pub skipped: usize,
    pub notes: Vec<String>,
}

fn lc(s: &str) -> String {
    s.trim().to_lowercase()
}

fn server_key(s: &Server) -> (String, u16, String) {
    (lc(&s.host), s.port, s.username.trim().to_string())
}

/// Vergleichbarer Inhalt eines Servers, über Namen statt IDs.
fn server_sig(s: &Server, groups: &[Group], tags: &[Tag], key_fp: Option<&String>, with_pw: bool) -> String {
    let g = s.group_id.as_ref().and_then(|id| groups.iter().find(|x| &x.id == id)).map(|x| lc(&x.name));
    let mut t: Vec<String> =
        s.tag_ids.iter().filter_map(|id| tags.iter().find(|x| &x.id == id)).map(|x| lc(&x.name)).collect();
    t.sort();
    let tun: Vec<String> = s
        .tunnels
        .iter()
        .map(|x| format!("{}|{}|{}|{}|{}|{}", x.name, x.kind, x.local_port, x.remote_host, x.remote_port, x.auto))
        .collect();
    format!(
        "{}|{:?}|{}|{:?}|{:?}|{:?}|{}|{}|{}|{:?}|{:?}",
        s.name,
        s.auth,
        if with_pw { s.password.clone().unwrap_or_default() } else { String::new() },
        key_fp,
        g,
        t,
        s.notes,
        s.sftp_start_dir,
        s.status_enabled,
        s.systemd_units,
        tun
    )
}

fn snippet_sig(s: &Snippet) -> String {
    format!("{}|{}", s.command, s.description)
}

/// Ohne "automatisch": das schaltet der Import selbst ab, wenn der Ordner fehlt.
fn sync_sig(s: &SyncDef) -> String {
    format!("{}|{}|{:?}", s.direction, s.interval_secs, s.excludes)
}

struct Ctx<'a> {
    src: &'a ExportData,
}

impl Ctx<'_> {
    fn key_fp(&self, key_id: &Option<String>) -> Option<&String> {
        key_id.as_ref().and_then(|id| {
            self.src.keys.iter().find(|k| &k.id == id).map(|k| &k.fingerprint).or_else(|| self.src.key_refs.get(id))
        })
    }
}

pub fn preview(d: &VaultData, src: &ExportData, token: String) -> Preview {
    let ctx = Ctx { src };
    let mut p = Preview {
        token,
        created_at: src.created_at,
        app_version: src.app_version.clone(),
        counts: Counts {
            servers: src.servers.len(),
            keys: src.keys.len(),
            snippets: src.snippets.len(),
            syncs: src.syncs.len(),
            known_hosts: src.known_hosts.len(),
        },
        same: Counts::default(),
        has_settings: src.settings.is_some(),
        has_passwords: src.servers.iter().any(|s| s.password.as_ref().is_some_and(|p| !p.is_empty())),
        dups: Vec::new(),
    };
    let fp_of = |id: &Option<String>| id.as_ref().and_then(|id| d.keys.iter().find(|k| &k.id == id)).map(|k| &k.fingerprint);
    for s in &src.servers {
        let Some(e) = d.servers.iter().find(|e| server_key(e) == server_key(s)) else { continue };
        let with_pw = s.password.is_some();
        let a = server_sig(s, &src.groups, &src.tags, ctx.key_fp(&s.key_id), with_pw);
        let b = server_sig(e, &d.groups, &d.tags, fp_of(&e.key_id), with_pw);
        if a == b {
            p.same.servers += 1;
        } else {
            let mut what = Vec::new();
            if s.name != e.name {
                what.push(crate::i18n::trf("rust.export.name_hier", &[("v1", e.name.to_string())]));
            }
            if with_pw && s.password != e.password {
                what.push(crate::i18n::tr("rust.export.diff_passwort"));
            }
            if s.tunnels.len() != e.tunnels.len() {
                what.push(crate::i18n::tr("rust.export.diff_tunnel"));
            }
            if what.is_empty() {
                what.push(crate::i18n::tr("rust.export.diff_einstellungen"));
            }
            p.dups.push(Dup {
                key: format!("server:{}", s.id),
                kind: "server",
                name: format!("{} ({}@{}:{})", s.name, s.username, s.host, s.port),
                detail: crate::i18n::trf("rust.export.unterschied", &[("what", what.join(", "))]),
                both: true,
            });
        }
    }
    for k in &src.keys {
        if d.keys.iter().any(|e| e.fingerprint == k.fingerprint) {
            p.same.keys += 1;
        }
    }
    for s in &src.snippets {
        let Some(e) = d.snippets.iter().find(|e| lc(&e.name) == lc(&s.name)) else { continue };
        if snippet_sig(s) == snippet_sig(e) {
            p.same.snippets += 1;
        } else {
            p.dups.push(Dup {
                key: format!("snippet:{}", s.id),
                kind: "snippet",
                name: s.name.clone(),
                detail: crate::i18n::tr("rust.export.anderer_befehl_oder_andere_beschreibung"),
                both: true,
            });
        }
    }
    for s in &src.syncs {
        let Some(srv) = src.servers.iter().find(|x| x.id == s.server_id) else { continue };
        let Some(local_srv) = d.servers.iter().find(|e| server_key(e) == server_key(srv)) else { continue };
        let Some(e) = d.syncs.iter().find(|e| e.server_id == local_srv.id && e.local_dir == s.local_dir && e.remote_dir == s.remote_dir)
        else {
            continue;
        };
        if sync_sig(s) == sync_sig(e) {
            p.same.syncs += 1;
        } else {
            p.dups.push(Dup {
                key: format!("sync:{}", s.id),
                kind: "sync",
                name: s.name.clone(),
                detail: crate::i18n::tr("rust.export.andere_richtung_anderer_abstand_oder"),
                both: false,
            });
        }
    }
    for h in &src.known_hosts {
        let Some(e) = d.known_hosts.iter().find(|e| lc(&e.host) == lc(&h.host) && e.port == h.port) else { continue };
        if e.fingerprint == h.fingerprint {
            p.same.known_hosts += 1;
        } else {
            p.dups.push(Dup {
                key: format!("known_host:{}:{}", h.host, h.port),
                kind: "known_host",
                name: format!("{}:{}", h.host, h.port),
                detail: crate::i18n::tr("rust.export.anderer_host_schluessel_in_der"),
                both: false,
            });
        }
    }
    p
}

fn uid() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn copy_name(name: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut n = format!("{name} (Import)");
    let mut i = 2;
    while taken(&n) {
        n = format!("{name} (Import {i})");
        i += 1;
    }
    n
}

/// Führt die Datei in den Tresor zusammen. `decisions`: Dup-Key zu "keep" | "replace" | "both".
pub fn merge(d: &mut VaultData, src: &ExportData, parts: Parts, decisions: &HashMap<String, String>) -> Report {
    let mut r = Report::default();
    let decide = |k: &str| decisions.get(k).map(String::as_str).unwrap_or("keep");

    // Gruppen und Tags: gleicher Name = derselbe Eintrag
    let mut gmap: HashMap<String, String> = HashMap::new();
    let mut tmap: HashMap<String, String> = HashMap::new();
    if parts.servers || parts.snippets {
        for g in &src.groups {
            let id = match d.groups.iter().find(|e| lc(&e.name) == lc(&g.name)) {
                Some(e) => e.id.clone(),
                None => {
                    let id = uid();
                    let order = d.groups.iter().map(|x| x.order).max().unwrap_or(0) + 1;
                    d.groups.push(Group { id: id.clone(), name: g.name.clone(), order });
                    id
                }
            };
            gmap.insert(g.id.clone(), id);
        }
        for t in &src.tags {
            let id = match d.tags.iter().find(|e| lc(&e.name) == lc(&t.name)) {
                Some(e) => e.id.clone(),
                None => {
                    let id = uid();
                    d.tags.push(Tag { id: id.clone(), name: t.name.clone(), color: t.color.clone() });
                    id
                }
            };
            tmap.insert(t.id.clone(), id);
        }
    }

    // Keys: gleicher Fingerabdruck = derselbe Key
    let mut kmap: HashMap<String, String> = HashMap::new();
    for (id, fp) in &src.key_refs {
        if let Some(e) = d.keys.iter().find(|e| &e.fingerprint == fp) {
            kmap.insert(id.clone(), e.id.clone());
        }
    }
    if parts.keys {
        for k in &src.keys {
            if let Some(e) = d.keys.iter().find(|e| e.fingerprint == k.fingerprint) {
                kmap.insert(k.id.clone(), e.id.clone());
                r.skipped += 1;
                continue;
            }
            let id = uid();
            let mut nk = k.clone();
            nk.id = id.clone();
            d.keys.push(nk);
            kmap.insert(k.id.clone(), id);
            r.added += 1;
        }
    }

    // Server
    let mut smap: HashMap<String, String> = HashMap::new();
    if parts.servers {
        let mut used_ports: HashSet<u16> =
            d.servers.iter().flat_map(|s| s.tunnels.iter().map(|t| t.local_port)).collect();
        for s in &src.servers {
            let mut ns = s.clone();
            ns.group_id = s.group_id.as_ref().and_then(|g| gmap.get(g).cloned());
            ns.tag_ids = s.tag_ids.iter().filter_map(|t| tmap.get(t).cloned()).collect();
            ns.key_id = s.key_id.as_ref().and_then(|k| kmap.get(k).cloned());
            if s.key_id.is_some() && ns.key_id.is_none() {
                r.notes.push(crate::i18n::trf("rust.export.key_fehlt", &[("name", s.name.clone())]));
            }
            let existing = d.servers.iter().position(|e| server_key(e) == server_key(s));
            let action = match existing {
                None => "new",
                Some(i) => {
                    let e = &d.servers[i];
                    let fp_e = e.key_id.as_ref().and_then(|id| d.keys.iter().find(|k| &k.id == id)).map(|k| &k.fingerprint);
                    let fp_s = ns.key_id.as_ref().and_then(|id| d.keys.iter().find(|k| &k.id == id)).map(|k| &k.fingerprint);
                    let with_pw = s.password.is_some();
                    if server_sig(&ns, &d.groups, &d.tags, fp_s, with_pw) == server_sig(e, &d.groups, &d.tags, fp_e, with_pw) {
                        "same"
                    } else {
                        decide(&format!("server:{}", s.id))
                    }
                }
            };
            match (action, existing) {
                ("same", Some(i)) | ("keep", Some(i)) => {
                    smap.insert(s.id.clone(), d.servers[i].id.clone());
                    r.skipped += 1;
                    continue;
                }
                ("replace", Some(i)) => {
                    let e = &mut d.servers[i];
                    // Ohne Passwort in der Datei das vorhandene behalten
                    let pw = ns.password.take().or_else(|| e.password.take());
                    let old_ports: HashSet<u16> = e.tunnels.iter().map(|t| t.local_port).collect();
                    used_ports.retain(|p| !old_ports.contains(p));
                    *e = Server { id: e.id.clone(), created_at: e.created_at, last_used: e.last_used, password: pw, ..ns };
                    for t in &mut e.tunnels {
                        t.id = uid();
                    }
                    fix_ports(&mut e.tunnels, &mut used_ports, &e.name, &mut r.notes);
                    smap.insert(s.id.clone(), e.id.clone());
                    r.replaced += 1;
                }
                _ => {
                    // Neu oder beide behalten
                    if existing.is_some() {
                        let names: Vec<String> = d.servers.iter().map(|x| x.name.clone()).collect();
                        ns.name = copy_name(&ns.name, &|n| names.iter().any(|x| x == n));
                    }
                    ns.id = uid();
                    ns.created_at = now_secs();
                    for t in &mut ns.tunnels {
                        t.id = uid();
                    }
                    fix_ports(&mut ns.tunnels, &mut used_ports, &ns.name.clone(), &mut r.notes);
                    smap.insert(s.id.clone(), ns.id.clone());
                    d.servers.push(ns);
                    r.added += 1;
                }
            }
        }
    }

    // Snippets
    if parts.snippets {
        for s in &src.snippets {
            let mut ns = s.clone();
            ns.scope.group_ids = s.scope.group_ids.iter().filter_map(|g| gmap.get(g).cloned()).collect();
            ns.scope.server_ids = s.scope.server_ids.iter().filter_map(|x| smap.get(x).cloned()).collect();
            ns.values = s
                .values
                .iter()
                .filter_map(|(k, v)| if k == "*" { Some((k.clone(), v.clone())) } else { smap.get(k).map(|n| (n.clone(), v.clone())) })
                .collect();
            let existing = d.snippets.iter().position(|e| lc(&e.name) == lc(&s.name));
            let action = match existing {
                None => "new",
                Some(i) if snippet_sig(&d.snippets[i]) == snippet_sig(s) => "same",
                Some(_) => decide(&format!("snippet:{}", s.id)),
            };
            match (action, existing) {
                ("same", _) | ("keep", Some(_)) => r.skipped += 1,
                ("replace", Some(i)) => {
                    let e = &mut d.snippets[i];
                    *e = Snippet { id: e.id.clone(), created_at: e.created_at, last_used: e.last_used, ..ns };
                    r.replaced += 1;
                }
                _ => {
                    if existing.is_some() {
                        let names: Vec<String> = d.snippets.iter().map(|x| x.name.clone()).collect();
                        ns.name = copy_name(&ns.name, &|n| names.iter().any(|x| x == n));
                    }
                    ns.id = uid();
                    d.snippets.push(ns);
                    r.added += 1;
                }
            }
        }
    }

    // Syncs (nur zu Servern, die es nach dem Import gibt)
    if parts.syncs && parts.servers {
        for s in &src.syncs {
            let Some(server_id) = smap.get(&s.server_id).cloned() else {
                r.notes.push(crate::i18n::trf("rust.export.sync_der_server_fehlt_uebersprungen", &[("v1", s.name.to_string())]));
                r.skipped += 1;
                continue;
            };
            let mut ns = s.clone();
            ns.server_id = server_id.clone();
            let existing = d
                .syncs
                .iter()
                .position(|e| e.server_id == server_id && e.local_dir == s.local_dir && e.remote_dir == s.remote_dir);
            let action = match existing {
                None => "new",
                Some(i) if sync_sig(&d.syncs[i]) == sync_sig(s) => "same",
                Some(_) => decide(&format!("sync:{}", s.id)),
            };
            if !Path::new(&ns.local_dir).is_dir() && action != "same" && action != "keep" {
                ns.auto = false;
                r.notes.push(crate::i18n::trf("rust.export.ordner_fehlt", &[("name", s.name.clone()), ("dir", s.local_dir.clone())]));
            }
            match (action, existing) {
                ("same", _) | ("keep", Some(_)) => r.skipped += 1,
                ("replace", Some(i)) => {
                    let e = &mut d.syncs[i];
                    *e = SyncDef { id: e.id.clone(), created_at: e.created_at, ..ns };
                    r.replaced += 1;
                }
                _ => {
                    ns.id = uid();
                    ns.created_at = now_secs();
                    d.syncs.push(ns);
                    r.added += 1;
                }
            }
        }
    }

    // Bekannte Hosts
    if parts.known_hosts {
        for h in &src.known_hosts {
            match d.known_hosts.iter().position(|e| lc(&e.host) == lc(&h.host) && e.port == h.port) {
                None => {
                    d.known_hosts.push(h.clone());
                    r.added += 1;
                }
                Some(i) if d.known_hosts[i].fingerprint == h.fingerprint => r.skipped += 1,
                Some(i) => {
                    if decide(&format!("known_host:{}:{}", h.host, h.port)) == "replace" {
                        d.known_hosts[i] = h.clone();
                        r.replaced += 1;
                    } else {
                        r.skipped += 1;
                    }
                }
            }
        }
        // Stand des Schlüsseltauschs nur ergänzen, nie überschreiben. Der Stand auf diesem PC
        // ist mindestens so aktuell. Fehlt er, übernimmt der Import auch "hatte schon PQC",
        // damit ein späterer Rückfall erkannt wird.
        for k in &src.kex_hosts {
            if !d.kex_hosts.iter().any(|e| lc(&e.host) == lc(&k.host) && e.port == k.port) {
                d.kex_hosts.push(k.clone());
            }
        }
    }
    r
}

/// Ein lokaler Port darf nur einmal vorkommen. Doppelte bekommen den nächsten freien und starten nicht automatisch.
fn fix_ports(tunnels: &mut [crate::vault::Tunnel], used: &mut HashSet<u16>, server: &str, notes: &mut Vec<String>) {
    for t in tunnels.iter_mut() {
        if used.contains(&t.local_port) {
            let old = t.local_port;
            let mut p = old.saturating_add(1).max(1025);
            while used.contains(&p) && p < u16::MAX {
                p += 1;
            }
            t.local_port = p;
            t.auto = false;
            notes.push(crate::i18n::trf("rust.export.tunnel_port_ist_schon_belegt", &[("server", server.to_string()), ("old", old.to_string()), ("p", p.to_string())]));
        }
        used.insert(t.local_port);
    }
}

/// Einstellungen übernehmen, Ordnerpfade bleiben wie auf diesem PC.
pub fn merge_settings(local: &Settings, src: &Settings) -> Settings {
    Settings {
        local_last_dir: local.local_last_dir.clone(),
        vscode_path: local.vscode_path.clone(),
        log_dir: local.log_dir.clone(),
        ..src.clone()
    }
    .sanitized()
}

// ---------------------------------------------------------------------------
// Befehle
// ---------------------------------------------------------------------------

fn pending() -> &'static Mutex<BTreeMap<String, ExportData>> {
    static P: OnceLock<Mutex<BTreeMap<String, ExportData>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

#[derive(Serialize)]
pub struct ExportCounts {
    servers: usize,
    passwords: usize,
    keys: usize,
    snippets: usize,
    syncs: usize,
    known_hosts: usize,
}

#[tauri::command]
pub fn export_counts(app: AppHandle) -> AppResult<ExportCounts> {
    let state = app.state::<AppState>();
    let v = state.vault.lock().unwrap();
    let d = v.data()?;
    Ok(ExportCounts {
        servers: d.servers.len(),
        passwords: d.servers.iter().filter(|s| s.password.as_ref().is_some_and(|p| !p.is_empty())).count(),
        keys: d.keys.len(),
        snippets: d.snippets.len(),
        syncs: d.syncs.len(),
        known_hosts: d.known_hosts.len(),
    })
}

#[tauri::command]
pub async fn export_write(app: AppHandle, path: String, password: String, parts: Parts) -> AppResult<()> {
    let password = Zeroizing::new(password);
    if let Some(p) = password_problem(&password) {
        return Err(AppError::Invalid(p));
    }
    let state = app.state::<AppState>();
    state.touch();
    let data = {
        let v = state.vault.lock().unwrap();
        let settings = state.settings.lock().unwrap().clone();
        collect(v.data()?, &settings, parts, &app.package_info().version.to_string())
    };
    let bytes = tauri::async_runtime::spawn_blocking(move || encrypt(&data, &password))
        .await
        .map_err(|e| AppError::Invalid(e.to_string()))??;
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| AppError::Invalid(crate::i18n::trf("rust.export.speichern_nicht_moeglich", &[("e", e.to_string())])))?;
    std::fs::rename(&tmp, &path).map_err(|e| AppError::Invalid(crate::i18n::trf("rust.export.speichern_nicht_moeglich", &[("e", e.to_string())])))?;
    Ok(())
}

/// Größte Export-Datei, die eingelesen wird (F-05). Echte Exporte sind wenige hundert KiB.
pub(crate) const IMPORT_MAX_BYTES: u64 = 32 * 1024 * 1024;

/// Export-Datei lesen, aber nur bis zur Höchstgröße.
pub(crate) fn read_import(path: &str) -> AppResult<Vec<u8>> {
    let cant = |e: std::io::Error| AppError::Invalid(crate::i18n::trf("rust.export.die_datei_laesst_sich_nicht", &[("e", e.to_string())]));
    let len = std::fs::metadata(path).map_err(cant)?.len();
    if len > IMPORT_MAX_BYTES {
        return Err(AppError::Invalid(crate::i18n::tr("rust.export.datei_zu_gross")));
    }
    let mut raw = Vec::new();
    use std::io::Read;
    std::fs::File::open(path).map_err(cant)?.take(IMPORT_MAX_BYTES + 1).read_to_end(&mut raw).map_err(cant)?;
    if raw.len() as u64 > IMPORT_MAX_BYTES {
        return Err(AppError::Invalid(crate::i18n::tr("rust.export.datei_zu_gross")));
    }
    Ok(raw)
}

#[tauri::command]
pub async fn import_preview(app: AppHandle, path: String, password: String) -> AppResult<Preview> {
    let password = Zeroizing::new(password);
    let raw = read_import(&path)?;
    let data = tauri::async_runtime::spawn_blocking(move || decrypt(&raw, &password))
        .await
        .map_err(|e| AppError::Invalid(e.to_string()))??;
    let state = app.state::<AppState>();
    state.touch();
    let token = uid();
    let p = {
        let v = state.vault.lock().unwrap();
        preview(v.data()?, &data, token.clone())
    };
    let mut map = pending().lock().unwrap();
    map.clear();
    map.insert(token, data);
    Ok(p)
}

#[tauri::command]
pub fn import_apply(
    app: AppHandle,
    token: String,
    parts: Parts,
    decisions: HashMap<String, String>,
) -> AppResult<Report> {
    let state = app.state::<AppState>();
    state.touch();
    let data = pending()
        .lock()
        .unwrap()
        .remove(&token)
        .ok_or_else(|| AppError::Invalid(crate::i18n::tr("rust.export.der_import_ist_abgelaufen_oeffne")))?;
    let mut report = Report::default();
    state.vault.lock().unwrap().update(|d| {
        report = merge(d, &data, parts, &decisions);
        Ok(())
    })?;
    if parts.settings {
        if let Some(src) = &data.settings {
            let merged = merge_settings(&state.settings.lock().unwrap(), src);
            merged.save(&state.data_dir)?;
            *state.settings.lock().unwrap() = merged;
        }
    }
    Ok(report)
}

#[tauri::command]
pub fn import_discard() {
    pending().lock().unwrap().clear();
}

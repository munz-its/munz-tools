// SPDX-License-Identifier: GPL-3.0-only
//! Server-Status ohne Agent: ein Shell-Skript pro Abfrage über eine dauerhafte SSH-Verbindung.
//! Dazu Aktionen (starten, stoppen, neu starten) und Logs für PM2, Docker und systemd.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use russh::client::Handle;
use russh::ChannelMsg;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands_p3::target_for;
use crate::error::{AppError, AppResult};
use crate::session;
use crate::sftp::shell_quote;
use crate::ssh::{self, Client, HostKeyQuestion, SessionHost};
use crate::state::AppState;
use crate::vault::KnownHost;

// ---------------------------------------------------------------- Verbindung

pub struct MonHost {
    app: AppHandle,
    server_id: String,
}

impl SessionHost for MonHost {
    fn status(&self, _state: &'static str) {}
    fn output(&self, _bytes: Vec<u8>) -> bool {
        true
    }
    fn known_host(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
        session::known_host(&self.app, host, port)
    }
    async fn confirm_host_key(&self, q: HostKeyQuestion) -> bool {
        session::ask_host_key(&self.app, &format!("monitor:{}", self.server_id), q).await
    }
    fn save_known_host(&self, kh: KnownHost, expected: Option<&str>) -> bool {
        session::save_known_host(&self.app, kh, expected)
    }
    fn kex_negotiated(&self, host: &str, port: u16, info: &crate::ssh::KexInfo) {
        session::record_kex(&self.app, host, port, info);
    }
    fn authenticated(&self) {}
}

type Conn = Arc<Handle<Client<MonHost>>>;
type Slot = Arc<tokio::sync::Mutex<Option<Conn>>>;

fn slots() -> &'static Mutex<HashMap<String, Slot>> {
    static S: OnceLock<Mutex<HashMap<String, Slot>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn tasks() -> &'static Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>> {
    static T: OnceLock<Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>> = OnceLock::new();
    T.get_or_init(Default::default)
}

/// Generation der Abfragen. Ein Stopp ohne neuen Start schließt nach einer Minute die Verbindungen.
static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Verbindung zum Server holen oder aufbauen. Gibt außerdem zurück, ob als root angemeldet.
async fn conn(app: &AppHandle, server_id: &str) -> Result<(Conn, bool), String> {
    let (target, is_root) = {
        let state = app.state::<AppState>();
        let v = state.vault.lock().unwrap();
        let d = v.data().map_err(|e| e.to_string())?;
        let (t, s) = target_for(d, server_id).map_err(|e| e.to_string())?;
        let root = s.username == "root";
        (t, root)
    };
    let slot = slots().lock().unwrap().entry(server_id.to_string()).or_default().clone();
    let mut g = slot.lock().await;
    if let Some(c) = g.as_ref() {
        if !c.is_closed() {
            return Ok((c.clone(), is_root));
        }
    }
    let host = Arc::new(MonHost { app: app.clone(), server_id: server_id.to_string() });
    let h = Arc::new(ssh::connect(host, &target).await?);
    *g = Some(h.clone());
    Ok((h, is_root))
}

/// Befehl ausführen: Exit-Code und Ausgabe (stdout und stderr zusammen, höchstens `max` Bytes).
async fn run(c: &Conn, cmd: &str, max: usize) -> Result<(Option<u32>, String), String> {
    let fut = async {
        let mut ch = c.channel_open_session().await.map_err(ssh::ssh_err)?;
        ch.exec(true, cmd.as_bytes()).await.map_err(ssh::ssh_err)?;
        let mut out = Vec::new();
        let mut code = None;
        while let Some(m) = ch.wait().await {
            match m {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    if out.len() < max {
                        out.extend_from_slice(&data[..data.len().min(max - out.len())]);
                    }
                }
                ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        Ok::<_, String>((code, String::from_utf8_lossy(&out).into_owned()))
    };
    tokio::time::timeout(Duration::from_secs(25), fut)
        .await
        .map_err(|_| crate::i18n::tr("rust.monitor.der_server_antwortet_nicht_zeitueberschr"))?
}

// ---------------------------------------------------------------- Daten

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
pub struct Disk {
    pub mount: String,
    pub size: u64,
    pub used: u64,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Pm2Proc {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub cpu: f64,
    pub mem: u64,
    pub restarts: u64,
    /// Start als Unix-Zeit in ms
    pub since: Option<i64>,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Unit {
    pub id: String,
    pub active: String,
    pub sub: String,
    pub description: String,
    /// Fehlgeschlagen, aber nicht in der eigenen Liste
    pub failed_extra: bool,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct MonData {
    pub hostname: String,
    pub os: String,
    pub cores: u32,
    pub cpu: Option<f64>,
    pub mem_total: u64,
    pub mem_used: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub load: [f64; 3],
    pub uptime: u64,
    pub disks: Vec<Disk>,
    /// None = PM2 nicht installiert
    pub pm2: Option<Vec<Pm2Proc>>,
    /// None = Docker nicht installiert
    pub docker: Option<Vec<Container>>,
    pub docker_error: Option<String>,
    pub units: Vec<Unit>,
    pub systemd: bool,
}

/// Skript für eine Abfrage. Abschnitte beginnen mit "##name".
pub fn script(units: &[String]) -> String {
    let units_q: Vec<String> = units.iter().map(|u| shell_quote(u)).collect();
    let show = if units_q.is_empty() {
        String::new()
    } else {
        format!(
            "systemctl show -p Id -p ActiveState -p SubState -p Description --no-pager -- {} 2>/dev/null",
            units_q.join(" ")
        )
    };
    format!(
        r#"export LC_ALL=C
echo '##os'; hostname 2>/dev/null; (. /etc/os-release 2>/dev/null && echo "$PRETTY_NAME") || uname -sr; nproc 2>/dev/null || echo 1
echo '##cpu'; head -1 /proc/stat; sleep 0.3; head -1 /proc/stat
echo '##mem'; grep -E '^(MemTotal|MemAvailable|SwapTotal|SwapFree):' /proc/meminfo
echo '##load'; cat /proc/loadavg
echo '##up'; cat /proc/uptime
echo '##disk'; df -P -B1 -x tmpfs -x devtmpfs -x squashfs -x overlay -x efivarfs 2>/dev/null | tail -n +2
echo '##pm2'; if command -v pm2 >/dev/null 2>&1; then pm2 jlist 2>/dev/null; else echo '#none'; fi
echo '##docker'; if command -v docker >/dev/null 2>&1; then docker ps -a --format '{{{{json .}}}}' 2>&1 | head -200; else echo '#none'; fi
echo '##systemd'; command -v systemctl >/dev/null 2>&1 && echo yes
echo '##failed'; systemctl list-units --state=failed --plain --no-legend --no-pager 2>/dev/null | head -50
echo '##units'; {show}
echo '##end'
"#
    )
}

fn sections(out: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut cur: Option<String> = None;
    let mut buf = String::new();
    for line in out.lines() {
        if let Some(name) = line.strip_prefix("##") {
            if let Some(c) = cur.take() {
                map.insert(c, std::mem::take(&mut buf));
            }
            cur = Some(name.trim().to_string());
        } else if cur.is_some() {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if let Some(c) = cur {
        map.insert(c, buf);
    }
    map
}

fn cpu_pct(two_lines: &str) -> Option<f64> {
    let parse = |l: &str| -> Option<(u64, u64)> {
        let v: Vec<u64> = l.split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
        if v.len() < 5 {
            return None;
        }
        let total: u64 = v.iter().sum();
        Some((total, v[3] + v[4]))
    };
    let mut it = two_lines.lines().filter(|l| l.starts_with("cpu"));
    let (t1, i1) = parse(it.next()?)?;
    let (t2, i2) = parse(it.next()?)?;
    let dt = t2.saturating_sub(t1);
    if dt == 0 {
        return Some(0.0);
    }
    Some(((dt - i2.saturating_sub(i1).min(dt)) as f64 / dt as f64 * 100.0).clamp(0.0, 100.0))
}

pub fn parse(out: &str, units: &[String]) -> MonData {
    let s = sections(out);
    let get = |k: &str| s.get(k).map(String::as_str).unwrap_or("");
    let mut d = MonData::default();

    let os: Vec<&str> = get("os").lines().collect();
    d.hostname = os.first().unwrap_or(&"").trim().to_string();
    d.os = os.get(1).unwrap_or(&"").trim().to_string();
    d.cores = os.get(2).and_then(|x| x.trim().parse().ok()).unwrap_or(1);
    d.cpu = cpu_pct(get("cpu"));

    let mut mem = HashMap::new();
    for l in get("mem").lines() {
        let mut p = l.split_whitespace();
        if let (Some(k), Some(v)) = (p.next(), p.next()) {
            mem.insert(k.trim_end_matches(':').to_string(), v.parse::<u64>().unwrap_or(0) * 1024);
        }
    }
    let m = |k: &str| mem.get(k).copied().unwrap_or(0);
    d.mem_total = m("MemTotal");
    d.mem_used = m("MemTotal").saturating_sub(m("MemAvailable"));
    d.swap_total = m("SwapTotal");
    d.swap_used = m("SwapTotal").saturating_sub(m("SwapFree"));

    let load: Vec<f64> = get("load").split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
    for (i, v) in load.into_iter().enumerate() {
        d.load[i] = v;
    }
    d.uptime = get("up").split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) as u64;

    for l in get("disk").lines() {
        let p: Vec<&str> = l.split_whitespace().collect();
        if p.len() < 6 {
            continue;
        }
        let size = p[1].parse().unwrap_or(0);
        if size == 0 {
            continue;
        }
        let mount = p[5..].join(" ");
        if mount.starts_with("/snap") || mount.starts_with("/boot/efi") || mount.starts_with("/run") {
            continue;
        }
        d.disks.push(Disk { mount, size, used: p[2].parse().unwrap_or(0) });
    }
    d.disks.truncate(8);

    let pm2 = get("pm2");
    if !pm2.trim_start().starts_with("#none") {
        let mut list = Vec::new();
        // pm2 schreibt manchmal Hinweise vor das JSON
        if let Some(start) = pm2.find("\n[").map(|i| i + 1).or_else(|| pm2.find('[')) {
            if let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(pm2[start..].trim()) {
                for p in arr {
                    let env = &p["pm2_env"];
                    list.push(Pm2Proc {
                        id: p["pm_id"].as_i64().unwrap_or(-1),
                        name: p["name"].as_str().unwrap_or("").to_string(),
                        status: env["status"].as_str().unwrap_or("").to_string(),
                        cpu: p["monit"]["cpu"].as_f64().unwrap_or(0.0),
                        mem: p["monit"]["memory"].as_u64().unwrap_or(0),
                        restarts: env["restart_time"].as_u64().unwrap_or(0),
                        since: env["pm_uptime"].as_i64(),
                    });
                }
            }
        }
        d.pm2 = Some(list);
    }

    let dock = get("docker");
    if !dock.trim_start().starts_with("#none") {
        let mut list = Vec::new();
        let mut err = Vec::new();
        for l in dock.lines().filter(|l| !l.trim().is_empty()) {
            match serde_json::from_str::<serde_json::Value>(l) {
                Ok(v) if v.is_object() => list.push(Container {
                    id: v["ID"].as_str().unwrap_or("").to_string(),
                    name: v["Names"].as_str().unwrap_or("").to_string(),
                    image: v["Image"].as_str().unwrap_or("").to_string(),
                    state: v["State"].as_str().unwrap_or("").to_string(),
                    status: v["Status"].as_str().unwrap_or("").to_string(),
                }),
                _ => err.push(l.trim().to_string()),
            }
        }
        if !err.is_empty() && list.is_empty() {
            let e = err.join(" ");
            d.docker_error = Some(if e.contains("permission denied") {
                crate::i18n::tr("rust.monitor.keine_berechtigung_fuer_docker_der")
            } else {
                e.chars().take(200).collect()
            });
        }
        d.docker = Some(list);
    }

    d.systemd = get("systemd").contains("yes");
    // Eigene Dienste in der gewählten Reihenfolge
    let mut shown: HashMap<String, Unit> = HashMap::new();
    for block in get("units").split("\n\n") {
        let mut u = Unit::default();
        for l in block.lines() {
            if let Some((k, v)) = l.split_once('=') {
                match k {
                    "Id" => u.id = v.to_string(),
                    "ActiveState" => u.active = v.to_string(),
                    "SubState" => u.sub = v.to_string(),
                    "Description" => u.description = v.to_string(),
                    _ => {}
                }
            }
        }
        if !u.id.is_empty() {
            shown.insert(u.id.clone(), u);
        }
    }
    for name in units {
        let full = if name.contains('.') { name.clone() } else { format!("{name}.service") };
        if let Some(u) = shown.remove(&full).or_else(|| shown.remove(name)) {
            d.units.push(u);
        }
    }
    for l in get("failed").lines() {
        let p: Vec<&str> = l.split_whitespace().collect();
        if p.len() < 4 || d.units.iter().any(|u| u.id == p[0]) {
            continue;
        }
        d.units.push(Unit {
            id: p[0].to_string(),
            active: p[2].to_string(),
            sub: p[3].to_string(),
            description: p[4..].join(" "),
            failed_extra: true,
        });
    }
    d
}

#[derive(Serialize, Clone)]
pub struct MonEvent {
    pub server_id: String,
    /// connecting | ok | error
    pub state: &'static str,
    pub error: Option<String>,
    pub data: Option<MonData>,
    pub ts: i64,
}

fn emit(app: &AppHandle, server_id: &str, state: &'static str, error: Option<String>, data: Option<MonData>) {
    let _ = app.emit(
        "monitor-event",
        MonEvent { server_id: server_id.to_string(), state, error, data, ts: chrono::Utc::now().timestamp_millis() },
    );
}

async fn poll_loop(app: AppHandle, server_id: String, every: Duration) {
    let mut first = true;
    loop {
        let units = {
            let state = app.state::<AppState>();
            let v = state.vault.lock().unwrap();
            v.data().ok().and_then(|d| d.servers.iter().find(|s| s.id == server_id).map(|s| s.systemd_units.clone()))
        };
        // Gesperrter Tresor oder gelöschter Server: warten statt beenden,
        // damit monitor_start die Aufgabe nicht für tot hält.
        let Some(units) = units else {
            tokio::time::sleep(every).await;
            continue;
        };
        if first {
            emit(&app, &server_id, "connecting", None, None);
        }
        let res = async {
            let (c, _) = conn(&app, &server_id).await?;
            let (_, out) = run(&c, &script(&units), 2 * 1024 * 1024).await?;
            Ok::<_, String>(parse(&out, &units))
        }
        .await;
        match res {
            Ok(d) => emit(&app, &server_id, "ok", None, Some(d)),
            Err(e) => {
                emit(&app, &server_id, "error", Some(e), None);
                // Verbindung beim nächsten Mal neu aufbauen
                if let Some(slot) = slots().lock().unwrap().get(&server_id).cloned() {
                    if let Ok(mut g) = slot.try_lock() {
                        *g = None;
                    }
                }
            }
        }
        first = false;
        tokio::time::sleep(every).await;
    }
}

// ---------------------------------------------------------------- Befehle

/// Abfragen für diese Server starten, alle anderen beenden.
#[tauri::command]
pub fn monitor_start(app: AppHandle, server_ids: Vec<String>, interval_secs: u64) {
    app.state::<AppState>().touch();
    GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let every = Duration::from_secs(interval_secs.clamp(2, 300));
    let mut t = tasks().lock().unwrap();
    t.retain(|id, h| {
        let keep = server_ids.contains(id);
        if !keep {
            h.abort();
        }
        keep
    });
    // Verbindungen von Servern, die nicht mehr abgefragt werden, sofort schließen
    slots().lock().unwrap().retain(|id, _| server_ids.contains(id));
    for id in server_ids {
        if t.contains_key(&id) {
            continue;
        }
        let app2 = app.clone();
        let id2 = id.clone();
        t.insert(id, tauri::async_runtime::spawn(poll_loop(app2, id2, every)));
    }
}

/// Abfragen anhalten. Ohne neuen Start schließen die Verbindungen nach einer Minute.
#[tauri::command]
pub fn monitor_stop() {
    for (_, h) in tasks().lock().unwrap().drain() {
        h.abort();
    }
    let gen = GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        if GEN.load(std::sync::atomic::Ordering::SeqCst) == gen && tasks().lock().unwrap().is_empty() {
            slots().lock().unwrap().clear();
        }
    });
}

fn check_kind(kind: &str, name: &str) -> AppResult<()> {
    if !["pm2", "docker", "systemd"].contains(&kind) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.monitor.unbekannte_art")));
    }
    if name.is_empty() || name.len() > 200 || name.contains(['\n', '\r', '\0']) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.monitor.ungueltiger_name")));
    }
    Ok(())
}

/// PM2-Prozess, Container oder Dienst starten, stoppen oder neu starten.
#[tauri::command]
pub async fn monitor_action(app: AppHandle, server_id: String, kind: String, action: String, name: String) -> AppResult<String> {
    app.state::<AppState>().touch();
    check_kind(&kind, &name)?;
    if !["start", "stop", "restart"].contains(&action.as_str()) {
        return Err(AppError::Invalid(crate::i18n::tr("rust.monitor.unbekannte_aktion")));
    }
    let (c, root) = conn(&app, &server_id).await.map_err(AppError::Invalid)?;
    let q = shell_quote(&name);
    let plain = match kind.as_str() {
        "pm2" => format!("pm2 {action} {q}"),
        "docker" => format!("docker {action} {q}"),
        _ => format!("systemctl {action} -- {q}"),
    };
    let cmd = if kind == "systemd" && !root { format!("sudo -n {plain}") } else { plain.clone() };
    let (code, out) = run(&c, &format!("{cmd} 2>&1"), 64 * 1024).await.map_err(AppError::Invalid)?;
    if code == Some(0) {
        return Ok(out);
    }
    let text = out.trim();
    if kind == "systemd" && !root && (text.contains("password is required") || text.contains("sudo:")) {
        return Err(AppError::Invalid(crate::i18n::trf("rust.monitor.sudo_verlangt_ein_passwort_fuehre", &[("v1", plain.replace(" -- ", " ").replace('\'', "").to_string())])));
    }
    let tail: String = text.chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
    Err(AppError::Invalid(if tail.is_empty() { crate::i18n::trf("rust.monitor.fehlgeschlagen_exit", &[("code", code.unwrap_or(0).to_string())]) } else { tail }))
}

/// Letzte Zeilen der Logs.
#[tauri::command]
pub async fn monitor_logs(app: AppHandle, server_id: String, kind: String, name: String, lines: u32, auto: Option<bool>) -> AppResult<String> {
    // Automatisches Nachladen ("Live folgen") zählt nicht als Aktivität (Befund N1)
    if !auto.unwrap_or(false) {
        app.state::<AppState>().touch();
    }
    check_kind(&kind, &name)?;
    let n = lines.clamp(10, 2000);
    let (c, root) = conn(&app, &server_id).await.map_err(AppError::Invalid)?;
    let q = shell_quote(&name);
    let cmd = match kind.as_str() {
        "pm2" => format!("pm2 logs {q} --lines {n} --nostream --raw 2>&1"),
        "docker" => format!("docker logs --tail {n} --timestamps {q} 2>&1"),
        _ => {
            let j = format!("journalctl -u {q} -n {n} --no-pager -o short-iso");
            if root { format!("{j} 2>&1") } else { format!("sudo -n {j} 2>/dev/null || {j} 2>&1") }
        }
    };
    let (_, out) = run(&c, &cmd, 512 * 1024).await.map_err(AppError::Invalid)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "##os\nweb1\nUbuntu 24.04.1 LTS\n4\n##cpu\ncpu  100 0 100 800 0 0 0 0 0 0\ncpu  150 0 150 900 0 0 0 0 0 0\n##mem\nMemTotal:        8000000 kB\nMemAvailable:    6000000 kB\nSwapTotal:       1000000 kB\nSwapFree:         750000 kB\n##load\n0.52 0.40 0.31 1/234 5678\n##up\n93784.12 300000.00\n##disk\n/dev/sda1 80000000000 20000000000 60000000000 25% /\n/dev/loop0 100 100 0 100% /snap/core/1\n##pm2\n>>> In-memory PM2 is out-of-date\n[{\"pm_id\":0,\"name\":\"api\",\"monit\":{\"cpu\":1.5,\"memory\":52428800},\"pm2_env\":{\"status\":\"online\",\"restart_time\":3,\"pm_uptime\":1764500000000,\"SECRET\":\"x\"}}]\n##docker\n{\"ID\":\"abc\",\"Names\":\"db\",\"Image\":\"postgres:16\",\"State\":\"running\",\"Status\":\"Up 2 days\"}\n##systemd\nyes\n##failed\nfoo.service loaded failed failed Foo Daemon\n##units\nId=nginx.service\nActiveState=active\nSubState=running\nDescription=A high performance web server\n\nId=mysql.service\nActiveState=inactive\nSubState=dead\nDescription=MySQL\n##end\n";

    #[test]
    fn parses_status_output() {
        let d = parse(SAMPLE, &["nginx".into(), "mysql".into()]);
        assert_eq!(d.hostname, "web1");
        assert_eq!(d.cores, 4);
        assert!((d.cpu.unwrap() - 50.0).abs() < 0.01);
        assert_eq!(d.mem_used, 2_000_000 * 1024);
        assert_eq!(d.swap_used, 250_000 * 1024);
        assert_eq!(d.load, [0.52, 0.40, 0.31]);
        assert_eq!(d.uptime, 93784);
        assert_eq!(d.disks, vec![Disk { mount: "/".into(), size: 80000000000, used: 20000000000 }]);
        let pm2 = d.pm2.unwrap();
        assert_eq!(pm2[0].name, "api");
        assert_eq!(pm2[0].restarts, 3);
        assert_eq!(d.docker.unwrap()[0].image, "postgres:16");
        assert_eq!(d.units.len(), 3);
        assert_eq!(d.units[0].id, "nginx.service");
        assert_eq!(d.units[1].active, "inactive");
        assert!(d.units[2].failed_extra);
    }

    #[test]
    fn missing_tools_are_none() {
        let d = parse("##pm2\n#none\n##docker\n#none\n##end\n", &[]);
        assert!(d.pm2.is_none() && d.docker.is_none());
    }

    #[test]
    fn docker_permission_error() {
        let d = parse("##docker\npermission denied while trying to connect to the Docker daemon socket\n##end\n", &[]);
        assert!(d.docker_error.unwrap().contains("Gruppe docker"));
    }

    /// Das Skript läuft auch auf dem Testserver (ohne PM2 und Docker).
    #[tokio::test]
    async fn script_runs_on_test_server() {
        let Some(port) = crate::ssh::tests::port() else { return };
        let t = crate::ssh::Target { host: "127.0.0.1".into(), port, username: "tester".into(), auth: crate::ssh::tests::pw("Geheim-123!") };
        let h = ssh::connect(crate::ssh::tests::TestHost::new(true, vec![]), &t).await.unwrap();
        let mut ch = h.channel_open_session().await.unwrap();
        ch.exec(true, script(&["ssh".into()]).as_bytes()).await.unwrap();
        let mut out = Vec::new();
        while let Some(m) = ch.wait().await {
            match m {
                ChannelMsg::Data { data } => out.extend_from_slice(&data),
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        let d = parse(&String::from_utf8_lossy(&out), &["ssh".into()]);
        assert!(d.mem_total > 0 && d.cores >= 1 && d.cpu.is_some());
        assert!(!d.disks.is_empty());
    }
}

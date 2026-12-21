// SPDX-License-Identifier: GPL-3.0-only
//! Port-Weiterleitung: lokal (127.0.0.1:port zu Ziel hinter dem Server) und SOCKS5.
//! Jeder Tunnel hat eine eigene SSH-Verbindung.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use russh::client::Handle;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::commands_p3::target_for;
use crate::error::{AppError, AppResult};
use crate::session;
use crate::ssh::{self, Client, HostKeyQuestion, SessionHost};
use crate::state::AppState;
use crate::vault::{KnownHost, Tunnel};

/// Höchstzahl gleichzeitiger Verbindungen pro Tunnel (F-14). Mehr braucht kein Browser,
/// und ein Programm auf dem PC kann den Tunnel so nicht mit Verbindungen fluten.
const MAX_CONNS: usize = 256;
/// Zeit für den SOCKS5-Handshake (F-15). Ein Client, der nichts schickt, belegt nichts dauerhaft.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

pub struct TunHost {
    app: AppHandle,
    tunnel_id: String,
}

impl SessionHost for TunHost {
    fn status(&self, _state: &'static str) {}
    fn output(&self, _bytes: Vec<u8>) -> bool {
        true
    }
    fn known_host(&self, host: &str, port: u16) -> Result<Option<KnownHost>, ()> {
        session::known_host(&self.app, host, port)
    }
    async fn confirm_host_key(&self, q: HostKeyQuestion) -> bool {
        session::ask_host_key(&self.app, &format!("tunnel:{}", self.tunnel_id), q).await
    }
    fn save_known_host(&self, kh: KnownHost, expected: Option<&str>) -> bool {
        session::save_known_host(&self.app, kh, expected)
    }
    fn kex_negotiated(&self, host: &str, port: u16, info: &crate::ssh::KexInfo) {
        session::record_kex(&self.app, host, port, info);
    }
    fn authenticated(&self) {}
}

#[derive(Serialize, Clone)]
pub struct TunnelEvent {
    pub tunnel_id: String,
    pub server_id: String,
    /// starting | running | error | stopped
    pub state: &'static str,
    pub error: Option<String>,
    pub connections: usize,
}

struct Running {
    server_id: String,
    task: tauri::async_runtime::JoinHandle<()>,
    conns: Arc<AtomicUsize>,
}

fn running() -> &'static Mutex<HashMap<String, Running>> {
    static R: OnceLock<Mutex<HashMap<String, Running>>> = OnceLock::new();
    R.get_or_init(Default::default)
}

fn emit(app: &AppHandle, t: &str, s: &str, state: &'static str, error: Option<String>, connections: usize) {
    let _ = app.emit(
        "tunnel-event",
        TunnelEvent { tunnel_id: t.into(), server_id: s.into(), state, error, connections },
    );
}

type Conn = Arc<Handle<Client<TunHost>>>;

/// SSH-Verbindung des Tunnels. Wird bei Bedarf neu aufgebaut.
struct Link {
    app: AppHandle,
    tunnel_id: String,
    target: Arc<crate::creds::Creds>,
    conn: tokio::sync::Mutex<Option<Conn>>,
}

impl Link {
    async fn get(&self) -> Result<Conn, String> {
        let mut g = self.conn.lock().await;
        if let Some(c) = g.as_ref() {
            if !c.is_closed() {
                return Ok(c.clone());
            }
        }
        let host = Arc::new(TunHost { app: self.app.clone(), tunnel_id: self.tunnel_id.clone() });
        let target = self.target.get()?;
        let c = Arc::new(ssh::connect(host, &target).await?);
        *g = Some(c.clone());
        Ok(c)
    }
}

/// SOCKS5-Handshake mit Zeitlimit. Läuft die Zeit ab, gilt er als abgebrochen.
async fn socks_handshake_timed(s: &mut TcpStream, limit: Duration) -> std::io::Result<Option<(String, u16)>> {
    match tokio::time::timeout(limit, socks_handshake(s)).await {
        Ok(r) => r,
        Err(_) => Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "SOCKS5-Handshake: Zeitüberschreitung")),
    }
}

/// SOCKS5 ohne Anmeldung, nur CONNECT. Gibt Ziel-Host und Port zurück.
async fn socks_handshake(s: &mut TcpStream) -> std::io::Result<Option<(String, u16)>> {
    let mut head = [0u8; 2];
    s.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Ok(None);
    }
    let mut methods = vec![0u8; head[1] as usize];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xff]).await?;
        return Ok(None);
    }
    s.write_all(&[5, 0]).await?;
    let mut req = [0u8; 4];
    s.read_exact(&mut req).await?;
    if req[1] != 1 {
        // Nur CONNECT
        s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Ok(None);
    }
    let host = match req[3] {
        1 => {
            let mut a = [0u8; 4];
            s.read_exact(&mut a).await?;
            std::net::Ipv4Addr::from(a).to_string()
        }
        3 => {
            let mut len = [0u8; 1];
            s.read_exact(&mut len).await?;
            let mut name = vec![0u8; len[0] as usize];
            s.read_exact(&mut name).await?;
            String::from_utf8_lossy(&name).into_owned()
        }
        4 => {
            let mut a = [0u8; 16];
            s.read_exact(&mut a).await?;
            std::net::Ipv6Addr::from(a).to_string()
        }
        _ => {
            s.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            return Ok(None);
        }
    };
    let mut port = [0u8; 2];
    s.read_exact(&mut port).await?;
    Ok(Some((host, u16::from_be_bytes(port))))
}

async fn serve(link: Arc<Link>, t: Tunnel, mut sock: TcpStream) -> Result<(), String> {
    let peer = sock.peer_addr().map(|a| a.port()).unwrap_or(0) as u32;
    let socks = t.kind == "socks";
    let (host, port) = if socks {
        match socks_handshake_timed(&mut sock, HANDSHAKE_TIMEOUT).await.map_err(|e| e.to_string())? {
            Some(x) => x,
            None => return Ok(()),
        }
    } else {
        (t.remote_host.clone(), t.remote_port)
    };
    let c = link.get().await?;
    let ch = match c.channel_open_direct_tcpip(host.clone(), port as u32, "127.0.0.1", peer).await {
        Ok(ch) => ch,
        Err(e) => {
            if socks {
                let _ = sock.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            }
            return Err(crate::i18n::trf("rust.tunnel.nicht_erreichbar", &[("target", format!("{host}:{port}")), ("err", ssh::ssh_err(e))]));
        }
    };
    if socks {
        sock.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.map_err(|e| e.to_string())?;
    }
    let mut stream = ch.into_stream();
    let _ = tokio::io::copy_bidirectional(&mut sock, &mut stream).await;
    Ok(())
}

async fn run_tunnel(app: AppHandle, server_id: String, t: Tunnel, listener: TcpListener, link: Arc<Link>, conns: Arc<AtomicUsize>) {
    emit(&app, &t.id, &server_id, "starting", None, 0);
    // Erst verbinden, damit Fehler (Login, Host-Key) sofort sichtbar sind
    if let Err(e) = link.get().await {
        emit(&app, &t.id, &server_id, "error", Some(e), 0);
        running().lock().unwrap().remove(&t.id);
        return;
    }
    emit(&app, &t.id, &server_id, "running", None, 0);
    accept_loop(listener, MAX_CONNS, move |sock| {
        let (app2, sid, t2, link2, c2) = (app.clone(), server_id.clone(), t.clone(), link.clone(), conns.clone());
        async move {
            let n = c2.fetch_add(1, Ordering::SeqCst) + 1;
            emit(&app2, &t2.id, &sid, "running", None, n);
            let res = serve(link2, t2.clone(), sock).await;
            let n = c2.fetch_sub(1, Ordering::SeqCst) - 1;
            match res {
                Ok(()) => emit(&app2, &t2.id, &sid, "running", None, n),
                Err(e) => emit(&app2, &t2.id, &sid, "running", Some(e), n),
            }
        }
    })
    .await;
}

/// Nimmt Verbindungen an und bedient jede in einem eigenen Task.
///
/// Alle Verbindungs-Tasks liegen in einem `JoinSet`, der diesem Task gehört. Wird der Tunnel
/// gestoppt und dieser Task abgebrochen, bricht der `JoinSet` beim Aufräumen jede offene
/// Weiterleitung mit ab (F-03). Über `max` hinaus werden neue Verbindungen sofort geschlossen (F-14).
async fn accept_loop<F, Fut>(listener: TcpListener, max: usize, mut handle: F)
where
    F: FnMut(TcpStream) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut set = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            r = listener.accept() => {
                let Ok((sock, _)) = r else {
                    // z. B. keine freien Handles mehr: kurz warten statt Dauerschleife
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                while set.try_join_next().is_some() {}
                if set.len() >= max {
                    drop(sock);
                    continue;
                }
                let _ = sock.set_nodelay(true);
                set.spawn(handle(sock));
            }
            Some(_) = set.join_next(), if !set.is_empty() => {}
        }
    }
}

#[tauri::command]
pub async fn tunnel_start(app: AppHandle, server_id: String, tunnel_id: String) -> AppResult<()> {
    let state = app.state::<AppState>();
    state.touch();
    if running().lock().unwrap().contains_key(&tunnel_id) {
        return Ok(());
    }
    let (target, t) = {
        let v = state.vault.lock().unwrap();
        let d = v.data()?;
        let (target, s) = target_for(d, &server_id)?;
        let t = s
            .tunnels
            .iter()
            .find(|t| t.id == tunnel_id)
            .cloned()
            .ok_or_else(|| AppError::NotFound(crate::i18n::tr("rust.what.tunnel")))?;
        (target, t)
    };
    // Port zuerst belegen, damit "schon belegt" sofort auffällt
    let listener = TcpListener::bind(("127.0.0.1", t.local_port)).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AddrInUse || e.kind() == std::io::ErrorKind::PermissionDenied {
            AppError::Invalid(crate::i18n::trf("rust.tunnel.port_belegt", &[("port", t.local_port.to_string())]))
        } else {
            AppError::Invalid(format!("Port {}: {e}", t.local_port))
        }
    })?;
    let target = crate::creds::Creds::from_vault(&app, &server_id, target);
    let link = Arc::new(Link { app: app.clone(), tunnel_id: t.id.clone(), target, conn: Default::default() });
    let conns = Arc::new(AtomicUsize::new(0));
    let task = tauri::async_runtime::spawn(run_tunnel(app.clone(), server_id.clone(), t.clone(), listener, link, conns.clone()));
    running().lock().unwrap().insert(t.id.clone(), Running { server_id, task, conns });
    Ok(())
}

#[tauri::command]
pub fn tunnel_stop(app: AppHandle, tunnel_id: String) {
    if let Some(r) = running().lock().unwrap().remove(&tunnel_id) {
        r.task.abort();
        emit(&app, &tunnel_id, &r.server_id, "stopped", None, 0);
    }
}

#[derive(Serialize)]
pub struct ActiveTunnel {
    tunnel_id: String,
    server_id: String,
    connections: usize,
}

#[tauri::command]
pub fn tunnel_active() -> Vec<ActiveTunnel> {
    running()
        .lock()
        .unwrap()
        .iter()
        .map(|(id, r)| ActiveTunnel { tunnel_id: id.clone(), server_id: r.server_id.clone(), connections: r.conns.load(Ordering::SeqCst) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SOCKS5-Handshake mit Domainname.
    #[tokio::test]
    async fn socks_handshake_domain() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let client = tokio::spawn(async move {
            let mut c = TcpStream::connect(addr).await.unwrap();
            c.write_all(&[5, 1, 0]).await.unwrap();
            let mut r = [0u8; 2];
            c.read_exact(&mut r).await.unwrap();
            assert_eq!(r, [5, 0]);
            let name = b"example.org";
            let mut req = vec![5, 1, 0, 3, name.len() as u8];
            req.extend_from_slice(name);
            req.extend_from_slice(&443u16.to_be_bytes());
            c.write_all(&req).await.unwrap();
        });
        let (mut s, _) = l.accept().await.unwrap();
        let got = socks_handshake(&mut s).await.unwrap();
        client.await.unwrap();
        assert_eq!(got, Some(("example.org".to_string(), 443)));
    }

    /// F-15: Ein Client, der nach dem Verbinden nichts schickt, hält den Handshake nicht offen.
    #[tokio::test]
    async fn socks_handshake_times_out() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let _client = TcpStream::connect(addr).await.unwrap();
        let (mut s, _) = l.accept().await.unwrap();
        let t0 = std::time::Instant::now();
        let got = socks_handshake_timed(&mut s, Duration::from_millis(200)).await;
        assert!(got.is_err());
        assert!(t0.elapsed() < Duration::from_secs(2));
    }

    /// Verbindung, die der Handler offen hält, bis sie abgebrochen wird.
    async fn hold(mut sock: TcpStream) {
        let mut buf = [0u8; 1];
        let _ = sock.read(&mut buf).await;
        std::future::pending::<()>().await;
    }

    /// Wartet, bis die Gegenseite schließt (EOF oder Fehler). true = geschlossen.
    async fn closed(c: &mut TcpStream) -> bool {
        let mut buf = [0u8; 1];
        matches!(tokio::time::timeout(Duration::from_secs(3), c.read(&mut buf)).await, Ok(Ok(0)) | Ok(Err(_)))
    }

    /// F-03: Tunnel stoppen beendet auch bereits offene Verbindungen.
    #[tokio::test]
    async fn stopping_closes_open_connections() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let task = tokio::spawn(accept_loop(l, 8, hold));
        let mut a = TcpStream::connect(addr).await.unwrap();
        let mut b = TcpStream::connect(addr).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        task.abort();
        assert!(closed(&mut a).await, "erste Verbindung blieb offen");
        assert!(closed(&mut b).await, "zweite Verbindung blieb offen");
    }

    /// F-14: Über der Grenze wird eine neue Verbindung sofort geschlossen.
    #[tokio::test]
    async fn connection_limit() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let task = tokio::spawn(accept_loop(l, 2, hold));
        let _a = TcpStream::connect(addr).await.unwrap();
        let _b = TcpStream::connect(addr).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        let mut c = TcpStream::connect(addr).await.unwrap();
        assert!(closed(&mut c).await, "dritte Verbindung hätte abgelehnt werden müssen");
        task.abort();
    }

    /// Lokaler Tunnel über den Testserver zu dessen SSH-Port: Banner kommt durch.
    #[tokio::test]
    async fn local_forward_reaches_target() {
        let Some(port) = crate::ssh::tests::port() else { return };
        let target = crate::ssh::Target { host: "127.0.0.1".into(), port, username: "tester".into(), auth: crate::ssh::tests::pw("Geheim-123!") };
        let h = Arc::new(ssh::connect(crate::ssh::tests::TestHost::new(true, vec![]), &target).await.unwrap());
        let ch = h.channel_open_direct_tcpip("127.0.0.1", port as u32, "127.0.0.1", 1).await.unwrap();
        let mut st = ch.into_stream();
        let mut buf = [0u8; 7];
        st.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"SSH-2.0");
    }
}

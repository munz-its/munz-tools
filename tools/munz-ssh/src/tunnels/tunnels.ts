// SPDX-License-Identifier: GPL-3.0-only
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, type Server, type Tunnel, type TunnelEvent } from "../api";
import { logActivity, useStore } from "../store";
import { t } from "../i18n";

export interface TunState {
  state: TunnelEvent["state"];
  error: string | null;
  connections: number;
}

export const useTunnels = create<{ byId: Record<string, TunState> }>(() => ({ byId: {} }));

/** Automatisch gestartete Tunnel. Sie enden mit dem letzten Terminal ihres Servers. */
const autoStarted = new Set<string>();

function put(id: string, st: TunState | null) {
  useTunnels.setState((s) => {
    const byId = { ...s.byId };
    if (st) byId[id] = st;
    else delete byId[id];
    return { byId };
  });
}

export const isActive = (st: TunState | undefined) => !!st && (st.state === "running" || st.state === "starting");

export function tunnelAddress(tx: Tunnel): string {
  return `127.0.0.1:${tx.local_port}`;
}

export function tunnelTarget(tx: Tunnel): string {
  return tx.kind === "socks" ? "SOCKS5-Proxy" : `${tx.remote_host}:${tx.remote_port}`;
}

export function tunnelLabel(tx: Tunnel): string {
  return tx.name || (tx.kind === "socks" ? `SOCKS ${tx.local_port}` : `${tx.local_port} nach ${tunnelTarget(tx)}`);
}

export async function startTunnel(s: Server, tx: Tunnel, auto = false): Promise<boolean> {
  put(tx.id, { state: "starting", error: null, connections: 0 });
  try {
    await api.tunnelStart(s.id, tx.id);
    if (auto) autoStarted.add(tx.id);
    else autoStarted.delete(tx.id);
    return true;
  } catch (e) {
    put(tx.id, { state: "error", error: String(e).replace(/^Error: /, ""), connections: 0 });
    useStore.getState().toast(t("tunnels.tunnels.tunnel", {
      tunnelLabel: tunnelLabel(tx),
      replace: String(e).replace(/^Error: /, "")
    }), "error");
    return false;
  }
}

export async function stopTunnel(id: string) {
  autoStarted.delete(id);
  await api.tunnelStop(id).catch(() => {});
}

/** Server mit offenem Terminal (verbunden oder im Aufbau). */
function openServers(): { open: Set<string>; connected: Set<string> } {
  const open = new Set<string>();
  const connected = new Set<string>();
  for (const tx of useStore.getState().tabs) {
    if (tx.kind !== "terminal") continue;
    for (const p of tx.panes) {
      if (p.state === "connected") connected.add(p.serverId);
      if (p.state !== "closed" && p.state !== "error") open.add(p.serverId);
    }
  }
  return { open, connected };
}

let prevConnected = new Set<string>();

function syncAuto() {
  const st = useStore.getState();
  if (!st.library || !st.status?.unlocked) return;
  const { open, connected } = openServers();
  const tun = useTunnels.getState().byId;
  // Erstes verbundenes Terminal: automatische Tunnel starten
  for (const id of connected) {
    if (prevConnected.has(id)) continue;
    const server = st.library.servers.find((s) => s.id === id);
    for (const tx of server?.tunnels ?? []) {
      if (tx.auto && !isActive(tun[tx.id])) {
        void startTunnel(server!, tx, true).then((ok) => {
          if (ok) logActivity("tunnel", server!.id, t("tunnels.tunnels.tunnel_gestartet", {
            tunnelLabel: tunnelLabel(tx)
          }));
        });
      }
    }
  }
  prevConnected = connected;
  // Letztes Terminal zu: automatisch gestartete Tunnel beenden
  for (const tid of [...autoStarted]) {
    const sid = st.library.servers.find((s) => s.tunnels.some((tx) => tx.id === tid))?.id;
    if (!sid || !open.has(sid)) void stopTunnel(tid);
  }
}

/** Tunnel stoppen, die es nach dem Speichern nicht mehr gibt. */
function dropRemoved() {
  const lib = useStore.getState().library;
  if (!lib) return;
  const ids = new Set(lib.servers.flatMap((s) => s.tunnels.map((tx) => tx.id)));
  for (const [id, st] of Object.entries(useTunnels.getState().byId)) {
    if (!ids.has(id)) {
      if (isActive(st)) void stopTunnel(id);
      put(id, null);
    }
  }
}

let started = false;

export function initTunnels() {
  if (started) return;
  started = true;
  void listen<TunnelEvent>("tunnel-event", (e) => {
    const p = e.payload;
    if (p.state === "stopped") {
      autoStarted.delete(p.tunnel_id);
      put(p.tunnel_id, { state: "stopped", error: null, connections: 0 });
      return;
    }
    if (p.state === "error") {
      autoStarted.delete(p.tunnel_id);
      const tx = useStore.getState().library?.servers.flatMap((s) => s.tunnels).find((x) => x.id === p.tunnel_id);
      useStore.getState().toast(t("tunnels.tunnels.tunnel_2", {
        v: tx ? tunnelLabel(tx) : "",
        v2: p.error ?? t("tunnels.tunnels.fehler")
      }), "error");
    }
    put(p.tunnel_id, { state: p.state, error: p.error, connections: p.connections });
  });
  // Nach einem Neuladen der Oberfläche den Stand übernehmen
  void api
    .tunnelActive()
    .then((list) => list.forEach((a) => put(a.tunnel_id, { state: "running", error: null, connections: a.connections })))
    .catch(() => {});
  let lastTabs = useStore.getState().tabs;
  let lastLib = useStore.getState().library;
  useStore.subscribe((s) => {
    if (s.tabs !== lastTabs || s.library !== lastLib) {
      const libChanged = s.library !== lastLib;
      lastTabs = s.tabs;
      lastLib = s.library;
      if (libChanged) dropRemoved();
      syncAuto();
    }
  });
}

/** Automatische Tunnel, die enden, wenn diese Bereiche schließen. Für den Hinweis beim Schließen. */
export function endingTunnels(paneIds: string[]): string[] {
  const st = useStore.getState();
  const closing = new Set(paneIds);
  const servers = new Set<string>();
  const stillOpen = new Set<string>();
  for (const tx of st.tabs) {
    if (tx.kind !== "terminal") continue;
    for (const p of tx.panes) {
      if (p.state === "closed" || p.state === "error") continue;
      if (closing.has(p.id)) servers.add(p.serverId);
      else stillOpen.add(p.serverId);
    }
  }
  const tun = useTunnels.getState().byId;
  const out: string[] = [];
  for (const sid of servers) {
    if (stillOpen.has(sid)) continue;
    const s = st.library?.servers.find((x) => x.id === sid);
    for (const tx of s?.tunnels ?? []) if (autoStarted.has(tx.id) && isActive(tun[tx.id])) out.push(tunnelLabel(tx));
  }
  return out;
}

export function endingText(paneIds: string[]): string {
  const e = endingTunnels(paneIds);
  if (!e.length) return "";
  return e.length === 1 ? t("tunnels.tunnels.der_tunnel_endet_ebenfalls", {
    v: e[0]
  }) : t("tunnels.tunnels.die_tunnel_enden_ebenfalls", {
    join: e.join(", ")
  });
}

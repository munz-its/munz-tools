// SPDX-License-Identifier: GPL-3.0-only
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, type KexHost, type MonData, type MonEvent, type Server } from "../api";
import { t } from "../i18n";

export interface MonState {
  state: MonEvent["state"];
  error: string | null;
  data: MonData | null;
  /** Zeitpunkt der letzten erfolgreichen Abfrage (ms) */
  ts: number | null;
}

export const useMon = create<{ byId: Record<string, MonState> }>(() => ({ byId: {} }));

/** Schlüsseltausch pro Server (aus dem Tresor), für den Hinweis "Klassisch". */
export const useKex = create<{ list: KexHost[] }>(() => ({ list: [] }));

export function refreshKex() {
  api
    .kexHosts()
    .then((list) => useKex.setState({ list }))
    .catch(() => {});
}

export function kexOf(list: KexHost[], server: Server): KexHost | undefined {
  return list.find((k) => k.host.toLowerCase() === server.host.toLowerCase() && k.port === server.port);
}

let listening = false;

export function ensureMonListener() {
  if (listening) return;
  listening = true;
  void listen<MonEvent>("monitor-event", (e) => {
    const p = e.payload;
    const prev = useMon.getState().byId[p.server_id];
    const next: MonState =
      p.state === "ok"
        ? { state: "ok", error: null, data: p.data, ts: p.ts }
        : { state: p.state, error: p.error, data: prev?.data ?? null, ts: prev?.ts ?? null };
    useMon.setState((s) => ({ byId: { ...s.byId, [p.server_id]: next } }));
  });
}

export type Level = "warn" | "bad";
export interface Warning {
  level: Level;
  text: string;
}

export const pct = (used: number, total: number) => (total > 0 ? (used / total) * 100 : 0);

/** Auffälligkeiten eines Servers, schlimmste zuerst. */
export function warnings(d: MonData, server: Server, kex?: KexHost): Warning[] {
  const w: Warning[] = [];
  if (kex && !kex.pqc) w.push({ level: "warn", text: t("status.monitor.klassischer_schluesseltausch") });
  if (d.cpu !== null && d.cpu >= 90) w.push({ level: "warn", text: `CPU ${Math.round(d.cpu)} %` });
  const mem = pct(d.mem_used, d.mem_total);
  if (mem >= 90) w.push({ level: mem >= 97 ? "bad" : "warn", text: `RAM ${Math.round(mem)} %` });
  for (const disk of d.disks) {
    const p = pct(disk.used, disk.size);
    if (p >= 90) w.push({ level: p >= 97 ? "bad" : "warn", text: t("status.monitor.platte", {
      mount: disk.mount,
      round: Math.round(p)
    }) });
  }
  if (d.cores > 0 && d.load[0] > d.cores * 1.5) w.push({ level: "warn", text: t("status.monitor.last", {
    toFixed: d.load[0].toFixed(2)
  }) });
  for (const u of d.units) {
    if (u.active === "failed") w.push({ level: "bad", text: t("status.monitor.unit_failed", { name: unitName(u.id) }) });
    else if (!u.failed_extra && u.active !== "active" && server.systemd_units.length) w.push({ level: "warn", text: t("status.monitor.laeuft_nicht", {
      unitName: unitName(u.id)
    }) });
  }
  for (const p of d.pm2 ?? []) {
    if (p.status !== "online") w.push({ level: p.status === "errored" ? "bad" : "warn", text: `PM2 ${p.name}: ${p.status}` });
  }
  for (const c of d.docker ?? []) {
    if (/unhealthy/i.test(c.status)) w.push({ level: "bad", text: `${c.name}: unhealthy` });
    else if (c.state === "restarting") w.push({ level: "bad", text: t("status.monitor.startet_staendig_neu", {
      name: c.name
    }) });
    else if (c.state === "exited" && !/Exited \(0\)/.test(c.status)) w.push({ level: "warn", text: t("status.monitor.container_exited", { name: c.name }) });
  }
  return w.sort((a, b) => (a.level === b.level ? 0 : a.level === "bad" ? -1 : 1));
}

export const unitName = (id: string) => id.replace(/\.service$/, "");

export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const u = ["KB", "MB", "GB", "TB", "PB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 ? Math.round(v) : v.toFixed(1).replace(".", ",")} ${u[i]}`;
}

export function uptime(secs: number): string {
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (d > 0) return t("status.monitor.t_std", {
    d: d,
    h: h
  });
  if (h > 0) return t("status.monitor.std_min", {
    h: h,
    m: m
  });
  return t("status.monitor.min", {
    m: m
  });
}

export const num = (v: number, digits = 2) => v.toFixed(digits).replace(".", ",");

// SPDX-License-Identifier: GPL-3.0-only
import { openUrl as open } from "@tauri-apps/plugin-opener";
import { t, locale } from "./i18n";

export function openUrl(url: string) {
  if (/^https?:\/\//i.test(url)) void open(url);
}

export function relativeTime(ts: number | null): string {
  if (!ts) return t("util.noch_nie");
  const diff = Math.floor(Date.now() / 1000) - ts;
  if (diff < 60) return t("util.gerade_eben");
  if (diff < 3600) return t("util.vor_min", {
    floor: Math.floor(diff / 60)
  });
  if (diff < 86400) return t("util.vor_std", {
    floor: Math.floor(diff / 3600)
  });
  const days = Math.floor(diff / 86400);
  if (days === 1) return t("util.gestern");
  if (days < 30) return t("util.vor_tagen", {
    days: days
  });
  return new Date(ts * 1000).toLocaleDateString(locale());
}

/** Uhrzeit für heute, sonst "gestern" oder Datum. */
export function shortTime(ts: number): string {
  const d = new Date(ts * 1000);
  const now = new Date();
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86400000);
  if (diff === 0) return d.toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
  if (diff === 1) return t("util.gestern");
  return d.toLocaleDateString(locale(), { day: "2-digit", month: "2-digit" });
}

export function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
}

export function formatDate(ts: number): string {
  return new Date(ts * 1000).toLocaleDateString(locale(), { day: "2-digit", month: "2-digit", year: "numeric" });
}

/** Gedeckte Farben, die in allen drei Designs funktionieren. */
export const TAG_COLORS = ["#c98a6b", "#7fa9c9", "#9a9184", "#8cc37b", "#d9b866", "#c39ad6", "#86c2c2", "#e46d62"];

/**
 * Adresse großzügig lesen: "ssh -p 2222 root@host", "root@host:2222", "host:2222".
 * Gibt nur die Teile zurück, die erkannt wurden.
 */
export function parseAddress(raw: string): { host: string; username?: string; port?: number } {
  let s = raw.trim().replace(/^ssh\s+/i, "");
  let port: number | undefined;
  const p = s.match(/(?:^|\s)-p\s*(\d{1,5})(?:\s|$)/);
  if (p) {
    port = Number(p[1]);
    s = s.replace(p[0], " ").trim();
  }
  s = s.replace(/^ssh:\/\//i, "").split(/\s+/).pop() ?? "";
  let username: string | undefined;
  const at = s.lastIndexOf("@");
  if (at > 0) {
    username = s.slice(0, at);
    s = s.slice(at + 1);
  }
  const ipv6 = s.match(/^\[(.+)\](?::(\d{1,5}))?$/);
  if (ipv6) {
    s = ipv6[1];
    if (ipv6[2]) port = Number(ipv6[2]);
  } else {
    const hp = s.match(/^([^:]+):(\d{1,5})$/);
    if (hp) {
      s = hp[1];
      port = Number(hp[2]);
    }
  }
  if (port !== undefined && (port < 1 || port > 65535)) port = undefined;
  return { host: s.replace(/\/+$/, ""), username, port };
}

// SPDX-License-Identifier: GPL-3.0-only
// Platzhalter in Snippets: {{name}} oder {{name:Standardwert}}.
// Eingebaut und automatisch gefüllt: host, user, port, server, datum, uhrzeit, zeitstempel.
import type { Group, Server, Snippet } from "../api";
import { t } from "../i18n";

const RE = /\{\{\s*([A-Za-z_][\w-]*)\s*(?::([^}]*))?\}\}/g;

export const BUILTINS: { name: string; desc: string }[] = [
  { name: "host", desc: t("snippets.vars.adresse_des_servers") },
  { name: "user", desc: t("snippets.vars.benutzer") },
  { name: "port", desc: t("snippets.vars.port") },
  { name: "server", desc: t("snippets.vars.name_in_der_liste") },
  { name: "datum", desc: "2026-11-30" },
  { name: "uhrzeit", desc: "23:10:05" },
  { name: "zeitstempel", desc: "20261130-231005" },
];
const BUILTIN_NAMES = new Set(BUILTINS.map((b) => b.name));

export interface Var {
  name: string;
  def: string;
}

/** Eigene Platzhalter in der Reihenfolge ihres ersten Auftretens. */
export function parseVars(command: string): Var[] {
  const out: Var[] = [];
  for (const m of command.matchAll(RE)) {
    const name = m[1];
    if (BUILTIN_NAMES.has(name.toLowerCase())) continue;
    const ex = out.find((v) => v.name === name);
    if (ex) {
      if (!ex.def && m[2]) ex.def = m[2].trim();
    } else out.push({ name, def: (m[2] ?? "").trim() });
  }
  return out;
}

function pad(n: number) {
  return String(n).padStart(2, "0");
}

export function builtinValues(s: Server, now = new Date()): Record<string, string> {
  const datum = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
  const uhrzeit = `${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`;
  return {
    host: s.host,
    user: s.username,
    port: String(s.port),
    server: s.name,
    datum,
    uhrzeit,
    zeitstempel: `${datum.replace(/-/g, "")}-${uhrzeit.replace(/:/g, "")}`,
  };
}

/** Fertigen Befehl für einen Server bauen. */
export function resolve(command: string, values: Record<string, string>, server: Server, now = new Date()): string {
  const b = builtinValues(server, now);
  return command.replace(RE, (_m, name: string, def?: string) => {
    const lower = name.toLowerCase();
    if (BUILTIN_NAMES.has(lower)) return b[lower];
    return values[name] ?? (def ?? "").trim();
  });
}

/** Vorbelegung: letzter Wert für den Server, sonst zuletzt überhaupt, sonst Standard. */
export function prefill(sn: Snippet, serverId: string | null): Record<string, string> {
  const out: Record<string, string> = {};
  for (const v of parseVars(sn.command)) {
    out[v.name] = (serverId ? sn.values[serverId]?.[v.name] : undefined) ?? sn.values["*"]?.[v.name] ?? v.def;
  }
  return out;
}

/** Gilt das Snippet für diesen Server? */
export function appliesTo(sn: Snippet, s: Server): boolean {
  if (sn.scope.all) return true;
  if (sn.scope.server_ids.includes(s.id)) return true;
  return !!s.group_id && sn.scope.group_ids.includes(s.group_id);
}

export function scopeText(sn: Snippet, groups: Group[], servers: Server[]): string {
  if (sn.scope.all) return t("snippets.vars.alle_server");
  const parts: string[] = [];
  const gs = sn.scope.group_ids.map((id) => groups.find((g) => g.id === id)?.name).filter(Boolean);
  if (gs.length) parts.push(gs.length === 1 ? t("snippets.vars.gruppe", {
    v: gs[0]
  }) : t("snippets.vars.gruppen", {
    length: gs.length
  }));
  const ss = sn.scope.server_ids.map((id) => servers.find((x) => x.id === id)?.name).filter(Boolean);
  if (ss.length) parts.push(ss.length === 1 ? ss[0]! : t("snippets.vars.server", {
    length: ss.length
  }));
  return parts.length ? parts.join(", ") : t("snippets.vars.keinem_server_zugeordnet");
}

/** Text für das Terminal: Zeilenumbrüche als Enter, am Ende Enter. */
export function asTyped(cmd: string): string {
  return cmd.replace(/\r?\n/g, "\r") + "\r";
}

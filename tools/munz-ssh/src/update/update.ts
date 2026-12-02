// SPDX-License-Identifier: GPL-3.0-only
// Updates: Munz SSH fragt beim Start und alle 6 Stunden auf tools.munz-its.de nach einer neuen Version.
// Installiert wird erst nach Klick. Offene Verbindungen werden vorher abgefragt, dann lädt die App das
// signierte Setup, installiert es still und startet neu.
import { create } from "zustand";
import type { Update } from "@tauri-apps/plugin-updater";
import { useStore } from "../store";
import { isActive, useTunnels } from "../tunnels/tunnels";
import { useSyncs } from "../sync/syncs";
import { lang, t } from "../i18n";
import { useSftp } from "../sftp/state";

const CHECK_EVERY_MS = 6 * 3600 * 1000;

export type UpdatePhase =
  | { kind: "idle" }
  | { kind: "ready"; version: string; notes: string }
  | { kind: "loading"; version: string; percent: number }
  | { kind: "error"; version: string };

/** Ergebnis der letzten Prüfung, wird auf der Seite Updates angezeigt. */
export type CheckResult = { kind: "current" | "found" | "offline"; at: number } | null;

export const useUpdate = create<{ phase: UpdatePhase; checking: boolean; last: CheckResult }>(() => ({
  phase: { kind: "idle" },
  checking: false,
  last: null,
}));

let pending: Update | null = null;
let started = false;

/** Nur in der fertigen Windows-App, nicht im Entwicklungsmodus und nicht in den Tests. */
export const updatesAvailable = () => "__TAURI_INTERNALS__" in window && !import.meta.env.DEV;

/** Fragt nach einer neuen Version. Gibt zurück, ob eine gefunden wurde. */
export async function checkForUpdate(): Promise<boolean> {
  if (!updatesAvailable()) return false;
  const st = useUpdate.getState();
  if (st.checking || st.phase.kind === "loading") return st.phase.kind !== "idle";
  useUpdate.setState({ checking: true });
  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    const update = await check({ timeout: 30_000 });
    if (!update) {
      useUpdate.setState({ last: { kind: "current", at: Date.now() } });
      return false;
    }
    pending = update;
    useUpdate.setState({
      phase: { kind: "ready", version: update.version, notes: pickNotes(update.body ?? "") },
      last: { kind: "found", at: Date.now() },
    });
    return true;
  } catch (e) {
    useUpdate.setState({ last: { kind: "offline", at: Date.now() } });
    throw e;
  } finally {
    useUpdate.setState({ checking: false });
  }
}

/** Startet die regelmäßige Prüfung. Fehler (kein Netz) bleiben still, nächstes Mal erneut. */
export function startUpdateChecks() {
  if (started || !updatesAvailable()) return;
  started = true;
  // Abschaltbar unter Einstellungen → Updates
  const look = () => {
    if (useStore.getState().settings?.update_check === false) return;
    void checkForUpdate().catch(() => {});
  };
  look();
  setInterval(look, CHECK_EVERY_MS);
}

/**
 * Hinweise zur Version in der Sprache der App. Das Release enthält beide Teile unter
 * "## Deutsch" und "## English", ohne diese Überschriften gilt der ganze Text.
 */
export function pickNotes(body: string): string {
  const parts: Record<string, string> = {};
  let cur: string | null = null;
  for (const line of body.split(/\r?\n/)) {
    const h = line.match(/^##\s+(Deutsch|English)\s*$/i);
    if (h) {
      cur = h[1].toLowerCase() === "deutsch" ? "de" : "en";
      parts[cur] = "";
    } else if (/^##\s/.test(line)) cur = null;
    else if (cur) parts[cur] += line + "\n";
  }
  const text = parts[lang()] ?? parts.de ?? parts.en ?? body;
  return text.trim().slice(0, 600);
}

/** Laufende Übertragungen und Mitschnitte, für einen genaueren Hinweis vor dem Neustart. */
export function runningWork(): { transfers: number; recordings: number } {
  const transfers = Object.values(useSftp.getState().tabs).reduce((n, x) => n + (x.progress ? x.progress.running + x.progress.queued : 0), 0);
  const recordings = useStore
    .getState()
    .tabs.flatMap((x) => (x.kind === "terminal" ? x.panes : []))
    .filter((p) => !!p.log).length;
  return { transfers, recordings };
}

/** Wie viele Verbindungen beim Neustart getrennt würden. */
export function openConnections(): number {
  const tabs = useStore.getState().tabs.filter((t) => t.kind === "terminal" || t.kind === "sftp").length;
  const tunnels = Object.values(useTunnels.getState().byId).filter(isActive).length;
  const syncs = Object.values(useSyncs.getState().byId).filter((s) => s.auto_active || s.state === "connecting" || s.state === "scanning" || s.state === "syncing").length;
  return tabs + tunnels + syncs;
}

export async function installUpdate() {
  const phase = useUpdate.getState().phase;
  if (!pending || (phase.kind !== "ready" && phase.kind !== "error")) return;
  const version = phase.version;
  const open = openConnections();
  const work = runningWork();
  if (open > 0) {
    const extra = [
      work.transfers ? t("update.update.transfers_running", { n: work.transfers }) : "",
      work.recordings ? t("update.update.recordings_running", { n: work.recordings }) : "",
    ].filter(Boolean).join(" ");
    const ok = await useStore.getState().confirm({
      title: t("update.update.auf_version_aktualisieren", {
        version: version
      }),
      text:
        (open === 1
          ? t("update.update.eine_verbindung_ist_offen_sie")
          : t("update.update.verbindungen_sind_offen_sie_werden", {
          open: open
        })) + (extra ? " " + extra : ""),
      confirmLabel: t("update.update.jetzt_aktualisieren"),
    });
    if (!ok) return;
  }
  let total = 0;
  let done = 0;
  useUpdate.setState({ phase: { kind: "loading", version, percent: 0 } });
  try {
    await pending.downloadAndInstall((e) => {
      if (e.event === "Started") total = e.data.contentLength ?? 0;
      if (e.event === "Progress") {
        done += e.data.chunkLength;
        const percent = total ? Math.min(100, Math.round((done / total) * 100)) : 0;
        useUpdate.setState({ phase: { kind: "loading", version, percent } });
      }
    });
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  } catch {
    useUpdate.setState({ phase: { kind: "error", version } });
  }
}

export function dismissUpdate() {
  useUpdate.setState({ phase: { kind: "idle" } });
}

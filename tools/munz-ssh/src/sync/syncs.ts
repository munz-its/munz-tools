// SPDX-License-Identifier: GPL-3.0-only
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, type SyncDef, type SyncStatus } from "../api";
import { useStore } from "../store";
import { t } from "../i18n";

export const useSyncs = create<{ byId: Record<string, SyncStatus> }>(() => ({ byId: {} }));

export const DIRECTION_TEXT: Record<SyncDef["direction"], string> = {
  both: t("sync.syncs.beide_richtungen"),
  up: t("sync.syncs.nur_hochladen"),
  down: t("sync.syncs.nur_herunterladen"),
};

export const busy = (s: SyncStatus | undefined) =>
  !!s && (s.state === "connecting" || s.state === "scanning" || s.state === "syncing");

export function intervalText(secs: number): string {
  if (secs < 60) return t("sync.syncs.alle_sekunden", {
    secs: secs
  });
  if (secs === 60) return t("sync.syncs.jede_minute");
  if (secs < 3600) return t("sync.syncs.alle_minuten", {
    round: Math.round(secs / 60)
  });
  return t("sync.syncs.jede_stunde");
}

function put(s: SyncStatus) {
  const prev = useSyncs.getState().byId[s.sync_id];
  useSyncs.setState((x) => ({ byId: { ...x.byId, [s.sync_id]: s } }));
  // Neue offene Punkte aus einem automatischen Lauf melden
  const before = new Set(prev?.pending.map((p) => p.key) ?? []);
  const fresh = s.pending.filter((p) => !before.has(p.key));
  if (prev && fresh.length && s.state === "idle") {
    const def = useStore.getState().library?.syncs.find((d) => d.id === s.sync_id);
    const n = s.pending.length;
    useStore.getState().toast(t("sync.syncs.sync_zum_pruefen", {
      v: def?.name ?? "",
      v2: n === 1 ? t("sync.syncs.t_1_offener_punkt") : t("sync.syncs.offene_punkte", {
        n: n
      })
    }), "info");
  }
  if (prev && prev.state !== "error" && s.state === "error" && s.error) {
    const def = useStore.getState().library?.syncs.find((d) => d.id === s.sync_id);
    useStore.getState().toast(t("sync.syncs.sync", {
      v: def?.name ?? "",
      error: s.error
    }), "error");
  }
}

let started = false;

/** Nach dem Entsperren: Stand holen, automatische Syncs starten. */
export function initSyncs() {
  if (!started) {
    started = true;
    void listen<SyncStatus>("sync-event", (e) => put(e.payload));
  }
  void api
    .syncStatus()
    .then((list) => {
      const byId: Record<string, SyncStatus> = {};
      for (const s of list) byId[s.sync_id] = s;
      useSyncs.setState({ byId });
    })
    .catch(() => {});
}

export function pendingTotal(byId: Record<string, SyncStatus>): number {
  return Object.values(byId).reduce((n, s) => n + s.pending.length, 0);
}

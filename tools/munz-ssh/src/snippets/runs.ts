// SPDX-License-Identifier: GPL-3.0-only
// Ausführungen von Snippets im Hintergrund, nur für diese Sitzung der App.
import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, type ExecEvent } from "../api";
import { logActivity, serverById, useStore } from "../store";
import { t } from "../i18n";

export type ItemState = "queued" | "connecting" | "hostkey" | "authenticating" | "running" | "done" | "failed" | "canceled";

export interface RunItem {
  serverId: string;
  name: string;
  command: string;
  state: ItemState;
  output: string;
  exitCode: number | null;
  error: string | null;
  ms: number;
}

export interface Run {
  id: string;
  snippetId: string;
  snippetName: string;
  started: number;
  items: RunItem[];
}

interface RunStore {
  runs: Run[];
  open: string | null;
  set: (p: Partial<RunStore>) => void;
}

export const useRuns = create<RunStore>((set) => ({ runs: [], open: null, set: (p) => set(p) }));

export const isFinished = (s: ItemState) => s === "done" || s === "failed" || s === "canceled";
export const isOk = (i: RunItem) => i.state === "done" && i.exitCode === 0;

let listening: Promise<unknown> | null = null;
function ensureListener() {
  listening ??= listen<ExecEvent>("exec-event", (e) => apply(e.payload));
  return listening;
}

function apply(ev: ExecEvent) {
  const st = useRuns.getState();
  const run = st.runs.find((r) => r.id === ev.run_id);
  if (!run) return;
  const items = run.items.map((it) => {
    if (it.serverId !== ev.server_id || isFinished(it.state)) return it;
    return {
      ...it,
      state: ev.state as ItemState,
      output: ev.output ? (it.output + ev.output).slice(-600_000) : it.output,
      exitCode: ev.exit_code ?? it.exitCode,
      error: ev.error ?? it.error,
      ms: ev.ms,
    };
  });
  const next = { ...run, items };
  st.set({ runs: st.runs.map((r) => (r.id === run.id ? next : r)) });
  const was = run.items.every((i) => isFinished(i.state));
  if (!was && items.every((i) => isFinished(i.state))) summarize(next);
}

function summarize(run: Run) {
  const ok = run.items.filter(isOk).length;
  const bad = run.items.length - ok;
  const where = run.items.length === 1 ? run.items[0].name : t("snippets.runs.servern", {
    length: run.items.length
  });
  const text = t("snippets.runs.snippet_auf", {
    snippetName: run.snippetName,
    where: where,
    v: bad ? t("snippets.runs.ok_mit_fehler", {
      ok: ok,
      bad: bad
    }) : ""
  });
  logActivity("snippet", run.items.length === 1 ? run.items[0].serverId : null, text);
  const st = useStore.getState();
  if (useRuns.getState().open !== run.id) {
    st.toast(bad ? `${text}.` : t("snippets.runs.snippet_fertig", {
      snippetName: run.snippetName
    }), bad ? "error" : "success");
  }
}

/** Befehle starten. `jobs` enthält den fertigen Befehl pro Server. */
export async function startRun(snippetId: string, snippetName: string, jobs: { serverId: string; command: string }[]) {
  await ensureListener();
  const id = crypto.randomUUID();
  const run: Run = {
    id,
    snippetId,
    snippetName,
    started: Date.now(),
    items: jobs.map((j) => ({
      serverId: j.serverId,
      name: serverById(j.serverId)?.name ?? t("snippets.runs.server"),
      command: j.command,
      state: "queued",
      output: "",
      exitCode: null,
      error: null,
      ms: 0,
    })),
  };
  const st = useRuns.getState();
  st.set({ runs: [run, ...st.runs].slice(0, 20), open: id });
  try {
    await api.execRun(
      id,
      jobs.map((j) => ({ server_id: j.serverId, command: j.command })),
    );
  } catch (e) {
    const msg = errorText(e);
    useRuns.getState().set({
      runs: useRuns.getState().runs.map((r) =>
        r.id === id ? { ...r, items: r.items.map((i) => ({ ...i, state: "failed", error: msg })) } : r,
      ),
    });
  }
  return id;
}

export async function cancelRun(id: string) {
  await api.execCancel(id).catch(() => {});
  const st = useRuns.getState();
  st.set({
    runs: st.runs.map((r) =>
      r.id === id
        ? { ...r, items: r.items.map((i) => (isFinished(i.state) ? i : { ...i, state: "canceled", error: t("snippets.runs.canceled") })) }
        : r,
    ),
  });
}

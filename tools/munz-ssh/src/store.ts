// SPDX-License-Identifier: GPL-3.0-only
import { create } from "zustand";
import {
  api,
  errorText,
  type Activity,
  type HostKeyPrompt,
  type KexEvent,
  type PqcWarning,
  type Library,
  type SessionState,
  type Server,
  type Settings,
  type VaultStatus,
} from "./api";
import { t } from "./i18n";

export type SettingsPage =
  | "general" | "security" | "terminal" | "files" | "status" | "backup" | "design" | "shortcuts" | "windows" | "updates" | "info";
export type View = "hosts" | "status" | "tunnels" | "sync" | "snippets" | "keys" | "known" | "settings";

export const VIEW_LABEL: Record<View, string> = {
  hosts: t("store.server"),
  status: t("store.status"),
  tunnels: t("store.tunnel"),
  sync: t("store.sync"),
  snippets: t("store.snippets"),
  keys: "SSH-Keys",
  known: t("store.bekannte_hosts"),
  settings: t("store.einstellungen"),
};

/** Ein Terminal-Bereich innerhalb eines Tabs. */
export interface Pane {
  id: string;
  serverId: string;
  title: string;
  state: SessionState;
  message: string | null;
  /** Zeitpunkt der letzten erfolgreichen Verbindung (ms). */
  since: number | null;
  cols: number;
  rows: number;
  /** Laufender Mitschnitt */
  log: { path: string; started: number } | null;
  /** Zuletzt gespeicherter Mitschnitt */
  savedLog: string | null;
  /** Ausgehandelter Schlüsseltausch der laufenden Verbindung */
  kex?: KexEvent | null;
}

/** Aufteilung eines Tabs: row = nebeneinander, col = untereinander. */
export type Layout =
  | { t: "pane"; id: string }
  | { t: "split"; id: string; dir: "row" | "col"; ratio: number; a: Layout; b: Layout };

export interface Tab {
  id: string;
  kind: "terminal" | "sftp";
  serverId: string;
  title: string;
  state: SessionState;
  message: string | null;
  since: number | null;
  /** Nur Terminal: Bereiche, Aufteilung, Fokus */
  panes: Pane[];
  layout: Layout | null;
  focus: string | null;
  /** Bereich mit offener Suche */
  search: string | null;
  /** Broadcast-Zeile: offen und ausgewählte Bereiche (null = Bereiche dieses Tabs) */
  broadcast: { open: boolean; targets: string[] | null };
}

export type PaletteState =
  | { mode: "all" }
  | { mode: "snippets"; paneId: string }
  | { mode: "split"; tabId: string; paneId: string; dir: "row" | "col" };

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  text: string;
  leaving: boolean;
}

export interface ConfirmRequest {
  title: string;
  text: string;
  confirmLabel: string;
  danger?: boolean;
  /** Liste, z. B. betroffene Server */
  details?: string[];
  /** Befehl, der ausgeführt wird */
  code?: string;
  resolve: (ok: boolean) => void;
}

/** Filter der Serverliste, geteilt zwischen Seitenleiste und Liste. */
export type HostFilter =
  | { kind: "all" }
  | { kind: "fav" }
  | { kind: "group"; id: string | null }
  | { kind: "tag"; id: string };

interface AppStore {
  status: VaultStatus | null;
  lockReason: string | null;
  everUnlocked: boolean;
  library: Library | null;
  settings: Settings | null;
  view: View;
  settingsPage: SettingsPage;
  activeTab: string | null;
  tabs: Tab[];
  hostPrompts: HostKeyPrompt[];
  /** Offene Warnungen zum klassischen Schlüsseltausch, eine pro Server */
  pqcWarnings: PqcWarning[];
  toasts: Toast[];
  /** `address`: vorbelegte Adresse für einen neuen Server, z. B. "root@host:2222" */
  editor: { serverId: string | null; address?: string } | null;
  palette: PaletteState | null;
  /** Snippet bearbeiten (id) oder neu ("") */
  snippetEditor: { id: string | null } | null;
  /** Sync anlegen oder bearbeiten, optional vorbelegt (aus dem SFTP-Fenster) */
  syncEditor: { id: string | null; serverId?: string; localDir?: string; remoteDir?: string } | null;
  /** Export oder Import offen */
  backup: "export" | "import" | null;
  migrate: "auto" | "manual" | null;
  /** Snippet ausführen */
  snippetRun: { snippetId: string; serverIds: string[] | null; paneId?: string } | null;
  keyImportOpen: boolean;
  tagsOpen: boolean;
  lastImportedKey: string | null;
  confirmReq: ConfirmRequest | null;
  filter: HostFilter;
  selected: string | null;
  /** Neue Gruppe wird gerade inline angelegt. */
  groupDraft: boolean;

  set: (p: Partial<AppStore>) => void;
  refreshStatus: () => Promise<void>;
  refreshLibrary: () => Promise<void>;
  toast: (text: string, kind?: Toast["kind"]) => void;
  fail: (e: unknown) => void;
  confirm: (r: Omit<ConfirmRequest, "resolve">) => Promise<boolean>;
}

let toastId = 1;

export const useStore = create<AppStore>((set, get) => ({
  status: null,
  lockReason: null,
  everUnlocked: false,
  library: null,
  settings: null,
  view: "hosts",
  settingsPage: "general",
  activeTab: null,
  tabs: [],
  hostPrompts: [],
  pqcWarnings: [],
  toasts: [],
  editor: null,
  palette: null,
  snippetEditor: null,
  syncEditor: null,
  backup: null,
  migrate: null,
  snippetRun: null,
  keyImportOpen: false,
  tagsOpen: false,
  lastImportedKey: null,
  confirmReq: null,
  filter: { kind: "all" },
  selected: null,
  groupDraft: false,

  set: (p) => set(p),

  refreshStatus: async () => {
    const status = await api.vaultStatus();
    set({ status });
  },

  refreshLibrary: async () => {
    try {
      const library = await api.libraryGet();
      set({ library });
    } catch (e) {
      get().fail(e);
    }
  },

  toast: (text, kind = "info") => {
    const id = toastId++;
    // Gleiche Meldung nicht doppelt stapeln
    const rest = get().toasts.filter((t) => t.text !== text);
    set({ toasts: [...rest.slice(-3), { id, kind, text, leaving: false }] });
    setTimeout(
      () => {
        set({ toasts: get().toasts.map((t) => (t.id === id ? { ...t, leaving: true } : t)) });
        setTimeout(() => set({ toasts: get().toasts.filter((t) => t.id !== id) }), 160);
      },
      kind === "error" ? 6500 : 2800,
    );
  },

  fail: (e) => {
    const text = errorText(e);
    get().toast(text, "error");
    void api.logWrite("error", text).catch(() => {});
  },

  confirm: (r) =>
    new Promise<boolean>((resolve) => {
      set({
        confirmReq: {
          ...r,
          resolve: (ok) => {
            set({ confirmReq: null });
            resolve(ok);
          },
        },
      });
    }),
}));

export function updateTab(id: string, patch: Partial<Tab>) {
  const { tabs, set } = useStore.getState();
  if (!tabs.some((t) => t.id === id)) return;
  set({ tabs: tabs.map((t) => (t.id === id ? { ...t, ...patch } : t)) });
}

export function serverById(id: string | null | undefined): Server | undefined {
  if (!id) return undefined;
  return useStore.getState().library?.servers.find((s) => s.id === id);
}

/** Server lokal ändern (sofortige Rückmeldung, die Daten kommen danach aus dem Tresor). */
export function patchServer(id: string, patch: Partial<Server>) {
  const st = useStore.getState();
  if (!st.library) return;
  st.set({ library: { ...st.library, servers: st.library.servers.map((s) => (s.id === id ? { ...s, ...patch } : s)) } });
}

/** Eintrag für "Zuletzt" schreiben und sofort anzeigen. */
export function logActivity(kind: Activity["kind"], serverId: string | null, text: string) {
  const st = useStore.getState();
  const entry: Activity = { ts: Math.floor(Date.now() / 1000), kind, server_id: serverId, text };
  // Gleicher Eintrag kurz hintereinander (z. B. neu verbinden) nur einmal
  const last = st.library?.activity[0];
  if (last && last.kind === kind && last.server_id === serverId && last.text === text && entry.ts - last.ts < 600) return;
  if (st.library) st.set({ library: { ...st.library, activity: [entry, ...st.library.activity].slice(0, 40) } });
  void api.activityAdd(kind, serverId, text).catch(() => {});
}

/** Verbindung zu Modulen, die erst bei Bedarf geladen werden. */
export const lazyHooks: {
  applyTerminalSettings: ((s: Settings) => void) | null;
  applyTerminalDesign: ((id: string) => void) | null;
} = { applyTerminalSettings: null, applyTerminalDesign: null };

/** Bereich und zugehörigen Tab finden. */
export function findPane(paneId: string): { tab: Tab; pane: Pane } | null {
  for (const tab of useStore.getState().tabs) {
    const pane = tab.panes.find((p) => p.id === paneId);
    if (pane) return { tab, pane };
  }
  return null;
}

export function updatePane(paneId: string, patch: Partial<Pane>) {
  const { tabs, set } = useStore.getState();
  let hit = false;
  const next = tabs.map((t) => {
    if (!t.panes.some((p) => p.id === paneId)) return t;
    hit = true;
    return { ...t, panes: t.panes.map((p) => (p.id === paneId ? { ...p, ...patch } : p)) };
  });
  if (hit) set({ tabs: next });
}

/** Zustand eines Terminal-Tabs aus seinen Bereichen. */
export function tabState(t: Tab): Tab["state"] {
  if (t.kind !== "terminal" || t.panes.length === 0) return t.state;
  const st = t.panes.map((p) => p.state);
  if (st.includes("error")) return "error";
  if (st.some((s) => s === "connecting" || s === "authenticating" || s === "hostkey")) return "connecting";
  if (st.every((s) => s === "connected")) return "connected";
  return st.includes("connected") ? "connected" : "closed";
}

/** Alle Terminal-Bereiche aller Tabs. */
export function allPanes(): { tab: Tab; pane: Pane }[] {
  return useStore.getState().tabs.flatMap((tab) => tab.panes.map((pane) => ({ tab, pane })));
}

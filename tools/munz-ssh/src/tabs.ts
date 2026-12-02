// SPDX-License-Identifier: GPL-3.0-only
// Tabs und Terminal-Bereiche öffnen, teilen und schließen.
// Terminal und SFTP werden erst bei Bedarf geladen.
import { serverById, useStore, type Layout, type Pane, type Tab } from "./store";
import { endingText } from "./tunnels/tunnels";
import { t } from "./i18n";

export const loadTerminals = () => import("./term/terminals");
export const loadSftp = () => import("./sftp/actions");

/** Höchstens so viele Bereiche pro Tab. */
export const MAX_PANES = 4;

function newPane(serverId: string): Pane | null {
  const server = serverById(serverId);
  if (!server) return null;
  return {
    id: crypto.randomUUID(),
    serverId,
    title: server.name,
    state: "connecting",
    message: null,
    since: null,
    cols: 0,
    rows: 0,
    log: null,
    savedLog: null,
  };
}

function baseTab(id: string, kind: Tab["kind"], serverId: string, title: string): Tab {
  return {
    id,
    kind,
    serverId,
    title,
    state: "connecting",
    message: null,
    since: null,
    panes: [],
    layout: null,
    focus: null,
    search: null,
    broadcast: { open: false, targets: null },
  };
}

function addTab(tab: Tab) {
  const st = useStore.getState();
  st.set({ tabs: [...st.tabs, tab], activeTab: tab.id });
}

export function openTerminal(serverId: string) {
  const st = useStore.getState();
  const pane = newPane(serverId);
  if (!pane || !st.settings) return;
  // Modul schon anstoßen, während React den Tab aufbaut
  void loadTerminals();
  const same = st.tabs.filter((t) => t.serverId === serverId && t.kind === "terminal").length;
  const title = same ? `${pane.title} (${same + 1})` : pane.title;
  addTab({ ...baseTab(crypto.randomUUID(), "terminal", serverId, title), panes: [pane], layout: { t: "pane", id: pane.id }, focus: pane.id });
}

export async function openSftp(serverId: string) {
  const server = serverById(serverId);
  if (!server) return;
  const m = await loadSftp();
  const tabId = crypto.randomUUID();
  m.initSftpTab(tabId, serverId);
  addTab(baseTab(tabId, "sftp", serverId, t("tabs.dateien", {
    name: server.name
  })));
  await m.startSftp(tabId);
}

// ---------------------------------------------------------------- Aufteilen

function replaceLeaf(l: Layout, paneId: string, f: (leaf: Layout) => Layout): Layout {
  if (l.t === "pane") return l.id === paneId ? f(l) : l;
  return { ...l, a: replaceLeaf(l.a, paneId, f), b: replaceLeaf(l.b, paneId, f) };
}

function removeLeaf(l: Layout, paneId: string): Layout | null {
  if (l.t === "pane") return l.id === paneId ? null : l;
  const a = removeLeaf(l.a, paneId);
  const b = removeLeaf(l.b, paneId);
  if (!a) return b;
  if (!b) return a;
  return { ...l, a, b };
}

export function leafIds(l: Layout | null): string[] {
  if (!l) return [];
  return l.t === "pane" ? [l.id] : [...leafIds(l.a), ...leafIds(l.b)];
}

function patchTab(tabId: string, f: (t: Tab) => Tab) {
  const st = useStore.getState();
  st.set({ tabs: st.tabs.map((t) => (t.id === tabId ? f(t) : t)) });
}

/** Bereich teilen. Ohne Server-Angabe öffnet sich derselbe Server noch einmal. */
export function splitPane(tabId: string, paneId: string, dir: "row" | "col", serverId?: string) {
  const st = useStore.getState();
  const tab = st.tabs.find((t) => t.id === tabId);
  const src = tab?.panes.find((p) => p.id === paneId);
  if (!tab || !src || !tab.layout) return;
  if (tab.panes.length >= MAX_PANES) {
    st.toast(t("tabs.hoechstens_bereiche_pro_tab", {
      MAX_PANES: MAX_PANES
    }));
    return;
  }
  const pane = newPane(serverId ?? src.serverId);
  if (!pane) return;
  void loadTerminals();
  patchTab(tabId, (t) => ({
    ...t,
    panes: [...t.panes, pane],
    layout: replaceLeaf(t.layout!, paneId, (leaf) => ({
      t: "split",
      id: crypto.randomUUID(),
      dir,
      ratio: 0.5,
      a: leaf,
      b: { t: "pane", id: pane.id },
    })),
    focus: pane.id,
    broadcast: t.broadcast,
  }));
  st.set({ activeTab: tabId });
}

/** Verhältnis einer Teilung ändern (0,15 bis 0,85). */
export function setRatio(tabId: string, splitId: string, ratio: number) {
  const r = Math.min(0.85, Math.max(0.15, ratio));
  const walk = (l: Layout): Layout => (l.t === "pane" ? l : l.id === splitId ? { ...l, ratio: r } : { ...l, a: walk(l.a), b: walk(l.b) });
  patchTab(tabId, (t) => (t.layout ? { ...t, layout: walk(t.layout) } : t));
}

export function focusPane(paneId: string) {
  const st = useStore.getState();
  const tab = st.tabs.find((t) => t.panes.some((p) => p.id === paneId));
  if (!tab) return;
  if (tab.focus !== paneId) patchTab(tab.id, (t) => ({ ...t, focus: paneId }));
  if (st.activeTab !== tab.id) st.set({ activeTab: tab.id });
  void loadTerminals().then((m) => m.getSession(paneId)?.focus());
}

/** Fokus mit Alt+Pfeil in die Richtung des nächsten Bereichs. */
export function moveFocus(dir: "left" | "right" | "up" | "down") {
  const st = useStore.getState();
  const tab = st.tabs.find((t) => t.id === st.activeTab);
  if (!tab || tab.panes.length < 2 || !tab.focus) return;
  const rect = (id: string) => document.querySelector(`[data-pane="${id}"]`)?.getBoundingClientRect();
  const cur = rect(tab.focus);
  if (!cur) return;
  const cx = cur.left + cur.width / 2;
  const cy = cur.top + cur.height / 2;
  let best: { id: string; d: number } | null = null;
  for (const p of tab.panes) {
    if (p.id === tab.focus) continue;
    const r = rect(p.id);
    if (!r) continue;
    const x = r.left + r.width / 2;
    const y = r.top + r.height / 2;
    const ok =
      (dir === "left" && r.right <= cur.left + 2) ||
      (dir === "right" && r.left >= cur.right - 2) ||
      (dir === "up" && r.bottom <= cur.top + 2) ||
      (dir === "down" && r.top >= cur.bottom - 2);
    if (!ok) continue;
    const d = Math.hypot(x - cx, y - cy);
    if (!best || d < best.d) best = { id: p.id, d };
  }
  if (best) focusPane(best.id);
}

/** Einzelnen Bereich schließen. Der letzte Bereich schließt den Tab. */
export async function closePane(paneId: string, ask = true) {
  const st = useStore.getState();
  const tab = st.tabs.find((t) => t.panes.some((p) => p.id === paneId));
  const pane = tab?.panes.find((p) => p.id === paneId);
  if (!tab || !pane) return;
  if (tab.panes.length === 1) return closeTab(tab.id, ask);
  const live = pane.state !== "closed" && pane.state !== "error";
  if (ask && live && st.settings?.confirm_close_tab) {
    const ok = await st.confirm({
      title: t("tabs.bereich_schliessen"),
      text: t("tabs.die_verbindung_zu_wird_getrennt", {
        title: pane.title,
        endingText: endingText([pane.id])
      }),
      confirmLabel: t("tabs.schliessen"),
    });
    if (!ok) return;
  }
  const m = await loadTerminals();
  m.disposeSession(paneId);
  patchTab(tab.id, (t) => {
    const panes = t.panes.filter((p) => p.id !== paneId);
    const layout = t.layout ? removeLeaf(t.layout, paneId) : null;
    const focus = t.focus === paneId ? (leafIds(layout)[0] ?? null) : t.focus;
    const targets = t.broadcast.targets?.filter((id) => id !== paneId) ?? null;
    return { ...t, panes, layout, focus, search: t.search === paneId ? null : t.search, broadcast: { ...t.broadcast, targets } };
  });
  const next = useStore.getState().tabs.find((t) => t.id === tab.id)?.focus;
  if (next) focusPane(next);
}

function removeTab(tabId: string) {
  const st = useStore.getState();
  const idx = st.tabs.findIndex((t) => t.id === tabId);
  if (idx < 0) return;
  const tabs = st.tabs
    .filter((t) => t.id !== tabId)
    // Broadcast-Ziele aus dem geschlossenen Tab entfernen
    .map((t) => {
      const gone = new Set(st.tabs[idx].panes.map((p) => p.id));
      const targets = t.broadcast.targets?.filter((id) => !gone.has(id)) ?? null;
      return targets === t.broadcast.targets ? t : { ...t, broadcast: { ...t.broadcast, targets } };
    });
  let active = st.activeTab;
  if (active === tabId) active = tabs.length ? tabs[Math.min(idx, tabs.length - 1)].id : null;
  st.set({ tabs, activeTab: active });
}

export async function closeTab(tabId: string, ask = true) {
  const st = useStore.getState();
  const tab = st.tabs.find((t) => t.id === tabId);
  if (!tab) return;
  if (tab.kind === "sftp") {
    const m = await loadSftp();
    if (!(await m.closeSftp(tabId))) return;
    removeTab(tabId);
    return;
  }
  const live = tab.panes.filter((p) => p.state !== "closed" && p.state !== "error");
  if (ask && live.length && st.settings?.confirm_close_tab) {
    const ok = await st.confirm({
      title: t("tabs.tab_schliessen"),
      text:
        (live.length === 1
          ? t("tabs.die_verbindung_zu_wird_getrennt_2", {
          title: live[0].title
        })
          : t("tabs.verbindungen_in_diesem_tab_werden", {
          length: live.length
        })) + endingText(live.map((p) => p.id)),
      confirmLabel: t("tabs.schliessen"),
    });
    if (!ok) return;
  }
  const m = await loadTerminals();
  tab.panes.forEach((p) => m.disposeSession(p.id));
  removeTab(tabId);
}

/** Zum nächsten oder vorherigen Tab wechseln (Startseite eingeschlossen). */
export function cycleTab(dir: 1 | -1) {
  const st = useStore.getState();
  const ids: (string | null)[] = [null, ...st.tabs.map((t) => t.id)];
  const i = ids.indexOf(st.activeTab);
  st.set({ activeTab: ids[(i + dir + ids.length) % ids.length] });
}

/** Titel eines Terminal-Tabs: Server des Bereichs im Fokus, dazu die Anzahl weiterer Bereiche. */
export function tabTitle(t: Tab): string {
  if (t.kind !== "terminal" || t.panes.length < 2) return t.title;
  const f = t.panes.find((p) => p.id === t.focus) ?? t.panes[0];
  return `${f.title} +${t.panes.length - 1}`;
}

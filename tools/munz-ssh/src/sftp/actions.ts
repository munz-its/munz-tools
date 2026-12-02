// SPDX-License-Identifier: GPL-3.0-only
// SFTP-Logik. Dieses Modul lädt erst beim ersten SFTP-Tab und meldet dann seine Events an.
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api, errorText, type Direction, type EditEvent, type SftpStatusEvent, type SourceSpec, type TransferProgress } from "../api";
import { logActivity, patchServer, serverById, updateTab, useStore } from "../store";
import { dropTargetAt } from "./drag";
import {
  emptyPanel,
  formatSize,
  getTab,
  joinPath,
  remoteParent,
  updatePanel,
  updateSftp,
  useSftp,
  type ConflictRequest,
  type Entry,
  type Side,
} from "./state";
import { t } from "../i18n";
import { hint } from "../shortcuts";

const toast = (tx: string, k?: "info" | "success" | "error") => useStore.getState().toast(tx, k);
const fail = (e: unknown) => useStore.getState().fail(e);

// ---------------------------------------------------------------- Tab

export function initSftpTab(tabId: string, serverId: string) {
  useSftp.getState().set({
    tabs: {
      ...useSftp.getState().tabs,
      [tabId]: {
        tabId,
        serverId,
        status: "connecting",
        message: null,
        home: "",
        local: emptyPanel(),
        remote: emptyPanel(),
        active: "remote",
        progress: null,
        transferOpen: true,
        dropTarget: null,
      },
    },
  });
}

export async function startSftp(tabId: string) {
  const st = useStore.getState();
  void loadPanel(tabId, "local", st.settings?.local_last_dir || "");
  await connectSftp(tabId);
}

export async function connectSftp(tabId: string) {
  const tab = getTab(tabId);
  if (!tab) return;
  updateSftp(tabId, { status: "connecting", message: null });
  updateTab(tabId, { state: "connecting", message: null });
  try {
    const r = await api.sftpOpen(tabId, tab.serverId);
    updateSftp(tabId, { status: "connected", home: r.home });
    updateTab(tabId, { state: "connected", since: Date.now() });
    patchServer(tab.serverId, { last_used: Math.floor(Date.now() / 1000) });
    const s = serverById(tab.serverId);
    if (s && !loggedTabs.has(tabId)) {
      loggedTabs.add(tabId);
      logActivity("sftp", s.id, t("sftp.actions.dateien", {
        name: s.name
      }));
    }
    await loadPanel(tabId, "remote", r.start);
  } catch (e) {
    updateSftp(tabId, { status: "error", message: errorText(e) });
    updateTab(tabId, { state: "error", message: errorText(e) });
  }
}
const loggedTabs = new Set<string>();

export async function closeSftp(tabId: string): Promise<boolean> {
  const busy = await api.transferBusy(tabId).catch(() => false);
  if (busy) {
    const ok = await useStore.getState().confirm({
      title: t("sftp.actions.uebertragungen_laufen_noch"),
      text: t("sftp.actions.beim_schliessen_brechen_alle_laufenden"),
      confirmLabel: t("sftp.actions.abbrechen_und_schliessen"),
      danger: true,
    });
    if (!ok) return false;
  }
  await api.sftpClose(tabId).catch(() => {});
  const st = useSftp.getState();
  const tabs = { ...st.tabs };
  delete tabs[tabId];
  st.set({ tabs, clipboard: st.clipboard?.tabId === tabId ? null : st.clipboard });
  loggedTabs.delete(tabId);
  return true;
}

// ---------------------------------------------------------------- Ordner laden

let saveDirTimer: number | undefined;

export async function loadPanel(tabId: string, side: Side, path: string, keepSelection = false) {
  updatePanel(tabId, side, { loading: true, error: null });
  try {
    if (side === "local") {
      const r = await api.localList(path);
      const old = getTab(tabId)?.local;
      updatePanel(tabId, "local", {
        path: r.path,
        parent: r.parent,
        entries: r.entries,
        loading: false,
        selected: keepSelection && old?.path === r.path ? old.selected : [],
        cursor: keepSelection && old?.path === r.path ? old.cursor : null,
      });
      // Zuletzt genutzten Ordner merken
      window.clearTimeout(saveDirTimer);
      saveDirTimer = window.setTimeout(async () => {
        const s = useStore.getState().settings;
        if (s && s.local_last_dir !== r.path) {
          const saved = await api.settingsSave({ ...s, local_last_dir: r.path }).catch(() => null);
          if (saved) useStore.getState().set({ settings: saved });
        }
      }, 800);
    } else {
      const r = await api.sftpList(tabId, path || ".");
      const old = getTab(tabId)?.remote;
      updatePanel(tabId, "remote", {
        path: r.path,
        parent: remoteParent(r.path),
        entries: r.entries,
        loading: false,
        selected: keepSelection && old?.path === r.path ? old.selected : [],
        cursor: keepSelection && old?.path === r.path ? old.cursor : null,
      });
    }
  } catch (e) {
    const msg = errorText(e);
    updatePanel(tabId, side, { loading: false, error: msg });
    if (side === "remote" && /Verbindung|verbunden/i.test(msg)) {
      updateSftp(tabId, { status: "error", message: msg });
    }
  }
}

export function refresh(tabId: string, side: Side) {
  const p = getTab(tabId)?.[side];
  if (p) void loadPanel(tabId, side, p.path, true);
}

export function goUp(tabId: string, side: Side) {
  const p = getTab(tabId)?.[side];
  if (p?.parent) void loadPanel(tabId, side, p.parent);
}

// ---------------------------------------------------------------- Auswahl

export function selectedEntries(tabId: string, side: Side): Entry[] {
  const p = getTab(tabId)?.[side];
  if (!p) return [];
  return p.entries.filter((e) => p.selected.includes(e.name));
}

export function isDirEntry(e: Entry) {
  return e.kind === "dir" || (e.kind === "link" && !!e.link_dir);
}

// ---------------------------------------------------------------- Übertragen

function askFolder(name: string, remaining: number) {
  return new Promise<{ recursive: boolean; forAll: boolean } | null>((resolve) => {
    useSftp.getState().set({
      folderReq: {
        name,
        remaining,
        resolve: (r) => {
          useSftp.getState().set({ folderReq: null });
          resolve(r);
        },
      },
    });
  });
}

function askConflict(req: Omit<ConflictRequest, "resolve">) {
  return new Promise<{ action: "overwrite" | "skip" | "rename"; forAll: boolean } | null>((resolve) => {
    useSftp.getState().set({
      conflictReq: {
        ...req,
        resolve: (r) => {
          useSftp.getState().set({ conflictReq: null });
          resolve(r);
        },
      },
    });
  });
}

/** Elemente von einer Seite in einen Ordner der anderen Seite übertragen. */
export async function transfer(
  tabId: string,
  direction: Direction,
  items: { path: string; name: string; isDir: boolean }[],
  dest: string,
) {
  if (items.length === 0) return;
  const tab = getTab(tabId);
  if (!tab || tab.status !== "connected") {
    toast(t("sftp.actions.keine_verbindung_zum_server"), "error");
    return;
  }
  // 1. Bei jedem Ordner fragen: mit oder ohne Unterordner
  const sources: SourceSpec[] = [];
  let folderChoice: boolean | null = null;
  const dirs = items.filter((i) => i.isDir);
  let dirIndex = 0;
  for (const it of items) {
    if (!it.isDir) {
      sources.push({ path: it.path, recursive: false });
      continue;
    }
    dirIndex++;
    let recursive = folderChoice;
    if (recursive === null) {
      const r = await askFolder(it.name, dirs.length - dirIndex);
      if (!r) return;
      recursive = r.recursive;
      if (r.forAll) folderChoice = r.recursive;
    }
    sources.push({ path: it.path, recursive });
  }

  // 2. Planen und Konflikte klären
  useSftp.getState().set({ busy: t("sftp.actions.bereite_uebertragung_vor") });
  let plan;
  try {
    plan = await api.transferPlan(tabId, direction, sources, dest);
  } catch (e) {
    useSftp.getState().set({ busy: null });
    fail(e);
    return;
  }
  useSftp.getState().set({ busy: null });
  if (plan.skipped.length) {
    const n = plan.skipped.length;
    const first = plan.skipped.slice(0, 3).join(" ");
    toast(t("sftp.actions.mit_unzulaessigem_namen_uebersprungen", {
      v: n === 1 ? t("sftp.actions.t_1_datei") : t("sftp.actions.dateien_3", {
        n: n
      }),
      first: first,
      v2: n > 3 ? " ..." : ""
    }), "error");
  }
  const decisions: Record<string, string> = {};
  let forAll: "overwrite" | "skip" | "rename" | null = null;
  for (let i = 0; i < plan.conflicts.length; i++) {
    const c = plan.conflicts[i];
    if (forAll) {
      decisions[c.file_id] = forAll;
      continue;
    }
    const r = await askConflict({ conflict: c, index: i + 1, total: plan.conflicts.length, direction });
    if (!r) {
      void api.transferDiscard(tabId, plan.batch_id);
      return;
    }
    decisions[c.file_id] = r.action;
    if (r.forAll) forAll = r.action;
  }
  if (plan.files === 0 && plan.dirs === 0) {
    void api.transferDiscard(tabId, plan.batch_id);
    toast(t("sftp.actions.nichts_zu_uebertragen"));
    return;
  }

  // 3. Starten
  try {
    await api.transferCommit(tabId, plan.batch_id, decisions);
    batches.set(plan.batch_id, { tabId, direction, serverId: tab.serverId });
    updateSftp(tabId, { transferOpen: true });
    if (plan.files === 0) refresh(tabId, direction === "up" ? "remote" : "local");
  } catch (e) {
    fail(e);
  }
}

/** Markierte Elemente der Seite auf die andere Seite übertragen. */
export function transferSelection(tabId: string, from: Side, destOverride?: string) {
  const tab = getTab(tabId);
  if (!tab) return;
  const to: Side = from === "local" ? "remote" : "local";
  const items = selectedEntries(tabId, from).map((e) => ({
    path: joinPath(from, tab[from].path, e.name),
    name: e.name,
    isDir: isDirEntry(e),
  }));
  void transfer(tabId, from === "local" ? "up" : "down", items, destOverride ?? tab[to].path);
}

// ---------------------------------------------------------------- Zwischenablage

export function copyToClipboard(tabId: string, side: Side) {
  const tab = getTab(tabId);
  if (!tab) return;
  const items = selectedEntries(tabId, side).map((e) => ({ path: joinPath(side, tab[side].path, e.name), isDir: isDirEntry(e) }));
  if (items.length === 0) return;
  useSftp.getState().set({ clipboard: { tabId, side, items } });
  toast(t("sftp.actions.kopiert_in_der_anderen_spalte", { key: hint("sftpPaste"),
    v: items.length === 1 ? t("sftp.actions.t_1_element") : t("sftp.actions.elemente_2", {
      length: items.length
    })
  }));
}

export function pasteFromClipboard(tabId: string, side: Side) {
  const clip = useSftp.getState().clipboard;
  const tab = getTab(tabId);
  if (!clip || !tab || clip.tabId !== tabId) return;
  if (clip.side === side) {
    toast(t("sftp.actions.einfuegen_geht_in_der_jeweils"));
    return;
  }
  const items = clip.items.map((i) => ({ ...i, name: i.path.split(/[\\/]/).pop() ?? i.path }));
  void transfer(tabId, side === "remote" ? "up" : "down", items, tab[side].path);
}

// ---------------------------------------------------------------- Dateiaktionen

export async function makeDir(tabId: string, side: Side, name: string) {
  const tab = getTab(tabId);
  if (!tab) return;
  const path = joinPath(side, tab[side].path, name);
  if (side === "local") await api.localMkdir(path);
  else await api.sftpMkdir(tabId, path);
  await loadPanel(tabId, side, tab[side].path);
  updatePanel(tabId, side, { selected: [name], cursor: name });
}

export async function makeFile(tabId: string, side: Side, name: string) {
  const tab = getTab(tabId);
  if (!tab) return;
  const path = joinPath(side, tab[side].path, name);
  if (side === "local") await api.localTouch(path);
  else await api.sftpTouch(tabId, path);
  await loadPanel(tabId, side, tab[side].path);
  updatePanel(tabId, side, { selected: [name], cursor: name });
}

export async function renameEntry(tabId: string, side: Side, from: string, to: string) {
  const tab = getTab(tabId);
  if (!tab || from === to) return;
  const a = joinPath(side, tab[side].path, from);
  const b = joinPath(side, tab[side].path, to);
  if (side === "local") await api.localRename(a, b);
  else await api.sftpRename(tabId, a, b);
  await loadPanel(tabId, side, tab[side].path);
  updatePanel(tabId, side, { selected: [to], cursor: to });
}

export async function deleteSelection(tabId: string, side: Side) {
  const tab = getTab(tabId);
  const items = selectedEntries(tabId, side);
  if (!tab || items.length === 0) return;
  const dirs = items.filter(isDirEntry).length;
  const what =
    items.length === 1 ? `"${items[0].name}"` : t("sftp.actions.elemente", {
      length: items.length,
      v: dirs ? t("sftp.actions.davon_ordner", {
        dirs: dirs
      }) : ""
    });
  const ok = await useStore.getState().confirm({
    title: t("sftp.actions.loeschen", {
      what: what
    }),
    text:
      side === "local"
        ? t("sftp.actions.die_elemente_landen_im_papierkorb")
        : t("sftp.actions.auf_dem_server_wird_endgueltig", {
        v: dirs ? t("sftp.actions.ordner_samt_inhalt") : ""
      }),
    confirmLabel: side === "local" ? t("sftp.actions.in_den_papierkorb") : t("sftp.actions.endgueltig_loeschen"),
    danger: true,
  });
  if (!ok) return;
  const paths = items.map((e) => joinPath(side, tab[side].path, e.name));
  try {
    useSftp.getState().set({ busy: t("sftp.actions.loesche") });
    if (side === "local") await api.localDelete(paths);
    else await api.sftpDelete(tabId, paths);
  } catch (e) {
    fail(e);
  } finally {
    useSftp.getState().set({ busy: null });
  }
  await loadPanel(tabId, side, tab[side].path);
}

export async function chmodSelection(tabId: string, mode: number) {
  const tab = getTab(tabId);
  const items = selectedEntries(tabId, "remote");
  if (!tab || items.length === 0) return;
  try {
    await api.sftpChmod(
      tabId,
      items.map((e) => joinPath("remote", tab.remote.path, e.name)),
      mode,
    );
    await loadPanel(tabId, "remote", tab.remote.path, true);
  } catch (e) {
    fail(e);
  }
}

export async function editInVsCode(tabId: string, name: string) {
  const tab = getTab(tabId);
  if (!tab) return;
  const path = joinPath("remote", tab.remote.path, name);
  try {
    useSftp.getState().set({ busy: t("sftp.actions.oeffne_in_vs_code", {
      name: name
    }) });
    await api.sftpEdit(tabId, path);
  } catch (e) {
    fail(e);
  } finally {
    useSftp.getState().set({ busy: null });
  }
}

// ---------------------------------------------------------------- Events

const batches = new Map<string, { tabId: string; direction: Direction; serverId: string }>();
const editLogged = new Map<string, number>();
const refreshTimers: Record<string, number> = {};

function refreshSoon(tabId: string) {
  window.clearTimeout(refreshTimers[tabId]);
  refreshTimers[tabId] = window.setTimeout(() => {
    refresh(tabId, "local");
    refresh(tabId, "remote");
  }, 400);
}

/** Fertige Stapel in "Zuletzt" eintragen. */
function logBatches(p: TransferProgress) {
  for (const [id, b] of batches) {
    if (b.tabId !== p.tab_id) continue;
    const jobs = p.jobs.filter((j) => j.batch === id);
    if (jobs.length === 0) continue;
    if (jobs.some((j) => j.state === "queued" || j.state === "running" || j.state === "verifying")) continue;
    batches.delete(id);
    const ok = jobs.filter((j) => j.state === "done");
    if (ok.length === 0) continue;
    const bytes = ok.reduce((n, j) => n + j.size, 0);
    const what = ok.length === 1 ? ok[0].name : t("sftp.actions.dateien_2", {
      length: ok.length
    });
    const where = serverById(b.serverId)?.name;
    logActivity(
      b.direction === "up" ? "upload" : "download",
      b.serverId,
      t(b.direction === "up" ? "sftp.actions.batch_up" : "sftp.actions.batch_down", { what, size: formatSize(bytes) }) + (where ? `, ${where}` : ""),
    );
  }
}

void listen<SftpStatusEvent>("sftp-status", (e) => {
  const { tab_id, state, message } = e.payload;
  updateSftp(tab_id, { status: state, message });
  updateTab(tab_id, { state: state === "error" ? "error" : state === "connected" ? "connected" : "connecting", message });
});

void listen<TransferProgress>("transfer-progress", (e) => {
  const p = e.payload;
  const prev = getTab(p.tab_id)?.progress;
  updateSftp(p.tab_id, { progress: p });
  const finished = p.done + p.failed + p.canceled;
  const prevFinished = prev ? prev.done + prev.failed + prev.canceled : 0;
  if (finished !== prevFinished) refreshSoon(p.tab_id);
  logBatches(p);
  if (prev && prev.running + prev.queued > 0 && p.running + p.queued === 0) {
    const st = useStore.getState();
    if (p.failed > prev.failed) {
      const n = p.failed - prev.failed;
      st.toast(t("sftp.actions.fehlgeschlagen_details_in_der_liste", {
        v: n === 1 ? t("sftp.actions.eine_uebertragung_ist") : t("sftp.actions.uebertragungen_sind", {
          n: n
        })
      }), "error");
    } else if (st.activeTab !== p.tab_id) {
      // Nur melden, wenn der Tab gerade nicht sichtbar ist
      st.toast(t("sftp.actions.uebertragung_abgeschlossen"), "success");
    }
  }
});

void listen<EditEvent>("edit-event", (e) => {
  const ev = e.payload;
  const name = ev.remote.split("/").pop() ?? ev.remote;
  const st = useStore.getState();
  if (ev.kind === "uploaded") {
    st.toast(t("sftp.actions.uploaded", { name }), "success");
    refreshSoon(ev.tab_id);
    const tab = getTab(ev.tab_id);
    const key = `${ev.tab_id}:${ev.remote}`;
    const last = editLogged.get(key) ?? 0;
    if (tab && Date.now() - last > 10 * 60_000) {
      editLogged.set(key, Date.now());
      logActivity("edit", tab.serverId, t("sftp.actions.in_vs_code_bearbeitet", {
        name: name
      }));
    }
  } else if (ev.kind === "error") st.toast(`${name}: ${ev.message}`, "error");
  else if (ev.kind === "conflict" && ev.request_id) {
    const s = useSftp.getState();
    s.set({ editConflicts: [...s.editConflicts, { tabId: ev.tab_id, remote: ev.remote, requestId: ev.request_id }] });
  }
});

// Dateien aus dem Windows-Explorer auf die Server-Spalte ziehen
void getCurrentWebview().onDragDropEvent((event) => {
  const pl = event.payload;
  const ids = Object.keys(useSftp.getState().tabs);
  if (pl.type === "leave") {
    ids.forEach((id) => updateSftp(id, { dropTarget: null }));
    return;
  }
  const ratio = window.devicePixelRatio || 1;
  const tx = dropTargetAt(pl.position.x / ratio, pl.position.y / ratio);
  ids.forEach((id) => updateSftp(id, { dropTarget: tx && tx.tabId === id && tx.side === "remote" ? "remote" : null }));
  if (pl.type !== "drop" || !tx) return;
  updateSftp(tx.tabId, { dropTarget: null });
  if (tx.side !== "remote") {
    toast(t("sftp.actions.zum_hochladen_auf_die_server"));
    return;
  }
  const tab = getTab(tx.tabId);
  if (!tab) return;
  void (async () => {
    const kinds = await api.localIsDir(pl.paths);
    const items = pl.paths.map((p, i) => ({ path: p, name: p.split(/[\\/]/).pop() ?? p, isDir: kinds[i] }));
    const dest = tx.dir ? `${tab.remote.path.replace(/\/$/, "")}/${tx.dir}` : tab.remote.path;
    await transfer(tx.tabId, "up", items, dest);
  })();
});

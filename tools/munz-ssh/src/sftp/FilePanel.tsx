// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useMemo, useRef, useState } from "react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Icon } from "../icons";
import { api } from "../api";
import { useStore } from "../store";
import { InlineName } from "../hosts/common";
import { ContextMenu, type MenuEntry, type MenuState } from "../overlays/Menu";
import {
  chmodSelection,
  copyToClipboard,
  deleteSelection,
  editInVsCode,
  goUp,
  isDirEntry,
  loadPanel,
  makeDir,
  makeFile,
  pasteFromClipboard,
  refresh,
  renameEntry,
  transferSelection,
} from "./actions";
import { beginDrag } from "./drag";
import {
  formatDateTime,
  formatSize,
  getTab,
  joinPath,
  modeString,
  updatePanel,
  updateSftp,
  useSftp,
  type Entry,
  type Side,
  type SortKey,
} from "./state";
import { t } from "../i18n";
import { withHint, hint, matchIn } from "../shortcuts";

const PARENT = "..";

export function FilePanel(props: { tabId: string; side: Side; title: string }) {
  const { tabId, side } = props;
  const panel = useSftp((s) => s.tabs[tabId]?.[side]);
  const active = useSftp((s) => s.tabs[tabId]?.active === side);
  const dropTarget = useSftp((s) => s.tabs[tabId]?.dropTarget === side);
  const home = useSftp((s) => s.tabs[tabId]?.home);
  const clipboard = useSftp((s) => s.clipboard);
  const settings = useStore((s) => s.settings);
  const setSettings = useStore((s) => s.set);
  const fail = useStore((s) => s.fail);
  const toast = useStore((s) => s.toast);
  const listRef = useRef<HTMLDivElement>(null);
  const pathRef = useRef<HTMLInputElement>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 400 });
  const [pathInput, setPathInput] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [edit, setEdit] = useState<null | { kind: "mkdir" | "touch" | "rename"; name?: string }>(null);

  const showHidden = settings?.sftp_show_hidden ?? true;
  const ROW_H = settings?.theme === "werkbank" ? 28 : 30;

  const rows = useMemo(() => {
    if (!panel) return [] as Entry[];
    let list = panel.entries.filter(
      (e) => !e.name.endsWith(".munz-part") && !e.name.endsWith(".mits-part") && (showHidden || !(("hidden" in e && e.hidden) || e.name.startsWith("."))),
    );
    const { key, asc } = panel.sort;
    const dir = asc ? 1 : -1;
    list = [...list].sort((a, b) => {
      const da = isDirEntry(a) ? 0 : 1;
      const db = isDirEntry(b) ? 0 : 1;
      if (da !== db) return da - db;
      let c = 0;
      if (key === "size") c = a.size - b.size;
      else if (key === "mtime") c = (a.mtime ?? 0) - (b.mtime ?? 0);
      else if (key === "mode") c = (a.mode ?? 0) - (b.mode ?? 0);
      if (c === 0) c = a.name.localeCompare(b.name, "de", { numeric: true, sensitivity: "base" });
      return c * dir;
    });
    return list;
  }, [panel?.entries, panel?.sort, showHidden]);

  const byName = useMemo(() => new Map(rows.map((r) => [r.name, r])), [rows]);

  const names = useMemo(() => {
    const n = rows.map((r) => r.name);
    return panel?.parent ? [PARENT, ...n] : n;
  }, [rows, panel?.parent]);

  useEffect(() => {
    const el = listRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setScroll((s) => ({ ...s, height: el.clientHeight })));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    listRef.current?.scrollTo({ top: 0 });
    // Lange Pfade: das Ende zeigen, dort steht der aktuelle Ordner
    const el = pathRef.current;
    if (el && document.activeElement !== el) el.scrollLeft = el.scrollWidth;
  }, [panel?.path]);

  if (!panel) return null;
  const tab = getTab(tabId)!;
  const connected = tab.status === "connected";
  const selected = new Set(panel.selected);
  const selEntries = rows.filter((r) => selected.has(r.name));
  const selBytes = selEntries.reduce((n, e) => n + (isDirEntry(e) ? 0 : e.size), 0);
  const nDirs = rows.filter(isDirEntry).length;

  const focusList = () => listRef.current?.focus();
  const setActive = () => {
    if (!active) updateSftp(tabId, { active: side });
  };
  const select = (sel: string[], cursor: string | null, anchor?: string | null) =>
    updatePanel(tabId, side, { selected: sel.filter((n) => n !== PARENT), cursor, anchor: anchor === undefined ? cursor : anchor });

  const open = (name: string) => {
    if (name === PARENT) return goUp(tabId, side);
    const e = byName.get(name);
    if (!e) return;
    if (isDirEntry(e)) void loadPanel(tabId, side, joinPath(side, panel.path, e.name));
    else if (connected) {
      select([name], name);
      setTimeout(() => transferSelection(tabId, side), 0);
    }
  };

  const clickRow = (e: React.MouseEvent, name: string) => {
    setActive();
    if (e.shiftKey && panel.anchor) {
      const a = names.indexOf(panel.anchor);
      const b = names.indexOf(name);
      if (a >= 0 && b >= 0) {
        const [lo, hi] = a < b ? [a, b] : [b, a];
        select(names.slice(lo, hi + 1), name, panel.anchor);
        return;
      }
    }
    if (e.ctrlKey) {
      select(selected.has(name) ? panel.selected.filter((n) => n !== name) : [...panel.selected, name], name);
      return;
    }
    if (!selected.has(name)) select([name], name);
  };

  const ensureVisible = (name: string) => {
    const i = names.indexOf(name);
    const el = listRef.current;
    if (i < 0 || !el) return;
    const top = i * ROW_H;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + ROW_H > el.scrollTop + el.clientHeight) el.scrollTop = top + ROW_H - el.clientHeight;
  };

  const moveCursor = (delta: number, extend: boolean) => {
    if (names.length === 0) return;
    let i = panel.cursor ? names.indexOf(panel.cursor) : -1;
    i = Math.max(0, Math.min(names.length - 1, i + delta));
    const name = names[i];
    if (extend && panel.anchor) {
      const a = names.indexOf(panel.anchor);
      const [lo, hi] = a < i ? [a, i] : [i, a];
      select(names.slice(lo, hi + 1), name, panel.anchor);
    } else {
      select([name], name);
    }
    ensureVisible(name);
  };

  const onKey = (e: React.KeyboardEvent) => {
    const k = e.key;
    const handled = () => {
      e.preventDefault();
      e.stopPropagation();
    };
    if (k === "ArrowDown") return handled(), moveCursor(1, e.shiftKey);
    if (k === "ArrowUp") return handled(), moveCursor(-1, e.shiftKey);
    if (k === "PageDown") return handled(), moveCursor(Math.floor(scroll.height / ROW_H), e.shiftKey);
    if (k === "PageUp") return handled(), moveCursor(-Math.floor(scroll.height / ROW_H), e.shiftKey);
    if (k === "Home") return handled(), moveCursor(-1e9, e.shiftKey);
    if (k === "End") return handled(), moveCursor(1e9, e.shiftKey);
    const id = matchIn(e, "sftp");
    if (id === "sftpOpen" && panel.cursor) {
      handled();
      if (panel.selected.length > 1) return transferSelection(tabId, side);
      return open(panel.cursor);
    }
    if (id === "sftpUp") return handled(), goUp(tabId, side);
    if (id === "sftpDelete" && panel.selected.length) return handled(), void deleteSelection(tabId, side);
    if (id === "sftpRename" && panel.selected.length === 1) return handled(), setEdit({ kind: "rename", name: panel.selected[0] });
    if (id === "sftpEdit" && side === "remote" && selEntries.length === 1 && !isDirEntry(selEntries[0]))
      return handled(), void editInVsCode(tabId, selEntries[0].name);
    if (id === "sftpNewFile") return handled(), setEdit({ kind: "touch" });
    if (id === "sftpTransfer" && panel.selected.length) return handled(), transferSelection(tabId, side);
    if (id === "sftpMkdir") return handled(), setEdit({ kind: "mkdir" });
    if (id === "sftpSelectAll") return handled(), select(rows.map((r) => r.name), panel.cursor, panel.anchor);
    if (id === "sftpCopy") return handled(), copyToClipboard(tabId, side);
    if (id === "sftpPaste") return handled(), pasteFromClipboard(tabId, side);
    if (id === "sftpRefresh") return handled(), refresh(tabId, side);
  };

  const copyPath = async (names: string[]) => {
    const paths = names.map((n) => joinPath(side, panel.path, n));
    await writeText(paths.join("\n"));
    toast(paths.length === 1 ? t("sftp.filePanel.pfad_kopiert") : t("sftp.filePanel.pfade_kopiert", {
      length: paths.length
    }), "success");
  };

  const openChmod = () => {
    const first = selEntries[0];
    useSftp.getState().set({
      chmodReq: {
        names: selEntries.map((e) => e.name),
        mode: first?.mode ?? 0o644,
        resolve: (mode) => {
          useSftp.getState().set({ chmodReq: null });
          if (mode !== null) void chmodSelection(tabId, mode);
        },
      },
    });
  };

  const rowMenu = (x: number, y: number) => {
    const items: MenuEntry[] = [];
    const one = selEntries.length === 1 ? selEntries[0] : null;
    if (one && isDirEntry(one)) items.push({ label: t("sftp.filePanel.oeffnen"), hint: hint("sftpOpen"), icon: "folder", onClick: () => open(one.name) });
    if (side === "remote" && one && !isDirEntry(one))
      items.push({ label: t("sftp.filePanel.in_vs_code_bearbeiten"), hint: hint("sftpEdit"), icon: "code", onClick: () => void editInVsCode(tabId, one.name) });
    if (connected)
      items.push({
        label: side === "local" ? t("sftp.filePanel.hochladen") : t("sftp.filePanel.herunterladen"),
        hint: hint("sftpTransfer"),
        icon: side === "local" ? "upload" : "download",
        onClick: () => transferSelection(tabId, side),
      });
    items.push("-");
    items.push({ label: t("sftp.filePanel.kopieren"), hint: hint("sftpCopy"), icon: "copy", onClick: () => copyToClipboard(tabId, side) });
    if (one) items.push({ label: t("sftp.filePanel.umbenennen"), hint: hint("sftpRename"), icon: "pencil", onClick: () => setEdit({ kind: "rename", name: one.name }) });
    if (side === "remote") items.push({ label: t("sftp.filePanel.rechte_aendern"), icon: "shield", onClick: openChmod });
    items.push({ label: t("sftp.filePanel.pfad_kopieren"), icon: "link", onClick: () => void copyPath(selEntries.map((e) => e.name)) });
    if (side === "local" && one)
      items.push({
        label: t("sftp.filePanel.im_explorer_zeigen"),
        icon: "folder",
        onClick: () => void revealItemInDir(joinPath("local", panel.path, one.name)).catch(fail),
      });
    items.push("-");
    items.push({
      label: side === "local" ? t("sftp.filePanel.in_den_papierkorb") : t("sftp.filePanel.loeschen"),
      hint: hint("sftpDelete"),
      icon: "trash",
      danger: true,
      onClick: () => void deleteSelection(tabId, side),
    });
    setMenu({ x, y, items });
  };

  const bgMenu = (x: number, y: number) => {
    const items: MenuEntry[] = [
      { label: t("sftp.filePanel.neuer_ordner"), hint: hint("sftpMkdir"), icon: "folderPlus", onClick: () => setEdit({ kind: "mkdir" }) },
      { label: t("sftp.filePanel.neue_datei"), hint: hint("sftpNewFile"), icon: "filePlus", onClick: () => setEdit({ kind: "touch" }) },
    ];
    if (clipboard && clipboard.tabId === tabId && clipboard.side !== side)
      items.push({ label: t("sftp.filePanel.einfuegen"), hint: hint("sftpPaste"), icon: "copy", onClick: () => pasteFromClipboard(tabId, side) });
    items.push("-", { label: t("sftp.filePanel.aktualisieren"), hint: hint("sftpRefresh"), icon: "refresh", onClick: () => refresh(tabId, side) });
    setMenu({ x, y, items });
  };

  const showPlaces = async (x: number, y: number) => {
    try {
      const p = await api.localPlaces();
      const items: MenuEntry[] = [
        { label: t("sftp.filePanel.benutzerordner"), icon: "home", onClick: () => void loadPanel(tabId, "local", p.home) },
        { label: t("sftp.filePanel.desktop"), icon: "folder", onClick: () => void loadPanel(tabId, "local", p.desktop) },
        { label: t("sftp.filePanel.downloads"), icon: "download", onClick: () => void loadPanel(tabId, "local", p.downloads) },
        "-",
        ...p.drives.map<MenuEntry>((d) => ({ label: d, icon: "drive", onClick: () => void loadPanel(tabId, "local", d) })),
      ];
      setMenu({ x, y, items });
    } catch (e) {
      fail(e);
    }
  };

  const endEdit = () => {
    setEdit(null);
    setTimeout(focusList, 0);
  };

  const commitEdit = async (name: string) => {
    const cur = edit;
    if (!cur) return;
    try {
      if (/[\\/]/.test(name)) throw new Error(t("sftp.filePanel.der_name_darf_keinen_schraegstrich"));
      if (cur.kind === "mkdir") await makeDir(tabId, side, name);
      else if (cur.kind === "touch") await makeFile(tabId, side, name);
      else if (cur.name) await renameEntry(tabId, side, cur.name, name);
    } catch (e) {
      fail(e);
    }
    endEdit();
  };

  const setSort = (key: SortKey) =>
    updatePanel(tabId, side, { sort: { key, asc: panel.sort.key === key ? !panel.sort.asc : true } });

  const toggleHidden = async () => {
    if (!settings) return;
    try {
      const s = await api.settingsSave({ ...settings, sftp_show_hidden: !showHidden });
      setSettings({ settings: s });
    } catch (e) {
      fail(e);
    }
  };

  // Sichtbarer Ausschnitt (virtuelle Liste)
  const first = Math.max(0, Math.floor(scroll.top / ROW_H) - 8);
  const last = Math.min(names.length, Math.ceil((scroll.top + scroll.height) / ROW_H) + 8);
  const sortIcon = (k: SortKey) =>
    panel.sort.key === k ? <Icon name={panel.sort.asc ? "up" : "down"} size={11} className="sort-i" /> : null;

  return (
    <div
      className={`fpanel ${active ? "active" : ""} ${dropTarget ? "drop" : ""}`}
      data-drop-side={side}
      data-tab={tabId}
      onMouseDown={setActive}
    >
      <div className="fp-bar">
        <span className="fp-title">{props.title}</span>
        <button className="ib sm" title={withHint(t("sftp.filePanel.eine_ebene_hoeher_ruecktaste"), "sftpUp")} aria-label={withHint(t("sftp.filePanel.eine_ebene_hoeher_ruecktaste"), "sftpUp")} onClick={() => goUp(tabId, side)} disabled={!panel.parent}>
          <Icon name="up" size={15} />
        </button>
        <button
          className="ib sm"
          title={side === "local" ? t("sftp.filePanel.orte_und_laufwerke") : "Home-Ordner"} aria-label={side === "local" ? t("sftp.filePanel.orte_und_laufwerke") : "Home-Ordner"}
          onClick={(e) => {
            if (side === "local") {
              const r = e.currentTarget.getBoundingClientRect();
              void showPlaces(r.left, r.bottom + 4);
            } else if (home) void loadPanel(tabId, "remote", home);
          }}
        >
          <Icon name={side === "local" ? "drive" : "home"} size={15} />
        </button>
        <input
          ref={pathRef}
          className="fp-path mono"
          value={pathInput ?? panel.path}
          spellCheck={false}
          aria-label={t("sftp.filePanel.pfad")}
          onFocus={(e) => {
            setPathInput(panel.path);
            e.currentTarget.select();
          }}
          onChange={(e) => setPathInput(e.target.value)}
          onBlur={(e) => {
            setPathInput(null);
            const el = e.currentTarget;
            requestAnimationFrame(() => (el.scrollLeft = el.scrollWidth));
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && pathInput) {
              void loadPanel(tabId, side, pathInput.trim());
              setPathInput(null);
              focusList();
            }
            if (e.key === "Escape") {
              setPathInput(null);
              focusList();
            }
          }}
        />
        <button className="ib sm" title={withHint(t("sftp.filePanel.aktualisieren_strg_r"), "sftpRefresh")} aria-label={withHint(t("sftp.filePanel.aktualisieren_strg_r"), "sftpRefresh")} onClick={() => refresh(tabId, side)}>
          <Icon name="refresh" size={15} className={panel.loading ? "spin" : ""} />
        </button>
        <button className="ib sm" title={withHint(t("sftp.filePanel.neuer_ordner_f7"), "sftpMkdir")} aria-label={withHint(t("sftp.filePanel.neuer_ordner_f7"), "sftpMkdir")} onClick={() => setEdit({ kind: "mkdir" })}>
          <Icon name="folderPlus" size={15} />
        </button>
        <button className="ib sm" title={withHint(t("sftp.filePanel.neue_datei_umschalt_f4"), "sftpNewFile")} aria-label={withHint(t("sftp.filePanel.neue_datei_umschalt_f4"), "sftpNewFile")} onClick={() => setEdit({ kind: "touch" })}>
          <Icon name="filePlus" size={15} />
        </button>
        {side === "remote" && (
          <button
            className="ib sm"
            title={t("sftp.filePanel.diese_beiden_ordner_synchronisieren")} aria-label={t("sftp.filePanel.diese_beiden_ordner_synchronisieren")}
            disabled={!connected}
            data-action="sftp-sync"
            onClick={() => {
              const t = useSftp.getState().tabs[tabId];
              if (!t) return;
              const existing = useStore
                .getState()
                .library?.syncs.find((d) => d.server_id === t.serverId && d.local_dir === t.local.path && d.remote_dir === t.remote.path);
              useStore.getState().set({
                syncEditor: existing
                  ? { id: existing.id }
                  : { id: null, serverId: t.serverId, localDir: t.local.path, remoteDir: t.remote.path },
              });
            }}
          >
            <Icon name="sync" size={15} />
          </button>
        )}
        <button
          className={`ib sm ${showHidden ? "" : "on"}`}
          title={showHidden ? t("sftp.filePanel.versteckte_dateien_ausblenden") : t("sftp.filePanel.versteckte_dateien_anzeigen")} aria-label={showHidden ? t("sftp.filePanel.versteckte_dateien_ausblenden") : t("sftp.filePanel.versteckte_dateien_anzeigen")}
          onClick={() => void toggleHidden()}
        >
          <Icon name={showHidden ? "eye" : "eyeOff"} size={15} />
        </button>
        <button
          className="btn sm sec fp-go"
          disabled={!connected || panel.selected.length === 0}
          onClick={() => transferSelection(tabId, side)}
          title={side === "local" ? withHint(t("sftp.filePanel.markierte_hochladen_f5"), "sftpTransfer") : withHint(t("sftp.filePanel.markierte_herunterladen_f5"), "sftpTransfer")} aria-label={side === "local" ? withHint(t("sftp.filePanel.markierte_hochladen_f5"), "sftpTransfer") : withHint(t("sftp.filePanel.markierte_herunterladen_f5"), "sftpTransfer")}
          data-action={side === "local" ? "upload" : "download"}
        >
          <Icon name={side === "local" ? "upload" : "download"} size={14} />
          {side === "local" ? t("sftp.filePanel.hochladen") : t("sftp.filePanel.herunterladen")}
        </button>
      </div>

      <div className={`fp-head ${side}`}>
        <button onClick={() => setSort("name")}>{t("sftp.filePanel.name")}{" "}{sortIcon("name")}
        </button>
        <button onClick={() => setSort("size")} className="r">{t("sftp.filePanel.groesse")}{" "}{sortIcon("size")}
        </button>
        <button onClick={() => setSort("mtime")}>{t("sftp.filePanel.geaendert")}{" "}{sortIcon("mtime")}
        </button>
        {side === "remote" && (
          <button onClick={() => setSort("mode")}>{t("sftp.filePanel.rechte")}{" "}{sortIcon("mode")}
          </button>
        )}
      </div>

      <div
        className="fp-list"
        ref={listRef}
        tabIndex={0}
        onKeyDown={onKey}
        onScroll={(e) => setScroll({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}
        onMouseDown={(e) => {
          if (e.target === e.currentTarget) select([], null);
        }}
        onContextMenu={(e) => {
          if ((e.target as HTMLElement).closest(".frow")) return;
          e.preventDefault();
          setActive();
          select([], null);
          bgMenu(e.clientX, e.clientY);
        }}
      >
        {edit && edit.kind !== "rename" && (
          <div className="frow new">
            <span className="c-name">
              <Icon name={edit.kind === "mkdir" ? "folder" : "file"} size={15} className={`ico ${edit.kind === "mkdir" ? "dir" : ""}`} />
              <InlineName
                placeholder={edit.kind === "mkdir" ? t("sftp.filePanel.name_des_ordners") : t("sftp.filePanel.name_der_datei")}
                onSubmit={(name) => commitEdit(name)}
                onCancel={endEdit}
              />
            </span>
          </div>
        )}
        {panel.error ? (
          <div className="fp-empty error">{panel.error}</div>
        ) : !panel.loading && names.length === 0 && !edit ? (
          <div className="fp-empty">{t("sftp.filePanel.der_ordner_ist_leer")}</div>
        ) : (
          <div style={{ height: names.length * ROW_H, position: "relative" }}>
            {names.slice(first, last).map((name, i) => {
              const idx = first + i;
              if (name === PARENT) {
                return (
                  <div
                    key="..parent"
                    className={`frow ${panel.cursor === PARENT ? "cursor" : ""}`}
                    style={{ top: idx * ROW_H }}
                    onMouseDown={() => select([], PARENT)}
                    onDoubleClick={() => goUp(tabId, side)}
                  >
                    <span className="c-name">
                      <Icon name="up" size={14} className="ico dir" />
                      <span className="nm">..</span>
                    </span>
                  </div>
                );
              }
              const e = byName.get(name)!;
              const isDir = isDirEntry(e);
              const sel = selected.has(name);
              return (
                <div
                  key={name}
                  className={`frow ${sel ? "sel" : ""} ${panel.cursor === name ? "cursor" : ""} ${side}`}
                  style={{ top: idx * ROW_H }}
                  data-dir={isDir ? name : undefined}
                  onMouseDown={(ev) => {
                    if (ev.button === 2) {
                      if (!sel) select([name], name);
                      return;
                    }
                    clickRow(ev, name);
                    if (!ev.shiftKey && !ev.ctrlKey) {
                      const count = sel ? panel.selected.length : 1;
                      beginDrag(ev, tabId, side, count);
                    }
                  }}
                  onDoubleClick={() => open(name)}
                  onContextMenu={(ev) => {
                    ev.preventDefault();
                    setActive();
                    rowMenu(ev.clientX, ev.clientY);
                  }}
                >
                  <span className="c-name">
                    <Icon
                      name={e.kind === "link" ? "link" : isDir ? "folder" : "file"}
                      size={isDir ? 15 : 14}
                      className={`ico ${isDir ? "dir" : ""}`}
                    />
                    {edit?.kind === "rename" && edit.name === name ? (
                      <InlineName initial={name} placeholder={t("sftp.filePanel.name")} onSubmit={(n) => commitEdit(n)} onCancel={endEdit} />
                    ) : (
                      <span className={`nm ${("hidden" in e && e.hidden) || name.startsWith(".") ? "hid" : ""}`}>{name}</span>
                    )}
                  </span>
                  <span className="c-size">{isDir ? "" : formatSize(e.size)}</span>
                  <span className="c-time">{formatDateTime(e.mtime)}</span>
                  {side === "remote" && (
                    <span className="c-mode mono" title={e.owner ?? undefined}>
                      {modeString(e.mode)}
                    </span>
                  )}
                </div>
              );
            })}
          </div>
        )}
        {panel.loading && <div className="fp-loading" />}
      </div>

      <div className="fp-foot">
        <span>
          {nDirs} {nDirs === 1 ? t("sftp.filePanel.ordner") : t("sftp.filePanel.ordner")}, {rows.length - nDirs} {rows.length - nDirs === 1 ? t("sftp.filePanel.datei") : t("sftp.filePanel.dateien")}
        </span>
        {panel.selected.length > 0 && (
          <span className="sel-info">{t("sftp.filePanel.markiert", {
              length: panel.selected.length
            })}{selBytes > 0 ? `, ${formatSize(selBytes)}` : ""}
          </span>
        )}
      </div>

      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}

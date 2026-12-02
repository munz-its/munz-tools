// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { Icon, type IconName } from "../icons";
import { useExit } from "../motion";
import { runInPane } from "../snippets/actions";
import { appliesTo } from "../snippets/vars";
import { findPane, serverById, useStore, type PaletteState, type View } from "../store";
import { loadTerminals, openSftp, openTerminal, splitPane } from "../tabs";
import { DESIGNS } from "../theme";
import { saveSettings } from "../settings/settingsSave";
import { t } from "../i18n";
import { hint } from "../shortcuts";

interface Cmd {
  id: string;
  label: string;
  icon: IconName;
  keys?: string;
  run: () => void;
}

type Item =
  | { type: "server"; id: string; name: string; addr: string; group?: string }
  | { type: "snippet"; id: string; name: string; command: string }
  | { type: "cmd"; cmd: Cmd };

const SECTION: Record<Item["type"], string> = { server: t("overlays.palette.server"), snippet: t("overlays.palette.snippets"), cmd: t("overlays.palette.befehle") };

/** Strg+K: Server, Snippets und Befehle. Auch für Snippets im Terminal und zum Teilen. */
export function Palette() {
  const palette = useStore((s) => s.palette);
  const ex = useExit(palette);
  if (!ex) return null;
  // Neuer Modus, neues Feld: Suchtext nicht mitnehmen
  return <PaletteBody key={ex.item.mode} state={ex.item} closing={ex.closing} />;
}

function PaletteBody(props: { state: PaletteState; closing: boolean }) {
  const mode = props.state;
  const library = useStore((s) => s.library);
  const settings = useStore((s) => s.settings);
  const activeTab = useStore((s) => s.tabs.find((tx) => tx.id === s.activeTab));
  const set = useStore((s) => s.set);
  const [q, setQ] = useState("");
  const [idx, setIdx] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);
  const close = () => set({ palette: null });

  // Bereich, für den Snippets gelten
  const paneId = mode.mode === "snippets" ? mode.paneId : activeTab?.kind === "terminal" ? activeTab.focus : null;
  const pane = paneId ? findPane(paneId)?.pane : undefined;
  const paneServer = pane ? serverById(pane.serverId) : undefined;

  const go = (view: View) => set({ view, activeTab: null });
  const commands: Cmd[] = useMemo(() => {
    const list: Cmd[] = [];
    if (activeTab?.kind === "terminal" && activeTab.focus) {
      const tx = activeTab;
      const f = tx.focus!;
      list.push(
        { id: "split-r", label: t("overlays.palette.rechts_teilen_mit_anderem_server"), icon: "splitRow", keys: hint("splitRight"), run: () => set({ palette: { mode: "split", tabId: tx.id, paneId: f, dir: "row" } }) },
        { id: "split-d", label: t("overlays.palette.unten_teilen_mit_anderem_server"), icon: "splitCol", keys: hint("splitDown"), run: () => set({ palette: { mode: "split", tabId: tx.id, paneId: f, dir: "col" } }) },
        { id: "search", label: t("overlays.palette.im_terminal_suchen"), icon: "search", keys: hint("termSearch"), run: () => void import("../term/TerminalTab").then((m) => m.openSearch(tx.id)) },
        { id: "log", label: pane?.log ? t("overlays.palette.mitschnitt_beenden") : t("overlays.palette.mitschnitt_starten"), icon: "record", run: () => void loadTerminals().then((m) => m.toggleLog(f)) },
        { id: "bcast", label: tx.broadcast.open ? t("overlays.palette.broadcast_schliessen") : t("overlays.palette.broadcast_oeffnen"), icon: "broadcast", run: () => void import("../term/TerminalTab").then((m) => m.toggleBroadcast(tx.id)) },
      );
    }
    list.push(
      { id: "new", label: t("overlays.palette.neuer_server"), icon: "plus", run: () => set({ editor: { serverId: null } }) },
      { id: "new-snippet", label: t("overlays.palette.neues_snippet"), icon: "code", run: () => set({ snippetEditor: { id: null } }) },
      { id: "snippets", label: t("overlays.palette.snippets_anzeigen"), icon: "code", run: () => go("snippets") },
      { id: "key", label: t("overlays.palette.ssh_key_importieren"), icon: "key", run: () => set({ keyImportOpen: true }) },
      { id: "keys", label: t("overlays.palette.ssh_keys_anzeigen"), icon: "key", run: () => go("keys") },
      { id: "known", label: t("overlays.palette.bekannte_hosts_anzeigen"), icon: "shield", run: () => go("known") },
      { id: "settings", label: t("overlays.palette.einstellungen"), icon: "sliders", run: () => go("settings") },
      ...DESIGNS.filter((d) => d.id !== settings?.theme).map((d) => ({
        id: `design-${d.id}`,
        label: t("overlays.palette.design_wechseln", {
          label: d.label
        }),
        icon: "eye" as IconName,
        run: () => void saveSettings({ theme: d.id }),
      })),
      { id: "export", label: t("overlays.palette.exportieren_datei_fuer_einen_anderen"), icon: "upload", run: () => set({ backup: "export" }) },
      { id: "import", label: t("overlays.palette.importieren"), icon: "download", run: () => set({ backup: "import" }) },
      { id: "lock", label: t("overlays.palette.tresor_sperren"), icon: "lock", keys: hint("lock"), run: () => void api.vaultLock() },
    );
    return list;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings?.theme, activeTab?.id, activeTab?.focus, activeTab?.broadcast.open, pane?.log]);

  const items: Item[] = useMemo(() => {
    const servers = library?.servers ?? [];
    const groups = new Map((library?.groups ?? []).map((g) => [g.id, g.name]));
    const needle = q.trim().toLowerCase();
    const words = needle.split(/\s+/).filter(Boolean);
    const match = (hay: string) => !words.length || words.every((w) => hay.toLowerCase().includes(w));

    const serverItems = () =>
      servers
        .map((s) => {
          const hay = `${s.name} ${s.host} ${s.username} ${groups.get(s.group_id ?? "") ?? ""}`;
          if (!match(hay)) return null;
          let score = 0;
          if (needle && s.name.toLowerCase().startsWith(needle)) score += 10;
          if (s.favorite) score += 3;
          if (mode.mode === "split" && s.id === findPane(mode.paneId)?.pane.serverId) score += 20;
          score += (s.last_used ?? 0) / 1e10;
          return { s, score };
        })
        .filter((x): x is NonNullable<typeof x> => x !== null)
        .sort((a, b) => b.score - a.score)
        .slice(0, 40)
        .map<Item>(({ s }) => ({
          type: "server",
          id: s.id,
          name: s.name,
          addr: `${s.username}@${s.host}${s.port !== 22 ? `:${s.port}` : ""}`,
          group: groups.get(s.group_id ?? ""),
        }));

    const snippetItems = () =>
      (library?.snippets ?? [])
        .filter((sn) => !paneServer || appliesTo(sn, paneServer))
        .filter((sn) => match(`${sn.name} ${sn.command} ${sn.description}`))
        .sort((a, b) => (b.last_used ?? 0) - (a.last_used ?? 0) || a.name.localeCompare(b.name, "de"))
        .map<Item>((sn) => ({ type: "snippet", id: sn.id, name: sn.name, command: sn.command.split("\n")[0] }));

    if (mode.mode === "split") return serverItems();
    if (mode.mode === "snippets") return snippetItems();
    const cmds = commands.filter((c) => match(c.label)).map<Item>((cmd) => ({ type: "cmd", cmd }));
    // Im Terminal stehen Snippets vorne, sonst die Server
    return paneServer ? [...snippetItems(), ...serverItems(), ...cmds] : [...serverItems(), ...snippetItems(), ...cmds];
  }, [q, library, commands, mode, paneServer]);

  useEffect(() => {
    listRef.current?.querySelector(".pi.hot")?.scrollIntoView({ block: "nearest" });
  }, [idx]);

  const run = (it: Item | undefined, shift = false) => {
    if (!it) return;
    close();
    if (it.type === "cmd") return it.cmd.run();
    if (it.type === "snippet") {
      const sn = library?.snippets.find((x) => x.id === it.id);
      if (!sn) return;
      if (paneId && pane?.state === "connected") runInPane(sn, paneId);
      else set({ snippetRun: { snippetId: sn.id, serverIds: null } });
      return;
    }
    if (mode.mode === "split") splitPane(mode.tabId, mode.paneId, mode.dir, it.id);
    else if (shift) void openSftp(it.id);
    else openTerminal(it.id);
  };

  const placeholder =
    mode.mode === "split"
      ? t("overlays.palette.server_fuer_den_neuen_bereich", {
      v: mode.dir === "row" ? t("overlays.palette.dir_right") : t("overlays.palette.dir_down")
    })
      : mode.mode === "snippets"
        ? t("overlays.palette.snippet_fuer_suchen", {
      v: paneServer?.name ?? t("overlays.palette.diesen_server")
    })
        : t("overlays.palette.server_snippet_oder_befehl");

  return (
    <div className={`palette-wrap ${props.closing ? "out" : ""}`} onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div className="palette" role="dialog" aria-label={t("overlays.palette.schnellsuche")}>
        <div className="palette-input">
          <Icon name={mode.mode === "snippets" ? "code" : mode.mode === "split" ? (mode.dir === "row" ? "splitRow" : "splitCol") : "search"} size={16} />
          <input
            autoFocus
            placeholder={placeholder}
            value={q}
            spellCheck={false}
            onChange={(e) => {
              setQ(e.target.value);
              setIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.stopPropagation();
                close();
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                setIdx((i) => Math.min(i + 1, items.length - 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setIdx((i) => Math.max(i - 1, 0));
              } else if (e.key === "Enter") {
                e.preventDefault();
                run(items[idx], e.shiftKey);
              }
            }}
          />
        </div>
        <div className="palette-list" ref={listRef}>
          {items.length === 0 && (
            <div className="palette-empty">
              {mode.mode === "snippets" ? (
                <>{t("overlays.palette.fuer")}{" "}{paneServer?.name ?? t("overlays.palette.diesen_server")}{" "}{t("overlays.palette.gibt_es_noch_keine_snippets")}{" "}
                  <button
                    className="link"
                    onClick={() => {
                      close();
                      set({ snippetEditor: { id: null } });
                    }}
                  >{t("overlays.palette.neues_snippet_anlegen")}</button>
                </>
              ) : (
                t("overlays.palette.nichts_gefunden")
              )}
            </div>
          )}
          {items.map((it, i) => (
            <div key={it.type === "cmd" ? it.cmd.id : `${it.type}-${it.id}`}>
              {mode.mode === "all" && (i === 0 || items[i - 1].type !== it.type) && <div className="pl-sec">{SECTION[it.type]}</div>}
              <div className={`pi ${i === idx ? "hot" : ""}`} onMouseMove={() => i !== idx && setIdx(i)} onClick={() => run(it)}>
                {it.type === "server" ? (
                  <>
                    <Icon name="server" size={15} />
                    <span className="pi-name">{it.name}</span>
                    <span className="pi-sub mono">{it.addr}</span>
                    {it.group && <span className="pi-meta">{it.group}</span>}
                  </>
                ) : it.type === "snippet" ? (
                  <>
                    <Icon name="code" size={15} />
                    <span className="pi-name">{it.name}</span>
                    <span className="pi-sub mono">{it.command}</span>
                  </>
                ) : (
                  <>
                    <Icon name={it.cmd.icon} size={15} />
                    <span className="pi-name">{it.cmd.label}</span>
                    {it.cmd.keys && <span className="pi-meta">{it.cmd.keys}</span>}
                  </>
                )}
              </div>
            </div>
          ))}
        </div>
        <div className="palette-foot">
          {mode.mode === "all" ? (
            <>
              <span>
                <kbd>{t("overlays.palette.enter")}</kbd>{" "}{t("overlays.palette.oeffnen")}</span>
              <span>
                <kbd>{t("overlays.palette.umschalt_enter")}</kbd>{" "}{t("overlays.palette.dateien")}</span>
            </>
          ) : mode.mode === "snippets" ? (
            <span>
              <kbd>{t("overlays.palette.enter")}</kbd>{" "}{t("overlays.palette.im_terminal_ausfuehren")}</span>
          ) : (
            <span>
              <kbd>{t("overlays.palette.enter")}</kbd>{" "}{t("overlays.palette.bereich_oeffnen")}</span>
          )}
          <span>
            <kbd>{t("overlays.palette.esc")}</kbd>{" "}{t("overlays.palette.schliessen")}</span>
        </div>
      </div>
    </div>
  );
}

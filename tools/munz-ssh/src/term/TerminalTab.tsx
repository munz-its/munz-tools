// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useRef, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Icon } from "../icons";
import { isActive, tunnelLabel, useTunnels } from "../tunnels/tunnels";
import { allPanes, findPane, logActivity, serverById, useStore, type Layout, type Pane, type Tab } from "../store";
import { closePane, focusPane, MAX_PANES, setRatio, splitPane } from "../tabs";
import { clock } from "../util";
import { ensureSession, getSession, toggleLog, type SearchState } from "./terminals";
import { t } from "../i18n";
import { withHint } from "../shortcuts";

const WAIT: Record<string, string> = {
  connecting: t("term.terminalTab.verbinde"),
  hostkey: t("term.terminalTab.warte_auf_deine_bestaetigung_des"),
  authenticating: t("term.terminalTab.melde_an"),
};

function setTab(tabId: string, f: (t: Tab) => Tab) {
  const st = useStore.getState();
  st.set({ tabs: st.tabs.map((t) => (t.id === tabId ? f(t) : t)) });
}

export default function TerminalTab(props: { tab: Tab; visible: boolean }) {
  const { tab, visible } = props;
  return (
    <div className={`pane term-view ${visible ? "visible" : ""} ${tab.panes.length > 1 ? "multi" : ""}`} data-tab={tab.id}>
      <div className="term-area">{tab.layout && <Node node={tab.layout} tab={tab} visible={visible} />}</div>
      {tab.broadcast.open && <BroadcastBar tab={tab} />}
      <StatusBar tab={tab} />
    </div>
  );
}

// ---------------------------------------------------------------- Aufteilung

function Node(props: { node: Layout; tab: Tab; visible: boolean }) {
  const { node, tab, visible } = props;
  const ref = useRef<HTMLDivElement>(null);
  if (node.t === "pane") {
    const pane = tab.panes.find((p) => p.id === node.id);
    if (!pane) return null;
    return <PaneView key={pane.id} tab={tab} pane={pane} visible={visible} />;
  }
  const drag = (e: React.MouseEvent) => {
    e.preventDefault();
    const box = ref.current?.getBoundingClientRect();
    if (!box) return;
    document.body.classList.add(node.dir === "row" ? "resizing-x" : "resizing-y");
    const move = (ev: MouseEvent) => {
      const r = node.dir === "row" ? (ev.clientX - box.left) / box.width : (ev.clientY - box.top) / box.height;
      setRatio(tab.id, node.id, r);
    };
    const up = () => {
      document.body.classList.remove("resizing-x", "resizing-y");
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };
  return (
    <div className={`split split-${node.dir}`} ref={ref}>
      <div className="split-a" style={{ flexBasis: `${node.ratio * 100}%` }}>
        <Node node={node.a} tab={tab} visible={visible} />
      </div>
      <div
        className="divider"
        role="separator"
        aria-label={t("term.terminalTab.ziehen_aendert_die_groesse_doppelklick")}
        aria-orientation={node.dir === "row" ? "vertical" : "horizontal"}
        title={t("term.terminalTab.ziehen_aendert_die_groesse_doppelklick")}
        onMouseDown={drag}
        onDoubleClick={() => setRatio(tab.id, node.id, 0.5)}
      />
      <div className="split-b">
        <Node node={node.b} tab={tab} visible={visible} />
      </div>
    </div>
  );
}

function PaneView(props: { tab: Tab; pane: Pane; visible: boolean }) {
  const { tab, pane, visible } = props;
  const slot = useRef<HTMLDivElement>(null);
  const locked = useStore((s) => !s.status?.unlocked);
  const multi = tab.panes.length > 1;
  const focused = tab.focus === pane.id;
  const ended = pane.state === "closed" || pane.state === "error";

  useEffect(() => {
    const sess = ensureSession(pane);
    if (!sess || !slot.current || !visible) return;
    sess.attach(slot.current);
    if (!locked && useStore.getState().tabs.find((t) => t.id === tab.id)?.focus === pane.id) {
      requestAnimationFrame(() => sess.focus());
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pane.id, visible, locked]);

  return (
    <div className={`tpane ${focused ? "focus" : ""}`} data-pane={pane.id} onMouseDown={() => !focused && focusPane(pane.id)}>
      {multi && (
        <div className="tpane-head">
          <span className={`dot ${dotClass(pane.state)}`} />
          <span className="tt">{pane.title}</span>
          {pane.log && <Icon name="record" size={12} className="rec" title={t("term.terminalTab.mitschnitt_laeuft")} />}
          <span className="sp" />
          <button
            className="ib xs"
            title={withHint(t("term.terminalTab.rechts_teilen_alt_umschalt_plus"), "splitRight")}
            disabled={tab.panes.length >= MAX_PANES}
            onClick={() => splitPane(tab.id, pane.id, "row")}
          >
            <Icon name="splitRow" size={13} />
          </button>
          <button
            className="ib xs"
            title={withHint(t("term.terminalTab.unten_teilen_alt_umschalt_minus"), "splitDown")}
            disabled={tab.panes.length >= MAX_PANES}
            onClick={() => splitPane(tab.id, pane.id, "col")}
          >
            <Icon name="splitCol" size={13} />
          </button>
          <button className="ib xs" title={withHint(t("term.terminalTab.bereich_schliessen_strg_umschalt_w"), "closeTab")} aria-label={withHint(t("term.terminalTab.bereich_schliessen_strg_umschalt_w"), "closeTab")} onClick={() => void closePane(pane.id)}>
            <Icon name="x" size={13} />
          </button>
        </div>
      )}
      <div className="term-slot" ref={slot} />
      {tab.search === pane.id && <SearchBar tab={tab} pane={pane} />}
      {ended && (
        <div className={`pane-ended ${pane.state === "error" ? "bad" : ""}`}>
          <span className="msg">{pane.message ?? t("term.terminalTab.verbindung_beendet")}</span>
          <span className="sp" />
          <button className="btn sm pri" onClick={() => getSession(pane.id)?.reconnect()}>
            <Icon name="refresh" size={14} />{t("term.terminalTab.neu_verbinden")}</button>
          <button className="btn sm" onClick={() => void closePane(pane.id, false)}>{t("term.terminalTab.schliessen")}</button>
        </div>
      )}
    </div>
  );
}

function dotClass(s: Pane["state"]) {
  return s === "connected" ? "ok" : s === "error" ? "bad" : s === "closed" ? "" : "wait";
}

// ---------------------------------------------------------------- Suche

let lastQuery = "";
const lastOpts = { caseSensitive: false, wholeWord: false, regex: false };

function SearchBar(props: { tab: Tab; pane: Pane }) {
  const { tab, pane } = props;
  const [q, setQ] = useState(lastQuery);
  const [opts, setOpts] = useState({ ...lastOpts });
  const [res, setRes] = useState<SearchState>({ index: -1, count: 0 });
  const input = useRef<HTMLInputElement>(null);
  const sess = getSession(pane.id);

  useEffect(() => (sess ? sess.onSearch(setRes) : undefined), [sess]);
  useEffect(() => {
    lastQuery = q;
    Object.assign(lastOpts, opts);
    sess?.find(q, opts);
  }, [q, opts.caseSensitive, opts.wholeWord, opts.regex]);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
    // Strg+Umschalt+F bei offener Suche: Feld wieder fokussieren
    const onFocus = () => {
      input.current?.focus();
      input.current?.select();
    };
    window.addEventListener("munz-search-focus", onFocus);
    return () => window.removeEventListener("munz-search-focus", onFocus);
  }, []);

  const close = () => {
    sess?.clearSearch();
    setTab(tab.id, (t) => ({ ...t, search: null }));
    // Erst nach dem Tastendruck fokussieren, sonst landet Esc in der Shell
    window.setTimeout(() => sess?.focus(), 0);
  };
  const toggle = (k: keyof typeof opts) => setOpts((o) => ({ ...o, [k]: !o[k] }));
  const count =
    res.count < 0 ? t("term.terminalTab.ungueltiger_ausdruck") : !q ? "" : res.count === 0 ? t("term.terminalTab.keine_treffer") : `${Math.max(res.index + 1, 1)} von ${res.count}`;

  return (
    <div className="tsearch" role="search" onMouseDown={(e) => e.stopPropagation()}>
      <Icon name="search" size={14} />
      <input
        ref={input}
        value={q}
        placeholder={t("term.terminalTab.im_terminal_suchen")}
        spellCheck={false}
        aria-label={t("term.terminalTab.im_terminal_suchen")}
        onChange={(e) => setQ(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") {
            e.preventDefault();
            close();
          }
          if (e.key === "Enter") {
            e.preventDefault();
            sess?.find(q, opts, e.shiftKey ? "prev" : "next");
          }
        }}
      />
      <span className={`cnt ${res.count < 0 || (q && res.count === 0) ? "bad" : ""}`}>{count}</span>
      <button className={`tg ${opts.caseSensitive ? "on" : ""}`} title={t("term.terminalTab.gross_und_kleinschreibung_beachten")} onClick={() => toggle("caseSensitive")}>{t("term.terminalTab.aa")}</button>
      <button className={`tg ${opts.wholeWord ? "on" : ""}`} title={t("term.terminalTab.nur_ganze_woerter")} onClick={() => toggle("wholeWord")}>{t("term.terminalTab.ab")}</button>
      <button className={`tg mono ${opts.regex ? "on" : ""}`} title={t("term.terminalTab.regulaerer_ausdruck")} onClick={() => toggle("regex")}>
        .*
      </button>
      <button className="ib xs" title={t("term.terminalTab.vorheriger_treffer_umschalt_enter")} aria-label={t("term.terminalTab.vorheriger_treffer_umschalt_enter")} onClick={() => sess?.find(q, opts, "prev")}>
        <Icon name="up" size={14} />
      </button>
      <button className="ib xs" title={t("term.terminalTab.naechster_treffer_enter")} aria-label={t("term.terminalTab.naechster_treffer_enter")} onClick={() => sess?.find(q, opts, "next")}>
        <Icon name="down" size={14} />
      </button>
      <button className="ib xs" title={t("term.terminalTab.schliessen_esc")} aria-label={t("term.terminalTab.schliessen_esc")} onClick={close}>
        <Icon name="x" size={14} />
      </button>
    </div>
  );
}

/** Suche im Bereich mit Fokus öffnen. */
export function openSearch(tabId: string) {
  const tab = useStore.getState().tabs.find((t) => t.id === tabId);
  if (!tab?.focus) return;
  if (tab.search === tab.focus) {
    window.dispatchEvent(new Event("munz-search-focus"));
    return;
  }
  const prev = tab.search ? getSession(tab.search) : undefined;
  prev?.clearSearch();
  setTab(tabId, (t) => ({ ...t, search: t.focus }));
}

// ---------------------------------------------------------------- Broadcast

const history: string[] = [];

function BroadcastBar(props: { tab: Tab }) {
  const { tab } = props;
  const [cmd, setCmd] = useState("");
  const [hist, setHist] = useState(-1);
  const [pick, setPick] = useState(false);
  const tabs = useStore((s) => s.tabs);
  const input = useRef<HTMLInputElement>(null);
  const all = tabs.flatMap((t) => t.panes.map((p) => ({ tab: t, pane: p })));
  const chosen = (tab.broadcast.targets ?? tab.panes.map((p) => p.id)).filter((id) => all.some((x) => x.pane.id === id));
  const live = chosen.filter((id) => all.find((x) => x.pane.id === id)?.pane.state === "connected");

  useEffect(() => {
    input.current?.focus();
  }, []);

  const setTargets = (ids: string[]) => setTab(tab.id, (t) => ({ ...t, broadcast: { ...t.broadcast, targets: ids } }));
  const close = () => {
    setTab(tab.id, (t) => ({ ...t, broadcast: { ...t.broadcast, open: false } }));
    const f = tab.focus;
    if (f) window.setTimeout(() => getSession(f)?.focus(), 0);
  };

  const send = async () => {
    const text = cmd.trimEnd();
    if (!text) return;
    const st = useStore.getState();
    const targets = live.map((id) => findPane(id)!).filter(Boolean);
    if (targets.length === 0) {
      st.toast(t("term.terminalTab.kein_verbundenes_terminal_ausgewaehlt"), "error");
      return;
    }
    if (targets.length > 1) {
      const ok = await st.confirm({
        title: t("term.terminalTab.befehl_an_terminals_senden", {
          length: targets.length
        }),
        text: t("term.terminalTab.der_befehl_laeuft_auf_allen"),
        details: targets.map((x) => x.pane.title),
        code: text,
        confirmLabel: t("term.terminalTab.senden"),
      });
      if (!ok) {
        input.current?.focus();
        return;
      }
    }
    for (const x of targets) getSession(x.pane.id)?.send(text + "\r");
    if (history[0] !== text) history.unshift(text);
    history.splice(50);
    setCmd("");
    setHist(-1);
    if (targets.length > 1) logActivity("broadcast", null, t("term.terminalTab.broadcast_an_terminals", {
      length: targets.length
    }));
    input.current?.focus();
  };

  return (
    <div className="bcast" onMouseDown={(e) => e.stopPropagation()}>
      <Icon name="broadcast" size={15} />
      <span className="bl">{t("term.terminalTab.broadcast")}</span>
      <input
        ref={input}
        className="input mono"
        value={cmd}
        placeholder={t("term.terminalTab.befehl_fuer_die_ausgewaehlten_terminals")}
        spellCheck={false}
        aria-label="Broadcast-Befehl"
        onChange={(e) => {
          setCmd(e.target.value);
          setHist(-1);
        }}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") {
            e.preventDefault();
            void send();
          } else if (e.key === "Escape") {
            e.preventDefault();
            close();
          } else if (e.key === "ArrowUp" && history.length) {
            e.preventDefault();
            const i = Math.min(hist + 1, history.length - 1);
            setHist(i);
            setCmd(history[i]);
          } else if (e.key === "ArrowDown" && hist >= 0) {
            e.preventDefault();
            const i = hist - 1;
            setHist(i);
            setCmd(i >= 0 ? history[i] : "");
          }
        }}
      />
      <div className="bc-targets">
        <button className="btn sm" onClick={() => setPick(!pick)} aria-expanded={pick} data-action="broadcast-targets">
          {live.length === 1 ? t("term.terminalTab.t_1_terminal") : t("term.terminalTab.terminals", {
            length: live.length
          })}
          <Icon name={pick ? "down" : "up"} size={12} />
        </button>
        {pick && (
          <TargetPicker
            all={all}
            chosen={chosen}
            currentTab={tab.id}
            onChange={setTargets}
            onClose={() => setPick(false)}
          />
        )}
      </div>
      <button className="ib sm" title={t("term.terminalTab.broadcast_schliessen_esc")} aria-label={t("term.terminalTab.broadcast_schliessen_esc")} onClick={close}>
        <Icon name="x" size={14} />
      </button>
    </div>
  );
}

function TargetPicker(props: {
  all: { tab: Tab; pane: Pane }[];
  chosen: string[];
  currentTab: string;
  onChange: (ids: string[]) => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const close = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node) && !(e.target as HTMLElement).closest("[data-action=broadcast-targets]")) props.onClose();
    };
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, []);
  const set = new Set(props.chosen);
  const toggle = (id: string) => props.onChange(set.has(id) ? props.chosen.filter((x) => x !== id) : [...props.chosen, id]);
  const connected = props.all.filter((x) => x.pane.state === "connected");
  return (
    <div className="picker" ref={ref} role="dialog" aria-label={t("term.terminalTab.ziele_fuer_broadcast")}>
      <div className="pk-head">
        <span>{t("term.terminalTab.senden_an")}</span>
        <button className="link small" onClick={() => props.onChange(connected.map((x) => x.pane.id))}>{t("term.terminalTab.alle")}</button>
        <button className="link small" onClick={() => props.onChange([])}>{t("term.terminalTab.keine")}</button>
      </div>
      {props.all.map(({ tab, pane }) => (
        <label key={pane.id} className={`pk-row ${pane.state !== "connected" ? "off" : ""}`}>
          <input
            type="checkbox"
            checked={set.has(pane.id)}
            disabled={pane.state !== "connected"}
            onChange={() => toggle(pane.id)}
          />
          <span className={`dot ${dotClass(pane.state)}`} />
          <span className="grow">{pane.title}</span>
          {tab.id !== props.currentTab && <span className="muted small">{t("term.terminalTab.anderer_tab")}</span>}
        </label>
      ))}
    </div>
  );
}

export function toggleBroadcast(tabId: string) {
  setTab(tabId, (t) => ({ ...t, broadcast: { ...t.broadcast, open: !t.broadcast.open } }));
}

// ---------------------------------------------------------------- Statusleiste

function StatusBar(props: { tab: Tab }) {
  const { tab } = props;
  const pane = tab.panes.find((p) => p.id === tab.focus) ?? tab.panes[0];
  const set = useStore((s) => s.set);
  const tunState = useTunnels((x) => x.byId);
  const [, tick] = useState(0);
  const [showSaved, setShowSaved] = useState<string | null>(null);

  // Laufzeit des Mitschnitts sekündlich
  useEffect(() => {
    if (!pane?.log) return;
    const t = window.setInterval(() => tick((n) => n + 1), 1000);
    return () => window.clearInterval(t);
  }, [pane?.log]);
  // Gespeicherte Datei 20 Sekunden zeigen
  useEffect(() => {
    if (!pane?.savedLog) return;
    setShowSaved(pane.savedLog);
    const t = window.setTimeout(() => setShowSaved(null), 20_000);
    return () => window.clearTimeout(t);
  }, [pane?.savedLog]);

  if (!pane) return null;
  const s = serverById(pane.serverId);
  const live = pane.state === "connected";
  const dur = pane.log ? Math.floor((Date.now() - pane.log.started) / 1000) : 0;
  const others = allPanes().filter((x) => x.pane.state === "connected").length;
  const tunnels = (s?.tunnels ?? []).filter((t) => isActive(tunState[t.id]));

  return (
    <div className="statusbar">
      {WAIT[pane.state] ? (
        <span className="wait">
          <span className="spinner" />
          {WAIT[pane.state]}
        </span>
      ) : (
        <>
          {s && (
            <span>
              <b className="mono">
                {s.username}@{s.host}
              </b>
              {s.port !== 22 && <>{t("term.terminalTab.port", {
                  port: s.port
                })}</>}
            </span>
          )}
          {live && pane.since && <span>{t("term.terminalTab.verbunden_seit", {
              clock: clock(pane.since)
            })}</span>}
          {live && pane.cols > 0 && (
            <span className="mono">
              {pane.cols} x {pane.rows}
            </span>
          )}
          {live && pane.kex && (
            <span
              className={`kex${pane.kex.pqc ? "" : " classic"}`}
              data-kex={pane.kex.pqc ? "pqc" : "classic"}
              title={t(pane.kex.pqc ? "term.terminalTab.kex_pqc_hinweis" : "term.terminalTab.kex_klassisch_hinweis", {
                kex: pane.kex.kex,
                cipher: pane.kex.cipher,
                host_key: pane.kex.host_key,
              })}
            >
              {pane.kex.pqc ? t("term.terminalTab.kex_pqc") : t("term.terminalTab.kex_klassisch")}
            </span>
          )}
          {!live && <span>{t("term.terminalTab.getrennt")}</span>}
        </>
      )}
      <span className="sp" />
      {tunnels.length > 0 && (
        <button
          className="sb"
          title={tunnels.map((t) => `${tunnelLabel(t)}: ${t.local_port}`).join("\n")}
          onClick={() => set({ view: "tunnels", activeTab: null })}
          data-action="tunnels"
        >
          <Icon name="tunnel" size={13} />
          {tunnels.length === 1 ? t("term.terminalTab.tunnel", {
            local_port: tunnels[0].local_port
          }) : t("term.terminalTab.tunnel_2", {
            length: tunnels.length
          })}
        </button>
      )}
      {showSaved && !pane.log && (
        <button className="sb-link" title={showSaved} onClick={() => void revealItemInDir(showSaved).catch(() => {})}>{t("term.terminalTab.gespeichert", {
            pop: showSaved.split(/[\\/]/).pop()
          })}</button>
      )}
      <button className="sb" title={withHint(t("term.terminalTab.im_terminal_suchen_strg_umschalt"), "termSearch")} onClick={() => openSearch(tab.id)} data-action="search">
        <Icon name="search" size={13} />{t("term.terminalTab.suchen")}</button>
      <button
        className={`sb ${pane.log ? "rec-on" : ""}`}
        disabled={!live && !pane.log}
        title={pane.log ? t("term.terminalTab.mitschnitt_beenden_datei", {
          path: pane.log.path
        }) : t("term.terminalTab.mitschnitt_als_log_datei_starten")}
        onClick={() => void toggleLog(pane.id)}
        data-action="log"
      >
        <Icon name="record" size={13} />
        {pane.log ? t("term.terminalTab.mitschnitt", {
          floor: Math.floor(dur / 60),
          padStart: String(dur % 60).padStart(2, "0")
        }) : t("term.terminalTab.mitschnitt_2")}
      </button>
      <button
        className="sb"
        disabled={!live}
        title={withHint(t("term.terminalTab.snippet_ausfuehren_auch_ueber_strg"), "palette.terminal")}
        onClick={() => set({ palette: { mode: "snippets", paneId: pane.id } })}
        data-action="snippets"
      >
        <Icon name="code" size={13} />{t("term.terminalTab.snippets")}</button>
      <button
        className={`sb ${tab.broadcast.open ? "on" : ""}`}
        disabled={others < 2 && !tab.broadcast.open}
        title={t("term.terminalTab.befehl_an_mehrere_terminals_senden")}
        onClick={() => toggleBroadcast(tab.id)}
        data-action="broadcast"
      >
        <Icon name="broadcast" size={13} />{t("term.terminalTab.broadcast")}</button>
    </div>
  );
}

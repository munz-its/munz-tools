// SPDX-License-Identifier: GPL-3.0-only
// Terminal-Sitzungen, eine pro Bereich. Dieses Modul (mit xterm) lädt erst beim ersten Terminal.
import { Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { SearchAddon, type ISearchOptions } from "@xterm/addon-search";
import "@xterm/xterm/css/xterm.css";
import { openUrl } from "../util";
import { api, type KexEvent, type LogEvent, type Settings, type StatusEvent } from "../api";
import { designOf } from "../theme";
import { findPane, lazyHooks, logActivity, patchServer, serverById, updatePane, useStore, type Pane } from "../store";
import { t } from "../i18n";
import { eventCombo, matchIn, matches, shellOwns } from "../shortcuts";

const GRAY = "\x1b[38;2;124;126;123m";
const RED = "\x1b[38;2;228;109;98m";
const RESET = "\x1b[0m";

export interface SearchState {
  index: number;
  count: number;
}

/** Tasten, die die App selbst braucht und die nicht an die Shell gehen (siehe src/shortcuts). */
export function isAppKey(e: KeyboardEvent): boolean {
  const combo = eventCombo(e);
  if (!combo || shellOwns(combo)) return false;
  return matchIn(e, "app", "terminal") !== null;
}

class TerminalSession {
  readonly paneId: string;
  readonly serverId: string;
  sessionId = "";
  readonly term: Terminal;
  private fit = new FitAddon();
  readonly search = new SearchAddon({ highlightLimit: 2000 });
  private container: HTMLDivElement;
  private opened = false;
  private connectedOnce = false;
  private loggedOnce = false;
  private disconnected = false;
  private resizeObserver: ResizeObserver | null = null;
  private resizeTimer: number | undefined;
  private sizeTimer: number | undefined;
  private searchListeners = new Set<(s: SearchState) => void>();

  constructor(paneId: string, serverId: string, settings: Settings) {
    this.paneId = paneId;
    this.serverId = serverId;
    this.container = document.createElement("div");
    this.container.className = "term-host";
    this.term = new Terminal({
      fontFamily: "\"JetBrains Mono\", Consolas, monospace",
      fontSize: settings.terminal_font_size,
      lineHeight: 1.12,
      cursorStyle: settings.cursor_style,
      cursorBlink: settings.cursor_blink,
      scrollback: settings.terminal_scrollback,
      allowProposedApi: true,
      theme: designOf(settings.theme).term,
      drawBoldTextInBrightColors: false,
      minimumContrastRatio: 1,
      smoothScrollDuration: 0,
    });
    this.term.loadAddon(this.fit);
    this.term.loadAddon(this.search);
    const unicode = new Unicode11Addon();
    this.term.loadAddon(unicode);
    this.term.unicode.activeVersion = "11";
    this.term.loadAddon(new WebLinksAddon((_e, uri) => openUrl(uri)));
    this.search.onDidChangeResults((r) => this.searchListeners.forEach((f) => f({ index: r.resultIndex, count: r.resultCount })));

    this.term.onData((data) => {
      if (this.disconnected) return;
      void api.sshWrite(this.sessionId, data);
    });
    this.term.onResize(({ cols, rows }) => {
      if (this.sessionId && !this.disconnected) void api.sshResize(this.sessionId, cols, rows);
      window.clearTimeout(this.sizeTimer);
      this.sizeTimer = window.setTimeout(() => updatePane(this.paneId, { cols, rows }), 120);
    });
    this.term.onSelectionChange(() => {
      const s = useStore.getState().settings;
      if (s?.copy_on_select && this.term.hasSelection()) void writeText(this.term.getSelection());
    });
    this.term.attachCustomKeyEventHandler((e) => this.handleKey(e));
    this.term.textarea?.addEventListener("focus", () => this.markFocus());
    this.container.addEventListener("mousedown", () => this.markFocus());
    this.container.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      const s = useStore.getState().settings;
      if (!s?.right_click_paste) return;
      if (this.term.hasSelection()) {
        void writeText(this.term.getSelection());
        this.term.clearSelection();
      } else {
        void this.paste();
      }
    });
  }

  /** Diesen Bereich als aktiven Bereich seines Tabs merken. */
  private markFocus() {
    const hit = findPane(this.paneId);
    if (!hit || hit.tab.focus === this.paneId) return;
    const st = useStore.getState();
    st.set({ tabs: st.tabs.map((t) => (t.id === hit.tab.id ? { ...t, focus: this.paneId } : t)) });
  }

  private handleKey(e: KeyboardEvent): boolean {
    if (e.type !== "keydown") return true;
    const ctrl = e.ctrlKey && !e.altKey && !e.metaKey;
    // Kopieren: Strg+C nur mit Markierung (wie Windows Terminal), sonst geht Strg+C an die Shell
    const copyKey = matches(e, "termCopy") || (ctrl && !e.shiftKey && e.key.toLowerCase() === "c" && this.term.hasSelection());
    if (copyKey) {
      if (this.term.hasSelection()) {
        void writeText(this.term.getSelection());
        this.term.clearSelection();
      }
      e.preventDefault();
      return false;
    }
    if (matches(e, "termPaste") || matches(e, "termPaste2")) {
      e.preventDefault();
      void this.paste();
      return false;
    }
    // App-Kürzel nicht an die Shell geben, die App behandelt sie global
    if (isAppKey(e)) return false;
    if (this.disconnected && e.key === "Enter") {
      e.preventDefault();
      this.reconnect();
      return false;
    }
    return true;
  }

  private async paste() {
    try {
      const text = await readText();
      if (text && !this.disconnected) this.term.paste(text);
    } catch {
      /* leere Zwischenablage */
    }
  }

  attach(parent: HTMLElement) {
    if (this.container.parentElement !== parent) parent.appendChild(this.container);
    if (!this.opened) {
      this.term.open(this.container);
      try {
        const webgl = new WebglAddon();
        webgl.onContextLoss(() => webgl.dispose());
        this.term.loadAddon(webgl);
      } catch {
        /* DOM-Renderer als Ersatz */
      }
      this.opened = true;
      this.term.textarea?.addEventListener("focus", () => this.markFocus());
      this.resizeObserver = new ResizeObserver(() => {
        window.clearTimeout(this.resizeTimer);
        this.resizeTimer = window.setTimeout(() => this.doFit(), 30);
      });
      this.resizeObserver.observe(this.container);
    }
    this.doFit();
    if (!this.connectedOnce) {
      this.connectedOnce = true;
      this.connect();
    }
  }

  focus() {
    this.term.focus();
  }

  doFit() {
    if (!this.container.isConnected || this.container.clientWidth === 0) return;
    try {
      this.fit.fit();
    } catch {
      /* unsichtbar */
    }
  }

  connect() {
    this.disconnected = false;
    this.sessionId = crypto.randomUUID();
    sessionsById.set(this.sessionId, this);
    const channel = new Channel<ArrayBuffer | number[]>();
    channel.onmessage = (msg) => {
      this.term.write(msg instanceof ArrayBuffer ? new Uint8Array(msg) : Uint8Array.from(msg));
    };
    updatePane(this.paneId, { state: "connecting", message: null, cols: this.term.cols, rows: this.term.rows, log: null, kex: null });
    const sid = this.sessionId;
    void ready
      .then(() => api.sshConnect(this.serverId, sid, this.term.cols, this.term.rows, channel as Channel<ArrayBuffer>))
      .catch((e) => this.onStatus({ session_id: sid, state: "error", message: String(e) }));
  }

  reconnect() {
    if (!this.disconnected) return;
    sessionsById.delete(this.sessionId);
    this.term.write(t("term.terminals.verbinde_neu", {
      GRAY: GRAY,
      RESET: RESET
    }));
    this.connect();
  }

  onStatus(ev: StatusEvent) {
    const patch: Partial<Pane> = { state: ev.state, message: ev.message };
    if (ev.state === "connected") {
      patch.since = Date.now();
      patchServer(this.serverId, { last_used: Math.floor(Date.now() / 1000) });
      if (!this.loggedOnce) {
        this.loggedOnce = true;
        const s = serverById(this.serverId);
        if (s) logActivity("terminal", s.id, t("term.terminals.terminal", {
          name: s.name
        }));
      }
    }
    if (ev.state === "closed" || ev.state === "error") patch.log = null;
    updatePane(this.paneId, patch);
    if (ev.state === "closed" || ev.state === "error") {
      this.disconnected = true;
      const color = ev.state === "error" ? RED : GRAY;
      this.term.write(t("term.terminals.enter_verbindet_neu", {
        color: color,
        v: ev.message ?? t("term.terminals.verbindung_beendet"),
        RESET: RESET,
        GRAY: GRAY,
        RESET2: RESET
      }));
    }
  }

  isDisconnected() {
    return this.disconnected;
  }

  /** Text so senden, als hätte ihn jemand getippt. */
  send(text: string) {
    if (this.disconnected || !this.sessionId) return false;
    void api.sshWrite(this.sessionId, text);
    return true;
  }

  onSearch(f: (s: SearchState) => void) {
    this.searchListeners.add(f);
    return () => {
      this.searchListeners.delete(f);
    };
  }

  /** type: beim Tippen (aktueller Treffer bleibt), next und prev: weiterspringen. */
  find(term: string, opts: { caseSensitive: boolean; wholeWord: boolean; regex: boolean }, mode: "type" | "next" | "prev" = "type") {
    const s = designOf(useStore.getState().settings?.theme).search;
    const o: ISearchOptions = {
      ...opts,
      incremental: mode === "type",
      decorations: {
        matchBackground: s.match,
        matchOverviewRuler: s.active,
        activeMatchBackground: s.active,
        activeMatchColorOverviewRuler: s.active,
      },
    };
    if (!term) {
      this.search.clearDecorations();
      this.searchListeners.forEach((f) => f({ index: -1, count: 0 }));
      return;
    }
    try {
      if (mode === "prev") this.search.findPrevious(term, o);
      else this.search.findNext(term, o);
    } catch {
      /* ungültiger regulärer Ausdruck */
      this.searchListeners.forEach((f) => f({ index: -1, count: -1 }));
    }
  }

  clearSearch() {
    this.search.clearDecorations();
    this.term.clearSelection();
  }

  applySettings(s: Settings) {
    this.term.options.fontSize = s.terminal_font_size;
    this.term.options.cursorStyle = s.cursor_style;
    this.term.options.cursorBlink = s.cursor_blink;
    this.term.options.scrollback = s.terminal_scrollback;
    this.doFit();
  }

  applyDesign(id: string) {
    this.term.options.theme = designOf(id).term;
  }

  dispose() {
    if (!this.disconnected && this.sessionId) void api.sshClose(this.sessionId);
    sessionsById.delete(this.sessionId);
    this.resizeObserver?.disconnect();
    window.clearTimeout(this.sizeTimer);
    this.term.dispose();
    this.container.remove();
  }
}

const sessions = new Map<string, TerminalSession>();
const sessionsById = new Map<string, TerminalSession>();

const ready = Promise.all([
  listen<StatusEvent>("ssh-status", (e) => sessionsById.get(e.payload.session_id)?.onStatus(e.payload)),
  // Schlüsseltausch für die Statusleiste (PQC oder klassisch)
  listen<KexEvent>("ssh-kex", (e) => {
    const s = sessionsById.get(e.payload.session_id);
    if (s) updatePane(s.paneId, { kex: e.payload });
  }),
  // Mitschnitt endet mit der Sitzung
  listen<LogEvent>("ssh-log", (e) => {
    const s = sessionsById.get(e.payload.session_id);
    if (!s || !e.payload.path) return;
    updatePane(s.paneId, { log: null, savedLog: e.payload.path });
    const server = serverById(s.serverId);
    logActivity("log", s.serverId, t("term.terminals.mitschnitt_gespeichert", {
      v: server?.name ?? ""
    }).trim());
  }),
]);

lazyHooks.applyTerminalSettings = (s) => sessions.forEach((t) => t.applySettings(s));
lazyHooks.applyTerminalDesign = (id) => sessions.forEach((t) => t.applyDesign(id));

/** Sitzung zum Bereich holen oder anlegen. */
export function ensureSession(pane: Pane): TerminalSession | undefined {
  let s = sessions.get(pane.id);
  const settings = useStore.getState().settings;
  if (!s && settings) {
    s = new TerminalSession(pane.id, pane.serverId, settings);
    sessions.set(pane.id, s);
  }
  return s;
}

export function getSession(paneId: string) {
  return sessions.get(paneId);
}

export function disposeSession(paneId: string) {
  sessions.get(paneId)?.dispose();
  sessions.delete(paneId);
}

// ---------------------------------------------------------------- Mitschnitt

export async function toggleLog(paneId: string) {
  const s = sessions.get(paneId);
  const hit = findPane(paneId);
  if (!s || !hit) return;
  const st = useStore.getState();
  try {
    if (hit.pane.log) {
      const path = await api.sshLogStop(s.sessionId);
      updatePane(paneId, { log: null, savedLog: path });
      if (path) logActivity("log", s.serverId, t("term.terminals.mitschnitt_gespeichert_2", {
        title: hit.pane.title
      }));
    } else {
      const path = await api.sshLogStart(s.sessionId);
      updatePane(paneId, { log: { path, started: Date.now() }, savedLog: null });
      // F-08/F-18: Der Mitschnitt ist Klartext. Einmal pro Start daran erinnern.
      st.toast(t("term.terminals.mitschnitt_klartext_hinweis"));
    }
  } catch (e) {
    st.fail(e);
  }
}

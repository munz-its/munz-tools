// SPDX-License-Identifier: GPL-3.0-only
import { useFlash } from "../motion";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "../api";
import { Icon } from "../icons";
import { Drawer } from "../overlays/Modal";
import { t } from "../i18n";

export interface LogTarget {
  serverId: string;
  serverName: string;
  kind: "pm2" | "docker" | "systemd";
  name: string;
  label: string;
}

const LINES = 200;
const LIVE_MS = 2000;

const KIND: Record<LogTarget["kind"], string> = { pm2: "PM2", docker: t("status.logsDrawer.container"), systemd: t("status.logsDrawer.dienst") };

export function LogsDrawer(props: { target: LogTarget; closing: boolean; onClose: () => void }) {
  const tx = props.target;
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [live, setLive] = useState(false);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(false);
  const box = useRef<HTMLPreElement>(null);
  const stick = useRef(true);

  const load = async (auto = false) => {
    setLoading(true);
    try {
      const out = await api.monitorLogs(tx.serverId, tx.kind, tx.name, LINES, auto);
      setText(out);
      setError(null);
    } catch (e) {
      setError(String(e).replace(/^Error: /, ""));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, [tx.serverId, tx.kind, tx.name]);

  useEffect(() => {
    if (!live) return;
    stick.current = true;
    const h = window.setInterval(() => void load(true), LIVE_MS);
    return () => window.clearInterval(h);
  }, [live, tx.serverId, tx.kind, tx.name]);

  const lines = useMemo(() => (text ?? "").replace(/\n$/, "").split("\n"), [text]);
  const q = query.trim().toLowerCase();
  const shown = q ? lines.filter((l) => l.toLowerCase().includes(q)) : lines;

  // Unten bleiben, solange man nicht hochgescrollt hat
  useLayoutEffect(() => {
    const el = box.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [text, q]);

  const [copied, flashCopied] = useFlash();
  const copy = async () => {
    await navigator.clipboard.writeText(shown.join("\n")).catch(() => {});
    flashCopied();
  };

  return (
    <Drawer
      title={t("status.logsDrawer.logs", {
        label: tx.label
      })}
      closing={props.closing}
      onClose={props.onClose}
      wide
      head={
        <button
          type="button"
          className={`btn sm ${live ? "pri" : ""}`}
          aria-pressed={live}
          onClick={() => setLive(!live)}
          data-action="logs-live"
          title={t("status.logsDrawer.laedt_alle_sekunden_neu", {
            v: LIVE_MS / 1000
          })}
        >
          {live ? <span className="live-dot" /> : <Icon name="play" size={12} />}{t("status.logsDrawer.live_folgen")}</button>
      }
    >
      <div className="logs-meta">
        <span className="muted">{t("status.logsDrawer.auf_letzte_zeilen", {
            v: KIND[tx.kind],
            serverName: tx.serverName,
            LINES: LINES
          })}</span>
        <span className="sp" />
        {loading && <span className="spinner" />}
        <button type="button" className="ib" title={t("status.logsDrawer.neu_laden")} aria-label={t("status.logsDrawer.neu_laden")} onClick={() => void load()}>
          <Icon name="refresh" size={15} />
        </button>
        <button type="button" className="ib" title={copied ? t("status.logsDrawer.logs_kopiert") : t("status.logsDrawer.kopieren")} aria-label={copied ? t("status.logsDrawer.logs_kopiert") : t("status.logsDrawer.kopieren")} onClick={() => void copy()} disabled={!text}>
          <Icon name={copied ? "check" : "copy"} size={15} />
        </button>
      </div>
      <div className="input-wrap logs-search">
        <Icon name="search" size={14} className="muted" />
        <input
          className="input"
          placeholder={t("status.logsDrawer.in_den_logs_suchen")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          data-field="logs-search"
          spellCheck={false}
        />
        {q && (
          <span className="muted logs-count">{t("status.logsDrawer.von", {
              length: shown.length,
              length2: lines.length
            })}</span>
        )}
      </div>
      {error && <div className="note bad">{error}</div>}
      <pre
        className="logs-box mono"
        ref={box}
        data-logs
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
      >
        {text === null && !error ? (
          <span className="muted">{t("status.logsDrawer.lade")}</span>
        ) : shown.length === 0 || (shown.length === 1 && !shown[0]) ? (
          <span className="muted">{q ? t("status.logsDrawer.keine_treffer") : t("status.logsDrawer.keine_eintraege")}</span>
        ) : (
          shown.map((l, i) => <Line key={i} text={l} q={q} />)
        )}
      </pre>
    </Drawer>
  );
}

function Line(props: { text: string; q: string }) {
  const err = /\b(error|err|fatal|exception|failed|panic)\b/i.test(props.text);
  if (!props.q) return <div className={err ? t("status.logsDrawer.ll_err") : "ll"}>{props.text || " "}</div>;
  const parts: ReactNode[] = [];
  const low = props.text.toLowerCase();
  let i = 0;
  let k = 0;
  while (i < props.text.length) {
    const at = low.indexOf(props.q, i);
    if (at < 0) {
      parts.push(props.text.slice(i));
      break;
    }
    if (at > i) parts.push(props.text.slice(i, at));
    parts.push(<mark key={k++}>{props.text.slice(at, at + props.q.length)}</mark>);
    i = at + props.q.length;
  }
  return <div className={err ? t("status.logsDrawer.ll_err") : "ll"}>{parts}</div>;
}

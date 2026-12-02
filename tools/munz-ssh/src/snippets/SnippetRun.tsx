// SPDX-License-Identifier: GPL-3.0-only
import { useMemo, useState } from "react";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { Drawer } from "../overlays/Modal";
import { findPane, useStore } from "../store";
import { remember, snippetPanes, typeIntoPane } from "./actions";
import { cancelRun, isFinished, isOk, startRun, useRuns, type RunItem } from "./runs";
import { appliesTo, parseVars, prefill, resolve } from "./vars";
import { t, locale } from "../i18n";

/** Formular: Server wählen, Platzhalter füllen, starten. */
export function SnippetRun() {
  const req = useStore((s) => s.snippetRun);
  const ex = useExit(req);
  if (!ex) return null;
  return <RunForm {...ex.item} closing={ex.closing} />;
}

function RunForm(props: { snippetId: string; serverIds: string[] | null; paneId?: string; closing: boolean }) {
  const library = useStore((s) => s.library);
  const set = useStore((s) => s.set);
  const sn = library?.snippets.find((x) => x.id === props.snippetId);
  const servers = library?.servers ?? [];
  const candidates = useMemo(() => (sn ? servers.filter((s) => appliesTo(sn, s)) : []), [sn, servers]);
  const [picked, setPicked] = useState<string[]>(
    () => props.serverIds ?? (candidates.length === 1 ? [candidates[0].id] : []),
  );
  const vars = sn ? parseVars(sn.command) : [];
  const [values, setValues] = useState<Record<string, string>>(() => (sn ? prefill(sn, (props.serverIds ?? [])[0] ?? null) : {}));
  const [busy, setBusy] = useState(false);
  // Terminal-Modus: Ziele wie bei Broadcast, vorausgewählt die Bereiche dieses Tabs
  const termTargets = useMemo(() => {
    if (!sn || !props.paneId) return [];
    const home = findPane(props.paneId)?.tab.id;
    const rank = (x: { tab: { id: string }; pane: { id: string } }) => (x.pane.id === props.paneId ? 0 : x.tab.id === home ? 1 : 2);
    return snippetPanes(sn).sort((a, b) => rank(a) - rank(b));
  }, [sn, props.paneId]);
  const [panePick, setPanePick] = useState<string[]>(() => {
    const home = props.paneId ? findPane(props.paneId)?.tab : undefined;
    const ids = termTargets.filter((x) => x.tab.id === home?.id).map((x) => x.pane.id);
    return props.paneId && !ids.includes(props.paneId) ? [props.paneId, ...ids] : ids;
  });
  const close = () => set({ snippetRun: null });
  if (!sn || !library) return null;

  const pane = props.paneId ? findPane(props.paneId)?.pane : undefined;
  const first = servers.find((s) => s.id === (props.paneId ? pane?.serverId : picked[0]));
  const preview = first ? resolve(sn.command, values, first) : "";
  const missing = vars.filter((v) => !(values[v.name] ?? "").trim()).map((v) => v.name);

  const toggle = (id: string) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));

  const start = async () => {
    if (props.paneId) {
      const targets = termTargets.filter((x) => panePick.includes(x.pane.id));
      if (!targets.length) return;
      if (targets.length > 1) {
        const ok = await useStore.getState().confirm({
          title: t("snippets.snippetRun.snippet_in_terminals_ausfuehren", {
            length: targets.length
          }),
          text: t("snippets.snippetRun.der_befehl_laeuft_sichtbar_in"),
          details: targets.map((x) => x.pane.title),
          code: preview,
          confirmLabel: t("snippets.snippetRun.ausfuehren"),
        });
        if (!ok) return;
      }
      close();
      for (const x of targets) await typeIntoPane(sn, x.pane.id, values, x.pane.id === props.paneId);
      return;
    }
    const list = servers.filter((s) => picked.includes(s.id));
    if (!list.length) return;
    const st = useStore.getState();
    if (list.length > 1) {
      const ok = await st.confirm({
        title: t("snippets.snippetRun.snippet_auf_servern_ausfuehren", {
          length: list.length
        }),
        text: t("snippets.snippetRun.der_befehl_laeuft_im_hintergrund"),
        details: list.map((s) => `${s.name}, ${s.username}@${s.host}`),
        code: preview,
        confirmLabel: t("snippets.snippetRun.ausfuehren"),
      });
      if (!ok) return;
    }
    setBusy(true);
    const now = new Date();
    remember(sn, list.map((s) => s.id), values);
    close();
    await startRun(
      sn.id,
      sn.name,
      list.map((s) => ({ serverId: s.id, command: resolve(sn.command, values, s, now) })),
    );
    setBusy(false);
  };

  const label = props.paneId
    ? panePick.length > 1
      ? t("snippets.snippetRun.in_terminals_ausfuehren", {
    length: panePick.length
  })
      : t("snippets.snippetRun.im_terminal_ausfuehren")
    : picked.length > 1
      ? t("snippets.snippetRun.auf_servern_ausfuehren", {
    length: picked.length
  })
      : t("snippets.snippetRun.ausfuehren");

  return (
    <Drawer
      title={sn.name}
      closing={props.closing}
      onClose={close}
      onSubmit={() => void start()}
      foot={
        <>
          <span className="sp" />
          <button type="button" className="btn" onClick={close}>{t("snippets.snippetRun.abbrechen")}</button>
          <button type="submit" className="btn pri" disabled={busy || (props.paneId ? panePick.length === 0 : picked.length === 0)} data-action="start-snippet">
            <Icon name="play" size={13} />
            {label}
          </button>
        </>
      }
    >
      {props.paneId ? (
        termTargets.length <= 1 ? (
          <p className="lead">{t("snippets.snippetRun.laeuft_sichtbar_im_terminal", {
              v: pane?.title
            })}</p>
        ) : (
          <div className="field">
            <label>{t("snippets.snippetRun.terminals")}</label>
            <div className="checklist">
              <div className="cl-head">
                <button type="button" className="link small" onClick={() => setPanePick(termTargets.map((x) => x.pane.id))}>{t("snippets.snippetRun.alle")}</button>
                <button type="button" className="link small" onClick={() => setPanePick([])}>{t("snippets.snippetRun.keine")}</button>
              </div>
              {termTargets.map((x) => (
                <label key={x.pane.id} className="cl-row">
                  <input
                    type="checkbox"
                    checked={panePick.includes(x.pane.id)}
                    onChange={() =>
                      setPanePick((p) => (p.includes(x.pane.id) ? p.filter((id) => id !== x.pane.id) : [...p, x.pane.id]))
                    }
                  />
                  <span className="grow">{x.pane.title}</span>
                  <span className="muted small">
                    {x.pane.id === props.paneId ? t("snippets.snippetRun.dieses_terminal") : x.tab.id === findPane(props.paneId!)?.tab.id ? t("snippets.snippetRun.gleicher_tab") : t("snippets.snippetRun.anderer_tab")}
                  </span>
                </label>
              ))}
            </div>
          </div>
        )
      ) : (
        <div className="field">
          <label>{t("snippets.snippetRun.server")}</label>
          {candidates.length === 0 ? (
            <div className="note">{t("snippets.snippetRun.das_snippet_gilt_fuer_keinen")}</div>
          ) : (
            <div className="checklist">
              <div className="cl-head">
                <button type="button" className="link small" onClick={() => setPicked(candidates.map((s) => s.id))}>{t("snippets.snippetRun.alle")}</button>
                <button type="button" className="link small" onClick={() => setPicked([])}>{t("snippets.snippetRun.keine")}</button>
              </div>
              {candidates.map((s) => (
                <label key={s.id} className="cl-row">
                  <input type="checkbox" checked={picked.includes(s.id)} onChange={() => toggle(s.id)} />
                  <span className="grow">{s.name}</span>
                  <span className="muted small mono">
                    {s.username}@{s.host}
                  </span>
                </label>
              ))}
            </div>
          )}
        </div>
      )}

      {vars.map((v, i) => (
        <div className="field" key={v.name}>
          <label htmlFor={`var-${v.name}`}>
            <span className="mono">{v.name}</span>
            {v.def && <span className="muted">{t("snippets.snippetRun.standard", {
                def: v.def
              })}</span>}
          </label>
          <input
            id={`var-${v.name}`}
            className="input mono"
            autoFocus={i === 0}
            value={values[v.name] ?? ""}
            spellCheck={false}
            onChange={(e) => setValues((x) => ({ ...x, [v.name]: e.target.value }))}
          />
        </div>
      ))}

      {preview && (
        <div className="field">
          <label>{props.paneId || picked.length <= 1 ? t("snippets.snippetRun.befehl") : t("snippets.snippetRun.befehl_fuer", {
            v: first?.name
          })}</label>
          <pre className="fp mono code-block">{preview}</pre>
          {missing.length > 0 && <div className="hint">{t("snippets.snippetRun.leer", {
              join: missing.join(", ")
            })}</div>}
        </div>
      )}
    </Drawer>
  );
}

// ---------------------------------------------------------------- Ergebnisse

const STATE: Record<RunItem["state"], string> = {
  queued: t("snippets.snippetRun.wartet"),
  connecting: t("snippets.snippetRun.verbinde"),
  hostkey: t("snippets.snippetRun.host_key_bestaetigen"),
  authenticating: t("snippets.snippetRun.melde_an"),
  running: t("snippets.snippetRun.laeuft"),
  done: t("snippets.snippetRun.fertig"),
  failed: t("snippets.snippetRun.fehler"),
  canceled: t("snippets.snippetRun.abgebrochen"),
};

// eslint-disable-next-line no-control-regex
const ANSI = /\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07]*(\x07|\x1b\\)|\x1b[()][A-Za-z0-9]/g;

export function RunResults() {
  const open = useRuns((s) => s.open);
  const run = useRuns((s) => s.runs.find((r) => r.id === s.open));
  const ex = useExit(open && run ? run : null);
  const [shown, setShown] = useState<Record<string, boolean>>({});
  if (!ex) return null;
  const r = useRuns.getState().runs.find((x) => x.id === ex.item.id) ?? ex.item;
  const done = r.items.every((i) => isFinished(i.state));
  const ok = r.items.filter(isOk).length;
  const failed = r.items.filter((i) => isFinished(i.state) && !isOk(i));
  const close = () => useRuns.getState().set({ open: null });
  const isOpen = (i: RunItem) => shown[i.serverId] ?? (r.items.length === 1 || (isFinished(i.state) && !isOk(i)));

  const again = async () => {
    await startRun(
      r.snippetId,
      r.snippetName,
      failed.map((i) => ({ serverId: i.serverId, command: i.command })),
    );
  };

  return (
    <Drawer
      title={t("snippets.snippetRun.snippet", {
        snippetName: r.snippetName
      })}
      closing={ex.closing}
      onClose={close}
      foot={
        <>
          {!done && (
            <button type="button" className="btn" onClick={() => void cancelRun(r.id)}>{t("snippets.snippetRun.abbrechen")}</button>
          )}
          {done && failed.length > 0 && (
            <button type="button" className="btn" onClick={() => void again()}>
              <Icon name="refresh" size={14} />{t("snippets.snippetRun.fehlgeschlagene_erneut")}</button>
          )}
          <span className="sp" />
          <button type="button" className="btn pri" onClick={close}>{t("snippets.snippetRun.schliessen")}</button>
        </>
      }
    >
      <p className="lead" role="status">
        {r.items.length === 1 ? r.items[0].name : t("snippets.snippetRun.server_2", {
          length: r.items.length
        })}
        {done ? t("snippets.snippetRun.ergebnis_ok", { ok, fehler: failed.length ? t("snippets.snippetRun.mit_fehler", { length: failed.length }) : "" }) : t("snippets.snippetRun.laeuft_2")}
      </p>
      <div className="results">
        {r.items.map((i) => {
          const fin = isFinished(i.state);
          const good = isOk(i);
          return (
            <div key={i.serverId} className={`res ${fin ? (good ? "ok" : "bad") : "live"}`} data-result={i.serverId}>
              <button className="res-head" onClick={() => setShown((s) => ({ ...s, [i.serverId]: !isOpen(i) }))} aria-expanded={isOpen(i)}>
                {fin ? <span className={`dot ${good ? "ok" : "bad"}`} /> : <span className="spinner" />}
                <span className="grow">{i.name}</span>
                <span className="res-state">
                  {i.state === "done" ? t("snippets.snippetRun.exit", {
                    exitCode: i.exitCode
                  }) : STATE[i.state]}
                </span>
                {i.ms > 0 && fin && <span className="muted small">{(i.ms / 1000).toLocaleString(locale(), { maximumFractionDigits: 1 })} s</span>}
                <Icon name={isOpen(i) ? "down" : "right"} size={13} />
              </button>
              {isOpen(i) && (
                <div className="res-body">
                  {i.error && <div className="res-err">{i.error}</div>}
                  <pre className="out mono selectable">{i.output.replace(ANSI, "") || (fin ? t("snippets.snippetRun.keine_ausgabe") : "")}</pre>
                </div>
              )}
            </div>
          );
        })}
      </div>
    </Drawer>
  );
}

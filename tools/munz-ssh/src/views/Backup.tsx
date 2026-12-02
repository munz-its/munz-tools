// SPDX-License-Identifier: GPL-3.0-only
// Export und Import: verschlüsselte Datei für einen anderen PC.
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api, type ExportCounts, type ExportParts, type ImportDup, type ImportPreview, type ImportReport } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { Drawer } from "../overlays/Modal";
import { useStore } from "../store";
import { initSyncs } from "../sync/syncs";
import { applyDesign } from "../theme";
import { Select } from "../ui/Select";
import { t, locale } from "../i18n";

const MIN = 12;
const EXT = "munzssh";
/** Ältere Exporte aus der Zeit vor der Umbenennung */
const OLD_EXT = "mitsx";

export function BackupDialogs() {
  const which = useStore((s) => s.backup);
  const ex = useExit(which);
  if (!ex) return null;
  return ex.item === "export" ? <ExportBody closing={ex.closing} /> : <ImportBody closing={ex.closing} />;
}

const close = () => useStore.getState().set({ backup: null });

const COMMON = ["passwort", "password", "123456", "654321", "qwertz", "qwerty", "abcdef", "munzssh", "munz-ssh"];

/** Gleiche Regeln wie `password_problem` in export.rs (Befund M3). */
function passwordProblem(pw: string): string | null {
  const n = [...pw].length;
  if (n < MIN) return t("views.backup.das_passwort_braucht_mindestens_zeichen", {
    MIN: MIN
  });
  const lower = pw.toLowerCase();
  if (new Set(pw).size < 6 || COMMON.some((w) => lower.includes(w)))
    return t("views.backup.das_passwort_ist_zu_leicht");
  const kinds = [/\p{Ll}/u, /\p{Lu}/u, /\d/, /[^\p{L}\p{N}]/u].filter((r) => r.test(pw)).length;
  if (n < 20 && kinds < 3) return t("views.backup.nimm_mindestens_drei_zeichenarten_klein");
  return null;
}

/** Grobe Einschätzung: Länge zählt am meisten, dazu verschiedene Zeichenarten. */
function strength(pw: string): { score: 0 | 1 | 2 | 3; label: string } {
  if (!pw) return { score: 0, label: "" };
  const kinds = [/[a-z]/, /[A-Z]/, /\d/, /[^A-Za-z0-9]/].filter((r) => r.test(pw)).length;
  const n = pw.length;
  if (n < MIN) return { score: 0, label: t("views.backup.noch_zeichen", {
    v: MIN - n
  }) };
  if (passwordProblem(pw)) return { score: 1, label: t("views.backup.zu_schwach") };
  if (n >= 16 || (n >= 12 && kinds >= 3)) return { score: 3, label: t("views.backup.stark") };
  if (n >= 10 && kinds >= 2) return { score: 2, label: t("views.backup.gut") };
  return { score: 1, label: t("views.backup.schwach") };
}

function Check(props: { checked: boolean; disabled?: boolean; onChange: (v: boolean) => void; label: string; hint?: string; field?: string }) {
  return (
    <label className={`bk-check ${props.disabled ? "off" : ""}`}>
      <input type="checkbox" checked={props.checked} disabled={props.disabled} onChange={(e) => props.onChange(e.target.checked)} data-field={props.field} />
      <span className="grow">{props.label}</span>
      {props.hint && <span className="muted">{props.hint}</span>}
    </label>
  );
}

// ---------------------------------------------------------------- Export

function ExportBody(props: { closing: boolean }) {
  const library = useStore((s) => s.library)!;
  const [counts, setCounts] = useState<ExportCounts | null>(null);
  const [parts, setParts] = useState<ExportParts>({
    servers: true,
    passwords: true,
    keys: true,
    snippets: true,
    syncs: true,
    known_hosts: true,
    settings: true,
  });
  const [pw, setPw] = useState("");
  const [pw2, setPw2] = useState("");
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const up = (p: Partial<ExportParts>) => setParts((x) => ({ ...x, ...p }));
  const st = strength(pw);
  const keyServers = library.servers.filter((s) => s.auth === "key").length;

  useEffect(() => {
    void api.exportCounts().then(setCounts);
  }, []);

  const n = (v: number | undefined) => (v === undefined ? "" : String(v));
  const nothing = !Object.values({ ...parts, passwords: false }).some(Boolean);

  const run = async () => {
    setError(null);
    const problem = passwordProblem(pw);
    if (problem) return setError(problem);
    if (pw !== pw2) return setError(t("views.backup.die_beiden_passwoerter_sind_verschieden"));
    const day = new Date().toISOString().slice(0, 10);
    const hook = (window as unknown as { __munzTestPath?: string }).__munzTestPath;
    const path = hook ?? (await saveDialog({
      title: t("views.backup.export_speichern"),
      defaultPath: t("views.backup.munz_ssh_export", {
        day: day,
        EXT: EXT
      }),
      filters: [{ name: t("views.backup.munz_ssh_export_2"), extensions: [EXT] }],
    }));
    if (!path) return;
    setBusy(true);
    try {
      const target = path.toLowerCase().endsWith(`.${EXT}`) ? path : `${path}.${EXT}`;
      await api.exportWrite(target, pw, { ...parts, passwords: parts.servers && parts.passwords, syncs: parts.servers && parts.syncs });
      useStore.getState().toast(t("views.backup.export_gespeichert", {
        target: target
      }), "success");
      close();
    } catch (e) {
      setError(String(e).replace(/^Error: /, ""));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Drawer
      title={t("views.backup.exportieren")}
      closing={props.closing}
      onClose={close}
      onSubmit={() => void run()}
      foot={
        <>
          <span className="sp" />
          <button type="button" className="btn" onClick={close}>{t("views.backup.abbrechen")}</button>
          <button type="submit" className="btn pri" disabled={busy || nothing} data-action="do-export">
            {busy && <span className="spinner" />}{t("views.backup.exportieren")}</button>
        </>
      }
    >
      <p className="muted bk-lead">{t("views.backup.eine_verschluesselte_datei_mit_der")}</p>
      <div className="field">
        <label>{t("views.backup.inhalt")}</label>
        <div className="bk-list">
          <Check label={t("views.backup.server_mit_gruppen_tags_und")} hint={n(counts?.servers)} checked={parts.servers} onChange={(v) => up({ servers: v })} field="ex-servers" />
          <Check
            label={t("views.backup.passwoerter_der_server")}
            hint={n(counts?.passwords)}
            checked={parts.servers && parts.passwords}
            disabled={!parts.servers}
            onChange={(v) => up({ passwords: v })}
            field="ex-passwords"
          />
          <Check label="SSH-Keys" hint={n(counts?.keys)} checked={parts.keys} onChange={(v) => up({ keys: v })} field="ex-keys" />
          <Check label={t("views.backup.snippets")} hint={n(counts?.snippets)} checked={parts.snippets} onChange={(v) => up({ snippets: v })} />
          <Check label={t("views.backup.syncs")} hint={n(counts?.syncs)} checked={parts.servers && parts.syncs} disabled={!parts.servers} onChange={(v) => up({ syncs: v })} />
          <Check label={t("views.backup.bekannte_hosts")} hint={n(counts?.known_hosts)} checked={parts.known_hosts} onChange={(v) => up({ known_hosts: v })} />
          <Check label={t("views.backup.einstellungen")} checked={parts.settings} onChange={(v) => up({ settings: v })} />
        </div>
        {parts.servers && !parts.keys && keyServers > 0 && (
          <div className="hint">
            {keyServers === 1 ? t("views.backup.t_1_server_meldet") : t("views.backup.server_melden", {
              keyServers: keyServers
            })}{" "}{t("views.backup.sich_mit_ssh_key_an")}</div>
        )}
      </div>
      <div className="field">
        <label htmlFor="ex-pw">{t("views.backup.passwort_fuer_die_datei")}</label>
        <div className="input-wrap">
          <input
            id="ex-pw"
            className="input"
            type={show ? "text" : "password"}
            autoComplete="new-password"
            value={pw}
            onChange={(e) => setPw(e.target.value)}
          />
          <button type="button" className="ib" title={show ? t("views.backup.verbergen") : t("views.backup.anzeigen")} aria-label={show ? t("views.backup.verbergen") : t("views.backup.anzeigen")} onClick={() => setShow(!show)}>
            <Icon name={show ? "eyeOff" : "eye"} size={15} />
          </button>
        </div>
        <div className={`bk-meter s${st.score}`} aria-hidden>
          <span />
          <span />
          <span />
        </div>
        <div className="hint">{st.label || t("views.backup.mindestens_zeichen_drei_zeichenarten_ode", {
          MIN: MIN
        })}</div>
      </div>
      <div className="field">
        <label htmlFor="ex-pw2">{t("views.backup.passwort_wiederholen")}</label>
        <input
          id="ex-pw2"
          className="input"
          type={show ? "text" : "password"}
          autoComplete="new-password"
          value={pw2}
          onChange={(e) => setPw2(e.target.value)}
        />
        {pw2 && pw !== pw2 && <div className="hint bad-text">{t("views.backup.stimmt_noch_nicht_ueberein")}</div>}
      </div>
      {error && <div className="note bad">{error}</div>}
    </Drawer>
  );
}

// ---------------------------------------------------------------- Import

type Step = { kind: "password"; path: string } | { kind: "preview"; p: ImportPreview } | { kind: "done"; r: ImportReport };

const DUP_KIND: Record<ImportDup["kind"], string> = {
  server: t("views.backup.server"),
  snippet: t("views.backup.snippet"),
  sync: t("views.backup.sync"),
  known_host: t("views.backup.bekannter_host"),
};

function ImportBody(props: { closing: boolean }) {
  const [step, setStep] = useState<Step | null>(null);
  const [pw, setPw] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [parts, setParts] = useState<ExportParts>({
    servers: true,
    passwords: true,
    keys: true,
    snippets: true,
    syncs: true,
    known_hosts: true,
    settings: false,
  });
  const [dec, setDec] = useState<Record<string, string>>({});

  // Datei gleich beim Öffnen wählen
  useEffect(() => {
    const hook = (window as unknown as { __munzTestPath?: string }).__munzTestPath;
    if (hook) {
      setStep({ kind: "password", path: hook });
      return () => void api.importDiscard();
    }
    void openDialog({ title: t("views.backup.export_datei_oeffnen"), multiple: false, filters: [{ name: t("views.backup.munz_ssh_export_2"), extensions: [EXT, OLD_EXT] }] }).then((f) => {
      if (typeof f === "string") setStep({ kind: "password", path: f });
      else close();
    });
    return () => void api.importDiscard();
  }, []);

  const unlock = async () => {
    if (step?.kind !== "password") return;
    setBusy(true);
    setError(null);
    try {
      const p = await api.importPreview(step.path, pw);
      setPw("");
      setStep({ kind: "preview", p });
    } catch (e) {
      setError(String(e).replace(/^Error: /, ""));
    } finally {
      setBusy(false);
    }
  };

  const apply = async () => {
    if (step?.kind !== "preview") return;
    setBusy(true);
    setError(null);
    const st = useStore.getState();
    try {
      const r = await api.importApply(step.p.token, { ...parts, syncs: parts.servers && parts.syncs }, dec);
      await st.refreshLibrary();
      if (parts.settings && step.p.has_settings) {
        const s = await api.settingsGet();
        st.set({ settings: s });
        applyDesign(s.theme);
      }
      initSyncs();
      setStep({ kind: "done", r });
    } catch (e) {
      setError(String(e).replace(/^Error: /, ""));
    } finally {
      setBusy(false);
    }
  };

  if (!step) return null;

  if (step.kind === "password") {
    return (
      <Drawer
        title={t("views.backup.importieren")}
        closing={props.closing}
        onClose={close}
        onSubmit={() => void unlock()}
        foot={
          <>
            <span className="sp" />
            <button type="button" className="btn" onClick={close}>{t("views.backup.abbrechen")}</button>
            <button type="submit" className="btn pri" disabled={busy || !pw} data-action="import-open">
              {busy && <span className="spinner" />}{t("views.backup.oeffnen")}</button>
          </>
        }
      >
        <div className="field">
          <label>{t("views.backup.datei")}</label>
          <div className="mono bk-file">{step.path}</div>
        </div>
        <div className="field">
          <label htmlFor="im-pw">{t("views.backup.passwort_der_datei")}</label>
          <input id="im-pw" className="input" type="password" autoFocus value={pw} onChange={(e) => setPw(e.target.value)} />
          <div className="hint">{t("views.backup.das_passwort_das_beim_exportieren")}</div>
        </div>
        {error && <div className="note bad">{error}</div>}
      </Drawer>
    );
  }

  if (step.kind === "done") {
    const r = step.r;
    return (
      <Drawer
        title={t("views.backup.import_fertig")}
        closing={props.closing}
        onClose={close}
        foot={
          <>
            <span className="sp" />
            <button type="button" className="btn pri" onClick={close} data-action="import-close">{t("views.backup.fertig")}</button>
          </>
        }
      >
        <div className="bk-result">
          <div>
            <b>{r.added}</b>{" "}{t("views.backup.neu")}</div>
          <div>
            <b>{r.replaced}</b>{" "}{t("views.backup.ersetzt")}</div>
          <div>
            <b>{r.skipped}</b>{" "}{t("views.backup.uebersprungen")}</div>
        </div>
        {r.notes.length > 0 && (
          <div className="field">
            <label>{t("views.backup.bitte_pruefen")}</label>
            <ul className="bk-notes">
              {r.notes.map((n, i) => (
                <li key={i}>{n}</li>
              ))}
            </ul>
          </div>
        )}
      </Drawer>
    );
  }

  const p = step.p;
  const c = p.counts;
  const same = (k: keyof typeof c) => (p.same[k] ? t("views.backup.n_same", { n: c[k], same: p.same[k] }) : String(c[k]));
  const up = (x: Partial<ExportParts>) => setParts((y) => ({ ...y, ...x }));
  const dupsShown = p.dups.filter(
    (d) => (d.kind === "server" && parts.servers) || (d.kind === "snippet" && parts.snippets) || (d.kind === "sync" && parts.servers && parts.syncs) || (d.kind === "known_host" && parts.known_hosts),
  );

  return (
    <Drawer
      title={t("views.backup.importieren")}
      closing={props.closing}
      onClose={close}
      wide
      foot={
        <>
          <span className="sp" />
          <button type="button" className="btn" onClick={close}>{t("views.backup.abbrechen")}</button>
          <button type="button" className="btn pri" disabled={busy} onClick={() => void apply()} data-action="import-apply">
            {busy && <span className="spinner" />}{t("views.backup.importieren")}</button>
        </>
      }
    >
      <p className="muted bk-lead">{t("views.backup.export_vom_munz_ssh_neues", {
          toLocaleString: new Date(p.created_at * 1000).toLocaleString(locale(), { dateStyle: "medium", timeStyle: "short" }),
          app_version: p.app_version
        })}</p>
      <div className="field">
        <label>{t("views.backup.uebernehmen")}</label>
        <div className="bk-list">
          {c.servers > 0 && <Check label={t("views.backup.server_mit_gruppen_tags_und")} hint={same("servers")} checked={parts.servers} onChange={(v) => up({ servers: v })} />}
          {c.keys > 0 && <Check label="SSH-Keys" hint={same("keys")} checked={parts.keys} onChange={(v) => up({ keys: v })} />}
          {c.snippets > 0 && <Check label={t("views.backup.snippets")} hint={same("snippets")} checked={parts.snippets} onChange={(v) => up({ snippets: v })} />}
          {c.syncs > 0 && (
            <Check label={t("views.backup.syncs")} hint={same("syncs")} checked={parts.servers && parts.syncs} disabled={!parts.servers} onChange={(v) => up({ syncs: v })} />
          )}
          {c.known_hosts > 0 && <Check label={t("views.backup.bekannte_hosts")} hint={same("known_hosts")} checked={parts.known_hosts} onChange={(v) => up({ known_hosts: v })} />}
          {p.has_settings && (
            <Check
              label={t("views.backup.einstellungen_uebernehmen")}
              hint={t("views.backup.design_terminal_sperre_ordner_bleiben")}
              checked={parts.settings}
              onChange={(v) => up({ settings: v })}
              field="im-settings"
            />
          )}
        </div>
        {c.servers > 0 && !p.has_passwords && <div className="hint">{t("views.backup.die_datei_enthaelt_keine_passwoerter")}</div>}
      </div>
      {dupsShown.length > 0 && (
        <div className="field">
          <label>{t("views.backup.schon_vorhanden_aber_anders")}</label>
          <div className="bk-dups">
            {dupsShown.map((d) => (
              <div className="rs-row" key={d.key} data-dup={d.key}>
                <div className="grow rs-name">
                  <div className="title">
                    <span className="muted">{DUP_KIND[d.kind]}:</span> {d.name}
                  </div>
                  <div className="sub">{d.detail}</div>
                </div>
                <Select
                  className="rs-choice"
                  value={dec[d.key] ?? "keep"}
                  onChange={(v) => setDec((x) => ({ ...x, [d.key]: v }))}
                  field={`dup-${d.key}`}
                  options={[
                    { value: "keep", label: t("views.backup.hier_behalten") },
                    { value: "replace", label: t("views.backup.durch_import_ersetzen") },
                    ...(d.both ? [{ value: "both", label: t("views.backup.beide_behalten") }] : []),
                  ]}
                />
              </div>
            ))}
          </div>
        </div>
      )}
      {error && <div className="note bad">{error}</div>}
    </Drawer>
  );
}

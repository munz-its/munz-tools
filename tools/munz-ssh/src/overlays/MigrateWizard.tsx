// SPDX-License-Identifier: GPL-3.0-only
// Umstiegshilfe: findet Server, Keys und Host-Keys anderer SSH-Programme und übernimmt sie.
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, type MigratePreview, type MigrateReport, type MigrateSource } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { useStore } from "../store";
import { Drawer } from "./Modal";
import { t } from "../i18n";

type Phase = "scanning" | "preview" | "passphrases" | "applying" | "done";

// Reihenfolge der Passphrase-Abfragen für ausgewählte verschlüsselte Keys
type PpStep = { id: string; label: string };

export function MigrateWizard() {
  const ex = useExit(useStore((s) => s.migrate));
  if (!ex) return null;
  return <MigrateBody closing={ex.closing} mode={ex.item} />;
}

function MigrateBody({ closing, mode }: { closing: boolean; mode: "auto" | "manual" }) {
  const tokenRef = useRef<string | null>(null);
  const close = () => {
    const t = tokenRef.current;
    if (t) void api.migrateCancel(t); // nach erfolgreicher Übernahme ist der Token schon weg (No-op)
    useStore.getState().set({ migrate: null });
  };

  const [phase, setPhase] = useState<Phase>("scanning");
  const [preview, setPreview] = useState<MigratePreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [master, setMaster] = useState("");
  const [unlocking, setUnlocking] = useState(false);
  const [report, setReport] = useState<MigrateReport | null>(null);

  // Passphrasen für Keys
  const [ppSteps, setPpSteps] = useState<PpStep[]>([]);
  const [ppIndex, setPpIndex] = useState(0);
  const [ppValue, setPpValue] = useState("");
  const [ppSave, setPpSave] = useState(true);
  const passphrases = useRef<Record<string, string>>({});
  const savePassphrases = useRef<Set<string>>(new Set());

  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const p = await api.migrateBegin();
        if (!alive) return;
        tokenRef.current = p.token;
        // Beim automatischen Start nichts zeigen, wenn nichts gefunden wurde
        if (mode === "auto" && p.sources.length === 0 && !p.needs_master_password) {
          useStore.getState().set({ migrate: null });
          return;
        }
        setPreview(p);
        setChecked(defaultSelection(p));
        setPhase("preview");
      } catch (e) {
        if (alive) {
          setError(errText(e));
          setPhase("preview");
        }
      }
    })();
    return () => {
      alive = false;
    };
  }, []);

  const addFile = async () => {
    const path = await openDialog({
      multiple: false,
      filters: [
        { name: t("overlays.migrateWizard.bekannte_dateien"), extensions: ["reg", "xml", "ini", "config", "ppk", "pem", "key"] },
        { name: t("overlays.migrateWizard.alle_dateien"), extensions: ["*"] },
      ],
    });
    if (typeof path !== "string" || !tokenRef.current) return;
    try {
      const p = await api.migrateAddFile(tokenRef.current, path);
      setPreview(p);
      setChecked((prev) => mergeSelection(prev, p));
      setError(null);
    } catch (e) {
      setError(errText(e));
    }
  };

  const unlock = async () => {
    if (!tokenRef.current || !master) return;
    setUnlocking(true);
    try {
      const p = await api.migrateUnlock(tokenRef.current, master);
      setPreview(p);
      setChecked((prev) => mergeSelection(prev, p));
    } catch (e) {
      setError(errText(e));
    } finally {
      setUnlocking(false);
    }
  };

  const toggle = (id: string) =>
    setChecked((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  const counts = useMemo(() => countSelected(preview, checked), [preview, checked]);

  const start = () => {
    // Passphrasen für ausgewählte verschlüsselte Keys einsammeln
    const steps: PpStep[] = [];
    for (const src of preview?.sources ?? []) {
      for (const k of src.keys) {
        if (k.encrypted && checked.has(k.id)) steps.push({ id: k.id, label: k.label });
      }
    }
    passphrases.current = {};
    savePassphrases.current = new Set();
    if (steps.length === 0) {
      void apply();
      return;
    }
    setPpSteps(steps);
    setPpIndex(0);
    setPpValue("");
    setPpSave(true);
    setPhase("passphrases");
  };

  const nextPassphrase = (skip: boolean) => {
    const step = ppSteps[ppIndex];
    if (!skip && ppValue) {
      passphrases.current[step.id] = ppValue;
      if (ppSave) savePassphrases.current.add(step.id);
    } else if (skip) {
      // Key ohne Passphrase übernehmen: Abwahl, damit das Backend ihn nicht ohne Passphrase ablehnt
      setChecked((prev) => {
        const next = new Set(prev);
        next.delete(step.id);
        return next;
      });
    }
    if (ppIndex + 1 < ppSteps.length) {
      setPpIndex(ppIndex + 1);
      setPpValue("");
      setPpSave(true);
    } else {
      void apply();
    }
  };

  const apply = async () => {
    if (!tokenRef.current) return;
    setPhase("applying");
    try {
      const r = await api.migrateApply({
        token: tokenRef.current,
        ids: [...checked],
        master_password: master || null,
        passphrases: passphrases.current,
        save_passphrases: [...savePassphrases.current],
      });
      setReport(r);
      setPhase("done");
      await useStore.getState().refreshLibrary();
    } catch (e) {
      setError(errText(e));
      setPhase("preview");
    }
  };

  // --- Darstellung ---------------------------------------------------------

  if (phase === "passphrases") {
    const step = ppSteps[ppIndex];
    const last = ppIndex + 1 === ppSteps.length;
    return (
      <Drawer
        title={t("overlays.migrateWizard.passphrase_eingeben")}
        onClose={close}
        closing={closing}
        onSubmit={() => nextPassphrase(false)}
        foot={
          <div className="mig-foot">
            <button type="button" className="btn" onClick={() => nextPassphrase(true)}>{t("overlays.migrateWizard.ueberspringen")}</button>
            <span className="sp" />
            <button type="submit" className="btn pri">
              {last ? t("overlays.migrateWizard.uebernehmen") : t("overlays.migrateWizard.weiter")}
            </button>
          </div>
        }
      >
        <p className="mig-lead">
          {ppSteps.length > 1 ? t("overlays.migrateWizard.key_von", {
            v: ppIndex + 1,
            length: ppSteps.length
          }) : ""}
          <b>{step.label}</b>{" "}{t("overlays.migrateWizard.ist_mit_einer_passphrase_geschuetzt")}</p>
        <input
          className="input"
          type="password"
          autoFocus
          value={ppValue}
          onChange={(e) => setPpValue(e.target.value)}
          placeholder={t("overlays.migrateWizard.passphrase")}
        />
        <label className="mig-check" style={{ marginTop: 14 }}>
          <input type="checkbox" checked={ppSave} onChange={(e) => setPpSave(e.target.checked)} />
          <span>{t("overlays.migrateWizard.passphrase_in_munz_ssh_speichern")}</span>
        </label>
      </Drawer>
    );
  }

  if (phase === "done" && report) {
    return (
      <Drawer
        title={t("overlays.migrateWizard.uebernahme_abgeschlossen")}
        onClose={close}
        closing={closing}
        foot={
          <div className="mig-foot">
            <span className="sp" />
            <button type="button" className="btn pri" onClick={close}>{t("overlays.migrateWizard.fertig")}</button>
          </div>
        }
      >
        <div className="mig-done">
          <Icon name="check" size={22} />
          <p>{reportLine(report)}</p>
        </div>
        {report.duplicates > 0 && (
          <p className="mig-note">{t("overlays.migrateWizard.server_waren_schon_vorhanden_und", {
              duplicates: report.duplicates
            })}</p>
        )}
        {report.notes.map((n, i) => (
          <p className="mig-note" key={i}>
            {n}
          </p>
        ))}
        <p className="mig-hint">
          <Icon name="info" size={15} />{" "}{t("overlays.migrateWizard.deine_passwoerter_liegen_weiterhin_auch")}</p>
      </Drawer>
    );
  }

  const busy = phase === "applying";
  return (
    <Drawer
      title={t("overlays.migrateWizard.aus_anderem_programm_importieren")}
      onClose={close}
      closing={closing}
      wide
      head={
        <button type="button" className="btn" onClick={() => void addFile()} disabled={busy}>
          <Icon name="folder" size={15} />{" "}{t("overlays.migrateWizard.datei_auswaehlen")}</button>
      }
      foot={
        <div className="mig-foot">
          <button type="button" className="btn" onClick={close} disabled={busy}>{t("overlays.migrateWizard.abbrechen")}</button>
          <span className="sp" />
          <span className="mig-count">{t("overlays.migrateWizard.server_keys_host_keys", {
              servers: counts.servers,
              keys: counts.keys,
              hosts: counts.hosts
            })}</span>
          <button type="button" className="btn pri" onClick={start} disabled={busy || counts.total === 0}>
            {busy ? t("overlays.migrateWizard.uebernehmen_2") : t("overlays.migrateWizard.uebernehmen")}
          </button>
        </div>
      }
    >
      {error && <p className="mig-error">{error}</p>}

      {phase === "scanning" && <p className="mig-lead">{t("overlays.migrateWizard.suche_nach_winscp_putty_openssh")}</p>}

      {preview?.needs_master_password && (
        <div className="mig-master">
          <p>{t("overlays.migrateWizard.einige_passwoerter_sind_durch_ein")}</p>
          <div className="mig-master-row">
            <input
              className="input"
              type="password"
              value={master}
              onChange={(e) => setMaster(e.target.value)}
              placeholder="Master-Passwort"
              onKeyDown={(e) => e.key === "Enter" && void unlock()}
            />
            <button type="button" className="btn" onClick={() => void unlock()} disabled={!master || unlocking}>
              {unlocking ? "…" : t("overlays.migrateWizard.entsperren")}
            </button>
          </div>
        </div>
      )}

      {phase !== "scanning" && preview && preview.sources.length === 0 && (
        <div className="mig-empty">
          <p>{t("overlays.migrateWizard.es_wurde_kein_unterstuetztes_programm")}</p>
          <p className="mig-note">{t("overlays.migrateWizard.du_kannst_eine_exportierte_datei")}</p>
        </div>
      )}

      {preview?.sources.map((src) => (
        <SourceBlock key={src.source} src={src} checked={checked} toggle={toggle} />
      ))}
    </Drawer>
  );
}

function SourceBlock({ src, checked, toggle }: { src: MigrateSource; checked: Set<string>; toggle: (id: string) => void }) {
  return (
    <section className="mig-src">
      <h3>{src.source}</h3>
      {src.servers.map((s) => (
        <label className={`mig-row ${s.duplicate ? "dup" : ""}`} key={s.id}>
          <input type="checkbox" checked={checked.has(s.id)} disabled={s.duplicate} onChange={() => toggle(s.id)} />
          <span className="mig-name">{s.name}</span>
          <span className="mig-sub">
            {s.username ? `${s.username}@` : ""}
            {s.host}
            {s.port !== 22 ? `:${s.port}` : ""}
          </span>
          <span className="mig-badges">
            {s.uses_key && <span className="mig-badge">{t("overlays.migrateWizard.key")}</span>}
            {s.has_password && <span className="mig-badge">{t("overlays.migrateWizard.passwort")}</span>}
            {s.password_locked && <span className="mig-badge warn">{t("overlays.migrateWizard.gesperrt")}</span>}
            {s.tunnels > 0 && <span className="mig-badge">{t("overlays.migrateWizard.tunnel", {
                tunnels: s.tunnels
              })}</span>}
            {s.group && <span className="mig-badge soft">{s.group}</span>}
            {s.duplicate && <span className="mig-badge soft">{t("overlays.migrateWizard.schon_da")}</span>}
          </span>
        </label>
      ))}
      {src.keys.map((k) => (
        <label className="mig-row" key={k.id}>
          <input type="checkbox" checked={checked.has(k.id)} onChange={() => toggle(k.id)} />
          <span className="mig-name">
            <Icon name="key" size={14} /> {k.label}
          </span>
          <span className="mig-badges">{k.encrypted && <span className="mig-badge">{t("overlays.migrateWizard.passphrase_noetig")}</span>}</span>
        </label>
      ))}
      {src.known_hosts.length > 0 && <KnownHostsRow src={src} checked={checked} toggle={toggle} />}
      {src.skipped.length > 0 && (
        <details className="mig-skipped">
          <summary>{t("overlays.migrateWizard.uebersprungen", {
              length: src.skipped.length
            })}</summary>
          {src.skipped.map((m, i) => (
            <p key={i}>{m}</p>
          ))}
        </details>
      )}
    </section>
  );
}

function KnownHostsRow({ src, checked, toggle }: { src: MigrateSource; checked: Set<string>; toggle: (id: string) => void }) {
  const items = src.known_hosts.filter((h) => !h.duplicate);
  if (items.length === 0) return null;
  const allOn = items.every((h) => checked.has(h.id));
  const toggleAll = () => items.forEach((h) => (allOn ? checked.has(h.id) && toggle(h.id) : !checked.has(h.id) && toggle(h.id)));
  return (
    <label className="mig-row">
      <input type="checkbox" checked={allOn} onChange={toggleAll} />
      <span className="mig-name">{t("overlays.migrateWizard.bekannte_host_keys", {
          length: items.length
        })}</span>
      <span className="mig-sub">{t("overlays.migrateWizard.werden_ohne_nachfrage_vertraut")}</span>
    </label>
  );
}

// --- Hilfen ----------------------------------------------------------------

function defaultSelection(p: MigratePreview): Set<string> {
  const set = new Set<string>();
  for (const src of p.sources) {
    src.servers.forEach((s) => !s.duplicate && set.add(s.id));
    src.keys.forEach((k) => set.add(k.id));
    src.known_hosts.forEach((h) => !h.duplicate && set.add(h.id));
  }
  return set;
}

function mergeSelection(prev: Set<string>, p: MigratePreview): Set<string> {
  // Vorhandene Auswahl behalten, neue Einträge standardmäßig anhaken
  const def = defaultSelection(p);
  const next = new Set(prev);
  for (const id of def) if (!prev.has(id)) next.add(id);
  return next;
}

function countSelected(p: MigratePreview | null, checked: Set<string>) {
  let servers = 0,
    keys = 0,
    hosts = 0;
  for (const src of p?.sources ?? []) {
    src.servers.forEach((s) => checked.has(s.id) && servers++);
    src.keys.forEach((k) => checked.has(k.id) && keys++);
    src.known_hosts.forEach((h) => checked.has(h.id) && hosts++);
  }
  return { servers, keys, hosts, total: servers + keys + hosts };
}

function reportLine(r: MigrateReport): string {
  const parts: string[] = [];
  if (r.servers) parts.push(t("overlays.migrateWizard.server", {
    servers: r.servers
  }));
  if (r.keys) parts.push(t("overlays.migrateWizard.keys", {
    keys: r.keys
  }));
  if (r.groups) parts.push(t("overlays.migrateWizard.gruppen", {
    groups: r.groups
  }));
  if (r.known_hosts) parts.push(t("overlays.migrateWizard.host_keys", {
    known_hosts: r.known_hosts
  }));
  if (parts.length === 0) return t("overlays.migrateWizard.es_wurde_nichts_uebernommen");
  return t("overlays.migrateWizard.uebernommen", {
    join: parts.join(", ")
  });
}

function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return t("overlays.migrateWizard.etwas_ist_schiefgelaufen");
}

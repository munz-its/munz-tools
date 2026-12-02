// SPDX-License-Identifier: GPL-3.0-only
import { open as pickDir } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import { api, type SyncDef, type SyncDirection, type SyncPending, type SyncStatus } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { useMenu } from "../overlays/Menu";
import { Drawer } from "../overlays/Modal";
import { bytes } from "../status/monitor";
import { logActivity, useStore } from "../store";
import { Select } from "../ui/Select";
import { relativeTime } from "../util";
import { busy, DIRECTION_TEXT, intervalText, useSyncs } from "./syncs";
import { t, locale } from "../i18n";

// ---------------------------------------------------------------- Liste

export function SyncView() {
  const library = useStore((s) => s.library);
  const byId = useSyncs((s) => s.byId);
  const [, , openAt, menuNode] = useMenu();
  const [resolveId, setResolveId] = useState<string | null>(null);
  if (!library) return null;
  const syncs = [...library.syncs].sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true }));
  const serverName = (id: string) => library.servers.find((s) => s.id === id)?.name ?? t("sync.syncView.server_fehlt");
  const set = useStore.getState().set;

  const run = async (d: SyncDef) => {
    try {
      const st = await api.syncRun(d.id);
      const r = st.last;
      if (r) {
        const parts = [
          r.uploaded && t("sync.syncView.n_up", { n: r.uploaded }),
          r.downloaded && t("sync.syncView.n_down", { n: r.downloaded }),
        ].filter(Boolean);
        logActivity("sync", d.server_id, t("sync.syncView.sync", {
          name: d.name,
          v: parts.length ? parts.join(", ") : t("sync.syncView.nichts_zu_tun")
        }));
        if (st.pending.length) setResolveId(d.id);
        if (r.errors.length) useStore.getState().toast(t("sync.syncView.fehler", {
          length: r.errors.length,
          v: r.errors[0]
        }), "error");
      }
    } catch (e) {
      useStore.getState().fail(e);
    }
  };

  const remove = async (d: SyncDef) => {
    const st = useStore.getState();
    const ok = await st.confirm({
      title: t("sync.syncView.sync_loeschen", {
        name: d.name
      }),
      text: t("sync.syncView.nur_die_einstellung_wird_geloescht"),
      confirmLabel: t("sync.syncView.loeschen"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.syncDelete(d.id);
      await st.refreshLibrary();
    } catch (e) {
      st.fail(e);
    }
  };

  return (
    <div className="page wide">
      <div className="page-head">
        <h1>{t("sync.syncView.sync_2")}</h1>
        <span className="sp" />
        <button
          className="btn pri"
          onClick={() => set({ syncEditor: { id: null } })}
          disabled={!library.servers.length}
          data-action="new-sync"
        >
          <Icon name="plus" size={15} />{t("sync.syncView.neuer_sync")}</button>
      </div>
      <p className="lead">{t("sync.syncView.haelt_einen_ordner_auf_diesem")}</p>

      {syncs.length === 0 ? (
        <div className="empty left">
          <h3>{t("sync.syncView.noch_kein_sync")}</h3>
          <p>{t("sync.syncView.leg_einen_hier_an_oder")}</p>
        </div>
      ) : (
        <div className="plist sync-list">
          {syncs.map((d) => {
            const st = byId[d.id];
            const working = busy(st);
            const dot = working ? "wait" : st?.state === "error" ? "bad" : st?.pending.length ? "warn" : st?.last_run ? "ok" : "";
            return (
              <div className="prow sync-row" key={d.id} data-sync={d.id}>
                <span className={`dot ${dot}`} />
                <div className="grow" onDoubleClick={() => set({ syncEditor: { id: d.id } })}>
                  <div className="title">
                    {d.name}
                    <span className="badge">{d.auto ? t("sync.syncView.automatisch_server", {
                      intervalText: intervalText(d.interval_secs)
                    }) : t("sync.syncView.per_knopf")}</span>
                  </div>
                  <div className="sub mono sync-paths">
                    <span>{d.local_dir}</span>
                    <Icon
                      name={d.direction === "both" ? "sync" : "arrow"}
                      size={12}
                      className={d.direction === "down" ? "flip" : ""}
                      title={DIRECTION_TEXT[d.direction]}
                    />
                    <span>
                      {serverName(d.server_id)}:{d.remote_dir}
                    </span>
                  </div>
                  <SyncLine st={st} />
                </div>
                {!!st?.pending.length && (
                  <button className="btn sm warn-btn" onClick={() => setResolveId(d.id)} data-action="resolve">
                    {st.pending.length === 1 ? t("sync.syncView.t_1_offener_punkt") : t("sync.syncView.offene_punkte", {
                      length: st.pending.length
                    })}
                  </button>
                )}
                {working ? (
                  <button className="btn sm" onClick={() => void api.syncCancel(d.id)}>
                    <Icon name="stop" size={13} />{t("sync.syncView.abbrechen")}</button>
                ) : (
                  <button className="btn sm sec" onClick={() => void run(d)} data-action="run-sync">
                    <Icon name="sync" size={13} />{t("sync.syncView.jetzt_abgleichen")}</button>
                )}
                <button
                  className="ib"
                  title={t("sync.syncView.mehr")} aria-label={t("sync.syncView.mehr")}
                  onClick={(e) =>
                    openAt(e.currentTarget, [
                      { label: t("sync.syncView.bearbeiten"), icon: "pencil", onClick: () => set({ syncEditor: { id: d.id } }) },
                      "-",
                      { label: t("sync.syncView.loeschen"), icon: "trash", danger: true, onClick: () => void remove(d) },
                    ])
                  }
                >
                  <Icon name="more" size={16} />
                </button>
              </div>
            );
          })}
        </div>
      )}
      {menuNode}
      <ResolveHost id={resolveId} onClose={() => setResolveId(null)} />
    </div>
  );
}

function SyncLine(props: { st: SyncStatus | undefined }) {
  const st = props.st;
  if (!st) return null;
  if (st.state === "connecting") return <div className="sub">{t("sync.syncView.verbinde")}</div>;
  if (st.state === "scanning") return <div className="sub">{t("sync.syncView.vergleiche_beide_ordner")}</div>;
  if (st.state === "syncing")
    return (
      <div className="sub sync-progress">
        <span className="track">
          <span className="fill" style={{ width: st.total ? `${(st.done / st.total) * 100}%` : "0%" }} />
        </span>
        <span>{t("sync.syncView.von", {
            done: st.done,
            total: st.total
          })}</span>
        <span className="mono cur">{st.current}</span>
      </div>
    );
  if (st.state === "error") return <div className="sub bad-text">{st.error}</div>;
  if (!st.last_run) return <div className="sub">{t("sync.syncView.noch_nicht_abgeglichen")}</div>;
  const r = st.last!;
  const parts = [
    r.uploaded ? t("sync.syncView.n_uploaded", { n: r.uploaded }) : "",
    r.downloaded ? t("sync.syncView.n_downloaded", { n: r.downloaded }) : "",
    r.errors.length ? t("sync.syncView.fehler_2", {
      length: r.errors.length
    }) : "",
  ].filter(Boolean);
  return (
    <div className="sub" data-tip={r.errors.join("\n") || undefined}>{t("sync.syncView.abgeglichen", {
        relativeTime: relativeTime(st.last_run)
      })}{parts.length ? `: ${parts.join(", ")}` : t("sync.syncView.alles_gleich")}
    </div>
  );
}

// ---------------------------------------------------------------- Editor

const INTERVALS = [30, 60, 120, 300, 600, 1800, 3600];

export function SyncEditor() {
  const req = useStore((s) => s.syncEditor);
  const ex = useExit(req);
  if (!ex) return null;
  return <EditorBody req={ex.item} closing={ex.closing} />;
}

function EditorBody(props: { req: NonNullable<ReturnType<typeof useStore.getState>["syncEditor"]>; closing: boolean }) {
  const library = useStore((s) => s.library)!;
  const close = () => useStore.getState().set({ syncEditor: null });
  const existing = library.syncs.find((d) => d.id === props.req.id);
  const servers = [...library.servers].sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true }));
  const [f, setF] = useState(() => ({
    name: existing?.name ?? "",
    server_id: existing?.server_id ?? props.req.serverId ?? servers[0]?.id ?? "",
    local_dir: existing?.local_dir ?? props.req.localDir ?? "",
    remote_dir: existing?.remote_dir ?? props.req.remoteDir ?? "",
    direction: (existing?.direction ?? "both") as SyncDirection,
    auto: existing?.auto ?? false,
    interval_secs: existing?.interval_secs ?? 120,
    excludes: existing?.excludes ?? (null as string[] | null),
  }));
  const [exText, setExText] = useState("");
  const [busyState, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const up = (p: Partial<typeof f>) => setF((x) => ({ ...x, ...p }));

  useEffect(() => {
    if (f.excludes === null) void api.syncDefaults().then((d) => up({ excludes: d }));
  }, []);

  const addEx = () => {
    const parts = exText.split(/[,\s]+/).map((s) => s.trim()).filter(Boolean);
    if (!parts.length) return;
    up({ excludes: [...new Set([...(f.excludes ?? []), ...parts])] });
    setExText("");
  };

  const save = async (andRun: boolean) => {
    setBusy(true);
    setError(null);
    const st = useStore.getState();
    try {
      const id = await api.syncSave({ id: existing?.id ?? null, ...f, excludes: f.excludes ?? [] });
      await st.refreshLibrary();
      if (!existing) logActivity("sync", f.server_id, t("sync.syncView.sync_angelegt", {
        v: f.name || f.local_dir
      }));
      close();
      if (andRun && !f.auto) {
        st.set({ view: "sync", activeTab: null });
        void api.syncRun(id).catch((e) => st.fail(e));
      } else if (f.auto) {
        st.set({ view: "sync", activeTab: null });
      }
    } catch (e) {
      setError(String(e).replace(/^Error: /, ""));
    } finally {
      setBusy(false);
    }
  };

  const pick = async () => {
    const dir = await pickDir({ directory: true, defaultPath: f.local_dir || undefined, title: t("sync.syncView.lokaler_ordner") });
    if (typeof dir === "string") up({ local_dir: dir });
  };

  return (
    <Drawer
      title={existing ? existing.name : t("sync.syncView.neuer_sync")}
      closing={props.closing}
      onClose={close}
      onSubmit={() => void save(true)}
      foot={
        <>
          <span className="sp" />
          <button type="button" className="btn" onClick={close}>{t("sync.syncView.abbrechen")}</button>
          {!f.auto && (
            <button type="button" className="btn" disabled={busyState} onClick={() => void save(false)} data-action="save-sync-only">{t("sync.syncView.nur_speichern")}</button>
          )}
          <button type="submit" className="btn pri" disabled={busyState || !f.server_id} data-action="save-sync">
            {busyState && <span className="spinner" />}
            {f.auto ? t("sync.syncView.speichern_und_starten") : t("sync.syncView.speichern_und_abgleichen")}
          </button>
        </>
      }
    >
      <div className="field">
        <label htmlFor="y-name">{t("sync.syncView.name")}</label>
        <input id="y-name" className="input" placeholder={t("sync.syncView.leer_name_des_lokalen_ordners")} value={f.name} onChange={(e) => up({ name: e.target.value })} />
      </div>
      <div className="field">
        <label htmlFor="y-local">{t("sync.syncView.ordner_auf_diesem_pc")}</label>
        <div className="row">
          <input
            id="y-local"
            className="input mono grow"
            placeholder="C:\Projekte\app"
            value={f.local_dir}
            spellCheck={false}
            onChange={(e) => up({ local_dir: e.target.value })}
          />
          <button type="button" className="btn" onClick={() => void pick()}>
            <Icon name="folder" size={14} />{t("sync.syncView.waehlen")}</button>
        </div>
      </div>
      <div className="field">
        <label htmlFor="y-server">{t("sync.syncView.server")}</label>
        <Select
          id="y-server"
          value={f.server_id}
          onChange={(v) => up({ server_id: v })}
          options={servers.map((s) => ({ value: s.id, label: s.name, hint: s.host }))}
        />
      </div>
      <div className="field">
        <label htmlFor="y-remote">{t("sync.syncView.ordner_auf_dem_server")}</label>
        <input
          id="y-remote"
          className="input mono"
          placeholder="/var/www/app"
          value={f.remote_dir}
          spellCheck={false}
          onChange={(e) => up({ remote_dir: e.target.value })}
        />
      </div>
      <div className="field">
        <label>{t("sync.syncView.richtung")}</label>
        <div className="seg" role="radiogroup">
          {(["both", "up", "down"] as const).map((k) => (
            <button type="button" key={k} role="radio" aria-checked={f.direction === k} className={f.direction === k ? "on" : ""} onClick={() => up({ direction: k })}>
              {k === "both" ? t("sync.syncView.beide") : k === "up" ? t("sync.syncView.nur_hoch") : t("sync.syncView.nur_runter")}
            </button>
          ))}
        </div>
        <div className="hint">
          {f.direction === "both"
            ? t("sync.syncView.aenderungen_von_beiden_seiten_werden")
            : f.direction === "up"
              ? t("sync.syncView.der_pc_gibt_vor_neue")
              : t("sync.syncView.der_server_gibt_vor_neue")}
        </div>
      </div>
      <div className="field">
        <label>{t("sync.syncView.abgleichen")}</label>
        <div className="seg" role="radiogroup">
          <button type="button" role="radio" aria-checked={!f.auto} className={!f.auto ? "on" : ""} onClick={() => up({ auto: false })}>{t("sync.syncView.per_knopf_2")}</button>
          <button type="button" role="radio" aria-checked={f.auto} className={f.auto ? "on" : ""} onClick={() => up({ auto: true })} data-action="sync-auto">{t("sync.syncView.automatisch")}</button>
        </div>
        {f.auto && (
          <div className="row sync-interval">
            <span className="muted">{t("sync.syncView.lokale_aenderungen_sofort_den_server")}</span>
            <Select
              className="auto"
              value={f.interval_secs}
              onChange={(v) => up({ interval_secs: v })}
              options={INTERVALS.map((v) => ({ value: v, label: intervalText(v) }))}
            />
          </div>
        )}
      </div>
      <div className="field">
        <label htmlFor="y-ex">{t("sync.syncView.auslassen")}</label>
        {!!f.excludes?.length && (
          <div className="chips unit-chips">
            {f.excludes.map((x) => (
              <span key={x} className="chip on mono">
                {x}
                <button type="button" className="chip-x" title={t("sync.syncView.include_again", { x })} aria-label={t("sync.syncView.include_again", { x })} onClick={() => up({ excludes: f.excludes!.filter((y) => y !== x) })}>
                  <Icon name="x" size={12} />
                </button>
              </span>
            ))}
          </div>
        )}
        <div className="row">
          <input
            id="y-ex"
            className="input mono grow"
            placeholder={t("sync.syncView.dist_tmp_config_local_json")}
            value={exText}
            spellCheck={false}
            onChange={(e) => setExText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                addEx();
              }
            }}
            onBlur={addEx}
          />
          <button type="button" className="btn" onClick={addEx} disabled={!exText.trim()}>{t("sync.syncView.hinzufuegen")}</button>
        </div>
        <div className="hint">{t("sync.syncView.ein_name_gilt_in_jedem")}</div>
      </div>
      {existing && <div className="note">{t("sync.syncView.bei_einem_anderen_ordner_oder")}</div>}
      {error && <div className="note bad">{error}</div>}
    </Drawer>
  );
}

// ---------------------------------------------------------------- Offene Punkte

function ResolveHost(props: { id: string | null; onClose: () => void }) {
  const ex = useExit(props.id);
  if (!ex) return null;
  return <ResolveBody id={ex.item} closing={ex.closing} onClose={props.onClose} />;
}

type Choice = "delete" | "restore" | "local" | "remote" | "both" | "skip";

function when(m: { size: number; mtime: number } | null) {
  if (!m) return t("sync.syncView.missing");
  return `${bytes(m.size)}, ${new Date(m.mtime * 1000).toLocaleString(locale(), { dateStyle: "short", timeStyle: "short" })}`;
}

function defaultChoice(p: SyncPending): Choice {
  return p.kind === "delete" ? "delete" : "skip";
}

function choicesFor(p: SyncPending): { value: Choice; label: string }[] {
  if (p.kind === "delete") {
    return [
      { value: "delete", label: p.side === "remote" ? t("sync.syncView.auf_dem_server_loeschen") : t("sync.syncView.auf_dem_pc_loeschen") },
      { value: "restore", label: p.side === "remote" ? t("sync.syncView.wieder_auf_den_pc_holen") : t("sync.syncView.wieder_hochladen") },
      { value: "skip", label: t("sync.syncView.spaeter") },
    ];
  }
  if (!p.local || !p.remote) {
    return [
      { value: "local", label: p.local ? t("sync.syncView.pc_fassung_behalten") : t("sync.syncView.auch_auf_dem_server_loeschen") },
      { value: "remote", label: p.remote ? t("sync.syncView.server_fassung_behalten") : t("sync.syncView.auch_auf_dem_pc_loeschen") },
      { value: "skip", label: t("sync.syncView.spaeter") },
    ];
  }
  return [
    { value: "local", label: t("sync.syncView.pc_gewinnt") },
    { value: "remote", label: t("sync.syncView.server_gewinnt") },
    { value: "both", label: t("sync.syncView.beide_behalten") },
    { value: "skip", label: t("sync.syncView.spaeter") },
  ];
}

function ResolveBody(props: { id: string; closing: boolean; onClose: () => void }) {
  const def = useStore((s) => s.library?.syncs.find((d) => d.id === props.id));
  const st = useSyncs((s) => s.byId[props.id]);
  const pending = st?.pending ?? [];
  const [choice, setChoice] = useState<Record<string, Choice>>({});
  const [busyState, setBusy] = useState(false);
  const get = (p: SyncPending) => choice[p.key] ?? defaultChoice(p);
  const dels = pending.filter((p) => p.kind === "delete");
  const confs = pending.filter((p) => p.kind === "conflict");
  const decided = pending.filter((p) => get(p) !== "skip");
  const deleting = useMemo(() => decided.filter((p) => get(p) === "delete" || (p.kind === "conflict" && ((get(p) === "local" && !p.local) || (get(p) === "remote" && !p.remote)))).length, [decided, choice]);

  useEffect(() => {
    if (st && !pending.length && !props.closing) props.onClose();
  }, [pending.length]);

  const apply = async () => {
    const st0 = useStore.getState();
    if (deleting > 0) {
      const ok = await st0.confirm({
        title: deleting === 1 ? t("sync.syncView.t_1_eintrag_loeschen") : t("sync.syncView.eintraege_loeschen", {
          deleting: deleting
        }),
        text: t("sync.syncView.auf_dem_pc_landet_alles"),
        confirmLabel: t("sync.syncView.loeschen_und_anwenden"),
        danger: true,
      });
      if (!ok) return;
    }
    setBusy(true);
    try {
      await api.syncResolve(
        props.id,
        decided.map((p) => ({ key: p.key, action: get(p) })),
      );
    } catch (e) {
      st0.fail(e);
    } finally {
      setBusy(false);
    }
  };

  const setAll = (list: SyncPending[], c: Choice) => setChoice((x) => ({ ...x, ...Object.fromEntries(list.map((p) => [p.key, c])) }));

  return (
    <Drawer
      title={t("sync.syncView.pruefen", {
        v: def?.name ?? t("sync.syncView.sync_2")
      })}
      closing={props.closing}
      onClose={props.onClose}
      wide
      foot={
        <>
          <span className="muted">{decided.length === 0 ? t("sync.syncView.nichts_ausgewaehlt") : t("sync.syncView.von_ausgewaehlt", {
            length: decided.length,
            length2: pending.length
          })}</span>
          <span className="sp" />
          <button type="button" className="btn" onClick={props.onClose}>{t("sync.syncView.spaeter")}</button>
          <button type="button" className="btn pri" disabled={busyState || decided.length === 0} onClick={() => void apply()} data-action="apply-resolve">
            {busyState && <span className="spinner" />}{t("sync.syncView.anwenden")}</button>
        </>
      }
    >
      {dels.length > 0 && (
        <section className="rs-sec">
          <div className="rs-head">
            <h3>{t("sync.syncView.geloescht_auf_einer_seite")}</h3>
            <span className="sp" />
            <button type="button" className="btn sm ghost" onClick={() => setAll(dels, "delete")}>{t("sync.syncView.alle_loeschen")}</button>
            <button type="button" className="btn sm ghost" onClick={() => setAll(dels, "restore")}>{t("sync.syncView.alle_wiederherstellen")}</button>
          </div>
          {dels.map((p) => (
            <Row key={p.key} p={p} value={get(p)} onChange={(c) => setChoice((x) => ({ ...x, [p.key]: c }))} />
          ))}
        </section>
      )}
      {confs.length > 0 && (
        <section className="rs-sec">
          <div className="rs-head">
            <h3>{t("sync.syncView.auf_beiden_seiten_geaendert")}</h3>
            <span className="sp" />
            <button type="button" className="btn sm ghost" onClick={() => setAll(confs.filter((p) => p.local && p.remote), "both")}>{t("sync.syncView.alle_beide_behalten")}</button>
          </div>
          {confs.map((p) => (
            <Row key={p.key} p={p} value={get(p)} onChange={(c) => setChoice((x) => ({ ...x, [p.key]: c }))} />
          ))}
        </section>
      )}
    </Drawer>
  );
}

function Row(props: { p: SyncPending; value: Choice; onChange: (c: Choice) => void }) {
  const p = props.p;
  return (
    <div className="rs-row" data-pending={p.key}>
      <Icon name={p.is_dir ? "folder" : "file"} size={15} className="muted" />
      <div className="grow rs-name">
        <div className="mono title">{p.path}</div>
        <div className="sub">
          {p.is_dir
            ? t("sync.syncView.files_inside", { reason: p.reason, files: p.files === 1 ? t("sync.syncView.t_1_datei") : t("sync.syncView.dateien", { files: p.files }) })
            : p.kind === "delete"
              ? `${p.reason}. ${p.side === "remote" ? t("sync.syncView.server") : t("sync.syncView.pc")}: ${when(p.side === "remote" ? p.remote : p.local)}`
              : t("sync.syncView.pc_server", {
            reason: p.reason,
            when: when(p.local),
            when2: when(p.remote)
          })}
        </div>
      </div>
      <Select value={props.value} onChange={props.onChange} options={choicesFor(p)} className="rs-choice" field={`choice-${p.key}`} />
    </div>
  );
}

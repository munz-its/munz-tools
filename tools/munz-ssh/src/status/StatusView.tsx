// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { api, toInput, type Server } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { Modal } from "../overlays/Modal";
import { Select } from "../ui/Select";
import { useStore } from "../store";
import { openTerminal } from "../tabs";
import { LogsDrawer, type LogTarget } from "./LogsDrawer";
import { bytes, ensureMonListener, kexOf, num, pct, refreshKex, unitName, uptime, useKex, useMon, warnings, type MonState } from "./monitor";
import { t, locale } from "../i18n";

const ALL = "__all__";
const NONE = "__none__";

export function StatusView() {
  const library = useStore((s) => s.library);
  const settings = useStore((s) => s.settings);
  const unlocked = useStore((s) => !!s.status?.unlocked);
  const byId = useMon((s) => s.byId);
  // Stand des Schlüsseltauschs nachladen. Die Status-Verbindungen tragen ihn selbst ein.
  useEffect(() => {
    if (!unlocked) return;
    refreshKex();
    const id = window.setInterval(refreshKex, 30_000);
    return () => window.clearInterval(id);
  }, [unlocked]);
  const [group, setGroup] = useState<string>(ALL);
  const [open, setOpen] = useState<string | null>(null);
  const [pick, setPick] = useState(false);
  const [logs, setLogs] = useState<LogTarget | null>(null);
  const [docVisible, setDocVisible] = useState(!document.hidden);
  const interval = settings?.status_interval ?? 5;

  const enabled = useMemo(
    () => (library?.servers ?? []).filter((s) => s.status_enabled).sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true })),
    [library],
  );
  const groups = (library?.groups ?? []).filter((g) => enabled.some((s) => s.group_id === g.id));
  const shown = enabled.filter((s) => (group === ALL ? true : group === NONE ? !s.group_id : s.group_id === group));
  const ids = shown.map((s) => s.id).join(",");

  useEffect(() => {
    const on = () => setDocVisible(!document.hidden);
    document.addEventListener("visibilitychange", on);
    return () => document.removeEventListener("visibilitychange", on);
  }, []);

  // Nur abfragen, solange die Übersicht zu sehen ist
  useEffect(() => {
    if (!unlocked || !docVisible || !ids) {
      void api.monitorStop();
      return;
    }
    ensureMonListener();
    void api.monitorStart(ids.split(","), interval);
    return () => void api.monitorStop();
  }, [ids, interval, unlocked, docVisible]);

  // Gruppe weg, Filter zurücksetzen
  useEffect(() => {
    if (group !== ALL && group !== NONE && !groups.some((g) => g.id === group)) setGroup(ALL);
  }, [groups.length]);

  if (!library) return null;

  return (
    <div className="page wide status-page">
      <div className="page-head">
        <h1>{t("status.statusView.status")}</h1>
        <span className="sp" />
        {groups.length > 0 && (
          <Select
            className="auto"
            value={group}
            onChange={setGroup}
            label={t("status.statusView.gruppe")}
            field="status-group"
            options={[
              { value: ALL, label: t("status.statusView.alle_gruppen") },
              ...groups.map((g) => ({ value: g.id, label: g.name })),
              ...(enabled.some((s) => !s.group_id) ? [{ value: NONE, label: t("status.statusView.ohne_gruppe") }] : []),
            ]}
          />
        )}
        <button className="btn" onClick={() => setPick(true)} data-action="status-pick">
          <Icon name="server" size={15} />{t("status.statusView.server_auswaehlen")}</button>
      </div>
      <p className="lead">{t("status.statusView.aktualisiert_alle_sekunden_solange_diese", {
          interval: interval
        })}</p>

      {enabled.length === 0 ? (
        <div className="empty left">
          <h3>{t("status.statusView.noch_kein_server_in_der")}</h3>
          <p>{t("status.statusView.waehl_die_server_aus_die")}</p>
          <button className="btn pri" onClick={() => setPick(true)}>{t("status.statusView.server_auswaehlen")}</button>
        </div>
      ) : (
        <div className="mon-list" role="list">
          <div className="mon-head" aria-hidden>
            <span />
            <span>{t("status.statusView.server")}</span>
            <span>{t("status.statusView.cpu")}</span>
            <span>{t("status.statusView.ram")}</span>
            <span>{t("status.statusView.platte")}</span>
            <span>{t("status.statusView.last")}</span>
            <span>{t("status.statusView.laufzeit")}</span>
            <span>{t("status.statusView.hinweise")}</span>
            <span />
          </div>
          {shown.map((s) => (
            <MonRow
              key={s.id}
              server={s}
              st={byId[s.id]}
              open={open === s.id}
              onToggle={() => setOpen(open === s.id ? null : s.id)}
              onLogs={setLogs}
            />
          ))}
        </div>
      )}
      <PickServers open={pick} onClose={() => setPick(false)} />
      <LogsDrawerHost target={logs} onClose={() => setLogs(null)} />
    </div>
  );
}

function LogsDrawerHost(props: { target: LogTarget | null; onClose: () => void }) {
  const ex = useExit(props.target);
  if (!ex) return null;
  return <LogsDrawer target={ex.item} closing={ex.closing} onClose={props.onClose} />;
}

// ---------------------------------------------------------------- Zeile

function Bar(props: { value: number | null; label: string; sub?: string }) {
  const v = props.value ?? 0;
  const lvl = v >= 90 ? "bad" : v >= 75 ? "warn" : "";
  return (
    <span className="mon-bar" title={props.sub}>
      <span className="v">{props.value === null ? "–" : props.label}</span>
      <span className={`track ${lvl}`}>
        <span className="fill" style={{ width: `${Math.min(100, Math.max(0, v))}%` }} />
      </span>
    </span>
  );
}

function MonRow(props: { server: Server; st: MonState | undefined; open: boolean; onToggle: () => void; onLogs: (t: LogTarget) => void }) {
  const { server: s, st } = props;
  const d = st?.data ?? null;
  const kex = useKex((k) => kexOf(k.list, s));
  const warn = d ? warnings(d, s, kex) : [];
  const mem = d ? pct(d.mem_used, d.mem_total) : null;
  const disk = d?.disks.length ? d.disks.reduce((a, b) => (pct(b.used, b.size) > pct(a.used, a.size) ? b : a)) : null;
  const dot = !st || st.state === "connecting" ? "wait" : st.state === "error" ? "bad" : warn.some((w) => w.level === "bad") ? "bad" : warn.length ? "warn" : "ok";
  return (
    <div className={`mon-item ${props.open ? "open" : ""}`} role="listitem" data-mon={s.id}>
      <div
        className="mon-row"
        role="button"
        tabIndex={0}
        onClick={props.onToggle}
        onKeyDown={(e) => {
          if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
            e.preventDefault();
            props.onToggle();
          }
        }}
        aria-expanded={props.open}
      >
        <span className={`dot ${dot}`} />
        <span className="mon-name">
          <span className="title">{s.name}</span>
          <span className="sub mono">{d?.hostname && d.hostname !== s.host ? `${d.hostname} · ${s.host}` : s.host}</span>
        </span>
        {st?.state === "error" && !d ? (
          <span className="mon-err" title={st.error ?? ""}>
            {st.error}
          </span>
        ) : !d ? (
          <span className="mon-err muted">{t("status.statusView.verbinde")}</span>
        ) : (
          <>
            <Bar value={d.cpu} label={d.cpu === null ? "–" : `${Math.round(d.cpu)} %`} sub={t("status.statusView.kerne", {
              cores: d.cores
            })} />
            <Bar value={mem} label={`${Math.round(mem ?? 0)} %`} sub={`${bytes(d.mem_used)} von ${bytes(d.mem_total)}`} />
            {disk ? (
              <Bar
                value={pct(disk.used, disk.size)}
                label={`${Math.round(pct(disk.used, disk.size))} %`}
                sub={t("status.statusView.disk_of", { mount: disk.mount, used: bytes(disk.used), size: bytes(disk.size) })}
              />
            ) : (
              <span className="muted">–</span>
            )}
            <span className="mono mon-load" title={t("status.statusView.last_ueber_1_5_und")}>
              {num(d.load[0])} <span className="muted">{num(d.load[1])} {num(d.load[2])}</span>
            </span>
            <span className="mon-up">{uptime(d.uptime)}</span>
            <span className="mon-warn">
              {st?.state === "error" && <span className="wchip bad" title={st.error ?? ""}>{t("status.statusView.abfrage_fehlgeschlagen")}</span>}
              {warn.slice(0, 2).map((w, i) => (
                <span key={i} className={`wchip ${w.level}`}>
                  {w.text}
                </span>
              ))}
              {warn.length > 2 && <span className="wchip more">+{warn.length - 2}</span>}
              {!warn.length && st?.state !== "error" && <span className="muted">{t("status.statusView.alles_in_ordnung")}</span>}
            </span>
          </>
        )}
        <button
          className="ib sm mon-remove"
          title={t("status.statusView.aus_status_entfernen")} aria-label={t("status.statusView.aus_status_entfernen")}
          onClick={(e) => {
            e.stopPropagation();
            void removeFromStatus(s);
          }}
          data-action="status-remove"
        >
          <Icon name="x" size={14} />
        </button>
        <Icon name="down" size={15} className="chev" />
      </div>
      {props.open && <Detail server={s} st={st} onLogs={props.onLogs} warn={warn} />}
    </div>
  );
}

/** Server aus der Übersicht nehmen. Die Abfrage und ihre Verbindung enden sofort. */
async function removeFromStatus(s: Server) {
  const st = useStore.getState();
  try {
    await api.serverSave({ ...toInput(s), status_enabled: false });
    await st.refreshLibrary();
    st.toast(t("status.statusView.ist_nicht_mehr_in_der", {
      name: s.name
    }), "success");
  } catch (e) {
    st.fail(e);
  }
}

// ---------------------------------------------------------------- Detail

type Kind = "pm2" | "docker" | "systemd";

function Detail(props: { server: Server; st: MonState | undefined; warn: ReturnType<typeof warnings>; onLogs: (t: LogTarget) => void }) {
  const { server: s, st } = props;
  const d = st?.data;
  const set = useStore((x) => x.set);
  if (!d) {
    return (
      <div className="mon-detail">
        {st?.error ? <div className="note bad">{st.error}</div> : <div className="muted">{t("status.statusView.noch_keine_daten")}</div>}
        <div className="row" style={{ marginTop: 10 }}>
          <button className="btn sm" onClick={() => openTerminal(s.id)}>
            <Icon name="terminal" size={14} />{t("status.statusView.terminal_oeffnen")}</button>
          <button className="btn sm ghost" onClick={() => set({ editor: { serverId: s.id } })}>{t("status.statusView.bearbeiten")}</button>
          <button className="btn sm ghost" onClick={() => void removeFromStatus(s)}>
            <Icon name="x" size={14} />{t("status.statusView.aus_status_entfernen")}</button>
        </div>
      </div>
    );
  }
  return (
    <div className="mon-detail">
      <div className="mon-sys">
        <span>{d.os || t("status.statusView.linux")}</span>
        <span>{t("status.statusView.kerne", {
            cores: d.cores
          })}</span>
        <span>{t("status.statusView.ram_von", {
            bytes: bytes(d.mem_used),
            bytes2: bytes(d.mem_total)
          })}</span>
        {d.swap_total > 0 && (
          <span>{t("status.statusView.swap_von", {
              bytes: bytes(d.swap_used),
              bytes2: bytes(d.swap_total)
            })}</span>
        )}
        {d.disks.map((x) => (
          <span key={x.mount} className="mono">{t("status.statusView.frei", {
              mount: x.mount,
              round: Math.round(pct(x.used, x.size)),
              bytes: bytes(x.size - x.used)
            })}</span>
        ))}
        <span className="sp" />
        {st?.ts && <span className="muted">{t("status.statusView.stand", {
            toLocaleTimeString: new Date(st.ts).toLocaleTimeString(locale())
          })}</span>}
        <button className="btn sm" onClick={() => openTerminal(s.id)}>
          <Icon name="terminal" size={14} />{t("status.statusView.terminal")}</button>
        <button className="btn sm ghost" onClick={() => set({ editor: { serverId: s.id } })} title={t("status.statusView.dienste_und_tunnel_festlegen")}>
          <Icon name="pencil" size={14} />{t("status.statusView.bearbeiten")}</button>
        <button className="btn sm ghost" onClick={() => void removeFromStatus(s)} data-action="status-remove-detail">
          <Icon name="x" size={14} />{t("status.statusView.aus_status_entfernen")}</button>
      </div>

      {props.warn.length > 2 && (
        <div className="mon-allwarn">
          {props.warn.map((w, i) => (
            <span key={i} className={`wchip ${w.level}`}>
              {w.text}
            </span>
          ))}
        </div>
      )}

      {d.pm2 && (
        <Section title="PM2" count={d.pm2.length} empty={t("status.statusView.keine_pm2_prozesse")}>
          {d.pm2.map((p) => (
            <Item
              key={p.id}
              server={s}
              kind="pm2"
              name={p.name}
              running={p.status === "online"}
              state={p.status}
              bad={p.status === "errored"}
              facts={[`CPU ${num(p.cpu, 1)} %`, bytes(p.mem), t("status.statusView.neustarts", {
                restarts: p.restarts
              })]}
              onLogs={props.onLogs}
            />
          ))}
        </Section>
      )}

      {d.docker && (
        <Section title={t("status.statusView.docker")} count={d.docker.length} empty={d.docker_error ?? t("status.statusView.keine_container")}>
          {d.docker.map((c) => (
            <Item
              key={c.id}
              server={s}
              kind="docker"
              name={c.name}
              sub={c.image}
              running={c.state === "running"}
              state={c.status || c.state}
              bad={/unhealthy/i.test(c.status) || c.state === "restarting"}
              onLogs={props.onLogs}
            />
          ))}
        </Section>
      )}
      {!d.docker && d.docker_error && <div className="note">{d.docker_error}</div>}

      {d.systemd && (
        <Section
          title="systemd"
          count={d.units.length}
          empty={s.systemd_units.length ? t("status.statusView.keine_angaben") : t("status.statusView.keine_fehlgeschlagenen_dienste_eigene_di")}
        >
          {d.units.map((u) => (
            <Item
              key={u.id}
              server={s}
              kind="systemd"
              name={u.id}
              label={unitName(u.id)}
              sub={u.description}
              running={u.active === "active"}
              state={`${u.active} (${u.sub})`}
              bad={u.active === "failed"}
              tag={u.failed_extra ? t("status.statusView.failed_tag") : undefined}
              onLogs={props.onLogs}
            />
          ))}
        </Section>
      )}
      {!d.pm2 && !d.docker && !d.systemd && <div className="muted">{t("status.statusView.weder_pm2_noch_docker_noch")}</div>}
    </div>
  );
}

function Section(props: { title: string; count: number; empty: string; children: ReactNode }) {
  return (
    <section className="mon-sec">
      <h3>
        {props.title} <span className="muted">{props.count}</span>
      </h3>
      {props.count === 0 ? <div className="muted mon-empty">{props.empty}</div> : <div className="mon-table">{props.children}</div>}
    </section>
  );
}

/** Titel der Rückfrage je Aktion */
const ACTION_TEXT: Record<string, string> = {
  start: "status.statusView.q_start",
  stop: "status.statusView.q_stop",
  restart: "status.statusView.q_restart",
};

function command(kind: Kind, action: string, name: string): string {
  if (kind === "pm2") return `pm2 ${action} ${name}`;
  if (kind === "docker") return `docker ${action} ${name}`;
  return `systemctl ${action} ${name}`;
}

function Item(props: {
  server: Server;
  kind: Kind;
  name: string;
  label?: string;
  sub?: string;
  running: boolean;
  state: string;
  bad?: boolean;
  tag?: string;
  facts?: string[];
  onLogs: (t: LogTarget) => void;
}) {
  const [busy, setBusy] = useState<string | null>(null);
  // Erfolg zeigt sich in der Zeile selbst, kurz neben den Knöpfen
  const [done, setDone] = useState<string | null>(null);
  const label = props.label ?? props.name;
  const act = async (action: "start" | "stop" | "restart") => {
    const st = useStore.getState();
    if (action !== "start") {
      const ok = await st.confirm({
        title: t(ACTION_TEXT[action], { label }),
        text: t("status.statusView.auf", {
          name: props.server.name
        }),
        code: command(props.kind, action, props.name),
        confirmLabel: action === "stop" ? t("status.statusView.stoppen") : t("status.statusView.neu_starten_2"),
        danger: action === "stop",
      });
      if (!ok) return;
    }
    setBusy(action);
    try {
      await api.monitorAction(props.server.id, props.kind, action, props.name);
      setDone(action);
      window.setTimeout(() => setDone((d) => (d === action ? null : d)), 4000);
    } catch (e) {
      st.fail(e);
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="mon-it" data-item={`${props.kind}:${props.name}`}>
      <span className={`dot ${props.bad ? "bad" : props.running ? "ok" : ""}`} />
      <span className="grow mon-it-name">
        <span className="title">
          {label}
          {props.tag && <span className="wchip bad">{props.tag}</span>}
        </span>
        {props.sub && <span className="sub">{props.sub}</span>}
      </span>
      <span className={`mon-it-state ${props.bad ? "bad-text" : ""}`}>{props.state}</span>
      {props.facts && (
        <span className="facts">
          {props.facts.map((f) => (
            <span key={f}>{f}</span>
          ))}
        </span>
      )}
      <span className="mon-acts">
        {busy && <span className="spinner" />}
        {done && !busy && (
          <span className="ok mon-done" role="status">
            {t(`status.statusView.done_${done}`)}
          </span>
        )}
        {!props.running ? (
          <button className="ib" title={t("status.statusView.starten")} aria-label={t("status.statusView.starten")} disabled={!!busy} onClick={() => void act("start")} data-act="start">
            <Icon name="play" size={14} />
          </button>
        ) : (
          <>
            <button className="ib" title={t("status.statusView.neu_starten_2")} aria-label={t("status.statusView.neu_starten_2")} disabled={!!busy} onClick={() => void act("restart")} data-act="restart">
              <Icon name="refresh" size={14} />
            </button>
            <button className="ib" title={t("status.statusView.stoppen")} aria-label={t("status.statusView.stoppen")} disabled={!!busy} onClick={() => void act("stop")} data-act="stop">
              <Icon name="stop" size={14} />
            </button>
          </>
        )}
        <button
          className="ib"
          title={t("status.statusView.logs")} aria-label={t("status.statusView.logs")}
          onClick={() => props.onLogs({ serverId: props.server.id, serverName: props.server.name, kind: props.kind, name: props.name, label })}
          data-act="logs"
        >
          <Icon name="list" size={14} />
        </button>
      </span>
    </div>
  );
}

// ---------------------------------------------------------------- Server auswählen

function PickServers(props: { open: boolean; onClose: () => void }) {
  const ex = useExit(props.open);
  if (!ex) return null;
  return <PickBody closing={ex.closing} onClose={props.onClose} />;
}

function PickBody(props: { closing: boolean; onClose: () => void }) {
  const library = useStore((s) => s.library)!;
  const [sel, setSel] = useState<Set<string>>(() => new Set(library.servers.filter((s) => s.status_enabled).map((s) => s.id)));
  const [busy, setBusy] = useState(false);
  const servers = [...library.servers].sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true }));
  const save = async () => {
    setBusy(true);
    const st = useStore.getState();
    try {
      for (const s of library.servers) {
        const want = sel.has(s.id);
        if (want !== s.status_enabled) await api.serverSave({ ...toInput(s), status_enabled: want });
      }
      await st.refreshLibrary();
      props.onClose();
    } catch (e) {
      st.fail(e);
    } finally {
      setBusy(false);
    }
  };
  const groupName = (id: string | null) => library.groups.find((g) => g.id === id)?.name;
  return (
    <Modal onClose={props.onClose} closing={props.closing} label={t("status.statusView.server_auswaehlen")}>
      <div className="modal-head">
        <h2>{t("status.statusView.server_in_der_uebersicht")}</h2>
        <p>{t("status.statusView.die_app_fragt_diese_server")}</p>
      </div>
      <div className="modal-body pick-list">
        {servers.length === 0 && <div className="muted">{t("status.statusView.noch_keine_server_angelegt")}</div>}
        {servers.map((s) => (
          <label key={s.id} className="pick-row" data-pick={s.id}>
            <input
              type="checkbox"
              checked={sel.has(s.id)}
              onChange={(e) => {
                const n = new Set(sel);
                if (e.target.checked) n.add(s.id);
                else n.delete(s.id);
                setSel(n);
              }}
            />
            <span className="grow">
              {s.name} <span className="muted mono">{s.host}</span>
            </span>
            {groupName(s.group_id) && <span className="muted">{groupName(s.group_id)}</span>}
          </label>
        ))}
      </div>
      <div className="modal-foot">
        {servers.length > 1 && (
          <button
            className="btn ghost"
            onClick={() => setSel(sel.size === servers.length ? new Set() : new Set(servers.map((s) => s.id)))}
          >
            {sel.size === servers.length ? t("status.statusView.keinen") : t("status.statusView.alle")}
          </button>
        )}
        <span className="sp" />
        <button className="btn" onClick={props.onClose}>{t("status.statusView.abbrechen")}</button>
        <button className="btn pri" disabled={busy} onClick={() => void save()} data-action="pick-save">
          {busy && <span className="spinner" />}{t("status.statusView.uebernehmen")}</button>
      </div>
    </Modal>
  );
}

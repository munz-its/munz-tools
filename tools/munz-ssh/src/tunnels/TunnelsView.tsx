// SPDX-License-Identifier: GPL-3.0-only
import { useState } from "react";
import { api, toInput, type Server, type Tunnel } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { useMenu } from "../overlays/Menu";
import { Drawer } from "../overlays/Modal";
import { Select } from "../ui/Select";
import { NumberField } from "../ui/NumberField";
import { logActivity, useStore } from "../store";
import { isActive, startTunnel, stopTunnel, tunnelAddress, tunnelLabel, tunnelTarget, useTunnels } from "./tunnels";
import { t } from "../i18n";

type EditReq = { serverId: string | null; tunnelId: string | null };

export function TunnelsView() {
  const library = useStore((s) => s.library);
  const byId = useTunnels((s) => s.byId);
  const [, , openAt, menuNode] = useMenu();
  const [edit, setEdit] = useState<EditReq | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  if (!library) return null;

  const servers = library.servers
    .filter((s) => s.tunnels.length > 0)
    .sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true }));
  const total = servers.reduce((n, s) => n + s.tunnels.length, 0);
  const running = Object.values(byId).filter(isActive).length;

  const remove = async (s: Server, tx: Tunnel) => {
    const st = useStore.getState();
    const ok = await st.confirm({
      title: t("tunnels.tunnelsView.tunnel_loeschen", {
        tunnelLabel: tunnelLabel(tx)
      }),
      text: t("tunnels.tunnelsView.der_tunnel_wird_aus_entfernt", {
        name: s.name,
        v: isActive(byId[tx.id]) ? t("tunnels.tunnelsView.und_beendet") : ""
      }),
      confirmLabel: t("tunnels.tunnelsView.loeschen"),
      danger: true,
    });
    if (!ok) return;
    try {
      if (isActive(byId[tx.id])) await stopTunnel(tx.id);
      await api.serverSave({ ...toInput(s), tunnels: s.tunnels.filter((x) => x.id !== tx.id) });
      await st.refreshLibrary();
    } catch (e) {
      st.fail(e);
    }
  };

  const toggle = async (s: Server, tx: Tunnel) => {
    if (isActive(byId[tx.id])) {
      await stopTunnel(tx.id);
      logActivity("tunnel", s.id, t("tunnels.tunnelsView.tunnel_beendet", {
        tunnelLabel: tunnelLabel(tx)
      }));
    } else if (await startTunnel(s, tx)) {
      logActivity("tunnel", s.id, t("tunnels.tunnelsView.tunnel_gestartet", {
        tunnelLabel: tunnelLabel(tx)
      }));
    }
  };

  const copy = async (tx: Tunnel) => {
    await navigator.clipboard.writeText(tunnelAddress(tx)).catch(() => {});
    setCopied(tx.id);
    window.setTimeout(() => setCopied((c) => (c === tx.id ? null : c)), 1400);
  };

  return (
    <div className="page wide">
      <div className="page-head">
        <h1>{t("tunnels.tunnelsView.tunnel")}</h1>
        {total > 0 && <span className="muted head-count">{running === 0 ? t("tunnels.tunnelsView.keiner_aktiv") : running === 1 ? t("tunnels.tunnelsView.t_1_aktiv") : t("tunnels.tunnelsView.n_active", { n: running })}</span>}
        <span className="sp" />
        <button
          className="btn pri"
          onClick={() => setEdit({ serverId: null, tunnelId: null })}
          disabled={!library.servers.length}
          data-action="new-tunnel"
        >
          <Icon name="plus" size={15} />{t("tunnels.tunnelsView.neuer_tunnel")}</button>
      </div>
      <p className="lead">{t("tunnels.tunnelsView.ein_lokaler_tunnel_macht_einen")}{" "}<span className="mono">127.0.0.1</span>{" "}{t("tunnels.tunnelsView.auf_diesem_pc_erreichbar_socks")}</p>

      {servers.length === 0 ? (
        <div className="empty left">
          <h3>{t("tunnels.tunnelsView.noch_keine_tunnel")}</h3>
          <p>{t("tunnels.tunnelsView.zum_beispiel")}{" "}<span className="mono">127.0.0.1:3307</span>{" "}{t("tunnels.tunnelsView.nach")}{" "}<span className="mono">127.0.0.1:3306</span>{" "}{t("tunnels.tunnelsView.auf_dem_server_um_die")}</p>
        </div>
      ) : (
        servers.map((s) => (
          <section className="sgroup" key={s.id}>
            <h2>
              {s.name} <span className="muted mono">{s.host}</span>
            </h2>
            <div className="plist">
              {s.tunnels.map((tx) => {
                const st = byId[tx.id];
                const on = isActive(st);
                const dot = !st || st.state === "stopped" ? "" : st.state === "running" ? "ok" : st.state === "error" ? "bad" : "wait";
                return (
                  <div className="prow tun-row" key={tx.id} data-tunnel={tx.id}>
                    <span className={`dot ${dot}`} />
                    <div className="grow" onDoubleClick={() => setEdit({ serverId: s.id, tunnelId: tx.id })}>
                      <div className="title">
                        {tunnelLabel(tx)}
                        {tx.auto && <span className="badge">{t("tunnels.tunnelsView.automatisch")}</span>}
                      </div>
                      <div className="sub mono">
                        {tunnelAddress(tx)} <Icon name="arrow" size={11} /> {tunnelTarget(tx)}
                      </div>
                      {st?.error && <div className={`sub ${st.state === "error" ? "bad-text" : ""}`}>{st.error}</div>}
                    </div>
                    <div className="facts">
                      <span>{tx.kind === "socks" ? "SOCKS" : t("tunnels.tunnelsView.lokal")}</span>
                      <span className="muted" data-state={st?.state ?? "stopped"}>
                        {!st || st.state === "stopped"
                          ? t("tunnels.tunnelsView.state_off")
                          : st.state === "starting"
                            ? t("tunnels.tunnelsView.state_starting")
                            : st.state === "error"
                              ? t("tunnels.tunnelsView.fehler")
                              : st.connections === 1
                                ? t("tunnels.tunnelsView.t_1_verbindung")
                                : t("tunnels.tunnelsView.verbindungen", {
                          connections: st.connections
                        })}
                      </span>
                    </div>
                    <button className="ib" title={copied === tx.id ? t("tunnels.tunnelsView.copied", { addr: tunnelAddress(tx) }) : t("tunnels.tunnelsView.copy_addr", { addr: tunnelAddress(tx) })} aria-label={copied === tx.id ? t("tunnels.tunnelsView.copied", { addr: tunnelAddress(tx) }) : t("tunnels.tunnelsView.copy_addr", { addr: tunnelAddress(tx) })} onClick={() => void copy(tx)}>
                      <Icon name={copied === tx.id ? "check" : "copy"} size={15} />
                    </button>
                    <button
                      className={`btn sm ${on ? "" : "sec"}`}
                      onClick={() => void toggle(s, tx)}
                      disabled={st?.state === "starting"}
                      data-action="toggle-tunnel"
                    >
                      <Icon name={on ? "stop" : "play"} size={13} />
                      {on ? t("tunnels.tunnelsView.beenden") : t("tunnels.tunnelsView.starten")}
                    </button>
                    <button
                      className="ib"
                      title={t("tunnels.tunnelsView.mehr")} aria-label={t("tunnels.tunnelsView.mehr")}
                      onClick={(e) =>
                        openAt(e.currentTarget, [
                          { label: t("tunnels.tunnelsView.bearbeiten"), icon: "pencil", onClick: () => setEdit({ serverId: s.id, tunnelId: tx.id }) },
                          { label: t("tunnels.tunnelsView.server_bearbeiten"), icon: "server", onClick: () => useStore.getState().set({ editor: { serverId: s.id } }) },
                          "-",
                          { label: t("tunnels.tunnelsView.loeschen"), icon: "trash", danger: true, onClick: () => void remove(s, tx) },
                        ])
                      }
                    >
                      <Icon name="more" size={16} />
                    </button>
                  </div>
                );
              })}
            </div>
          </section>
        ))
      )}
      {menuNode}
      <TunnelEditor req={edit} onClose={() => setEdit(null)} />
    </div>
  );
}

// ---------------------------------------------------------------- Editor

function TunnelEditor(props: { req: EditReq | null; onClose: () => void }) {
  const ex = useExit(props.req);
  if (!ex) return null;
  return <EditorBody req={ex.item} closing={ex.closing} onClose={props.onClose} />;
}

function EditorBody(props: { req: EditReq; closing: boolean; onClose: () => void }) {
  const library = useStore((s) => s.library)!;
  const servers = [...library.servers].sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true }));
  const startServer = library.servers.find((s) => s.id === props.req.serverId);
  const existing = startServer?.tunnels.find((tx) => tx.id === props.req.tunnelId);
  const [serverId, setServerId] = useState(startServer?.id ?? servers[0]?.id ?? "");
  const [tx, setT] = useState<Tunnel>(
    () =>
      existing ?? {
        id: "",
        name: "",
        kind: "local",
        local_port: nextPort(library.servers),
        remote_host: "127.0.0.1",
        remote_port: 3306,
        auto: true,
      },
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const running = existing ? isActive(useTunnels.getState().byId[existing.id]) : false;
  const up = (p: Partial<Tunnel>) => setT((x) => ({ ...x, ...p }));

  const save = async () => {
    const server = library.servers.find((s) => s.id === serverId);
    if (!server) return;
    const clash = library.servers
      .flatMap((s) => s.tunnels.map((x) => ({ s, x })))
      .find(({ x }) => x.id !== tx.id && Number(x.local_port) === Number(tx.local_port));
    if (clash) {
      setError(t("tunnels.tunnelsView.port_nutzt_schon_der_tunnel", {
        local_port: tx.local_port,
        tunnelLabel: tunnelLabel(clash.x),
        name: clash.s.name
      }));
      return;
    }
    setBusy(true);
    setError(null);
    const st = useStore.getState();
    try {
      const clean = { ...tx, local_port: Number(tx.local_port) || 0, remote_port: Number(tx.remote_port) || 0 };
      const tunnels = existing ? server.tunnels.map((x) => (x.id === existing.id ? clean : x)) : [...server.tunnels, clean];
      await api.serverSave({ ...toInput(server), tunnels });
      await st.refreshLibrary();
      // Laufenden Tunnel mit den neuen Werten neu starten
      if (running && existing) {
        await stopTunnel(existing.id);
        const fresh = useStore.getState().library?.servers.find((s) => s.id === server.id);
        const nt = fresh?.tunnels.find((x) => x.id === existing.id);
        if (fresh && nt) await startTunnel(fresh, nt);
      }
      props.onClose();
    } catch (e) {
      setError(String(e).replace(/^Error: /, ""));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Drawer
      title={existing ? tunnelLabel(existing) : t("tunnels.tunnelsView.neuer_tunnel")}
      closing={props.closing}
      onClose={props.onClose}
      onSubmit={() => void save()}
      foot={
        <>
          <span className="sp" />
          <button type="button" className="btn" onClick={props.onClose}>{t("tunnels.tunnelsView.abbrechen")}</button>
          <button type="submit" className="btn pri" disabled={busy || !serverId} data-action="save-tunnel">
            {busy && <span className="spinner" />}
            {existing ? t("tunnels.tunnelsView.speichern") : t("tunnels.tunnelsView.anlegen")}
          </button>
        </>
      }
    >
      <div className="field">
        <label htmlFor="t-server">{t("tunnels.tunnelsView.server")}</label>
        <Select
          id="t-server"
          value={serverId}
          disabled={!!existing}
          onChange={setServerId}
          options={servers.map((s) => ({ value: s.id, label: s.name, hint: s.host }))}
        />
      </div>
      <div className="field">
        <label htmlFor="t-name">{t("tunnels.tunnelsView.name")}</label>
        <input id="t-name" className="input" placeholder={t("tunnels.tunnelsView.z_b_mysql")} value={tx.name} onChange={(e) => up({ name: e.target.value })} />
      </div>
      <div className="field">
        <label>{t("tunnels.tunnelsView.art")}</label>
        <div className="seg" role="radiogroup">
          {(["local", "socks"] as const).map((k) => (
            <button type="button" key={k} role="radio" aria-checked={tx.kind === k} className={tx.kind === k ? "on" : ""} onClick={() => up({ kind: k })}>
              {k === "local" ? t("tunnels.tunnelsView.lokal") : "SOCKS"}
            </button>
          ))}
        </div>
      </div>
      <div className="field">
        <label htmlFor="t-lport">{t("tunnels.tunnelsView.lokaler_port")}</label>
        <div className="row">
          <span className="lbl mono muted">127.0.0.1:</span>
          <NumberField
            id="t-lport"
            className="port"
            value={tx.local_port}
            onChange={(n) => up({ local_port: n })}
          />
        </div>
        <div className="hint">{t("tunnels.tunnelsView.ports_unter_1024_brauchen_unter")}</div>
      </div>
      {tx.kind === "local" ? (
        <div className="field">
          <label htmlFor="t-host">{t("tunnels.tunnelsView.ziel_aus_sicht_des_servers")}</label>
          <div className="row">
            <input
              id="t-host"
              className="input mono grow"
              placeholder="127.0.0.1"
              value={tx.remote_host}
              spellCheck={false}
              onChange={(e) => up({ remote_host: e.target.value })}
            />
            <NumberField
              className="port"
              label="Ziel-Port"
              value={tx.remote_port}
              onChange={(n) => up({ remote_port: n })}
            />
          </div>
          <div className="hint">
            <span className="mono">127.0.0.1</span>{" "}{t("tunnels.tunnelsView.ist_der_server_selbst_ein")}</div>
        </div>
      ) : (
        <div className="note">{t("tunnels.tunnelsView.trag_im_programm")}{" "}<span className="mono">{t("tunnels.tunnelsView.socks5")}</span>{t("tunnels.tunnelsView.host")}{" "}<span className="mono">127.0.0.1</span>{" "}{t("tunnels.tunnelsView.und_port")}{" "}
          <span className="mono">{tx.local_port || "..."}</span>{" "}{t("tunnels.tunnelsView.als_proxy_ein")}</div>
      )}
      <label className="ed-toggle">
        <span className="text">
          <span className="t">{t("tunnels.tunnelsView.automatisch_starten")}</span>
          <span className="d">{t("tunnels.tunnelsView.startet_mit_dem_ersten_terminal")}</span>
        </span>
        <span className="switch">
          <input type="checkbox" checked={tx.auto} onChange={(e) => up({ auto: e.target.checked })} />
          <span className="track" />
        </span>
      </label>
      {running && <div className="note">{t("tunnels.tunnelsView.der_tunnel_laeuft_gerade_beim")}</div>}
      {error && <div className="note bad">{error}</div>}
    </Drawer>
  );
}

function nextPort(servers: Server[]): number {
  const used = new Set(servers.flatMap((s) => s.tunnels.map((tx) => Number(tx.local_port))));
  let p = 3307;
  while (used.has(p)) p++;
  return p;
}

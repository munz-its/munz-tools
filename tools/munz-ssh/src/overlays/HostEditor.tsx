// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useState } from "react";
import { api, type AuthMethod, type KexHost, type ServerInput, type Tunnel } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { useStore } from "../store";
import { openTerminal } from "../tabs";
import { parseAddress } from "../util";
import { Drawer } from "./Modal";
import { Select } from "../ui/Select";
import { NumberField } from "../ui/NumberField";
import { t } from "../i18n";

const NEW_GROUP = "__new__";

/** Adresse aus der Schnellsuche übernehmen, Name ist zuerst der Host */
function fromAddress(raw: string | undefined): Partial<ServerInput> {
  if (!raw?.trim()) return {};
  const a = parseAddress(raw);
  if (!a.host) return {};
  return { name: a.host, host: a.host, ...(a.username ? { username: a.username } : {}), ...(a.port ? { port: a.port } : {}) };
}

export function HostEditor() {
  const editor = useStore((s) => s.editor);
  const ex = useExit(editor);
  if (!ex) return null;
  return <EditorBody serverId={ex.item.serverId} address={ex.item.address} closing={ex.closing} />;
}

function EditorBody(props: { serverId: string | null; address?: string; closing: boolean }) {
  const library = useStore((s) => s.library);
  const set = useStore((s) => s.set);
  const lastImportedKey = useStore((s) => s.lastImportedKey);
  const overlayOpen = useStore((s) => s.keyImportOpen || s.tagsOpen);
  const refresh = useStore((s) => s.refreshLibrary);
  const { fail, confirm } = useStore.getState();
  const existing = props.serverId ? library?.servers.find((s) => s.id === props.serverId) : undefined;

  const [form, setForm] = useState<ServerInput>(() =>
    existing
      ? {
          id: existing.id,
          name: existing.name,
          host: existing.host,
          port: existing.port,
          username: existing.username,
          auth: existing.auth,
          password: null,
          key_id: existing.key_id,
          group_id: existing.group_id,
          tag_ids: existing.tag_ids,
          favorite: existing.favorite,
          notes: existing.notes,
          sftp_start_dir: existing.sftp_start_dir ?? "",
          status_enabled: existing.status_enabled,
          systemd_units: existing.systemd_units,
          tunnels: existing.tunnels,
        }
      : { ...blank(), key_id: library?.keys[0]?.id ?? null, group_id: groupFromFilter(), ...fromAddress(props.address) },
  );
  const [showPw, setShowPw] = useState(false);
  const [busy, setBusy] = useState(false);
  const [newGroup, setNewGroup] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (lastImportedKey) {
      setForm((f) => ({ ...f, auth: "key", key_id: lastImportedKey }));
      set({ lastImportedKey: null });
    }
  }, [lastImportedKey]);

  if (!library) return null;
  const close = () => set({ editor: null });
  const up = (p: Partial<ServerInput>) => setForm((f) => ({ ...f, ...p }));

  // Großzügig lesen: "root@host:2222" oder "ssh -p 2222 root@host"
  const readAddress = (raw: string) => {
    if (!/[@\s:]/.test(raw.trim())) return;
    const a = parseAddress(raw);
    if (!a.host) return;
    up({ host: a.host, ...(a.username ? { username: a.username } : {}), ...(a.port ? { port: a.port } : {}) });
  };

  const save = async (connect: boolean) => {
    if (!form.host.trim()) {
      setError(t("overlays.hostEditor.trag_eine_adresse_ein"));
      return;
    }
    const others = library.servers.filter((s) => s.id !== form.id).flatMap((s) => s.tunnels.map((tx) => ({ s, t: tx })));
    const clash = form.tunnels
      .map((tx) => others.find((o) => Number(o.t.local_port) === Number(tx.local_port)))
      .find(Boolean);
    if (clash) {
      setError(t("overlays.hostEditor.port_nutzt_schon_ein_tunnel", {
        local_port: clash.t.local_port,
        name: clash.s.name
      }));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      let groupId = form.group_id;
      if (newGroup !== null && newGroup.trim()) groupId = await api.groupSave({ id: null, name: newGroup.trim() });
      const id = await api.serverSave({
        ...form,
        group_id: groupId,
        port: Number(form.port) || 22,
        tunnels: form.tunnels.map((tx) => ({ ...tx, local_port: Number(tx.local_port) || 0, remote_port: Number(tx.remote_port) || 0 })),
      });
      await refresh();
      useStore.getState().set({ selected: id });
      close();
      if (connect) openTerminal(id);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!existing) return;
    const ok = await confirm({
      title: t("overlays.hostEditor.loeschen", {
        name: existing.name
      }),
      text: t("overlays.hostEditor.der_server_und_sein_gespeichertes"),
      confirmLabel: t("overlays.hostEditor.loeschen_2"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.serverDelete(existing.id);
      await refresh();
      close();
    } catch (e) {
      fail(e);
    }
  };

  const toggleTag = (id: string) =>
    up({ tag_ids: form.tag_ids.includes(id) ? form.tag_ids.filter((tx) => tx !== id) : [...form.tag_ids, id] });

  return (
    <Drawer
      title={existing ? existing.name : t("overlays.hostEditor.neuer_server")}
      closing={props.closing}
      inactive={overlayOpen}
      onClose={close}
      onSubmit={() => void save(!existing)}
      head={
        <button
          type="button"
          className={`ib ${form.favorite ? "on" : ""}`}
          title={form.favorite ? t("overlays.hostEditor.aus_favoriten_entfernen") : t("overlays.hostEditor.zu_favoriten")} aria-label={form.favorite ? t("overlays.hostEditor.aus_favoriten_entfernen") : t("overlays.hostEditor.zu_favoriten")}
          aria-pressed={form.favorite}
          onClick={() => up({ favorite: !form.favorite })}
        >
          <Icon name="star" size={17} className={form.favorite ? "filled" : ""} />
        </button>
      }
      foot={
        <>
          {existing && (
            <button type="button" className="btn ghost danger-text" onClick={() => void remove()}>
              <Icon name="trash" size={15} />{t("overlays.hostEditor.loeschen_2")}</button>
          )}
          <span className="sp" />
          <button type="button" className="btn" disabled={busy} onClick={() => void save(!!existing)}>
            {existing ? t("overlays.hostEditor.speichern_und_verbinden") : t("overlays.hostEditor.nur_anlegen")}
          </button>
          <button type="submit" className="btn pri" disabled={busy} data-action="save-server">
            {busy && <span className="spinner" />}
            {existing ? t("overlays.hostEditor.speichern") : t("overlays.hostEditor.anlegen_und_verbinden")}
          </button>
        </>
      }
    >
      <div className="field">
        <label htmlFor="f-host">{t("overlays.hostEditor.adresse")}</label>
        <div className="row">
          <input
            id="f-host"
            className="input mono grow"
            autoFocus={!existing}
            placeholder={t("overlays.hostEditor.server_example_de_oder_root")}
            value={form.host}
            spellCheck={false}
            onChange={(e) => up({ host: e.target.value })}
            onBlur={(e) => readAddress(e.target.value)}
            onPaste={(e) => {
              const tx = e.clipboardData.getData("text");
              if (/[@\s:]/.test(tx.trim())) {
                e.preventDefault();
                readAddress(tx);
              }
            }}
          />
          <NumberField
            className="port"
            label={t("overlays.hostEditor.port")}
            title={t("overlays.hostEditor.port")}
            value={form.port}
            onChange={(n) => up({ port: n })}
          />
        </div>
      </div>

      <div className="field">
        <label htmlFor="f-name">{t("overlays.hostEditor.name")}</label>
        <input
          id="f-name"
          className="input"
          placeholder={form.host || t("overlays.hostEditor.z_b_api_server")}
          value={form.name}
          onChange={(e) => up({ name: e.target.value })}
        />
      </div>

      <div className="field">
        <label htmlFor="f-user">{t("overlays.hostEditor.benutzer")}</label>
        <input
          id="f-user"
          className="input mono"
          placeholder="root"
          value={form.username}
          spellCheck={false}
          onChange={(e) => up({ username: e.target.value })}
        />
      </div>

      <div className="field">
        <label>{t("overlays.hostEditor.anmeldung")}</label>
        <div className="seg" role="radiogroup">
          {(["password", "key"] as AuthMethod[]).map((m) => (
            <button
              type="button"
              key={m}
              role="radio"
              aria-checked={form.auth === m}
              className={form.auth === m ? "on" : ""}
              onClick={() => up({ auth: m, key_id: m === "key" ? (form.key_id ?? library.keys[0]?.id ?? null) : form.key_id })}
            >
              {m === "password" ? t("overlays.hostEditor.passwort") : "SSH-Key"}
            </button>
          ))}
        </div>
      </div>

      {form.auth === "password" ? (
        <div className="field">
          <label htmlFor="f-pw">{t("overlays.hostEditor.passwort")}</label>
          <div className="input-wrap">
            <input
              id="f-pw"
              className="input"
              type={showPw ? "text" : "password"}
              placeholder={existing?.has_password ? t("overlays.hostEditor.gespeichert_leer_lassen_um_es") : ""}
              value={form.password ?? ""}
              autoComplete="new-password"
              onChange={(e) => up({ password: e.target.value === "" ? null : e.target.value })}
            />
            <button type="button" className="ib" onClick={() => setShowPw(!showPw)} title={showPw ? t("overlays.hostEditor.verbergen") : t("overlays.hostEditor.anzeigen")} aria-label={showPw ? t("overlays.hostEditor.verbergen") : t("overlays.hostEditor.anzeigen")}>
              <Icon name={showPw ? "eyeOff" : "eye"} size={15} />
            </button>
          </div>
        </div>
      ) : (
        <div className="field">
          <label htmlFor="f-key">{t("overlays.hostEditor.ssh_key")}</label>
          {library.keys.length === 0 ? (
            <button type="button" className="btn" onClick={() => set({ keyImportOpen: true })}>
              <Icon name="plus" size={15} />{t("overlays.hostEditor.key_importieren")}</button>
          ) : (
            <div className="row">
              <Select
                id="f-key"
                className="grow"
                value={form.key_id ?? ""}
                onChange={(v) => up({ key_id: v || null })}
                options={library.keys.map((k) => ({ value: k.id, label: k.name, hint: k.algorithm }))}
              />
              <button type="button" className="btn" onClick={() => set({ keyImportOpen: true })}>{t("overlays.hostEditor.importieren")}</button>
            </div>
          )}
        </div>
      )}

      <div className="field">
        <label htmlFor="f-group">{t("overlays.hostEditor.gruppe")}</label>
        {newGroup === null ? (
          <Select
            id="f-group"
            value={form.group_id ?? ""}
            onChange={(v) => {
              if (v === NEW_GROUP) setNewGroup("");
              else up({ group_id: v || null });
            }}
            options={[
              { value: "", label: t("overlays.hostEditor.ohne_gruppe") },
              ...library.groups.map((g) => ({ value: g.id, label: g.name })),
              { value: NEW_GROUP, label: t("overlays.hostEditor.neue_gruppe") },
            ]}
          />
        ) : (
          <div className="row">
            <input
              className="input grow"
              autoFocus
              placeholder={t("overlays.hostEditor.name_der_neuen_gruppe")}
              value={newGroup}
              onChange={(e) => setNewGroup(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.stopPropagation();
                  setNewGroup(null);
                }
              }}
            />
            <button type="button" className="btn ghost" onClick={() => setNewGroup(null)}>{t("overlays.hostEditor.abbrechen")}</button>
          </div>
        )}
      </div>

      <div className="field">
        <label>{t("overlays.hostEditor.tags")}</label>
        <div className="chips">
          {library.tags.map((tx) => (
            <button
              type="button"
              key={tx.id}
              className={`chip ${form.tag_ids.includes(tx.id) ? "on" : ""}`}
              aria-pressed={form.tag_ids.includes(tx.id)}
              onClick={() => toggleTag(tx.id)}
            >
              <span className="sw" style={{ background: tx.color }} />
              {tx.name}
            </button>
          ))}
          <button type="button" className="btn ghost sm" onClick={() => set({ tagsOpen: true })}>
            {library.tags.length ? t("overlays.hostEditor.tags_verwalten") : t("overlays.hostEditor.tag_anlegen")}
          </button>
        </div>
      </div>

      <div className="field">
        <label htmlFor="f-sftp">{t("overlays.hostEditor.sftp_startordner")}</label>
        <input
          id="f-sftp"
          className="input mono"
          placeholder={t("overlays.hostEditor.leer_bedeutet_home_ordner")}
          value={form.sftp_start_dir}
          spellCheck={false}
          onChange={(e) => up({ sftp_start_dir: e.target.value })}
        />
      </div>

      <div className="field">
        <label htmlFor="f-notes">{t("overlays.hostEditor.notizen")}</label>
        <textarea
          id="f-notes"
          className="textarea"
          rows={3}
          placeholder={t("overlays.hostEditor.projektordner_dienste_besonderheiten")}
          value={form.notes}
          onChange={(e) => up({ notes: e.target.value })}
        />
      </div>

      <div className="ed-sec">{t("overlays.hostEditor.ueberwachung")}</div>
      <label className="ed-toggle">
        <span className="text">
          <span className="t">{t("overlays.hostEditor.in_der_status_uebersicht")}</span>
          <span className="d">{t("overlays.hostEditor.zeigt_cpu_ram_platten_und")}</span>
        </span>
        <span className="switch">
          <input
            type="checkbox"
            data-field="status-enabled"
            checked={form.status_enabled}
            onChange={(e) => up({ status_enabled: e.target.checked })}
          />
          <span className="track" />
        </span>
      </label>
      <UnitsField units={form.systemd_units} onChange={(systemd_units) => up({ systemd_units })} />

      <div className="ed-sec">{t("overlays.hostEditor.tunnel")}</div>
      <TunnelList tunnels={form.tunnels} onChange={(tunnels) => up({ tunnels })} />

      {existing && (
        <>
          <div className="ed-sec">{t("overlays.hostEditor.verschluesselung")}</div>
          <KexLine host={existing.host} port={existing.port} />
        </>
      )}

      {error && <div className="note bad">{error}</div>}
    </Drawer>
  );
}

function groupFromFilter(): string | null {
  const f = useStore.getState().filter;
  return f.kind === "group" ? f.id : null;
}

function blank(): ServerInput {
  return {
    id: null,
    name: "",
    host: "",
    port: 22,
    username: "root",
    auth: "password",
    password: null,
    key_id: null,
    group_id: null,
    tag_ids: [],
    favorite: false,
    notes: "",
    sftp_start_dir: "",
    status_enabled: false,
    systemd_units: [],
    tunnels: [],
  };
}

function UnitsField(props: { units: string[]; onChange: (u: string[]) => void }) {
  const [text, setText] = useState("");
  const add = () => {
    const parts = text
      .split(/[\s,]+/)
      .map((p) => p.trim())
      .filter(Boolean);
    if (!parts.length) return;
    const next = [...props.units];
    for (const p of parts) if (!next.includes(p)) next.push(p);
    props.onChange(next);
    setText("");
  };
  return (
    <div className="field">
      <label htmlFor="f-units">{t("overlays.hostEditor.systemd_dienste")}</label>
      {props.units.length > 0 && (
        <div className="chips unit-chips">
          {props.units.map((u) => (
            <span key={u} className="chip on mono">
              {u}
              <button
                type="button"
                className="chip-x"
                title={t("overlays.hostEditor.unit_remove", { u })} aria-label={t("overlays.hostEditor.unit_remove", { u })}
                onClick={() => props.onChange(props.units.filter((x) => x !== u))}
              >
                <Icon name="x" size={12} />
              </button>
            </span>
          ))}
        </div>
      )}
      <div className="row">
        <input
          id="f-units"
          className="input mono grow"
          placeholder={t("overlays.hostEditor.nginx_docker_mysql")}
          value={text}
          spellCheck={false}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              add();
            }
          }}
          onBlur={add}
        />
        <button type="button" className="btn" onClick={add} disabled={!text.trim()}>{t("overlays.hostEditor.hinzufuegen")}</button>
      </div>
      <div className="hint">{t("overlays.hostEditor.fehlgeschlagene_dienste_zeigt_die_uebers")}</div>
    </div>
  );
}

function freePort(list: Tunnel[]): number {
  let p = 8080;
  while (list.some((tx) => Number(tx.local_port) === p)) p++;
  return p;
}

function TunnelList(props: { tunnels: Tunnel[]; onChange: (t: Tunnel[]) => void }) {
  const upd = (i: number, p: Partial<Tunnel>) => props.onChange(props.tunnels.map((tx, j) => (j === i ? { ...tx, ...p } : tx)));
  const add = () =>
    props.onChange([
      ...props.tunnels,
      { id: "", name: "", kind: "local", local_port: freePort(props.tunnels), remote_host: "127.0.0.1", remote_port: 80, auto: true },
    ]);
  return (
    <div className="field tunnel-edit">
      {props.tunnels.length === 0 && (
        <div className="hint" style={{ marginTop: 0, marginBottom: 8 }}>{t("overlays.hostEditor.ein_lokaler_tunnel_macht_einen")}</div>
      )}
      {props.tunnels.map((tx, i) => (
        <div className="tun-card" key={tx.id || `n${i}`} data-tunnel-index={i}>
          <div className="row">
            <input
              className="input grow"
              placeholder={t("overlays.hostEditor.name_z_b_mysql")}
              value={tx.name}
              onChange={(e) => upd(i, { name: e.target.value })}
            />
            <div className="seg sm" role="radiogroup">
              {(["local", "socks"] as const).map((k) => (
                <button
                  type="button"
                  key={k}
                  role="radio"
                  aria-checked={tx.kind === k}
                  className={tx.kind === k ? "on" : ""}
                  onClick={() => upd(i, { kind: k })}
                >
                  {k === "local" ? t("overlays.hostEditor.lokal") : "SOCKS"}
                </button>
              ))}
            </div>
            <button
              type="button"
              className="ib"
              title={t("overlays.hostEditor.tunnel_entfernen")} aria-label={t("overlays.hostEditor.tunnel_entfernen")}
              onClick={() => props.onChange(props.tunnels.filter((_, j) => j !== i))}
            >
              <Icon name="trash" size={15} />
            </button>
          </div>
          <div className="row tun-addr">
            <span className="lbl">{t("overlays.hostEditor.lokal")}</span>
            <span className="mono muted">127.0.0.1:</span>
            <NumberField
              className="port"
              label={t("overlays.hostEditor.lokaler_port")}
              title={t("overlays.hostEditor.lokaler_port_auf_diesem_pc")}
              value={tx.local_port}
              onChange={(n) => upd(i, { local_port: n })}
            />
          </div>
          <div className="row tun-addr">
            <span className="lbl">{t("overlays.hostEditor.ziel")}</span>
            {tx.kind === "local" ? (
              <>
                <input
                  className="input mono grow"
                  aria-label={t("overlays.hostEditor.ziel")}
                  title={t("overlays.hostEditor.ziel_aus_sicht_des_servers")}
                  placeholder="127.0.0.1"
                  value={tx.remote_host}
                  spellCheck={false}
                  onChange={(e) => upd(i, { remote_host: e.target.value })}
                />
                <span className="mono muted">:</span>
                <NumberField
                  className="port"
                  label="Ziel-Port"
                  title="Ziel-Port"
                  value={tx.remote_port}
                  onChange={(n) => upd(i, { remote_port: n })}
                />
              </>
            ) : (
              <span className="muted tun-socks">{t("overlays.hostEditor.beliebig_als_socks5_proxy_ueber")}</span>
            )}
          </div>
          <label className="tun-auto">
            <input type="checkbox" checked={tx.auto} onChange={(e) => upd(i, { auto: e.target.checked })} />{t("overlays.hostEditor.automatisch_mit_dem_ersten_terminal")}</label>
        </div>
      ))}
      <button type="button" className="btn ghost sm" data-action="add-tunnel" onClick={add}>
        <Icon name="plus" size={14} />{t("overlays.hostEditor.tunnel_hinzufuegen")}</button>
    </div>
  );
}

/** Zuletzt ausgehandelter Schlüsseltausch dieses Servers (PQC oder klassisch). */
function KexLine({ host, port }: { host: string; port: number }) {
  const [k, setK] = useState<KexHost | null | undefined>(undefined);
  useEffect(() => {
    let alive = true;
    api
      .kexHosts()
      .then((l) => alive && setK(l.find((x) => x.host.toLowerCase() === host.toLowerCase() && x.port === port) ?? null))
      .catch(() => alive && setK(null));
    return () => {
      alive = false;
    };
  }, [host, port]);
  if (k === undefined) return null;
  if (!k) return <div className="hint" data-kex="none">{t("overlays.hostEditor.kex_unbekannt")}</div>;
  return (
    <div className={`hint kex-line${k.pqc ? "" : " classic"}`} data-kex={k.pqc ? "pqc" : "classic"}>
      {k.pqc
        ? t("overlays.hostEditor.kex_pqc", { kex: k.kex })
        : t("overlays.hostEditor.kex_klassisch", { kex: k.kex })}
    </div>
  );
}

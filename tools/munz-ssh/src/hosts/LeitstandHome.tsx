// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useState } from "react";
import type { Server } from "../api";
import { Icon } from "../icons";
import { ContextMenu, useMenu, type MenuState } from "../overlays/Menu";
import { useStore, type HostFilter } from "../store";
import { openSftp, openTerminal } from "../tabs";
import { formatDate, relativeTime } from "../util";
import {
  addr,
  ALL,
  EmptyHosts,
  filterTitle,
  groupMenu,
  InlineName,
  listKeys,
  sameFilter,
  saveGroup,
  serverMenu,
  StatusDot,
  toggleFav,
  useHostData,
} from "./common";
import { t } from "../i18n";

export function LeitstandHome() {
  const filter = useStore((s) => s.filter);
  const selected = useStore((s) => s.selected);
  const groupDraft = useStore((s) => s.groupDraft);
  const set = useStore((s) => s.set);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [, , openAt, menuNode] = useMenu();
  const all = useHostData(ALL, "");
  const d = useHostData(filter, "");
  const list = d.visible;
  const ids = list.map((s) => s.id);
  const sel = list.find((s) => s.id === selected) ?? null;

  // Immer einen Server zeigen, wenn die Liste nicht leer ist
  useEffect(() => {
    if (!sel && list.length) set({ selected: list[0].id });
  }, [sel, list.length]);

  const pick = (f: HostFilter) => set({ filter: f });
  const on = (f: HostFilter) => (sameFilter(filter, f) ? "on" : "");

  const rowMenu = (e: React.MouseEvent, s: Server) => {
    e.preventDefault();
    set({ selected: s.id });
    setMenu({ x: e.clientX, y: e.clientY, items: serverMenu(s) });
  };

  if (all.counts.all === 0) {
    return (
      <div className="home l-home l-empty">
        <EmptyHosts primary />
      </div>
    );
  }

  return (
    <div className="home l-home">
      <nav className="tree" aria-label={t("hosts.leitstandHome.filter")}>
        <div className="th">{t("hosts.leitstandHome.ansicht")}</div>
        <button className={`tn ${on(ALL)}`} onClick={() => pick(ALL)}>
          <Icon name="server" size={15} />{t("hosts.leitstandHome.alle_server")}<span className="n">{all.counts.all}</span>
        </button>
        <button className={`tn ${on({ kind: "fav" })}`} onClick={() => pick({ kind: "fav" })}>
          <Icon name="star" size={15} />{t("hosts.leitstandHome.favoriten")}<span className="n">{all.counts.fav}</span>
        </button>
        <div className="th">{t("hosts.leitstandHome.gruppen")}<button className="ib sm" title={t("hosts.leitstandHome.neue_gruppe")} aria-label={t("hosts.leitstandHome.neue_gruppe")} onClick={() => set({ groupDraft: true })}>
            <Icon name="plus" size={14} />
          </button>
        </div>
        {all.groups.map((g) =>
          renaming === g.id ? (
            <InlineName
              key={g.id}
              initial={g.name}
              placeholder={t("hosts.leitstandHome.name_der_gruppe")}
              className="tn-input"
              onSubmit={(n) => saveGroup(g.id, n).then(() => setRenaming(null))}
              onCancel={() => setRenaming(null)}
            />
          ) : (
            <button
              key={g.id}
              className={`tn ${on({ kind: "group", id: g.id })}`}
              onClick={() => pick({ kind: "group", id: g.id })}
              onContextMenu={(e) => {
                e.preventDefault();
                setMenu({ x: e.clientX, y: e.clientY, items: groupMenu(g, () => setRenaming(g.id)) });
              }}
            >
              <Icon name="folder" size={15} />
              {g.name}
              <span className="n">{all.counts.byGroup.get(g.id) ?? 0}</span>
            </button>
          ),
        )}
        {(all.counts.byGroup.get(null) ?? 0) > 0 && all.groups.length > 0 && (
          <button className={`tn ${on({ kind: "group", id: null })}`} onClick={() => pick({ kind: "group", id: null })}>
            <span className="i-gap" />{t("hosts.leitstandHome.ohne_gruppe")}<span className="n">{all.counts.byGroup.get(null)}</span>
          </button>
        )}
        {groupDraft && (
          <InlineName
            placeholder={t("hosts.leitstandHome.name_der_gruppe")}
            className="tn-input"
            onSubmit={(n) => saveGroup(null, n).then(() => set({ groupDraft: false }))}
            onCancel={() => set({ groupDraft: false })}
          />
        )}
        {all.tags.length > 0 && (
          <div className="th">{t("hosts.leitstandHome.tags")}<button className="ib sm" title={t("hosts.leitstandHome.tags_verwalten")} aria-label={t("hosts.leitstandHome.tags_verwalten")} onClick={() => set({ tagsOpen: true })}>
              <Icon name="pencil" size={13} />
            </button>
          </div>
        )}
        {all.tags.map((t) => (
          <button key={t.id} className={`tn ${on({ kind: "tag", id: t.id })}`} onClick={() => pick({ kind: "tag", id: t.id })}>
            <span className="sw" style={{ background: t.color }} />
            {t.name}
            <span className="n">{all.counts.byTag.get(t.id) ?? ""}</span>
          </button>
        ))}
      </nav>

      <section className="llist">
        <div className="lh">
          <b>{filterTitle(filter, all.groups, all.tags)}</b>
          <span>{list.length === 1 ? t("hosts.leitstandHome.t_1_server") : t("hosts.leitstandHome.server", {
            length: list.length
          })}</span>
          <span className="sp" />
          <button className="ib sm" title={t("hosts.leitstandHome.neuer_server")} aria-label={t("hosts.leitstandHome.neuer_server")} onClick={() => set({ editor: { serverId: null } })} data-action="new-server">
            <Icon name="plus" size={16} />
          </button>
        </div>
        <div className="li-scroll" data-hostlist tabIndex={0} onKeyDown={(e) => listKeys(e, ids)}>
          {list.length === 0 && <div className="blk-empty">{t("hosts.leitstandHome.keine_server_in_dieser_ansicht")}</div>}
          {list.map((s) => (
            <div
              key={s.id}
              className={`li ${sel?.id === s.id ? "on" : ""}`}
              data-server={s.id}
              onMouseDown={() => set({ selected: s.id })}
              onDoubleClick={() => openTerminal(s.id)}
              onContextMenu={(e) => rowMenu(e, s)}
            >
              <StatusDot live={all.live.has(s.id)} />
              <div className="t">
                <div className="nm">{s.name}</div>
                <div className="a mono">{addr(s)}</div>
              </div>
              <div className="when">{relativeTime(s.last_used)}</div>
            </div>
          ))}
        </div>
      </section>

      <section className="det">{sel ? <Detail s={sel} live={all.live.get(sel.id) ?? 0} openAt={openAt} /> : null}</section>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      {menuNode}
    </div>
  );
}

function Detail(props: { s: Server; live: number; openAt: (el: HTMLElement, items: ReturnType<typeof serverMenu>) => void }) {
  const { s } = props;
  const library = useStore((st) => st.library);
  const set = useStore((st) => st.set);
  const key = library?.keys.find((k) => k.id === s.key_id);
  const known = library?.known_hosts.find((k) => k.host === s.host && k.port === s.port);
  const group = library?.groups.find((g) => g.id === s.group_id);
  const tags = s.tag_ids.map((id) => library?.tags.find((t) => t.id === id)).filter((t) => !!t);

  return (
    <div className="det-in" key={s.id}>
      <div className="det-head">
        <h1>{s.name}</h1>
        <button
          className={`ib ${s.favorite ? "on" : ""}`}
          title={s.favorite ? t("hosts.leitstandHome.aus_favoriten_entfernen") : t("hosts.leitstandHome.zu_favoriten")} aria-label={s.favorite ? t("hosts.leitstandHome.aus_favoriten_entfernen") : t("hosts.leitstandHome.zu_favoriten")}
          onClick={() => void toggleFav(s)}
        >
          <Icon name="star" size={17} className={s.favorite ? "filled" : ""} />
        </button>
      </div>
      <div className="addr mono selectable">{addr(s)}</div>
      <div className="acts">
        <button className="btn pri" onClick={() => openTerminal(s.id)} data-action="terminal">
          <Icon name="terminal" size={16} />{t("hosts.leitstandHome.terminal_oeffnen")}</button>
        <button className="btn sec" onClick={() => void openSftp(s.id)} data-action="files">
          <Icon name="folder" size={16} />{t("hosts.leitstandHome.dateien")}</button>
        <button className="btn ghost" onClick={() => set({ editor: { serverId: s.id } })}>
          <Icon name="pencil" size={16} />{t("hosts.leitstandHome.bearbeiten")}</button>
        <button className="ib" title={t("hosts.leitstandHome.mehr")} aria-label={t("hosts.leitstandHome.mehr")} onClick={(e) => props.openAt(e.currentTarget, serverMenu(s))}>
          <Icon name="more" size={16} />
        </button>
      </div>
      <dl>
        <dt>{t("hosts.leitstandHome.status")}</dt>
        <dd>
          {props.live > 0 ? (
            <>
              <span className="ok">{t("hosts.leitstandHome.verbunden")}</span>, {props.live === 1 ? t("hosts.leitstandHome.t_1_sitzung_offen") : t("hosts.leitstandHome.sitzungen_offen", {
              live: props.live
            })}
            </>
          ) : (
            t("hosts.leitstandHome.nicht_verbunden")
          )}
        </dd>
        <dt>{t("hosts.leitstandHome.port")}</dt>
        <dd className="mono">{s.port}</dd>
        <dt>{t("hosts.leitstandHome.anmeldung")}</dt>
        <dd>{s.auth === "key" ? (key ? t("hosts.leitstandHome.ssh_key_name", { name: key.name }) : t("hosts.leitstandHome.ssh_key_fehlt")) : s.has_password ? t("hosts.leitstandHome.passwort") : t("hosts.leitstandHome.passwort_nicht_gespeichert")}</dd>
        <dt>{t("hosts.leitstandHome.host_key")}</dt>
        <dd>{known ? t("hosts.leitstandHome.bestaetigt_am", {
          algorithm: known.algorithm,
          formatDate: formatDate(known.added_at)
        }) : t("hosts.leitstandHome.noch_nicht_bestaetigt")}</dd>
        <dt>{t("hosts.leitstandHome.sftp_start")}</dt>
        <dd className="mono">{s.sftp_start_dir || "Home-Ordner"}</dd>
        {group && (
          <>
            <dt>{t("hosts.leitstandHome.gruppe")}</dt>
            <dd>{group.name}</dd>
          </>
        )}
        {tags.length > 0 && (
          <>
            <dt>{tags.length === 1 ? t("hosts.leitstandHome.tag") : t("hosts.leitstandHome.tags")}</dt>
            <dd className="tags">
              {tags.map((t) => (
                <span key={t!.id}>
                  <i style={{ background: t!.color }} />
                  {t!.name}
                </span>
              ))}
            </dd>
          </>
        )}
        <dt>{t("hosts.leitstandHome.zuletzt")}</dt>
        <dd>{relativeTime(s.last_used)}</dd>
      </dl>
      {s.notes && (
        <div className="notes">
          <div className="notes-l">{t("hosts.leitstandHome.notizen")}</div>
          <div className="notes-t selectable">{s.notes}</div>
        </div>
      )}
    </div>
  );
}

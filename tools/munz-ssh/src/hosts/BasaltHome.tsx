// SPDX-License-Identifier: GPL-3.0-only
import { useMemo, useState } from "react";
import type { Server } from "../api";
import { Icon } from "../icons";
import { ContextMenu, useMenu, type MenuState } from "../overlays/Menu";
import { useStore, type HostFilter } from "../store";
import { openSftp, openTerminal } from "../tabs";
import { relativeTime, shortTime } from "../util";
import {
  addr,
  EmptyHosts,
  firstTag,
  groupMenu,
  InlineName,
  listKeys,
  NoMatch,
  saveGroup,
  SearchField,
  serverMenu,
  StatusDot,
  useHostData,
} from "./common";
import { t } from "../i18n";
import { withHint } from "../shortcuts";

export function BasaltHome() {
  const filter = useStore((s) => s.filter);
  const selected = useStore((s) => s.selected);
  const groupDraft = useStore((s) => s.groupDraft);
  const set = useStore((s) => s.set);
  const [q, setQ] = useState("");
  const [renaming, setRenaming] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [, , openAt, menuNode] = useMenu();
  // Gruppen zeigt Basalt als Blöcke, nicht als Filter
  const eff = useMemo<HostFilter>(() => (filter.kind === "group" ? { kind: "all" } : filter), [filter]);
  const d = useHostData(eff, q);
  const ids = d.sections.flatMap((s) => s.items.map((x) => x.id));
  const serverName = (id: string | null) => (id ? d.servers.find((s) => s.id === id)?.name : undefined);

  const rowMenu = (e: React.MouseEvent, s: Server) => {
    e.preventDefault();
    set({ selected: s.id });
    setMenu({ x: e.clientX, y: e.clientY, items: serverMenu(s) });
  };

  return (
    <div className="home b-home">
      <div className="head">
        <h1>{t("hosts.basaltHome.server")}</h1>
        <SearchField value={q} onChange={setQ} onEnter={() => ids[0] && openTerminal(ids[0])} />
        <span className="sp" />
        <button className="btn sec" onClick={() => set({ groupDraft: true })}>
          <Icon name="folderPlus" size={15} />{t("hosts.basaltHome.gruppe")}</button>
        <button className="btn pri" onClick={() => set({ editor: { serverId: null } })} data-action="new-server">
          <Icon name="plus" size={15} />{t("hosts.basaltHome.server")}</button>
      </div>

      {d.counts.all > 0 && (
        <div className="filters" role="tablist" aria-label={t("hosts.basaltHome.filter")}>
          <button className={filter.kind === "all" || filter.kind === "group" ? "on" : ""} onClick={() => set({ filter: { kind: "all" } })}>{t("hosts.basaltHome.alle")}{" "}<span>{d.counts.all}</span>
          </button>
          <button className={filter.kind === "fav" ? "on" : ""} onClick={() => set({ filter: { kind: "fav" } })}>{t("hosts.basaltHome.favoriten")}{" "}<span>{d.counts.fav}</span>
          </button>
          {d.tags.map((t) => (
            <button
              key={t.id}
              className={filter.kind === "tag" && filter.id === t.id ? "on" : ""}
              onClick={() => set({ filter: filter.kind === "tag" && filter.id === t.id ? { kind: "all" } : { kind: "tag", id: t.id } })}
            >
              {t.name}
            </button>
          ))}
          <button className="more" onClick={() => set({ tagsOpen: true })}>{t("hosts.basaltHome.tags_verwalten")}</button>
        </div>
      )}

      <div className="wrap">
        <div className="list" data-hostlist tabIndex={0} onKeyDown={(e) => listKeys(e, ids)}>
          {groupDraft && (
            <div className="blk">
              <h2>
                <InlineName
                  placeholder={t("hosts.basaltHome.name_der_gruppe")}
                  onSubmit={(n) => saveGroup(null, n).then(() => set({ groupDraft: false }))}
                  onCancel={() => set({ groupDraft: false })}
                />
              </h2>
            </div>
          )}
          {d.counts.all === 0 && d.groups.length === 0 ? (
            <EmptyHosts />
          ) : d.visible.length === 0 && (q || filter.kind !== "all") ? (
            <NoMatch
              onReset={() => {
                setQ("");
                set({ filter: { kind: "all" } });
              }}
            />
          ) : (
            d.sections.map((sec) => (
              <section className="blk" key={sec.key}>
                {sec.title && (
                  <h2 onContextMenu={(e) => sec.group && (e.preventDefault(), setMenu({ x: e.clientX, y: e.clientY, items: groupMenu(sec.group, () => setRenaming(sec.group!.id)) }))}>
                    {renaming === sec.group?.id ? (
                      <InlineName
                        initial={sec.group.name}
                        placeholder={t("hosts.basaltHome.name_der_gruppe")}
                        onSubmit={(n) => saveGroup(sec.group!.id, n).then(() => setRenaming(null))}
                        onCancel={() => setRenaming(null)}
                      />
                    ) : (
                      <>
                        {sec.title}
                        <span className="n">{sec.items.length}</span>
                        {sec.group && (
                          <button
                            className="ib sm reveal"
                            title={t("hosts.basaltHome.gruppe")} aria-label={t("hosts.basaltHome.gruppe")}
                            onClick={(e) => openAt(e.currentTarget, groupMenu(sec.group!, () => setRenaming(sec.group!.id)))}
                          >
                            <Icon name="more" size={14} />
                          </button>
                        )}
                      </>
                    )}
                  </h2>
                )}
                {sec.items.length === 0 && <div className="blk-empty">{t("hosts.basaltHome.leer_ordne_server_im_editor")}</div>}
                {sec.items.map((s) => {
                  const tag = firstTag(s, d.tagMap);
                  return (
                    <div
                      key={s.id}
                      className={`hrow ${selected === s.id ? "sel" : ""}`}
                      data-server={s.id}
                      onMouseDown={() => set({ selected: s.id })}
                      onDoubleClick={() => openTerminal(s.id)}
                      onContextMenu={(e) => rowMenu(e, s)}
                    >
                      <StatusDot live={d.live.has(s.id)} />
                      <div className="t">
                        <div className="nm">
                          {s.name}
                          {s.favorite && <Icon name="star" size={12} className="fav filled" title={t("hosts.basaltHome.favorit")} />}
                        </div>
                        <div className="a mono">{addr(s)}</div>
                      </div>
                      <span className="tagt">{tag?.name}</span>
                      <span className="when">{relativeTime(s.last_used)}</span>
                      <div className="acts">
                        <button className="ib" title={withHint(t("hosts.basaltHome.terminal_enter"), "hostsConnect")} aria-label={withHint(t("hosts.basaltHome.terminal_enter"), "hostsConnect")} onClick={() => openTerminal(s.id)} data-action="terminal">
                          <Icon name="terminal" size={17} />
                        </button>
                        <button className="ib" title={withHint(t("hosts.basaltHome.dateien_umschalt_enter"), "hostsFiles")} aria-label={withHint(t("hosts.basaltHome.dateien_umschalt_enter"), "hostsFiles")} onClick={() => void openSftp(s.id)} data-action="files">
                          <Icon name="folder" size={17} />
                        </button>
                        <button
                          className="ib"
                          title={t("hosts.basaltHome.mehr")} aria-label={t("hosts.basaltHome.mehr")}
                          onClick={(e) => {
                            set({ selected: s.id });
                            openAt(e.currentTarget, serverMenu(s));
                          }}
                        >
                          <Icon name="more" size={17} />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </section>
            ))
          )}
        </div>

        <aside className="recent">
          <h2>{t("hosts.basaltHome.zuletzt")}</h2>
          {(d.library?.activity.length ?? 0) === 0 ? (
            <p className="muted small">{t("hosts.basaltHome.hier_erscheinen_verbindungen_uebertragun")}</p>
          ) : (
            d.library!.activity.slice(0, 14).map((a, i) => (
              <button
                key={`${a.ts}-${i}`}
                className="ev"
                disabled={!a.server_id || !serverName(a.server_id)}
                onClick={() => {
                  if (!a.server_id) return;
                  set({ selected: a.server_id, filter: { kind: "all" } });
                  setTimeout(() => document.querySelector(`[data-server="${a.server_id}"]`)?.scrollIntoView({ block: "nearest" }), 0);
                }}
              >
                <span className="tm">{shortTime(a.ts)}</span>
                <span className="x">{a.text}</span>
              </button>
            ))
          )}
        </aside>
      </div>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      {menuNode}
    </div>
  );
}

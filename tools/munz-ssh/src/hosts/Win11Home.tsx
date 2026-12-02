// SPDX-License-Identifier: GPL-3.0-only
import { useState } from "react";
import type { Server } from "../api";
import { Icon } from "../icons";
import { ContextMenu, useMenu, type MenuState } from "../overlays/Menu";
import { useStore } from "../store";
import { openSftp, openTerminal } from "../tabs";
import { relativeTime } from "../util";
import { addr, EmptyHosts, filterTitle, firstTag, groupMenu, InlineName, listKeys, NoMatch, saveGroup, SearchField, serverMenu, StatusDot, useHostData } from "./common";
import { t } from "../i18n";
import { withHint } from "../shortcuts";

/** Startseite Windows 11 nativ: Befehlsleiste, Gruppen als aufklappbare Bereiche. */
export function Win11Home() {
  const filter = useStore((s) => s.filter);
  const selected = useStore((s) => s.selected);
  const groupDraft = useStore((s) => s.groupDraft);
  const set = useStore((s) => s.set);
  const [q, setQ] = useState("");
  const [closed, setClosed] = useState<Set<string>>(() => new Set());
  const [renaming, setRenaming] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [, , openAt, menuNode] = useMenu();
  const d = useHostData(filter, q);
  const open = (key: string) => !!q || !closed.has(key);
  const ids = d.sections.flatMap((s) => (open(s.key) ? s.items.map((x) => x.id) : []));

  const toggle = (key: string) =>
    setClosed((c) => {
      const n = new Set(c);
      if (n.has(key)) n.delete(key);
      else n.add(key);
      return n;
    });

  const rowMenu = (e: React.MouseEvent, s: Server) => {
    e.preventDefault();
    set({ selected: s.id });
    setMenu({ x: e.clientX, y: e.clientY, items: serverMenu(s) });
  };

  return (
    <div className="home n-home">
      <h1>{t("hosts.win11Home.server")}</h1>
      <div className="cbar">
        <button className="btn pri" onClick={() => set({ editor: { serverId: null } })} data-action="new-server">
          <Icon name="plus" size={15} />{t("hosts.win11Home.neuer_server")}</button>
        <button className="btn ghost" onClick={() => set({ groupDraft: true })}>
          <Icon name="folderPlus" size={15} />{t("hosts.win11Home.neue_gruppe")}</button>
        <span className="vr" />
        <button
          className={`btn ghost ${filter.kind === "fav" ? "on" : ""}`}
          onClick={() => set({ filter: filter.kind === "fav" ? { kind: "all" } : { kind: "fav" } })}
        >
          <Icon name="star" size={15} />{t("hosts.win11Home.favoriten")}</button>
        <button className="btn ghost" onClick={() => set({ tagsOpen: true })}>
          <Icon name="tag" size={15} />{t("hosts.win11Home.tags")}</button>
        {filter.kind !== "all" && filter.kind !== "fav" && (
          <button className="btn ghost" onClick={() => set({ filter: { kind: "all" } })} title={t("hosts.win11Home.filter_entfernen")} aria-label={t("hosts.win11Home.filter_entfernen")}>
            {filterTitle(filter, d.groups, d.tags)}
            <Icon name="x" size={13} />
          </button>
        )}
        <span className="sp" />
        <SearchField value={q} onChange={setQ} onEnter={() => ids[0] && openTerminal(ids[0])} placeholder={t("hosts.win11Home.server_suchen")} />
      </div>

      <div className="exps" data-hostlist tabIndex={0} onKeyDown={(e) => listKeys(e, ids)}>
        {groupDraft && (
          <div className="exp">
            <div className="eh">
              <Icon name="folder" size={16} />
              <InlineName placeholder={t("hosts.win11Home.name_der_gruppe")} onSubmit={(n) => saveGroup(null, n).then(() => set({ groupDraft: false }))} onCancel={() => set({ groupDraft: false })} />
            </div>
          </div>
        )}
        {d.counts.all === 0 && d.groups.length === 0 ? (
          <EmptyHosts primary />
        ) : d.visible.length === 0 && (q || filter.kind !== "all") ? (
          <NoMatch
            onReset={() => {
              setQ("");
              set({ filter: { kind: "all" } });
            }}
          />
        ) : (
          d.sections.map((sec) => (
            <section className={`exp ${open(sec.key) ? "open" : ""}`} key={sec.key}>
              {sec.title && (
                <div
                  className="eh"
                  role="button"
                  aria-expanded={open(sec.key)}
                  onClick={() => renaming !== sec.group?.id && toggle(sec.key)}
                  onContextMenu={(e) => sec.group && (e.preventDefault(), setMenu({ x: e.clientX, y: e.clientY, items: groupMenu(sec.group, () => setRenaming(sec.group!.id)) }))}
                >
                  <Icon name="folder" size={16} />
                  {renaming === sec.group?.id ? (
                    <InlineName initial={sec.group.name} placeholder={t("hosts.win11Home.name_der_gruppe")} onSubmit={(n) => saveGroup(sec.group!.id, n).then(() => setRenaming(null))} onCancel={() => setRenaming(null)} />
                  ) : (
                    <>
                      <b>{sec.title}</b>
                      <span className="n">{sec.items.length === 1 ? t("hosts.win11Home.t_1_server") : t("hosts.win11Home.server_2", {
                        length: sec.items.length
                      })}</span>
                    </>
                  )}
                  <span className="sp" />
                  {sec.group && (
                    <button
                      className="ib sm"
                      title={t("hosts.win11Home.gruppe")} aria-label={t("hosts.win11Home.gruppe")}
                      onClick={(e) => {
                        e.stopPropagation();
                        openAt(e.currentTarget, groupMenu(sec.group!, () => setRenaming(sec.group!.id)));
                      }}
                    >
                      <Icon name="more" size={14} />
                    </button>
                  )}
                  <Icon name={open(sec.key) ? "up" : "down"} size={14} className="chev" />
                </div>
              )}
              {open(sec.key) && sec.items.length === 0 && <div className="nrow empty-row">{t("hosts.win11Home.leer_ordne_server_im_editor")}</div>}
              {open(sec.key) &&
                sec.items.map((s) => (
                  <div
                    key={s.id}
                    className={`nrow ${selected === s.id ? "sel" : ""}`}
                    data-server={s.id}
                    onMouseDown={() => set({ selected: s.id })}
                    onDoubleClick={() => openTerminal(s.id)}
                    onContextMenu={(e) => rowMenu(e, s)}
                  >
                    <StatusDot live={d.live.has(s.id)} />
                    <span className="nm">
                      {s.name}
                      {s.favorite && <Icon name="star" size={12} className="fav filled" title={t("hosts.win11Home.favorit")} />}
                    </span>
                    <span className="a mono">{addr(s)}</span>
                    <span className="m">{firstTag(s, d.tagMap)?.name}</span>
                    <span className="m when">{relativeTime(s.last_used)}</span>
                    <div className="acts">
                      <button className="ib" title={withHint(t("hosts.win11Home.terminal_enter"), "hostsConnect")} aria-label={withHint(t("hosts.win11Home.terminal_enter"), "hostsConnect")} onClick={() => openTerminal(s.id)} data-action="terminal">
                        <Icon name="terminal" size={16} />
                      </button>
                      <button className="ib" title={withHint(t("hosts.win11Home.dateien_umschalt_enter"), "hostsFiles")} aria-label={withHint(t("hosts.win11Home.dateien_umschalt_enter"), "hostsFiles")} onClick={() => void openSftp(s.id)} data-action="files">
                        <Icon name="folder" size={16} />
                      </button>
                      <button
                        className="ib"
                        title={t("hosts.win11Home.mehr")} aria-label={t("hosts.win11Home.mehr")}
                        onClick={(e) => {
                          set({ selected: s.id });
                          openAt(e.currentTarget, serverMenu(s));
                        }}
                      >
                        <Icon name="more" size={16} />
                      </button>
                    </div>
                  </div>
                ))}
            </section>
          ))
        )}
      </div>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      {menuNode}
    </div>
  );
}

// SPDX-License-Identifier: GPL-3.0-only
import { useState } from "react";
import type { Server } from "../api";
import { Icon } from "../icons";
import { ContextMenu, useMenu, type MenuState } from "../overlays/Menu";
import { useStore } from "../store";
import { openSftp, openTerminal } from "../tabs";
import { relativeTime } from "../util";
import {
  addr,
  ALL,
  EmptyHosts,
  filterTitle,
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

export function WerkbankHome() {
  const filter = useStore((s) => s.filter);
  const selected = useStore((s) => s.selected);
  const set = useStore((s) => s.set);
  const [q, setQ] = useState("");
  const [renaming, setRenaming] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [, , openAt, menuNode] = useMenu();
  const d = useHostData(filter, q, { favSection: false });
  const ids = d.sections.flatMap((s) => s.items.map((x) => x.id));

  const rowMenu = (e: React.MouseEvent, s: Server) => {
    e.preventDefault();
    set({ selected: s.id });
    setMenu({ x: e.clientX, y: e.clientY, items: serverMenu(s) });
  };

  return (
    <div className="home w-home">
      <div className="tool">
        <SearchField value={q} onChange={setQ} onEnter={() => ids[0] && openTerminal(ids[0])} placeholder={t("hosts.werkbankHome.server_adresse_oder_tag_suchen")} />
        {filter.kind !== "all" && (
          <button className="btn ghost" onClick={() => set({ filter: { kind: "all" } })} title={t("hosts.werkbankHome.filter_entfernen")} aria-label={t("hosts.werkbankHome.filter_entfernen")}>
            {filterTitle(filter, d.groups, d.tags)}
            <Icon name="x" size={13} />
          </button>
        )}
        <span className="sp" />
        <button className="btn ghost" onClick={() => set({ tagsOpen: true })}>
          <Icon name="tag" size={15} />{t("hosts.werkbankHome.tags")}</button>
        <button className="btn pri" onClick={() => set({ editor: { serverId: null } })} data-action="new-server">
          <Icon name="plus" size={15} />{t("hosts.werkbankHome.neuer_server")}</button>
      </div>

      {d.counts.all === 0 && d.groups.length === 0 ? (
        <EmptyHosts />
      ) : d.visible.length === 0 && (q || filter.kind === "fav" || filter.kind === "tag") ? (
        <NoMatch
          onReset={() => {
            setQ("");
            set({ filter: { kind: "all" } });
          }}
        />
      ) : (
        <div className="table" data-hostlist tabIndex={0} onKeyDown={(e) => listKeys(e, ids)}>
          <div className="tr th">
            <span />
            <span>{t("hosts.werkbankHome.name")}</span>
            <span>{t("hosts.werkbankHome.adresse")}</span>
            <span>{t("hosts.werkbankHome.tag")}</span>
            <span>{t("hosts.werkbankHome.zuletzt")}</span>
            <span />
          </div>
          {d.sections.map((sec) => (
            <div key={sec.key} role="rowgroup">
              {sec.title && (
                <div
                  className="tr tg"
                  onContextMenu={(e) =>
                    sec.group && (e.preventDefault(), setMenu({ x: e.clientX, y: e.clientY, items: groupMenu(sec.group, () => setRenaming(sec.group!.id)) }))
                  }
                >
                  {renaming === sec.group?.id ? (
                    <InlineName
                      initial={sec.group.name}
                      placeholder={t("hosts.werkbankHome.name_der_gruppe")}
                      onSubmit={(n) => saveGroup(sec.group!.id, n).then(() => setRenaming(null))}
                      onCancel={() => setRenaming(null)}
                    />
                  ) : (
                    <>
                      {sec.title}
                      <span className="n">{sec.items.length}</span>
                    </>
                  )}
                </div>
              )}
              {sec.items.length === 0 && <div className="tr empty-row">{t("hosts.werkbankHome.leer_ordne_server_im_editor")}</div>}
              {sec.items.map((s) => {
                const tag = firstTag(s, d.tagMap);
                return (
                  <div
                    key={s.id}
                    className={`tr r ${selected === s.id ? "sel" : ""}`}
                    data-server={s.id}
                    onMouseDown={() => set({ selected: s.id })}
                    onDoubleClick={() => openTerminal(s.id)}
                    onContextMenu={(e) => rowMenu(e, s)}
                  >
                    <StatusDot live={d.live.has(s.id)} />
                    <span className="nm">{s.name}</span>
                    <span className="h mono">{addr(s)}</span>
                    <span className="tg-cell">
                      {tag && (
                        <>
                          <i style={{ background: tag.color }} />
                          {tag.name}
                        </>
                      )}
                    </span>
                    <span className="m">{relativeTime(s.last_used)}</span>
                    <span className="acts">
                      {s.favorite && <Icon name="star" size={14} className="fav filled" title={t("hosts.werkbankHome.favorit")} />}
                      <button className="btn ghost sm" onClick={() => openTerminal(s.id)} data-action="terminal">
                        <Icon name="terminal" size={15} />
                        <span className="lbl">{t("hosts.werkbankHome.terminal")}</span>
                      </button>
                      <button className="btn ghost sm" onClick={() => void openSftp(s.id)} data-action="files">
                        <Icon name="folder" size={15} />
                        <span className="lbl">{t("hosts.werkbankHome.dateien")}</span>
                      </button>
                      <button
                        className="ib sm"
                        title={t("hosts.werkbankHome.mehr")} aria-label={t("hosts.werkbankHome.mehr")}
                        onClick={(e) => {
                          set({ selected: s.id });
                          openAt(e.currentTarget, serverMenu(s));
                        }}
                      >
                        <Icon name="more" size={15} />
                      </button>
                    </span>
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      )}
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      {menuNode}
    </div>
  );
}

/** Seitenleiste der Werkbank: Navigation und Gruppen. */
export function WerkbankGroups() {
  const filter = useStore((s) => s.filter);
  const view = useStore((s) => s.view);
  const activeTab = useStore((s) => s.activeTab);
  const groupDraft = useStore((s) => s.groupDraft);
  const set = useStore((s) => s.set);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const d = useHostData(ALL, "");
  const home = view === "hosts" && activeTab === null;
  const pick = (f: typeof filter) => set({ filter: f, view: "hosts", activeTab: null });
  const isOn = (kind: string, id?: string | null) =>
    home && filter.kind === kind && (id === undefined || ("id" in filter && filter.id === id));

  return (
    <>
      <div className="sub">{t("hosts.werkbankHome.gruppen")}<button className="ib sm" title={t("hosts.werkbankHome.neue_gruppe")} aria-label={t("hosts.werkbankHome.neue_gruppe")} onClick={() => set({ groupDraft: true })}>
          <Icon name="plus" size={14} />
        </button>
      </div>
      <button className={`grp ${isOn("fav") ? "on" : ""}`} onClick={() => pick({ kind: "fav" })}>
        <Icon name="star" size={14} />{t("hosts.werkbankHome.favoriten")}<span className="n">{d.counts.fav}</span>
      </button>
      {d.groups.map((g) =>
        renaming === g.id ? (
          <InlineName
            key={g.id}
            initial={g.name}
            placeholder={t("hosts.werkbankHome.name_der_gruppe")}
            className="grp-input"
            onSubmit={(n) => saveGroup(g.id, n).then(() => setRenaming(null))}
            onCancel={() => setRenaming(null)}
          />
        ) : (
          <button
            key={g.id}
            className={`grp ${isOn("group", g.id) ? "on" : ""}`}
            onClick={() => pick({ kind: "group", id: g.id })}
            onContextMenu={(e) => {
              e.preventDefault();
              setMenu({ x: e.clientX, y: e.clientY, items: groupMenu(g, () => setRenaming(g.id)) });
            }}
          >
            <Icon name="folder" size={14} />
            {g.name}
            <span className="n">{d.counts.byGroup.get(g.id) ?? 0}</span>
          </button>
        ),
      )}
      {(d.counts.byGroup.get(null) ?? 0) > 0 && d.groups.length > 0 && (
        <button className={`grp ${isOn("group", null) ? "on" : ""}`} onClick={() => pick({ kind: "group", id: null })}>
          <span className="i-gap" />{t("hosts.werkbankHome.ohne_gruppe")}<span className="n">{d.counts.byGroup.get(null)}</span>
        </button>
      )}
      {groupDraft && (
        <InlineName
          placeholder={t("hosts.werkbankHome.name_der_gruppe")}
          className="grp-input"
          onSubmit={(n) => saveGroup(null, n).then(() => set({ groupDraft: false }))}
          onCancel={() => set({ groupDraft: false })}
        />
      )}
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </>
  );
}

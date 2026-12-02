// SPDX-License-Identifier: GPL-3.0-only
import { useMemo, useState } from "react";
import type { Server } from "../api";
import { Icon } from "../icons";
import { ContextMenu, useMenu, type MenuState } from "../overlays/Menu";
import { useStore, type HostFilter } from "../store";
import { openSftp, openTerminal } from "../tabs";
import { addr, EmptyHosts, groupMenu, InlineName, listKeys, NoMatch, saveGroup, serverMenu, useHostData } from "./common";
import { t } from "../i18n";
import { withHint } from "../shortcuts";

/** Startseite im Konsole: große Suchleiste mit Verbinden, Gruppen und Server als Karten. */
export function KonsoleHome() {
  const filter = useStore((s) => s.filter);
  const selected = useStore((s) => s.selected);
  const groupDraft = useStore((s) => s.groupDraft);
  const set = useStore((s) => s.set);
  const [q, setQ] = useState("");
  const [renaming, setRenaming] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [, , openAt, menuNode] = useMenu();
  const d = useHostData(filter, q);
  const ids = d.visible.map((s) => s.id);
  const group = filter.kind === "group" ? d.groups.find((g) => g.id === filter.id) : undefined;

  // Verbinden: erster Treffer, sonst neuer Server mit dieser Adresse
  const connect = () => {
    if (ids[0]) openTerminal(ids[0]);
    else if (q.trim()) set({ editor: { serverId: null, address: q } });
  };

  const rowMenu = (e: React.MouseEvent, s: Server) => {
    e.preventDefault();
    set({ selected: s.id });
    setMenu({ x: e.clientX, y: e.clientY, items: serverMenu(s) });
  };

  const chips = useMemo<{ label: string; f: HostFilter }[]>(
    () => [{ label: t("hosts.konsoleHome.alle"), f: { kind: "all" } }, { label: t("hosts.konsoleHome.favoriten"), f: { kind: "fav" } }, ...d.tags.map((t) => ({ label: t.name, f: { kind: "tag", id: t.id } as HostFilter }))],
    [d.tags],
  );
  const chipOn = (f: HostFilter) =>
    (f.kind === "all" && (filter.kind === "all" || filter.kind === "group")) || (f.kind === filter.kind && (f.kind !== "tag" || (filter.kind === "tag" && f.id === filter.id)));

  return (
    <div className="home t-home">
      <form
        className="tbar"
        onSubmit={(e) => {
          e.preventDefault();
          connect();
        }}
      >
        <Icon name="search" size={17} />
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder={t("hosts.konsoleHome.server_suchen_oder_ssh_root")}
          spellCheck={false}
          onKeyDown={(e) => {
            if (e.key === "Escape") setQ("");
            if (e.key === "ArrowDown") {
              e.preventDefault();
              (document.querySelector("[data-hostlist]") as HTMLElement | null)?.focus();
            }
          }}
          data-action="quick"
        />
        <button className="btn pri" type="submit" disabled={!q.trim() && !ids[0]}>{t("hosts.konsoleHome.verbinden")}</button>
      </form>

      <div className="ttools">
        <button className="btn sec" onClick={() => set({ editor: { serverId: null } })} data-action="new-server">
          <Icon name="plus" size={15} />{t("hosts.konsoleHome.neuer_server")}</button>
        <button className="btn sec" onClick={() => set({ groupDraft: true })}>
          <Icon name="folderPlus" size={15} />{t("hosts.konsoleHome.gruppe")}</button>
        <span className="sp" />
        {d.counts.all > 0 &&
          chips.map((c) => (
            <button key={c.label} className={`chip ${chipOn(c.f) ? "on" : ""}`} onClick={() => set({ filter: c.f })}>
              {c.label}
            </button>
          ))}
        {d.counts.all > 0 && (
          <button className="chip ghost" onClick={() => set({ tagsOpen: true })} title={t("hosts.konsoleHome.tags_verwalten")} aria-label={t("hosts.konsoleHome.tags_verwalten")}>
            <Icon name="tag" size={14} />
          </button>
        )}
      </div>

      {(d.groups.length > 0 || groupDraft) && !q && filter.kind !== "group" && (
        <>
          <h2>{t("hosts.konsoleHome.gruppen")}<span>{d.groups.length}</span>
          </h2>
          <div className="cards">
            {groupDraft && (
              <div className="card fold">
                <span className="ic">
                  <Icon name="folder" size={18} />
                </span>
                <InlineName placeholder={t("hosts.konsoleHome.name_der_gruppe")} onSubmit={(n) => saveGroup(null, n).then(() => set({ groupDraft: false }))} onCancel={() => set({ groupDraft: false })} />
              </div>
            )}
            {d.groups.map((g) => (
              <div
                key={g.id}
                className="card fold"
                onClick={() => renaming !== g.id && set({ filter: { kind: "group", id: g.id } })}
                onContextMenu={(e) => (e.preventDefault(), setMenu({ x: e.clientX, y: e.clientY, items: groupMenu(g, () => setRenaming(g.id)) }))}
                data-group={g.id}
              >
                <span className="ic">
                  <Icon name="folder" size={18} />
                </span>
                {renaming === g.id ? (
                  <InlineName initial={g.name} placeholder={t("hosts.konsoleHome.name_der_gruppe")} onSubmit={(n) => saveGroup(g.id, n).then(() => setRenaming(null))} onCancel={() => setRenaming(null)} />
                ) : (
                  <div className="t">
                    <div className="nm">{g.name}</div>
                    <div className="a">{d.counts.byGroup.get(g.id) ?? 0}{" "}{t("hosts.konsoleHome.server")}</div>
                  </div>
                )}
              </div>
            ))}
          </div>
        </>
      )}

      <h2>
        {group ? (
          <>
            <button className="back" onClick={() => set({ filter: { kind: "all" } })}>{t("hosts.konsoleHome.server")}</button>
            <Icon name="right" size={13} />
            {group.name}
          </>
        ) : (
          t("hosts.konsoleHome.server")
        )}
        <span>{d.visible.length}</span>
      </h2>
      {d.counts.all === 0 ? (
        <EmptyHosts primary />
      ) : d.visible.length === 0 ? (
        <NoMatch
          onReset={() => {
            setQ("");
            set({ filter: { kind: "all" } });
          }}
        />
      ) : (
        <div className="cards" data-hostlist tabIndex={0} onKeyDown={(e) => listKeys(e, ids)}>
          {d.visible.map((s) => (
            <div
              key={s.id}
              className={`card ${selected === s.id ? "sel" : ""}`}
              data-server={s.id}
              onMouseDown={() => set({ selected: s.id })}
              onDoubleClick={() => openTerminal(s.id)}
              onContextMenu={(e) => rowMenu(e, s)}
            >
              <span className="ic">
                <Icon name="terminal" size={18} />
                <span className={`dot ${d.live.has(s.id) ? "ok" : ""}`} />
              </span>
              <div className="t">
                <div className="nm">{s.name}</div>
                <div className="a mono">{addr(s)}</div>
              </div>
              {s.favorite && <Icon name="star" size={14} className="fav filled" title={t("hosts.konsoleHome.favorit")} />}
              <div className="acts">
                <button className="ib" title={withHint(t("hosts.konsoleHome.terminal_enter"), "hostsConnect")} aria-label={withHint(t("hosts.konsoleHome.terminal_enter"), "hostsConnect")} onClick={() => openTerminal(s.id)} data-action="terminal">
                  <Icon name="terminal" size={16} />
                </button>
                <button className="ib" title={withHint(t("hosts.konsoleHome.dateien_umschalt_enter"), "hostsFiles")} aria-label={withHint(t("hosts.konsoleHome.dateien_umschalt_enter"), "hostsFiles")} onClick={() => void openSftp(s.id)} data-action="files">
                  <Icon name="folder" size={16} />
                </button>
                <button
                  className="ib"
                  title={t("hosts.konsoleHome.mehr")} aria-label={t("hosts.konsoleHome.mehr")}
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
        </div>
      )}
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
      {menuNode}
    </div>
  );
}

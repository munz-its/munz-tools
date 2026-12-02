// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useMemo, useRef, useState } from "react";
import { api, type Group, type Server, type Tag } from "../api";
import { Icon } from "../icons";
import type { MenuEntry } from "../overlays/Menu";
import { patchServer, useStore, type HostFilter } from "../store";
import { openSftp, openTerminal } from "../tabs";
import { t } from "../i18n";
import { hint, matches } from "../shortcuts";

export const ALL: HostFilter = { kind: "all" };

export interface Section {
  key: string;
  title: string;
  group: Group | null;
  items: Server[];
}

/** Gemeinsame Daten für alle drei Serverlisten. */
export function useHostData(filter: HostFilter, q: string, opts: { favSection?: boolean } = {}) {
  const library = useStore((s) => s.library);
  const tabs = useStore((s) => s.tabs);
  const servers = library?.servers ?? [];
  const groups = library?.groups ?? [];
  const tags = library?.tags ?? [];
  const tagMap = useMemo(() => new Map(tags.map((t) => [t.id, t])), [tags]);
  const groupIds = useMemo(() => new Set(groups.map((g) => g.id)), [groups]);
  const live = useMemo(() => {
    const m = new Map<string, number>();
    const add = (id: string) => m.set(id, (m.get(id) ?? 0) + 1);
    tabs.forEach((t) => {
      if (t.kind === "terminal") t.panes.forEach((p) => p.state === "connected" && add(p.serverId));
      else if (t.state === "connected") add(t.serverId);
    });
    return m;
  }, [tabs]);

  const visible = useMemo(() => {
    const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
    return servers
      .filter((s) => {
        if (filter.kind === "fav" && !s.favorite) return false;
        if (filter.kind === "tag" && !s.tag_ids.includes(filter.id)) return false;
        if (filter.kind === "group") {
          const gid = s.group_id && groupIds.has(s.group_id) ? s.group_id : null;
          if (gid !== filter.id) return false;
        }
        if (!words.length) return true;
        const hay = `${s.name} ${s.host} ${s.username} ${s.notes} ${s.tag_ids.map((t) => tagMap.get(t)?.name ?? "").join(" ")}`.toLowerCase();
        return words.every((w) => hay.includes(w));
      })
      .sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true }));
  }, [servers, q, filter, tagMap, groupIds]);

  const sections = useMemo(() => {
    const out: Section[] = [];
    const grouped = filter.kind === "all" || filter.kind === "tag";
    if (!grouped) return [{ key: "flat", title: "", group: null, items: visible }];
    if (opts.favSection && filter.kind === "all" && !q) {
      const favs = visible.filter((s) => s.favorite);
      if (favs.length) out.push({ key: "fav", title: t("hosts.common.favoriten"), group: null, items: favs });
    }
    for (const g of groups) {
      const items = visible.filter((s) => s.group_id === g.id);
      if (items.length || (!q && filter.kind === "all")) out.push({ key: g.id, title: g.name, group: g, items });
    }
    const rest = visible.filter((s) => !s.group_id || !groupIds.has(s.group_id));
    if (rest.length) out.push({ key: "none", title: groups.length ? t("hosts.common.ohne_gruppe") : t("hosts.common.server"), group: null, items: rest });
    return out;
  }, [visible, groups, filter, q, groupIds, opts.favSection]);

  const counts = useMemo(() => {
    const byGroup = new Map<string | null, number>();
    const byTag = new Map<string, number>();
    for (const s of servers) {
      const gid = s.group_id && groupIds.has(s.group_id) ? s.group_id : null;
      byGroup.set(gid, (byGroup.get(gid) ?? 0) + 1);
      s.tag_ids.forEach((t) => byTag.set(t, (byTag.get(t) ?? 0) + 1));
    }
    return { all: servers.length, fav: servers.filter((s) => s.favorite).length, byGroup, byTag };
  }, [servers, groupIds]);

  return { library, servers, groups, tags, tagMap, live, visible, sections, counts };
}

export function addr(s: Server) {
  return `${s.username}@${s.host}${s.port !== 22 ? `:${s.port}` : ""}`;
}

export function firstTag(s: Server, tagMap: Map<string, Tag>): Tag | undefined {
  for (const id of s.tag_ids) {
    const t = tagMap.get(id);
    if (t) return t;
  }
  return undefined;
}

export function filterTitle(f: HostFilter, groups: Group[], tags: Tag[]): string {
  if (f.kind === "fav") return t("hosts.common.favoriten");
  if (f.kind === "group") return f.id === null ? t("hosts.common.ohne_gruppe") : (groups.find((g) => g.id === f.id)?.name ?? t("hosts.common.gruppe"));
  if (f.kind === "tag") return tags.find((t) => t.id === f.id)?.name ?? t("hosts.common.tag");
  return t("hosts.common.alle_server");
}

export function sameFilter(a: HostFilter, b: HostFilter) {
  return a.kind === b.kind && ("id" in a ? a.id : null) === ("id" in b ? b.id : null);
}

// ---------------------------------------------------------------- Aktionen

export async function toggleFav(s: Server) {
  patchServer(s.id, { favorite: !s.favorite });
  try {
    await api.serverFavorite(s.id, !s.favorite);
  } catch (e) {
    patchServer(s.id, { favorite: s.favorite });
    useStore.getState().fail(e);
  }
}

export async function removeServer(s: Server) {
  const st = useStore.getState();
  const ok = await st.confirm({
    title: t("hosts.common.loeschen", {
      name: s.name
    }),
    text: t("hosts.common.der_server_und_sein_gespeichertes"),
    confirmLabel: t("hosts.common.loeschen_2"),
    danger: true,
  });
  if (!ok) return;
  try {
    await api.serverDelete(s.id);
    await st.refreshLibrary();
    if (useStore.getState().selected === s.id) st.set({ selected: null });
  } catch (e) {
    st.fail(e);
  }
}

export async function duplicateServer(s: Server) {
  const st = useStore.getState();
  try {
    const id = await api.serverDuplicate(s.id);
    await st.refreshLibrary();
    st.set({ selected: id });
  } catch (e) {
    st.fail(e);
  }
}

export function serverMenu(s: Server): MenuEntry[] {
  const set = useStore.getState().set;
  return [
    { label: t("hosts.common.terminal_oeffnen"), hint: hint("hostsConnect"), icon: "terminal", onClick: () => openTerminal(s.id) },
    { label: t("hosts.common.dateien_oeffnen"), hint: hint("hostsFiles"), icon: "folder", onClick: () => void openSftp(s.id) },
    "-",
    { label: t("hosts.common.bearbeiten"), hint: hint("hostsEdit"), icon: "pencil", onClick: () => set({ editor: { serverId: s.id } }) },
    { label: t("hosts.common.duplizieren"), icon: "copy", onClick: () => void duplicateServer(s) },
    { label: s.favorite ? t("hosts.common.aus_favoriten_entfernen") : t("hosts.common.zu_favoriten"), icon: "star", onClick: () => void toggleFav(s) },
    "-",
    { label: t("hosts.common.loeschen_2"), hint: hint("hostsDelete"), icon: "trash", danger: true, onClick: () => void removeServer(s) },
  ];
}

export function groupMenu(g: Group, onRename: () => void): MenuEntry[] {
  return [
    { label: t("hosts.common.umbenennen"), icon: "pencil", onClick: onRename },
    {
      label: t("hosts.common.gruppe_loeschen"),
      icon: "trash",
      danger: true,
      onClick: async () => {
        const st = useStore.getState();
        const n = st.library?.servers.filter((s) => s.group_id === g.id).length ?? 0;
        const ok = await st.confirm({
          title: t("hosts.common.gruppe_loeschen_2", {
            name: g.name
          }),
          text: n === 0
            ? t("hosts.common.die_gruppe_ist_leer")
            : n === 1
              ? t("hosts.common.group_delete_one")
              : t("hosts.common.group_delete_many", { n }),
          confirmLabel: t("hosts.common.loeschen_2"),
          danger: true,
        });
        if (!ok) return;
        try {
          await api.groupDelete(g.id);
          const f = st.filter;
          if (f.kind === "group" && f.id === g.id) st.set({ filter: { kind: "all" } });
          await st.refreshLibrary();
        } catch (e) {
          st.fail(e);
        }
      },
    },
  ];
}

export async function saveGroup(id: string | null, name: string) {
  const st = useStore.getState();
  if (!name.trim()) return;
  try {
    await api.groupSave({ id, name: name.trim() });
    await st.refreshLibrary();
  } catch (e) {
    st.fail(e);
  }
}

// ---------------------------------------------------------------- Tastatur

/** Pfeiltasten, Enter, Umschalt+Enter, F2 und Entf für eine Serverliste. */
export function listKeys(e: React.KeyboardEvent, ids: string[]) {
  const st = useStore.getState();
  const cur = st.selected && ids.includes(st.selected) ? st.selected : null;
  const i = cur ? ids.indexOf(cur) : -1;
  const s = cur ? st.library?.servers.find((x) => x.id === cur) : undefined;
  const pick = (n: number) => {
    const id = ids[Math.max(0, Math.min(ids.length - 1, n))];
    if (!id) return;
    st.set({ selected: id });
    document.querySelector(`[data-server="${id}"]`)?.scrollIntoView({ block: "nearest" });
  };
  if (e.key === "ArrowDown") {
    e.preventDefault();
    pick(i + 1);
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    pick(i < 0 ? 0 : i - 1);
  } else if (e.key === "Home") {
    e.preventDefault();
    pick(0);
  } else if (e.key === "End") {
    e.preventDefault();
    pick(ids.length - 1);
  } else if (matches(e, "hostsFiles") && s) {
    e.preventDefault();
    void openSftp(s.id);
  } else if (matches(e, "hostsConnect") && s) {
    e.preventDefault();
    openTerminal(s.id);
  } else if (matches(e, "hostsEdit") && s) {
    e.preventDefault();
    st.set({ editor: { serverId: s.id } });
  } else if (matches(e, "hostsDelete") && s) {
    e.preventDefault();
    void removeServer(s);
  }
}

// ---------------------------------------------------------------- Bausteine

/** Eingabefeld für Namen direkt in der Liste. Enter speichert, Esc bricht ab. */
export function InlineName(props: {
  initial?: string;
  placeholder: string;
  onSubmit: (name: string) => void | Promise<void>;
  onCancel: () => void;
  className?: string;
}) {
  const [v, setV] = useState(props.initial ?? "");
  const done = useRef(false);
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  const finish = (commit: boolean) => {
    if (done.current) return;
    done.current = true;
    if (commit && v.trim() && v.trim() !== props.initial) void props.onSubmit(v.trim());
    else props.onCancel();
  };
  return (
    <input
      ref={ref}
      className={`input inline ${props.className ?? ""}`}
      value={v}
      maxLength={60}
      placeholder={props.placeholder}
      onChange={(e) => setV(e.target.value)}
      onBlur={() => finish(true)}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") {
          e.preventDefault();
          finish(true);
        } else if (e.key === "Escape") {
          e.preventDefault();
          finish(false);
        }
      }}
    />
  );
}

export function StatusDot(props: { live: boolean; title?: string }) {
  return <span className={`dot ${props.live ? "ok" : ""}`} title={props.title ?? (props.live ? t("hosts.common.verbunden") : undefined)} />;
}

export function EmptyHosts(props: { primary?: boolean }) {
  const set = useStore((s) => s.set);
  return (
    <div className="empty">
      <h3>{t("hosts.common.noch_keine_server")}</h3>
      <p>{t("hosts.common.lege_deinen_ersten_server_an")}</p>
      <button className={`btn ${props.primary ? "pri" : "sec"}`} onClick={() => set({ editor: { serverId: null } })}>
        <Icon name="plus" size={15} />{t("hosts.common.server_anlegen")}</button>
    </div>
  );
}

export function NoMatch(props: { onReset: () => void }) {
  return (
    <div className="empty">
      <h3>{t("hosts.common.nichts_gefunden")}</h3>
      <p>{t("hosts.common.kein_server_passt_zu_suche")}</p>
      <button className="btn" onClick={props.onReset}>{t("hosts.common.filter_zuruecksetzen")}</button>
    </div>
  );
}

/** Sucheingabe mit Strg+F. */
export function SearchField(props: { value: string; onChange: (v: string) => void; onEnter?: () => void; placeholder?: string }) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const st = useStore.getState();
      if (matches(e, "hostsSearch") && st.activeTab === null && st.view === "hosts") {
        e.preventDefault();
        ref.current?.focus();
        ref.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <label className="search">
      <Icon name="search" size={15} />
      <input
        ref={ref}
        value={props.value}
        placeholder={props.placeholder ?? t("hosts.common.suchen")}
        spellCheck={false}
        onChange={(e) => props.onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            props.onChange("");
            e.currentTarget.blur();
          }
          if (e.key === "Enter") props.onEnter?.();
          if (e.key === "ArrowDown") {
            e.preventDefault();
            (document.querySelector("[data-hostlist]") as HTMLElement | null)?.focus();
          }
        }}
      />
      {props.value ? (
        <button type="button" className="clear" onClick={() => props.onChange("")} title={t("hosts.common.leeren")} aria-label={t("hosts.common.leeren")}>
          <Icon name="x" size={13} />
        </button>
      ) : (
        <kbd>{hint("hostsSearch")}</kbd>
      )}
    </label>
  );
}

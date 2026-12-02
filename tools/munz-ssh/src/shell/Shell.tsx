// SPDX-License-Identifier: GPL-3.0-only
import { lazy, Suspense, useRef } from "react";
import { api } from "../api";
import { BasaltHome } from "../hosts/BasaltHome";
import { LeitstandHome } from "../hosts/LeitstandHome";
import { KonsoleHome } from "../hosts/KonsoleHome";
import { Win11Home } from "../hosts/Win11Home";
import { WerkbankGroups, WerkbankHome } from "../hosts/WerkbankHome";
import { Icon, type IconName } from "../icons";
import { tabState, useStore, VIEW_LABEL, type View } from "../store";
import { closeTab, tabTitle } from "../tabs";
import { designOf, type DesignId } from "../theme";
import { KeysView } from "../views/KeysView";
import { KnownHostsView } from "../views/KnownHostsView";
import { SettingsView } from "../settings/SettingsView";
import { SnippetsView } from "../snippets/SnippetsView";
import { t } from "../i18n";
import { withHint, hint } from "../shortcuts";

const TerminalTab = lazy(() => import("../term/TerminalTab"));
const SftpPane = lazy(() => import("../sftp/SftpPane"));
const StatusView = lazy(() => import("../status/StatusView").then((m) => ({ default: m.StatusView })));
const SyncView = lazy(() => import("../sync/SyncView").then((m) => ({ default: m.SyncView })));
const TunnelsView = lazy(() => import("../tunnels/TunnelsView").then((m) => ({ default: m.TunnelsView })));

const NAV: { id: View; label: string; short: string; icon: IconName }[] = [
  { id: "hosts", label: t("shell.shell.server"), short: t("shell.shell.server"), icon: "server" },
  { id: "status", label: t("shell.shell.status"), short: t("shell.shell.status"), icon: "activity" },
  { id: "tunnels", label: t("shell.shell.tunnel"), short: t("shell.shell.tunnel"), icon: "tunnel" },
  { id: "sync", label: t("shell.shell.sync"), short: t("shell.shell.sync"), icon: "sync" },
  { id: "snippets", label: t("shell.shell.snippets"), short: t("shell.shell.snippets"), icon: "code" },
  { id: "keys", label: "SSH-Keys", short: t("shell.shell.keys"), icon: "key" },
  { id: "known", label: t("shell.shell.bekannte_hosts"), short: t("shell.shell.hosts"), icon: "shield" },
  { id: "settings", label: t("shell.shell.einstellungen"), short: t("shell.shell.optionen"), icon: "sliders" },
];

function goView(view: View) {
  const st = useStore.getState();
  st.set({ view, activeTab: null, ...(view === "hosts" && st.view === "hosts" ? { filter: { kind: "all" } } : {}) });
}

export function Shell() {
  const theme = useStore((s) => s.settings?.theme);
  const id: DesignId = designOf(theme).id;
  if (id === "werkbank") {
    return (
      <div className="app werkbank">
        <WerkbankSide />
        <main className="main">
          <TabBar design={id} />
          <Content design={id} />
        </main>
      </div>
    );
  }
  if (id === "konsole") {
    return (
      <div className="app konsole">
        <TabBar design={id} />
        <div className="body">
          <SideNav design={id} />
          <Content design={id} />
        </div>
      </div>
    );
  }
  if (id === "glass") {
    return (
      <div className="app glass">
        <SideNav design={id} />
        <main className="main">
          <TabBar design={id} />
          <Content design={id} />
        </main>
      </div>
    );
  }
  if (id === "win11") {
    return (
      <div className="app win11">
        <TabBar design={id} />
        <div className="body">
          <SideNav design={id} />
          <Content design={id} />
        </div>
      </div>
    );
  }
  if (id === "hell") {
    return (
      <div className="app hell">
        <HellTop />
        <TabBar design={id} />
        <Content design={id} />
      </div>
    );
  }
  if (id === "leitstand") {
    return (
      <div className="app leitstand">
        <LeitstandTop />
        <TabBar design={id} />
        <Content design={id} />
      </div>
    );
  }
  return (
    <div className="app basalt">
      <BasaltRail />
      <main className="main">
        <TabBar design={id} />
        <Content design={id} />
      </main>
    </div>
  );
}

// ---------------------------------------------------------------- Navigation je Design

function BasaltRail() {
  const view = useStore((s) => s.view);
  const home = useStore((s) => s.activeTab === null);
  return (
    <nav className="rail" aria-label={t("shell.shell.bereiche")}>
      <div className="logo" aria-label={t("shell.shell.munz_ssh")}>
        <Mark size={24} />
      </div>
      {NAV.map((n) => (
        <button
          key={n.id}
          className={`ri ${view === n.id ? (home ? "on" : "half") : ""}`}
          onClick={() => goView(n.id)}
          title={n.label} aria-label={n.label}
          data-nav={n.id}
        >
          <Icon name={n.icon} size={19} />
          {n.short}
        </button>
      ))}
      <span className="sp" />
      <button className="ri" onClick={() => void api.vaultLock()} title={withHint(t("shell.shell.tresor_sperren_strg_umschalt_l"), "lock")} data-nav="lock">
        <Icon name="lock" size={19} />{t("shell.shell.sperren")}</button>
    </nav>
  );
}

function WerkbankSide() {
  const view = useStore((s) => s.view);
  const home = useStore((s) => s.activeTab === null);
  const filter = useStore((s) => s.filter);
  const lib = useStore((s) => s.library);
  const counts: Partial<Record<View, number>> = {
    hosts: lib?.servers.length,
    status: lib?.servers.filter((s) => s.status_enabled).length,
    tunnels: lib?.servers.reduce((n, s) => n + s.tunnels.length, 0),
    sync: lib?.syncs.length,
    snippets: lib?.snippets.length,
    keys: lib?.keys.length,
    known: lib?.known_hosts.length,
  };
  return (
    <aside className="side">
      <div className="brand">{t("shell.shell.munz_ssh")}<small>{t("shell.shell.munz_tools")}</small>
      </div>
      {NAV.map((n) => (
        <button
          key={n.id}
          className={`nav ${view === n.id && home && (n.id !== "hosts" || filter.kind === "all") ? "on" : ""}`}
          onClick={() => goView(n.id)}
          data-nav={n.id}
        >
          <Icon name={n.icon} size={16} />
          {n.label}
          {counts[n.id] ? <span className="n">{counts[n.id]}</span> : null}
        </button>
      ))}
      <WerkbankGroups />
      <div className="foot">
        <button className="nav" onClick={() => void api.vaultLock()} title="Strg+Umschalt+L" data-nav="lock">
          <Icon name="lock" size={16} />{t("shell.shell.sperren")}</button>
      </div>
    </aside>
  );
}

function LeitstandTop() {
  const view = useStore((s) => s.view);
  const home = useStore((s) => s.activeTab === null);
  const set = useStore((s) => s.set);
  return (
    <header className="top">
      <button className="brand" onClick={() => goView("hosts")}>{t("shell.shell.munz_ssh")}<small>{t("shell.shell.munz_tools")}</small>
      </button>
      <button className="cmd" onClick={() => set({ palette: { mode: "all" } })} data-action="palette">
        <Icon name="search" size={15} />{t("shell.shell.server_suchen_verbinden_oder_befehl")}<kbd>{hint("palette")}</kbd>
      </button>
      <div className="ti">
        {NAV.map((n) => (
          <button
            key={n.id}
            className={`ib ${view === n.id ? (home ? "on" : "half") : ""}`}
            title={n.label} aria-label={n.label}
            onClick={() => goView(n.id)}
            data-nav={n.id}
          >
            <Icon name={n.icon} size={17} />
          </button>
        ))}
        <span className="vr" />
        <button className="ib" title={withHint(t("shell.shell.tresor_sperren_strg_umschalt_l"), "lock")} aria-label={withHint(t("shell.shell.tresor_sperren_strg_umschalt_l"), "lock")} onClick={() => void api.vaultLock()} data-nav="lock">
          <Icon name="lock" size={17} />
        </button>
      </div>
    </header>
  );
}

/** Zeichen von Munz SSH aus dem Logo-Paket Munz Tools */
export function Mark(props: { size: number }) {
  return (
    <svg viewBox="0 0 48 48" width={props.size} height={props.size} aria-hidden="true" className="mark">
      <path d="M15.5 8.5H8.5V39.5H15.5M32.5 8.5H39.5V39.5H32.5" fill="none" stroke="currentColor" strokeWidth="4.6" strokeLinecap="round" strokeLinejoin="round" />
      <path d="M19 19.5l4.5 4.5-4.5 4.5" fill="none" stroke="currentColor" strokeWidth="3.2" strokeLinecap="round" strokeLinejoin="round" />
      <path d="M25.8 29.2H29.6" fill="none" stroke="currentColor" strokeWidth="3.2" strokeLinecap="round" />
    </svg>
  );
}

/** Seitenleiste für Konsole, Liquid Glass und Windows 11 nativ */
function SideNav(props: { design: "konsole" | "glass" | "win11" }) {
  const view = useStore((s) => s.view);
  const home = useStore((s) => s.activeTab === null);
  const main = NAV.filter((n) => n.id !== "settings");
  const btn = (n: (typeof NAV)[number]) => (
    <button
      key={n.id}
      className={`nav ${view === n.id ? (home ? "on" : "half") : ""}`}
      onClick={() => goView(n.id)}
      data-nav={n.id}
    >
      <Icon name={n.icon} size={props.design === "win11" ? 17 : 16} />
      {n.label}
    </button>
  );
  const lock = (
    <button className="nav" onClick={() => void api.vaultLock()} title="Strg+Umschalt+L" data-nav="lock">
      <Icon name="lock" size={props.design === "win11" ? 17 : 16} />{t("shell.shell.sperren")}</button>
  );
  return (
    <aside className="side snav">
      {props.design === "konsole" && (
        <div className="vault">
          <Mark size={28} />
          <div>
            <b>{t("shell.shell.munz_ssh")}</b>{t("shell.shell.persoenlicher_tresor")}</div>
        </div>
      )}
      {props.design === "glass" && (
        <div className="brand">
          <Mark size={22} />{t("shell.shell.munz_ssh")}</div>
      )}
      {main.map(btn)}
      <span className="sp" />
      {props.design === "win11" ? (
        <>
          {lock}
          {btn(NAV.find((n) => n.id === "settings")!)}
        </>
      ) : (
        <>
          {btn(NAV.find((n) => n.id === "settings")!)}
          {lock}
        </>
      )}
    </aside>
  );
}

/** Kopfzeile von Hell: Zeichen, Navigation als Text, rechts Optionen und Sperren */
function HellTop() {
  const view = useStore((s) => s.view);
  const home = useStore((s) => s.activeTab === null);
  return (
    <header className="htop">
      <button className="hbrand" onClick={() => goView("hosts")}>
        <Mark size={24} />
        <span>
          <b>{t("shell.shell.munz")}</b>{" "}{t("shell.shell.ssh")}</span>
      </button>
      <nav className="hnav" aria-label={t("shell.shell.bereiche")}>
        {NAV.filter((n) => n.id !== "settings").map((n) => (
          <button
            key={n.id}
            className={view === n.id ? (home ? "on" : "half") : ""}
            onClick={() => goView(n.id)}
            data-nav={n.id}
          >
            {n.short}
          </button>
        ))}
      </nav>
      <div className="hr">
        <button className={`ib ${view === "settings" ? "on" : ""}`} title={t("shell.shell.einstellungen")} aria-label={t("shell.shell.einstellungen")} onClick={() => goView("settings")} data-nav="settings">
          <Icon name="sliders" size={17} />
        </button>
        <button className="ib" title={withHint(t("shell.shell.tresor_sperren_strg_umschalt_l"), "lock")} aria-label={withHint(t("shell.shell.tresor_sperren_strg_umschalt_l"), "lock")} onClick={() => void api.vaultLock()} data-nav="lock">
          <Icon name="lock" size={17} />
        </button>
      </div>
    </header>
  );
}

// ---------------------------------------------------------------- Tabs

function TabBar(props: { design: DesignId }) {
  const tabs = useStore((s) => s.tabs);
  const activeTab = useStore((s) => s.activeTab);
  const view = useStore((s) => s.view);
  const set = useStore((s) => s.set);
  const ref = useRef<HTMLDivElement>(null);
  const homeLabel =
    props.design === "leitstand" && view === "hosts" ? t("shell.shell.uebersicht") : props.design === "konsole" && view === "hosts" ? t("shell.shell.tresor") : VIEW_LABEL[view];
  return (
    <div
      className="tabs"
      role="tablist"
      ref={ref}
      onWheel={(e) => {
        if (ref.current && Math.abs(e.deltaY) > Math.abs(e.deltaX)) ref.current.scrollLeft += e.deltaY;
      }}
    >
      <button
        role="tab"
        aria-selected={activeTab === null}
        className={`tab home ${activeTab === null ? "on" : ""}`}
        onClick={() => set({ activeTab: null })}
        data-tab="home"
      >
        {props.design === "konsole" ? (
          <Mark size={15} />
        ) : (
          !["basalt", "glass", "hell"].includes(props.design) && <Icon name={NAV.find((n) => n.id === view)!.icon} size={14} />
        )}
        <span className="tt">{homeLabel}</span>
      </button>
      {tabs.map((tx) => {
        const state = tabState(tx);
        const title = tabTitle(tx);
        return (
          <div
            key={tx.id}
            role="tab"
            aria-selected={activeTab === tx.id}
            className={`tab ${activeTab === tx.id ? "on" : ""}`}
            onMouseDown={(e) => {
              if (e.button === 1) {
                e.preventDefault();
                void closeTab(tx.id);
              } else if (e.button === 0) set({ activeTab: tx.id });
            }}
            title={tx.kind === "terminal" ? tx.panes.map((p) => p.title).join(", ") : (tx.message ?? tx.title)}
            data-tab={tx.kind}
          >
            <span className={`dot ${state === "connected" ? "ok" : state === "error" ? "bad" : state === "closed" ? "" : "wait"}`} />
            {tx.kind === "sftp" && <Icon name="folder" size={13} />}
            {tx.kind === "terminal" && tx.panes.length > 1 && <Icon name="splitRow" size={13} />}
            {tx.panes.some((p) => p.log) && <Icon name="record" size={11} className="rec" title={t("shell.shell.mitschnitt_laeuft")} />}
            <span className="tt">{title}</span>
            <button
              className="x"
              title={withHint(t("shell.shell.schliessen_strg_umschalt_w"), "closeTab")} aria-label={withHint(t("shell.shell.schliessen_strg_umschalt_w"), "closeTab")}
              onMouseDown={(e) => e.stopPropagation()}
              onClick={(e) => {
                e.stopPropagation();
                void closeTab(tx.id);
              }}
            >
              <Icon name="x" size={13} />
            </button>
          </div>
        );
      })}
    </div>
  );
}

// ---------------------------------------------------------------- Inhalt

function Content(props: { design: DesignId }) {
  const view = useStore((s) => s.view);
  const activeTab = useStore((s) => s.activeTab);
  const tabs = useStore((s) => s.tabs);
  const Home =
    props.design === "werkbank"
      ? WerkbankHome
      : props.design === "leitstand"
        ? LeitstandHome
        : props.design === "konsole"
          ? KonsoleHome
          : props.design === "win11"
            ? Win11Home
            : BasaltHome;
  return (
    <div className="content">
      {activeTab === null && (
        <div className="pane visible view" key={view}>
          {view === "hosts" && <Home />}
          {view === "status" && (
            <Suspense fallback={null}>
              <StatusView />
            </Suspense>
          )}
          {view === "sync" && (
            <Suspense fallback={null}>
              <SyncView />
            </Suspense>
          )}
          {view === "tunnels" && (
            <Suspense fallback={null}>
              <TunnelsView />
            </Suspense>
          )}
          {view === "snippets" && <SnippetsView />}
          {view === "keys" && <KeysView />}
          {view === "known" && <KnownHostsView />}
          {view === "settings" && <SettingsView />}
        </div>
      )}
      {tabs.map((tx) => (
        <Suspense key={tx.id} fallback={activeTab === tx.id ? <div className="pane visible loading-pane" /> : null}>
          {tx.kind === "sftp" ? (
            <SftpPane tabId={tx.id} visible={activeTab === tx.id} />
          ) : (
            <TerminalTab tab={tx} visible={activeTab === tx.id} />
          )}
        </Suspense>
      ))}
    </div>
  );
}

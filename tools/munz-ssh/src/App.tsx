// SPDX-License-Identifier: GPL-3.0-only
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type HostKeyPrompt, type LockEvent, type PqcWarning } from "./api";
import { showWindow } from "./boot";
import { LockScreen, SetupScreen } from "./gate/Gate";
import { HostEditor } from "./overlays/HostEditor";
import { HostKeyDialog } from "./overlays/HostKeyDialog";
import { PqcWarningDialog } from "./overlays/PqcWarningDialog";
import { KeyImport } from "./overlays/KeyImport";
import { MigrateWizard } from "./overlays/MigrateWizard";
import { ConfirmDialog, Toasts } from "./overlays/Modal";
import { Palette } from "./overlays/Palette";
import { TagManager } from "./overlays/TagManager";
import { Shell } from "./shell/Shell";
import { useStore } from "./store";
import { closePane, closeTab, cycleTab, moveFocus, splitPane } from "./tabs";
import { SnippetEditor } from "./snippets/SnippetEditor";
import { RunResults, SnippetRun } from "./snippets/SnippetRun";
import { applyDesign } from "./theme";
import { initTunnels } from "./tunnels/tunnels";
import { initSyncs } from "./sync/syncs";
import { startUpdateChecks } from "./update/update";
import { syncLangPref, t } from "./i18n";
import { applyMotion } from "./motion";
import { eventCombo, matchIn, shellOwns } from "./shortcuts";

const BackupDialogs = lazy(() => import("./views/Backup").then((m) => ({ default: m.BackupDialogs })));
const SyncEditor = lazy(() => import("./sync/SyncView").then((m) => ({ default: m.SyncEditor })));
const SftpDialogs = lazy(() => import("./sftp/SftpPane").then((m) => ({ default: m.SftpDialogs })));

async function boot() {
  const fonts = Promise.all([
    document.fonts.load("400 13px \"IBM Plex Sans\""),
    document.fonts.load("600 13px \"IBM Plex Sans\""),
  ]).catch(() => {});
  const [settings, status] = await Promise.all([api.settingsGet(), api.vaultStatus(), fonts]);
  // Sprache aus settings.json gewinnt. Weicht der Zwischenspeicher ab (z. B. nach einem Import), einmal neu laden.
  if (syncLangPref(settings.language)) {
    location.reload();
    return;
  }
  applyDesign(settings.theme);
  applyMotion(settings.motion);
  useStore.getState().set({ settings, status });
}

export default function App() {
  const status = useStore((s) => s.status);
  const everUnlocked = useStore((s) => s.everUnlocked);
  const settings = useStore((s) => s.settings);
  const hasSftp = useStore((s) => s.tabs.some((t) => t.kind === "sftp"));
  // Einmal geöffnet, bleibt der Editor geladen (für die Schließen-Animation)
  const syncEditorOpen = useStore((s) => !!s.syncEditor);
  const [syncEditorUsed, setSyncEditorUsed] = useState(false);
  useEffect(() => {
    if (syncEditorOpen) setSyncEditorUsed(true);
  }, [syncEditorOpen]);
  const backupOpen = useStore((s) => !!s.backup);
  const [backupUsed, setBackupUsed] = useState(false);
  useEffect(() => {
    if (backupOpen) setBackupUsed(true);
  }, [backupOpen]);
  const ready = !!status && !!settings;

  useEffect(() => {
    boot().catch((e) => {
      // Ohne Einstellungen trotzdem etwas zeigen
      console.error(e);
      showWindow();
    });
  }, []);

  // Erst zeigen, wenn das erste echte Bild steht
  useEffect(() => {
    if (!ready) return;
    showWindow();
    // Erst nach dem sichtbaren Fenster, damit der Start nicht wartet
    const t = setTimeout(startUpdateChecks, 3000);
    return () => clearTimeout(t);
  }, [ready]);

  // Events aus dem Backend
  useEffect(() => {
    const un = [
      listen<LockEvent>("vault-locked", (e) => {
        const st = useStore.getState();
        st.confirmReq?.resolve(false);
        st.set({
          status: st.status ? { ...st.status, unlocked: false } : st.status,
          lockReason: e.payload.reason,
          editor: null,
          keyImportOpen: false,
          migrate: null,
          tagsOpen: false,
          palette: null,
          snippetEditor: null,
          syncEditor: null,
          backup: null,
          snippetRun: null,
          hostPrompts: [],
          pqcWarnings: [],
          confirmReq: null,
        });
      }),
      // Schließen mit laufenden Verbindungen, Tunneln oder Syncs: nachfragen
      listen("munz-close-requested", async () => {
        const { openConnections } = await import("./update/update");
        const st = useStore.getState();
        const open = openConnections();
        if (open > 0) {
          const ok = await st.confirm({
            title: t("app.quitTitle"),
            text: open === 1 ? t("app.quitOne") : t("app.quitMany", { n: open }),
            confirmLabel: t("app.quitConfirm"),
          });
          if (!ok) return;
        }
        await api.appQuit();
      }),
      listen<HostKeyPrompt>("hostkey-prompt", (e) => {
        const st = useStore.getState();
        st.set({ hostPrompts: [...st.hostPrompts, e.payload] });
      }),
      // Klassischer Schlüsseltausch: eine Warnung pro Server, auch wenn mehrere
      // Verbindungen (Status, Tunnel, Sync) gleichzeitig zum selben Server aufgehen
      listen<PqcWarning>("pqc-warning", (e) => {
        const st = useStore.getState();
        const w = e.payload;
        const rest = st.pqcWarnings.filter((x) => !(x.host.toLowerCase() === w.host.toLowerCase() && x.port === w.port));
        st.set({ pqcWarnings: [...rest, w] });
      }),
    ];
    return () => un.forEach((p) => void p.then((f) => f()));
  }, []);

  // Laufende Verbindungen an den Kern melden, damit das Schließen nur dann nachfragt
  useEffect(() => {
    let last = -1;
    let un: (() => void)[] = [];
    void import("./update/update").then(({ openConnections }) => {
      const report = () => {
        const n = openConnections();
        if (n !== last) {
          last = n;
          void api.setBusy(n).catch(() => {});
        }
      };
      void Promise.all([import("./tunnels/tunnels"), import("./sync/syncs")]).then(([tu, sy]) => {
        un = [useStore.subscribe(report), tu.useTunnels.subscribe(report), sy.useSyncs.subscribe(report)];
        report();
      });
    });
    return () => un.forEach((f) => f());
  }, []);

  // Aktivität melden (für die automatische Sperre)
  const lastPing = useRef(0);
  useEffect(() => {
    const ping = () => {
      const now = Date.now();
      if (now - lastPing.current < 20_000) return;
      if (!useStore.getState().status?.unlocked) return;
      lastPing.current = now;
      void api.activityPing();
    };
    const evs = ["mousemove", "mousedown", "keydown", "wheel"] as const;
    evs.forEach((ev) => window.addEventListener(ev, ping, { passive: true }));
    return () => evs.forEach((ev) => window.removeEventListener(ev, ping));
  }, []);

  // Tastenkürzel (einstellbar, siehe src/shortcuts)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const st = useStore.getState();
      if (!st.status?.unlocked || e.defaultPrevented) return;
      // Während ein Kürzel aufgenommen wird, nichts auslösen
      if ((e.target as HTMLElement | null)?.closest?.("[data-capture]")) return;
      const tab = st.tabs.find((t) => t.id === st.activeTab);
      const term = tab?.kind === "terminal" ? tab : null;
      const inTerminal = (e.target as HTMLElement | null)?.closest?.(".xterm") != null;
      const combo = eventCombo(e);
      if (!combo) return;
      // Im Terminal gehören viele Kombinationen der Shell
      if (inTerminal && shellOwns(combo)) return;
      const id = matchIn(e, "app", ...(term ? (["terminal"] as const) : []));
      if (!id) return;
      const run = (f: () => void) => {
        e.preventDefault();
        f();
      };
      if (id === "palette" && inTerminal) return;
      if (id === "palette" || id === "palette.terminal" || id === "newConnection")
        return run(() => st.set({ palette: st.palette ? null : { mode: "all" } }));
      if (id === "closeTab" && tab)
        return run(() => {
          if (term?.focus && term.panes.length > 1) void closePane(term.focus);
          else void closeTab(tab.id);
        });
      if (id === "lock") return run(() => void api.vaultLock());
      if (id === "nextTab") return run(() => cycleTab(1));
      if (id === "prevTab") return run(() => cycleTab(-1));
      if (/^tab[1-9]$/.test(id)) {
        const target = st.tabs[Number(id.slice(3)) - 1];
        if (target) run(() => st.set({ activeTab: target.id }));
        return;
      }
      if (!term) return;
      if (id === "termSearch") return run(() => void import("./term/TerminalTab").then((m) => m.openSearch(term.id)));
      if ((id === "splitRight" || id === "splitDown") && term.focus)
        return run(() => splitPane(term.id, term.focus!, id === "splitRight" ? "row" : "col"));
      const dirs: Record<string, "left" | "right" | "up" | "down"> = { paneLeft: "left", paneRight: "right", paneUp: "up", paneDown: "down" };
      if (dirs[id] && term.panes.length > 1) return run(() => moveFocus(dirs[id]));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const afterUnlock = async (viaRecovery: boolean) => {
    const st = useStore.getState();
    await Promise.all([st.refreshStatus(), st.refreshLibrary()]);
    st.set({ everUnlocked: true, lockReason: null });
    initTunnels();
    initSyncs();
    if (viaRecovery) {
      const ok = await st.confirm({
        title: t("app.windows_hello_neu_verknuepfen"),
        text: t("app.du_hast_mit_dem_wiederherstellungsschlue"),
        confirmLabel: t("app.neu_verknuepfen"),
      });
      if (ok) {
        try {
          await api.vaultRebindHello();
          st.toast(t("app.windows_hello_ist_neu_verknuepft"), "success");
        } catch (e) {
          st.fail(e);
        }
      }
    }
  };

  if (!status || !settings) return null;

  if (!status.initialized) {
    return (
      <>
        <SetupScreen
          onDone={async () => {
            await afterUnlock(false);
            // Beim ersten Einrichten die Umstiegshilfe anbieten
            useStore.getState().set({ migrate: "auto" });
          }}
        />
        <Toasts />
      </>
    );
  }

  if (!status.unlocked && !everUnlocked) {
    return (
      <>
        <LockScreen autoPrompt onUnlocked={(r) => void afterUnlock(r)} />
        <ConfirmDialog />
        <Toasts />
      </>
    );
  }

  return (
    <>
      <Shell />
      {!status.unlocked && <LockScreen overlay autoPrompt={false} onUnlocked={(r) => void afterUnlock(r)} />}
      <HostEditor />
      <KeyImport />
      <MigrateWizard />
      <TagManager />
      <SnippetEditor />
      <SnippetRun />
      <RunResults />
      <Palette />
      <HostKeyDialog />
      <PqcWarningDialog />
      {backupUsed && (
        <Suspense fallback={null}>
          <BackupDialogs />
        </Suspense>
      )}
      {syncEditorUsed && (
        <Suspense fallback={null}>
          <SyncEditor />
        </Suspense>
      )}
      {hasSftp && (
        <Suspense fallback={null}>
          <SftpDialogs />
        </Suspense>
      )}
      <ConfirmDialog />
      <Toasts />
    </>
  );
}

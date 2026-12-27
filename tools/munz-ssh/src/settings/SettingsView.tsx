// SPDX-License-Identifier: GPL-3.0-only
// Einstellungen in der Reihenfolge des Ökosystems: Allgemein, Seiten des Tools, Design,
// Tastenkürzel, Windows, Updates, Info.
import { useEffect, useState } from "react";
import { api, type Settings } from "../api";
import { RecoveryKeyBlock } from "../gate/Gate";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { Modal } from "../overlays/Modal";
import { useStore, type SettingsPage } from "../store";
import { DESIGNS, previewOf, type Design } from "../theme";
import { saveSettings } from "./settingsSave";
import { Select } from "../ui/Select";
import { englishComplete, lang, syncLangPref, t, locale } from "../i18n";
import { hint } from "../shortcuts";
import { Group, Row, Toggle } from "./parts";
import { ShortcutsPage } from "./ShortcutsPage";
import { UpdatesPage } from "./UpdatesPage";
import { InfoPage } from "./InfoPage";

const PAGES: { id: SettingsPage; icon: string; sep?: boolean }[] = [
  { id: "general", icon: "sliders" },
  { id: "security", icon: "shield", sep: true },
  { id: "terminal", icon: "terminal" },
  { id: "files", icon: "folder" },
  { id: "status", icon: "activity" },
  { id: "backup", icon: "download" },
  { id: "design", icon: "eye", sep: true },
  { id: "shortcuts", icon: "key" },
  { id: "windows", icon: "monitor" },
  { id: "updates", icon: "refresh" },
  { id: "info", icon: "info" },
];

/** Kleine Skizze des Aufbaus in den Farben des Designs. */
function Preview(props: { d: Design }) {
  const src = previewOf(props.d.id);
  return <div className="pv">{src && <img src={src} alt="" draggable={false} />}</div>;
}

export function SettingsView() {
  const settings = useStore((s) => s.settings);
  const page = useStore((s) => s.settingsPage);
  const { fail, confirm } = useStore.getState();
  const [vscode, setVscode] = useState<string | null | undefined>(undefined);
  const [vsPath, setVsPath] = useState("");
  const [logDir, setLogDir] = useState("");
  const [logDefault, setLogDefault] = useState("");
  const [newRecovery, setNewRecovery] = useState<string | null>(null);
  const recoveryEx = useExit(newRecovery);
  const [busy, setBusy] = useState(false);
  const [rebound, setRebound] = useState(false);

  useEffect(() => {
    void api.vscodeDetect().then(setVscode);
    void api.logDirGet().then(setLogDefault);
  }, []);
  useEffect(() => {
    setLogDir(settings?.log_dir ?? "");
  }, [settings?.log_dir]);
  useEffect(() => {
    setVsPath(settings?.vscode_path ?? "");
  }, [settings?.vscode_path]);

  if (!settings) return null;
  const save = (patch: Partial<Settings>) => void saveSettings(patch);

  const rebind = async () => {
    setBusy(true);
    try {
      await api.vaultRebindHello();
      setRebound(true);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const rotate = async () => {
    const ok = await confirm({
      title: t("settings.settingsView.neuen_wiederherstellungsschluessel_erzeu"),
      text: t("settings.settingsView.der_bisherige_schluessel_funktioniert_da"),
      confirmLabel: t("settings.settingsView.neu_erzeugen"),
    });
    if (!ok) return;
    try {
      setNewRecovery(await api.vaultRotateRecovery());
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="page settings with-nav">
      <nav className="set-nav" aria-label={t("settings.settingsView.einstellungen")}>
        <h1>{t("settings.settingsView.einstellungen")}</h1>
        {PAGES.map((p) => (
          <button
            key={p.id}
            className={`set-nav-item ${page === p.id ? "on" : ""} ${p.sep ? "sep" : ""}`}
            aria-current={page === p.id ? "page" : undefined}
            onClick={() => useStore.getState().set({ settingsPage: p.id })}
            data-page={p.id}
          >
            <Icon name={p.icon as never} size={15} />
            {t(`settings.page.${p.id}`)}
          </button>
        ))}
      </nav>
      <div className="spage" key={page}>
        <div className="page-head">
          <h2 className="spage-title">{t(`settings.page.${page}`)}</h2>
        </div>
        {page === "general" && <GeneralPage />}
        {page === "security" && (
          <>
      <section className="sgroup">
        <Row
          title={t("settings.settingsView.automatisch_sperren")}
          desc={
            settings.lock_minutes === 0
              ? t("settings.settingsView.nie_nach_zeit_sperrt_windows")
              : t("settings.settingsView.nach_dieser_zeit_ohne_nutzung")
          }
          htmlFor="s-lock"
        >
          <Select
            id="s-lock"
            value={settings.lock_minutes}
            onChange={(v) => save({ lock_minutes: v })}
            options={[1, 5, 10, 15, 30, 60, 120, 240, 360, 0].map((m) => ({
              value: m,
              label: m === 0 ? t("settings.settingsView.nie") : m === 1 ? t("settings.settingsView.t_1_minute") : m < 60 ? t("settings.settingsView.minuten", {
                m: m
              }) : (m === 60 ? t("settings.settingsView.eine_stunde") : t("settings.settingsView.stunden", { v: m / 60 })),
            }))}
          />
        </Row>
        <Row title={t("settings.settingsView.jetzt_sperren")} desc={t("settings.settingsView.laufende_sitzungen_bleiben_verbunden_str", { key: hint("lock") })}>
          <button className="btn" onClick={() => void api.vaultLock()}>
            <Icon name="lock" size={15} />{t("settings.settingsView.sperren")}</button>
        </Row>
        <Row
          title={t("settings.settingsView.windows_hello_neu_verknuepfen")}
          desc={rebound ? <span className="ok">{t("settings.settingsView.neu_verknuepft")}</span> : t("settings.settingsView.nach_einer_neuinstallation_oder_neuen")}
        >
          <button className="btn" disabled={busy} onClick={() => void rebind()}>
            {busy ? <span className="spinner" /> : <Icon name="finger" size={15} />}{t("settings.settingsView.neu_verknuepfen")}</button>
        </Row>
        <Row title={t("settings.settingsView.wiederherstellungsschluessel")} desc={t("settings.settingsView.erzeugt_einen_neuen_schluessel_der")}>
          <button className="btn" onClick={() => void rotate()}>
            <Icon name="key" size={15} />{t("settings.settingsView.neu_erzeugen")}</button>
        </Row>
      </section>
          </>
        )}
        {page === "terminal" && (
          <>
      <section className="sgroup">
        <Row title={t("settings.settingsView.schriftgroesse")} htmlFor="s-font">
          <Select
            id="s-font"
            value={settings.terminal_font_size}
            onChange={(v) => save({ terminal_font_size: v })}
            options={[11, 12, 13, 14, 15, 16, 18, 20, 22].map((n) => ({ value: n, label: `${n} px` }))}
          />
        </Row>
        <Row title={t("settings.settingsView.cursor")} htmlFor="s-cursor">
          <Select
            id="s-cursor"
            value={settings.cursor_style}
            onChange={(v) => save({ cursor_style: v })}
            options={[
              { value: "block", label: t("settings.settingsView.block") },
              { value: "bar", label: t("settings.settingsView.strich") },
              { value: "underline", label: t("settings.settingsView.unterstrich") },
            ]}
          />
        </Row>
        <Row title={t("settings.settingsView.cursor_blinkt")}>
          <Toggle label={t("settings.settingsView.cursor_blinkt")} checked={settings.cursor_blink} onChange={(v) => save({ cursor_blink: v })} />
        </Row>
        <Row title={t("settings.settingsView.verlauf")} desc={t("settings.settingsView.zeilen_die_du_zurueckscrollen_kannst")} htmlFor="s-scroll">
          <Select
            id="s-scroll"
            value={settings.terminal_scrollback}
            onChange={(v) => save({ terminal_scrollback: v })}
            options={[1000, 5000, 10000, 50000, 100000].map((n) => ({ value: n, label: t("settings.settingsView.zeilen", {
              toLocaleString: n.toLocaleString(locale())
            }) }))}
          />
        </Row>
        <Row title={t("settings.settingsView.rechtsklick")} desc={t("settings.settingsView.mit_markierung_kopieren_ohne_markierung")}>
          <Toggle label={t("settings.settingsView.rechtsklick")} checked={settings.right_click_paste} onChange={(v) => save({ right_click_paste: v })} />
        </Row>
        <Row title={t("settings.settingsView.markieren_kopiert")} desc={t("settings.settingsView.markierter_text_landet_sofort_in")}>
          <Toggle label={t("settings.settingsView.markieren_kopiert")} checked={settings.copy_on_select} onChange={(v) => save({ copy_on_select: v })} />
        </Row>
        <Row title={t("settings.settingsView.schliessen_bestaetigen")} desc={t("settings.settingsView.nachfragen_bevor_ein_tab_mit")}>
          <Toggle label={t("settings.settingsView.schliessen_bestaetigen")} checked={settings.confirm_close_tab} onChange={(v) => save({ confirm_close_tab: v })} />
        </Row>
      </section>
      <section className="sgroup">
        <h2>{t("settings.settingsView.mitschnitt")}</h2>
        <Row
          title={t("settings.settingsView.ordner")}
          htmlFor="s-logdir"
          desc={logDefault ? t("settings.settingsView.text_ohne_farbcodes_jede_zeile", {
            logDefault: logDefault
          }) : t("settings.settingsView.text_ohne_farbcodes_jede_zeile_2")}
        >
          <input
            id="s-logdir"
            className="input mono small"
            placeholder={t("settings.settingsView.dokumente_munz_ssh_logs")}
            value={logDir}
            onChange={(e) => setLogDir(e.target.value)}
            onBlur={async () => {
              if (logDir.trim() !== settings.log_dir) {
                await saveSettings({ log_dir: logDir.trim() });
                setLogDefault(await api.logDirGet());
              }
            }}
          />
        </Row>
      </section>
          </>
        )}
        {page === "files" && (
          <>
      <section className="sgroup">
        <Row title={t("settings.settingsView.uebertragung_automatisch")} desc={t("settings.settingsView.uebertragung_automatisch_desc")}>
          <Toggle label={t("settings.settingsView.uebertragung_automatisch")} checked={settings.transfer_auto} onChange={(v) => save({ transfer_auto: v })} />
        </Row>
        {!settings.transfer_auto && (
          <>
        <Row title={t("settings.settingsView.verbindungen")} desc={t("settings.settingsView.gleichzeitige_sftp_verbindungen_pro_serv")} htmlFor="s-conn">
          <Select
            id="s-conn"
            value={settings.transfer_connections}
            onChange={(v) => save({ transfer_connections: v })}
            options={Array.from({ length: 16 }, (_, i) => i + 1).map((n) => ({ value: n, label: String(n) }))}
          />
        </Row>
        <Row title={t("settings.settingsView.aufteilen_ab")} desc={t("settings.settingsView.groessere_dateien_laufen_in_stuecken")} htmlFor="s-split">
          <Select
            id="s-split"
            value={settings.transfer_split_mb}
            onChange={(v) => save({ transfer_split_mb: v })}
            options={[16, 32, 64, 128, 256, 512, 1024].map((n) => ({ value: n, label: `${n} MB` }))}
          />
        </Row>
        <Row title={t("settings.settingsView.stueckgroesse")} htmlFor="s-chunk">
          <Select
            id="s-chunk"
            value={settings.transfer_chunk_mb}
            onChange={(v) => save({ transfer_chunk_mb: v })}
            options={[4, 8, 16, 32, 64, 128].map((n) => ({ value: n, label: `${n} MB`, disabled: n > settings.transfer_split_mb }))}
          />
        </Row>
          </>
        )}
        <Row
          title={t("settings.settingsView.vs_code")}
          htmlFor="s-code"
          desc={vscode === undefined ? t("settings.settingsView.suche") : vscode ? t("settings.settingsView.gefunden", {
            vscode: vscode
          }) : t("settings.settingsView.nicht_gefunden_trag_den_pfad")}
        >
          <input
            id="s-code"
            className="input mono small"
            placeholder={t("settings.settingsView.automatisch")}
            value={vsPath}
            onChange={(e) => setVsPath(e.target.value)}
            onBlur={async () => {
              if (vsPath !== settings.vscode_path) {
                await saveSettings({ vscode_path: vsPath.trim() });
                setVscode(await api.vscodeDetect());
              }
            }}
          />
        </Row>
      </section>
          </>
        )}
        {page === "status" && (
          <>
      <section className="sgroup">
        <Row title={t("settings.settingsView.aktualisieren")} desc={t("settings.settingsView.nur_solange_die_statusseite_offen")} htmlFor="s-interval">
          <Select
            id="s-interval"
            value={settings.status_interval}
            options={[2, 5, 10, 30, 60].map((v) => ({ value: v, label: v === 60 ? t("settings.settingsView.jede_minute") : t("settings.settingsView.alle_sekunden", {
              v: v
            }) }))}
            onChange={(v) => save({ status_interval: v })}
          />
        </Row>
      </section>
          </>
        )}
        {page === "backup" && (
          <>
      <section className="sgroup">
        <Row title={t("settings.settingsView.exportieren")} desc={t("settings.settingsView.verschluesselte_datei_mit_servern_keys")}>
          <button className="btn" onClick={() => useStore.getState().set({ backup: "export" })} data-action="open-export">
            <Icon name="upload" size={14} />{t("settings.settingsView.exportieren")}</button>
        </Row>
        <Row title={t("settings.settingsView.importieren")} desc={t("settings.settingsView.eine_export_datei_oeffnen_neues")}>
          <button className="btn" onClick={() => useStore.getState().set({ backup: "import" })} data-action="open-import">
            <Icon name="download" size={14} />{t("settings.settingsView.importieren")}</button>
        </Row>
        <Row
          title={t("settings.settingsView.aus_anderem_programm_uebernehmen")}
          desc={t("settings.settingsView.server_keys_und_passwoerter_aus")}
        >
          <button className="btn" onClick={() => useStore.getState().set({ migrate: "manual" })} data-action="open-migrate">
            <Icon name="download" size={14} />{t("settings.settingsView.umstiegshilfe")}</button>
        </Row>
      </section>
          </>
        )}
        {page === "design" && (
          <>
      <section className="sgroup">
        <div className="designs" role="radiogroup" aria-label={t("settings.settingsView.design")}>
          {DESIGNS.map((d) => (
            <button
              key={d.id}
              role="radio"
              aria-checked={settings.theme === d.id}
              className={`design ${settings.theme === d.id ? "on" : ""}`}
              onClick={() => save({ theme: d.id })}
              data-design={d.id}
            >
              <Preview d={d} />
              <span className="dl">
                {d.label}
                {settings.theme === d.id && <Icon name="check" size={14} />}
              </span>
              <span className="dd">{d.desc}</span>
            </button>
          ))}
        </div>
        <p className="later">{t("settings.settingsView.liquid_glass_und_windows_11")}</p>
      </section>
          </>
        )}
        {page === "shortcuts" && <ShortcutsPage />}
        {page === "windows" && <WindowsPage settings={settings} />}
        {page === "updates" && <UpdatesPage />}
        {page === "info" && <InfoPage />}
      </div>

      {recoveryEx && (
        <Modal closing={recoveryEx.closing} label={t("settings.settingsView.neuer_wiederherstellungsschluessel")}>
          <div className="modal-head">
            <h2>{t("settings.settingsView.neuer_wiederherstellungsschluessel")}</h2>
            <p>{t("settings.settingsView.bewahre_ihn_sicher_auf_die")}</p>
          </div>
          <div className="modal-body">
            <RecoveryKeyBlock recoveryKey={recoveryEx.item} onDone={() => setNewRecovery(null)} doneLabel={t("settings.settingsView.fertig")} />
          </div>
        </Modal>
      )}
    </div>
  );
}

/** Startet die App neu. Offene Verbindungen werden vorher abgefragt. */
async function restartApp() {
  const { openConnections } = await import("../update/update");
  const open = openConnections();
  if (open > 0) {
    const ok = await useStore.getState().confirm({
      title: t("general.restartTitle"),
      text: t("general.restartOpen", { n: open }),
      confirmLabel: t("general.restartNow"),
    });
    if (!ok) return;
  }
  if ("__TAURI_INTERNALS__" in window && !import.meta.env.DEV) {
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  } else location.reload();
}

function GeneralPage() {
  const settings = useStore((s) => s.settings);
  const [restart, setRestart] = useState(false);
  if (!settings) return null;
  const choose = async (v: Settings["language"]) => {
    const s = await saveSettings({ language: v });
    if (s) setRestart(syncLangPref(v));
  };
  return (
    <Group>
      <Row
        title={t("general.language")}
        htmlFor="s-lang"
        desc={restart ? <span className="ok" role="status">{t("general.languageRestart")}</span> : t("general.languageText")}
      >
        <Select
          id="s-lang"
          value={settings.language}
          onChange={(v) => void choose(v)}
          options={[
            { value: "auto" as const, label: t("general.languageAuto") },
            { value: "de" as const, label: "Deutsch" },
            { value: "en" as const, label: "English", disabled: !englishComplete },
          ]}
        />
      </Row>
      {restart && (
        <Row title={t("general.restartTitle")} desc={t("general.restartText")}>
          <button className="btn pri" onClick={() => void restartApp()} data-action="lang-reload">
            {t("general.restartNow")}
          </button>
        </Row>
      )}
      <p className="later">{t("general.current", { lang: lang() === "de" ? "Deutsch" : "English" })}</p>
    </Group>
  );
}

function WindowsPage({ settings }: { settings: Settings }) {
  return (
    <Group>
      <Row title={t("windows.motion")} desc={t("windows.motionText")} htmlFor="s-motion">
        <Select
          id="s-motion"
          value={settings.motion}
          onChange={(v) => void saveSettings({ motion: v })}
          options={[
            { value: "system" as const, label: t("windows.motionSystem") },
            { value: "on" as const, label: t("windows.motionOn") },
            { value: "off" as const, label: t("windows.motionOff") },
          ]}
        />
      </Row>
      <Row title={t("windows.confirmQuit")} desc={t("windows.confirmQuitText")}>
        <Toggle label={t("windows.confirmQuit")} checked={settings.confirm_quit} onChange={(v) => void saveSettings({ confirm_quit: v })} />
      </Row>
    </Group>
  );
}

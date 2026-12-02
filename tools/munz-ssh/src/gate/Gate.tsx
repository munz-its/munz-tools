// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useRef, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { api, errorText } from "../api";
import { Icon } from "../icons";
import { useFlash } from "../motion";
import { useStore } from "../store";
import { whenShown } from "../boot";
import logo from "../assets/logo.png";
import { t } from "../i18n";

export function RecoveryKeyBlock(props: { recoveryKey: string; onDone: () => void; doneLabel: string }) {
  const [saved, setSaved] = useState(false);
  const [stored, flash] = useFlash();
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="recovery-block">
      <div className="recovery mono" data-recovery>
        {props.recoveryKey.split("-").map((p, i) => (
          <span key={i}>{p}</span>
        ))}
      </div>
      {/* Kein Kopieren: die Windows-Zwischenablage merkt sich Inhalte im Verlauf (Befund M1) */}
      <button
        className={`btn ${stored ? "done" : ""}`}
        data-action="save-recovery"
        onClick={async () => {
          setError(null);
          const hook = (window as unknown as { __munzTestPath?: string }).__munzTestPath;
          const path = hook ?? (await saveDialog({ defaultPath: "Munz-SSH-Wiederherstellungsschluessel.txt", filters: [{ name: t("gate.gate.textdatei"), extensions: ["txt"] }] }));
          if (!path) return;
          try {
            await api.recoveryKeySave(path, props.recoveryKey);
            flash();
          } catch (e) {
            setError(errorText(e));
          }
        }}
      >
        <Icon name={stored ? "check" : "download"} size={15} />
        {stored ? t("gate.gate.gespeichert") : t("gate.gate.als_datei_speichern")}
      </button>
      {error && <div className="bad-text">{error}</div>}
      <label className="check">
        <input type="checkbox" checked={saved} onChange={(e) => setSaved(e.target.checked)} />{t("gate.gate.ich_habe_den_schluessel_sicher")}</label>
      <button className="btn pri lg" disabled={!saved} onClick={props.onDone}>
        {props.doneLabel}
      </button>
    </div>
  );
}

function GateFrame(props: { children: React.ReactNode; overlay?: boolean }) {
  return (
    <div className={`gate ${props.overlay ? "overlay" : ""}`}>
      <div className="gate-in">
        <div className="gate-brand">
          <img src={logo} alt="" width={28} height={28} />
          <span>{t("gate.gate.munz_ssh")}</span>
        </div>
        {props.children}
      </div>
    </div>
  );
}

export function SetupScreen(props: { onDone: () => void }) {
  const status = useStore((s) => s.status);
  const refreshStatus = useStore((s) => s.refreshStatus);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [recovery, setRecovery] = useState<string | null>(null);

  if (recovery) {
    return (
      <GateFrame>
        <h1>{t("gate.gate.dein_wiederherstellungsschluessel")}</h1>
        <p>{t("gate.gate.er_oeffnet_den_tresor_wenn")}</p>
        <RecoveryKeyBlock recoveryKey={recovery} onDone={props.onDone} doneLabel={t("gate.gate.weiter_zur_app")} />
      </GateFrame>
    );
  }

  const setup = async () => {
    setBusy(true);
    setError(null);
    try {
      setRecovery(await api.vaultSetup());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <GateFrame>
      <h1>{t("gate.gate.tresor_einrichten")}</h1>
      <p>{t("gate.gate.server_passwoerter_und_keys_liegen")}</p>
      <p className="muted">{t("gate.gate.windows_fragt_gleich_zweimal_nach")}</p>
      {status && !status.hello_supported ? (
        <>
          <div className="note">{t("gate.gate.windows_hello_ist_auf_diesem")}</div>
          <button className="btn lg" onClick={() => void refreshStatus()}>{t("gate.gate.erneut_pruefen")}</button>
        </>
      ) : (
        <button className="btn pri lg" disabled={busy} onClick={setup} data-action="setup">
          {busy ? <span className="spinner" /> : <Icon name="finger" size={18} />}{t("gate.gate.mit_windows_hello_einrichten")}</button>
      )}
      {error && <div className="note bad">{error}</div>}
    </GateFrame>
  );
}

const REASONS: Record<string, string> = {
  inactivity: t("gate.gate.nach_inaktivitaet_automatisch_gesperrt"),
  windows: t("gate.gate.gesperrt_weil_windows_gesperrt_wurde"),
  manual: t("gate.gate.von_dir_gesperrt"),
};

export function LockScreen(props: { autoPrompt: boolean; overlay?: boolean; onUnlocked: (viaRecovery: boolean) => void }) {
  const lockReason = useStore((s) => s.lockReason);
  const live = useStore((s) =>
    s.tabs.reduce((n, t) => n + (t.kind === "terminal" ? t.panes.filter((p) => p.state === "connected").length : t.state === "connected" ? 1 : 0), 0),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [mode, setMode] = useState<"hello" | "recovery">("hello");
  const [rk, setRk] = useState("");
  const prompted = useRef(false);

  const unlockHello = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.vaultUnlockHello();
      props.onUnlocked(false);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const unlockRecovery = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.vaultUnlockRecovery(rk);
      setRk("");
      props.onUnlocked(true);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    if (props.autoPrompt && !prompted.current) {
      prompted.current = true;
      // Windows Hello erst fragen, wenn das Fenster sichtbar ist
      void whenShown.then(() => unlockHello());
    }
  }, [props.autoPrompt]);

  return (
    <GateFrame overlay={props.overlay}>
      <h1>{t("gate.gate.tresor_gesperrt")}</h1>
      <p>
        {lockReason ? REASONS[lockReason] : t("gate.gate.entsperre_den_tresor_um_auf")}
        {live > 0 && <> {live === 1 ? t("gate.gate.eine_sitzung_laeuft") : t("gate.gate.sitzungen_laufen", {
            live: live
          })}{" "}{t("gate.gate.im_hintergrund_weiter")}</>}
      </p>
      {mode === "hello" ? (
        <>
          <button className="btn pri lg" disabled={busy} onClick={unlockHello} autoFocus data-action="unlock">
            {busy ? <span className="spinner" /> : <Icon name="finger" size={18} />}{t("gate.gate.mit_windows_hello_entsperren")}</button>
          <button className="link" onClick={() => setMode("recovery")}>{t("gate.gate.wiederherstellungsschluessel_verwenden")}</button>
        </>
      ) : (
        <form
          className="gate-form"
          onSubmit={(e) => {
            e.preventDefault();
            void unlockRecovery();
          }}
        >
          <input
            className="input mono lg"
            placeholder="XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"
            value={rk}
            onChange={(e) => setRk(e.target.value)}
            autoFocus
            spellCheck={false}
            aria-label={t("gate.gate.wiederherstellungsschluessel")}
          />
          <button className="btn pri lg" disabled={busy || rk.trim().length < 20} type="submit">
            {busy && <span className="spinner" />}{t("gate.gate.entsperren")}</button>
          <button type="button" className="link" onClick={() => setMode("hello")}>{t("gate.gate.zurueck_zu_windows_hello")}</button>
        </form>
      )}
      {error && <div className="note bad">{error}</div>}
    </GateFrame>
  );
}

// SPDX-License-Identifier: GPL-3.0-only
// Einmalige Warnung, wenn ein Server nur klassischen Schlüsseltausch kann (wie OpenSSH 10.1).
// "Gelesen" speichert die Bestätigung pro Server. Danach warnt Munz SSH nur noch,
// wenn ein Server, der schon PQC konnte, wieder klassisch verbindet.
// Die Verbindung selbst läuft unabhängig vom Dialog weiter.
import { api } from "../api";
import { useExit } from "../motion";
import { logActivity, useStore } from "../store";
import { Modal } from "./Modal";
import { t } from "../i18n";

function label(host: string, port: number) {
  return port === 22 ? host : `${host}:${port}`;
}

export function PqcWarningDialog() {
  const warnings = useStore((s) => s.pqcWarnings);
  // Host-Key-Rückfragen haben Vorrang, sonst stapeln sich zwei Dialoge
  const hostPrompt = useStore((s) => s.hostPrompts.length > 0);
  const set = useStore((s) => s.set);
  const shown = hostPrompt ? null : warnings.length > 0 ? warnings : null;
  const ex = useExit(shown);
  if (!ex) return null;
  const list = ex.item;
  const downgrade = list.some((w) => w.kind === "downgrade");
  const one = list.length === 1 ? list[0] : null;

  // Esc oder Schließen ohne "Gelesen": Die Warnung kommt bei der nächsten Verbindung wieder
  const later = () => set({ pqcWarnings: [] });

  const read = () => {
    const lib = useStore.getState().library;
    for (const w of list) {
      void api.pqcWarningAck(w.host, w.port);
      const server = lib?.servers.find((s) => s.host.toLowerCase() === w.host.toLowerCase() && s.port === w.port);
      logActivity("hostkey", server?.id ?? null, t("overlays.pqcWarning.verlauf", { v: server?.name ?? label(w.host, w.port), kex: w.kex }));
    }
    set({ pqcWarnings: [] });
  };

  const title = one
    ? t(one.kind === "downgrade" ? "overlays.pqcWarning.titel_rueckfall" : "overlays.pqcWarning.titel", { target: label(one.host, one.port) })
    : t(downgrade ? "overlays.pqcWarning.titel_rueckfall_mehrere" : "overlays.pqcWarning.titel_mehrere", { n: String(list.length) });

  return (
    <Modal onClose={later} wide closing={ex.closing} label={t("overlays.pqcWarning.label")}>
      <div className="modal-head" data-pqc-warning={downgrade ? "downgrade" : "classic"}>
        <h2 className={downgrade ? "bad" : undefined}>{title}</h2>
        <p>{t(downgrade ? "overlays.pqcWarning.text_rueckfall" : "overlays.pqcWarning.text")}</p>
      </div>
      <div className="modal-body">
        <div className="fp-label">{t("overlays.pqcWarning.verfahren")}</div>
        {list.map((w) => (
          <div key={`${w.host}:${w.port}`} className="fp mono">
            {label(w.host, w.port)}: {w.kex}
          </div>
        ))}
        <p className="muted">{t("overlays.pqcWarning.abhilfe")}</p>
        <p className="muted">{t("overlays.pqcWarning.danach")}</p>
      </div>
      <div className="modal-foot">
        <button className="btn" data-action="pqc-later" onClick={later}>{t("overlays.pqcWarning.spaeter")}</button>
        <button className="btn pri" data-action="pqc-read" autoFocus onClick={read}>{t("overlays.pqcWarning.gelesen")}</button>
      </div>
    </Modal>
  );
}

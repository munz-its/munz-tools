// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useState } from "react";
import { api } from "../api";
import { useExit } from "../motion";
import { logActivity, useStore } from "../store";
import { Modal } from "./Modal";
import { t } from "../i18n";

export function HostKeyDialog() {
  const prompts = useStore((s) => s.hostPrompts);
  const set = useStore((s) => s.set);
  const ex = useExit(prompts[0]);
  const [checked, setChecked] = useState(false);
  useEffect(() => setChecked(false), [ex?.item.request_id]);
  if (!ex) return null;
  const p = ex.item;

  const target = p.port === 22 ? p.host : `${p.host}:${p.port}`;
  const decide = (accept: boolean) => {
    void api.hostkeyDecide(p.request_id, accept);
    set({ hostPrompts: useStore.getState().hostPrompts.filter((x) => x.request_id !== p.request_id) });
    if (accept) {
      const server = useStore.getState().library?.servers.find((s) => s.host === p.host && s.port === p.port);
      logActivity("hostkey", server?.id ?? null, t("overlays.hostKeyDialog.host_key", {
        v: server?.name ?? target,
        v2: p.kind === "changed" ? t("overlays.hostKeyDialog.ersetzt") : t("overlays.hostKeyDialog.bestaetigt")
      }));
    }
  };

  if (p.kind === "changed") {
    return (
      <Modal onClose={() => decide(false)} wide closing={ex.closing} label={t("overlays.hostKeyDialog.host_schluessel_geaendert")}>
        <div className="modal-head">
          <h2 className="bad">{t("overlays.hostKeyDialog.host_schluessel_von_hat_sich", {
              target: target
            })}</h2>
          <p>{t("overlays.hostKeyDialog.der_server_meldet_sich_mit")}</p>
        </div>
        <div className="modal-body">
          <div className="fp-label">{t("overlays.hostKeyDialog.gespeichert")}</div>
          <div className="fp mono">{p.old_fingerprint}</div>
          <div className="fp-label">{t("overlays.hostKeyDialog.neu", {
              algorithm: p.algorithm
            })}</div>
          <div className="fp mono">{p.fingerprint}</div>
          <label className="check">
            <input type="checkbox" checked={checked} onChange={(e) => setChecked(e.target.checked)} />{t("overlays.hostKeyDialog.ich_habe_den_neuen_fingerprint")}</label>
        </div>
        <div className="modal-foot">
          <button className="btn danger" disabled={!checked} onClick={() => decide(true)}>{t("overlays.hostKeyDialog.neuen_schluessel_speichern")}</button>
          <button className="btn pri" autoFocus onClick={() => decide(false)}>{t("overlays.hostKeyDialog.abbrechen")}</button>
        </div>
      </Modal>
    );
  }

  return (
    <Modal onClose={() => decide(false)} wide closing={ex.closing} label={t("overlays.hostKeyDialog.neuer_server")}>
      <div className="modal-head">
        <h2>{t("overlays.hostKeyDialog.erste_verbindung_zu", {
            target: target
          })}</h2>
        <p>{t("overlays.hostKeyDialog.pruefe_den_fingerprint_bevor_du")}</p>
      </div>
      <div className="modal-body">
        <div className="fp-label">{t("overlays.hostKeyDialog.fingerprint", {
            algorithm: p.algorithm
          })}</div>
        <div className="fp mono">{p.fingerprint}</div>
        <div className="fp-label">{t("overlays.hostKeyDialog.auf_dem_server_pruefen")}{" "}<span className="mono selectable">{t("overlays.hostKeyDialog.ssh_keygen_lf_etc_ssh")}</span>
        </div>
      </div>
      <div className="modal-foot">
        <button className="btn" onClick={() => decide(false)}>{t("overlays.hostKeyDialog.abbrechen")}</button>
        <button className="btn pri" autoFocus onClick={() => decide(true)}>{t("overlays.hostKeyDialog.vertrauen_und_verbinden")}</button>
      </div>
    </Modal>
  );
}

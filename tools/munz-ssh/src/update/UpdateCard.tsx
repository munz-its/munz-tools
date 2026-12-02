// SPDX-License-Identifier: GPL-3.0-only
import { Icon } from "../icons";
import { dismissUpdate, installUpdate, useUpdate } from "./update";
import { t } from "../i18n";

/** Hinweis unten rechts, sobald eine neue Version bereitsteht. */
export function UpdateCard() {
  const phase = useUpdate((s) => s.phase);
  if (phase.kind === "idle") return null;
  return (
    <div className="toast upd" role="status" data-update={phase.kind}>
      <Icon name={phase.kind === "error" ? "alert" : "download"} size={16} />
      <div className="upd-body">
        {phase.kind === "ready" && (
          <>
            <strong>{t("update.updateCard.version_ist_da", {
                version: phase.version
              })}</strong>
            {phase.notes && <span className="upd-notes">{phase.notes}</span>}
            <div className="upd-actions">
              <button className="btn pri" onClick={() => void installUpdate()} data-action="update-install">{t("update.updateCard.jetzt_aktualisieren")}</button>
              <button className="btn" onClick={dismissUpdate}>{t("update.updateCard.spaeter")}</button>
            </div>
          </>
        )}
        {phase.kind === "loading" && (
          <>
            <strong>{t("update.updateCard.update_wird_geladen", {
                percent: phase.percent
              })}</strong>
            <span className="upd-bar" aria-hidden="true">
              <span style={{ width: `${phase.percent}%` }} />
            </span>
            <span className="upd-notes">{t("update.updateCard.munz_ssh_startet_danach_neu")}</span>
          </>
        )}
        {phase.kind === "error" && (
          <>
            <strong>{t("update.updateCard.das_update_hat_nicht_geklappt")}</strong>
            <span className="upd-notes">{t("update.updateCard.pruefe_die_internetverbindung_und_versuc")}</span>
            <div className="upd-actions">
              <button className="btn pri" onClick={() => void installUpdate()}>{t("update.updateCard.erneut_versuchen")}</button>
              <button className="btn" onClick={dismissUpdate}>{t("update.updateCard.spaeter")}</button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}

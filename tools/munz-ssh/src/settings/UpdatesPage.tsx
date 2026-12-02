// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useState } from "react";
import { api } from "../api";
import { locale, t } from "../i18n";
import { useStore } from "../store";
import { checkForUpdate, installUpdate, updatesAvailable, useUpdate } from "../update/update";
import { saveSettings } from "./settingsSave";
import { Group, Row, Toggle } from "./parts";

export function UpdatesPage() {
  const settings = useStore((s) => s.settings);
  const checking = useUpdate((s) => s.checking);
  const phase = useUpdate((s) => s.phase);
  const last = useUpdate((s) => s.last);
  const [version, setVersion] = useState("");
  useEffect(() => {
    void api.appInfo().then((i) => setVersion(i.version));
  }, []);
  if (!settings) return null;
  const can = updatesAvailable();
  const time = last ? new Date(last.at).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" }) : "";

  const status =
    phase.kind === "loading"
      ? t("updates.loading", { version: phase.version, percent: phase.percent })
      : phase.kind === "ready"
        ? t("updates.found", { version: phase.version })
        : phase.kind === "error"
          ? t("updates.failed", { version: phase.version })
          : last?.kind === "current"
            ? t("updates.current", { time })
            : last?.kind === "offline"
              ? t("updates.offline", { time })
              : t("updates.notChecked");

  return (
    <>
      <Group>
        <Row title={t("updates.installed")} desc={version || "…"} />
        <Row title={t("updates.auto")} desc={t("updates.autoText")}>
          <Toggle label={t("updates.auto")} checked={settings.update_check} onChange={(v) => void saveSettings({ update_check: v })} />
        </Row>
        <Row
          title={t("updates.status")}
          desc={
            <span className={phase.kind === "error" || last?.kind === "offline" ? "warn" : last?.kind === "current" ? "ok" : ""} role="status" data-update-status>
              {can ? status : t("updates.devBuild")}
            </span>
          }
        >
          {phase.kind === "ready" || phase.kind === "error" ? (
            <button className="btn pri" onClick={() => void installUpdate()}>
              {t("updates.installNow")}
            </button>
          ) : (
            <button
              className="btn"
              onClick={() => void checkForUpdate().catch(() => {})}
              disabled={!can || checking || phase.kind === "loading"}
              data-action="update-check"
            >
              {checking ? t("updates.checking") : t("updates.checkNow")}
            </button>
          )}
        </Row>
        {phase.kind === "loading" && (
          <div className="progress" role="progressbar" aria-valuenow={phase.percent} aria-valuemin={0} aria-valuemax={100}>
            <span style={{ width: `${phase.percent}%` }} />
          </div>
        )}
      </Group>
      <p className="later">{t("updates.privacy")}</p>
    </>
  );
}

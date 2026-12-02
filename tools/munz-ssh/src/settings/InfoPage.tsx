// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useMemo, useState } from "react";
import { api, type AppInfo } from "../api";
import { locale, t } from "../i18n";
import { Icon } from "../icons";
import { Modal } from "../overlays/Modal";
import { useExit } from "../motion";
import { useStore } from "../store";
import { Group, Row } from "./parts";

const SOURCE = "https://github.com/munz-its/munz-tools";
const LICENSE = "https://www.gnu.org/licenses/gpl-3.0.html";

interface ThirdParty {
  packages: { n: string; v: string; l: string; s: "npm" | "cargo"; u: string; t: string[] }[];
  texts: Record<string, string>;
}

async function openUrl(url: string) {
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } catch (e) {
    useStore.getState().fail(e);
  }
}

export function InfoPage() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [showLicenses, setShowLicenses] = useState(false);
  useEffect(() => {
    void api.appInfo().then(setInfo);
  }, []);
  const startup = window.__munzStartup;

  return (
    <>
      <Group>
        <Row title={t("info.version")} desc={info ? info.version : "…"} />
        <Row
          title={t("info.startup")}
          desc={startup ? t("info.startupValue", { ms: Math.ceil(startup).toLocaleString(locale()) }) : t("info.startupUnknown")}
        />
        <Row title={t("info.dataDir")} desc={<span className="mono selectable">{info?.data_dir ?? "…"}</span>} />
      </Group>

      <Group title={t("info.licenseTitle")}>
        <Row title={t("info.license")} desc={t("info.licenseText")}>
          <button className="btn" onClick={() => void openUrl(LICENSE)}>
            <Icon name="link" size={14} />
            {t("info.licenseOpen")}
          </button>
        </Row>
        <Row title={t("info.source")} desc={<span className="mono selectable">{SOURCE}</span>}>
          <button className="btn" onClick={() => void openUrl(SOURCE)}>
            <Icon name="link" size={14} />
            {t("info.sourceOpen")}
          </button>
        </Row>
        <Row title={t("info.thirdParty")} desc={t("info.thirdPartyText")}>
          <button className="btn" onClick={() => setShowLicenses(true)} data-action="third-party">
            <Icon name="list" size={14} />
            {t("info.thirdPartyOpen")}
          </button>
        </Row>
        <p className="later">{t("info.trademark")}</p>
      </Group>

      <Group title={t("info.helpTitle")}>
        <Row title={t("info.contact")} desc={<span className="selectable">support@munz-its.de</span>}>
          <button className="btn" onClick={() => void openUrl("mailto:support@munz-its.de")}>
            <Icon name="arrow" size={14} />
            {t("info.contactWrite")}
          </button>
        </Row>
        <Row title={t("info.logs")} desc={t("info.logsText")}>
          <button className="btn" onClick={() => void api.logsOpen().catch(useStore.getState().fail)} data-action="logs-open">
            <Icon name="folder" size={14} />
            {t("info.logsOpen")}
          </button>
        </Row>
      </Group>

      <ThirdPartyModal open={showLicenses} onClose={() => setShowLicenses(false)} />
    </>
  );
}

function ThirdPartyModal(props: { open: boolean; onClose: () => void }) {
  const ex = useExit(props.open);
  const [data, setData] = useState<ThirdParty | null>(null);
  const [q, setQ] = useState("");
  const [sel, setSel] = useState<number | null>(null);
  useEffect(() => {
    if (props.open && !data) void import("./third-party.json").then((m) => setData(m.default as ThirdParty));
  }, [props.open, data]);
  const list = useMemo(() => {
    const all = data?.packages ?? [];
    const s = q.trim().toLowerCase();
    return all.map((p, i) => ({ p, i })).filter(({ p }) => !s || p.n.toLowerCase().includes(s) || p.l.toLowerCase().includes(s));
  }, [data, q]);
  if (!ex) return null;
  const pick = sel !== null ? data?.packages[sel] : null;
  return (
    <Modal closing={ex.closing} label={t("info.thirdParty")} onClose={props.onClose} wide>
      <div className="modal-head">
        <h2>{t("info.thirdParty")}</h2>
        <p>{data ? t("info.thirdPartyCount", { n: data.packages.length }) : "…"}</p>
      </div>
      <div className="modal-body tp">
        <input
          className="input"
          placeholder={t("info.thirdPartySearch")}
          aria-label={t("info.thirdPartySearch")}
          value={q}
          onChange={(e) => setQ(e.target.value)}
        />
        <div className="tp-split">
          <ul className="tp-list" aria-label={t("info.thirdParty")}>
            {list.map(({ p, i }) => (
              <li key={i}>
                <button aria-pressed={sel === i} className={sel === i ? "on" : ""} onClick={() => setSel(i)}>
                  <span>{p.n}</span>
                  <span className="muted small">
                    {p.v} · {p.l}
                  </span>
                </button>
              </li>
            ))}
          </ul>
          <div className="tp-text">
            {pick ? (
              <>
                <p className="small">
                  <b>{pick.n}</b> {pick.v} ({pick.s === "npm" ? "npm" : "Rust"}) · {pick.l}
                  {pick.u && (
                    <>
                      <br />
                      <span className="mono selectable">{pick.u.replace(/^git\+/, "")}</span>
                    </>
                  )}
                </p>
                {pick.t.length ? (
                  pick.t.map((id) => (
                    <pre key={id} className="mono selectable">
                      {data?.texts[id]}
                    </pre>
                  ))
                ) : (
                  <p className="muted small">{t("info.noText", { license: pick.l })}</p>
                )}
              </>
            ) : (
              <p className="muted small">{t("info.pickPackage")}</p>
            )}
          </div>
        </div>
      </div>
      <div className="modal-foot">
        <button className="btn" onClick={props.onClose}>
          {t("info.close")}
        </button>
      </div>
    </Modal>
  );
}

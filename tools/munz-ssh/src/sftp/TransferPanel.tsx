// SPDX-License-Identifier: GPL-3.0-only
import { api, type JobView } from "../api";
import { Icon } from "../icons";
import { useStore } from "../store";
import { formatDuration, formatSize, updateSftp, useSftp } from "./state";
import { t } from "../i18n";

const STATE: Record<JobView["state"], string> = {
  queued: t("sftp.transferPanel.wartet"),
  running: t("sftp.transferPanel.laeuft"),
  verifying: t("sftp.transferPanel.prueft"),
  done: t("sftp.transferPanel.fertig"),
  failed: t("sftp.transferPanel.fehler"),
  canceled: t("sftp.transferPanel.abgebrochen"),
};

export function TransferPanel(props: { tabId: string }) {
  const { tabId } = props;
  const p = useSftp((s) => s.tabs[tabId]?.progress);
  const open = useSftp((s) => s.tabs[tabId]?.transferOpen ?? true);
  const fail = useStore((s) => s.fail);
  if (!p || p.jobs.length === 0) return null;

  const active = p.running + p.queued;
  const pct = p.total_bytes ? Math.min(100, (p.done_bytes / p.total_bytes) * 100) : active ? 0 : 100;
  const remaining = p.speed > 0 ? (p.total_bytes - p.done_bytes) / p.speed : Infinity;
  const cancel = (ids: string[]) => void api.transferCancel(tabId, ids).catch(fail);

  const summary =
    active > 0
      ? t("sftp.transferPanel.active_waiting", { running: p.running, queued: p.queued })
      : [t("sftp.transferPanel.n_done", { n: p.done }), p.failed ? t("sftp.transferPanel.mit_fehler", {
      failed: p.failed
    }) : "", p.canceled ? t("sftp.transferPanel.n_canceled", { n: p.canceled }) : ""]
          .filter(Boolean)
          .join(", ");

  return (
    <div className={`xfer ${open ? "open" : ""} ${active ? "live" : ""}`}>
      <div className="xfer-head">
        <button className="xfer-toggle" onClick={() => updateSftp(tabId, { transferOpen: !open })} aria-expanded={open}>
          <Icon name={open ? "down" : "up"} size={14} />
          <strong>{t("sftp.transferPanel.uebertragungen")}</strong>
          <span className="muted">{summary}</span>
        </button>
        <div className="bar" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
          <i style={{ width: `${pct}%` }} />
        </div>
        <span className="xfer-stats mono">{t("sftp.transferPanel.von", {
            formatSize: formatSize(p.done_bytes),
            formatSize2: formatSize(p.total_bytes)
          })}{active > 0 && p.speed > 0 && (
            <>
              <span>{formatSize(p.speed)}/s</span>
              <span>{t("sftp.transferPanel.noch", {
                  formatDuration: formatDuration(remaining)
                })}</span>
            </>
          )}
          {active > 0 && p.paused && <span className="xfer-paused">{t("sftp.transferPanel.pausiert_tresor")}</span>}
          {active > 0 && p.connections > 0 && <span>{p.connections === 1 ? t("sftp.transferPanel.t_1_verbindung") : t("sftp.transferPanel.verbindungen", {
            connections: p.connections
          })}</span>}
        </span>
        {active > 0 ? (
          <button className="btn sm" onClick={() => cancel(["*"])}>{t("sftp.transferPanel.alle_abbrechen")}</button>
        ) : (
          <button className="btn sm ghost" onClick={() => void api.transferClear(tabId).catch(fail)}>{t("sftp.transferPanel.liste_leeren")}</button>
        )}
      </div>
      {open && (
        <div className="xfer-list">
          {p.jobs.map((j) => {
            const jp = j.size ? (j.bytes / j.size) * 100 : j.state === "done" ? 100 : 0;
            const live = j.state === "running" || j.state === "verifying" || j.state === "queued";
            return (
              <div className={`xrow ${j.state}`} key={j.id} title={t("sftp.transferPanel.src_to_dst", { src: j.src, dst: j.dst })}>
                <Icon name={j.dir === "up" ? "upload" : "download"} size={14} />
                <span className="x-name">{j.name}</span>
                <div className="bar">
                  <i style={{ width: `${jp}%` }} />
                </div>
                <span className="x-size mono">
                  {j.state === "done" ? formatSize(j.size) : `${formatSize(j.bytes)} / ${formatSize(j.size)}`}
                </span>
                <span className="x-state">
                  {STATE[j.state]}
                  {j.chunks > 1 ? t("sftp.transferPanel.teile", {
                    chunks: j.chunks
                  }) : ""}
                  {j.retries > 0 ? (j.retries === 1 ? t("sftp.transferPanel.eine_wiederholung") : t("sftp.transferPanel.wiederholungen", {
                    n: j.retries
                  })) : ""}
                </span>
                <span className="x-note" title={j.error ?? j.note ?? ""}>
                  {j.error ?? j.note ?? (j.state === "done" && j.seconds > 0 ? formatDuration(j.seconds) : "")}
                </span>
                {live ? (
                  <button className="ib sm" title={t("sftp.transferPanel.abbrechen")} aria-label={t("sftp.transferPanel.abbrechen")} onClick={() => cancel([j.id])}>
                    <Icon name="x" size={13} />
                  </button>
                ) : (
                  <span className="ib-gap" />
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

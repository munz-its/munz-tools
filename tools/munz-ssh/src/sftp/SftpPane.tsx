// SPDX-License-Identifier: GPL-3.0-only
import { Icon } from "../icons";
import { useStore } from "../store";
import { connectSftp } from "./actions";
import { BusyOverlay, ChmodDialog, ConflictDialog, EditConflictDialog, FolderDialog } from "./Dialogs";
import { FilePanel } from "./FilePanel";
import { TransferPanel } from "./TransferPanel";
import { useSftp } from "./state";
import { t } from "../i18n";

const WAIT: Record<string, string> = {
  connecting: t("sftp.sftpPane.verbinde"),
  hostkey: t("sftp.sftpPane.warte_auf_deine_bestaetigung_des"),
  authenticating: t("sftp.sftpPane.melde_an"),
};

export default function SftpPane(props: { tabId: string; visible: boolean }) {
  const { tabId, visible } = props;
  const tab = useSftp((s) => s.tabs[tabId]);
  const server = useStore((s) => s.library?.servers.find((x) => x.id === tab?.serverId));
  if (!tab) return null;
  return (
    <div className={`pane sftp-view ${visible ? "visible" : ""}`} data-tab={tabId}>
      <div className="sftp-cols">
        <FilePanel tabId={tabId} side="local" title={t("sftp.sftpPane.dieser_pc")} />
        <div className="sftp-remote">
          <FilePanel tabId={tabId} side="remote" title={server?.name ?? t("sftp.sftpPane.server")} />
          {WAIT[tab.status] && (
            <div className="sftp-overlay">
              <span className="spinner" />
              {WAIT[tab.status]}
            </div>
          )}
          {(tab.status === "error" || tab.status === "closed") && (
            <div className="sftp-overlay bad">
              <span>{tab.message ?? t("sftp.sftpPane.verbindung_getrennt")}</span>
              <button className="btn sm pri" onClick={() => void connectSftp(tabId)}>
                <Icon name="refresh" size={14} />{t("sftp.sftpPane.neu_verbinden")}</button>
            </div>
          )}
        </div>
      </div>
      <TransferPanel tabId={tabId} />
    </div>
  );
}

/** Dialoge für alle SFTP-Tabs, nur einmal gerendert. */
export function SftpDialogs() {
  return (
    <>
      <FolderDialog />
      <ConflictDialog />
      <ChmodDialog />
      <EditConflictDialog />
      <BusyOverlay />
    </>
  );
}

// SPDX-License-Identifier: GPL-3.0-only
import { useState } from "react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { api, type SshKey } from "../api";
import { InlineName } from "../hosts/common";
import { Icon } from "../icons";
import { useFlash } from "../motion";
import { useMenu } from "../overlays/Menu";
import { useStore } from "../store";
import { formatDate } from "../util";
import { t } from "../i18n";

export function KeysView() {
  const library = useStore((s) => s.library);
  const set = useStore((s) => s.set);
  const [, , openAt, menuNode] = useMenu();
  const [renaming, setRenaming] = useState<string | null>(null);
  const keys = library?.keys ?? [];
  const refresh = useStore((s) => s.refreshLibrary);
  const { fail, confirm } = useStore.getState();

  const usage = (k: SshKey) => library?.servers.filter((s) => s.key_id === k.id).length ?? 0;

  const remove = async (k: SshKey) => {
    const n = usage(k);
    const ok = await confirm({
      title: t("views.keysView.key_loeschen", {
        name: k.name
      }),
      text: n
        ? t("views.keysView.diesen_key_und_koennen_sich", {
        v: n === 1 ? t("views.keysView.ein_server_nutzt") : t("views.keysView.server_nutzen", {
          n: n
        })
      })
        : t("views.keysView.der_private_key_wird_aus"),
      confirmLabel: t("views.keysView.loeschen"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.keyDelete(k.id);
      await refresh();
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="page">
      <div className="page-head">
        <h1>{t("views.keysView.ssh_keys")}</h1>
        <span className="sp" />
        <button className="btn pri" onClick={() => set({ keyImportOpen: true })} data-action="import-key">
          <Icon name="plus" size={15} />{t("views.keysView.key_importieren")}</button>
      </div>
      {keys.length === 0 ? (
        <div className="empty left">
          <h3>{t("views.keysView.noch_keine_keys")}</h3>
          <p>{t("views.keysView.importiere_einen_openssh_key_z")}</p>
        </div>
      ) : (
        <div className="plist">
          {keys.map((k) => {
            const n = usage(k);
            return (
              <div className="prow" key={k.id}>
                <div className="grow">
                  {renaming === k.id ? (
                    <InlineName
                      initial={k.name}
                      placeholder={t("views.keysView.name")}
                      onSubmit={async (name) => {
                        try {
                          await api.keyRename(k.id, name);
                          await refresh();
                        } catch (e) {
                          fail(e);
                        }
                        setRenaming(null);
                      }}
                      onCancel={() => setRenaming(null)}
                    />
                  ) : (
                    <div className="title">{k.name}</div>
                  )}
                  <div className="sub mono selectable">{k.fingerprint}</div>
                </div>
                <div className="facts">
                  <span>{k.algorithm}</span>
                  {k.has_passphrase && <span>{t("views.keysView.passphrase")}</span>}
                  <span className="muted">{n === 0 ? t("views.keysView.nicht_genutzt") : n === 1 ? t("views.keysView.t_1_server") : t("views.keysView.server", {
                    n: n
                  })}</span>
                  <span className="muted">{formatDate(k.created_at)}</span>
                </div>
                <CopyPub value={k.public_key} />
                <button
                  className="ib"
                  title={t("views.keysView.mehr")} aria-label={t("views.keysView.mehr")}
                  onClick={(e) =>
                    openAt(e.currentTarget, [
                      { label: t("views.keysView.umbenennen"), icon: "pencil", onClick: () => setRenaming(k.id) },
                      "-",
                      { label: t("views.keysView.loeschen"), icon: "trash", danger: true, onClick: () => void remove(k) },
                    ])
                  }
                >
                  <Icon name="more" size={16} />
                </button>
              </div>
            );
          })}
        </div>
      )}
      <p className="foot-note">{t("views.keysView.den_public_key_traegst_du")}</p>
      {menuNode}
    </div>
  );
}

function CopyPub(props: { value: string }) {
  const [done, flash] = useFlash();
  return (
    <button
      className={`btn sm ${done ? "done" : ""}`}
      onClick={async () => {
        await writeText(props.value);
        flash();
      }}
    >
      <Icon name={done ? "check" : "copy"} size={14} />
      {done ? t("views.keysView.kopiert") : t("views.keysView.public_key")}
    </button>
  );
}

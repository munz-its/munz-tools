// SPDX-License-Identifier: GPL-3.0-only
import { api, type KnownHost } from "../api";
import { Icon } from "../icons";
import { useStore } from "../store";
import { formatDate } from "../util";
import { t } from "../i18n";

export function KnownHostsView() {
  const library = useStore((s) => s.library);
  const refresh = useStore((s) => s.refreshLibrary);
  const { fail, confirm } = useStore.getState();
  const hosts = [...(library?.known_hosts ?? [])].sort((a, b) => a.host.localeCompare(b.host, "de", { numeric: true }));
  const nameOf = (k: KnownHost) => library?.servers.find((s) => s.host === k.host && s.port === k.port)?.name;

  const remove = async (k: KnownHost) => {
    const ok = await confirm({
      title: t("views.knownHostsView.forget_q", { host: k.host }),
      text: t("views.knownHostsView.beim_naechsten_verbinden_fragt_die"),
      confirmLabel: t("views.knownHostsView.vergessen"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.knownHostDelete(k.host, k.port);
      await refresh();
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="page">
      <div className="page-head">
        <h1>{t("views.knownHostsView.bekannte_hosts")}</h1>
      </div>
      <p className="lead">{t("views.knownHostsView.fingerprints_der_server_denen_du")}</p>
      {hosts.length === 0 ? (
        <div className="empty left">
          <h3>{t("views.knownHostsView.noch_keine_bekannten_hosts")}</h3>
          <p>{t("views.knownHostsView.beim_ersten_verbinden_landet_der")}</p>
        </div>
      ) : (
        <div className="plist">
          {hosts.map((k) => {
            const name = nameOf(k);
            return (
              <div className="prow" key={`${k.host}:${k.port}`}>
                <div className="grow">
                  <div className="title">
                    <span className="mono">
                      {k.host}
                      {k.port !== 22 ? `:${k.port}` : ""}
                    </span>
                    {name && <span className="muted"> {name}</span>}
                  </div>
                  <div className="sub mono selectable">{k.fingerprint}</div>
                </div>
                <div className="facts">
                  <span>{k.algorithm}</span>
                  <span className="muted">{formatDate(k.added_at)}</span>
                </div>
                <button className="ib" title={t("views.knownHostsView.vergessen")} aria-label={t("views.knownHostsView.vergessen")} onClick={() => void remove(k)}>
                  <Icon name="trash" size={15} />
                </button>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

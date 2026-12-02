// SPDX-License-Identifier: GPL-3.0-only
import { api, type Snippet } from "../api";
import { Icon } from "../icons";
import { useMenu } from "../overlays/Menu";
import { useStore } from "../store";
import { relativeTime, shortTime } from "../util";
import { isFinished, isOk, useRuns } from "./runs";
import { parseVars, scopeText } from "./vars";
import { t } from "../i18n";
import { hint } from "../shortcuts";

export function SnippetsView() {
  const library = useStore((s) => s.library);
  const set = useStore((s) => s.set);
  const runs = useRuns((s) => s.runs);
  const [, , openAt, menuNode] = useMenu();
  const snippets = [...(library?.snippets ?? [])].sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true }));
  const { fail, confirm, refreshLibrary } = useStore.getState();

  const remove = async (sn: Snippet) => {
    const ok = await confirm({
      title: t("snippets.snippetsView.snippet_loeschen", {
        name: sn.name
      }),
      text: t("snippets.snippetsView.das_snippet_und_die_gemerkten"),
      confirmLabel: t("snippets.snippetsView.loeschen"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.snippetDelete(sn.id);
      await refreshLibrary();
    } catch (e) {
      fail(e);
    }
  };

  const duplicate = async (sn: Snippet) => {
    try {
      await api.snippetSave({ id: null, name: t("snippets.snippetsView.kopie", {
        name: sn.name
      }), command: sn.command, description: sn.description, scope: sn.scope });
      await refreshLibrary();
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="page">
      <div className="page-head">
        <h1>{t("snippets.snippetsView.snippets")}</h1>
        <span className="sp" />
        <button className="btn pri" onClick={() => set({ snippetEditor: { id: null } })} data-action="new-snippet">
          <Icon name="plus" size={15} />{t("snippets.snippetsView.neues_snippet")}</button>
      </div>
      <p className="lead">{t("snippets.snippetsView.gespeicherte_befehle_mit_platzhaltern_wi")}{" "}<span className="mono">{"{{app}}"}</span>{t("snippets.snippetsView.im_terminal_startest_du_sie", { key: hint("palette.terminal") })}</p>

      {runs.length > 0 && (
        <section className="sgroup">
          <h2>{t("snippets.snippetsView.ausfuehrungen")}</h2>
          <div className="plist">
            {runs.slice(0, 5).map((r) => {
              const done = r.items.every((i) => isFinished(i.state));
              const ok = r.items.filter(isOk).length;
              const bad = r.items.filter((i) => isFinished(i.state) && !isOk(i)).length;
              return (
                <button key={r.id} className="prow run-row" onClick={() => useRuns.getState().set({ open: r.id })}>
                  <span className={`dot ${!done ? "wait" : bad ? "bad" : "ok"}`} />
                  <span className="grow">
                    <span className="title">{r.snippetName}</span>
                    <span className="sub">{r.items.map((i) => i.name).join(", ")}</span>
                  </span>
                  <span className="facts">
                    <span>{done ? (bad ? t("snippets.snippetsView.ok_mit_fehler", {
                      ok: ok,
                      bad: bad
                    }) : `${ok} ok`) : t("snippets.snippetsView.laeuft")}</span>
                    <span className="muted">{shortTime(Math.floor(r.started / 1000))}</span>
                  </span>
                </button>
              );
            })}
          </div>
        </section>
      )}

      {snippets.length === 0 ? (
        <div className="empty left">
          <h3>{t("snippets.snippetsView.noch_keine_snippets")}</h3>
          <p>{t("snippets.snippetsView.zum_beispiel")}{" "}<span className="mono">{t("snippets.snippetsView.pm2_restart")}{" "}{"{{app}}"}</span>{" "}{t("snippets.snippetsView.oder")}{" "}
            <span className="mono">{t("snippets.snippetsView.docker_compose_f")}{" "}{"{{pfad}}"}{" "}{t("snippets.snippetsView.up_d")}</span>{t("snippets.snippetsView.platzhalter_fragt_die_app_vor")}</p>
        </div>
      ) : (
        <section className={runs.length ? "sgroup" : ""}>
          {runs.length > 0 && <h2>{t("snippets.snippetsView.alle_snippets")}</h2>}
          <div className="plist">
            {snippets.map((sn) => {
              const vars = parseVars(sn.command);
              return (
                <div className="prow" key={sn.id} data-snippet={sn.id}>
                  <div className="grow" onDoubleClick={() => set({ snippetEditor: { id: sn.id } })}>
                    <div className="title">{sn.name}</div>
                    <div className="sub mono">{sn.command.split("\n")[0]}</div>
                  </div>
                  <div className="facts">
                    <span>{scopeText(sn, library?.groups ?? [], library?.servers ?? [])}</span>
                    {vars.length > 0 && <span className="muted">{vars.length === 1 ? t("snippets.snippetsView.t_1_platzhalter") : t("snippets.snippetsView.platzhalter", {
                      length: vars.length
                    })}</span>}
                    <span className="muted">{sn.last_used ? relativeTime(sn.last_used) : t("snippets.snippetsView.noch_nie")}</span>
                  </div>
                  <button className="btn sm sec" onClick={() => set({ snippetRun: { snippetId: sn.id, serverIds: null } })} data-action="run-snippet">
                    <Icon name="play" size={13} />{t("snippets.snippetsView.ausfuehren")}</button>
                  <button
                    className="ib"
                    title={t("snippets.snippetsView.mehr")} aria-label={t("snippets.snippetsView.mehr")}
                    onClick={(e) =>
                      openAt(e.currentTarget, [
                        { label: t("snippets.snippetsView.bearbeiten"), icon: "pencil", onClick: () => set({ snippetEditor: { id: sn.id } }) },
                        { label: t("snippets.snippetsView.duplizieren"), icon: "copy", onClick: () => void duplicate(sn) },
                        "-",
                        { label: t("snippets.snippetsView.loeschen"), icon: "trash", danger: true, onClick: () => void remove(sn) },
                      ])
                    }
                  >
                    <Icon name="more" size={16} />
                  </button>
                </div>
              );
            })}
          </div>
        </section>
      )}
      {menuNode}
    </div>
  );
}

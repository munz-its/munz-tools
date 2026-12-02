// SPDX-License-Identifier: GPL-3.0-only
import { useState } from "react";
import { api, type SnippetScope } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { Drawer } from "../overlays/Modal";
import { useStore } from "../store";
import { BUILTINS, parseVars } from "./vars";
import { t } from "../i18n";

export function SnippetEditor() {
  const ed = useStore((s) => s.snippetEditor);
  const ex = useExit(ed);
  if (!ex) return null;
  return <EditorBody id={ex.item.id} closing={ex.closing} />;
}

function EditorBody(props: { id: string | null; closing: boolean }) {
  const library = useStore((s) => s.library);
  const set = useStore((s) => s.set);
  const existing = props.id ? library?.snippets.find((s) => s.id === props.id) : undefined;
  const [name, setName] = useState(existing?.name ?? "");
  const [command, setCommand] = useState(existing?.command ?? "");
  const [desc, setDesc] = useState(existing?.description ?? "");
  const [scope, setScope] = useState<SnippetScope>(existing?.scope ?? { all: true, group_ids: [], server_ids: [] });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const vars = parseVars(command);
  const close = () => set({ snippetEditor: null });

  const toggle = (k: "group_ids" | "server_ids", id: string) =>
    setScope((s) => ({ ...s, [k]: s[k].includes(id) ? s[k].filter((x) => x !== id) : [...s[k], id] }));

  const save = async () => {
    if (!command.trim()) {
      setError(t("snippets.snippetEditor.trag_einen_befehl_ein"));
      return;
    }
    if (!scope.all && !scope.group_ids.length && !scope.server_ids.length) {
      setError(t("snippets.snippetEditor.waehle_mindestens_eine_gruppe_oder"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.snippetSave({ id: existing?.id ?? null, name, command, description: desc, scope });
      await useStore.getState().refreshLibrary();
      close();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!existing) return;
    const st = useStore.getState();
    const ok = await st.confirm({
      title: t("snippets.snippetEditor.snippet_loeschen", {
        name: existing.name
      }),
      text: t("snippets.snippetEditor.das_snippet_und_die_gemerkten"),
      confirmLabel: t("snippets.snippetEditor.loeschen"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.snippetDelete(existing.id);
      await st.refreshLibrary();
      close();
    } catch (e) {
      st.fail(e);
    }
  };

  return (
    <Drawer
      title={existing ? existing.name : t("snippets.snippetEditor.neues_snippet")}
      closing={props.closing}
      onClose={close}
      onSubmit={() => void save()}
      foot={
        <>
          {existing && (
            <button type="button" className="btn ghost danger-text" onClick={() => void remove()}>
              <Icon name="trash" size={15} />{t("snippets.snippetEditor.loeschen")}</button>
          )}
          <span className="sp" />
          <button type="button" className="btn" onClick={close}>{t("snippets.snippetEditor.abbrechen")}</button>
          <button type="submit" className="btn pri" disabled={busy} data-action="save-snippet">
            {busy && <span className="spinner" />}{t("snippets.snippetEditor.speichern")}</button>
        </>
      }
    >
      <div className="field">
        <label htmlFor="sn-cmd">{t("snippets.snippetEditor.befehl")}</label>
        <textarea
          id="sn-cmd"
          className="textarea mono"
          rows={6}
          autoFocus={!existing}
          spellCheck={false}
          placeholder={t("snippets.snippetEditor.pm2_restart_pm2_logs_lines")}
          value={command}
          onChange={(e) => setCommand(e.target.value)}
          onKeyDown={(e) => {
            // Strg+Enter speichert, Enter macht eine neue Zeile
            if (e.key === "Enter" && e.ctrlKey) {
              e.preventDefault();
              void save();
            }
          }}
        />
        <div className="hint">{t("snippets.snippetEditor.platzhalter")}{" "}<span className="mono">{"{{name}}"}</span>{" "}{t("snippets.snippetEditor.oder_mit_standardwert")}{" "}<span className="mono">{"{{name:wert}}"}</span>{t("snippets.snippetEditor.automatisch_gefuellt", {
            map: BUILTINS.map((b, i) => (
                <span key={b.name} title={b.desc}>
                  <span className="mono">{`{{${b.name}}}`}</span>
                  {i < BUILTINS.length - 1 ? ", " : ""}
                </span>
              ))
          })}</div>
      </div>

      {vars.length > 0 && (
        <div className="vars-found">
          {vars.map((v) => (
            <span key={v.name} className="var-chip">
              <span className="mono">{v.name}</span>
              {v.def && <span className="muted">{t("snippets.snippetEditor.standard", {
                  def: v.def
                })}</span>}
            </span>
          ))}
        </div>
      )}

      <div className="field">
        <label htmlFor="sn-name">{t("snippets.snippetEditor.name")}</label>
        <input
          id="sn-name"
          className="input"
          placeholder={command.split("\n")[0].slice(0, 40) || t("snippets.snippetEditor.z_b_api_neu_starten")}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
      </div>

      <div className="field">
        <label htmlFor="sn-desc">{t("snippets.snippetEditor.beschreibung_optional")}</label>
        <input id="sn-desc" className="input" value={desc} onChange={(e) => setDesc(e.target.value)} />
      </div>

      <div className="field">
        <label>{t("snippets.snippetEditor.gilt_fuer")}</label>
        <div className="seg" role="radiogroup">
          <button type="button" role="radio" aria-checked={scope.all} className={scope.all ? "on" : ""} onClick={() => setScope((s) => ({ ...s, all: true }))}>{t("snippets.snippetEditor.alle_server")}</button>
          <button type="button" role="radio" aria-checked={!scope.all} className={!scope.all ? "on" : ""} onClick={() => setScope((s) => ({ ...s, all: false }))}>{t("snippets.snippetEditor.auswahl")}</button>
        </div>
      </div>

      {!scope.all && (
        <>
          {(library?.groups.length ?? 0) > 0 && (
            <div className="field">
              <label>{t("snippets.snippetEditor.gruppen")}</label>
              <div className="chips">
                {library!.groups.map((g) => (
                  <button
                    type="button"
                    key={g.id}
                    className={`chip ${scope.group_ids.includes(g.id) ? "on" : ""}`}
                    aria-pressed={scope.group_ids.includes(g.id)}
                    onClick={() => toggle("group_ids", g.id)}
                  >
                    <Icon name="folder" size={13} />
                    {g.name}
                  </button>
                ))}
              </div>
            </div>
          )}
          <div className="field">
            <label>{t("snippets.snippetEditor.einzelne_server")}</label>
            <div className="chips">
              {(library?.servers ?? []).map((s) => (
                <button
                  type="button"
                  key={s.id}
                  className={`chip ${scope.server_ids.includes(s.id) ? "on" : ""}`}
                  aria-pressed={scope.server_ids.includes(s.id)}
                  onClick={() => toggle("server_ids", s.id)}
                >
                  {s.name}
                </button>
              ))}
            </div>
          </div>
        </>
      )}

      {error && <div className="note bad">{error}</div>}
    </Drawer>
  );
}

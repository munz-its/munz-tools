// SPDX-License-Identifier: GPL-3.0-only
// Tastenkürzel: aufnehmen, abschalten, zurücksetzen. Konflikte werden vor dem Speichern geprüft.
import { useState } from "react";
import { t } from "../i18n";
import { Icon } from "../icons";
import {
  SHORTCUTS,
  comboOf,
  conflictFor,
  conflictText,
  displayCombo,
  eventCombo,
  shortcutLabel,
  type Scope,
} from "../shortcuts";
import { useStore } from "../store";
import { saveSettings } from "./settingsSave";
import { Group } from "./parts";

const SCOPES: Scope[] = ["app", "terminal", "hosts", "sftp"];

export function ShortcutsPage() {
  const settings = useStore((s) => s.settings);
  const [capturing, setCapturing] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ id: string; text: string; ok?: boolean } | null>(null);
  if (!settings) return null;
  const own = settings.shortcuts ?? {};

  const store = (id: string, combo: string | undefined) => {
    const next = { ...own };
    const def = SHORTCUTS.find((s) => s.id === id)?.def ?? "";
    if (combo === undefined || combo === def) delete next[id];
    else next[id] = combo;
    void saveSettings({ shortcuts: next });
  };

  const onCapture = (id: string, e: React.KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey) {
      setCapturing(null);
      return;
    }
    const combo = eventCombo(e);
    if (!combo) return; // nur Umschalter gedrückt, weiter warten
    const c = conflictFor(id, combo);
    if (c) {
      setMsg({ id, text: t("shortcuts.notSaved", { combo: displayCombo(combo), why: conflictText(c) }) });
      return;
    }
    setCapturing(null);
    setMsg({ id, text: t("shortcuts.saved", { combo: displayCombo(combo) }), ok: true });
    store(id, combo);
  };

  const resetAll = async () => {
    const ok = await useStore.getState().confirm({
      title: t("shortcuts.resetAllTitle"),
      text: t("shortcuts.resetAllText"),
      confirmLabel: t("shortcuts.resetAll"),
    });
    if (!ok) return;
    await saveSettings({ shortcuts: {} });
    setMsg({ id: "", text: t("shortcuts.allReset"), ok: true });
  };

  return (
    <>
      <p className="lead">{t("shortcuts.lead")}</p>
      {SCOPES.map((scope) => (
        <Group key={scope} title={t(`shortcuts.scope.${scope}`)}>
          {scope === "terminal" && <p className="later">{t("shortcuts.terminalNote")}</p>}
          <div className="keys">
            {SHORTCUTS.filter((s) => s.scope === scope).map((s) => {
              const combo = comboOf(s.id);
              const changed = s.id in own;
              const label = shortcutLabel(s.id);
              return (
                <div className="krow" key={s.id} data-shortcut={s.id}>
                  <span className="kl">
                    {label}
                    {msg?.id === s.id && <span className={msg.ok ? "ok" : "warn"} role="status">{msg.text}</span>}
                  </span>
                  <span className="kc">
                    {capturing === s.id ? (
                      <button
                        className="kbd-capture"
                        data-capture
                        autoFocus
                        onKeyDown={(e) => onCapture(s.id, e)}
                        onBlur={() => setCapturing(null)}
                        aria-label={t("shortcuts.captureFor", { name: label })}
                      >
                        {t("shortcuts.pressKeys")}
                      </button>
                    ) : (
                      <button
                        className={`kbd-btn ${combo ? "" : "off"}`}
                        onClick={() => {
                          setMsg(null);
                          setCapturing(s.id);
                        }}
                        aria-label={t("shortcuts.change", { name: label, combo: displayCombo(combo) })}
                        title={t("shortcuts.changeHint")}
                      >
                        <kbd>{displayCombo(combo)}</kbd>
                      </button>
                    )}
                    <button
                      className="ib sm"
                      disabled={!combo}
                      onClick={() => store(s.id, "")}
                      aria-label={t("shortcuts.disable", { name: label })}
                      title={t("shortcuts.disableShort")}
                    >
                      <Icon name="x" size={14} />
                    </button>
                    <button
                      className="ib sm"
                      disabled={!changed}
                      onClick={() => {
                        const def = s.def ?? "";
                        const c = def ? conflictFor(s.id, def) : null;
                        if (c && c.kind === "duplicate") {
                          setMsg({ id: s.id, text: t("shortcuts.notReset", { why: conflictText(c) }) });
                          return;
                        }
                        store(s.id, undefined);
                      }}
                      aria-label={t("shortcuts.reset", { name: label })}
                      title={t("shortcuts.resetShort")}
                    >
                      <Icon name="refresh" size={14} />
                    </button>
                  </span>
                </div>
              );
            })}
          </div>
        </Group>
      ))}
      <Group>
        <div className="srow">
          <div className="text">
            <span className="t">{t("shortcuts.fixedTitle")}</span>
            <div className="d">{t("shortcuts.fixedText")}</div>
          </div>
          <div className="control">
            <button className="btn" onClick={() => void resetAll()} disabled={Object.keys(own).length === 0} data-action="shortcuts-reset-all">
              {t("shortcuts.resetAll")}
            </button>
          </div>
        </div>
        {msg?.id === "" && <p className="ok" role="status">{msg.text}</p>}
      </Group>
    </>
  );
}

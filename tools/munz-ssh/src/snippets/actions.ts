// SPDX-License-Identifier: GPL-3.0-only
// Snippets ausführen: ein Bereich im Terminal oder mehrere Server im Hintergrund.
import { api, type Snippet } from "../api";
import { allPanes, findPane, serverById, useStore } from "../store";
import { loadTerminals } from "../tabs";
import { appliesTo, asTyped, parseVars, resolve } from "./vars";
import { t } from "../i18n";

/** Werte merken, damit sie beim nächsten Mal vorbelegt sind. */
export function remember(sn: Snippet, serverIds: string[], values: Record<string, string>) {
  const st = useStore.getState();
  if (st.library) {
    const v = { ...sn.values };
    if (Object.keys(values).length) for (const id of [...serverIds, "*"]) v[id] = { ...values };
    st.set({
      library: {
        ...st.library,
        snippets: st.library.snippets.map((x) => (x.id === sn.id ? { ...x, values: v, last_used: Math.floor(Date.now() / 1000) } : x)),
      },
    });
  }
  void api.snippetRemember(sn.id, serverIds, values).catch(() => {});
}

/** Verbundene Terminals, für deren Server das Snippet gilt. */
export function snippetPanes(sn: Snippet) {
  return allPanes().filter(({ pane }) => {
    const s = serverById(pane.serverId);
    return pane.state === "connected" && !!s && appliesTo(sn, s);
  });
}

/** Fertigen Befehl in einen Terminal-Bereich tippen und ausführen. */
export async function typeIntoPane(sn: Snippet, paneId: string, values: Record<string, string>, focus = true) {
  const hit = findPane(paneId);
  const server = hit ? serverById(hit.pane.serverId) : undefined;
  if (!hit || !server) return;
  const m = await loadTerminals();
  const sess = m.getSession(paneId);
  if (!sess?.send(asTyped(resolve(sn.command, values, server)))) {
    useStore.getState().toast(t("snippets.actions.das_terminal_ist_nicht_verbunden"), "error");
    return;
  }
  remember(sn, [server.id], values);
  if (focus) sess.focus();
}

/** Aus dem Terminal: ohne Platzhalter sofort, sonst erst das Formular. */
export function runInPane(sn: Snippet, paneId: string) {
  const hit = findPane(paneId);
  if (!hit) return;
  // Ohne Platzhalter und ohne weitere passende Terminals sofort, sonst Formular mit Zielauswahl
  if (parseVars(sn.command).length === 0 && snippetPanes(sn).length <= 1) void typeIntoPane(sn, paneId, {});
  else useStore.getState().set({ snippetRun: { snippetId: sn.id, serverIds: [hit.pane.serverId], paneId } });
}

// SPDX-License-Identifier: GPL-3.0-only
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "./api";

declare global {
  interface Window {
    __munzFirstUi?: number;
    __munzStartup?: number;
  }
}

let resolveShown: () => void = () => {};
/** Erfüllt, sobald das Fenster sichtbar ist (z. B. vor Windows Hello). */
export const whenShown = new Promise<void>((r) => (resolveShown = r));

let done = false;

/** Fenster nach dem ersten fertigen Bild zeigen. Vorher bleibt es unsichtbar, damit nichts aufblitzt. */
export function showWindow() {
  if (done) return;
  done = true;
  window.__munzFirstUi = performance.now();
  // Ein Bild warten, damit WebView2 den Inhalt schon gezeichnet hat
  setTimeout(() => {
    getCurrentWindow()
      .show()
      .then(() => getCurrentWindow().setFocus())
      .catch(() => {})
      .finally(() => {
        resolveShown();
        void api
          .startupMs()
          .then((ms) => (window.__munzStartup = ms))
          .catch(() => {});
      });
  }, 16);
}

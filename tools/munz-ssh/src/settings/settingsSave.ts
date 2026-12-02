// SPDX-License-Identifier: GPL-3.0-only
import { api, type Settings } from "../api";
import { lazyHooks, useStore } from "../store";
import { applyDesign } from "../theme";
import { applyMotion } from "../motion";

/** Einstellungen speichern und sofort anwenden. */
export async function saveSettings(patch: Partial<Settings>): Promise<Settings | null> {
  const st = useStore.getState();
  const cur = st.settings;
  if (!cur) return null;
  // Design sofort umschalten, nicht erst nach dem Speichern
  if (patch.theme && patch.theme !== cur.theme) {
    applyDesign(patch.theme);
    st.set({ settings: { ...cur, theme: patch.theme } });
    lazyHooks.applyTerminalDesign?.(patch.theme);
  }
  try {
    const s = await api.settingsSave({ ...cur, ...patch });
    useStore.getState().set({ settings: s });
    applyMotion(s.motion);
    lazyHooks.applyTerminalSettings?.(s);
    return s;
  } catch (e) {
    st.fail(e);
    return null;
  }
}

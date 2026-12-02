// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useRef, useState } from "react";

/** Dauer der Ausblende-Animationen in ms (muss zu --d-out in styles.css passen). */
export const OUT_MS = 140;

/** Bewegung aus? Einstellung "on"/"off" schlägt die Windows-Vorgabe. */
export const reduced = () => {
  const m = document.documentElement.dataset.motion;
  if (m === "off") return true;
  if (m === "on") return false;
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
};

/** Einstellung anwenden (Einstellungen → Windows). */
export function applyMotion(m: string | undefined) {
  document.documentElement.dataset.motion = m === "on" || m === "off" ? m : "system";
}

/**
 * Hält einen Wert nach dem Schließen kurz fest, damit er ausblenden kann.
 * Gibt null zurück, sobald nichts mehr zu zeigen ist.
 */
export function useExit<T>(value: T | null | undefined | false, ms = OUT_MS): { item: T; closing: boolean } | null {
  const [kept, setKept] = useState<{ item: T; closing: boolean } | null>(value ? { item: value, closing: false } : null);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => {
    window.clearTimeout(timer.current);
    if (value) {
      setKept({ item: value, closing: false });
    } else if (kept && !kept.closing) {
      if (reduced()) {
        setKept(null);
        return;
      }
      setKept({ item: kept.item, closing: true });
      timer.current = window.setTimeout(() => setKept(null), ms);
    }
    return () => window.clearTimeout(timer.current);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);
  return kept;
}

/** Kurzzeitiger Zustand, z. B. "Kopiert" an einem Knopf. */
export function useFlash(ms = 1400): [boolean, () => void] {
  const [on, setOn] = useState(false);
  const t = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(t.current), []);
  return [
    on,
    () => {
      setOn(true);
      window.clearTimeout(t.current);
      t.current = window.setTimeout(() => setOn(false), ms);
    },
  ];
}

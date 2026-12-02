// SPDX-License-Identifier: GPL-3.0-only
// Sprache: alle Texte kommen aus de.json und en.json. t(key, { name }) ersetzt {name}.
//
// Die Sprache wird beim Start synchron festgelegt (aus dem Zwischenspeicher, sonst Systemsprache),
// damit auch Texte auf Modulebene stimmen. Ein Wechsel gilt nach einem Neustart der App.
import de from "./de.json";
import en from "./en.json";

export type Lang = "de" | "en";
export type LangPref = "auto" | Lang;

const DICTS: Record<Lang, Record<string, string>> = { de, en };
const CACHE = "munz.lang";

/** Englisch wird nur angeboten, wenn jeder deutsche Schlüssel übersetzt ist. */
export const englishComplete: boolean = Object.keys(de).every(
  (k) => typeof (en as Record<string, string>)[k] === "string" && (en as Record<string, string>)[k].trim() !== "",
);

function systemLang(): Lang {
  const list = (typeof navigator !== "undefined" && (navigator.languages?.length ? navigator.languages : [navigator.language])) || [];
  const first = (list[0] ?? "de").toLowerCase();
  if (first.startsWith("de")) return "de";
  return englishComplete ? "en" : "de";
}

export function resolveLang(pref: LangPref): Lang {
  if (pref === "en") return englishComplete ? "en" : "de";
  if (pref === "de") return "de";
  return systemLang();
}

function readPref(): LangPref {
  try {
    const v = localStorage.getItem(CACHE);
    if (v === "de" || v === "en" || v === "auto") return v;
  } catch {
    // Zwischenspeicher nicht verfügbar: Systemsprache
  }
  return "auto";
}

let current: Lang = resolveLang(readPref());
if (typeof document !== "undefined") document.documentElement.lang = current;

/** Aktuelle Sprache der Oberfläche */
export const lang = (): Lang => current;

/** Locale für Zahlen und Datumsangaben */
export const locale = (): string => (current === "de" ? "de-DE" : "en-GB");

/**
 * Übersetzt einen Schlüssel. Fehlt er in der Sprache, gilt Deutsch, sonst der Schlüssel selbst.
 * Platzhalter {name} werden durch vars.name ersetzt.
 */
export function t(key: string, vars?: Record<string, unknown>): string {
  const raw = DICTS[current][key] ?? DICTS.de[key] ?? key;
  if (!vars) return raw;
  return raw.replace(/\{(\w+)\}/g, (m, name: string) => (name in vars ? String(vars[name]) : m));
}

/**
 * Gleicht den Zwischenspeicher mit der gespeicherten Einstellung ab. Gibt true zurück, wenn
 * sich dadurch die Sprache ändert (dann lädt der Aufrufer die Oberfläche neu).
 */
export function syncLangPref(pref: LangPref): boolean {
  try {
    localStorage.setItem(CACHE, pref);
  } catch {
    return false;
  }
  return resolveLang(pref) !== current;
}

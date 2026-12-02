// SPDX-License-Identifier: GPL-3.0-only
// Tastenkürzel: jedes Kürzel hat einen Standard und ist unter Einstellungen → Tastenkürzel änderbar,
// abschaltbar und zurücksetzbar. Gespeichert in settings.json (Feld `shortcuts`, leer = aus).
//
// Terminal und Shell: Im Terminal gehen Tasten, die die Shell braucht, immer an die Shell
// (z. B. Strg+K, Strg+R, Strg+W, F-Tasten, Alt+Buchstabe). Die App reagiert dort nur auf
// Kombinationen mit Strg+Umschalt oder Alt+Umschalt, auf Strg+Tab, Strg+Ziffer und Alt+Pfeiltaste.
// Deshalb gibt es für die Kommandopalette zwei Kürzel: Strg+K außerhalb und Strg+Umschalt+K im Terminal.
import { t } from "../i18n";
import { useStore } from "../store";

/** Wo ein Kürzel wirkt. "app" überall, die anderen nur im jeweiligen Bereich. */
export type Scope = "app" | "terminal" | "hosts" | "sftp";

export interface ShortcutDef {
  id: string;
  scope: Scope;
  /** Standard, z. B. "Ctrl+Shift+K". null = ohne Standard */
  def: string | null;
}

export const SHORTCUTS: ShortcutDef[] = [
  // Überall
  { id: "palette", scope: "app", def: "Ctrl+K" },
  { id: "palette.terminal", scope: "app", def: "Ctrl+Shift+K" },
  { id: "newConnection", scope: "app", def: "Ctrl+Shift+T" },
  { id: "closeTab", scope: "app", def: "Ctrl+Shift+W" },
  { id: "nextTab", scope: "app", def: "Ctrl+Tab" },
  { id: "prevTab", scope: "app", def: "Ctrl+Shift+Tab" },
  ...[1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => ({ id: `tab${n}`, scope: "app" as Scope, def: `Ctrl+${n}` })),
  { id: "lock", scope: "app", def: "Ctrl+Shift+L" },
  // Terminal
  { id: "termSearch", scope: "terminal", def: "Ctrl+Shift+F" },
  { id: "splitRight", scope: "terminal", def: "Alt+Shift+Plus" },
  { id: "splitDown", scope: "terminal", def: "Alt+Shift+Minus" },
  { id: "paneLeft", scope: "terminal", def: "Alt+ArrowLeft" },
  { id: "paneRight", scope: "terminal", def: "Alt+ArrowRight" },
  { id: "paneUp", scope: "terminal", def: "Alt+ArrowUp" },
  { id: "paneDown", scope: "terminal", def: "Alt+ArrowDown" },
  { id: "termCopy", scope: "terminal", def: "Ctrl+Shift+C" },
  { id: "termPaste", scope: "terminal", def: "Ctrl+Shift+V" },
  { id: "termPaste2", scope: "terminal", def: "Shift+Insert" },
  // Serverliste
  { id: "hostsSearch", scope: "hosts", def: "Ctrl+F" },
  { id: "hostsConnect", scope: "hosts", def: "Enter" },
  { id: "hostsFiles", scope: "hosts", def: "Shift+Enter" },
  { id: "hostsEdit", scope: "hosts", def: "F2" },
  { id: "hostsDelete", scope: "hosts", def: "Delete" },
  // Dateien (SFTP)
  { id: "sftpOpen", scope: "sftp", def: "Enter" },
  { id: "sftpUp", scope: "sftp", def: "Backspace" },
  { id: "sftpTransfer", scope: "sftp", def: "F5" },
  { id: "sftpEdit", scope: "sftp", def: "F4" },
  { id: "sftpNewFile", scope: "sftp", def: "Shift+F4" },
  { id: "sftpRename", scope: "sftp", def: "F2" },
  { id: "sftpMkdir", scope: "sftp", def: "F7" },
  { id: "sftpDelete", scope: "sftp", def: "Delete" },
  { id: "sftpSelectAll", scope: "sftp", def: "Ctrl+A" },
  { id: "sftpCopy", scope: "sftp", def: "Ctrl+C" },
  { id: "sftpPaste", scope: "sftp", def: "Ctrl+V" },
  { id: "sftpRefresh", scope: "sftp", def: "Ctrl+R" },
];

const BY_ID = new Map(SHORTCUTS.map((s) => [s.id, s]));

/** Name eines Kürzels in der Oberfläche */
export const shortcutLabel = (id: string) => t(`shortcuts.action.${id}`);

/** Aktuelle Belegung: Einstellung, sonst Standard. "" = abgeschaltet */
export function comboOf(id: string): string {
  const own = useStore.getState().settings?.shortcuts?.[id];
  if (own !== undefined) return own;
  return BY_ID.get(id)?.def ?? "";
}

// ------------------------------------------------------------------ Tasten lesen

const NAMED: Record<string, string> = {
  " ": "Space",
  Escape: "Escape",
  Enter: "Enter",
  Tab: "Tab",
  Backspace: "Backspace",
  Delete: "Delete",
  Insert: "Insert",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  ArrowUp: "ArrowUp",
  ArrowDown: "ArrowDown",
  ArrowLeft: "ArrowLeft",
  ArrowRight: "ArrowRight",
};

/** Taste ohne Umschalter, unabhängig vom Tastaturlayout bei Ziffern und Plus/Minus. */
export function keyName(e: KeyboardEvent | React.KeyboardEvent): string | null {
  const k = e.key;
  if (["Control", "Shift", "Alt", "Meta", "AltGraph", "CapsLock", "OS"].includes(k)) return null;
  if (/^F([1-9]|1[0-2])$/.test(k)) return k;
  if (NAMED[k]) return NAMED[k];
  if (/^Digit[0-9]$/.test(e.code)) return e.code.slice(5);
  if (/^Numpad[0-9]$/.test(e.code)) return e.code.slice(6);
  if (e.code === "NumpadAdd" || k === "+" || k === "*" || e.code === "BracketRight" || e.code === "Equal") return "Plus";
  if (e.code === "NumpadSubtract" || k === "-" || k === "_" || e.code === "Slash" || e.code === "Minus") return "Minus";
  if (/^Key[A-Z]$/.test(e.code) && /^[a-zA-Z]$/.test(k)) return k.toUpperCase();
  if (/^Key[A-Z]$/.test(e.code)) return e.code.slice(3); // Strg+Alt erzeugt Sonderzeichen
  if (k.length === 1) return k.toUpperCase();
  return null;
}

/** Kombination eines Tastendrucks in fester Reihenfolge, z. B. "Ctrl+Shift+K". */
export function eventCombo(e: KeyboardEvent | React.KeyboardEvent): string | null {
  const key = keyName(e);
  if (!key) return null;
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Meta");
  parts.push(key);
  return parts.join("+");
}

/** Passt der Tastendruck auf das Kürzel? */
export function matches(e: KeyboardEvent | React.KeyboardEvent, id: string): boolean {
  const c = comboOf(id);
  return !!c && c === eventCombo(e);
}

/** Erstes passende Kürzel eines Bereichs (Reihenfolge wie in SHORTCUTS). */
export function matchIn(e: KeyboardEvent | React.KeyboardEvent, ...scopes: Scope[]): string | null {
  const c = eventCombo(e);
  if (!c) return null;
  for (const s of SHORTCUTS) if (scopes.includes(s.scope) && comboOf(s.id) === c) return s.id;
  return null;
}

/**
 * Gehört die Kombination im Terminal der Shell? Dann reagiert die App dort nicht darauf.
 * Frei für die App sind nur Strg+Umschalt, Alt+Umschalt, Strg+Tab, Strg+Ziffer und Alt+Pfeiltaste.
 */
export function shellOwns(combo: string): boolean {
  const p = combo.split("+");
  const key = p[p.length - 1];
  const ctrl = p.includes("Ctrl");
  const alt = p.includes("Alt");
  const shift = p.includes("Shift");
  if (ctrl && shift) return false;
  if (alt && shift) return false;
  if (ctrl && !alt && key === "Tab") return false;
  if (ctrl && !alt && /^[0-9]$/.test(key)) return false;
  if (alt && !ctrl && key.startsWith("Arrow")) return false;
  if (combo === "Shift+Insert") return false; // Einfügen wie in Windows-Terminals
  return true;
}

// ------------------------------------------------------------------ Anzeige

/** Kombination für die Anzeige, z. B. "Strg+Umschalt+K" */
export function displayCombo(combo: string): string {
  if (!combo) return t("shortcuts.off");
  return combo
    .split("+")
    .map((p) => t(`shortcuts.key.${p}`) !== `shortcuts.key.${p}` ? t(`shortcuts.key.${p}`) : p)
    .join("+");
}

/** Anzeige eines Kürzels nach Id, für Tooltips: "Schließen (Strg+Umschalt+W)" */
export function hint(id: string): string {
  const c = comboOf(id);
  return c ? displayCombo(c) : "";
}

// ------------------------------------------------------------------ Konflikte

/** Bekannte Kürzel von Windows, die eine App nicht zuverlässig bekommt. */
const WINDOWS = new Set([
  "Alt+F4", "Alt+Tab", "Alt+Shift+Tab", "Alt+Escape", "Alt+Space", "Ctrl+Escape", "Ctrl+Shift+Escape", "Ctrl+Alt+Delete",
  "Ctrl+Alt+Tab", "Alt+Enter",
]);
/** Strg+Alt plus diese Tasten ergibt auf deutschen Tastaturen ein AltGr-Zeichen. */
const ALTGR = new Set(["Q", "E", "M", "2", "3", "7", "8", "9", "0", "ß", "Plus", "<"]);

/** Bereiche, die sich überschneiden: "app" gilt überall. */
const overlaps = (a: Scope, b: Scope) => a === b || a === "app" || b === "app";

export interface Conflict {
  kind: "duplicate" | "windows" | "altgr" | "shell" | "modifier";
  other?: string;
}

/** Prüft eine geplante Belegung. Gibt den ersten Konflikt oder null zurück. */
export function conflictFor(id: string, combo: string): Conflict | null {
  if (!combo) return null;
  const def = BY_ID.get(id);
  if (!def) return null;
  const parts = combo.split("+");
  const key = parts[parts.length - 1];
  if (parts.length === 1 && (def.scope === "app" || def.scope === "terminal") && !/^F([1-9]|1[0-2])$/.test(key))
    return { kind: "modifier" };
  if (WINDOWS.has(combo) || parts.includes("Meta")) return { kind: "windows" };
  if (parts.includes("Ctrl") && parts.includes("Alt") && ALTGR.has(key)) return { kind: "altgr" };
  for (const s of SHORTCUTS) {
    if (s.id === id || !overlaps(s.scope, def.scope)) continue;
    if (comboOf(s.id) === combo) return { kind: "duplicate", other: s.id };
  }
  if ((def.scope === "app" || def.scope === "terminal") && shellOwns(combo) && id !== "palette") return { kind: "shell" };
  return null;
}

export function conflictText(c: Conflict): string {
  if (c.kind === "duplicate") return t("shortcuts.conflict.duplicate", { other: shortcutLabel(c.other ?? "") });
  return t(`shortcuts.conflict.${c.kind}`);
}

/** Beschriftung mit Kürzel in Klammern, falls belegt: "Schließen (Strg+Umschalt+W)" */
export function withHint(label: string, id: string): string {
  const h = hint(id);
  return h ? `${label} (${h})` : label;
}

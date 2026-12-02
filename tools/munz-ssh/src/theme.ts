// SPDX-License-Identifier: GPL-3.0-only
import type { ITheme } from "@xterm/xterm";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { t } from "./i18n";

/** Gleiche Liste wie `DESIGNS` in `src-tauri/src/effects.rs`. Gilt für alle Munz-Tools. */
export type DesignId = "basalt" | "werkbank" | "leitstand" | "konsole" | "glass" | "win11" | "hell";

export interface Design {
  id: DesignId;
  label: string;
  /** Kurzbeschreibung für die Auswahl in den Einstellungen. */
  desc: string;
  /** Fensterhintergrund, damit beim Start und beim Umschalten nichts aufblitzt. */
  bg: string;
  /** Runde Formen wie Basalt oder eckige Tabellen wie Werkbank. Steuert gemeinsame Stile. */
  family: "round" | "square";
  /** Fenstereffekt unter Windows 11 */
  effect?: "mica" | "acrylic";
  light?: boolean;
  term: ITheme;
  /** Treffer der Terminal-Suche: alle und der aktuelle */
  search: { match: string; active: string };
}

/** Dunkle Terminal-Farben auf Basis der Munz-Tools-Grautöne. */
function darkTerm(bg: string, cursor: string): ITheme {
  return {
    background: bg,
    foreground: "#C8CCD3",
    cursor,
    cursorAccent: bg,
    selectionBackground: cursor + "38",
    selectionInactiveBackground: cursor + "1e",
    black: "#1E2024",
    red: "#F07178",
    green: "#4ADE80",
    yellow: "#E5B454",
    blue: "#82AAFF",
    magenta: "#C3A6F0",
    cyan: "#7DD3D8",
    white: "#C8CCD3",
    brightBlack: "#6B707A",
    brightRed: "#F78C91",
    brightGreen: "#7AE8A1",
    brightYellow: "#EEC77A",
    brightBlue: "#A3C1FF",
    brightMagenta: "#D3BDF5",
    brightCyan: "#9EE0E3",
    brightWhite: "#ECEDEF",
  };
}

export const DESIGNS: Design[] = [
  {
    id: "basalt",
    label: t("theme.basalt"),
    desc: t("theme.standard_aller_munz_tools_schmale"),
    bg: "#17181B",
    family: "round",
    search: { match: "#E5B45440", active: "#E5B454" },
    term: darkTerm("#101114", "#ECEDEF"),
  },
  {
    id: "werkbank",
    label: t("theme.werkbank"),
    desc: t("theme.seitenleiste_mit_gruppen_tabelle_bernste"),
    bg: "#1b1a18",
    family: "square",
    search: { match: "#e3a63e40", active: "#e3a63e" },
    term: {
      background: "#151412",
      foreground: "#ddd6c8",
      cursor: "#e3a63e",
      cursorAccent: "#151412",
      selectionBackground: "#e3a63e38",
      selectionInactiveBackground: "#e3a63e1e",
      black: "#22201d",
      red: "#e36a5c",
      green: "#8cc37b",
      yellow: "#e3a63e",
      blue: "#7fa9c9",
      magenta: "#c48fb0",
      cyan: "#7fbfb4",
      white: "#cfc8ba",
      brightBlack: "#746d62",
      brightRed: "#ef8a7e",
      brightGreen: "#a8d69a",
      brightYellow: "#efbf68",
      brightBlue: "#9cc0db",
      brightMagenta: "#d6a9c5",
      brightCyan: "#9dd2c9",
      brightWhite: "#f4efe6",
    },
  },
  {
    id: "leitstand",
    label: t("theme.leitstand"),
    desc: t("theme.befehlsleiste_oben_liste_mit_detailansic"),
    bg: "#121614",
    family: "square",
    search: { match: "#d27d4c40", active: "#d27d4c" },
    term: {
      background: "#0f1311",
      foreground: "#d6e0db",
      cursor: "#d27d4c",
      cursorAccent: "#0f1311",
      selectionBackground: "#d27d4c38",
      selectionInactiveBackground: "#d27d4c1e",
      black: "#1c2220",
      red: "#e06a5f",
      green: "#6fc3a0",
      yellow: "#d6b56a",
      blue: "#8fb3c9",
      magenta: "#c597c0",
      cyan: "#74c2c0",
      white: "#c4cfca",
      brightBlack: "#617069",
      brightRed: "#ec8a80",
      brightGreen: "#90d4b7",
      brightYellow: "#e5c98a",
      brightBlue: "#abc8da",
      brightMagenta: "#d6b2d2",
      brightCyan: "#96d4d2",
      brightWhite: "#eef4f1",
    },
  },
  {
    id: "konsole",
    label: t("theme.konsole"),
    desc: t("theme.grosse_suchleiste_server_als_karten"),
    bg: "#17181B",
    family: "round",
    search: { match: "#6B9BF240", active: "#6B9BF2" },
    term: darkTerm("#121316", "#6B9BF2"),
  },
  {
    id: "glass",
    label: t("theme.liquid_glass"),
    desc: t("theme.schwebende_glasflaechen_unter_windows_11"),
    bg: "#17181B",
    family: "round",
    effect: "acrylic",
    search: { match: "#ECEDEF40", active: "#ECEDEF" },
    term: darkTerm("#121316", "#ECEDEF"),
  },
  {
    id: "win11",
    label: t("theme.windows_11_nativ"),
    desc: t("theme.tabs_oben_navigation_wie_windows"),
    bg: "#202020",
    family: "square",
    effect: "mica",
    search: { match: "#60CDFF40", active: "#60CDFF" },
    term: { ...darkTerm("#1C1C1C", "#60CDFF"), foreground: "#CCCCCC" },
  },
  {
    id: "hell",
    label: t("theme.hell"),
    desc: t("theme.helle_farben_der_website_navigation"),
    bg: "#FCFCFD",
    family: "round",
    light: true,
    search: { match: "#B4530940", active: "#B45309" },
    term: {
      background: "#FCFCFD",
      foreground: "#2A2D33",
      cursor: "#16181C",
      cursorAccent: "#FCFCFD",
      selectionBackground: "#16181C24",
      selectionInactiveBackground: "#16181C14",
      black: "#16181C",
      red: "#C2272D",
      green: "#15803D",
      yellow: "#A16207",
      blue: "#1D4ED8",
      magenta: "#9333EA",
      cyan: "#0E7490",
      white: "#A0A4AC",
      brightBlack: "#575C66",
      brightRed: "#DC2626",
      brightGreen: "#16A34A",
      brightYellow: "#B45309",
      brightBlue: "#2563EB",
      brightMagenta: "#A855F7",
      brightCyan: "#0891B2",
      brightWhite: "#575C66",
    },
  },
];

/** Bilder für die Auswahl in den Einstellungen */
export const PREVIEWS = import.meta.glob("./assets/designs/*.png", { eager: true, query: "?url", import: "default" }) as Record<string, string>;
export function previewOf(id: DesignId): string | undefined {
  return PREVIEWS[`./assets/designs/${id}.png`];
}

export function designOf(id: string | undefined | null): Design {
  return DESIGNS.find((d) => d.id === id) ?? DESIGNS[0];
}

let effectCall = 0;

/** Design auf Dokument und Fenster anwenden. */
export function applyDesign(id: string | undefined | null) {
  const d = designOf(id);
  const root = document.documentElement;
  if (root.dataset.theme !== d.id) root.dataset.theme = d.id;
  root.dataset.family = d.family;
  root.style.colorScheme = d.light ? "light" : "dark";
  // Titelleiste von Windows passend hell oder dunkel
  getCurrentWindow().setTheme(d.light ? "light" : "dark").catch(() => {});
  // Bis die Antwort da ist, deckend zeichnen. Nur unter Windows 11 kommt bei Effekten true zurück.
  root.classList.remove("fx");
  root.style.background = d.bg;
  const call = ++effectCall;
  invoke<boolean>("window_effect", { kind: d.effect ?? "none", bg: d.bg })
    .then((on) => {
      if (call !== effectCall || !on) return;
      root.classList.add("fx");
      root.style.background = "transparent";
    })
    .catch(() => {});
  return d;
}

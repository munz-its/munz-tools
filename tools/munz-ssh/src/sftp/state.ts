// SPDX-License-Identifier: GPL-3.0-only
import { create } from "zustand";
import type { Conflict, LocalEntry, RemoteEntry, TransferProgress } from "../api";
import { locale } from "../i18n";

export type Side = "local" | "remote";
export type SortKey = "name" | "size" | "mtime" | "mode";
export type Entry = (LocalEntry | RemoteEntry) & { mode?: number | null; owner?: string | null; link_dir?: boolean };

export interface Panel {
  path: string;
  parent: string | null;
  entries: Entry[];
  loading: boolean;
  error: string | null;
  selected: string[];
  cursor: string | null;
  anchor: string | null;
  sort: { key: SortKey; asc: boolean };
}

export interface SftpTab {
  tabId: string;
  serverId: string;
  status: "connecting" | "hostkey" | "authenticating" | "connected" | "error" | "closed";
  message: string | null;
  home: string;
  local: Panel;
  remote: Panel;
  active: Side;
  progress: TransferProgress | null;
  transferOpen: boolean;
  dropTarget: Side | null;
}

export interface ClipboardItems {
  tabId: string;
  side: Side;
  items: { path: string; isDir: boolean }[];
}

export interface FolderRequest {
  name: string;
  remaining: number;
  resolve: (r: { recursive: boolean; forAll: boolean } | null) => void;
}

export interface ConflictRequest {
  conflict: Conflict;
  index: number;
  total: number;
  direction: "up" | "down";
  resolve: (r: { action: "overwrite" | "skip" | "rename"; forAll: boolean } | null) => void;
}

export interface ChmodRequest {
  names: string[];
  mode: number;
  resolve: (mode: number | null) => void;
}

export interface EditConflict {
  tabId: string;
  remote: string;
  requestId: string;
}

interface SftpStore {
  tabs: Record<string, SftpTab>;
  clipboard: ClipboardItems | null;
  folderReq: FolderRequest | null;
  conflictReq: ConflictRequest | null;
  chmodReq: ChmodRequest | null;
  editConflicts: EditConflict[];
  busy: string | null;
  set: (p: Partial<SftpStore>) => void;
}

export const useSftp = create<SftpStore>((set) => ({
  tabs: {},
  clipboard: null,
  folderReq: null,
  conflictReq: null,
  chmodReq: null,
  editConflicts: [],
  busy: null,
  set: (p) => set(p),
}));

export function emptyPanel(): Panel {
  return {
    path: "",
    parent: null,
    entries: [],
    loading: true,
    error: null,
    selected: [],
    cursor: null,
    anchor: null,
    sort: { key: "name", asc: true },
  };
}

export function updateSftp(tabId: string, patch: Partial<SftpTab>) {
  const st = useSftp.getState();
  const cur = st.tabs[tabId];
  if (!cur) return;
  st.set({ tabs: { ...st.tabs, [tabId]: { ...cur, ...patch } } });
}

export function updatePanel(tabId: string, side: Side, patch: Partial<Panel>) {
  const st = useSftp.getState();
  const cur = st.tabs[tabId];
  if (!cur) return;
  st.set({ tabs: { ...st.tabs, [tabId]: { ...cur, [side]: { ...cur[side], ...patch } } } });
}

export function getTab(tabId: string): SftpTab | undefined {
  return useSftp.getState().tabs[tabId];
}

// ---------------------------------------------------------------- Pfade

export function isWinPath(p: string) {
  return /^[a-zA-Z]:[\\/]/.test(p) || p.startsWith("\\\\");
}

export function joinPath(side: Side, dir: string, name: string): string {
  if (side === "remote") return dir.endsWith("/") ? dir + name : `${dir}/${name}`;
  const sep = isWinPath(dir) ? "\\" : "/";
  return dir.endsWith(sep) ? dir + name : `${dir}${sep}${name}`;
}

export function remoteParent(p: string): string | null {
  if (p === "/" || p === "") return null;
  const t = p.replace(/\/+$/, "");
  const i = t.lastIndexOf("/");
  return i <= 0 ? "/" : t.slice(0, i);
}

// ---------------------------------------------------------------- Anzeige

export function formatSize(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toLocaleString(locale(), { maximumFractionDigits: v < 10 ? 1 : 0 })} ${units[i]}`;
}

export function formatDateTime(ts: number | null): string {
  if (!ts) return "";
  return new Date(ts * 1000).toLocaleString(locale(), {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function modeString(mode: number | null | undefined): string {
  if (mode === null || mode === undefined) return "";
  const r = (m: number, s: number) =>
    `${m & (4 << s) ? "r" : "-"}${m & (2 << s) ? "w" : "-"}${m & (1 << s) ? "x" : "-"}`;
  return r(mode, 6) + r(mode, 3) + r(mode, 0);
}

export function octal(mode: number): string {
  return (mode & 0o7777).toString(8).padStart(3, "0");
}

export function formatDuration(seconds: number): string {
  if (!isFinite(seconds) || seconds < 0) return "";
  if (seconds < 60) return `${Math.ceil(seconds)} s`;
  const m = Math.floor(seconds / 60);
  if (m < 60) return `${m} min ${Math.round(seconds % 60)} s`;
  return `${Math.floor(m / 60)} h ${m % 60} min`;
}

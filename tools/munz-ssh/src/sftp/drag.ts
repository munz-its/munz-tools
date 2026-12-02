// SPDX-License-Identifier: GPL-3.0-only
// Ziehen zwischen den Spalten mit Maus-Events (HTML5-Drag-and-drop ist durch das
// native Ablegen aus dem Explorer belegt).
import { getTab, joinPath, updateSftp, type Side } from "./state";
import { transferSelection } from "./actions";
import { t } from "../i18n";

interface DragState {
  tabId: string;
  side: Side;
  count: number;
  x: number;
  y: number;
  active: boolean;
  ghost: HTMLDivElement | null;
}

let drag: DragState | null = null;

/** Ziel unter dem Mauszeiger: Spalte und optional Ordner-Zeile. */
export function dropTargetAt(x: number, y: number): { tabId: string; side: Side; dir: string | null } | null {
  const el = document.elementFromPoint(x, y) as HTMLElement | null;
  const panel = el?.closest<HTMLElement>("[data-drop-side]");
  if (!panel) return null;
  const row = el?.closest<HTMLElement>("[data-dir]");
  return {
    tabId: panel.dataset.tab ?? "",
    side: panel.dataset.dropSide as Side,
    dir: row?.dataset.dir ?? null,
  };
}

export function beginDrag(e: React.MouseEvent, tabId: string, side: Side, count: number) {
  if (e.button !== 0 || count === 0) return;
  drag = { tabId, side, count, x: e.clientX, y: e.clientY, active: false, ghost: null };
  window.addEventListener("mousemove", onMove);
  window.addEventListener("mouseup", onUp, { once: true });
}

function onMove(e: MouseEvent) {
  if (!drag) return;
  if (!drag.active) {
    if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 6) return;
    drag.active = true;
    const g = document.createElement("div");
    g.className = "drag-ghost";
    g.textContent = t(drag.side === "local" ? "sftp.drag.upload" : "sftp.drag.download", { n: drag.count, what: drag.count === 1 ? t("sftp.drag.element") : t("sftp.drag.elemente") });
    document.body.appendChild(g);
    drag.ghost = g;
    document.body.classList.add("dragging");
  }
  if (drag.ghost) {
    drag.ghost.style.left = `${e.clientX + 14}px`;
    drag.ghost.style.top = `${e.clientY + 12}px`;
  }
  const tx = dropTargetAt(e.clientX, e.clientY);
  const valid = tx && tx.tabId === drag.tabId && tx.side !== drag.side;
  updateSftp(drag.tabId, { dropTarget: valid ? tx!.side : null });
  document.querySelectorAll(".frow.drop-into").forEach((r) => r.classList.remove("drop-into"));
  if (valid && tx!.dir) {
    (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)
      ?.closest(".frow")
      ?.classList.add("drop-into");
  }
}

function onUp(e: MouseEvent) {
  window.removeEventListener("mousemove", onMove);
  const d = drag;
  drag = null;
  document.body.classList.remove("dragging");
  document.querySelectorAll(".frow.drop-into").forEach((r) => r.classList.remove("drop-into"));
  if (!d) return;
  d.ghost?.remove();
  updateSftp(d.tabId, { dropTarget: null });
  if (!d.active) return;
  const tx = dropTargetAt(e.clientX, e.clientY);
  if (!tx || tx.tabId !== d.tabId || tx.side === d.side) return;
  const tab = getTab(d.tabId);
  if (!tab) return;
  const dest = tx.dir ? joinPath(tx.side, tab[tx.side].path, tx.dir) : tab[tx.side].path;
  transferSelection(d.tabId, d.side, dest);
}

export function isDragging() {
  return !!drag?.active;
}

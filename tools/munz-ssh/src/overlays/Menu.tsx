// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Icon, type IconName } from "../icons";

export interface MenuItem {
  label: string;
  hint?: string;
  icon?: IconName;
  danger?: boolean;
  disabled?: boolean;
  onClick: () => void;
}
export type MenuEntry = MenuItem | "-";

export interface MenuState {
  x: number;
  y: number;
  items: MenuEntry[];
}

/** Menü an der Mausposition oder unter einem Knopf. Pfeiltasten und Enter gehen. */
export function ContextMenu(props: MenuState & { onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x: props.x, y: props.y, ox: "left", oy: "top" });
  const [idx, setIdx] = useState(-1);
  const items = props.items;
  const anyIcon = items.some((it) => it !== "-" && it.icon);
  const actionable = items.map((it, i) => (it !== "-" && !it.disabled ? i : -1)).filter((i) => i >= 0);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const flipX = props.x + r.width > window.innerWidth - 8;
    const flipY = props.y + r.height > window.innerHeight - 8;
    setPos({
      x: flipX ? Math.max(8, props.x - r.width) : props.x,
      y: flipY ? Math.max(8, props.y - r.height) : props.y,
      ox: flipX ? "right" : "left",
      oy: flipY ? "bottom" : "top",
    });
  }, [props.x, props.y]);

  useEffect(() => {
    const close = () => props.onClose();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        props.onClose();
      } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        e.stopPropagation();
        setIdx((cur) => {
          const at = actionable.indexOf(cur);
          const next = e.key === "ArrowDown" ? (at + 1) % actionable.length : (at - 1 + actionable.length) % actionable.length;
          return actionable[next] ?? -1;
        });
      } else if (e.key === "Enter") {
        const it = items[idxRef.current];
        if (it && it !== "-" && !it.disabled) {
          e.preventDefault();
          e.stopPropagation();
          props.onClose();
          it.onClick();
        }
      }
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
      window.removeEventListener("keydown", onKey, true);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const idxRef = useRef(idx);
  idxRef.current = idx;

  return (
    <div
      className="menu"
      ref={ref}
      role="menu"
      data-popup
      style={{ left: pos.x, top: pos.y, transformOrigin: `${pos.oy} ${pos.ox}` }}
      onMouseDown={(e) => e.stopPropagation()}
      onContextMenu={(e) => e.preventDefault()}
    >
      {items.map((it, i) =>
        it === "-" ? (
          <hr key={i} />
        ) : (
          <button
            key={i}
            role="menuitem"
            className={`${it.danger ? "danger" : ""} ${i === idx ? "hot" : ""}`}
            disabled={it.disabled}
            onMouseEnter={() => setIdx(i)}
            onClick={() => {
              props.onClose();
              it.onClick();
            }}
          >
            {it.icon ? <Icon name={it.icon} size={15} /> : anyIcon ? <span className="i-gap" /> : null}
            <span className="lbl">{it.label}</span>
            {it.hint && <span className="hint">{it.hint}</span>}
          </button>
        ),
      )}
    </div>
  );
}

/** Menü-Zustand mit Öffnen unter einem Element. */
export function useMenu(): [MenuState | null, (s: MenuState | null) => void, (el: HTMLElement, items: MenuEntry[]) => void, ReactNode] {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const openAt = (el: HTMLElement, items: MenuEntry[]) => {
    const r = el.getBoundingClientRect();
    setMenu({ x: r.left, y: r.bottom + 4, items });
  };
  const node = menu ? <ContextMenu {...menu} onClose={() => setMenu(null)} /> : null;
  return [menu, setMenu, openAt, node];
}

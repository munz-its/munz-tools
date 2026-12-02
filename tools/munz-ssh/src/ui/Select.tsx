// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Icon } from "../icons";

export interface SelectOption<T> {
  value: T;
  label: string;
  hint?: string;
  disabled?: boolean;
}

/** Auswahlliste im Stil der Designs statt des Windows-Dropdowns. */
export function Select<T extends string | number>(props: {
  id?: string;
  value: T;
  options: SelectOption<T>[];
  onChange: (v: T) => void;
  className?: string;
  disabled?: boolean;
  label?: string;
  field?: string;
}) {
  const btn = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const picked = useRef(0);
  const pressed = useRef(0);
  const current = props.options.find((o) => o.value === props.value);

  const pick = (v: T) => {
    setOpen(false);
    picked.current = Date.now();
    btn.current?.focus();
    if (v !== props.value) props.onChange(v);
  };

  return (
    <>
      <button
        type="button"
        id={props.id}
        ref={btn}
        className={`select dd ${open ? "open" : ""} ${props.className ?? ""}`}
        disabled={props.disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={props.label}
        data-field={props.field}
        data-value={String(props.value)}
        onMouseDown={(e) => {
          // Öffnen beim Drücken wie unter Windows, Schließen übernimmt die Liste
          if (e.button !== 0) return;
          e.preventDefault();
          pressed.current = Date.now();
          btn.current?.focus();
          setOpen((o) => !o);
        }}
        onClick={() => {
          // Tastatur (Enter, Leertaste) und Klick auf ein Label, nicht der Klick nach dem Drücken
          const now = Date.now();
          if (now - pressed.current > 500 && now - picked.current > 300) setOpen((o) => !o);
        }}
        onKeyDown={(e) => {
          if (open) return;
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span className="dd-v">{current?.label ?? ""}</span>
        <Icon name="down" size={14} className="dd-chev" />
      </button>
      {open && btn.current && (
        <SelectList anchor={btn.current} options={props.options} value={props.value} onPick={pick} onClose={() => setOpen(false)} />
      )}
    </>
  );
}

function SelectList<T extends string | number>(props: {
  anchor: HTMLElement;
  options: SelectOption<T>[];
  value: T;
  onPick: (v: T) => void;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const opts = props.options;
  const [hot, setHot] = useState(() => Math.max(0, opts.findIndex((o) => o.value === props.value)));
  const [pos, setPos] = useState<{ left: number; top: number; width: number; up: boolean; max: number } | null>(null);
  const hotRef = useRef(hot);
  hotRef.current = hot;
  const typed = useRef({ text: "", at: 0 });

  useLayoutEffect(() => {
    const r = props.anchor.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 10;
    const above = r.top - 10;
    const want = Math.min(opts.length * 32 + 10, 320);
    const up = below < want && above > below;
    setPos({ left: r.left, top: up ? r.top - 4 : r.bottom + 4, width: r.width, up, max: Math.min(320, up ? above : below) });
  }, []);

  // Gewählten Eintrag sichtbar machen
  useLayoutEffect(() => {
    ref.current?.querySelector<HTMLElement>(`[data-i="${hot}"]`)?.scrollIntoView({ block: "nearest" });
  }, [hot, pos]);

  useEffect(() => {
    const move = (d: number) => {
      let i = hotRef.current;
      for (let n = 0; n < opts.length; n++) {
        i = (i + d + opts.length) % opts.length;
        if (!opts[i].disabled) break;
      }
      setHot(i);
    };
    const onKey = (e: KeyboardEvent) => {
      const k = e.key;
      if (k === "Escape" || k === "Tab") {
        if (k === "Escape") {
          e.preventDefault();
          e.stopPropagation();
        }
        props.onClose();
        if (k === "Escape") props.anchor.focus();
        return;
      }
      if (k === "ArrowDown" || k === "ArrowUp") move(k === "ArrowDown" ? 1 : -1);
      else if (k === "Home") setHot(0);
      else if (k === "End") setHot(opts.length - 1);
      else if (k === "Enter" || k === " ") {
        const o = opts[hotRef.current];
        if (o && !o.disabled) props.onPick(o.value);
      } else if (k.length === 1 && /\S/.test(k)) {
        // Tippen springt zum passenden Eintrag
        const now = Date.now();
        typed.current = { text: (now - typed.current.at < 700 ? typed.current.text : "") + k.toLowerCase(), at: now };
        const i = opts.findIndex((o) => !o.disabled && o.label.toLowerCase().startsWith(typed.current.text));
        if (i >= 0) setHot(i);
      } else return;
      e.preventDefault();
      e.stopPropagation();
    };
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node;
      if (ref.current?.contains(t) || props.anchor.contains(t)) return;
      props.onClose();
    };
    const opened = Date.now();
    const onScroll = (e: Event) => {
      // Scrollen kurz vor dem Öffnen (Element ins Bild holen) zählt nicht
      if (ref.current?.contains(e.target as Node) || Date.now() - opened < 200) return;
      props.onClose();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", props.onClose);
    window.addEventListener("blur", props.onClose);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", props.onClose);
      window.removeEventListener("blur", props.onClose);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return createPortal(
    <div
      ref={ref}
      className={`dd-pop ${pos?.up ? "up" : ""}`}
      role="listbox"
      data-popup
      style={
        pos
          ? {
              left: pos.left,
              top: pos.up ? undefined : pos.top,
              bottom: pos.up ? window.innerHeight - pos.top : undefined,
              minWidth: pos.width,
              maxHeight: pos.max,
            }
          : { visibility: "hidden" }
      }
      onContextMenu={(e) => e.preventDefault()}
    >
      {opts.map((o, i) => (
        <button
          type="button"
          key={String(o.value)}
          data-i={i}
          data-value={String(o.value)}
          role="option"
          aria-selected={o.value === props.value}
          disabled={o.disabled}
          className={`${i === hot ? "hot" : ""} ${o.value === props.value ? "sel" : ""}`}
          onMouseEnter={() => setHot(i)}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => props.onPick(o.value)}
        >
          <span className="lbl">{o.label}</span>
          {o.hint && <span className="hint">{o.hint}</span>}
          {o.value === props.value ? <Icon name="check" size={14} className="ck" /> : <span className="ck" />}
        </button>
      ))}
    </div>,
    document.body,
  );
}

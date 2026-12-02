// SPDX-License-Identifier: GPL-3.0-only
// Eigene Hinweise statt Windows-Tooltips und eigenes Menü für Textfelder statt des Browser-Menüs.
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ContextMenu, type MenuState } from "../overlays/Menu";
import { t } from "../i18n";
import { displayCombo } from "../shortcuts";

// ---------------------------------------------------------------- Hinweise

/** title-Attribut in data-tip verschieben, damit Windows keinen eigenen Hinweis zeigt. */
function adopt(el: Element) {
  const t = el.getAttribute("title");
  if (t === null) return;
  el.removeAttribute("title");
  if (t) {
    el.setAttribute("data-tip", t);
    if (!el.hasAttribute("aria-label") && !el.textContent?.trim()) el.setAttribute("aria-label", t);
  } else el.removeAttribute("data-tip");
}

function adoptTree(n: Node) {
  if (!(n instanceof Element)) return;
  adopt(n);
  n.querySelectorAll("[title]").forEach(adopt);
}

const SHOW_MS = 450;
const WARM_MS = 400;

function Tooltip() {
  const [tip, setTip] = useState<{ text: string; el: Element } | null>(null);
  const [pos, setPos] = useState<{ left: number; top: number; up: boolean } | null>(null);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    adoptTree(document.body);
    const mo = new MutationObserver((list) => {
      for (const m of list) {
        if (m.type === "attributes") adopt(m.target as Element);
        else m.addedNodes.forEach(adoptTree);
      }
    });
    mo.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["title"] });

    let cur: Element | null = null;
    let timer = 0;
    let lastHide = 0;
    let shown = false;
    const hide = () => {
      window.clearTimeout(timer);
      if (shown) lastHide = Date.now();
      shown = false;
      cur = null;
      setTip(null);
    };
    const over = (e: MouseEvent) => {
      const t = e.target as Element | null;
      const el = t?.closest?.("[data-tip]") ?? null;
      if (el === cur) return;
      hide();
      if (!el) return;
      cur = el;
      const show = () => {
        if (cur !== el || !el.isConnected) return;
        const text = el.getAttribute("data-tip");
        if (!text) return;
        shown = true;
        setTip({ text, el });
      };
      if (Date.now() - lastHide < WARM_MS) show();
      else timer = window.setTimeout(show, SHOW_MS);
    };
    const out = (e: MouseEvent) => {
      if (!e.relatedTarget) hide();
    };
    window.addEventListener("mouseover", over, true);
    window.addEventListener("mouseout", out, true);
    window.addEventListener("mousedown", hide, true);
    window.addEventListener("keydown", hide, true);
    window.addEventListener("wheel", hide, { capture: true, passive: true });
    window.addEventListener("blur", hide);
    return () => {
      mo.disconnect();
      window.removeEventListener("mouseover", over, true);
      window.removeEventListener("mouseout", out, true);
      window.removeEventListener("mousedown", hide, true);
      window.removeEventListener("keydown", hide, true);
      window.removeEventListener("wheel", hide, true);
      window.removeEventListener("blur", hide);
    };
  }, []);

  useLayoutEffect(() => {
    if (!tip || !box.current) return setPos(null);
    const r = tip.el.getBoundingClientRect();
    const b = box.current.getBoundingClientRect();
    const up = r.bottom + 6 + b.height > window.innerHeight - 6;
    const left = Math.min(window.innerWidth - b.width - 6, Math.max(6, r.left + r.width / 2 - b.width / 2));
    setPos({ left, top: up ? r.top - 6 - b.height : r.bottom + 6, up });
  }, [tip]);

  if (!tip) return null;
  return (
    <div
      ref={box}
      className={`tip ${pos?.up ? "up" : ""}`}
      role="tooltip"
      style={pos ? { left: pos.left, top: pos.top } : { left: -9999, top: -9999, visibility: "hidden" }}
    >
      {tip.text}
    </div>
  );
}

// ---------------------------------------------------------------- Rechtsklick

type TextEl = HTMLInputElement | HTMLTextAreaElement;
const TEXT_TYPES = ["text", "search", "password", "number", "email", "url", "tel", ""];

function isText(el: EventTarget | null): el is TextEl {
  if (el instanceof HTMLTextAreaElement) return true;
  return el instanceof HTMLInputElement && TEXT_TYPES.includes(el.type);
}

function TextMenu() {
  const [menu, setMenu] = useState<MenuState | null>(null);

  useEffect(() => {
    const onMenu = (e: MouseEvent) => {
      // Eigene Menüs (Serverliste, SFTP, Terminal) haben schon reagiert
      if (e.defaultPrevented) return;
      e.preventDefault();
      const el = e.target;
      if (!isText(el) || el.closest(".xterm")) return;
      el.focus();
      let s: number | null = null;
      let end: number | null = null;
      try {
        s = el.selectionStart;
        end = el.selectionEnd;
      } catch {
        // Zahlenfelder kennen keine Auswahl
      }
      const whole = s === null || end === null;
      const sel = whole ? el.value : el.value.slice(s!, end!);
      const hasSel = whole ? !!el.value : s !== end;
      const ro = el.readOnly || el.disabled;
      const secret = el instanceof HTMLInputElement && el.type === "password";
      const restore = () => {
        el.focus();
        if (!whole) el.setSelectionRange(s!, end!);
        else if (el instanceof HTMLInputElement && el.type !== "number") el.select();
      };
      const replace = (text: string) => {
        restore();
        if (whole) {
          const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
          Object.getOwnPropertyDescriptor(proto, "value")!.set!.call(el, text);
          el.dispatchEvent(new Event("input", { bubbles: true }));
        } else if (!document.execCommand("insertText", false, text)) {
          el.setRangeText(text, s!, end!, "end");
          el.dispatchEvent(new Event("input", { bubbles: true }));
        }
      };
      setMenu({
        x: e.clientX,
        y: e.clientY,
        items: [
          {
            label: t("ui.globalUi.rueckgaengig"),
            hint: displayCombo("Ctrl+Z"),
            disabled: ro,
            onClick: () => {
              el.focus();
              document.execCommand("undo");
            },
          },
          "-",
          {
            label: t("ui.globalUi.ausschneiden"),
            hint: displayCombo("Ctrl+X"),
            disabled: ro || !hasSel || secret,
            onClick: () => {
              void writeText(sel);
              replace("");
            },
          },
          { label: t("ui.globalUi.kopieren"), hint: displayCombo("Ctrl+C"), disabled: !hasSel || secret, onClick: () => void writeText(sel).then(restore) },
          {
            label: t("ui.globalUi.einfuegen"),
            hint: displayCombo("Ctrl+V"),
            disabled: ro,
            onClick: () => {
              void readText()
                .then((t) => t && replace(el instanceof HTMLInputElement ? t.replace(/\r?\n/g, " ") : t))
                .catch(() => {});
            },
          },
          "-",
          {
            label: t("ui.globalUi.alles_auswaehlen"),
            hint: displayCombo("Ctrl+A"),
            disabled: !el.value,
            onClick: () => {
              el.focus();
              el.select();
            },
          },
        ],
      });
    };
    window.addEventListener("contextmenu", onMenu);
    return () => window.removeEventListener("contextmenu", onMenu);
  }, []);

  return menu ? <ContextMenu {...menu} onClose={() => setMenu(null)} /> : null;
}

export function GlobalUi() {
  return (
    <>
      <Tooltip />
      <TextMenu />
    </>
  );
}

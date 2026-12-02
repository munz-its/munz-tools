// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useRef, type ReactNode } from "react";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { useStore } from "../store";
import { UpdateCard } from "../update/UpdateCard";
import { t } from "../i18n";

function useEscape(onClose: (() => void) | undefined, active = true) {
  const ref = useRef(onClose);
  ref.current = onClose;
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      // Offene Liste oder offenes Menü schließt zuerst
      if (e.key === "Escape" && ref.current && !document.querySelector("[data-popup]")) {
        e.stopPropagation();
        ref.current();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [active]);
}

/** Dialog für Entscheidungen. Kein Symbol-Kasten, Titel links. */
export function Modal(props: { children: ReactNode; onClose?: () => void; wide?: boolean; closing?: boolean; label?: string }) {
  useEscape(props.onClose, !props.closing);
  return (
    <div
      className={`backdrop ${props.closing ? "out" : ""}`}
      onMouseDown={(e) => e.target === e.currentTarget && props.onClose?.()}
    >
      <div className={`modal ${props.wide ? "wide" : ""}`} role="dialog" aria-modal="true" aria-label={props.label}>
        {props.children}
      </div>
    </div>
  );
}

/** Seitenpanel rechts, z. B. Server bearbeiten oder Key importieren. */
export function Drawer(props: {
  title: string;
  children: ReactNode;
  foot?: ReactNode;
  head?: ReactNode;
  onClose: () => void;
  closing?: boolean;
  onSubmit?: () => void;
  /** Escape nicht abfangen, z. B. solange ein weiteres Panel darüber liegt. */
  inactive?: boolean;
  wide?: boolean;
}) {
  useEscape(props.onClose, !props.closing && !props.inactive);
  const Tag = props.onSubmit ? "form" : "div";
  return (
    <>
      <div className={`scrim ${props.closing ? "out" : ""}`} onMouseDown={props.onClose} />
      <Tag
        className={`drawer ${props.wide ? "wide" : ""} ${props.closing ? "out" : ""}`}
        role="dialog"
        aria-label={props.title}
        onSubmit={(e) => {
          e.preventDefault();
          props.onSubmit?.();
        }}
      >
        <div className="drawer-head">
          <h2>{props.title}</h2>
          <span className="sp" />
          {props.head}
          <button type="button" className="ib" onClick={props.onClose} title={t("overlays.modal.schliessen_esc")} aria-label={t("overlays.modal.schliessen_esc")}>
            <Icon name="x" size={17} />
          </button>
        </div>
        <div className="drawer-body">{props.children}</div>
        {props.foot && <div className="drawer-foot">{props.foot}</div>}
      </Tag>
    </>
  );
}

export function ConfirmDialog() {
  const req = useStore((s) => s.confirmReq);
  const ex = useExit(req);
  if (!ex) return null;
  const r = ex.item;
  return (
    <Modal onClose={() => r.resolve(false)} closing={ex.closing} label={r.title}>
      <div className="modal-head">
        <h2>{r.title}</h2>
        <p>{r.text}</p>
      </div>
      {(r.details || r.code) && (
        <div className="modal-body">
          {r.code && <pre className="fp mono code-block">{r.code}</pre>}
          {r.details && (
            <ul className="detail-list">
              {r.details.map((d, i) => (
                <li key={i}>{d}</li>
              ))}
            </ul>
          )}
        </div>
      )}
      <div className="modal-foot">
        <button className="btn" onClick={() => r.resolve(false)}>{t("overlays.modal.abbrechen")}</button>
        <button className={`btn ${r.danger ? "danger" : "pri"}`} autoFocus onClick={() => r.resolve(true)}>
          {r.confirmLabel}
        </button>
      </div>
    </Modal>
  );
}

export function Toasts() {
  const toasts = useStore((s) => s.toasts);
  return (
    <div className="toasts" aria-live="polite">
      <UpdateCard />
      {toasts.map((t) => (
        <div key={t.id} className={`toast ${t.kind} ${t.leaving ? "out" : ""}`}>
          {t.kind === "error" ? (
            <Icon name="alert" size={16} />
          ) : t.kind === "success" ? (
            <Icon name="check" size={16} />
          ) : (
            <Icon name="info" size={16} />
          )}
          <span>{t.text}</span>
        </div>
      ))}
    </div>
  );
}

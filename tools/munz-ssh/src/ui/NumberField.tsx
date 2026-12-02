// SPDX-License-Identifier: GPL-3.0-only
import { useRef } from "react";
import { Icon } from "../icons";
import { t } from "../i18n";

/** Zahlenfeld mit eigenen Pfeilen statt der Windows-Pfeile. Gedrückt halten zählt weiter. */
export function NumberField(props: {
  id?: string;
  value: number;
  onChange: (n: number) => void;
  min?: number;
  max?: number;
  className?: string;
  label?: string;
  title?: string;
}) {
  const min = props.min ?? 1;
  const max = props.max ?? 65535;
  const timer = useRef<number | undefined>(undefined);
  const val = useRef(props.value);
  val.current = props.value;

  const step = (d: number) => {
    const cur = Number(val.current) || 0;
    const next = Math.min(max, Math.max(min, cur + d));
    val.current = next;
    props.onChange(next);
  };
  const stop = () => {
    window.clearTimeout(timer.current);
    window.clearInterval(timer.current);
  };
  const hold = (d: number) => {
    step(d);
    stop();
    timer.current = window.setTimeout(() => {
      timer.current = window.setInterval(() => step(d), 60);
    }, 400);
    window.addEventListener("mouseup", stop, { once: true });
    window.addEventListener("blur", stop, { once: true });
  };

  return (
    <span className={`num ${props.className ?? ""}`} title={props.title}>
      <input
        id={props.id}
        className="input mono"
        type="number"
        min={min}
        max={max}
        aria-label={props.label}
        value={props.value}
        onChange={(e) => props.onChange(Number(e.target.value))}
      />
      <span className="num-steps">
        <button type="button" tabIndex={-1} aria-label={t("ui.numberField.hoeher")} onMouseDown={(e) => e.button === 0 && (e.preventDefault(), hold(1))}>
          <Icon name="up" size={11} />
        </button>
        <button type="button" tabIndex={-1} aria-label={t("ui.numberField.niedriger")} onMouseDown={(e) => e.button === 0 && (e.preventDefault(), hold(-1))}>
          <Icon name="down" size={11} />
        </button>
      </span>
    </span>
  );
}

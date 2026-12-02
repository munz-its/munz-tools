// SPDX-License-Identifier: GPL-3.0-only
import type { ReactNode } from "react";

export function Row(props: { title: string; desc?: ReactNode; children?: ReactNode; htmlFor?: string }) {
  return (
    <div className="srow">
      <div className="text">
        <label className="t" htmlFor={props.htmlFor}>
          {props.title}
        </label>
        {props.desc && <div className="d">{props.desc}</div>}
      </div>
      {props.children && <div className="control">{props.children}</div>}
    </div>
  );
}

export function Toggle(props: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <label className="switch">
      <input type="checkbox" checked={props.checked} onChange={(e) => props.onChange(e.target.checked)} aria-label={props.label} />
      <span className="track" />
    </label>
  );
}

export function Group(props: { title?: string; children: ReactNode }) {
  return (
    <section className="sgroup">
      {props.title && <h2>{props.title}</h2>}
      {props.children}
    </section>
  );
}

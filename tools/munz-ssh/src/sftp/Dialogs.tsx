// SPDX-License-Identifier: GPL-3.0-only
import { useEffect, useState } from "react";
import { api } from "../api";
import { useExit } from "../motion";
import { Modal } from "../overlays/Modal";
import { formatDateTime, formatSize, modeString, octal, useSftp } from "./state";
import { t } from "../i18n";

export function FolderDialog() {
  const req = useSftp((s) => s.folderReq);
  const ex = useExit(req);
  const [forAll, setForAll] = useState(false);
  useEffect(() => setForAll(false), [req?.name]);
  if (!ex) return null;
  const r = ex.item;
  return (
    <Modal onClose={() => r.resolve(null)} closing={ex.closing} label={t("sftp.dialogs.ordner_uebertragen")}>
      <div className="modal-head">
        <h2>{t("sftp.dialogs.ordner_uebertragen_2", {
            name: r.name
          })}</h2>
        <p>{t("sftp.dialogs.sollen_die_unterordner_mitkommen")}</p>
      </div>
      {r.remaining > 0 && (
        <div className="modal-body">
          <label className="check">
            <input type="checkbox" checked={forAll} onChange={(e) => setForAll(e.target.checked)} />{t("sftp.dialogs.fuer_die")}{" "}{r.remaining === 1 ? t("sftp.dialogs.weitere_ordner") : t("sftp.dialogs.weiteren_ordner", {
              remaining: r.remaining
            })}{" "}{t("sftp.dialogs.dieser_auswahl_uebernehmen")}</label>
        </div>
      )}
      <div className="modal-foot">
        <button className="btn ghost" onClick={() => r.resolve(null)}>{t("sftp.dialogs.abbrechen")}</button>
        <span className="sp" />
        <button className="btn" onClick={() => r.resolve({ recursive: false, forAll })} data-action="files-only">{t("sftp.dialogs.nur_dateien")}</button>
        <button className="btn pri" autoFocus onClick={() => r.resolve({ recursive: true, forAll })} data-action="recursive">{t("sftp.dialogs.mit_unterordnern")}</button>
      </div>
    </Modal>
  );
}

export function ConflictDialog() {
  const req = useSftp((s) => s.conflictReq);
  const ex = useExit(req);
  const [forAll, setForAll] = useState(false);
  useEffect(() => setForAll(false), [req?.conflict.file_id]);
  if (!ex) return null;
  const r = ex.item;
  const c = r.conflict;
  const newer = (c.src_mtime ?? 0) > (c.dst_mtime ?? 0);
  const left = r.total - r.index;
  return (
    <Modal onClose={() => r.resolve(null)} wide closing={ex.closing} label={t("sftp.dialogs.datei_existiert_schon")}>
      <div className="modal-head">
        <h2>{t("sftp.dialogs.existiert_schon", {
            name: c.name
          })}</h2>
        <p>
          {r.total > 1 ? t("sftp.dialogs.konflikt_von", {
            index: r.index,
            total: r.total
          }) : ""}
          {r.direction === "up" ? t("sftp.dialogs.auf_dem_server") : t("sftp.dialogs.auf_diesem_pc")}{" "}{t("sftp.dialogs.liegt_bereits")}{" "}{c.dst_is_dir ? t("sftp.dialogs.ein_ordner") : t("sftp.dialogs.eine_datei")}{" "}{t("sftp.dialogs.mit_diesem_namen")}</p>
      </div>
      <div className="modal-body">
        <div className="cmp">
          <div>
            <div className="fp-label">{t("sftp.dialogs.neu")}{" "}{r.direction === "up" ? t("sftp.dialogs.von_diesem_pc") : t("sftp.dialogs.vom_server")}</div>
            <div className="cmp-v">
              <strong>{formatSize(c.src_size)}</strong>
              <span>{formatDateTime(c.src_mtime)}</span>
              {newer && <span className="ok">{t("sftp.dialogs.neuer")}</span>}
            </div>
          </div>
          <div>
            <div className="fp-label">{t("sftp.dialogs.vorhanden")}{" "}{r.direction === "up" ? t("sftp.dialogs.auf_dem_server_2") : t("sftp.dialogs.auf_diesem_pc_2")}</div>
            <div className="cmp-v">
              <strong>{c.dst_is_dir ? t("sftp.dialogs.ordner") : formatSize(c.dst_size)}</strong>
              <span>{formatDateTime(c.dst_mtime)}</span>
              {!newer && c.src_mtime !== c.dst_mtime && <span className="ok">{t("sftp.dialogs.neuer")}</span>}
            </div>
          </div>
        </div>
        <div className="fp-label mono path-line">{c.dst}</div>
        {left > 0 && (
          <label className="check">
            <input type="checkbox" checked={forAll} onChange={(e) => setForAll(e.target.checked)} />{t("sftp.dialogs.fuer")}{" "}{left === 1 ? t("sftp.dialogs.den_weiteren_konflikt") : t("sftp.dialogs.die_weiteren_konflikte", {
              left: left
            })}{" "}{t("sftp.dialogs.uebernehmen")}</label>
        )}
      </div>
      <div className="modal-foot">
        <button className="btn ghost" onClick={() => r.resolve(null)}>{t("sftp.dialogs.abbrechen")}</button>
        <span className="sp" />
        <button className="btn" onClick={() => r.resolve({ action: "skip", forAll })} data-action="skip">{t("sftp.dialogs.ueberspringen")}</button>
        <button className="btn" onClick={() => r.resolve({ action: "rename", forAll })} data-action="keep-both">{t("sftp.dialogs.beide_behalten")}</button>
        <button
          className="btn pri"
          disabled={c.dst_is_dir}
          autoFocus
          onClick={() => r.resolve({ action: "overwrite", forAll })}
          data-action="overwrite"
        >{t("sftp.dialogs.ueberschreiben")}</button>
      </div>
    </Modal>
  );
}

const BITS: { label: string; shift: number }[] = [
  { label: t("sftp.dialogs.besitzer"), shift: 6 },
  { label: t("sftp.dialogs.gruppe"), shift: 3 },
  { label: t("sftp.dialogs.andere"), shift: 0 },
];

export function ChmodDialog() {
  const req = useSftp((s) => s.chmodReq);
  const ex = useExit(req);
  const [mode, setMode] = useState(0o644);
  const [text, setText] = useState("644");
  useEffect(() => {
    if (req) {
      setMode(req.mode & 0o777);
      setText(octal(req.mode & 0o777));
    }
  }, [req]);
  if (!ex) return null;
  const r = ex.item;
  const toggle = (bit: number) => {
    const m = mode ^ bit;
    setMode(m);
    setText(octal(m));
  };
  return (
    <Modal onClose={() => r.resolve(null)} closing={ex.closing} label={t("sftp.dialogs.rechte_aendern")}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          r.resolve(mode);
        }}
      >
        <div className="modal-head">
          <h2>{t("sftp.dialogs.rechte_aendern")}</h2>
          <p className="mono">{r.names.length === 1 ? r.names[0] : t("sftp.dialogs.elemente", {
            length: r.names.length
          })}</p>
        </div>
        <div className="modal-body">
          <table className="perm">
            <thead>
              <tr>
                <td aria-hidden="true" />
                <th>{t("sftp.dialogs.lesen")}</th>
                <th>{t("sftp.dialogs.schreiben")}</th>
                <th>{t("sftp.dialogs.ausfuehren")}</th>
              </tr>
            </thead>
            <tbody>
              {BITS.map((b) => (
                <tr key={b.label}>
                  <td>{b.label}</td>
                  {[4, 2, 1].map((v) => (
                    <td key={v}>
                      <input
                        type="checkbox"
                        aria-label={`${b.label} ${v === 4 ? "lesen" : v === 2 ? "schreiben" : t("sftp.dialogs.ausfuehren_2")}`}
                        checked={!!(mode & (v << b.shift))}
                        onChange={() => toggle(v << b.shift)}
                      />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
          <div className="row center">
            <input
              className="input mono octal"
              value={text}
              maxLength={4}
              aria-label={t("sftp.dialogs.oktal")}
              onChange={(e) => {
                const t = e.target.value.replace(/[^0-7]/g, "");
                setText(t);
                if (t.length >= 3) setMode(parseInt(t, 8) & 0o777);
              }}
            />
            <span className="mono muted">{modeString(mode)}</span>
          </div>
        </div>
        <div className="modal-foot">
          <button type="button" className="btn" onClick={() => r.resolve(null)}>{t("sftp.dialogs.abbrechen")}</button>
          <button type="submit" className="btn pri">{t("sftp.dialogs.uebernehmen_2")}</button>
        </div>
      </form>
    </Modal>
  );
}

export function EditConflictDialog() {
  const list = useSftp((s) => s.editConflicts);
  const ex = useExit(list[0]);
  if (!ex) return null;
  const c = ex.item;
  const decide = (upload: boolean) => {
    void api.editDecide(c.requestId, upload);
    useSftp.getState().set({ editConflicts: useSftp.getState().editConflicts.slice(1) });
  };
  const name = c.remote.split("/").pop();
  return (
    <Modal onClose={() => decide(false)} closing={ex.closing} label={t("sftp.dialogs.datei_auf_dem_server_geaendert")}>
      <div className="modal-head">
        <h2>{t("sftp.dialogs.wurde_auf_dem_server_geaendert", {
            name: name
          })}</h2>
        <p>{t("sftp.dialogs.seit_du_die_datei_in")}</p>
      </div>
      <div className="modal-body">
        <div className="fp mono">{c.remote}</div>
      </div>
      <div className="modal-foot">
        <button className="btn danger" onClick={() => decide(true)}>{t("sftp.dialogs.trotzdem_hochladen")}</button>
        <button className="btn pri" autoFocus onClick={() => decide(false)}>{t("sftp.dialogs.nicht_hochladen")}</button>
      </div>
    </Modal>
  );
}

export function BusyOverlay() {
  const busy = useSftp((s) => s.busy);
  const ex = useExit(busy, 120);
  if (!ex) return null;
  return (
    <div className={`busy ${ex.closing ? "out" : ""}`} role="status">
      <span className="spinner" />
      {ex.item}
    </div>
  );
}

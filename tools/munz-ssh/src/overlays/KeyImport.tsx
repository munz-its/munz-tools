// SPDX-License-Identifier: GPL-3.0-only
import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { useStore } from "../store";
import { Drawer } from "./Modal";
import { t } from "../i18n";

export function KeyImport() {
  const isOpen = useStore((s) => s.keyImportOpen);
  const ex = useExit(isOpen);
  if (!ex) return null;
  return <KeyImportBody closing={ex.closing} />;
}

function KeyImportBody(props: { closing: boolean }) {
  const set = useStore((s) => s.set);
  const refresh = useStore((s) => s.refreshLibrary);
  const fail = useStore((s) => s.fail);
  const [name, setName] = useState("");
  const [pem, setPem] = useState("");
  const [pass, setPass] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const close = () => set({ keyImportOpen: false });

  const pickFile = async () => {
    try {
      const path = await open({ multiple: false, directory: false, title: t("overlays.keyImport.privaten_ssh_key_waehlen") });
      if (typeof path !== "string") return;
      setPem(await api.keyReadFile(path));
      if (!name) setName(path.split(/[\\/]/).pop() ?? "");
      setError(null);
    } catch (e) {
      fail(e);
    }
  };

  const submit = async () => {
    if (!pem.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const id = await api.keyImport({ name, private_key: pem, passphrase: pass || null });
      await refresh();
      set({ lastImportedKey: id });
      close();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Drawer
      title={t("overlays.keyImport.ssh_key_importieren")}
      closing={props.closing}
      onClose={close}
      onSubmit={() => void submit()}
      foot={
        <>
          <span className="sp" />
          <button type="button" className="btn" onClick={close}>{t("overlays.keyImport.abbrechen")}</button>
          <button type="submit" className="btn pri" disabled={busy || !pem.trim()}>
            {busy && <span className="spinner" />}{t("overlays.keyImport.importieren")}</button>
        </>
      }
    >
      <p className="lead">{t("overlays.keyImport.openssh_format_z_b_id")}</p>
      <button type="button" className="btn wide" onClick={() => void pickFile()}>
        <Icon name="file" size={15} />{t("overlays.keyImport.datei_waehlen")}</button>
      <div className="field">
        <label htmlFor="k-pem">{t("overlays.keyImport.privater_key")}</label>
        <textarea
          id="k-pem"
          className="textarea mono small"
          rows={7}
          spellCheck={false}
          placeholder={"-----BEGIN OPENSSH PRIVATE KEY-----\n...\n-----END OPENSSH PRIVATE KEY-----"}
          value={pem}
          onChange={(e) => setPem(e.target.value)}
        />
      </div>
      <div className="field">
        <label htmlFor="k-name">{t("overlays.keyImport.name")}</label>
        <input id="k-name" className="input" placeholder={t("overlays.keyImport.z_b_laptop_ed25519")} value={name} onChange={(e) => setName(e.target.value)} />
      </div>
      <div className="field">
        <label htmlFor="k-pass">{t("overlays.keyImport.passphrase_falls_vorhanden")}</label>
        <input
          id="k-pass"
          className="input"
          type="password"
          value={pass}
          onChange={(e) => setPass(e.target.value)}
          autoComplete="off"
        />
      </div>
      {error && <div className="note bad">{error}</div>}
    </Drawer>
  );
}

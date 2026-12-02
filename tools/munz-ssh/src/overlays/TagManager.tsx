// SPDX-License-Identifier: GPL-3.0-only
import { useState } from "react";
import { api, type Tag } from "../api";
import { Icon } from "../icons";
import { useExit } from "../motion";
import { useStore } from "../store";
import { TAG_COLORS } from "../util";
import { Drawer } from "./Modal";
import { t } from "../i18n";

export function TagManager() {
  const isOpen = useStore((s) => s.tagsOpen);
  const ex = useExit(isOpen);
  if (!ex) return null;
  return <TagBody closing={ex.closing} />;
}

function TagBody(props: { closing: boolean }) {
  const library = useStore((s) => s.library);
  const set = useStore((s) => s.set);
  const refresh = useStore((s) => s.refreshLibrary);
  const { fail, confirm } = useStore.getState();
  const tags = library?.tags ?? [];
  const [editing, setEditing] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [color, setColor] = useState(TAG_COLORS[0]);
  const close = () => set({ tagsOpen: false });

  const start = (tx: Tag | null) => {
    setEditing(tx?.id ?? "");
    setName(tx?.name ?? "");
    setColor(tx?.color ?? TAG_COLORS[tags.length % TAG_COLORS.length]);
  };

  const save = async () => {
    if (!name.trim()) return;
    try {
      await api.tagSave({ id: editing || null, name: name.trim(), color });
      setEditing(null);
      await refresh();
    } catch (e) {
      fail(e);
    }
  };

  const remove = async (tx: Tag) => {
    const used = library?.servers.filter((s) => s.tag_ids.includes(tx.id)).length ?? 0;
    const ok = await confirm({
      title: t("overlays.tagManager.tag_loeschen", {
        name: tx.name
      }),
      text: used ? t("overlays.tagManager.der_tag_verschwindet_von", {
        v: used === 1 ? t("overlays.tagManager.einem_server") : t("overlays.tagManager.servern", {
          used: used
        })
      }) : t("overlays.tagManager.kein_server_nutzt_den_tag"),
      confirmLabel: t("overlays.tagManager.loeschen"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.tagDelete(tx.id);
      await refresh();
    } catch (e) {
      fail(e);
    }
  };

  const form = (
    <form
      className="tag-form"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <input
        className="input"
        autoFocus
        placeholder={t("overlays.tagManager.name_z_b_produktion")}
        value={name}
        maxLength={30}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            setEditing(null);
          }
        }}
      />
      <div className="swatches" role="radiogroup" aria-label={t("overlays.tagManager.farbe")}>
        {TAG_COLORS.map((c) => (
          <button
            type="button"
            key={c}
            role="radio"
            aria-checked={color === c}
            aria-label={`${t("overlays.tagManager.farbe")} ${TAG_COLORS.indexOf(c) + 1}`}
            className={`swatch ${color === c ? "on" : ""}`}
            style={{ background: c }}
            onClick={() => setColor(c)}
          />
        ))}
      </div>
      <div className="row end">
        <button type="button" className="btn ghost sm" onClick={() => setEditing(null)}>{t("overlays.tagManager.abbrechen")}</button>
        <button type="submit" className="btn pri sm" disabled={!name.trim()}>{t("overlays.tagManager.speichern")}</button>
      </div>
    </form>
  );

  return (
    <Drawer title={t("overlays.tagManager.tags")} closing={props.closing} onClose={close} inactive={editing !== null}>
      <p className="lead">{t("overlays.tagManager.tags_markieren_server_z_b")}</p>
      <div className="plain-list">
        {tags.map((tx) =>
          editing === tx.id ? (
            <div key={tx.id}>{form}</div>
          ) : (
            <div className="pl-row" key={tx.id}>
              <span className="sw" style={{ background: tx.color }} />
              <span className="grow">{tx.name}</span>
              <span className="muted small">{library?.servers.filter((s) => s.tag_ids.includes(tx.id)).length || ""}</span>
              <button className="ib" title={t("overlays.tagManager.bearbeiten")} aria-label={t("overlays.tagManager.bearbeiten")} onClick={() => start(tx)}>
                <Icon name="pencil" size={15} />
              </button>
              <button className="ib" title={t("overlays.tagManager.loeschen")} aria-label={t("overlays.tagManager.loeschen")} onClick={() => void remove(tx)}>
                <Icon name="trash" size={15} />
              </button>
            </div>
          ),
        )}
        {editing === "" && form}
      </div>
      {editing === null && (
        <button className="btn" onClick={() => start(null)}>
          <Icon name="plus" size={15} />{t("overlays.tagManager.neuer_tag")}</button>
      )}
    </Drawer>
  );
}

// SPDX-License-Identifier: GPL-3.0-only
// Minimaler WebDriver-Client für tauri-driver
const BASE = "http://127.0.0.1:4444";
let sid = null;
async function req(method, path, body) {
  const r = await fetch(BASE + path, { method, headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
  const j = await r.json();
  if (j.value && j.value.error) throw new Error(`${path}: ${j.value.error} ${j.value.message}`);
  return j.value;
}
import fs from "node:fs";
const DATA = `${process.env.HOME}/.local/share/de.munzits.munzssh`;

/**
 * Die Tests prüfen deutsche Texte. Die Testmaschine läuft auf Englisch, deshalb wird die Sprache
 * fest auf Deutsch gestellt, solange settings.json noch keine eigene Sprache hat.
 */
function pinLanguage() {
  const file = `${DATA}/settings.json`;
  let s = {};
  try {
    s = JSON.parse(fs.readFileSync(file, "utf8"));
  } catch {
    /* neu */
  }
  if (s.language) return;
  fs.mkdirSync(DATA, { recursive: true });
  fs.writeFileSync(file, JSON.stringify({ ...s, language: process.env.MUNZ_E2E_LANG ?? "de" }));
}

export async function start(app) {
  pinLanguage();
  const v = await req("POST", "/session", { capabilities: { alwaysMatch: { "tauri:options": { application: app } } } });
  sid = v.sessionId;
}
export const stop = () => req("DELETE", `/session/${sid}`);
const S = (p) => `/session/${sid}${p}`;
const EL = "element-6066-11e4-a52e-4f735466cecc";
export async function find(css, timeout = 8000) {
  const end = Date.now() + timeout;
  for (;;) {
    try { const v = await req("POST", S("/element"), { using: "css selector", value: css }); return v[EL] ?? v.ELEMENT ?? Object.values(v)[0]; }
    catch { if (Date.now() > end) throw new Error("nicht gefunden: " + css); await sleep(150); }
  }
}
export async function findText(text, tag = "*", timeout = 8000) {
  const end = Date.now() + timeout;
  for (;;) {
    try { const v = await req("POST", S("/element"), { using: "xpath", value: `//${tag}[contains(normalize-space(.), ${JSON.stringify(text)})]` }); return v[EL] ?? v.ELEMENT ?? Object.values(v)[0]; }
    catch { if (Date.now() > end) throw new Error("Text nicht gefunden: " + text); await sleep(150); }
  }
}
export const click = (el) => req("POST", S(`/element/${el}/click`), {});
export const type = (el, text) => req("POST", S(`/element/${el}/value`), { text });
export const js = (script, args = []) => req("POST", S("/execute/sync"), { script, args });
export async function clickCss(css) { await click(await find(css)); }
export async function clickText(text, tag = "button") { await click(await findText(text, tag)); }
export async function jsClick(css) { await find(css); await js(`document.querySelector(arguments[0]).click()`, [css]); }
export async function shot(name) {
  const b64 = await req("GET", S("/screenshot"));
  const fs = await import("node:fs");
  fs.writeFileSync(new URL(`./shots/${name}.png`, import.meta.url).pathname, Buffer.from(b64, "base64"));
}
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export async function waitFor(fnScript, timeout = 10000) {
  const end = Date.now() + timeout;
  for (;;) { if (await js(fnScript)) return; if (Date.now() > end) throw new Error("Timeout: " + fnScript); await sleep(150); }
}

/** Echte Maus-Aktionen: von Punkt a nach Punkt b ziehen (Viewport-Koordinaten). */
export async function dragPoints(a, b) {
  await req("POST", S("/actions"), {
    actions: [
      {
        type: "pointer",
        id: "maus",
        parameters: { pointerType: "mouse" },
        actions: [
          { type: "pointerMove", duration: 0, origin: "viewport", x: Math.round(a.x), y: Math.round(a.y) },
          { type: "pointerDown", button: 0 },
          { type: "pointerMove", duration: 150, origin: "viewport", x: Math.round(a.x + 20), y: Math.round(a.y + 6) },
          { type: "pointerMove", duration: 300, origin: "viewport", x: Math.round(b.x), y: Math.round(b.y) },
          { type: "pointerUp", button: 0 },
        ],
      },
    ],
  });
  await req("DELETE", S("/actions"));
}

/** Mittelpunkt des ersten Elements, das zum Skript passt. */
export async function centerOf(script) {
  return js(`const el = (${script}); const r = el.getBoundingClientRect(); return { x: r.left + Math.min(60, r.width / 2), y: r.top + r.height / 2 };`);
}

/** Eigene Auswahlliste öffnen und Eintrag mit diesem Text wählen (echte Mausklicks). */
export async function pick(css, text) {
  await clickCss(css);
  const el = await findText(text, "*[contains(concat(' ', normalize-space(@class), ' '), ' dd-pop ')]//button");
  await click(el);
  await waitFor("return !document.querySelector('.dd-pop')", 3000);
}

/** Maus an einen Punkt bewegen, optional mit Klick einer Taste (0 links, 2 rechts). */
export async function pointer(x, y, button = null) {
  const acts = [{ type: "pointerMove", duration: 50, origin: "viewport", x: Math.round(x), y: Math.round(y) }];
  if (button !== null) acts.push({ type: "pointerDown", button }, { type: "pointerUp", button });
  await req("POST", S("/actions"), { actions: [{ type: "pointer", id: "maus", parameters: { pointerType: "mouse" }, actions: acts }] });
  await req("DELETE", S("/actions"));
}

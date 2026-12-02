// SPDX-License-Identifier: GPL-3.0-only
// Barrierefreiheit in allen sieben Designs: Kontrast nach WCAG AA (4,5:1, große Schrift 3:1)
// und Bedienelemente ohne Namen. Setzt den Zustand von run.mjs voraus.
// Ergebnis: e2e/shots/a11y.json, Rückgabewert 1 bei Fehlern.
import * as w from "./wd.mjs";
import fs from "node:fs";

const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const DESIGNS = (process.env.DESIGNS ?? "basalt,werkbank,leitstand,konsole,glass,win11,hell").split(",");
const VIEWS = ["hosts", "status", "tunnels", "sync", "snippets", "keys", "known", "settings"];
const PAGES = ["general", "security", "terminal", "files", "status", "backup", "design", "shortcuts", "windows", "updates", "info"];

// Läuft im Fenster: sammelt Texte mit zu wenig Kontrast und Elemente ohne Namen
const AUDIT = `
const parse = (c) => { const m = c.match(/rgba?\\(([^)]+)\\)/); if (!m) return null; const p = m[1].split(/[ ,\\/]+/).filter(Boolean).map(Number); return { r: p[0], g: p[1], b: p[2], a: p.length > 3 ? p[3] : 1 }; };
const lum = ({ r, g, b }) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
const blend = (top, bottom) => ({ r: top.r * top.a + bottom.r * (1 - top.a), g: top.g * top.a + bottom.g * (1 - top.a), b: top.b * top.a + bottom.b * (1 - top.a), a: 1 });
function bgOf(el) {
  const stack = [];
  for (let e = el; e; e = e.parentElement) {
    const cs = getComputedStyle(e);
    if (cs.backgroundImage && cs.backgroundImage !== "none" && !cs.backgroundImage.startsWith("linear-gradient(rgba(0, 0, 0, 0)")) return null; // Bild oder Verlauf: nicht prüfbar
    const c = parse(cs.backgroundColor);
    if (c && c.a > 0) { stack.push(c); if (c.a >= 1) break; }
  }
  let bg = { r: 0, g: 0, b: 0, a: 1 };
  const root = parse(getComputedStyle(document.documentElement).backgroundColor);
  if (root && root.a > 0) bg = root;
  for (let i = stack.length - 1; i >= 0; i--) bg = blend(stack[i], bg);
  return bg;
}
const bad = [];
const seen = new Set();
const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
while (walker.nextNode()) {
  const n = walker.currentNode;
  const text = n.textContent.trim();
  if (!text) continue;
  const el = n.parentElement;
  if (!el || seen.has(el)) continue;
  seen.add(el);
  if (el.closest(".xterm, [aria-hidden=true], .pv, kbd.ignore")) continue;
  const cs = getComputedStyle(el);
  const r = el.getBoundingClientRect();
  if (r.width === 0 || r.height === 0 || cs.visibility === "hidden" || cs.display === "none") continue;
  if (r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) continue;
  let op = 1; for (let e = el; e; e = e.parentElement) op *= Number(getComputedStyle(e).opacity);
  if (op < 0.15) continue; // nur beim Überfahren sichtbar
  if (el.closest("button:disabled, [aria-disabled=true], input:disabled")) continue; // WCAG: deaktivierte Elemente ausgenommen
  const fg0 = parse(cs.color); if (!fg0) continue;
  const bg = bgOf(el); if (!bg) continue;
  const fg = blend({ ...fg0, a: fg0.a * op }, bg);
  const L1 = lum(fg), L2 = lum(bg);
  const ratio = (Math.max(L1, L2) + 0.05) / (Math.min(L1, L2) + 0.05);
  const size = parseFloat(cs.fontSize), weight = Number(cs.fontWeight) || 400;
  const large = size >= 24 || (size >= 18.66 && weight >= 700);
  const need = large ? 3 : 4.5;
  if (ratio < need) bad.push({ kind: "kontrast", text: text.slice(0, 40), ratio: Math.round(ratio * 100) / 100, need, cls: (el.className && el.className.baseVal === undefined ? el.className : "").slice(0, 40), tag: el.tagName });
}
for (const el of document.querySelectorAll("button, [role=button], a[href], input:not([type=hidden]), select, textarea, [role=radio], [role=tab], [role=option], [role=switch]")) {
  const r = el.getBoundingClientRect();
  if (r.width === 0 || r.height === 0) continue;
  if (el.closest(".xterm, [aria-hidden=true]")) continue;
  const name = (el.getAttribute("aria-label") || el.getAttribute("title") || el.textContent || "").trim()
    || (el.getAttribute("aria-labelledby") && document.getElementById(el.getAttribute("aria-labelledby"))?.textContent?.trim())
    || (el.id && document.querySelector('label[for="' + el.id + '"]')?.textContent?.trim())
    || el.closest("label")?.textContent?.trim()
    || el.getAttribute("placeholder");
  if (!name) bad.push({ kind: "ohne-name", tag: el.tagName, cls: String(el.className).slice(0, 50), html: el.outerHTML.slice(0, 120) });
}
return bad;
`;

const all = {};
let errors = 0;
await w.start(APP);
try {
  await w.waitFor("return !!document.querySelector('.gate, [data-nav=settings]')", 15000);
  await w.sleep(800);
  await w.js("document.querySelector('[data-action=unlock]')?.click()");
  await w.find(".app", 15000);
  // Animationen aus, sonst misst die Prüfung halb eingeblendete Texte
  await w.js("document.documentElement.dataset.motion = 'off'");
  for (const d of DESIGNS) {
    await w.jsClick("[data-nav=settings]");
    await w.jsClick("[data-page=design]");
    await w.jsClick(`[data-design=${d}]`);
    await w.waitFor(`return document.documentElement.dataset.theme === '${d}'`);
    await w.sleep(500);
    const found = [];
    for (const v of VIEWS) {
      await w.jsClick(`[data-nav=${v}]`);
      if (v === "settings") {
        for (const p of PAGES) {
          await w.jsClick(`[data-page=${p}]`);
          await w.sleep(250);
          for (const b of await w.js(AUDIT)) found.push({ view: `settings/${p}`, ...b });
        }
      } else {
        await w.sleep(350);
        for (const b of await w.js(AUDIT)) found.push({ view: v, ...b });
      }
    }
    // gleiche Befunde nur einmal
    const uniq = [...new Map(found.map((f) => [`${f.kind}|${f.text ?? f.html}|${f.cls}`, f])).values()];
    all[d] = uniq;
    errors += uniq.length;
    console.log(`• ${d}: ${uniq.length} Befunde`);
    for (const f of uniq.slice(0, 12)) console.log("   ", JSON.stringify(f));
  }
} finally {
  await w.stop().catch(() => {});
}
fs.writeFileSync(new URL("./shots/a11y.json", import.meta.url), JSON.stringify(all, null, 2));
if (errors) process.exitCode = 1;
console.log(errors ? `${errors} Befunde` : "Barrierefreiheit OK");

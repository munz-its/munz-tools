// SPDX-License-Identifier: GPL-3.0-only
// Prüft die Sprachdateien: gleiche Schlüssel in de.json und en.json, keine leeren Texte,
// gleiche Platzhalter, jeder im Code benutzte Schlüssel existiert, keine verwaisten Schlüssel.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const de = JSON.parse(readFileSync(join(root, "src/i18n/de.json"), "utf8"));
const en = JSON.parse(readFileSync(join(root, "src/i18n/en.json"), "utf8"));
const errors = [];

for (const k of Object.keys(de)) {
  if (!(k in en)) errors.push(`en.json: fehlt ${k}`);
  else if (!String(en[k]).trim()) errors.push(`en.json: leer ${k}`);
  if (!String(de[k]).trim()) errors.push(`de.json: leer ${k}`);
}
for (const k of Object.keys(en)) if (!(k in de)) errors.push(`en.json: überzählig ${k}`);

const vars = (s) => [...String(s).matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(",");
for (const k of Object.keys(de)) if (k in en && vars(de[k]) !== vars(en[k])) errors.push(`Platzhalter verschieden: ${k}`);

function walk(dir, out = []) {
  for (const f of readdirSync(dir)) {
    const p = join(dir, f);
    if (f === "node_modules" || f === "target" || f === "gen") continue;
    if (statSync(p).isDirectory()) walk(p, out);
    else if (/\.(tsx?|rs)$/.test(f)) out.push(p);
  }
  return out;
}
const code = walk(join(root, "src")).concat(walk(join(root, "src-tauri/src"))).map((p) => readFileSync(p, "utf8")).join("\n");
const used = new Set([...code.matchAll(/\b(?:t|tr|trf)\(\s*"([a-zA-Z0-9_.]+)"/g)].map((m) => m[1]));
for (const k of used) if (!(k in de)) errors.push(`im Code benutzt, fehlt in de.json: ${k}`);

// Schlüssel, die nur zusammengesetzt im Code stehen (t(`shortcuts.action.${id}`))
const DYNAMIC = ["status.statusView.done_", "settings.page.", "shortcuts.scope.", "shortcuts.action.", "shortcuts.key.", "shortcuts.conflict."];
for (const k of Object.keys(de)) {
  if (DYNAMIC.some((p) => k.startsWith(p))) continue;
  if (!code.includes(`"${k}"`)) errors.push(`nicht benutzt: ${k}`);
}

if (errors.length) {
  console.error(errors.slice(0, 50).join("\n"));
  if (errors.length > 50) console.error(`… und ${errors.length - 50} weitere`);
  console.error(`${errors.length} Fehler in den Sprachdateien.`);
  process.exit(1);
}
console.log(`${Object.keys(de).length} Schlüssel, Deutsch und Englisch vollständig.`);

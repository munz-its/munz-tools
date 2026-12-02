// SPDX-License-Identifier: GPL-3.0-only
// Lizenzen der Fremdbibliotheken, die in Munz SSH ausgeliefert werden.
//
//   node scripts/third-party.mjs          schreibt src/settings/third-party.json (Info-Seite)
//   node scripts/third-party.mjs --check  prüft nur die Lizenzen und meldet unpassende
//
// Erfasst werden die npm-Pakete ohne Entwicklungswerkzeuge und die Rust-Crates, die in die
// Windows-Fassung eingebaut werden. Lizenztexte kommen aus den LICENSE-, COPYING- und
// NOTICE-Dateien der Pakete, gleiche Texte nur einmal.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const check = process.argv.includes("--check");

/** Mit GPL-3.0-only vereinbar. Ausdrücke mit OR reichen, wenn eine Seite passt. */
const ALLOWED = new Set([
  "MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "CC0-1.0", "Unlicense",
  "BSL-1.0", "Unicode-3.0", "Unicode-DFS-2016", "MPL-2.0", "OFL-1.1", "CDLA-Permissive-2.0", "GPL-3.0-only",
  "GPL-3.0-or-later", "LGPL-3.0-or-later", "LGPL-2.1-or-later", "Apache-2.0 WITH LLVM-exception", "BlueOak-1.0.0",
]);

function allowed(expr) {
  if (!expr) return false;
  const e = expr.replace(/[()]/g, "").replace(/\//g, " OR ").trim();
  return e.split(/\s+OR\s+/).some((alt) =>
    alt.split(/\s+AND\s+/).every((p) => ALLOWED.has(p.trim()) || ALLOWED.has(p.trim().replace(/\+$/, "-or-later"))),
  );
}

const texts = new Map();
function textsIn(dir) {
  if (!dir || !existsSync(dir)) return [];
  const ids = [];
  for (const f of readdirSync(dir).sort()) {
    if (!/^(licen[cs]e|copying|notice|copyright)/i.test(f)) continue;
    const p = join(dir, f);
    if (!statSync(p).isFile()) continue;
    const text = readFileSync(p, "utf8").replace(/\r\n/g, "\n").trim();
    if (!text) continue;
    const id = createHash("sha256").update(text).digest("hex").slice(0, 12);
    texts.set(id, text);
    ids.push(id);
  }
  return ids;
}

// ---------------------------------------------------------------- npm
const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8"));
const npm = [];
for (const [path, p] of Object.entries(lock.packages)) {
  if (!path || p.dev || p.devOptional) continue;
  const dir = join(root, path);
  let pj = {};
  try {
    pj = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  } catch {
    /* optionale Pakete für andere Systeme */
  }
  const name = path.replace(/^.*node_modules\//, "");
  if (p.os && !p.os.includes("win32")) continue;
  npm.push({
    n: name,
    v: p.version,
    l: p.license ?? pj.license ?? "",
    s: "npm",
    u: typeof pj.repository === "string" ? pj.repository : pj.repository?.url ?? pj.homepage ?? "",
    t: textsIn(dir),
  });
}

// ---------------------------------------------------------------- Rust
const meta = JSON.parse(
  execFileSync(
    "cargo",
    ["metadata", "--format-version", "1", "--locked", "--manifest-path", join(root, "src-tauri", "Cargo.toml"), "--filter-platform", "x86_64-pc-windows-msvc"],
    { maxBuffer: 256 * 1024 * 1024, encoding: "utf8" },
  ),
);
const byId = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const seen = new Set();
const stack = [meta.resolve.root];
while (stack.length) {
  const id = stack.pop();
  if (seen.has(id)) continue;
  seen.add(id);
  for (const d of nodes.get(id)?.deps ?? []) {
    // Nur was in die exe kommt: normale Abhängigkeiten, keine Build- und Test-Werkzeuge
    if (d.dep_kinds.some((k) => k.kind === null)) stack.push(d.pkg);
  }
}
const rust = [];
for (const id of seen) {
  if (id === meta.resolve.root) continue;
  const p = byId.get(id);
  rust.push({ n: p.name, v: p.version, l: p.license ?? (p.license_file ? "siehe Lizenztext" : ""), s: "cargo", u: p.repository ?? "", t: textsIn(dirname(p.manifest_path)) });
}

const all = [...npm, ...rust].sort((a, b) => a.n.localeCompare(b.n) || a.v.localeCompare(b.v));
const bad = all.filter((p) => !allowed(p.l));

if (check) {
  if (bad.length) {
    console.error("Lizenzen prüfen (nicht in der Liste erlaubter Lizenzen):");
    for (const p of bad) console.error(`  ${p.s} ${p.n} ${p.v}: ${p.l || "keine Angabe"}`);
    process.exit(1);
  }
  console.log(`${all.length} Pakete geprüft, alle Lizenzen passen zu GPL-3.0-only.`);
  process.exit(0);
}

const used = new Set(all.flatMap((p) => p.t));
const out = {
  packages: all,
  texts: Object.fromEntries([...texts].filter(([id]) => used.has(id)).sort()),
};
writeFileSync(join(root, "src", "settings", "third-party.json"), JSON.stringify(out) + "\n");
console.log(`${all.length} Pakete, ${used.size} Lizenztexte geschrieben.${bad.length ? ` ${bad.length} ohne passende Lizenz, bitte --check ausführen.` : ""}`);

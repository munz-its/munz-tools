// SPDX-License-Identifier: GPL-3.0-only
// End-to-End-Test Phase 5: Export und Import (Passwort, Inhalt, doppelte Einträge, leerer Tresor).
import * as w from "./wd.mjs";
import fs from "node:fs";
import { execSync } from "node:child_process";

const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const DATA = `${process.env.HOME}/.local/share/de.munzits.munzssh`;
const FILE = "/tmp/munz-e2e-export.munzssh";
const log = (...a) => console.log("•", ...a);
const X = (n) => execSync(`DISPLAY=:99 import -window root ${new URL(`./shots/${n}.png`, import.meta.url).pathname}`);
const setVal = (css, v) =>
  w.js(
    `const i=document.querySelector(arguments[0]); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(i,String(arguments[1])); i.dispatchEvent(new Event('input',{bubbles:true}));`,
    [css, v],
  );
const clickBtn = (text, scope = "") =>
  w.js(
    `const b=[...document.querySelectorAll(arguments[1]+' button')].find(b=>b.textContent.trim().includes(arguments[0])); if(!b) throw new Error('Knopf fehlt: '+arguments[0]); b.click();`,
    [text, scope],
  );

async function setup() {
  await w.findText("Tresor einrichten", "h1");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");
}

async function addServer(addr, name, pw) {
  await w.jsClick("[data-action=new-server]");
  await w.type(await w.find("#f-host"), addr);
  await w.clickCss("#f-name");
  await setVal("#f-name", name);
  await w.type(await w.find("#f-pw"), pw);
  await clickBtn("Nur anlegen", ".drawer-foot");
  await w.waitFor("return !document.querySelector('.drawer')");
}

async function openImport(pw) {
  await w.js(`window.__munzTestPath = arguments[0]`, [FILE]);
  await w.jsClick("[data-nav=settings]");
  await w.jsClick("[data-page=backup]");
  await w.jsClick("[data-action=open-import]");
  await w.find("#im-pw");
  await setVal("#im-pw", pw);
  await w.jsClick("[data-action=import-open]");
}

execSync(`rm -f ${FILE}`);
execSync(`mv ${DATA} /tmp/olddata-bk-${Date.now()} 2>/dev/null || true`);

await w.start(APP);
try {
  await setup();
  await addServer("root@web.example.de", "Web", "pw-web");
  await addServer("deploy@api.example.de:2200", "API", "pw-api");

  // 1. Export mit Passwort-Prüfung
  await w.jsClick("[data-nav=settings]");
  await w.jsClick("[data-page=backup]");
  await w.jsClick("[data-action=open-export]");
  await w.find("#ex-pw");
  await w.waitFor("return /2/.test(document.querySelector('[data-field=ex-servers]').closest('label').textContent)");
  await setVal("#ex-pw", "kurz");
  await w.findText("Noch 8 Zeichen", "*");
  // Befund M3: lange, aber schwache Passwörter gelten als zu schwach
  await setVal("#ex-pw", "passwort-ganz-lang");
  await w.findText("Zu schwach", "*");
  log("Schwaches Export-Passwort erkannt: ok");
  await setVal("#ex-pw", "Gruene-Wiese-2026!");
  await setVal("#ex-pw2", "export-passwort-2");
  await w.findText("Stimmt noch nicht überein.", "*");
  await setVal("#ex-pw2", "Gruene-Wiese-2026!");
  await w.js(`window.__munzTestPath = arguments[0]`, [FILE]);
  await w.sleep(200);
  X("88-export");
  await w.jsClick("[data-action=do-export]");
  await w.findText("Export gespeichert", "*", 20000);
  const raw = fs.readFileSync(FILE, "utf8");
  const env = JSON.parse(raw);
  if (env.format !== "mits-ssh-export") throw new Error("Format falsch");
  if (raw.includes("pw-web") || raw.includes("web.example.de")) throw new Error("Klartext in der Datei");
  log("Export: Datei verschlüsselt, keine Klartexte: ok");

  // 2. Falsches Passwort
  await openImport("falsches-passwort");
  await w.findText("Das Passwort stimmt nicht.", "*", 20000);
  log("Falsches Passwort wird abgelehnt: ok");
  await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
  await w.waitFor("return !document.querySelector('.drawer')");

  // 3. Gleiche Datei in denselben Tresor: alles schon da, nichts doppelt
  await openImport("Gruene-Wiese-2026!");
  await w.findText("2, davon 2 schon da", "*", 20000);
  if (await w.js("return !!document.querySelector('[data-dup]')")) throw new Error("Unnötige Rückfrage");
  await w.jsClick("[data-action=import-apply]");
  await w.find("[data-action=import-close]", 10000);
  const counts = await w.js("return [...document.querySelectorAll('.bk-result b')].map(b=>b.textContent)");
  if (counts[0] !== "0") throw new Error("Doppelt importiert: " + counts);
  await w.jsClick("[data-action=import-close]");
  await w.waitFor("return !document.querySelector('.drawer')");
  log("Erneuter Import ohne Doppelte: ok", counts.join("/"));

  // 4. Server lokal umbenannt: Rückfrage, beide behalten
  await w.jsClick("[data-nav=hosts]");
  await w.js(`const r=[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Web')); r.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,clientX:300,clientY:200}))`);
  await w.find(".menu");
  await clickBtn("Bearbeiten", ".menu");
  await w.find("#f-name");
  await setVal("#f-name", "Web lokal");
  await clickBtn("Speichern", ".drawer-foot");
  await w.waitFor("return !document.querySelector('.drawer')");
  await openImport("Gruene-Wiese-2026!");
  await w.find("[data-dup]", 20000);
  await w.sleep(300);
  X("89-import-preview");
  const dupKey = await w.js("return document.querySelector('[data-dup]').dataset.dup");
  await w.pick(`[data-field='dup-${dupKey}']`, "Beide behalten");
  await w.jsClick("[data-action=import-apply]");
  await w.find("[data-action=import-close]", 10000);
  await w.jsClick("[data-action=import-close]");
  await w.jsClick("[data-nav=hosts]");
  await w.waitFor("return [...document.querySelectorAll('[data-server]')].some(r=>r.textContent.includes('Web (Import)'))");
  log("Unterschied wird gefragt, beide behalten: ok");

  // 5. Neuer PC: leerer Tresor, alles kommt an
  await w.stop();
  execSync(`mv ${DATA} /tmp/olddata-bk2-${Date.now()}`);
  await w.start(APP);
  await setup();
  await openImport("Gruene-Wiese-2026!");
  await w.findText("Einstellungen übernehmen", "*", 20000);
  await w.jsClick("[data-field=im-settings]");
  await w.jsClick("[data-action=import-apply]");
  await w.find("[data-action=import-close]", 10000);
  X("89b-import-done");
  await w.jsClick("[data-action=import-close]");
  await w.jsClick("[data-nav=hosts]");
  await w.waitFor("return document.querySelectorAll('[data-server]').length === 2");
  log("Import in leeren Tresor: ok");
  log("FERTIG");
} catch (e) {
  console.error("FEHLER:", e.message);
  try {
    X("zz-error");
  } catch {}
  process.exitCode = 1;
} finally {
  await w.stop().catch(() => {});
}

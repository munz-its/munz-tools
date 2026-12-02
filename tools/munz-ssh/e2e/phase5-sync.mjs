// SPDX-License-Identifier: GPL-3.0-only
// End-to-End-Test Phase 5: Ordner-Sync (anlegen, abgleichen, prüfen, automatisch, Knopf im SFTP).
// Startet mit leerem Datenordner.
import * as w from "./wd.mjs";
import fs from "node:fs";
import { execSync } from "node:child_process";

const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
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
const until = async (fn, ms = 15000, what = "Bedingung") => {
  for (let t = 0; t < ms; t += 200) {
    if (fn()) return;
    await w.sleep(200);
  }
  throw new Error("Zeitüberschreitung: " + what);
};

const L = "/tmp/munz-e2e-sync/lokal";
const R = "/home/tester/e2e-sync";
execSync(`rm -rf /tmp/munz-e2e-sync ${R}; mkdir -p ${L}/src ${L}/node_modules ${R}/docs && chown -R tester ${R}`);
fs.writeFileSync(`${L}/index.js`, "console.log(1)\n");
fs.writeFileSync(`${L}/src/app.js`, "app\n");
fs.writeFileSync(`${L}/node_modules/x.js`, "x\n");
fs.writeFileSync(`${L}/debug.log`, "log\n");
execSync(`su tester -s /bin/sh -c "printf 'Server-Doku\\n' > ${R}/docs/readme.md"`);
fs.mkdirSync(new URL("./shots", import.meta.url).pathname, { recursive: true });

await w.start(APP);
try {
  await w.findText("Tresor einrichten", "h1");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");

  await w.jsClick("[data-action=new-server]");
  await w.type(await w.find("#f-host"), "tester@127.0.0.1:2222");
  await w.clickCss("#f-name");
  await w.type(await w.find("#f-name"), "Test-Server");
  await w.type(await w.find("#f-pw"), "Geheim-123!");
  await clickBtn("Nur anlegen", ".drawer-foot");
  await w.waitFor("return !document.querySelector('.drawer')");

  // 1. Sync anlegen und ersten Abgleich starten
  await w.jsClick("[data-nav=sync]");
  await w.findText("Noch kein Sync", "h3");
  await w.jsClick("[data-action=new-sync]");
  await w.find("#y-local");
  await setVal("#y-name", "Web-App");
  await setVal("#y-local", L);
  await setVal("#y-remote", R);
  await w.sleep(200);
  X("85-sync-editor");
  await w.jsClick("[data-action=save-sync]");
  await w.findText("Erste Verbindung zu 127.0.0.1:2222", "h2", 15000);
  await w.clickText("Vertrauen und verbinden");
  await w.waitFor("return /Abgeglichen/.test(document.querySelector('[data-sync]')?.textContent ?? '')", 20000);
  if (fs.readFileSync(`${R}/src/app.js`, "utf8") !== "app\n") throw new Error("src/app.js fehlt auf dem Server");
  if (fs.readFileSync(`${L}/docs/readme.md`, "utf8") !== "Server-Doku\n") throw new Error("docs/readme.md fehlt lokal");
  if (fs.existsSync(`${R}/node_modules`) || fs.existsSync(`${R}/debug.log`)) throw new Error("Ausnahmen wurden mit abgeglichen");
  log("Erster Abgleich in beide Richtungen, Ausnahmen bleiben weg: ok");

  // 2. Konflikt und Löschung prüfen
  fs.writeFileSync(`${L}/index.js`, "console.log('lokal')\n");
  execSync(`su tester -s /bin/sh -c "printf 'server fassung\\n' > ${R}/index.js"`);
  fs.rmSync(`${L}/src`, { recursive: true });
  await w.jsClick("[data-action=run-sync]");
  await w.find("[data-pending]", 20000);
  await w.waitFor("return document.querySelectorAll('[data-pending]').length === 2");
  await w.sleep(300);
  X("86-sync-resolve");
  await w.pick("[data-field='choice-c:index.js']", "Beide behalten");
  await w.jsClick("[data-action=apply-resolve]");
  await w.findText("1 Eintrag löschen?", "h2");
  await clickBtn("Löschen und anwenden", ".modal-foot");
  await w.waitFor("return !document.querySelector('[data-pending]')", 15000);
  if (fs.existsSync(`${R}/src`)) throw new Error("src wurde auf dem Server nicht gelöscht");
  if (fs.readFileSync(`${R}/index.js`, "utf8") !== "console.log('lokal')\n") throw new Error("index.js auf dem Server nicht die PC-Fassung");
  const copy = fs.readdirSync(L).find((n) => n.startsWith("index (Server "));
  if (!copy || fs.readFileSync(`${L}/${copy}`, "utf8") !== "server fassung\n") throw new Error("Kopie der Server-Fassung fehlt");
  log("Konflikt beide behalten und Ordner-Löschung: ok,", copy);

  // 3. Automatisch: lokale Änderung geht von selbst hoch
  await w.js(`document.querySelector('[data-sync] .grow').dispatchEvent(new MouseEvent('dblclick',{bubbles:true}))`);
  await w.find("#y-local");
  await w.jsClick("[data-action=sync-auto]");
  await w.jsClick("[data-action=save-sync]");
  await w.waitFor("return !document.querySelector('.drawer')");
  await w.waitFor("return /automatisch/.test(document.querySelector('[data-sync]').textContent)");
  await w.sleep(2500);
  fs.writeFileSync(`${L}/neu.txt`, "automatisch\n");
  await until(() => fs.existsSync(`${R}/neu.txt`) && fs.readFileSync(`${R}/neu.txt`, "utf8") === "automatisch\n", 20000, "neu.txt hochgeladen");
  log("Automatik: lokale Änderung nach wenigen Sekunden auf dem Server: ok");

  // 4. Automatik meldet Löschung als offenen Punkt
  fs.rmSync(`${L}/neu.txt`);
  await w.findText("1 offener Punkt", "button", 20000);
  if (!fs.existsSync(`${R}/neu.txt`)) throw new Error("Automatik hat ohne Rückfrage gelöscht");
  X("87-sync-list");
  log("Automatik löscht nicht von selbst, meldet offenen Punkt: ok");
  await w.jsClick("[data-action=resolve]");
  await w.find("[data-pending]");
  await w.pick("[data-field='choice-d:neu.txt']", "Wieder auf den PC holen");
  await w.jsClick("[data-action=apply-resolve]");
  await until(() => fs.existsSync(`${L}/neu.txt`), 15000, "neu.txt wiederhergestellt");
  log("Wiederherstellen: ok");
  await w.waitFor("return !document.querySelector('.drawer')", 8000);

  // 5. Knopf im SFTP-Fenster füllt beide Ordner vor
  await w.jsClick("[data-nav=hosts]");
  await w.js(`[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Test-Server')).querySelector('[data-action=files]').click()`);
  await w.waitFor("return !!document.querySelector('.fpanel[data-drop-side=remote] .frow')", 15000);
  await w.waitFor("return !document.querySelector('[data-action=sftp-sync]').disabled");
  const remotePath = await w.js("return document.querySelector('.fpanel[data-drop-side=remote] .fp-path').value");
  await w.jsClick("[data-action=sftp-sync]");
  await w.find("#y-remote");
  const pre = await w.js("return document.querySelector('#y-remote').value");
  if (pre !== remotePath) throw new Error(`Server-Ordner nicht vorbelegt: ${pre} statt ${remotePath}`);
  log("Sync-Knopf im SFTP füllt die Ordner vor: ok");
  await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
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

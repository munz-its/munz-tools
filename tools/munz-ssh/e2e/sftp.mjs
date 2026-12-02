// SPDX-License-Identifier: GPL-3.0-only
// End-to-End-Test Phase 2: SFTP-Tab in der echten App.
import * as w from "./wd.mjs";
import fs from "node:fs";
import crypto from "node:crypto";
import { execSync } from "node:child_process";

const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const LOCAL = "/tmp/e2e-local";
const log = (...a) => console.log("•", ...a);
const sha = (p) => crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex");

// Testdaten
fs.rmSync(LOCAL, { recursive: true, force: true });
fs.mkdirSync(`${LOCAL}/projekt/src`, { recursive: true });
fs.writeFileSync(`${LOCAL}/notiz.txt`, "Hallo Server\n");
fs.writeFileSync(`${LOCAL}/projekt/package.json`, '{ "name": "demo" }\n');
fs.writeFileSync(`${LOCAL}/projekt/src/app.js`, "console.log('hi');\n");
fs.writeFileSync(`${LOCAL}/gross.bin`, crypto.randomBytes(80 * 1024 * 1024));
fs.mkdirSync(`${LOCAL}/zurueck`, { recursive: true });
fs.writeFileSync("/tmp/fake-code.sh", "#!/bin/sh\nexit 0\n", { mode: 0o755 });
execSync("rm -rf /home/tester/e2e && mkdir -p /home/tester/e2e && chown tester:tester /home/tester/e2e");
execSync("printf 'PORT=3000\\n' > /home/tester/e2e/server.env && chown tester:tester /home/tester/e2e/server.env && chmod 600 /home/tester/e2e/server.env");

const setVal = (css, v) =>
  w.js(
    `const i=document.querySelector(arguments[0]); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(i,arguments[1]); i.dispatchEvent(new Event('input',{bubbles:true}));`,
    [css, v],
  );
const rrow = (name) => `[...document.querySelectorAll('.fpanel[data-drop-side=remote] .frow')].find(r=>r.textContent.includes(${JSON.stringify(name)}))`;

await w.start(APP);
try {
  // Einrichtung und Server
  await w.findText("Tresor einrichten", "h1");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");
  await w.jsClick("[data-action=new-server]");
  await w.find("#f-host");
  await w.type(await w.find("#f-host"), "tester@127.0.0.1:2222");
  await w.clickCss("#f-name");
  await w.type(await w.find("#f-name"), "Test-Server");
  await w.type(await w.find("#f-pw"), "Geheim-123!");
  await w.type(await w.find("#f-sftp"), "/home/tester/e2e");
  await w.js(`[...document.querySelectorAll('.drawer-foot button')].find(b=>b.textContent.includes('Nur anlegen')).click()`);
  await w.waitFor("return !document.querySelector('.drawer')");

  // VS Code durch ein Testskript ersetzen
  await w.jsClick("[data-nav=settings]");
  await w.jsClick("[data-page=files]");
  await w.type(await w.find("#s-code"), "/tmp/fake-code.sh");
  await w.js("document.querySelector('#s-code').blur()");
  await w.sleep(400);
  await w.jsClick("[data-nav=hosts]");

  // SFTP-Tab öffnen
  await w.js(`[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Test-Server')).querySelector('[data-action=files]').click()`);
  await w.findText("Erste Verbindung zu 127.0.0.1:2222", "h2");
  await w.clickText("Vertrauen und verbinden");
  await w.waitFor(`return !!${rrow("server.env")}`, 15000);
  const remotePath = await w.js("return document.querySelectorAll('.fp-path')[1].value");
  log("Startordner Server:", remotePath);

  // Lokale Spalte auf Testordner
  const lp = await w.find(".fpanel[data-drop-side=local] .fp-path");
  await w.click(lp);
  await setVal(".fpanel[data-drop-side=local] .fp-path", "");
  await w.type(lp, `${LOCAL}\uE007`);
  await w.waitFor("return [...document.querySelectorAll('.fpanel[data-drop-side=local] .frow')].some(r=>r.textContent.includes('gross.bin'))");
  await w.sleep(300);
  await w.shot("31-sftp");

  // Alles markieren (ohne den Ordner zurueck) und hochladen
  const llist = await w.find(".fpanel[data-drop-side=local] .fp-list");
  await w.click(llist);
  await w.type(llist, "a");
  await w.js(`const r=[...document.querySelectorAll('.fpanel[data-drop-side=local] .frow')].find(r=>r.textContent.includes('zurueck')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,ctrlKey:true,button:0}));`);
  await w.sleep(150);
  await w.js(`document.querySelector('.fpanel[data-drop-side=local] .fp-go').click()`);
  await w.findText("übertragen", "h2");
  await w.sleep(200);
  await w.shot("32-folder-dialog");
  await w.jsClick("[data-action=recursive]");
  await w.waitFor("return !!document.querySelector('.xrow')", 10000);
  await w.sleep(700);
  await w.shot("33-transfer-running");
  await w.waitFor("return document.querySelector('.xfer-toggle')?.textContent.includes('fertig')", 60000);
  await w.sleep(600);
  await w.shot("34-transfer-done");
  const big = await w.js("return [...document.querySelectorAll('.xrow')].find(r=>r.textContent.includes('gross.bin'))?.textContent");
  log("Zeile gross.bin:", big);
  const remoteSha = execSync("sha256sum /home/tester/e2e/gross.bin").toString().split(" ")[0];
  if (remoteSha !== sha(`${LOCAL}/gross.bin`)) throw new Error("Prüfsumme auf dem Server falsch");
  if (!fs.existsSync("/home/tester/e2e/projekt/src/app.js")) throw new Error("Unterordner fehlt");
  log("Upload 80 MB + Ordner: ok, SHA-256 identisch");

  // Gleiche Auswahl nochmal: Konflikt-Dialog
  await w.js(`document.querySelector('.fpanel[data-drop-side=local] .fp-go').click()`);
  await w.find("[data-action=recursive]");
  await w.jsClick("[data-action=recursive]");
  await w.findText("existiert schon", "h2", 15000);
  await w.sleep(200);
  await w.shot("35-conflict");
  await w.clickCss(".modal .check input");
  await w.jsClick("[data-action=skip]");
  await w.sleep(800);
  log("Konflikt-Dialog: ok");

  // Rechte ändern über das Kontextmenü
  const envRow = await w.js(`return !![...document.querySelectorAll('.fpanel[data-drop-side=remote] .frow')].find(r=>r.textContent.includes('gross.bin'))`);
  if (!envRow) throw new Error("gross.bin fehlt in der Server-Spalte");
  await w.js(`const r=[...document.querySelectorAll('.fpanel[data-drop-side=remote] .frow')].find(r=>r.textContent.includes('notiz.txt')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:2})); r.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,clientX:900,clientY:200}));`);
  await w.find(".menu");
  await w.sleep(200);
  await w.shot("36-context-menu");
  await w.js(`[...document.querySelectorAll('.menu button')].find(b=>b.textContent.includes('Rechte')).click()`);
  await w.find("table.perm");
  await setVal(".modal input.octal", "750");
  await w.sleep(150);
  await w.shot("37-chmod");
  await w.clickText("Übernehmen");
  await w.sleep(600);
  const mode = execSync("stat -c %a /home/tester/e2e/notiz.txt").toString().trim();
  if (mode !== "750") throw new Error("chmod fehlgeschlagen: " + mode);
  log("chmod 750: ok");

  // Herunterladen per Ziehen: server.env in den lokalen Ordner "zurueck"
  const a = await w.centerOf("[...document.querySelectorAll('.fpanel[data-drop-side=remote] .frow')].find(r=>r.textContent.includes('server.env'))");
  const b = await w.centerOf("[...document.querySelectorAll('.fpanel[data-drop-side=local] .frow')].find(r=>r.textContent.includes('zurueck'))");
  await w.dragPoints(a, b);
  for (let i = 0; i < 50 && !fs.existsSync(`${LOCAL}/zurueck/server.env`); i++) await w.sleep(200);
  if (fs.readFileSync(`${LOCAL}/zurueck/server.env`, "utf8") !== "PORT=3000\n") throw new Error("Download per Ziehen fehlgeschlagen");
  log("Download per Ziehen in Ordner: ok");

  // Bearbeiten in "VS Code": Datei öffnen, lokal ändern, automatischer Upload
  await w.js(`const r=[...document.querySelectorAll('.fpanel[data-drop-side=remote] .frow')].find(r=>r.textContent.includes('server.env')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}));`);
  const rlist = await w.find(".fpanel[data-drop-side=remote] .fp-list");
  await w.type(rlist, ""); // F4
  const editRoot = "/tmp/munz-ssh-edit";
  let found = "";
  for (let i = 0; i < 50 && !found; i++) {
    found = execSync(`find ${editRoot} -name server.env 2>/dev/null || true`).toString().trim().split("\n")[0];
    if (!found) await w.sleep(200);
  }
  log("Temp-Kopie:", found);
  fs.writeFileSync(found, "PORT=4000\n");
  await w.findText("server.env hochgeladen", "span", 15000);
  const remoteNow = fs.readFileSync("/home/tester/e2e/server.env", "utf8");
  const remoteMode = execSync("stat -c %a /home/tester/e2e/server.env").toString().trim();
  if (remoteNow !== "PORT=4000\n" || remoteMode !== "600") throw new Error(`Upload aus VS Code falsch: ${remoteNow} ${remoteMode}`);
  log("VS-Code-Bearbeitung: automatischer Upload ok, Rechte 600 erhalten");
  await w.sleep(400);
  await w.shot("38-edit-uploaded");

  // Inline: neuer Ordner und umbenennen
  await w.click(rlist);
  await w.type(rlist, "\uE037"); // F7
  await w.type(await w.find(".fpanel[data-drop-side=remote] .frow.new input"), "neuer-ordner\uE007");
  for (let i = 0; i < 40 && !fs.existsSync("/home/tester/e2e/neuer-ordner"); i++) await w.sleep(150);
  if (!fs.existsSync("/home/tester/e2e/neuer-ordner")) throw new Error("Neuer Ordner fehlt");
  await w.sleep(300);
  await w.type(rlist, "\uE032"); // F2
  const ren = await w.find(".fpanel[data-drop-side=remote] .frow input");
  await w.sleep(150);
  await w.shot("39-inline-rename");
  await w.js("document.querySelector('.fpanel[data-drop-side=remote] .frow input').select()");
  await w.type(ren, "umbenannt\uE007");
  for (let i = 0; i < 40 && !fs.existsSync("/home/tester/e2e/umbenannt"); i++) await w.sleep(150);
  if (!fs.existsSync("/home/tester/e2e/umbenannt")) throw new Error("Umbenennen fehlgeschlagen");
  log("Neuer Ordner und Umbenennen direkt in der Liste: ok");

  // Tab schließen: Temp-Kopien weg
  await w.js(`document.querySelector('.tab.on .x').click()`);
  await w.sleep(800);
  if (fs.existsSync(found)) throw new Error("Temp-Kopie nach dem Schließen noch da");
  log("Aufräumen beim Schließen: ok");
  log("FERTIG");
} catch (e) {
  console.error("FEHLER:", e.message);
  try {
    await w.shot("zz-error");
  } catch {}
  process.exitCode = 1;
} finally {
  await w.stop().catch(() => {});
}

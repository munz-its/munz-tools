// SPDX-License-Identifier: GPL-3.0-only
// End-to-End-Test Phase 3: Split-View, Suche, Mitschnitt, Broadcast, Snippets.
// Startet mit leerem Datenordner.
import * as w from "./wd.mjs";
import fs from "node:fs";
import { execSync } from "node:child_process";

const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const log = (...a) => console.log("•", ...a);
const setVal = (css, v) =>
  w.js(
    `const i=document.querySelector(arguments[0]); const p=i instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(p,'value').set.call(i,arguments[1]); i.dispatchEvent(new Event('input',{bubbles:true}));`,
    [css, v],
  );
const clickBtn = (text, scope = "") =>
  w.js(
    `const b=[...document.querySelectorAll(arguments[1]+' button')].find(b=>b.textContent.trim().includes(arguments[0])); if(!b) throw new Error('Knopf fehlt: '+arguments[0]); b.click();`,
    [text, scope],
  );
const typeInFocus = async (text) => w.type(await w.find(".term-view.visible .tpane.focus .xterm-helper-textarea"), text);

execSync("rm -f /home/tester/bc.txt /home/tester/sn-*.txt");
fs.mkdirSync(new URL("./shots", import.meta.url).pathname, { recursive: true });

await w.start(APP);
try {
  // Einrichtung und zwei Server (gleicher Testserver unter zwei Namen)
  await w.findText("Tresor einrichten", "h1");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");
  for (const name of ["Test-Server", "Test-Server B"]) {
    await w.jsClick("[data-action=new-server]");
    await w.find("#f-host");
    await w.type(await w.find("#f-host"), "tester@127.0.0.1:2222");
    await w.clickCss("#f-name");
    await w.type(await w.find("#f-name"), name);
    await w.type(await w.find("#f-pw"), "Geheim-123!");
    await clickBtn("Nur anlegen", ".drawer-foot");
    await w.waitFor("return !document.querySelector('.drawer')");
  }

  // Terminal und Host-Key
  await w.js(`[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Test-Server')).querySelector('[data-action=terminal]').click()`);
  await w.findText("Erste Verbindung zu 127.0.0.1:2222", "h2");
  await w.clickText("Vertrauen und verbinden");
  await w.waitFor("return !!document.querySelector('.tab.on .dot.ok')", 15000);
  await w.sleep(500);

  // 1. Split-View: rechts teilen per Tastatur (gleicher Server)
  await typeInFocus("\uE00A\uE008+\uE000");
  await w.waitFor("return document.querySelectorAll('.term-view.visible [data-pane]').length === 2", 5000);
  await w.waitFor("return document.querySelectorAll('.term-view.visible .tpane-head .dot.ok').length === 2", 15000);
  log("Rechts teilen mit Alt+Umschalt+Plus: ok");

  // 2. Unten teilen mit anderem Server über Strg+K
  await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true,bubbles:true}))`);
  await w.type(await w.find(".palette input"), "unten teilen\uE007");
  await w.find(".palette input[placeholder*='unten']");
  await w.sleep(150);
  await w.type(await w.find(".palette input"), "Server B\uE007");
  await w.waitFor("return document.querySelectorAll('.term-view.visible [data-pane]').length === 3", 5000);
  await w.waitFor("return document.querySelectorAll('.term-view.visible .tpane-head .dot.ok').length === 3", 15000);
  const titles = await w.js("return [...document.querySelectorAll('.term-view.visible .tpane-head .tt')].map(e=>e.textContent)");
  log("Unten teilen mit anderem Server: ok,", titles.join(" | "));

  // 3. Bereich wechseln mit Alt+Pfeil
  const before = await w.js("return document.querySelector('.term-view.visible .tpane.focus .tt').textContent");
  await typeInFocus("\uE00A\uE012\uE000"); // Alt+Links
  await w.sleep(250);
  const after = await w.js("return document.querySelector('.term-view.visible .tpane.focus .tt').textContent");
  log(`Alt+Links: ${before} -> ${after}`);
  if (before === after) throw new Error("Fokus hat sich nicht bewegt");
  await typeInFocus("ls -la /etc | head -20; echo suche-hier-wort; echo noch-ein-wort\n");
  await w.sleep(800);
  await w.shot("50-split");

  // 4. Suche im Terminal
  await typeInFocus("\uE009\uE008f\uE000");
  await w.find(".tsearch input");
  await w.type(await w.find(".tsearch input"), "wort");
  await w.sleep(400);
  const cnt = await w.js("return document.querySelector('.tsearch .cnt').textContent");
  log("Suche nach 'wort':", cnt);
  if (!/von [2-9]/.test(cnt)) throw new Error("Suche findet zu wenig: " + cnt);
  await w.type(await w.find(".tsearch input"), "\uE007");
  await w.sleep(200);
  await w.shot("51-search");
  await w.type(await w.find(".tsearch input"), "\uE00C");
  await w.waitFor("return !document.querySelector('.tsearch')");

  // 5. Mitschnitt
  await w.jsClick(".term-view.visible [data-action=log]");
  await w.waitFor("return document.querySelector('.term-view.visible [data-action=log]').textContent.includes('Mitschnitt 0:')");
  const logPath = await w.js("return document.querySelector('.term-view.visible [data-action=log]').dataset.tip.replace('Mitschnitt beenden. Datei: ','')");
  await typeInFocus("printf '\\033[1;32mgruen\\033[0m und normal\\n'; printf 'gr\\303\\274ne-zeile-im-log\\n'\n");
  await w.sleep(800);
  await w.shot("52-log");
  await w.jsClick(".term-view.visible [data-action=log]");
  await w.waitFor("return !!document.querySelector('.term-view.visible .sb-link')");
  const logText = fs.readFileSync(logPath, "utf8");
  if (!/\[\d\d:\d\d:\d\d\] gruen und normal/.test(logText)) throw new Error("Mitschnitt ohne erwartete Zeile:\n" + logText);
  if (logText.includes("\x1b")) throw new Error("Mitschnitt enthält Steuerzeichen");
  if (!logText.includes("grüne-zeile-im-log")) throw new Error("Umlaute fehlen im Mitschnitt");
  log("Mitschnitt ohne Farbcodes mit Uhrzeit:", logPath);

  // 6. Broadcast an alle drei Bereiche mit Rückfrage
  await w.jsClick(".term-view.visible [data-action=broadcast]");
  await w.find(".bcast input");
  await w.type(await w.find(".bcast input"), "echo broadcast-$$ >> /home/tester/bc.txt\uE007");
  await w.findText("Befehl an 3 Terminals senden?", "h2");
  await w.sleep(200);
  await w.shot("53-broadcast-confirm");
  await clickBtn("Senden", ".modal-foot");
  for (let i = 0; i < 30 && !(fs.existsSync("/home/tester/bc.txt") && fs.readFileSync("/home/tester/bc.txt", "utf8").trim().split("\n").length >= 3); i++) await w.sleep(200);
  const bcLines = fs.readFileSync("/home/tester/bc.txt", "utf8").trim().split("\n");
  if (bcLines.length !== 3 || new Set(bcLines).size !== 3) throw new Error("Broadcast kam nicht in 3 Shells an: " + bcLines);
  log("Broadcast an 3 Terminals mit Bestätigung: ok");
  await w.sleep(300);
  await w.shot("54-broadcast");
  await w.type(await w.find(".bcast input"), "\uE00C");

  // 7. Snippet anlegen
  await w.jsClick(".tab.home");
  await w.jsClick("[data-nav=snippets]");
  await w.jsClick("[data-action=new-snippet]");
  await w.find("#sn-cmd");
  await setVal("#sn-cmd", 'echo "deploy {{app:api}} auf {{server}}" >> /home/tester/sn-{{app}}.txt; echo fertig-{{app}}');
  await w.type(await w.find("#sn-name"), "Deploy-Notiz");
  await w.sleep(250);
  await w.shot("55-snippet-editor");
  await w.jsClick("[data-action=save-snippet]");
  await w.waitFor("return !document.querySelector('.drawer')");
  await w.findText("Deploy-Notiz", "div");

  // 8. Auf zwei Servern im Hintergrund, mit Rückfrage
  await w.jsClick("[data-action=run-snippet]");
  await w.find("#var-app");
  await setVal("#var-app", "web");
  await w.js(`[...document.querySelectorAll('.cl-row input')].forEach(i=>{ if(!i.checked) i.click(); })`);
  await w.sleep(200);
  await w.shot("56-snippet-run");
  await w.jsClick("[data-action=start-snippet]");
  await w.findText("Snippet auf 2 Servern ausführen?", "h2");
  await w.sleep(200);
  await w.shot("57-snippet-confirm");
  await clickBtn("Ausführen", ".modal-foot");
  await w.waitFor("return document.querySelectorAll('.res.ok').length === 2", 20000);
  await w.sleep(300);
  await w.shot("58-snippet-results");
  const sn = fs.readFileSync("/home/tester/sn-web.txt", "utf8").trim().split("\n");
  if (sn.length !== 2 || !sn.some((l) => l.includes("Test-Server B"))) throw new Error("Snippet-Ergebnis falsch: " + sn);
  log("Snippet auf 2 Servern im Hintergrund:", sn.join(" | "));
  await clickBtn("Schließen", ".drawer-foot");

  // 9. Snippet aus dem Terminal, Wert vorbelegt
  await w.js(`document.querySelector('.tab:not(.home)').dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}))`);
  await w.waitFor("return !!document.querySelector('.term-view.visible')");
  await w.jsClick(".term-view.visible [data-action=snippets]");
  await w.find(".palette input[placeholder^='Snippet']");
  await w.sleep(200);
  await w.shot("59-snippet-palette");
  await w.type(await w.find(".palette input"), "\uE007");
  await w.find("#var-app");
  const pre = await w.js("return document.querySelector('#var-app').value");
  if (pre !== "web") throw new Error("Wert nicht vorbelegt: " + pre);
  // Vorausgewählt sind alle Bereiche dieses Tabs (3), also mit Rückfrage
  const pre9 = await w.js("return document.querySelectorAll('.drawer .checklist input:checked').length");
  await w.sleep(150);
  await w.shot("59b-snippet-split-targets");
  await w.jsClick("[data-action=start-snippet]");
  await w.findText(`Snippet in ${pre9} Terminals ausführen?`, "h2");
  await clickBtn("Ausführen", ".modal-foot");
  for (let i = 0; i < 30 && fs.readFileSync("/home/tester/sn-web.txt", "utf8").trim().split("\n").length < 2 + pre9; i++) await w.sleep(200);
  if (fs.readFileSync("/home/tester/sn-web.txt", "utf8").trim().split("\n").length !== 2 + pre9) throw new Error("Snippet im Split-View lief nicht überall");
  const base = 2 + pre9;
  log(`Snippet im Split-View in ${pre9} Bereichen, Wert vorbelegt: ok`);

  // 10. Bereich schließen
  await typeInFocus("\uE009\uE008w\uE000");
  await w.findText("Bereich schließen?", "h2");
  await clickBtn("Schließen", ".modal-foot");
  await w.waitFor("return document.querySelectorAll('.term-view.visible [data-pane]').length === 2");
  log("Bereich schließen: ok");
  await w.sleep(400);

  // 10b. Snippet aus einem zweiten Tab in Terminals mehrerer Tabs
  await w.js(`document.querySelector('.tab.home').dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}))`);
  await w.jsClick("[data-nav=hosts]");
  await w.js(`[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Test-Server B')).querySelector('[data-action=terminal]').click()`);
  await w.waitFor("return document.querySelectorAll('.tab .dot.ok').length >= 2", 15000);
  await w.sleep(600);
  await w.jsClick(".term-view.visible [data-action=snippets]");
  await w.find(".palette input[placeholder^='Snippet']");
  await w.sleep(150);
  await w.type(await w.find(".palette input"), "\uE007");
  await w.find(".drawer .checklist");
  const nt = await w.js("return document.querySelectorAll('.drawer .checklist .cl-row').length");
  await clickBtn("Alle", ".drawer .cl-head");
  await w.sleep(200);
  await w.shot("61-snippet-terminals");
  await w.jsClick("[data-action=start-snippet]");
  await w.findText(`Snippet in ${nt} Terminals ausführen?`, "h2");
  await clickBtn("Ausführen", ".modal-foot");
  for (let i = 0; i < 30 && fs.readFileSync("/home/tester/sn-web.txt", "utf8").trim().split("\n").length < base + nt; i++) await w.sleep(200);
  const total = fs.readFileSync("/home/tester/sn-web.txt", "utf8").trim().split("\n").length;
  if (total !== base + nt) throw new Error(`Snippet lief nicht in allen Terminals: ${total - base} von ${nt}`);
  log(`Snippet in ${nt} Terminals über 2 Tabs: ok`);

  // 11. Split-View in allen Designs
  for (const d of ["werkbank", "leitstand", "basalt"]) {
    await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true,bubbles:true}))`);
    await w.type(await w.find(".palette input"), `design ${d}`);
    await w.sleep(150);
    await w.type(await w.find(".palette input"), "\uE007");
    await w.waitFor(`return !!document.querySelector('.app.${d}')`);
    await w.sleep(500);
    await w.shot(`60-split-${d}`);
  }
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

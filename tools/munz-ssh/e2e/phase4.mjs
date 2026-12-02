// SPDX-License-Identifier: GPL-3.0-only
// End-to-End-Test Phase 4: Status-Übersicht, PM2-Aktionen, Logs, Tunnel (lokal, SOCKS, automatisch).
// Startet mit leerem Datenordner. Braucht die PM2-Attrappe: install -m 755 scripts/fake-pm2.sh /usr/local/bin/pm2
import * as w from "./wd.mjs";
import fs from "node:fs";
import net from "node:net";
import { execSync } from "node:child_process";

const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const log = (...a) => console.log("•", ...a);
const setVal = (css, v) =>
  w.js(
    `const i=document.querySelector(arguments[0]); const p=i instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(p,'value').set.call(i,String(arguments[1])); i.dispatchEvent(new Event('input',{bubbles:true}));`,
    [css, v],
  );
const clickBtn = (text, scope = "") =>
  w.js(
    `const b=[...document.querySelectorAll(arguments[1]+' button')].find(b=>b.textContent.trim().includes(arguments[0])); if(!b) throw new Error('Knopf fehlt: '+arguments[0]); b.click();`,
    [text, scope],
  );
const tunState = (port) =>
  w.js(
    `const r=[...document.querySelectorAll('[data-tunnel]')].find(r=>r.textContent.includes('127.0.0.1:'+arguments[0])); return r ? r.querySelector('[data-state]').dataset.state : null;`,
    [port],
  );

/** Erste Zeile vom Port lesen, optional vorher SOCKS5-CONNECT zu host:port. */
function banner(port, socksTo) {
  return new Promise((resolve, reject) => {
    const s = net.connect(port, "127.0.0.1");
    let stage = socksTo ? 0 : 2;
    let buf = Buffer.alloc(0);
    const t = setTimeout(() => (s.destroy(), reject(new Error("Zeitüberschreitung"))), 8000);
    s.on("connect", () => socksTo && s.write(Buffer.from([5, 1, 0])));
    s.on("data", (d) => {
      buf = Buffer.concat([buf, d]);
      if (stage === 0 && buf.length >= 2) {
        stage = 1;
        buf = buf.subarray(2);
        const [h, p] = socksTo;
        s.write(Buffer.concat([Buffer.from([5, 1, 0, 3, h.length]), Buffer.from(h), Buffer.from([p >> 8, p & 255])]));
      }
      if (stage === 1 && buf.length >= 10) {
        if (buf[1] !== 0) return (clearTimeout(t), s.destroy(), reject(new Error("SOCKS-Antwort " + buf[1])));
        stage = 2;
        buf = buf.subarray(10);
      }
      if (stage === 2 && buf.includes(10)) {
        clearTimeout(t);
        s.destroy();
        resolve(buf.toString().split("\n")[0].trim());
      }
    });
    s.on("error", (e) => (clearTimeout(t), reject(e)));
  });
}

execSync("rm -rf /tmp/fakepm2");
fs.mkdirSync(new URL("./shots", import.meta.url).pathname, { recursive: true });
const blocker = net.createServer().listen(13333, "127.0.0.1");

await w.start(APP);
try {
  await w.findText("Tresor einrichten", "h1");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");

  // 1. Server mit Status, Dienst und automatischem Tunnel anlegen
  await w.jsClick("[data-action=new-server]");
  await w.type(await w.find("#f-host"), "tester@127.0.0.1:2222");
  await w.clickCss("#f-name");
  await w.type(await w.find("#f-name"), "Test-Server");
  await w.type(await w.find("#f-pw"), "Geheim-123!");
  await w.jsClick("[data-field=status-enabled]");
  await w.type(await w.find("#f-units"), "ssh");
  await w.find(".unit-chips .chip");
  await w.jsClick("[data-action=add-tunnel]");
  await w.find(".tun-card");
  await setVal(".tun-card input.grow", "SSH lokal");
  await setVal(".tun-card input[aria-label='Lokaler Port']", 12222);
  await setVal(".tun-card input[aria-label='Ziel-Port']", 2222);
  await w.sleep(100);
  await w.shot("70-editor-phase4");
  await clickBtn("Nur anlegen", ".drawer-foot");
  await w.waitFor("return !document.querySelector('.drawer')");
  log("Server mit Status, Dienst und Tunnel angelegt");

  // 2. Status-Übersicht: Host-Key bestätigen, Werte kommen
  await w.jsClick("[data-nav=status]");
  await w.findText("Erste Verbindung zu 127.0.0.1:2222", "h2", 15000);
  await w.clickText("Vertrauen und verbinden");
  await w.waitFor("return !!document.querySelector('[data-mon] .mon-bar')", 15000);
  const cpu = await w.js("return document.querySelector('[data-mon] .mon-bar .v').textContent");
  log("Status-Zeile da, CPU", cpu);
  await w.sleep(400);
  await w.shot("71-status");

  // 3. Detail mit PM2
  await w.jsClick("[data-mon] .mon-row");
  await w.find("[data-item='pm2:api']");
  await w.sleep(300);
  await w.shot("72-status-detail");
  log("Detail mit PM2 offen");

  // 4. PM2 neu starten mit Rückfrage
  await w.jsClick("[data-item='pm2:api'] [data-act=restart]");
  await w.findText("api neu starten?", "h2");
  const code = await w.js("return document.querySelector('.modal .code-block').textContent");
  if (code !== "pm2 restart api") throw new Error("Befehl falsch: " + code);
  await w.shot("73-status-confirm");
  await clickBtn("Neu starten", ".modal-foot");
  await w.waitFor("return /Neu gestartet/.test(document.querySelector(\"[data-item='pm2:api'] .mon-done\")?.textContent ?? '')", 8000);
  log("PM2 neu starten: ok");

  // 5. Stoppen, nächste Abfrage zeigt Start-Knopf, dann starten
  await w.jsClick("[data-item='pm2:worker'] [data-act=stop]");
  await w.findText("worker stoppen?", "h2");
  await clickBtn("Stoppen", ".modal-foot");
  await w.waitFor("return !!document.querySelector(\"[data-item='pm2:worker'] [data-act=start]\")", 15000);
  const warn = await w.js("return document.querySelector('[data-mon] .mon-warn').textContent");
  if (!warn.includes("worker")) throw new Error("Hinweis fehlt: " + warn);
  log("PM2 stoppen: ok, Hinweis:", warn);
  await w.jsClick("[data-item='pm2:worker'] [data-act=start]");
  await w.waitFor("return !!document.querySelector(\"[data-item='pm2:worker'] [data-act=stop]\")", 15000);
  log("PM2 starten: ok");

  // 6. Logs mit Suche und Live folgen
  await w.jsClick("[data-item='pm2:api'] [data-act=logs]");
  await w.waitFor("return document.querySelectorAll('[data-logs] .ll').length > 100", 10000);
  await setVal("[data-field=logs-search]", "error");
  await w.waitFor("return document.querySelectorAll('[data-logs] .ll').length === 1");
  await w.sleep(200);
  await w.shot("74-logs");
  await setVal("[data-field=logs-search]", "");
  await w.jsClick("[data-action=logs-live]");
  fs.writeFileSync("/tmp/fakepm2/extra", "2026-12-01T10:05:00 neue-live-zeile\n");
  await w.waitFor("return document.querySelector('[data-logs]').textContent.includes('neue-live-zeile')", 8000);
  log("Logs, Suche und Live folgen: ok");
  await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
  await w.waitFor("return !document.querySelector('.drawer')");

  // 7. Tunnel automatisch mit dem Terminal
  await w.jsClick("[data-nav=hosts]");
  await w.js(`[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Test-Server')).querySelector('[data-action=terminal]').click()`);
  await w.waitFor("return !!document.querySelector('.tab.on .dot.ok')", 15000);
  await w.waitFor("return !!document.querySelector('.term-view.visible [data-action=tunnels]')", 10000);
  const b1 = await banner(12222);
  if (!b1.startsWith("SSH-2.0")) throw new Error("Tunnel liefert kein SSH: " + b1);
  log("Automatischer Tunnel mit Terminal: ok,", b1);
  await w.shot("75-terminal-tunnel");
  await w.js(`document.querySelector('.tab.on .x').click()`);
  await w.findText("Der Tunnel SSH lokal endet ebenfalls.", "p");
  await clickBtn("Schließen", ".modal-foot");
  await w.waitFor("return !document.querySelector('.tab[data-tab=terminal]')");
  await w.jsClick("[data-nav=tunnels]");
  await w.find("[data-tunnel]");
  for (let i = 0; i < 40 && (await tunState(12222)) !== "stopped"; i++) await w.sleep(150);
  if ((await tunState(12222)) !== "stopped") throw new Error("Tunnel blieb nach dem letzten Terminal an");
  log("Tunnel endet mit dem letzten Terminal: ok");

  // 8. Tunnel per Knopf
  await w.js(`[...document.querySelectorAll('[data-tunnel]')].find(r=>r.textContent.includes('12222')).querySelector('[data-action=toggle-tunnel]').click()`);
  for (let i = 0; i < 60 && (await tunState(12222)) !== "running"; i++) await w.sleep(150);
  const b2 = await banner(12222);
  log("Tunnel per Knopf: ok,", b2);
  await w.js(`[...document.querySelectorAll('[data-tunnel]')].find(r=>r.textContent.includes('12222')).querySelector('[data-action=toggle-tunnel]').click()`);
  for (let i = 0; i < 40 && (await tunState(12222)) !== "stopped"; i++) await w.sleep(150);

  // 9. SOCKS-Tunnel im eigenen Bereich anlegen
  await w.jsClick("[data-action=new-tunnel]");
  await w.find("#t-name");
  await setVal("#t-name", "Proxy");
  await clickBtn("SOCKS", ".drawer .seg");
  await setVal("#t-lport", 11080);
  await w.jsClick(".drawer .ed-toggle input");
  await w.sleep(100);
  await w.shot("76-tunnel-editor");
  await w.jsClick("[data-action=save-tunnel]");
  await w.waitFor("return !document.querySelector('.drawer')");
  await w.waitFor("return !!document.querySelector('[data-tunnel]') && document.querySelectorAll('[data-tunnel]').length === 2");
  await w.js(`[...document.querySelectorAll('[data-tunnel]')].find(r=>r.textContent.includes('11080')).querySelector('[data-action=toggle-tunnel]').click()`);
  for (let i = 0; i < 60 && (await tunState(11080)) !== "running"; i++) await w.sleep(150);
  const b3 = await banner(11080, ["127.0.0.1", 2222]);
  if (!b3.startsWith("SSH-2.0")) throw new Error("SOCKS liefert kein SSH: " + b3);
  log("SOCKS-Tunnel: ok,", b3);
  await w.sleep(300);
  await w.shot("77-tunnels");
  log("Kopf:", await w.js("return [...document.querySelector('.page-head').children].map(c=>c.tagName+'.'+c.className+':'+c.textContent).join(' | ')"));

  // 10. Belegter Port
  await w.jsClick("[data-action=new-tunnel]");
  await w.find("#t-name");
  await setVal("#t-name", "Belegt");
  await setVal("#t-lport", 13333);
  await w.jsClick("[data-action=save-tunnel]");
  await w.waitFor("return !document.querySelector('.drawer')");
  await w.waitFor("return document.querySelectorAll('[data-tunnel]').length === 3");
  await w.js(`[...document.querySelectorAll('[data-tunnel]')].find(r=>r.textContent.includes('13333')).querySelector('[data-action=toggle-tunnel]').click()`);
  await w.findText("Port 13333 ist auf diesem PC schon belegt", "*", 8000);
  log("Belegter Port wird gemeldet: ok");

  // 11. Server auswählen und Einstellung
  await w.jsClick("[data-nav=status]");
  await w.jsClick("[data-action=status-pick]");
  await w.find("[data-pick]");
  await w.shot("78-status-pick");
  await clickBtn("Abbrechen", ".modal-foot");

  // 12. Designs
  for (const d of ["werkbank", "leitstand", "basalt"]) {
    await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true,bubbles:true}))`);
    await w.type(await w.find(".palette input"), `design ${d}`);
    await w.sleep(150);
    await w.type(await w.find(".palette input"), "");
    await w.waitFor(`return !!document.querySelector('.app.${d}')`);
    await w.jsClick("[data-nav=status]");
    await w.waitFor("return !!document.querySelector('[data-mon] .mon-bar')", 15000);
    if (!(await w.js("return !!document.querySelector('.mon-item.open')"))) await w.jsClick("[data-mon] .mon-row");
    await w.sleep(600);
    await w.shot(`79-status-${d}`);
    await w.jsClick("[data-nav=tunnels]");
    await w.sleep(400);
    await w.shot(`79-tunnels-${d}`);
  }
  // 13. Aus Status entfernen und wieder aufnehmen
  await w.jsClick("[data-nav=status]");
  await w.find("[data-mon]");
  await w.jsClick("[data-action=status-remove]");
  await w.findText("Noch kein Server in der Übersicht", "h3", 8000);
  await w.jsClick("[data-action=status-pick]");
  await w.jsClick("[data-pick] input");
  await w.jsClick("[data-action=pick-save]");
  await w.find("[data-mon]");
  await w.jsClick("[data-mon] .mon-row");
  await w.jsClick("[data-action=status-remove-detail]");
  await w.findText("Noch kein Server in der Übersicht", "h3", 8000);
  log("Aus Status entfernen (Zeile und Detail): ok");

  // 14. Trefferflächen der Knöpfe in der Serverliste
  await w.jsClick("[data-nav=hosts]");
  await w.js(`document.querySelector('[data-server]').dispatchEvent(new MouseEvent('mousedown',{bubbles:true}))`);
  await w.sleep(250);
  const hits = await w.js(`return [...document.querySelectorAll('[data-server].sel .acts .ib')].map(b=>{const r=b.getBoundingClientRect(); const el=document.elementFromPoint(r.left+r.width/2,r.top+r.height/2); return b.contains(el);})`);
  if (hits.length !== 3 || hits.some((h) => !h)) throw new Error("Trefferfläche falsch: " + JSON.stringify(hits));
  log("Knöpfe in der Zeile treffen in der Mitte:", hits.join(", "));

  // 15. Kein Fokusrahmen nach Mausklick, auch nach Tastatureingabe
  await w.type(await w.find(".b-home label.search input"), "x");
  await w.clickCss(".filters button");
  const outline = await w.js("return getComputedStyle(document.activeElement).outlineStyle");
  if (outline !== "none") throw new Error("Fokusrahmen nach Klick: " + outline);
  log("Kein Fokusrahmen nach Klick: ok");

  // 16. Automatisch sperren: 6 Stunden und Nie
  await w.jsClick("[data-nav=settings]");
  await w.jsClick("[data-page=security]");
  await w.clickCss("#s-lock");
  await w.find(".dd-pop");
  // Unter Xvfb laufen Animationen manchmal nicht weiter, fürs Bild abschalten
  await w.js("document.querySelectorAll('.dd-pop, .pane.view > *').forEach(p=>p.style.animation='none')");
  await w.shot("80-dropdown");
  const opts = await w.js("return [...document.querySelectorAll('.dd-pop button .lbl')].map(o=>o.textContent)");
  await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
  await w.waitFor("return !document.querySelector('.dd-pop')");
  if (!opts.includes("4 Stunden") || !opts.includes("6 Stunden") || !opts.includes("Nie")) throw new Error("Optionen: " + opts);
  await w.pick("#s-lock", "Nie");
  await w.findText("Nie nach Zeit", "*", 5000);
  const saved = JSON.parse(fs.readFileSync(`${process.env.HOME}/.local/share/de.munzits.munzssh/settings.json`, "utf8"));
  if (saved.lock_minutes !== 0) throw new Error("lock_minutes: " + saved.lock_minutes);
  log("Automatisch sperren:", opts.slice(-3).join(", "), "gespeichert als 0");
  // 17. Eigene Hinweise statt Windows-Tooltips
  const nTitles = await w.js("return document.querySelectorAll('[title]').length");
  if (nTitles !== 0) throw new Error(nTitles + " Elemente haben noch ein title-Attribut");
  const navPt = await w.centerOf("document.querySelector('[data-nav=status]')");
  await w.pointer(navPt.x, navPt.y);
  await w.waitFor("return document.querySelector('.tip')?.textContent === 'Status'", 3000);
  await w.shot("81-tooltip");
  log("Eigener Hinweis beim Überfahren: ok");

  // 18. Eigenes Menü im Textfeld
  await w.jsClick("[data-nav=hosts]");
  await setVal(".b-home label.search input", "");
  await w.type(await w.find(".b-home label.search input"), "abc");
  await w.js("document.querySelector('.b-home label.search input').select()");
  const inPt = await w.centerOf("document.querySelector('.b-home label.search input')");
  await w.pointer(inPt.x, inPt.y, 2);
  await w.find(".menu");
  await w.shot("82-textmenu");
  await clickBtn("Ausschneiden", ".menu");
  await w.waitFor("return document.querySelector('.b-home label.search input').value === ''");
  await w.pointer(inPt.x, inPt.y, 2);
  await w.find(".menu");
  await clickBtn("Einfügen", ".menu");
  await w.waitFor("return document.querySelector('.b-home label.search input').value === 'abc'", 3000);
  log("Rechtsklick im Textfeld: Ausschneiden und Einfügen ok");
  await setVal(".b-home label.search input", "");

  // 19. Liste im Editor: Escape schließt erst die Liste, Pfeile im Zahlenfeld
  await w.js(`const r=document.querySelector('[data-server]'); r.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,clientX:300,clientY:200}))`);
  await w.find(".menu");
  await clickBtn("Bearbeiten", ".menu");
  await w.find("#f-group");
  await w.clickCss("#f-group");
  await w.find(".dd-pop");
  await w.js("document.querySelectorAll('.dd-pop, .drawer').forEach(p=>p.style.animation='none')");
  await w.shot("83-dropdown-editor");
  await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
  await w.waitFor("return !document.querySelector('.dd-pop')");
  if (!(await w.js("return !!document.querySelector('.drawer')"))) throw new Error("Escape hat den Editor mit geschlossen");
  const portBefore = await w.js("return document.querySelector('#f-host + .num input').value");
  const upPt = await w.centerOf("document.querySelector('#f-host + .num .num-steps button')");
  log("Ziel unter dem Pfeil:", await w.js(`const e=document.elementFromPoint(arguments[0],arguments[1]); return e.tagName+'.'+e.className.baseVal+e.className`, [upPt.x, upPt.y]));
  await w.pointer(upPt.x, upPt.y, 0);
  await w.sleep(250);
  const portAfter = await w.js("return document.querySelector('#f-host + .num input').value");
  if (Number(portAfter) !== Number(portBefore) + 1) throw new Error(`Pfeil hoch: ${portBefore} -> ${portAfter}`);
  await w.shot("84-editor-controls");
  await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
  await w.waitFor("return !document.querySelector('.drawer')");
  log("Liste im Editor und Zahlenfeld-Pfeile: ok");
  log("FERTIG");
} catch (e) {
  console.error("FEHLER:", e.message);
  try {
    await w.shot("zz-error");
  } catch {}
  process.exitCode = 1;
} finally {
  await w.stop().catch(() => {});
  blocker.close();
}

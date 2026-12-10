// SPDX-License-Identifier: GPL-3.0-only
// Post-Quanten-Schlüsseltausch in der echten App (Linux, tauri-driver). Startet mit leerem Datenordner.
// Braucht zwei Testserver: test-sshd.sh (2222, OpenSSH ab 9.0 mit PQC) und
// test-sshd-classic.sh (2223, nur curve25519-sha256).
//
// Geprüft: Anzeige PQC und Klassisch in der Statusleiste, einmalige Warnung mit "Später"
// und "Gelesen", keine Warnung mehr nach "Gelesen", Server-Editor, Bilder in allen sieben Designs.
import * as w from "./wd.mjs";
import fs from "node:fs";
const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const DESIGNS = (process.env.DESIGNS ?? "basalt,werkbank,leitstand,konsole,glass,win11,hell").split(",");
const log = (...a) => console.log("•", ...a);
const setVal = (css, v) =>
  w.js(
    `const i=document.querySelector(arguments[0]); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(i,arguments[1]); i.dispatchEvent(new Event('input',{bubbles:true}));`,
    [css, v],
  );
const clickBtn = (text, scope = "") =>
  w.js(
    `const b=[...document.querySelectorAll(arguments[1]+' button')].find(b=>b.textContent.trim().includes(arguments[0])); if(!b) throw new Error('Knopf fehlt: '+arguments[0]); b.click();`,
    [text, scope],
  );
const rowAction = (name, action) =>
  w.js(
    `const r=[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes(arguments[0])); r.querySelector('[data-action='+arguments[1]+']').click();`,
    [name, action],
  );
const warning = () => w.js("const h=document.querySelector('[data-pqc-warning]'); return h ? h.dataset.pqcWarning : null");
const kexBadge = () => w.js("const k=document.querySelector('.statusbar .kex'); return k ? k.dataset.kex : null");

async function setDesign(d) {
  await w.jsClick("[data-nav=settings]");
  await w.jsClick("[data-page=design]");
  await w.jsClick(`[data-design=${d}]`);
  await w.waitFor(`return document.documentElement.dataset.theme === '${d}'`);
  await w.sleep(350);
}

async function addServer(s) {
  await w.jsClick("[data-nav=hosts]");
  await w.jsClick("[data-action=new-server]");
  await w.find(".drawer #f-host");
  await w.sleep(260);
  await w.type(await w.find("#f-host"), s.host);
  await w.clickCss("#f-name");
  await setVal("#f-host + .num input", String(s.port));
  await w.type(await w.find("#f-name"), s.name);
  await setVal("#f-user", "tester");
  await w.type(await w.find("#f-pw"), "Geheim-123!");
  await clickBtn("Nur anlegen", ".drawer-foot");
  await w.waitFor("return !document.querySelector('.drawer')");
}

async function connect(name, hostkey) {
  await w.jsClick("[data-nav=hosts]");
  await w.sleep(150);
  await rowAction(name, "terminal");
  if (hostkey) {
    await w.find("[data-action]"); // Host-Key-Rückfrage
    await w.findText("Vertrauen und verbinden", "button");
    await w.clickText("Vertrauen und verbinden");
  }
  await w.waitFor("return !!document.querySelector('.tab.on .dot.ok')", 15000);
  await w.waitFor("return !!document.querySelector('.statusbar .kex')", 5000);
}

async function closeTab() {
  // Alle Terminal-Tabs schließen (der aktive Tab kann auch die Einstellungen sein)
  for (let i = 0; i < 5; i++) {
    const left = await w.js(`const x=document.querySelector('.tab[data-tab=terminal] .x'); if(x) x.click(); return !!x;`);
    if (!left) break;
    await w.sleep(300);
    if (await w.js("return !!document.querySelector('.modal .btn.danger, .modal .btn.pri')")) {
      await w.js("(document.querySelector('.modal .btn.danger')||document.querySelector('.modal .btn.pri')).click()");
      await w.sleep(300);
    }
  }
  await w.waitFor("return !document.querySelector('.tab[data-tab=terminal]')", 5000);
}

fs.mkdirSync(new URL("./shots", import.meta.url).pathname, { recursive: true });
await w.start(APP);
try {
  // Einrichtung
  await w.findText("Tresor einrichten", "h1");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");
  await w.findText("Noch keine Server", "h3");

  await addServer({ host: "127.0.0.1", port: 2222, name: "PQC-Server" });
  await addServer({ host: "127.0.0.1", port: 2223, name: "Alt-Server" });

  // 1. Server mit PQC: Anzeige PQC, keine Warnung
  await connect("PQC-Server", true);
  if ((await kexBadge()) !== "pqc") throw new Error("Statusleiste zeigt nicht PQC: " + (await kexBadge()));
  await w.sleep(1200);
  if (await warning()) throw new Error("Warnung bei PQC-Server");
  const title = await w.js("return document.querySelector('.statusbar .kex').getAttribute('data-tip') || document.querySelector('.statusbar .kex').title");
  if (!/sntrup761|mlkem768/.test(title ?? "")) throw new Error("Hinweis ohne Verfahren: " + title);
  log("PQC-Server: Statusleiste PQC, keine Warnung, Hinweis mit Verfahren ok");
  for (const d of DESIGNS) {
    await setDesign(d);
    await w.js(`document.querySelector('.tab[data-tab=terminal]')?.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}))`);
    await w.sleep(400);
    await w.shot(`pqc-${d}-1-statusbar`);
  }
  await setDesign("basalt");
  await closeTab();

  // 2. Klassischer Server: Warnung erscheint, "Später" schließt ohne Bestätigung
  // Host-Key ist derselbe wie bei 2222, aber anderer Port: neue Rückfrage
  await connect("Alt-Server", true);
  await w.waitFor("return !!document.querySelector('[data-pqc-warning]')", 5000);
  if ((await warning()) !== "classic") throw new Error("Falsche Art der Warnung: " + (await warning()));
  if ((await kexBadge()) !== "classic") throw new Error("Statusleiste zeigt nicht Klassisch");
  const kexText = await w.js("return document.querySelector('.modal .fp.mono').textContent");
  if (!kexText.includes("curve25519-sha256")) throw new Error("Verfahren fehlt im Dialog: " + kexText);
  log("Klassischer Server: Warnung mit Verfahren ok");
  for (const d of DESIGNS) {
    await setDesign(d);
    await w.sleep(250);
    await w.shot(`pqc-${d}-2-warning`);
  }
  await setDesign("basalt");
  await w.jsClick("[data-action=pqc-later]");
  await w.waitFor("return !document.querySelector('[data-pqc-warning]')", 3000);
  await closeTab();

  // 3. Nach "Später" kommt die Warnung wieder, nach "Gelesen" nicht mehr
  await connect("Alt-Server", false);
  await w.waitFor("return !!document.querySelector('[data-pqc-warning]')", 5000);
  log("Nach Später: Warnung erneut ok");
  await w.jsClick("[data-action=pqc-read]");
  await w.waitFor("return !document.querySelector('[data-pqc-warning]')", 3000);
  await closeTab();
  await connect("Alt-Server", false);
  await w.sleep(2500);
  if (await warning()) throw new Error("Warnung trotz Gelesen");
  if ((await kexBadge()) !== "classic") throw new Error("Statusleiste nach Gelesen nicht Klassisch");
  await w.shot("pqc-basalt-3-classic-statusbar");
  log("Nach Gelesen: keine Warnung, Statusleiste Klassisch ok");
  await closeTab();

  // 4. Server-Editor zeigt den Stand
  for (const [name, expect] of [["PQC-Server", "pqc"], ["Alt-Server", "classic"]]) {
    await w.jsClick("[data-nav=hosts]");
    await w.js(`const r=[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes(arguments[0])); r.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,clientX:300,clientY:200}))`, [name]);
    await w.find(".menu");
    await clickBtn("Bearbeiten", ".menu");
    await w.waitFor("return !!document.querySelector('.drawer [data-kex]')", 5000);
    const got = await w.js("return document.querySelector('.drawer [data-kex]').dataset.kex");
    if (got !== expect) throw new Error(`Editor ${name}: ${got} statt ${expect}`);
    await w.js("document.querySelector('.drawer [data-kex]').scrollIntoView()");
    await w.sleep(300);
    await w.shot(`pqc-basalt-4-editor-${expect}`);
    await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
    await w.waitFor("return !document.querySelector('.drawer')", 3000);
  }
  log("Server-Editor: PQC und Klassisch ok");
  log("PQC e2e: alles ok");
} finally {
  await w.stop().catch(() => {});
}

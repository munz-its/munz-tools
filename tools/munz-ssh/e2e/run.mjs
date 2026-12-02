// SPDX-License-Identifier: GPL-3.0-only
// Kompletter Durchlauf der echten App (Linux, tauri-driver). Startet mit leerem Datenordner.
import * as w from "./wd.mjs";
import fs from "node:fs";
const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const log = (...a) => console.log("•", ...a);
const setVal = (css, v) =>
  w.js(
    `const i=document.querySelector(arguments[0]); const p=i instanceof HTMLSelectElement?HTMLSelectElement.prototype:i instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(p,'value').set.call(i,arguments[1]); i.dispatchEvent(new Event(i instanceof HTMLSelectElement?'change':'input',{bubbles:true}));`,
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

fs.mkdirSync(new URL("./shots", import.meta.url).pathname, { recursive: true });
await w.start(APP);
try {
  // 1. Einrichtung
  await w.findText("Tresor einrichten", "h1");
  await w.sleep(400);
  await w.shot("01-setup");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  const recovery = await w.js("return [...document.querySelectorAll('[data-recovery] span')].map(s=>s.textContent).join('-')");
  log("Wiederherstellungsschlüssel:", recovery);
  await w.sleep(300);
  await w.shot("02-recovery");
  // Befund M1: Speichern statt Kopieren
  if (await w.js("return [...document.querySelectorAll('button')].some(b=>b.textContent.includes('Kopieren'))")) throw new Error("Kopieren-Knopf ist noch da");
  const recFile = "/tmp/munz-e2e-recovery.txt";
  fs.rmSync(recFile, { force: true });
  await w.js(`window.__munzTestPath = arguments[0]`, [recFile]);
  await w.jsClick("[data-action=save-recovery]");
  await w.findText("Gespeichert", "button");
  await w.js(`delete window.__munzTestPath`);
  if (!fs.readFileSync(recFile, "utf8").includes(recovery)) throw new Error("Datei ohne Schlüssel");
  log("Wiederherstellungsschlüssel als Datei gespeichert: ok");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");
  await w.findText("Noch keine Server", "h3");
  await w.sleep(300);
  await w.shot("03-empty");

  // 2. Gruppen inline anlegen
  for (const g of ["Intern", "Kunde A"]) {
    await clickBtn("Gruppe", ".head");
    await w.type(await w.find(".blk h2 input"), g + "");
    await w.findText(g, "h2");
  }
  log("Gruppen inline angelegt: ok");

  // 3. Server anlegen, Tags aus dem Editor heraus
  async function addServer(s) {
    await w.jsClick("[data-action=new-server]");
    await w.find(".drawer #f-host");
    await w.sleep(260);
    await w.type(await w.find("#f-host"), s.host);
    await w.clickCss("#f-name"); // Feld verlassen: Adresse wird gelesen
    if (s.port) await setVal("#f-host + .num input", String(s.port));
    await w.type(await w.find("#f-name"), s.name);
    if (s.user) await setVal("#f-user", s.user);
    await w.type(await w.find("#f-pw"), s.pw);
    if (s.group) {
      await w.pick("#f-group", s.group);
    }
    if (s.newTags) {
      await clickBtn("Tag anlegen", ".drawer");
      for (const t of s.newTags) {
        await w.findText("Neuer Tag", "button");
        await clickBtn("Neuer Tag", ".drawer");
        await w.type(await w.find(".tag-form input"), t);
        if (t === "Test") await w.js(`document.querySelectorAll('.tag-form .swatch')[1].click()`);
        await w.js(`document.querySelector('.tag-form').requestSubmit()`);
        await w.sleep(250);
      }
      await w.shot("04-tags");
      await w.js(`document.querySelectorAll('.drawer')[1].querySelector('.drawer-head .ib').click()`);
      await w.sleep(250);
    }
    for (const t of s.tags ?? []) await w.js(`[...document.querySelectorAll('.drawer .chip')].find(c=>c.textContent.includes(arguments[0])).click()`, [t]);
    if (s.fav) await w.jsClick(".drawer-head .ib");
    if (s.shot) {
      await w.sleep(250);
      await w.shot(s.shot);
    }
    await clickBtn("Nur anlegen", ".drawer-foot");
    await w.waitFor("return !document.querySelector('.drawer')");
  }
  await addServer({ host: "127.0.0.1", port: 2222, name: "Test-Server", user: "tester", pw: "Geheim-123!", group: "Intern", newTags: ["Produktion", "Test"], tags: ["Test"], fav: true, shot: "05-editor" });
  // Postel: Benutzer und Port stehen mit in der Adresse
  await addServer({ host: "deploy@203.0.113.20:2201", name: "Webserver", pw: "x", group: "Intern", tags: ["Produktion"] });
  await addServer({ host: "203.0.113.31", name: "API-Server", user: "root", pw: "x", group: "Kunde A", tags: ["Produktion"] });
  await addServer({ host: "198.51.100.7", name: "Backup NAS", user: "admin", pw: "x" });
  const parsed = await w.js(`return [...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Webserver')).querySelector('.a').textContent`);
  if (parsed !== "deploy@203.0.113.20:2201") throw new Error("Adresse falsch gelesen: " + parsed);
  log("Adresse mit Benutzer und Port gelesen: ok");
  await w.sleep(300);
  await w.shot("06-hosts");

  // 4. Verbinden, Host-Key bestätigen
  await rowAction("Test-Server", "terminal");
  await w.findText("Erste Verbindung zu 127.0.0.1:2222", "h2");
  await w.sleep(250);
  await w.shot("07-hostkey");
  await w.clickText("Vertrauen und verbinden");
  await w.waitFor("return !!document.querySelector('.tab .dot.ok')", 15000);
  await w.sleep(800);
  const ta = await w.find(".xterm-helper-textarea");
  await w.type(ta, 'echo "Hallo von $(whoami) auf $(hostname)"; echo ergebnis-$((6*7)); ls -la --color=always /etc | head -12\n');
  await w.sleep(1200);
  await w.shot("08-terminal");

  // 5. Trennung erkennen, neu verbinden
  await w.type(ta, "exit\n");
  await w.waitFor("return !!document.querySelector('.pane-ended')");
  await w.sleep(300);
  await w.shot("09-disconnected");
  await clickBtn("Neu verbinden", ".pane-ended");
  await w.waitFor("return !!document.querySelector('.tab .dot.ok')", 15000);
  log("Neu verbinden ohne Host-Key-Rückfrage: ok");

  // 6. Sperren und mit Hello entsperren
  await w.jsClick("[data-nav=lock]");
  await w.findText("Tresor gesperrt", "h1");
  await w.sleep(350);
  await w.shot("10-lock");
  await w.clickCss("[data-action=unlock]");
  await w.waitFor("return !document.querySelector('.gate')");
  log("Entsperren mit Hello: ok");
  log("Sitzung lief während der Sperre weiter:", await w.js("return !!document.querySelector('.tab .dot.ok')"));

  // 7. Sperren und mit Wiederherstellungsschlüssel entsperren
  await w.jsClick("[data-nav=lock]");
  await w.clickText("Wiederherstellungsschlüssel verwenden");
  await w.type(await w.find(".gate input"), "falsch-falsch-falsch-falsch");
  await clickBtn("Entsperren", ".gate");
  await w.findText("Wiederherstellungsschlüssel ist falsch", "div");
  log("Falscher Wiederherstellungsschlüssel abgelehnt: ok");
  await setVal(".gate input", "");
  await w.type(await w.find(".gate input"), recovery.toLowerCase());
  await clickBtn("Entsperren", ".gate");
  await w.findText("Windows Hello neu verknüpfen?", "h2", 15000);
  await w.sleep(250);
  await w.shot("11-rebind");
  await w.clickText("Neu verknüpfen");
  await w.findText("Windows Hello ist neu verknüpft", "span");
  log("Entsperren mit Wiederherstellungsschlüssel und neu verknüpfen: ok");

  // 8. Key importieren
  await w.jsClick("[data-nav=keys]");
  await w.jsClick("[data-action=import-key]");
  await w.find("#k-pem");
  await setVal("#k-pem", fs.readFileSync((process.env.MUNZ_TEST_SSH_DIR ?? "/tmp/sshtest") + "/user_ed25519", "utf8"));
  await w.type(await w.find("#k-name"), "Laptop ed25519");
  await w.type(await w.find("#k-pass"), "falsch");
  await w.js(`document.querySelector('form.drawer').requestSubmit()`);
  await w.findText("Passphrase ist falsch", "div");
  log("Falsche Passphrase erkannt: ok");
  await setVal("#k-pass", "pass-phrase");
  await w.js(`document.querySelector('form.drawer').requestSubmit()`);
  await w.findText("Laptop ed25519", "div");
  await w.sleep(400);
  await w.shot("12-keys");

  // 9. Server auf Key umstellen und verbinden (über das Mehr-Menü)
  await w.jsClick("[data-nav=hosts]");
  await w.js(`[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Test-Server')).querySelector('.acts .ib:last-child').click()`);
  await w.find(".menu");
  await w.sleep(150);
  await w.shot("13-menu");
  await clickBtn("Bearbeiten", ".menu");
  await w.find(".drawer #f-host");
  await clickBtn("SSH-Key", ".drawer .seg");
  await w.sleep(200);
  await clickBtn("Speichern und verbinden", ".drawer-foot");
  await w.waitFor("return document.querySelectorAll('.tab .dot.ok').length >= 2", 15000);
  log("Verbindung per Key: ok");

  // 10. Bekannte Hosts, Einstellungen, Schnellsuche
  await w.jsClick(".tab.home");
  await w.jsClick("[data-nav=known]");
  await w.sleep(350);
  await w.shot("14-known");
  await w.jsClick("[data-nav=settings]");
  await w.sleep(350);
  await w.shot("15-settings");
  await w.jsClick("[data-nav=hosts]");
  await w.sleep(200);
  await w.type(await w.find(".search input"), "k");
  await w.type(await w.find(".palette input"), "api");
  await w.sleep(300);
  await w.shot("16-palette");
  await w.type(await w.find(".palette input"), "");
  await w.waitFor("return !document.querySelector('.palette')");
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

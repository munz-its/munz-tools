// SPDX-License-Identifier: GPL-3.0-only
// End-to-End-Test Einstellungen 1.1.0: Seiten in Ökosystem-Reihenfolge, Tastenkürzel (Aufnahme,
// Konflikt, Abschalten, Zurücksetzen, Wirkung), Info mit Fremdlizenzen, Updates, Sprache, Windows.
// Startet mit leerem Datenordner.
import * as w from "./wd.mjs";
import fs from "node:fs";

const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const DATA = `${process.env.HOME}/.local/share/de.munzits.munzssh`;
const log = (...a) => console.log("•", ...a);
const settingsFile = () => JSON.parse(fs.readFileSync(`${DATA}/settings.json`, "utf8"));
const assert = (c, m) => {
  if (!c) throw new Error(m);
};
/** Tastendruck an ein Element schicken (React hört auf keydown). */
const press = (css, key, code, mods = {}) =>
  w.js(
    `const el=document.querySelector(arguments[0]); el.focus(); el.dispatchEvent(new KeyboardEvent('keydown',{key:arguments[1],code:arguments[2],ctrlKey:!!arguments[3].ctrl,shiftKey:!!arguments[3].shift,altKey:!!arguments[3].alt,bubbles:true,cancelable:true}));`,
    [css, key, code, mods],
  );
const rowText = (id) => w.js(`return document.querySelector('[data-shortcut="${id}"]').textContent`);

await w.start(APP);
try {
  await w.findText("Tresor einrichten", "h1");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");

  // 1. Seiten und Reihenfolge
  await w.jsClick("[data-nav=settings]");
  const pages = await w.js("return [...document.querySelectorAll('.set-nav-item')].map(b=>b.dataset.page)");
  assert(
    JSON.stringify(pages) ===
      JSON.stringify(["general", "security", "terminal", "files", "status", "backup", "design", "shortcuts", "windows", "updates", "info"]),
    "Reihenfolge der Seiten: " + pages,
  );
  log("Seiten in Ökosystem-Reihenfolge:", pages.join(", "));

  // 2. Allgemein: Sprache
  await w.find("#s-lang");
  const enDisabled = await w.js(
    "document.querySelector('#s-lang').click(); return [...document.querySelectorAll('.dd-pop button')].find(b=>b.textContent.includes('English'))?.disabled",
  );
  await w.js("document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))");
  log("English auswählbar:", !enDisabled);
  await w.sleep(300);
  await w.shot("90-settings-allgemein");

  // 3. Tastenkürzel
  await w.jsClick("[data-page=shortcuts]");
  await w.find("[data-shortcut=lock]");
  await w.shot("91-settings-tastenkuerzel");
  assert((await rowText("palette")).includes("Strg+K"), "Standard Strg+K fehlt");

  // Konflikt: Strg+Umschalt+W ist schon "Tab schließen"
  await w.jsClick("[data-shortcut=lock] .kbd-btn");
  await w.find("[data-capture]");
  await press("[data-capture]", "W", "KeyW", { ctrl: true, shift: true });
  await w.waitFor("return /schon belegt/.test(document.querySelector('[data-shortcut=lock]').textContent)");
  log("Konflikt erkannt:", (await rowText("lock")).replace(/\s+/g, " ").slice(0, 120));

  // Shell-Kürzel im Terminal abgelehnt
  await press("[data-capture]", "j", "KeyJ", { ctrl: true });
  await w.waitFor("return /Shell/.test(document.querySelector('[data-shortcut=lock]').textContent)");
  // AltGr
  await press("[data-capture]", "q", "KeyQ", { ctrl: true, alt: true });
  await w.waitFor("return /AltGr/.test(document.querySelector('[data-shortcut=lock]').textContent)");
  log("Shell- und AltGr-Konflikt erkannt");

  // Gültig: Strg+Umschalt+Y
  await press("[data-capture]", "Y", "KeyY", { ctrl: true, shift: true });
  await w.waitFor("return /Gespeichert/.test(document.querySelector('[data-shortcut=lock]').textContent)");
  await w.sleep(300);
  assert(settingsFile().shortcuts.lock === "Ctrl+Shift+Y", "Kürzel nicht gespeichert");
  log("Neues Kürzel gespeichert:", settingsFile().shortcuts.lock);

  // Esc bricht ab
  await w.jsClick("[data-shortcut=termSearch] .kbd-btn");
  await press("[data-capture]", "Escape", "Escape");
  await w.waitFor("return !document.querySelector('[data-capture]')");

  // Abschalten und einzeln zurücksetzen
  await w.jsClick("[data-shortcut=nextTab] button[aria-label$='abschalten']");
  await w.waitFor("return /Aus/.test(document.querySelector('[data-shortcut=nextTab] kbd').textContent)");
  await w.sleep(200);
  assert(settingsFile().shortcuts.nextTab === "", "Abschalten nicht gespeichert");
  await w.jsClick("[data-shortcut=nextTab] button[aria-label$='zurücksetzen']");
  await w.waitFor("return /Strg\\+Tab/.test(document.querySelector('[data-shortcut=nextTab] kbd').textContent)");
  log("Abschalten und Zurücksetzen gehen");

  // Wirkung: altes Kürzel sperrt nicht mehr, neues sperrt
  await w.js("document.body.dispatchEvent(new KeyboardEvent('keydown',{key:'L',code:'KeyL',ctrlKey:true,shiftKey:true,bubbles:true}))");
  await w.sleep(400);
  assert(!(await w.js("return !!document.querySelector('[data-action=unlock], .gate')")), "Altes Kürzel hat gesperrt");
  await w.js("document.body.dispatchEvent(new KeyboardEvent('keydown',{key:'Y',code:'KeyY',ctrlKey:true,shiftKey:true,bubbles:true}))");
  await w.waitFor("return !!document.querySelector('.gate')", 5000);
  log("Neues Kürzel sperrt den Tresor");
  await w.shot("92-gesperrt");
} finally {
  await w.stop().catch(() => {});
}

// Zweiter Start: Kürzel bleibt, dann Info, Updates, Windows, alle zurücksetzen
await w.start(APP);
try {
  await w.waitFor("return !!document.querySelector('.gate, [data-nav=settings]')", 15000);
  // Entsperren über Testweg wie in den anderen Tests
  // Hello entsperrt beim Start oft von selbst, sonst Knopf drücken
  await w.sleep(800);
  await w.js("document.querySelector('[data-action=unlock]')?.click()");
  await w.waitFor("return !document.querySelector('.gate')", 15000);
  await w.jsClick("[data-nav=settings]");
  await w.jsClick("[data-page=shortcuts]");
  assert((await rowText("lock")).includes("Strg+Umschalt+Y"), "Kürzel nach Neustart weg");
  await w.jsClick("[data-action=shortcuts-reset-all]");
  await w.find(".modal");
  await w.js("[...document.querySelectorAll('.modal button')].find(b=>b.textContent.includes('Alle zurücksetzen')).click()");
  await w.waitFor("return /Strg\\+Umschalt\\+L/.test(document.querySelector('[data-shortcut=lock]').textContent)");
  await w.sleep(200);
  assert(Object.keys(settingsFile().shortcuts).length === 0, "Alle zurücksetzen hat nicht gespeichert");
  log("Kürzel überlebt Neustart, alle zurücksetzen geht");

  await w.jsClick("[data-page=windows]");
  await w.find("#s-motion");
  await w.shot("93-settings-windows");

  await w.jsClick("[data-page=updates]");
  await w.find("[data-update-status]");
  await w.sleep(250);
  await w.shot("94-settings-updates");

  await w.jsClick("[data-page=info]");
  await w.find("[data-action=third-party]");
  await w.sleep(250);
  await w.shot("95-settings-info");
  await w.jsClick("[data-action=third-party]");
  await w.waitFor("return document.querySelectorAll('.tp-list li').length > 100", 10000);
  await w.jsClick(".tp-list li button");
  await w.find(".tp-text pre, .tp-text .muted");
  await w.sleep(250);
  await w.shot("96-fremdlizenzen");
  const n = await w.js("return document.querySelectorAll('.tp-list li').length");
  log("Fremdlizenzen:", n, "Pakete");
  await w.js("document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))");

  assert(fs.existsSync(`${DATA}/logs/munz-ssh.log`), "Logdatei fehlt");
  const logText = fs.readFileSync(`${DATA}/logs/munz-ssh.log`, "utf8");
  assert(/gestartet/.test(logText), "Startzeile fehlt im Log");
  log("Log vorhanden:", logText.trim().split("\n").length, "Zeilen");
  assert(fs.existsSync(`${DATA}/settings.bak.json`), "settings.bak.json fehlt");
  log("settings.bak.json vorhanden");

  // Sprache Englisch: wählen, neu laden, Texte prüfen
  await w.jsClick("[data-page=general]");
  await w.jsClick("#s-lang");
  await w.find(".dd-pop");
  await w.js("[...document.querySelectorAll('.dd-pop button')].find(b=>b.textContent.includes('English')).click()");
  await w.find("[data-action=lang-reload]");
  await w.shot("97-sprache-gewechselt");
  assert(settingsFile().language === "en", "Sprache nicht gespeichert");
  await w.jsClick("[data-action=lang-reload]");
  await w.sleep(1500);
  await w.js("document.querySelector('[data-action=unlock]')?.click()");
  await w.waitFor("return document.documentElement.lang === 'en' && !document.querySelector('.gate')", 15000);
  await w.jsClick("[data-nav=settings]");
  await w.jsClick("[data-page=shortcuts]");
  await w.findText("Keyboard shortcuts", "h2");
  await w.sleep(300);
  await w.shot("98-englisch-tastenkuerzel");
  await w.jsClick("[data-nav=hosts]");
  await w.sleep(300);
  await w.shot("99-englisch-server");
  log("Englisch aktiv:", await w.js("return document.querySelector('.set-nav, nav')?.textContent?.slice(0,60) ?? ''"));
} finally {
  await w.stop().catch(() => {});
}
console.log("Einstellungen OK");

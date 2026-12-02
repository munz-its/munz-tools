// SPDX-License-Identifier: GPL-3.0-only
// Bilder aller sieben Designs: Serverliste, Terminal, SFTP, Einstellungen, Sperre.
// Setzt den Zustand von run.mjs voraus (Tresor mit Test-Server und Key).
import * as w from "./wd.mjs";
const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const log = (...a) => console.log("•", ...a);
const DESIGNS = (process.env.DESIGNS ?? "werkbank,leitstand,konsole,glass,win11,hell,basalt").split(",");
const setVal = (css, v) =>
  w.js(
    `const i=document.querySelector(arguments[0]); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(i,arguments[1]); i.dispatchEvent(new Event('input',{bubbles:true}));`,
    [css, v],
  );
const pressEnter = (css) =>
  w.js(`document.querySelector(arguments[0]).dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}))`, [css]);

await w.start(APP);
try {
  await w.find(".app", 15000);
  await w.sleep(400);
  for (const d of DESIGNS) {
    // Umschalten in den Einstellungen
    await w.jsClick("[data-nav=settings]");
    await w.jsClick("[data-page=design]");
    await w.jsClick(`[data-design=${d}]`);
    await w.waitFor(`return document.documentElement.dataset.theme === '${d}' && !!document.querySelector('.app.${d}')`);
    await w.sleep(400);
    await w.shot(`d-${d}-5-settings`);

    // Serverliste
    await w.jsClick("[data-nav=hosts]");
    await w.sleep(150);
    await w.js(`const r=[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('API-Server')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true}))`);
    await w.sleep(400);
    await w.shot(`d-${d}-1-hosts`);

    // Terminal
    await w.js(`const r=[...document.querySelectorAll('[data-server]')].find(r=>r.textContent.includes('Test-Server')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true}))`);
    await w.sleep(150);
    await w.jsClick(d === "leitstand" ? ".det [data-action=terminal]" : "[data-server].sel [data-action=terminal]");
    await w.waitFor("return !!document.querySelector('.tab.on .dot.ok')", 15000);
    await w.sleep(600);
    const ta = await w.js("return !!document.querySelector('.term-view.visible .xterm-helper-textarea')");
    if (ta) {
      const el = await w.find(".term-view.visible .xterm-helper-textarea");
      await w.type(el, "uptime; df -h / | tail -1; ls --color=always ~/projekte/website\n");
    }
    await w.sleep(900);
    await w.shot(`d-${d}-2-terminal`);

    // SFTP
    await w.jsClick(".tab.home");
    await w.sleep(150);
    await w.jsClick(d === "leitstand" ? ".det [data-action=files]" : "[data-server].sel [data-action=files]");
    await w.waitFor("return !!document.querySelector('.sftp-view.visible .fpanel[data-drop-side=remote] .frow.remote')", 15000);
    await setVal(".sftp-view.visible .fpanel[data-drop-side=local] .fp-path", "/tmp/munz-local");
    await pressEnter(".sftp-view.visible .fpanel[data-drop-side=local] .fp-path");
    await setVal(".sftp-view.visible .fpanel[data-drop-side=remote] .fp-path", "/home/tester/projekte/website");
    await pressEnter(".sftp-view.visible .fpanel[data-drop-side=remote] .fp-path");
    await w.sleep(600);
    // dist.zip hochladen (aufgeteilt, mit Prüfsumme)
    await w.js(`const r=[...document.querySelectorAll('.sftp-view.visible .fpanel[data-drop-side=local] .frow')].find(r=>r.textContent.includes('dist.zip')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}))`);
    await w.sleep(150);
    await w.jsClick(".sftp-view.visible [data-action=upload]");
    await w.sleep(300);
    if (await w.js("return !!document.querySelector('[data-action=overwrite]')")) await w.jsClick("[data-action=overwrite]");
    await w.waitFor("return !!document.querySelector('.sftp-view.visible .xrow.done')", 30000);
    await w.sleep(700);
    await w.js(`const r=[...document.querySelectorAll('.sftp-view.visible .fpanel[data-drop-side=remote] .frow')].find(r=>r.textContent.includes('deploy.sh')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}))`);
    await w.sleep(300);
    await w.shot(`d-${d}-3-sftp`);

    // Schnellsuche
    await w.jsClick(".tab.home");
    await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true,bubbles:true}))`);
    await w.find(".palette input");
    await w.type(await w.find(".palette input"), "te");
    await w.sleep(350);
    await w.shot(`d-${d}-4-palette`);
    await w.type(await w.find(".palette input"), "");
    await w.sleep(250);

    // Sperre
    await w.jsClick("[data-nav=lock]");
    await w.findText("Tresor gesperrt", "h1");
    await w.sleep(400);
    await w.shot(`d-${d}-6-lock`);
    await w.jsClick("[data-action=unlock]");
    await w.waitFor("return !document.querySelector('.gate')");

    // Tabs schließen
    for (;;) {
      const n = await w.js("return document.querySelectorAll('.tab .x').length");
      if (!n) break;
      await w.jsClick(".tab .x");
      await w.sleep(200);
      if (await w.js("return !!document.querySelector('.modal')")) {
        await w.js(`[...document.querySelectorAll('.modal button')].find(b=>b.textContent.includes('Schließen')).click()`);
        await w.sleep(200);
      }
    }
    log(`${d}: ok`);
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

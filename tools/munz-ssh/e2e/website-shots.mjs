// SPDX-License-Identifier: GPL-3.0-only
// Aufnahmen der echten App für die Website tools.munz-its.de (Design Basalt).
// Voraussetzung: Demo-Server deploy@web-01 usw. (siehe docs/PLAN.md, "Website-Aufnahmen"),
// leerer Datenordner, Xvfb :99 mit 1400x900, vite und tauri-driver laufen.
// Ergebnis: e2e/shots/web-*.png und e2e/shots/web-terminal.mp4
import * as w from "./wd.mjs";
import fs from "node:fs";
import { spawn } from "node:child_process";
const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const SHOTS = new URL("./shots", import.meta.url).pathname;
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
    `const r=[...document.querySelectorAll('[data-server]')].find(r=>r.querySelector('.nm').textContent.trim()===arguments[0]); r.querySelector('[data-action='+arguments[1]+']').click();`,
    [name, action],
  );
const pressEnter = (css) => w.js(`document.querySelector(arguments[0]).dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}))`, [css]);
const focusedTa = async () => w.find(".term-view.visible [data-pane].focus .xterm-helper-textarea, .term-view.visible .xterm-helper-textarea");
const paneTa = async (i) => Object.values(await w.js(`return document.querySelectorAll('.term-view.visible [data-pane] .xterm-helper-textarea')[arguments[0]]`, [i]))[0];
async function typeSlow(el, text) {
  for (const ch of text) {
    await w.type(el, ch);
    await w.sleep(ch === "\n" ? 120 : 55 + Math.random() * 70);
  }
}
async function trustIfAsked() {
  for (let i = 0; i < 40; i++) {
    const asked = await w.js("return !![...document.querySelectorAll('h2')].find(h=>h.textContent.includes('Erste Verbindung'))");
    if (asked) {
      await w.clickText("Vertrauen und verbinden");
      return;
    }
    if (await w.js("return !!document.querySelector('.tab.on .dot.ok')")) return;
    await w.sleep(200);
  }
}

fs.mkdirSync(SHOTS, { recursive: true });
await w.start(APP);
try {
  // Tresor einrichten
  await w.findText("Tresor einrichten", "h1");
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");
  await w.findText("Noch keine Server", "h3");

  for (const g of ["Produktion", "Staging"]) {
    await clickBtn("Gruppe", ".head");
    await w.type(await w.find(".blk h2 input"), g + "");
    await w.findText(g, "h2");
  }

  async function addServer(s) {
    await w.jsClick("[data-action=new-server]");
    await w.find(".drawer #f-host");
    await w.sleep(260);
    await w.type(await w.find("#f-host"), s.host);
    await w.clickCss("#f-name");
    await w.type(await w.find("#f-name"), s.name);
    await w.type(await w.find("#f-pw"), "Demo-Passwort-1");
    if (s.group) await w.pick("#f-group", s.group);
    if (s.fav) await w.jsClick(".drawer-head .ib");
    if (s.status) await w.jsClick("[data-field=status-enabled]");
    await clickBtn("Nur anlegen", ".drawer-foot");
    await w.waitFor("return !document.querySelector('.drawer')");
  }
  await addServer({ host: "deploy@web-01", name: "web-01", group: "Produktion", fav: true, status: true });
  await addServer({ host: "deploy@web-02", name: "web-02", group: "Produktion" });
  await addServer({ host: "deploy@db-01", name: "db-01", group: "Produktion", fav: true });
  await addServer({ host: "deploy@staging-01", name: "staging-01", group: "Staging" });
  await addServer({ host: "deploy@mail-01", name: "mail-01" });
  log("Server angelegt");

  // Terminals: erst db-01, dann web-01
  await rowAction("db-01", "terminal");
  await trustIfAsked();
  await w.waitFor("return !!document.querySelector('.tab.on .dot.ok')", 15000);
  await w.sleep(600);
  await typeSlow(await focusedTa(), "clear\n");
  await w.jsClick(".tab.home");
  await rowAction("web-01", "terminal");
  await trustIfAsked();
  await w.waitFor("return !!document.querySelector('.tab.on .dot.ok')", 15000);
  await w.sleep(800);
  const ta = await focusedTa();
  await typeSlow(ta, "clear\n");
  await w.sleep(800);

  // Video: Tippen im Terminal. Fenster liegt mittig auf 1400x900, also bei 40,40.
  const mp4 = `${SHOTS}/web-terminal-raw.mp4`;
  const ff = spawn("ffmpeg", ["-y", "-loglevel", "error", "-f", "x11grab", "-draw_mouse", "0", "-video_size", "1320x820", "-framerate", "30", "-i", ":99.0+40,40", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", mp4], {
    env: { ...process.env, DISPLAY: ":99" },
    stdio: ["pipe", "inherit", "inherit"],
  });
  await w.sleep(1200);
  await typeSlow(ta, "cd shop\n");
  await w.sleep(700);
  await typeSlow(ta, "git pull\n");
  await w.sleep(1100);
  await typeSlow(ta, "pm2 reload shop-web\n");
  await w.sleep(3200);
  ff.stdin.write("q");
  await new Promise((r) => ff.on("close", r));
  await w.shot("web-terminal");
  log("Terminal-Video aufgenommen");

  // Split-View mit vier Bereichen und Broadcast
  await typeSlow(ta, "clear; uptime\n");
  await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true,bubbles:true}))`);
  await w.type(await w.find(".palette input"), "rechts teilen mit");
  await w.sleep(250);
  await w.type(await w.find(".palette input"), "web-02");
  await w.waitFor("return document.querySelectorAll('.term-view.visible .tpane-head .dot.ok').length === 2", 15000).catch(async () => {
    await trustIfAsked();
    await w.waitFor("return document.querySelectorAll('.term-view.visible .tpane-head .dot.ok').length === 2", 15000);
  });
  for (const [name, n] of [["db-01", 3], ["staging-01", 4]]) {
    await w.js(`window.dispatchEvent(new KeyboardEvent('keydown',{key:'k',ctrlKey:true,bubbles:true}))`);
    await w.type(await w.find(".palette input"), "unten teilen");
    await w.sleep(250);
    await w.type(await w.find(".palette input"), name + "");
    await trustIfAsked();
    await w.waitFor(`return document.querySelectorAll('.term-view.visible .tpane-head .dot.ok').length === ${n}`, 15000);
    if (n === 3) {
      // Fokus zurück nach links oben, damit der vierte Bereich unter web-02 entsteht
      await w.js(`document.querySelectorAll('.term-view.visible [data-pane]')[0].dispatchEvent(new MouseEvent('mousedown',{bubbles:true}))`);
      await w.sleep(200);
    }
  }
  await w.sleep(800);
  const cmds = ["clear; uptime", "clear; pm2 status", "clear; df -h /", "clear; ls --color=always ~/shop"];
  for (let i = 0; i < 4; i++) {
    const t = await paneTa(i);
    await w.type(t, cmds[i] + "\n");
    await w.sleep(300);
  }
  await w.jsClick(".term-view.visible [data-action=broadcast]");
  await w.type(await w.find(".bcast input"), "sudo apt update");
  await w.sleep(600);
  await w.shot("web-split");
  await w.type(await w.find(".bcast input"), "");
  log("Split-View aufgenommen");

  // SFTP mit Upload
  await w.jsClick(".tab.home");
  await rowAction("web-01", "files");
  await w.waitFor("return !!document.querySelector('.sftp-view.visible .fpanel[data-drop-side=remote] .frow.remote')", 15000);
  await setVal(".sftp-view.visible .fpanel[data-drop-side=local] .fp-path", "/tmp/demo/shop");
  await pressEnter(".sftp-view.visible .fpanel[data-drop-side=local] .fp-path");
  await setVal(".sftp-view.visible .fpanel[data-drop-side=remote] .fp-path", "/home/deploy/shop");
  await pressEnter(".sftp-view.visible .fpanel[data-drop-side=remote] .fp-path");
  await w.sleep(700);
  await w.js(`const r=[...document.querySelectorAll('.sftp-view.visible .fpanel[data-drop-side=local] .frow')].find(r=>r.textContent.includes('build.zip')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}))`);
  await w.sleep(150);
  await w.jsClick(".sftp-view.visible [data-action=upload]");
  await w.sleep(300);
  if (await w.js("return !!document.querySelector('[data-action=overwrite]')")) await w.jsClick("[data-action=overwrite]");
  await w.waitFor("return !!document.querySelector('.sftp-view.visible .xrow.done')", 60000);
  await w.sleep(700);
  await w.js(`const r=[...document.querySelectorAll('.sftp-view.visible .fpanel[data-drop-side=remote] .frow')].find(r=>r.textContent.includes('build.zip')); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}))`);
  await w.sleep(400);
  await w.shot("web-sftp");
  log("SFTP aufgenommen");

  // Status
  await w.jsClick(".tab.home");
  await w.jsClick("[data-nav=status]");
  await trustIfAsked();
  await w.waitFor("return !!document.querySelector('[data-mon] .mon-bar')", 20000);
  await w.jsClick("[data-mon] .mon-row");
  await w.find("[data-item='pm2:shop-api']", 15000);
  await w.sleep(5500);
  await w.shot("web-status");
  log("Status aufgenommen");

  // Serverliste
  await w.jsClick("[data-nav=hosts]");
  await w.sleep(300);
  await w.js(`const r=[...document.querySelectorAll('[data-server]')].find(r=>r.querySelector('.nm').textContent.trim()==='web-01'); r.dispatchEvent(new MouseEvent('mousedown',{bubbles:true}))`);
  await w.js(`document.activeElement && document.activeElement.blur()`);
  await w.sleep(500);
  await w.shot("web-hosts");

  // Tresor gesperrt
  await w.jsClick("[data-nav=lock]");
  await w.findText("Tresor gesperrt", "h1");
  await w.sleep(500);
  await w.shot("web-lock");
  log("FERTIG");
} catch (e) {
  console.error("FEHLER:", e.message);
  await w.shot("zz-error").catch(() => {});
  process.exitCode = 1;
} finally {
  await w.stop().catch(() => {});
}

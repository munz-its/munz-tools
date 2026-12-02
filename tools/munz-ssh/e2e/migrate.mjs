// SPDX-License-Identifier: GPL-3.0-only
// Umstiegshilfe: Beispieldaten (OpenSSH, WinSCP, PuTTY) über MUNZ_MIGRATE_DIR, dann durch den
// Assistenten übernehmen und prüfen, dass die Server im Tresor landen.
import * as w from "./wd.mjs";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const APP = process.env.MUNZ_APP ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname;
const log = (...a) => console.log("•", ...a);

// --- Beispieldaten anlegen -------------------------------------------------
// Fester Ordner, damit der über MUNZ_MIGRATE_DIR gestartete Treiber ihn sieht.
const dir = process.env.MIG_FIX_DIR || fs.mkdtempSync(path.join(os.tmpdir(), "munz-migrate-"));
fs.mkdirSync(dir, { recursive: true });
fs.writeFileSync(
  path.join(dir, "config"),
  "Host alpha\n  HostName 10.0.0.5\n  User deploy\n  Port 2222\nHost beta\n  HostName beta.intern\n  User root\n",
);
// WinSCP.ini mit einem einfach verschleierten Passwort (Key = UserName+HostName = "gammasrv.intern")
function winscpPw(password, key) {
  const full = key + password;
  const raw = [0xff, 0x00, full.length, 0x00, ...Buffer.from(full, "utf8")];
  while (raw.length < 50) raw.push(0x11);
  return raw.map((b) => (b ^ 0x5c).toString(16).padStart(2, "0").toUpperCase()).join("");
}
fs.writeFileSync(
  path.join(dir, "WinSCP.ini"),
  `[Sessions\\gamma]\nHostName=srv.intern\nUserName=gamma\nPortNumber=22\nPassword=${winscpPw("geheim123", "gammasrv.intern")}\n`,
);
// PuTTY-Export
fs.writeFileSync(
  path.join(dir, "putty.reg"),
  'Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\delta]\r\n"HostName"="10.0.0.9"\r\n"PortNumber"=dword:00000016\r\n"UserName"="admin"\r\n"Protocol"="ssh"\r\n',
);

process.env.MUNZ_MIGRATE_DIR = dir;
fs.mkdirSync(new URL("./shots", import.meta.url).pathname, { recursive: true });
await w.start(APP);
try {
  // Einrichtung (wie run.mjs)
  await w.findText("Tresor einrichten", "h1");
  await w.sleep(300);
  await w.clickCss("[data-action=setup]");
  await w.find("[data-recovery]");
  await w.sleep(300);
  const recFile = "/tmp/munz-migrate-rec.txt";
  fs.rmSync(recFile, { force: true });
  await w.js(`window.__munzTestPath = arguments[0]`, [recFile]);
  await w.jsClick("[data-action=save-recovery]");
  await w.findText("Gespeichert", "button");
  await w.js(`delete window.__munzTestPath`);
  await w.clickCss(".check input");
  await w.clickText("Weiter zur App");

  // Die Umstiegshilfe öffnet sich beim ersten Start automatisch
  await w.findText("Aus anderem Programm importieren", "h2", 12000);
  await w.sleep(600);
  await w.shot("40-migrate");

  const servers = await w.js(`return [...document.querySelectorAll('.mig-row .mig-name')].map(n=>n.textContent.trim())`);
  log("gefundene Einträge:", servers.join(", "));
  const text = await w.js(`return document.querySelector('.drawer').textContent`);
  for (const must of ["alpha", "beta", "gamma", "delta"]) {
    if (!text.includes(must)) throw new Error("Server fehlt in der Vorschau: " + must);
  }
  log("OpenSSH, WinSCP und PuTTY erkannt: ok");

  // Übernehmen
  await w.js(`[...document.querySelectorAll('.drawer button')].find(b=>b.textContent.trim()==='Übernehmen').click()`);
  await w.findText("Übernahme abgeschlossen", "h2", 12000);
  await w.sleep(400);
  await w.shot("41-done");
  const report = await w.js(`return document.querySelector('.mig-done').textContent`);
  log("Bericht:", report.trim());
  if (!/\bServer\b/.test(report)) throw new Error("Kein Server übernommen");
  await w.js(`[...document.querySelectorAll('.drawer button')].find(b=>b.textContent.trim()==='Fertig').click()`);
  await w.sleep(500);

  // Prüfen, dass die Server im Tresor sind
  const hosts = await w.js(`return document.body.textContent`);
  for (const must of ["alpha", "gamma", "delta"]) {
    if (!hosts.includes(must)) throw new Error("Server nicht im Tresor: " + must);
  }
  log("Server im Tresor sichtbar: ok");
  log("FERTIG");
} catch (e) {
  await w.shot("40-migrate-fehler");
  console.error("FEHLER:", e.message);
  process.exitCode = 1;
} finally {
  await w.stop();
  fs.rmSync(dir, { recursive: true, force: true });
}

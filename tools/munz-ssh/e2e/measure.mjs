// SPDX-License-Identifier: GPL-3.0-only
// Misst die Ladezeit (Start bis sichtbares UI) mehrfach, abwechselnd für mehrere Builds.
// MUNZ_APPS=/pfad/a,/pfad/b RUNS=8 node e2e/measure.mjs
import * as w from "./wd.mjs";
const apps = (process.env.MUNZ_APPS ?? new URL("../src-tauri/target/debug/munz-ssh", import.meta.url).pathname).split(",");
const runs = Number(process.env.RUNS ?? 5);
const sel = process.env.SEL ?? ".gate h1";
const res = Object.fromEntries(apps.map((a) => [a, []]));
for (let i = 0; i < runs; i++) {
  for (const app of apps) {
    const t0 = Date.now();
    await w.start(app);
    await w.find(sel, 15000);
    const wall = Date.now() - t0;
    const m = await w.js(`const n = performance.getEntriesByType('navigation')[0];
      const r = performance.getEntriesByType('resource').filter(r => r.name.includes('/assets/') && r.name.endsWith('.js'));
      return { found: Math.round(performance.now()), first: window.__munzFirstUi ? Math.round(window.__munzFirstUi) : null,
        dcl: Math.round(n.domContentLoadedEventEnd), js: r.reduce((a, x) => a + (x.decodedBodySize || x.encodedBodySize || 0), 0), files: r.length };`);
    m.wall = wall;
    res[app].push(m);
    await w.stop();
    await w.sleep(300);
  }
}
const avg = (list, k) => Math.round(list.reduce((a, r) => a + (r[k] ?? 0), 0) / list.length);
const med = (list, k) => { const v = list.map((r) => r[k] ?? 0).sort((a, b) => a - b); return v[Math.floor(v.length / 2)]; };
for (const app of apps) {
  const l = res[app];
  console.log(JSON.stringify({ app, runs: l.length, avg: { dcl: avg(l, "dcl"), first: avg(l, "first"), found: avg(l, "found"), wall: avg(l, "wall") }, median: { dcl: med(l, "dcl"), found: med(l, "found"), wall: med(l, "wall") }, js: l[0].js, files: l[0].files }));
}

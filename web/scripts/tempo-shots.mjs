// Retakes the user guide's Tempo pictures (docs/guide/images: timebase.png,
// tempo-track.png) on the local stack: the demo song with a Time track and a
// locked section, then a ramp, a step and a 7/8 bar on the tempo track, at
// 1440x860, 2x. Run after a change to what they show.
// Usage: node web/scripts/tempo-shots.mjs http://localhost:4173/ [out dir] (API on :8081)

import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const APP = process.argv[2] ?? "http://localhost:4173/";
const OUT = process.argv[3] ?? fileURLToPath(new URL("../../docs/guide/images/", import.meta.url));
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
await page.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
page.on("pageerror", (e) => console.log("error", e.message));
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
await page.click("#demo");
await page.waitForFunction(() => __arrange.model.tracks().length >= 5);
await page.waitForTimeout(1500);

// Timebase: the Vocals on Time, the Chorus locked, and the track menu open on Timebase.
await page.evaluate(() => {
  const m = __arrange.model, v = m.tracks().find((t) => t.name === "Vocals");
  m.setTimebase([v.id], "time");
  const ch = m.markers().find((x) => /verse/i.test(x.name)) ?? m.markers()[1];
  if (ch) m.setMarkerLock([ch.id], true);
});
await page.waitForTimeout(500);
const head = page.locator(`[data-timebase]`).first();
await head.click({ button: "right" });
await page.getByRole("menuitem", { name: "Timebase" }).hover();
await page.waitForTimeout(600);
// As tall as the menu and its Timebase submenu reach (the track menu grew with Output and Show in Track View).
const reach = await page.evaluate(() => Math.max(560, ...[...document.querySelectorAll("[role=menu]")].map((m) => Math.ceil(m.getBoundingClientRect().bottom) + 12)));
await page.screenshot({ path: `${OUT}timebase.png`, clip: { x: 0, y: 0, width: 1000, height: Math.min(860, reach) } });
await page.keyboard.press("Escape");
await page.keyboard.press("Escape");
console.log("saved", `${OUT}timebase.png`);

// The tempo track: a ramp up into the chorus, a step down after it, two bars of 7/8.
await page.evaluate(() => {
  const m = __arrange.model, BAR = 4 * 960;
  m.editTempo([{ tick: 8 * BAR, bpm: 132, ramp: true }, { tick: 16 * BAR, bpm: 100 }]);
  m.editSigs([{ bar: 12, n: 7, d: 8 }, { bar: 14, n: 4, d: 4 }]);
  __arrange.locate(10 * BAR);
});
await page.keyboard.press("w");
await page.waitForTimeout(800);
const cv = await page.locator("#canvas").boundingBox();
const tr = await page.evaluate(() => { const r = __arrange.rows().find((x) => x.kind === "tempo"); return r.y + __arrange.rulerH - __arrange.st.scrollY; });
const pt = await page.evaluate(() => { const p = __arrange.model.tempoMap().points[1], t = __arrange.scene().tempo, r = __arrange.rows().find((x) => x.kind === "tempo");
  const top = r.y + 20, bottom = r.y + r.h - 6; return { x: (p.tick - __arrange.st.scrollTick) * __arrange.st.pxPerTick, y: bottom - ((p.bpm - t.lo) / (t.hi - t.lo)) * (bottom - top) - __arrange.st.scrollY + __arrange.rulerH }; });
await page.mouse.click(cv.x + pt.x, cv.y + pt.y, { button: "right" });
await page.waitForTimeout(500);
await page.screenshot({ path: `${OUT}tempo-track.png`, clip: { x: 0, y: 0, width: 1440, height: Math.round(cv.y + tr + 64 + 230) } });
await page.keyboard.press("Escape");
console.log("saved", `${OUT}tempo-track.png`);
await browser.close();

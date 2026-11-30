// Takes the Plan row's pictures (docs/guide/images: plan-row.png, plan-ask.png) on the local stack: the demo song
// with a plan (sections' vibe words, marks, a tension line, what the mix did, a lock), then the Ask Claude sheet.
// Usage: node web/scripts/plan-shots.mjs http://localhost:4173/ [out dir] (API on :8081)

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
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 30000 });
await page.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
await page.click("#demo");
await page.waitForFunction(() => __arrange.model.tracks().length >= 5);
await page.waitForTimeout(1500);

const bars = await page.evaluate(() => {
  const m = __arrange.model, mk = m.markers();
  const vibes = {}, words = ["dark, dry, close", "lifts, wider", "bright, full", "drops away, sparse", "big, everything"];
  mk.forEach((x, i) => { vibes[x.id] = words[i % words.length]; });
  const tension = Array.from({ length: 64 }, (_, i) => (i < 8 ? 2 : i < 16 ? 4 : i < 24 ? 5 : i < 32 ? 8 : i < 40 ? 3 : 7));
  m.meta.set("scorePlan", {
    chords: [], cues: [],
    energy: [{ from: 1, level: 2 }, { from: 9, level: 4 }, { from: 17, level: "build" }, { from: 25, level: 8 }, { from: 33, level: 3 }, { from: 41, level: 7 }],
    vibes, phrase: 8,
    marks: [{ bar: 9, text: "hats in" }, { bar: 17, text: "bass doubles" }, { bar: 25, text: "everything in" }, { bar: 33, text: "kick out" }],
    locks: [{ from: 33, to: 40 }],
    heard: { tension, marks: { "9": true, "17": false, "25": true, "33": true }, at: Date.now() },
  });
  m.doc.commit();
  __arrange.st.planShow = true;
  __arrange.invalidate?.(true);
  return mk.map((x) => x.name);
});
console.log("sections", bars);
await page.waitForTimeout(800);
await page.screenshot({ path: `${OUT}plan-row.png`, clip: { x: 0, y: 0, width: 1440, height: 420 } });
console.log("saved", `${OUT}plan-row.png`);
await browser.close();

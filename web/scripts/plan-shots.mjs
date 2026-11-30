// Takes the Plan row's pictures (docs/guide/images: plan-row.png, plan-ask.png) on the local stack: the demo song
// with a plan (sections' vibe words, marks, a tension line, what the mix did, a lock), then the Ask Claude sheet.
// plan-menu.png: bars 9-16 selected by a drag and the row's right-click menu. plan-line.png: the Line picker.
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
page.on("console", (m) => { if (m.type() === "error" || m.type() === "warning") console.log(`console ${m.type()}`, m.text()); });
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
    return mk.map((x) => x.name);
});
console.log("sections", bars);
// The first 44 bars in view, so the build, the miss and the lock all show.
const cv = await page.locator("#canvas").boundingBox();
await page.evaluate(() => __arrange.zoomTo(0, 44 * 4 * 960));
await page.waitForTimeout(800);
const geo = await page.evaluate(() => { const st = __arrange.st, r = __arrange.rows().find((x) => x.kind === "plan"); return { ppt: st.pxPerTick, scroll: st.scrollTick, top: r.y + __arrange.rulerH - st.scrollY }; });
await page.screenshot({ path: `${OUT}plan-row.png`, clip: { x: 0, y: 0, width: 1440, height: 440 } });
console.log("saved", `${OUT}plan-row.png`);

// Bars 9-16 selected by a drag across the row's empty band, then its menu (right-click inside the selection).
// Bar lines from the view (st.pxPerTick); the row's marks band, clear of the words and the tension line.
const barX = (bar) => cv.x + ((bar - 1) * 4 * 960 - geo.scroll) * geo.ppt, rowY = cv.y + geo.top + 24;
await page.mouse.move(barX(10.2), rowY); await page.mouse.down();
await page.mouse.move(barX(16.5), rowY, { steps: 8 }); await page.mouse.up();
console.log("selection", await page.evaluate(() => __arrange.st.planSel));
await page.waitForTimeout(300);
await page.mouse.click(barX(12.5), rowY, { button: "right" });
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}plan-menu.png`, clip: { x: 0, y: 0, width: 1440, height: 560 } });
console.log("saved", `${OUT}plan-menu.png`);

// The Ask Claude sheet from that item.
await page.getByText("Ask Claude about Bars 9-16", { exact: false }).first().click();
await page.waitForSelector('[aria-label="Quick words"]', { timeout: 5000 });
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}plan-ask.png` });
console.log("saved", `${OUT}plan-ask.png`);

// plan-line.png (Leo 2026-11-30, "do recs" 7 with 1-4): the header's Line picker open, then Brightness picked and the
// info bar on the line.
await page.keyboard.press("Escape");
await page.waitForTimeout(300);
await page.locator("[data-plan-line]").first().click();
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}plan-line.png`, clip: { x: 0, y: 0, width: 1440, height: 440 } });
console.log("saved", `${OUT}plan-line.png`);
await page.getByRole("option", { name: "Brightness" }).click();
await page.waitForTimeout(400);
await page.mouse.move(barX(5.5), cv.y + geo.top + 70);
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}plan-line-brightness.png` });
console.log("saved", `${OUT}plan-line-brightness.png`, await page.evaluate(() => JSON.stringify(__arrange.model.meta.get("scorePlan").line)));
await browser.close();

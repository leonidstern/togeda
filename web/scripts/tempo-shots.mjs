// Retakes the user guide's Tempo pictures (docs/guide/images: timebase.png)
// on the local stack: the demo song with a Time track and a locked section,
// at 1440x860, 2x. Run after a change to what they show.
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
await page.screenshot({ path: `${OUT}timebase.png`, clip: { x: 0, y: 0, width: 1000, height: 560 } });
await page.keyboard.press("Escape");
await page.keyboard.press("Escape");
console.log("saved", `${OUT}timebase.png`);
await browser.close();

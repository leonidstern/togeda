// The tempo track end to end: showing it, adding, dragging and removing
// tempo changes with the pointer, Step or Ramp from its menu, a time
// signature change typed in, the grid and toolbar following the map, a
// collaborator seeing it, and warped clips keeping their bars.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/tempo-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... tempo-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8098";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const project = randomUUID();
const open = async (user) => {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 1 });
  await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=${RELAY_URL}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
};
const page = await open("anna");
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending).length >= 6, null, { timeout: 30000 });
await page.keyboard.press("w");
await sleep(300);

const rowKinds = () => page.evaluate(() => __arrange.rows().map((r) => r.kind));
ok("a song with one tempo has no tempo track", !(await rowKinds()).includes("tempo"));

// Show it from the ruler's menu.
const cv = await page.locator("#canvas").boundingBox();
const xOf = (tick) => page.evaluate((t) => (t - __arrange.st.scrollTick) * __arrange.st.pxPerTick, tick);
const P = 960, BAR = 4 * P;
await page.mouse.click(cv.x + (await xOf(2 * BAR)), cv.y + 8, { button: "right" });
await page.getByRole("menuitem", { name: "Show Tempo Track" }).click();
await sleep(200);
ok("Show Tempo Track adds the row under the ruler", (await rowKinds())[0] === "tempo");
ok("its header shows the tempo and signature at the playhead", /120 BPM · 4\/4/.test(await page.locator("[data-tempo-here]").innerText()));

/** Screen y of a BPM on the tempo row. */
const yOf = (bpm) => page.evaluate((b) => {
  const r = __arrange.rows().find((x) => x.kind === "tempo"), t = __arrange.scene().tempo;
  const top = r.y + 20, bottom = r.y + r.h - 6;
  return bottom - ((b - t.lo) / (t.hi - t.lo)) * (bottom - top) - __arrange.st.scrollY + __arrange.rulerH;
}, bpm);
const pts = () => page.evaluate(() => __arrange.model.tempoMap().points.map((p) => ({ id: p.id, tick: p.tick, bpm: p.bpm, ramp: p.ramp })));

// Double-click on the line at bar 9 adds a step there.
await page.evaluate(() => { const m = __arrange.model, c = m.clips().find((x) => x.name === "Drums") ?? m.clips()[0]; m.setWarp(c.id, { on: true, mode: "beats", transpose: 0, formants: false }, 120); });
const ends0 = await page.evaluate(() => __arrange.model.clips().map((c) => [c.id, c.span.s, c.span.s + __arrange.model.lengthTicks(c), !!!!(c.warp?.on && c.wb)]));
await page.mouse.dblclick(cv.x + (await xOf(8 * BAR)), cv.y + (await yOf(120)));
await sleep(200);
let p = await pts();
ok("double-click on the line adds a tempo change on the grid", p.length === 1 && p[0].tick === 8 * BAR && Math.abs(p[0].bpm - 120) < 3, JSON.stringify(p));

// Drag it up: a faster tempo, one undo step.
const x9 = cv.x + (await xOf(8 * BAR));
await page.mouse.move(x9, cv.y + (await yOf(p[0].bpm)));
await page.mouse.down();
await page.mouse.move(x9, cv.y + (await yOf(p[0].bpm)) - 10, { steps: 4 });
await page.mouse.move(x9, cv.y + (await yOf(p[0].bpm)) - 20, { steps: 4 });
await page.mouse.up();
await sleep(200);
const dragged = await pts();
ok("dragging a change up raises its tempo and keeps its bar", dragged.length === 1 && dragged[0].bpm > p[0].bpm + 3 && dragged[0].tick === 8 * BAR, JSON.stringify(dragged));
await page.keyboard.press("Meta+z");
await sleep(200);
p = await pts();
ok("one undo puts the drag back", p.length === 1 && p[0].bpm < dragged[0].bpm, JSON.stringify(p));
await page.keyboard.press("Meta+Shift+z");
await sleep(200);

// Right-click: Ramp.
await page.mouse.click(x9, cv.y + (await yOf((await pts())[0].bpm)), { button: "right" });
await page.getByRole("menuitemcheckbox", { name: "Ramp from the Change Before" }).or(page.getByRole("menuitem", { name: "Ramp from the Change Before" })).first().click();
await sleep(200);
p = await pts();
ok("the menu turns a step into a ramp", p[0].ramp === true, JSON.stringify(p));

// The toolbar follows the playhead through the map.
await page.evaluate(() => __arrange.locate(4 * 4 * 960));
await sleep(300);
const mid = await page.evaluate(() => __arrange.model.bpmAt(4 * 4 * 960));
const tempoText = await page.locator("#tempo, [data-field=tempo]").first().innerText().catch(() => "");
ok("half way along the ramp the tempo is half way", Math.abs(mid - (120 + p[0].bpm) / 2) < 0.01, `${mid}`);
ok("the header shows the tempo at the playhead", (await page.locator("[data-tempo-here]").innerText()).startsWith(String(Number(mid.toFixed(2)))), `${await page.locator("[data-tempo-here]").innerText()} ${tempoText}`);

// Warped clips keep their bars; unwarped ones keep their sound's length in time.
const ends1 = await page.evaluate(() => __arrange.model.clips().map((c) => [c.id, c.span.s, c.span.s + __arrange.model.lengthTicks(c), !!!!(c.warp?.on && c.wb)]));
const warpedSame = ends1.filter((c) => c[3]).every((c) => { const o = ends0.find((x) => x[0] === c[0]); return o && o[1] === c[1] && Math.abs(o[2] - c[2]) < 1; });
ok("warped clips keep their bars under the new tempo", warpedSame && ends1.some((c) => c[3]), JSON.stringify(ends1.filter((c) => c[3]).slice(0, 2)));

// A time signature change typed in from the top strip.
await page.mouse.dblclick(cv.x + (await xOf(12 * BAR + 100)), cv.y + (await page.evaluate(() => { const r = __arrange.rows().find((x) => x.kind === "tempo"); return r.y + 8 - __arrange.st.scrollY + __arrange.rulerH; })));
await page.locator("#ask input").fill("7/8");
await sleep(400);
await page.keyboard.press("Enter");
await sleep(300);
const sigs = await page.evaluate(() => __arrange.model.tempoMap().sigs.map((s) => [s.bar, s.n, s.d]));
ok("double-click on the signature strip adds a change on that bar", JSON.stringify(sigs) === "[[12,7,8]]", JSON.stringify(sigs));
const bar14 = await page.evaluate(() => __arrange.model.barsText(12 * 4 * 960 + 7 * 480));
ok("bars after it count in 7/8", bar14 === "14.1.1", bar14);
const gridBar = await page.evaluate(() => { const m = __arrange.model.tempoMap(); return [m.tickOfBar(13), m.tickOfBar(14)]; });
ok("the next bar starts after seven eighths", gridBar[0] === 12 * BAR + 7 * 480 && gridBar[1] === 12 * BAR + 14 * 480, JSON.stringify(gridBar));

// A collaborator sees the map and the tempo track.
const ben = await open("ben");
await ben.waitForFunction(() => __arrange.model.tempoMap().points.length === 1 && __arrange.model.tempoMap().sigs.length === 1, null, { timeout: 10000 });
ok("a collaborator gets the same map", await ben.evaluate(() => __arrange.model.tempoMap().sig()) === await page.evaluate(() => __arrange.model.tempoMap().sig()));
ok("and sees the tempo track, as the song has changes", (await ben.evaluate(() => __arrange.rows().map((r) => r.kind)))[0] === "tempo");

// Option-click removes; Hide Tempo Track hides it.
await page.keyboard.down("Alt");
await page.mouse.click(x9, cv.y + (await yOf((await pts())[0].bpm)));
await page.keyboard.up("Alt");
await sleep(200);
ok("Option-click removes a tempo change", (await pts()).length === 0);
await page.mouse.click(cv.x + (await xOf(2 * BAR)), cv.y + (await yOf(120)), { button: "right" });
await page.getByRole("menuitem", { name: "Hide Tempo Track" }).click();
await sleep(200);
ok("Hide Tempo Track hides it, though the song has a signature change", !(await rowKinds()).includes("tempo"));

console.log(failed ? `${failed} failed` : "all passed");
await browser.close();
process.exit(failed ? 1 : 0);

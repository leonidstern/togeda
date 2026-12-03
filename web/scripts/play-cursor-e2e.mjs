// Play from the cursor (Leo 2026-11-03, picks 1 and 2, as in Live): while
// stopped, Space and the Play button start at the selected time's start,
// else at the insert line a click on a track left, else at the playhead. A
// playhead moved after them (bar numbers, a section, a second Stop) wins
// until the next click. Stop leaves the playhead exactly where it was shown
// and heard (Leo 2026-11-30, "should be exact moment"), in every key set,
// even with a long output latency (here a made-up 250 ms, as Bluetooth).
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/play-cursor-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... play-cursor-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8102";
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
const page = await browser.newPage({ viewport: { width: 1440, height: 860 } });
await page.addInitScript(() => Object.defineProperty(AudioContext.prototype, "outputLatency", { get: () => 0.25 }));
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
await page.keyboard.press("w"); // the whole song on screen
await sleep(300);

const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
const [A, B] = await page.evaluate(() => __arrange.model.tracks().filter((t) => t.kind === "audio" && !t.group && !t.vca).map((t) => t.id));
/** Screen point at a tick on a track's row. */
const at = (track, tick, f = 0.6) => page.evaluate(({ track, tick, f }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + (r.h - 6) * f };
}, { track, tick, f });
const click = async (track, tick) => { const p = await at(track, tick); await page.mouse.click(p.x, p.y); await sleep(150); };
/** Where the song plays now, in bars from the start (fractional), or null when stopped. */
const playing = () => page.evaluate(() => {
  const a = __arrange;
  return a.engine.playing() ? a.model.framesToTicks(a.engine.position()) / a.model.ticksPerBar() : null;
});
const stopTick = () => page.evaluate(() => __arrange.st.stopTick / __arrange.model.ticksPerBar());
/** Starts with `how` and reads where play started (the playhead a moment in, minus the moment). */
async function startWith(how) {
  if (how === "space") await page.keyboard.press("Space");
  else await page.click("#play");
  await page.waitForFunction(() => __arrange.engine.playing(), null, { timeout: 10000 });
  return stopTick(); // play() starts at st.stopTick
}
const stopIt = async () => { await page.keyboard.press("Space"); await page.waitForFunction(() => !__arrange.engine.playing()); await sleep(100); };
/** Stops (as Stop and Space do) right after a frame and gives how far, in ms, Stop put the playhead from where that frame showed it. */
const stopGapMs = async () => {
  const gap = await page.evaluate(async () => {
    const a = __arrange;
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
    const shown = a.scene().playhead;
    a.act.stop();
    return ((a.model.ticksToFrames(a.st.stopTick) - a.model.ticksToFrames(shown)) / a.model.rate()) * 1000;
  });
  await page.waitForFunction(() => !__arrange.engine.playing());
  await sleep(100);
  return gap;
};

// 1. Playhead at bar 1, a click on track A at bar 5: Space plays from bar 5.
await page.evaluate(() => __arrange.locate(0));
await click(A, 4 * bar);
ok("a click on a track leaves the playhead", (await stopTick()) === 0);
ok("Space plays from the insert line", (await startWith("space")) === 4);
await sleep(600);
const pos = await playing();
ok("and the song really plays on from there", pos !== null && pos > 4 && pos < 6, String(pos));
const gap = await stopGapMs();
ok("Stop leaves the playhead where it was shown, not where the engine had got to", Math.abs(gap) < 40, `${gap.toFixed(1)} ms`);
ok("and not back where play started (Pro Tools keys too)", (await stopTick()) > 4.05, String(await stopTick()));

// 2. The line stays: the next Space starts there again; so does the Play button.
ok("the next Space starts at the line again", (await startWith("space")) === 4);
await stopIt();
ok("the Play button starts at the line too", (await startWith("button")) === 4);
await stopIt();

// 2b. Control+N (Stop Returns to Play Start, Mac only, so set here as it does) brings Pro Tools' return back.
await page.evaluate(() => localStorage.setItem("daw.stopReturn", "1"));
ok("with Stop Returns to Play Start on", (await startWith("space")) === 4);
await sleep(600);
await stopIt();
ok("Stop goes back to where play started", (await stopTick()) === 4);
await page.evaluate(() => localStorage.removeItem("daw.stopReturn"));

// 3. A playhead moved after the click (as the bar numbers do) wins until the next click.
await page.evaluate((b) => __arrange.locate(8 * b), bar);
ok("a playhead moved after the click wins", (await startWith("space")) === 8);
await stopIt();
await click(B, 2 * bar);
ok("a new click wins again", (await startWith("space")) === 2);
await stopIt();

// 4. Selected time: Space plays from its start.
const s = await at(A, 6 * bar), e = await at(A, 9 * bar);
await page.mouse.move(s.x, s.y); await page.mouse.down(); await page.mouse.move(e.x, e.y, { steps: 6 }); await page.mouse.up();
await sleep(150);
const r = await page.evaluate(() => __arrange.st.range && [__arrange.st.range.s / __arrange.model.ticksPerBar(), __arrange.st.range.e / __arrange.model.ticksPerBar()]);
ok("a drag selects time", !!r && r[0] === 6, JSON.stringify(r));
ok("Space plays from the selected time's start", (await startWith("space")) === 6);
await stopIt();

// 5. A second Stop (back to the start) wins; Esc clears the line and the playhead plays.
await page.keyboard.press("Escape"); await sleep(100);
await click(A, 3 * bar);
await page.evaluate(() => __arrange.stop()); // a second Stop while stopped: back to the start
ok("after a second Stop, Space plays from the start", (await startWith("space")) === 0);
await stopIt();
await click(A, 3 * bar);
await page.keyboard.press("Escape"); await sleep(100);
await page.evaluate((b) => __arrange.locate(5 * b), bar);
ok("with no line, Space plays from the playhead as before", (await startWith("space")) === 5);
await stopIt();

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

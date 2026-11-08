// Quality-of-life picks end to end (Leo 2026-10-29, "recs"): comments that
// follow Delete Time, Insert Silence and tempo changes, a straight drag to
// another track that keeps the clip's time, Option-drag copies in the
// Sections list, Make Inactive, centering the playhead and Measure Loudness.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/qol-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2], SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... qol-e2e.mjs <app url> [screenshot dir]");
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const PORT = process.env.RELAY_PORT ?? "8105";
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
const page = await (await browser.newContext({ viewport: { width: 1440, height: SHOTS ? 1100 : 860 }, deviceScaleFactor: SHOTS ? 2 : 1 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 4, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";

const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
const at = (track, tick, f) => page.evaluate(({ track, tick, f }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + (r.h - 6) * f };
}, { track, tick, f });
const spans = (track) => page.evaluate((t) => {
  const m = __arrange.model;
  return m.clips().filter((c) => c.span.t === t && !c.lane).map((c) => [c.span.s, Math.round(c.span.s + m.lengthTicks(c))]).sort((a, b) => a[0] - b[0]);
}, track);
const clipsOn = (track) => page.evaluate((t) => __arrange.model.clips().filter((c) => c.span.t === t && !c.lane).sort((a, b) => a.span.s - b.span.s), track);
const markers = () => page.evaluate(() => __arrange.model.markers().map((m) => [m.name, m.tick / __arrange.model.ticksPerBar()]));
const songEnd = () => page.evaluate(() => __arrange.model.songEndTick() / __arrange.model.ticksPerBar());
const select = (keys, range = null) => page.evaluate(({ keys, range }) => { __arrange.st.selection = keys; __arrange.st.range = range; __arrange.act.invalidate(); }, { keys, range });
const command = (id) => page.evaluate((id) => __arrange.command(id), id);
const toast = () => page.textContent("#toast").catch(() => "");
const undo = async () => { await page.keyboard.press(`${mod}+z`); await sleep(300); };
const shot = async (name, clip) => { if (SHOTS) await page.screenshot({ path: join(SHOTS, name), ...(clip ? { clip } : {}) }); };


// 9. Comments on a time follow Delete Time and Insert Silence (and Undo puts them back);
// with a tempo change they stay on their bar, unless they're on a Time track.
const post = (body, s, track = null) => page.evaluate(async ({ body, s, track }) => {
  const c = __arrange.collab();
  c.draft = { k: "time", s, e: null, track };
  await c.post(body);
  return c.threads().find((t) => t.body === body)?.id;
}, { body, s, track });
const where = (id) => page.evaluate((id) => __arrange.collab().threads().find((t) => t.id === id)?.anchor.s, id);
await page.waitForFunction(() => !!__arrange.collab?.()?.canComment?.(), null, { timeout: 20000 }).catch(() => {});
const cLate = await post("After the cut", 20 * bar), cIn = await post("Inside the cut", 9 * bar), cEarly = await post("Before the cut", 2 * bar);
ok("comments posted", !!cLate && !!cIn && !!cEarly);
await select([], { s: 8 * bar, e: 12 * bar, tracks: Object.values(ids) });
await command("delete-time");
await sleep(300);
ok("Delete Time moves a later comment up with the song", (await where(cLate)) === 16 * bar, String((await where(cLate)) / bar));
ok("a comment inside the deleted time lands at the cut", (await where(cIn)) === 8 * bar, String((await where(cIn)) / bar));
ok("an earlier comment stays", (await where(cEarly)) === 2 * bar);
await undo();
ok("Undo puts the comments back", (await where(cLate)) === 20 * bar && (await where(cIn)) === 9 * bar, `${(await where(cLate)) / bar} ${(await where(cIn)) / bar}`);
await select([], { s: 4 * bar, e: 6 * bar, tracks: Object.values(ids) });
await command("insert-time");
await sleep(300);
ok("Insert Silence moves later comments later", (await where(cLate)) === 22 * bar && (await where(cEarly)) === 2 * bar, String((await where(cLate)) / bar));
await undo();
await select([], null);
// A tempo change: a comment on a Bars track stays on its bar; one on a Time track keeps its time.
await page.evaluate((t) => __arrange.model.setTimebase([t], "time"), ids.Keys);
const cTime = await post("On the Keys", 12 * bar, ids.Keys), cBars = await post("On the Drums", 12 * bar, ids.Drums);
const secOf = (tick) => page.evaluate((t) => __arrange.model.tempoMap().frameAt(t) / __arrange.model.rate(), tick);
const sec0 = await secOf(12 * bar);
await page.evaluate(() => __arrange.act.setTempo(100));
await sleep(300);
const tTime = await where(cTime), tBars = await where(cBars);
ok("after a tempo change a comment on a Bars track stays on its bar", tBars === 12 * bar, String(tBars / bar));
ok("and one on a Time track keeps its time", Math.abs((await secOf(tTime)) - sec0) < 0.002, `${await secOf(tTime)} vs ${sec0}`);
await undo();
ok("Undo of the tempo change puts it back", (await where(cTime)) === 12 * bar);
await page.evaluate((t) => __arrange.model.setTimebase([t], "bars"), ids.Keys);

// 8. A clip dragged straight down to another track keeps its time, even off the grid and with a shaky hand.
const bass = (await clipsOn(ids.Bass))[0];
await page.evaluate(({ id, s }) => { __arrange.model.setSpan?.(id, { ...__arrange.model.clips().find((c) => c.id === id).span, s }); }, { id: bass.id, s: bass.span.s + 137 });
await sleep(200);
const off = (await clipsOn(ids.Bass))[0].span.s;
const from = await at(ids.Bass, off + bar / 2, 0.08), to = await at(ids.Guitar ?? ids.Keys, off + bar / 2, 0.5);
await page.mouse.move(from.x, from.y);
await page.mouse.down();
for (let i = 1; i <= 5; i++) await page.mouse.move(from.x + (i % 2 ? 9 : -4), from.y + ((to.y - from.y) * i) / 5);
await page.mouse.up();
await sleep(300);
const moved = await page.evaluate((id) => __arrange.model.clips().find((c) => c.id === id)?.span, bass.id);
ok("a straight drag to another track keeps the clip's time", moved && moved.s === off && moved.t !== ids.Bass, JSON.stringify(moved && { s: moved.s, off }));
await undo();

// 1. Option-drag in the Sections list copies: Chorus dropped on its own lower half lands right after it.
const m0 = await markers(), end0 = await songEnd();
await page.click('[data-section="sections"]');
await page.waitForSelector('[data-item^="sec:"]');
const chorus = await page.evaluate(() => __arrange.model.markers().find((m) => m.name === "Chorus").id);
await page.evaluate((id) => {
  const el = document.querySelector(`[data-item="sec:${id}"]`), r = el.getBoundingClientRect();
  const dataTransfer = new DataTransfer(), xy = { clientX: r.left + 20, clientY: r.bottom - 4, altKey: true };
  el.dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer }));
  el.dispatchEvent(new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer, ...xy }));
  el.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer, ...xy }));
  el.dispatchEvent(new DragEvent("dragend", { bubbles: true, dataTransfer }));
}, chorus);
await sleep(400);
let mk = await markers();
ok("Option-drag copies a section (Chorus right after itself), the rest moves later",
  JSON.stringify(mk) === JSON.stringify([["Intro", 0], ["Verse", 4], ["Chorus", 12], ["Chorus", 20], ["Verse 2", 28], ["Outro", 36]]) && (await songEnd()) === end0 + 8, JSON.stringify(mk));
await shot("section-copy.png", { x: 0, y: 40, width: 300, height: 560 });
await undo();
ok("one undo takes the copy out", JSON.stringify(await markers()) === JSON.stringify(m0));

// 4. Make Inactive: no sound, no solo, greyed header with an Inactive chip; shared and one undo step.
const dr = ids.Drums;
// The track's loudest over the same stretch of the song before and after, longer than a bar (the demo's
// drums hit about once a bar). The headers' meters take the engine's peaks every frame, so one read after
// a wait saw only the last frame's: it failed or passed by where a hit fell. Read every few ms instead.
const peakOf = (id) => page.evaluate(async ([id, t]) => {
  const a = __arrange;
  if (a.engine.playing()) a.stop();
  a.locate(t);
  a.play();
  await new Promise((r) => setTimeout(r, 300));
  let max = 0;
  const end = performance.now() + 2600;
  while (performance.now() < end) { max = Math.max(max, a.engine.peak(id)); await new Promise((r) => setTimeout(r, 4)); }
  return max;
}, [id, 13 * bar]);
const before = await peakOf(dr);
await page.evaluate((id) => { __arrange.st.selection = []; __arrange.act.selectTrack(id); }, dr);
await page.click(`[data-track="${dr}"] [data-rename]`, { button: "right" });
await page.click('[data-menu="make-inactive"]');
await sleep(300);
const after = await peakOf(dr);
ok("Make Inactive silences the track", before > 0.01 && after < 1e-4, `${before} -> ${after}`);
ok("the header shows Inactive", (await page.$(`[data-inactive="${dr}"]`)) !== null);
ok("the track is inactive in the song (shared)", await page.evaluate((id) => __arrange.model.track(id).off === true, dr));
await shot("inactive.png", await page.evaluate((id) => { const r = document.querySelector(`[data-track="${id}"]`).getBoundingClientRect(); return { x: 0, y: r.top - 4, width: 1100, height: r.height * 2 + 8 }; }, dr));
await page.evaluate(() => __arrange.stop());
await undo();
ok("undo makes it active again", await page.evaluate((id) => !__arrange.model.track(id).off, dr));

// 5. Center Playhead (Option+C): the playhead to the middle of the view.
await page.evaluate(() => { __arrange.act.locate?.(20 * __arrange.model.ticksPerBar()); });
await page.evaluate(() => { __arrange.st.stopTick = 20 * __arrange.model.ticksPerBar(); __arrange.st.scrollTick = 0; __arrange.act.invalidate(); });
await page.keyboard.press("Alt+c");
await sleep(200);
const mid = await page.evaluate(() => { const { st } = __arrange; return (st.stopTick - st.scrollTick) * st.pxPerTick / document.querySelector("#canvas").getBoundingClientRect().width; });
ok("Option+C puts the playhead in the middle of the view", Math.abs(mid - 0.5) < 0.02, mid.toFixed(3));

// 6. Measure Loudness… on a range: integrated, true peak, range and sample peak.
await select([], { s: 4 * bar, e: 12 * bar, tracks: Object.values(ids) });
await page.evaluate(() => void __arrange.command("measure-loudness"));
await page.waitForSelector("#ask", { timeout: 30000 });
const text = await page.textContent("#ask");
const lou = await page.evaluate(() => __arrange.lastLoudness?.() ?? null);
ok("Measure Loudness shows the numbers for the range", /Integrated: −?\d+\.\d LUFS/.test(text) && /True peak/.test(text) && /Loudness range/.test(text) && text.includes("5.1.1"), text);
await shot("loudness.png");
await sleep(400);
await page.click("#ask [data-ok]");
await sleep(200);
const loud = await page.evaluate(() => __arrange.lastLoudness?.());
ok("the loudness is a real measurement", loud && Number.isFinite(loud.lufs) && loud.lufs < 0 && loud.truePeak >= loud.samplePeak - 0.5, JSON.stringify(loud));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

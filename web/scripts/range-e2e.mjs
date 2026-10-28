// Range selection end to end (Pro Tools' Selector, Smart Tool halves): the
// top half of a clip or empty space selects time on the tracks it covers;
// Delete, Cut/Copy/Paste, Duplicate, Split (Separate) and Heal work on it;
// the bottom half still moves clips; Option+arrows go to the next hit.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/range-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { join } from "node:path";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... range-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8100";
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
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";

const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
/** Screen point at a tick on a track's row, `f` of the way down the row (0 top, 1 bottom). */
const at = (track, tick, f) => page.evaluate(({ track, tick, f }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + (r.h - 6) * f };
}, { track, tick, f });
const drag = async (a, b) => {
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move((a.x + b.x) / 2, (a.y + b.y) / 2, { steps: 4 });
  await page.mouse.move(b.x, b.y, { steps: 4 });
  await page.mouse.up();
};
/** Clips on a track (not take lanes) as [start, end] in ticks. */
const spans = (track) => page.evaluate((t) => {
  const m = __arrange.model;
  return m.clips().filter((c) => c.span.t === t && !c.lane).map((c) => [c.span.s, Math.round(c.span.s + m.lengthTicks(c))]).sort((a, b) => a[0] - b[0]);
}, track);
const range = () => page.evaluate(() => __arrange.st.range);
const covered = (sp, s, e) => sp.some(([a, b]) => a < e && b > s);

// Fit the song so bars 6 to 9 are on screen.
await page.keyboard.press("w");
await sleep(300);
const bass0 = await spans(ids.Bass), keys0 = await spans(ids.Keys);
const S = 6 * bar, E = 7 * bar; // bar 7 to bar 8
ok("Bass and Keys have audio in bar 7", covered(bass0, S, E) && covered(keys0, S, E), JSON.stringify({ bass0, keys0 }));

// 1. The top half of a clip selects time across the tracks the drag covers.
await drag(await at(ids.Bass, S + bar / 64, 0.2), await at(ids.Keys, E - bar / 64, 0.2));
let r = await range();
ok("dragging a clip's top half selects time, snapped, on the tracks covered", r && r.s === S && r.e === E && r.tracks.join() === [ids.Bass, ids.Keys].join(), JSON.stringify(r));
ok("the clips stay where they were", JSON.stringify(await spans(ids.Bass)) === JSON.stringify(bass0));
if (SHOTS) { // the user guide's picture (docs/guide/images/range.png), zoomed in on it
  await page.evaluate(({ S, bar }) => { const { st } = __arrange; st.pxPerTick = 1000 / (8 * bar); st.scrollTick = S - 3 * bar; __arrange.act.invalidate(); }, { S, bar });
  await sleep(500);
  const a = await at(ids.Drums, S, 0), b = await at(ids.Keys, S, 1);
  await page.screenshot({ path: join(SHOTS, "range.png"), clip: { x: 0, y: a.y - 66, width: 1440, height: b.y - a.y + 76 } });
  await page.keyboard.press("w");
  await sleep(300);
}

// 2. Delete takes out just that time; Cmd+Z brings it back.
await page.keyboard.press("Delete");
const bassDel = await spans(ids.Bass), keysDel = await spans(ids.Keys);
ok("Delete removes the audio in the range, the clips cut at its edges",
  !covered(bassDel, S, E) && !covered(keysDel, S, E) && covered(bassDel, S - bar, S) && covered(bassDel, E, E + bar),
  JSON.stringify(bassDel));
ok("other tracks keep theirs", covered(await spans(ids.Drums), S, E));
await page.keyboard.press(`${mod}+z`);
await sleep(200);
ok("one undo brings it back", JSON.stringify(await spans(ids.Bass)) === JSON.stringify(bass0) && JSON.stringify(await spans(ids.Keys)) === JSON.stringify(keys0));

// 3. Cmd+E with a range splits at both its edges; Cmd+J heals the pieces back into one clip.
await page.evaluate(({ S, E, t }) => { __arrange.st.range = { s: S, e: E, tracks: t }; __arrange.st.selection = []; }, { S, E, t: [ids.Bass] });
await page.keyboard.press(`${mod}+e`);
const split = await spans(ids.Bass);
ok("Split cuts the clips at the range's edges", split.length === bass0.length + 2 && split.some(([a, b]) => a === S && b === E), JSON.stringify(split));
await page.keyboard.press(`${mod}+a`);
await page.keyboard.press(`${mod}+j`);
await sleep(200);
const healed = await spans(ids.Bass);
ok("Heal joins pieces of one clip lying end to end", JSON.stringify(healed) === JSON.stringify(bass0), JSON.stringify(healed));

// 4. Copy a range and paste it at the playhead on another track; Duplicate puts a copy right after it.
await drag(await at(ids.Bass, S + bar / 64, 0.2), await at(ids.Bass, E - bar / 64, 0.2));
await page.keyboard.press(`${mod}+c`);
await page.evaluate(({ t, at }) => { __arrange.st.selectedTrack = t; __arrange.locate(at); }, { t: ids.Guitar, at: 12 * bar });
await page.keyboard.press(`${mod}+v`);
const pasted = await page.evaluate((t) => __arrange.model.clips().filter((c) => c.span.t === t && c.span.s === 12 * __arrange.model.ticksPerBar())
  .map((c) => Math.round(__arrange.model.lengthTicks(c))), ids.Guitar);
ok("Copy and Paste put just the range's audio at the playhead", pasted.length === 1 && Math.abs(pasted[0] - (E - S)) <= 1, JSON.stringify(pasted));
await page.keyboard.press(`${mod}+z`);
await drag(await at(ids.Bass, S + bar / 64, 0.2), await at(ids.Bass, E - bar / 64, 0.2));
await page.keyboard.press(`${mod}+d`);
r = await range();
const dup = await spans(ids.Bass);
ok("Duplicate copies the range right after it and the range follows", r && r.s === E && r.e === E + (E - S) && dup.some(([a, b]) => a === E && b === 2 * E - S), JSON.stringify({ r, dup }));
await page.keyboard.press(`${mod}+z`);

// 5. A click in the top half moves the playhead; the bottom half still drags the clip.
await page.keyboard.press("Escape");
ok("Esc clears the range", !(await range()));
const p = await at(ids.Bass, S + bar / 2, 0.2);
await page.mouse.click(p.x, p.y);
const head = await page.evaluate(() => __arrange.st.stopTick);
ok("a click in a clip's top half moves the playhead there", Math.abs(head - (S + bar / 2)) <= bar / 16, `${head}`);
const first = bass0.find(([a, b]) => a <= S && b >= E);
await drag(await at(ids.Bass, first[0] + bar / 4, 0.75), await at(ids.Bass, first[0] + bar / 4 + bar, 0.75));
const moved = await spans(ids.Bass);
ok("dragging a clip's bottom half moves it", moved.some(([a]) => a === first[0] + bar), JSON.stringify(moved));
await page.keyboard.press(`${mod}+z`);

// 6. Delete Time and Insert Silence work on the whole song: every track, automation and sections after the range move.
{
  const drums0 = await spans(ids.Drums);
  const snap = () => page.evaluate(() => ({ markers: __arrange.model.markers().map((m) => m.tick),
    auto: __arrange.model.autoLane(__arrange.model.tracks()[0].id, "vol")?.pts.map((p) => p.tick) ?? [] }));
  await page.evaluate((t) => __arrange.model.editAuto(__arrange.model.tracks()[0].id, "vol", { put: [{ tick: t, v: -6 }] }), 10 * bar);
  const before = await snap();
  await page.evaluate(({ S, E, t }) => { __arrange.st.range = { s: S, e: E, tracks: t }; __arrange.st.selection = []; }, { S, E, t: [ids.Bass] });
  await page.keyboard.press(`${mod}+Shift+Backspace`);
  await sleep(200);
  const del = await snap(), drumsDel = await spans(ids.Drums);
  const end0 = drums0[drums0.length - 1][1];
  ok("Delete Time takes the time out of every track", drumsDel.length === 2 && drumsDel[0][1] === S && drumsDel[1][0] === S && drumsDel[1][1] === end0 - bar,
    JSON.stringify(drumsDel));
  ok("automation and sections after it move up", del.auto.includes(9 * bar) && del.markers.every((t, i) => before.markers[i] < E ? t <= before.markers[i] : t === before.markers[i] - bar),
    JSON.stringify({ before, del }));
  await page.keyboard.press(`${mod}+z`);
  await sleep(200);
  ok("one undo puts it back", JSON.stringify(await spans(ids.Drums)) === JSON.stringify(drums0) && JSON.stringify(await snap()) === JSON.stringify(before));
  await page.evaluate(({ S, E, t }) => { __arrange.st.range = { s: S, e: E, tracks: t }; __arrange.st.selection = []; }, { S, E, t: [ids.Bass] });
  await page.keyboard.press(`${mod}+i`);
  await sleep(200);
  const ins = await snap(), drumsIns = await spans(ids.Drums);
  ok("Insert Silence adds the range's length of nothing on every track", drumsIns.length === 2 && drumsIns[0][1] === S && drumsIns[1][0] === E && drumsIns[1][1] === end0 + bar,
    JSON.stringify(drumsIns));
  ok("automation and sections from there move later", ins.auto.includes(11 * bar) && ins.markers.every((t, i) => (before.markers[i] >= S ? t === before.markers[i] + bar : t === before.markers[i])),
    JSON.stringify({ before, ins }));
  await page.keyboard.press(`${mod}+z`);
  await page.keyboard.press("Escape");
}

// 7. Option+→ goes to the next hit in the selected track's audio; with Shift it selects up to it.
await page.evaluate((t) => { __arrange.st.selectedTrack = t; __arrange.locate(0); }, ids.Drums);
let hit = 0;
for (let i = 0; i < 20 && !hit; i++) {
  await page.keyboard.press("Alt+ArrowRight");
  await sleep(150);
  hit = await page.evaluate(() => __arrange.st.stopTick);
}
ok("Option+→ moves the playhead to the next hit", hit > 0 && hit < bar, `${hit} (a bar is ${bar})`);
await page.keyboard.press("Shift+Alt+ArrowRight");
r = await range();
ok("Shift+Option+→ selects from there to the hit after it", r && r.s === hit && r.e > hit && r.tracks.join() === ids.Drums, JSON.stringify(r));
await page.keyboard.press("Alt+ArrowLeft");
ok("Option+← goes back", (await page.evaluate(() => __arrange.st.stopTick)) < hit + 1);

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

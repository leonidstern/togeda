// Ardour's edit details end to end (Leo 2026-10-29, "do recs"): section
// edits and the Sections list, Normalize, Lock Clips, Quantize Clip Starts,
// Trim to Next/Previous Clip, Close Gaps, Remove Gaps, Select All After
// Insert Line, selection history, moving tracks, Solo Safe and the range's
// flags on the bar numbers.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/ardour-edits-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2], SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... ardour-edits-e2e.mjs <app url> [screenshot dir]");
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const PORT = process.env.RELAY_PORT ?? "8104";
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

await page.keyboard.press("w");
await sleep(300);
const m0 = await markers(), end0 = await songEnd();

// 1. Sections: duplicate, move earlier and later, delete with its time; each one undo step.
const verse = await page.evaluate(() => __arrange.model.markers().find((m) => m.name === "Verse").id);
await page.evaluate((k) => __arrange.act.section(k, "duplicate"), verse);
await sleep(300);
let m = await markers();
ok("Duplicate Section puts a copy right after it and moves the rest later",
  JSON.stringify(m) === JSON.stringify([["Intro", 0], ["Verse", 4], ["Verse", 12], ["Chorus", 20], ["Verse 2", 28], ["Outro", 36]]) && (await songEnd()) === end0 + 8, JSON.stringify(m));
const keysDup = await spans(ids.Keys);
ok("every track's audio is copied with it", keysDup[0][0] === 0 && keysDup[keysDup.length - 1][1] === 40 * bar, JSON.stringify(keysDup.map((x) => x.map((t) => t / bar))));
await undo();
ok("one undo takes the copy out", JSON.stringify(await markers()) === JSON.stringify(m0) && (await songEnd()) === end0);
const intro = await page.evaluate(() => __arrange.model.markers().find((m) => m.name === "Intro").id);
await page.evaluate((k) => __arrange.act.moveSection(k, __arrange.model.markers().find((m) => m.name === "Verse").id, true), intro);
await sleep(300);
m = await markers();
ok("a section dropped after another swaps places with it", JSON.stringify(m) === JSON.stringify([["Verse", 0], ["Intro", 8], ["Chorus", 12], ["Verse 2", 20], ["Outro", 28]]) && (await songEnd()) === end0, JSON.stringify(m));
const bassMoved = await spans(ids.Bass);
ok("its clips move with it (the bass, which came in with the verse, now starts the song)", bassMoved[0][0] === 0, JSON.stringify(bassMoved.map((x) => x.map((t) => t / bar))));
await undo();
ok("one undo puts it back", JSON.stringify(await markers()) === JSON.stringify(m0) && JSON.stringify(await spans(ids.Bass)) === JSON.stringify([[4 * bar, 28 * bar]]));
const chorus = await page.evaluate(() => __arrange.model.markers().find((m) => m.name === "Chorus").id);
await page.evaluate((k) => __arrange.act.section(k, "delete-time"), chorus);
await sleep(300);
m = await markers();
ok("Delete Section and Its Time takes its 8 bars out of the song", JSON.stringify(m) === JSON.stringify([["Intro", 0], ["Verse", 4], ["Verse 2", 12], ["Outro", 20]]) && (await songEnd()) === end0 - 8, JSON.stringify(m));
await undo();
ok("undo brings it back", JSON.stringify(await markers()) === JSON.stringify(m0));

// The Sections list in the browser panel: drag Outro above Chorus.
await page.click('[data-section="sections"]');
await page.waitForSelector('[data-item^="sec:"]');
ok("the Sections list shows every section in order", JSON.stringify(await page.$$eval('[data-item^="sec:"]', (els) => els.map((e) => e.textContent.split("Bar")[0])))
  === JSON.stringify(["Intro", "Verse", "Chorus", "Verse 2", "Outro"]));
await shot("sections-list.png", { x: 0, y: 40, width: 300, height: 520 });
const outro = await page.evaluate(() => __arrange.model.markers().find((m) => m.name === "Outro").id);
// The browser's own drag events, dropped on the top half of Chorus's row (Playwright's mouse drag doesn't carry custom types here).
await page.evaluate(({ from, to }) => {
  const src = document.querySelector(`[data-item="sec:${from}"]`), dst = document.querySelector(`[data-item="sec:${to}"]`), r = dst.getBoundingClientRect();
  const dataTransfer = new DataTransfer(), xy = { clientX: r.left + 20, clientY: r.top + 4 };
  src.dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer }));
  dst.dispatchEvent(new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer, ...xy }));
  dst.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer, ...xy }));
  src.dispatchEvent(new DragEvent("dragend", { bubbles: true, dataTransfer }));
}, { from: outro, to: chorus });
await sleep(400);
m = await markers();
ok("dragging Outro above Chorus in the list moves it there", JSON.stringify(m) === JSON.stringify([["Intro", 0], ["Verse", 4], ["Outro", 12], ["Chorus", 16], ["Verse 2", 24]]), JSON.stringify(m));
await undo();
ok("undo restores the order", JSON.stringify(await markers()) === JSON.stringify(m0));

// 2. Lock Clips: a locked clip doesn't nudge or drag, and says so; the name shows it.
const [bass] = await clipsOn(ids.Bass);
await select([bass.id]);
await command("clip-lock");
await sleep(200);
ok("Lock Clips locks it for everyone (shared field)", await page.evaluate((id) => __arrange.model.clips().find((c) => c.id === id).lock === true, bass.id));
ok("its name bar says Locked", await page.evaluate((id) => __arrange.scene().clips.find((c) => c.clipId === id)?.name.startsWith("Locked · "), bass.id));
await page.keyboard.press("ArrowRight");
await sleep(200);
ok("Nudge leaves a locked clip where it is", JSON.stringify(await spans(ids.Bass)) === JSON.stringify([[4 * bar, 28 * bar]]));
ok("and a toast says why", (await toast()).includes("locked"), await toast());
const nb = await at(ids.Bass, 6 * bar, 0.05), nb2 = await at(ids.Bass, 8 * bar, 0.05);
await page.mouse.move(nb.x, nb.y); await page.mouse.down(); await page.mouse.move(nb2.x, nb2.y, { steps: 6 }); await page.mouse.up();
await sleep(200);
ok("dragging it by its name bar doesn't move it either", JSON.stringify(await spans(ids.Bass)) === JSON.stringify([[4 * bar, 28 * bar]]), JSON.stringify(await spans(ids.Bass)));
await shot("lock.png", { x: 0, y: 60, width: 1000, height: 260 });
await select([bass.id]);
await command("clip-lock");
await page.keyboard.press("ArrowRight");
await sleep(200);
ok("unlocked, it nudges again", (await spans(ids.Bass))[0][0] > 4 * bar);
await undo();

// 3. Normalize: clip gain so the clip peaks at -1 dBFS.
const [keys] = await clipsOn(ids.Keys);
await select([keys.id]);
await command("normalize");
await page.waitForSelector('#ask input[data-field="peak"]');
await shot("normalize.png");
await page.fill('#ask input[data-field="peak"]', "-1");
await sleep(350);
await page.keyboard.press("Enter");
await page.waitForFunction((id) => __arrange.model.clips().find((c) => c.id === id).gainDb !== 0, keys.id, { timeout: 10000 }).catch(() => {});
const norm = await page.evaluate((id) => {
  const { model, media } = __arrange, c = model.clips().find((x) => x.id === id), a = media.get(c.blob);
  let p = 0;
  for (const ch of a.channels.slice(0, 2)) for (let f = c.span.o; f < c.span.o + c.span.n; f++) p = Math.max(p, Math.abs(ch[f]));
  return { gain: c.gainDb, peak: 20 * Math.log10(p) + c.gainDb };
}, keys.id);
ok("Normalize sets clip gain so the peak is at -1 dBFS", Math.abs(norm.peak + 1) < 0.1, JSON.stringify(norm));
await undo();
ok("one undo puts the gain back", await page.evaluate((id) => __arrange.model.clips().find((c) => c.id === id).gainDb === 0, keys.id));

// 4. Quantize Clip Starts to Grid.
const [gtr] = await clipsOn(ids.Guitar);
await page.evaluate(({ id, s }) => { const m = __arrange.model, c = m.clips().find((x) => x.id === id); m.placeClips([{ id, span: { ...c.span, s } }]); }, { id: gtr.id, s: 12 * bar + 100 });
await select([gtr.id]);
await command("quantize-starts");
await sleep(200);
const gs = (await spans(ids.Guitar))[0][0];
ok("Quantize Clip Starts moves the start to the nearest grid line", gs === 12 * bar, String(gs / bar));

// 5. Trim to Next / Previous Clip and 6. Close Gaps: two pieces of the bass with a 2-bar gap.
await page.evaluate(({ id, bar }) => {
  const m = __arrange.model, right = m.split([id], 10 * bar)[0], c = m.clips().find((x) => x.id === right);
  m.placeClips([{ id: right, span: { ...c.span, s: 12 * bar } }]);
}, { id: bass.id, bar });
let [L, R] = await clipsOn(ids.Bass);
await select([L.id]);
await command("trim-next");
await sleep(200);
ok("Trim End to Next Clip reaches the next clip", JSON.stringify((await spans(ids.Bass))[0]) === JSON.stringify([4 * bar, 12 * bar]), JSON.stringify(await spans(ids.Bass)));
await undo();
await select([R.id]);
await command("trim-prev");
await sleep(200);
ok("Trim Start to Previous Clip reaches back to the clip before", (await spans(ids.Bass))[1][0] === 10 * bar, JSON.stringify(await spans(ids.Bass)));
await undo();
await select([L.id, R.id]);
await command("close-gaps");
await sleep(300);
const closed = await clipsOn(ids.Bass);
ok("Close Gaps makes each clip meet the next", Math.round(closed[0].span.s + (await page.evaluate((c) => __arrange.model.lengthTicks(c), closed[0]))) === 12 * bar);
ok("with a crossfade where they meet", closed[1].xf !== null && closed[1].xf !== undefined && closed[1].xf > 0, JSON.stringify(closed[1].xf));
await undo();
ok("one undo opens the gap again", JSON.stringify(await spans(ids.Bass)) === JSON.stringify([[4 * bar, 10 * bar], [12 * bar, 30 * bar]]), JSON.stringify(await spans(ids.Bass)));

// 9. Remove Gaps on the Bass track: its 4 s gap shrinks to 0.3 s, only that track moves.
await select([]);
await page.evaluate((id) => { __arrange.st.selectedTrack = id; __arrange.st.trackSel = []; }, ids.Bass);
await command("remove-gaps");
await page.waitForSelector('#ask input[data-field="over"]');
await shot("remove-gaps.png");
await sleep(350);
await page.keyboard.press("Enter");
await sleep(400);
const after = await spans(ids.Bass), gap = after[1][0] - after[0][1];
const want = await page.evaluate((t) => __arrange.model.ticksFor(t, 48000 * 0.3), 10 * bar);
ok("Remove Gaps leaves 0.3 s between the bass pieces", Math.abs(gap - want) <= 1, `${gap} vs ${want}`);
ok("other tracks stay where they are", JSON.stringify(await spans(ids.Keys)) === JSON.stringify([[0, 32 * bar]]));
await undo();
ok("one undo puts the gap back", (await spans(ids.Bass))[1][0] === 12 * bar);
[L, R] = await clipsOn(ids.Bass);

// 10. Select All After Insert Line: every clip starting from bar 11 on, on every track.
await page.evaluate((t) => { __arrange.st.selectedTrack = null; __arrange.st.trackSel = []; __arrange.locate(t); }, 11 * bar);
await command("select-after");
let sel = await page.evaluate(() => __arrange.st.selection);
ok("Select All After Insert Line picks the clips starting after it", sel.length === 2 && sel.includes(R.id) && sel.includes(gtr.id), JSON.stringify(sel));

// 11. Selection history: back twice, forward once.
await select([]);
for (const id of [L.id, R.id, gtr.id]) {
  const c = (await clipsOn(id === gtr.id ? ids.Guitar : ids.Bass)).find((x) => x.id === id);
  const p = await at(c.span.t, c.span.s + bar, 0.05);
  await page.mouse.click(p.x, p.y);
  await sleep(150);
}
ok("three clicks select three clips in turn", JSON.stringify(await page.evaluate(() => __arrange.st.selection)) === JSON.stringify([gtr.id]));
await page.keyboard.press(`${mod}+Alt+KeyZ`); await sleep(100);
await page.keyboard.press(`${mod}+Alt+KeyZ`); await sleep(100);
ok("Cmd+Option+Z twice steps back two selections", JSON.stringify(await page.evaluate(() => __arrange.st.selection)) === JSON.stringify([L.id]));
await page.keyboard.press(`${mod}+Alt+Shift+KeyZ`); await sleep(100);
ok("with Shift it steps forward again", JSON.stringify(await page.evaluate(() => __arrange.st.selection)) === JSON.stringify([R.id]));

// 12. Move Selected Tracks Up and Down.
const order = () => page.evaluate(() => __arrange.model.tracks().map((t) => t.name));
await page.evaluate((id) => { __arrange.st.selectedTrack = id; __arrange.st.trackSel = []; }, ids.Keys);
await page.keyboard.press(`${mod}+Alt+ArrowUp`); await sleep(200);
ok("Option+Cmd+Up moves the selected track up", JSON.stringify(await order()) === JSON.stringify(["Drums", "Keys", "Bass", "Vocals", "Guitar"]), JSON.stringify(await order()));
await page.keyboard.press(`${mod}+Alt+ArrowDown`); await sleep(100);
await page.keyboard.press(`${mod}+Alt+ArrowDown`); await sleep(200);
ok("Option+Cmd+Down moves it down", JSON.stringify(await order()) === JSON.stringify(["Drums", "Bass", "Vocals", "Keys", "Guitar"]), JSON.stringify(await order()));
await undo(); await undo(); await undo();
ok("each move is one undo step", JSON.stringify(await order()) === JSON.stringify(["Drums", "Bass", "Keys", "Vocals", "Guitar"]), JSON.stringify(await order()));

// 13. Solo Safe: Cmd-click on S; soloing Drums leaves Keys playing, Bass silent.
await page.evaluate(() => __arrange.act.invalidate());
await sleep(200);
await page.click(`#headers [data-solo="${ids.Keys}"]`, { modifiers: [mod] });
await sleep(300);
ok("Cmd-click on S makes the track solo safe (shared), not soloed", await page.evaluate((id) => __arrange.model.track(id).safe === true && !__arrange.st.solo.has(id), ids.Keys));
ok("its S shows an outline", await page.$(`#headers [data-solo="${ids.Keys}"][data-safe]`) !== null);
await page.evaluate((t) => { __arrange.locate(t); __arrange.play(); }, 13 * bar);
await sleep(1500);
await page.evaluate((ids) => { for (const id of Object.values(ids)) __arrange.engine.peak(id); }, ids);
await sleep(1200);
const open = await page.evaluate((ids) => Object.fromEntries(Object.entries(ids).map(([n, id]) => [n, __arrange.engine.peak(id)])), ids);
ok("with nothing soloed every track plays", open.Drums > 0.01 && open.Bass > 0.01 && open.Keys > 0.01, JSON.stringify(open));
await page.evaluate(() => __arrange.stop());
await page.click(`#headers [data-solo="${ids.Drums}"]`);
await page.evaluate((t) => { __arrange.locate(t); __arrange.play(); }, 13 * bar);
await sleep(1500);
await page.evaluate((ids) => { for (const id of Object.values(ids)) __arrange.engine.peak(id); }, ids);
// The drums are a warped loop: right after a locate their render can take a moment, so the
// peaks gather (highest per track) for up to 6 s until the drums have been heard.
const peaks = {};
for (let k = 0; k < 10 && !(peaks.Drums > 0.01); k++) {
  await sleep(600);
  const p = await page.evaluate((ids) => Object.fromEntries(Object.entries(ids).map(([n, id]) => [n, __arrange.engine.peak(id)])), ids);
  for (const [n, v] of Object.entries(p)) peaks[n] = Math.max(peaks[n] ?? 0, v);
}
await page.evaluate(() => __arrange.stop());
ok("soloing Drums keeps the solo-safe Keys playing", peaks.Drums > 0.01 && peaks.Keys > 0.01, JSON.stringify(peaks));
ok("and mutes the other tracks", peaks.Bass < 0.001 && peaks.Guitar < 0.001, JSON.stringify(peaks));
await shot("solo-safe.png", { x: 0, y: 60, width: 640, height: 300 });
await page.click(`#headers [data-solo="${ids.Drums}"]`);

// 17. The range's flags on the bar numbers drag its edges.
await select([], { s: 6 * bar, e: 9 * bar, tracks: [ids.Bass] });
await sleep(200);
const flag = await page.evaluate(({ s }) => {
  const { st } = __arrange, cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (s - st.scrollTick) * st.pxPerTick + 2, y: cv.top + 18 + 3 };
}, { s: 6 * bar });
await shot("range-flags.png", { x: 260, y: 60, width: 900, height: 200 });
const to = await at(ids.Bass, 5 * bar, 0.5);
await page.mouse.move(flag.x, flag.y); await page.mouse.down(); await page.mouse.move(to.x, flag.y, { steps: 6 }); await page.mouse.up();
await sleep(200);
const rr = await page.evaluate(() => __arrange.st.range);
ok("dragging the start flag moves the range's start, the same tracks", rr && rr.s === 5 * bar && rr.e === 9 * bar && rr.tracks.join() === ids.Bass, JSON.stringify(rr));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Range selection end to end (Pro Tools' Selector): a clip below its name bar,
// or empty space, selects time on the tracks it covers (as in Live);
// Delete, Cut/Copy/Paste, Duplicate, Split (Separate) and Heal work on it;
// the name bar moves clips; Option+arrows go to the next hit;
// F crossfades where clips meet.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/range-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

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

// 1. A clip below its name bar selects time across the tracks the drag covers.
await drag(await at(ids.Bass, S + bar / 64, 0.35), await at(ids.Keys, E - bar / 64, 0.35));
let r = await range();
ok("dragging a clip below its name bar selects time, snapped, on the tracks covered", r && r.s === S && r.e === E && r.tracks.join() === [ids.Bass, ids.Keys].join(), JSON.stringify(r));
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
await drag(await at(ids.Bass, S + bar / 64, 0.35), await at(ids.Bass, E - bar / 64, 0.35));
await page.keyboard.press(`${mod}+c`);
// With the range still selected, Cmd+V pastes at its start (Pro Tools): clear it, as a click on Guitar would.
await page.evaluate(({ t, at }) => { __arrange.st.range = null; __arrange.st.selection = []; __arrange.st.selectedTrack = t; __arrange.locate(at); }, { t: ids.Guitar, at: 12 * bar });
await page.mouse.move(700, 15); // off the tracks: Cmd+V goes to the track under the mouse, else the selected one (Leo 2026-11-02)
await page.keyboard.press(`${mod}+v`);
await sleep(300); // the paste waits for the browser's paste event (files copied in Finder)
const pasted = await page.evaluate((t) => __arrange.model.clips().filter((c) => c.span.t === t && c.span.s === 12 * __arrange.model.ticksPerBar())
  .map((c) => Math.round(__arrange.model.lengthTicks(c))), ids.Guitar);
ok("Copy and Paste put just the range's audio at the playhead", pasted.length === 1 && Math.abs(pasted[0] - (E - S)) <= 1, JSON.stringify(pasted));
await page.keyboard.press(`${mod}+z`);
await drag(await at(ids.Bass, S + bar / 64, 0.35), await at(ids.Bass, E - bar / 64, 0.35));
await page.keyboard.press(`${mod}+d`);
r = await range();
const dup = await spans(ids.Bass);
ok("Duplicate copies the range right after it and the range follows", r && r.s === E && r.e === E + (E - S) && dup.some(([a, b]) => a === E && b === 2 * E - S), JSON.stringify({ r, dup }));
await page.keyboard.press(`${mod}+z`);

// 5. A click on the tracks leaves the playhead alone (Leo 2026-10-28); only the name bar drags the clip.
await page.keyboard.press("Escape");
ok("Esc clears the range", !(await range()));
const head0 = await page.evaluate(() => __arrange.st.stopTick);
const p = await at(ids.Bass, S + bar / 2, 0.35);
await page.mouse.click(p.x, p.y);
const head = await page.evaluate(() => __arrange.st.stopTick);
ok("a click in a clip leaves the playhead where it was", head === head0, `${head0} → ${head}`);
const first = bass0.find(([a, b]) => a <= S && b >= E);
const before = await spans(ids.Bass);
await drag(await at(ids.Bass, first[0] + bar / 4, 0.75), await at(ids.Bass, first[0] + bar / 4 + bar, 0.75));
const kept = await spans(ids.Bass);
ok("dragging a clip's bottom half selects time and leaves the clip", JSON.stringify(kept) === JSON.stringify(before) && !!(await range()), JSON.stringify(kept));
await page.keyboard.press("Escape");
{
  const title = async (tick) => { const q = await at(ids.Bass, tick, 0); return { x: q.x, y: q.y + 7 }; }; // in the 15 px name bar
  await drag(await title(first[0] + bar / 4), await title(first[0] + bar / 4 + bar));
  const byName = await spans(ids.Bass);
  ok("dragging a clip by its name bar moves it", byName.some(([a]) => a === first[0] + bar) && !(await range()), JSON.stringify(byName));
  await page.keyboard.press(`${mod}+z`);
}

// 5b. The play strip draws a new loop only after a short hold, so a slip while clicking isn't a loop (Leo 2026-10-28).
{
  const strip = async (tick) => { const q = await at(ids.Bass, tick, 0); return { x: q.x, y: (await page.evaluate(() => document.querySelector("#canvas").getBoundingClientRect().top + __arrange.rulerH)) - 4 }; };
  const loop0 = await page.evaluate(() => JSON.stringify(__arrange.st.loop));
  const a = await strip(S + 2 * bar), b = await strip(S + 3 * bar);
  const putBack = () => page.evaluate((l) => { const o = JSON.parse(l); __arrange.act.setLoop(o.s, o.e); if (__arrange.st.loop.on !== o.on) __arrange.act.toggleLoop(); }, loop0);
  // A drag takes over the 0.3 s hold on a slow CI runner, so the hold is made long for this one.
  await page.evaluate(() => __arrange.loopHold(5000));
  const t0 = Date.now();
  await drag(a, b);
  const quick = Date.now() - t0, loop1 = await page.evaluate(() => JSON.stringify(__arrange.st.loop));
  await page.evaluate(() => __arrange.loopHold(300));
  ok("a quick drag in the play strip doesn't draw a loop", loop1 === loop0 && quick < 5000, `${quick} ms, ${loop1}`);
  await putBack();
  await page.click("#stop");
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await sleep(400);
  await page.mouse.move(b.x, b.y, { steps: 4 });
  await page.mouse.up();
  const L = await page.evaluate(() => __arrange.st.loop);
  ok("press, hold, then drag draws the loop", L.on && L.s === S + 2 * bar && L.e === S + 3 * bar, JSON.stringify(L));
  await putBack();
}

// 5a. Clip View, as Live's: dragging across the waveform selects time on the clip; only its bar numbers move the playhead.
{
  const p0 = await at(ids.Bass, first[0] + bar / 4, 0.6);
  await page.mouse.click(p0.x, p0.y);
  await page.waitForSelector("#clip-editor", { timeout: 5000 });
  const ed = await page.locator("#clip-editor").boundingBox();
  const head1 = await page.evaluate(() => __arrange.st.stopTick);
  await drag({ x: ed.x + ed.width * 0.3, y: ed.y + ed.height * 0.6 }, { x: ed.x + ed.width * 0.6, y: ed.y + ed.height * 0.6 });
  const r = await range();
  ok("dragging in the Clip View selects time on the clip, not the playhead", r && r.tracks.join() === ids.Bass && r.s >= first[0] && r.e <= first[1] && r.e > r.s
    && (await page.evaluate(() => __arrange.st.stopTick)) === head1 && !!(await page.$("#clip-editor")), JSON.stringify(r));
  await page.mouse.click(ed.x + ed.width * 0.5, ed.y + 10);
  ok("a click on the Clip View's bar numbers moves the playhead", (await page.evaluate(() => __arrange.st.stopTick)) !== head1);
  await page.mouse.click(ed.x + ed.width * 0.5, ed.y + ed.height * 0.6);
  ok("a click on the waveform clears the range", !(await range()));
}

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
  await page.keyboard.press("Tab");
  await sleep(150);
  hit = await page.evaluate(() => __arrange.st.stopTick);
}
ok("Tab moves the playhead to the next hit", hit > 0 && hit < bar, `${hit} (a bar is ${bar})`);
await page.keyboard.press("Shift+Alt+ArrowRight");
r = await range();
ok("Shift+Option+→ selects from there to the hit after it", r && r.s === hit && r.e > hit && r.tracks.join() === ids.Drums, JSON.stringify(r));
await page.keyboard.press("Alt+ArrowLeft");
ok("Option+← goes back", (await page.evaluate(() => __arrange.st.stopTick)) < hit + 1);

// 8. F crossfades where selected clips meet: 10 ms up to the edit, both clips heard across it.
{
  await page.keyboard.press("Escape");
  // The edit goes 20 ms after a note starts, so there is sound on both sides of it.
  const T = await (await page.waitForFunction(({ t, from }) => {
    const { model, media, engine } = __arrange, c = model.clips().find((x) => x.span.t === t && !x.lane);
    const on = engine.warps.onsets(media, c.blob), f = on && [...on].find((x) => c.span.s + model.srcToTicks(c, x - c.span.o) > from);
    return f ? Math.round(c.span.s + model.srcToTicks(c, f - c.span.o + model.rate() / 50)) : null;
  }, { t: ids.Bass, from: S + bar / 4 }, { timeout: 20000 })).jsonValue();
  const xfades = (pred) => page.waitForFunction((p) => __arrange.scene().xfades.find(new Function("x", `return ${p}`)) ?? null, pred, { timeout: 3000 })
    .then((h) => h.jsonValue()).catch(() => null);
  const rms = (lo, hi) => page.evaluate(async ({ lo, hi }) => {
    const { model, media, engine } = __arrange;
    await engine.warps.idle();
    const m = engine.prepareExport(model, media);
    const i = engine.trackIndexOf(model.tracks().find((x) => x.name === "Bass").id);
    const a0 = model.ticksToFrames(lo), a1 = model.ticksToFrames(hi);
    const ch = m._daw_export_begin(i, 1, 1, 2, 0, 48000), out = m._malloc(4096 * 2 * 4);
    let pos = 0, sum = 0, n = 0;
    for (;;) {
      const got = m._daw_export_render(4096, 1, 1, out);
      if (!got) break;
      for (let k = 0; k < got; k++, pos++) if (pos >= a0 && pos < a1) { const v = m.HEAPF32[(out >> 2) + k * ch]; sum += v * v; n++; }
      if (pos >= a1) break;
    }
    m._daw_export_end();
    m._free(out);
    return 10 * Math.log10(sum / Math.max(1, n) || 1e-12);
  }, { lo, hi });
  const ms10 = await page.evaluate(() => __arrange.model.framesToTicks(__arrange.model.rate() / 100));
  const whole = await rms(T - ms10, T);
  await page.evaluate(({ T, t }) => { __arrange.st.range = null; __arrange.st.selection = []; __arrange.st.selectedTrack = t; __arrange.locate(T); }, { T, t: ids.Bass });
  const one = bass0.find(([a, b]) => a < T && b > T);
  await page.evaluate(({ one, t }) => { const c = __arrange.model.clips().find((x) => x.span.t === t && x.span.s === one && !x.lane); __arrange.st.selection = [c.id]; }, { one: one[0], t: ids.Bass });
  await page.keyboard.press(`${mod}+e`);
  await page.keyboard.press(`${mod}+a`);
  await page.keyboard.press("f");
  const mine = await xfades(`Math.abs(x.e - ${T}) <= 1`);
  ok("F crossfades the edit: 10 ms, ending at it", mine && Math.abs(T - mine.s - ms10) <= 1, JSON.stringify({ T, ms10, mine }));
  const crossed = await rms(T - ms10, T);
  ok("across it both clips play at the same level (a cut in one recording: equal gain)", Math.abs(crossed - whole) < 1, `${whole.toFixed(1)} dB before, ${crossed.toFixed(1)} dB crossfaded`);
  if (SHOTS) {
    await page.evaluate(({ T, ms10 }) => { const { st } = __arrange; st.pxPerTick = 600 / (8 * ms10); st.scrollTick = T - 4 * ms10; st.selection = []; __arrange.act.invalidate(); }, { T, ms10 });
    await sleep(500);
    const a = await at(ids.Drums, T, 0), b = await at(ids.Keys, T, 1);
    await page.screenshot({ path: join(SHOTS, "crossfade.png"), clip: { x: 0, y: a.y - 66, width: 1000, height: b.y - a.y + 76 } });
    await page.keyboard.press("w");
    await sleep(300);
  }
  // With a range across the edit, the crossfade spans the range.
  await page.evaluate(({ T, d, t }) => { __arrange.st.range = { s: T - d, e: T + d, tracks: t }; __arrange.st.selection = []; }, { T, d: bar / 32, t: [ids.Bass] });
  await page.keyboard.press("f");
  const wide = await xfades(`Math.abs(x.s - ${T - bar / 32}) <= 1`);
  ok("with a range, the crossfade covers it", wide && Math.abs(wide.e - (T + bar / 32)) <= 1, JSON.stringify(wide));
  await page.evaluate(() => __arrange.command("remove-crossfade"));
  await sleep(500);
  ok("Remove Crossfades takes it off", !(await page.evaluate((T) => __arrange.scene().xfades.some((x) => Math.abs(x.e - T) <= 200), T)));
  // Slip the audio after the edit, so the two sides differ: the crossfade is equal power, and both are heard in it.
  await page.evaluate(({ T, t }) => {
    const m = __arrange.model, c = m.clips().find((x) => x.span.t === t && !x.lane && Math.abs(x.span.s - T) <= 1);
    m.setSpan(c.id, { ...c.span, o: c.span.o + 6000, n: c.span.n - 6000 });
    __arrange.st.range = null; __arrange.st.selection = [c.id];
  }, { T, t: ids.Bass });
  await sleep(300);
  const plain = await rms(T - ms10, T);
  await page.keyboard.press("f");
  const eqp = await xfades(`Math.abs(x.e - ${T}) <= 1 && !x.lin`);
  const mixed = await rms(T - ms10, T);
  ok("between different audio the crossfade is equal power, the clip after it heard before the edit",
    eqp && Math.abs(mixed - plain) > 0.1 && mixed > plain - 3, `${plain.toFixed(2)} dB without, ${mixed.toFixed(2)} dB with`);

  // 9. Fixes from the 2026-10-28 tests.
  // Separate on a clip with a gain line keeps it playing as one (E1), and Heal gives back the same line (R5).
  await page.evaluate(() => { __arrange.st.selection = []; __arrange.st.range = null; });
  const g = await page.evaluate(({ t, bar }) => {
    const { model: m, media, engine } = __arrange;
    const c = m.clips().filter((x) => x.span.t === t && !x.lane).sort((a, b) => b.span.n - a.span.n)[0];
    m.setClip(c.id, { gp: [[c.span.o + 1000, -3], [c.span.o + c.span.n - 1000, -3]] });
    const on = engine.warps.onsets(media, c.blob) ?? [];
    const f = [...on].find((x) => x > c.span.o + m.ticksToSrc(c, bar) && x < c.span.o + c.span.n - m.ticksToSrc(c, bar));
    return { id: c.id, at: Math.round(c.span.s + m.srcToTicks(c, (f ?? c.span.o + c.span.n / 2) - c.span.o + m.rate() / 50)) };
  }, { t: ids.Bass, bar });
  const w = bar / 128;
  const oneClip = await rms(g.at - w, g.at + w);
  const right = await page.evaluate(({ id, at }) => __arrange.model.split([id], at)[0], g);
  const cut = await rms(g.at - w, g.at + w);
  ok("Separate on a clip with a gain line leaves no level hole", right && Math.abs(cut - oneClip) < 0.3, `${oneClip.toFixed(2)} dB whole, ${cut.toFixed(2)} dB cut`);
  const healed = await page.evaluate(({ id, right }) => { const m = __arrange.model; m.heal([id, right]); return m.clips().find((c) => c.id === id)?.gp.length; }, { id: g.id, right });
  ok("Heal gives back the clip's own gain line, not both pieces' lines", healed === 2, `${healed} points`);

  // A right-click on a clip inside a range keeps the range and offers Delete Time (A4).
  const rs = g.at - bar, re = g.at + bar;
  await page.evaluate(({ s, e, t }) => { __arrange.st.range = { s, e, tracks: [t] }; __arrange.st.selection = []; __arrange.invalidate?.(); }, { s: rs, e: re, t: ids.Bass });
  const inside = await at(ids.Bass, g.at, 0.5);
  await page.mouse.click(inside.x, inside.y, { button: "right" });
  await page.waitForSelector("[role=menu]", { timeout: 3000 }).catch(() => null);
  const items = await page.locator("[role=menu] [role=menuitem]").allTextContents();
  ok("a right-click inside a range keeps it and offers Delete Time", !!(await range()) && items.some((x) => x.includes("Delete Time")), items.join(", "));
  await page.keyboard.press("Escape");
  // Undo after Delete Time keeps the range.
  await page.evaluate(({ s, e, t }) => { __arrange.st.range = { s, e, tracks: [t] }; }, { s: rs, e: re, t: ids.Bass });
  await page.keyboard.press(`${mod}+Shift+Backspace`);
  await sleep(200);
  await page.keyboard.press(`${mod}+z`);
  await sleep(200);
  const back = await range();
  ok("undo after Delete Time keeps the range", back && back.s === rs && back.e === re, JSON.stringify(back));
  await page.keyboard.press("Escape");

  // Header volume: a wheel run is saved (A3).
  const vol = page.locator('input[aria-label="Volume Bass"]').first();
  const v0 = await page.evaluate((t) => __arrange.model.track(t).volumeDb, ids.Bass);
  await vol.hover();
  await page.mouse.wheel(0, -100);
  await page.mouse.wheel(0, -100);
  await sleep(1500);
  const v1 = await page.evaluate((t) => __arrange.model.track(t).volumeDb, ids.Bass);
  ok("the header's volume box saves a wheel run", v1 > v0, `${v0} dB to ${v1} dB`);

  // Two people at once (A1, A2), merged the way the relay does.
  const merged = await page.evaluate(({ bar }) => {
    const m = __arrange.model, Doc = m.doc.constructor, Model = m.constructor;
    const docs = [new Doc(), new Doc()];
    for (const d of docs) d.import(m.doc.export({ mode: "snapshot" }));
    const [a, b] = docs.map((d, i) => new Model(d, i ? "b" : "a"));
    const lastOf = (x) => x.clips().filter((c) => !c.lane).sort((p, q) => q.span.s - p.span.s)[0];
    const last = lastOf(a), mk = a.markers().at(-1);
    const track = a.tracks()[0].id;
    a.editAuto(track, "vol", { put: [{ tick: 20 * bar, v: -6 }] });
    for (const d of docs) d.import(docs[0].export({ mode: "update" }));
    // a takes out bar 2 and b bar 4; b also moves the last clip a bar later.
    a.deleteTime(bar, 2 * bar);
    b.deleteTime(3 * bar, 4 * bar);
    const lb = b.clips().find((c) => c.id === last.id);
    b.setSpan(last.id, { ...lb.span, s: lb.span.s + bar });
    // a records a Touch pass over bars 30 to 32 while b draws a point in it.
    a.editAuto(track, "vol", { put: [{ tick: 30 * bar, v: 0 }, { tick: 32 * bar, v: 0 }], range: [30 * bar, 32 * bar] });
    b.editAuto(track, "vol", { put: [{ tick: 31 * bar, v: 6 }] });
    const ua = docs[0].export({ mode: "update" }), ub = docs[1].export({ mode: "update" });
    docs[0].import(ub); docs[1].import(ua);
    const pts = (x) => x.autoLane(track, "vol").pts.map((p) => [p.tick, p.v]);
    return {
      clip: [last.span.s, a.clips().find((c) => c.id === last.id).span.s, b.clips().find((c) => c.id === last.id).span.s],
      marker: mk && [mk.tick, a.markers().find((x) => x.id === mk.id)?.tick, b.markers().find((x) => x.id === mk.id)?.tick],
      pts: [pts(a), pts(b)],
    };
  }, { bar });
  const [c0, ca, cb] = merged.clip;
  ok("two Delete Times at once both apply, and a move made meanwhile is kept", ca === cb && ca === c0 - bar, JSON.stringify(merged.clip));
  ok("sections after both move by both", !merged.marker || (merged.marker[1] === merged.marker[2] && merged.marker[1] === merged.marker[0] - 2 * bar), JSON.stringify(merged.marker));
  const [pa, pb] = merged.pts;
  ok("a Touch pass hides a point drawn in it at the same time, the same for both", JSON.stringify(pa) === JSON.stringify(pb) && !pa.some(([, v]) => v === 6)
    && pa.some(([t]) => t === 18 * bar), JSON.stringify(pa));
}

// Names take the keyboard (scenario run 2026-10-28: typed names ran as shortcuts).
await page.evaluate(() => { __arrange.st.range = null; document.activeElement?.blur(); });
await page.keyboard.press(`${mod}+Alt+KeyT`);
await page.keyboard.type("Lead Vox");
await page.keyboard.press("Enter");
await sleep(300);
ok("New Audio Track opens its name for typing", await page.evaluate(() => __arrange.model.tracks().some((t) => t.name === "Lead Vox")),
  await page.evaluate(() => __arrange.model.tracks().map((t) => t.name).join(", ")));
const marks0 = await page.evaluate(() => __arrange.model.markers().length);
await page.keyboard.press("Space");
await sleep(500);
await page.keyboard.press("NumpadEnter");
await sleep(100);
await page.keyboard.press("Space");
await sleep(300);
ok("Keypad Enter while playing adds a section without a name field, and Space still stops",
  await page.evaluate((n) => __arrange.model.markers().length === n + 1 && !__arrange.engine.playing() && !document.getElementById("inline-edit"), marks0));

// Clip gain on a range inside a clip: points at the range's edges, the clip's own gain unchanged (Pro Tools).
const gainClip = await page.evaluate(({ t, bar }) => {
  const m = __arrange.model, c = m.clips().find((x) => x.span.t === t && !x.lane);
  m.setClip(c.id, { gp: [], gainDb: 0 });
  __arrange.st.selection = [];
  __arrange.st.range = { s: c.span.s + bar, e: c.span.s + 2 * bar, tracks: [t] };
  return c.id;
}, { t: ids.Keys, bar });
await page.keyboard.press("Control+Shift+ArrowUp"); // Control on a Mac too (Pro Tools)
await sleep(300);
const g = await page.evaluate((id) => { const c = __arrange.model.clips().find((x) => x.id === id); return { gainDb: c.gainDb, gp: c.gp }; }, gainClip);
ok("clip gain on part of a clip steps the range up 1 dB with points at its edges", g.gainDb === 0 && g.gp.length === 4
  && g.gp[0][1] === 0 && g.gp[1][1] === 1 && g.gp[2][1] === 1 && g.gp[3][1] === 0, JSON.stringify(g));
await page.evaluate(() => { __arrange.st.range = null; });

// Clip View Start trims the clip's start, the audio staying put (Leo 2026-10-28: it moved the clip).
const was0 = await page.evaluate((id) => ({ ...__arrange.model.clips().find((x) => x.id === id).span }), gainClip);
const spot = await page.evaluate((id) => {
  const c = __arrange.scene().clips.find((x) => x.clipId === id || x.key === id), r = __arrange.rows()[c.row];
  return { x: (Math.max(c.s, __arrange.st.scrollTick) - __arrange.st.scrollTick) * __arrange.st.pxPerTick + 40, y: __arrange.rulerH + r.y - __arrange.st.scrollY + r.h / 2 };
}, gainClip);
const cv = await page.locator("#canvas").boundingBox();
await page.mouse.click(cv.x + spot.x, cv.y + spot.y);
await page.waitForSelector("#clip-start", { timeout: 2000 }).catch(() => {});
if (!(await page.$("#clip-start"))) { await page.evaluate(() => __arrange.command("detail-view")); await page.waitForSelector("#clip-start", { timeout: 4000 }).catch(() => {}); }
const startField = await page.$("#clip-start");
if (startField) {
  await startField.focus();
  await startField.fill(String(Math.floor(was0.s / bar) + 2)); // a bar later
  await startField.press("Enter");
  await sleep(300);
}
const now0 = await page.evaluate((id) => ({ ...__arrange.model.clips().find((x) => x.id === id).span }), gainClip);
const cut0 = now0.o - was0.o;
ok("Clip View Start trims the start: the clip starts a bar later and its audio stays where it was",
  !!startField && now0.s === was0.s + bar && cut0 > 0 && now0.n === was0.n - cut0, JSON.stringify({ was0, now0 }));

// The overview's box keeps its size while it's dragged, wobbling up and down and past the song's end (Leo 2026-10-28).
const ov = await page.locator("#overview").boundingBox();
if (ov) {
  await page.evaluate(() => { __arrange.st.scrollTick = 0; __arrange.st.pxPerTick = 0.05; __arrange.act.invalidate(); });
  await sleep(300);
  const span = () => page.evaluate(() => { const c = document.querySelector("#canvas"); return c.clientWidth / __arrange.st.pxPerTick; });
  const w0 = await span(), x0 = await page.evaluate(() => __arrange.st.scrollTick);
  const total = await page.evaluate(() => Math.max(__arrange.model.songEndTick() + 4 * __arrange.model.ticksPerBar(), 1));
  const boxX = ov.x + Math.max(4, (x0 + w0 / 2) / total * ov.width);
  await page.mouse.move(boxX, ov.y + ov.height / 2);
  await page.mouse.down();
  for (let i = 1; i <= 12; i++) await page.mouse.move(boxX + i * 60, ov.y + ov.height / 2 + (i % 2 ? 9 : -9));
  await page.mouse.up();
  await sleep(200);
  const w1 = await span();
  ok("dragging the overview's box moves it and keeps its size", Math.abs(w1 - w0) / w0 < 0.01, `${Math.round(w0)} -> ${Math.round(w1)} ticks`);
}

// The info bar shows a time selection as Live's status bar does (Leo 2026-10-28).
{
  const t = await page.evaluate(() => __arrange.model.tracks()[0].id);
  // 18.4.1 to 19.3.2 in 4/4 at 120 BPM: 0.3.1 long, 1.625 s.
  await page.evaluate((t) => { const b = __arrange.model.ticksPerBar(), q = b / 4; __arrange.st.range = { s: 17 * b + 3 * q, e: 18 * b + 2 * q + q / 4, tracks: [t] }; __arrange.st.selection = []; __arrange.act.invalidate(); }, t);
  await sleep(300);
  const text = (await page.textContent("#info-sel").catch(() => "")) ?? "";
  ok("the info bar shows the time selection's start, end, length and duration", /Time Selection\s*Start: 18\.4\.1\s*End: 19\.3\.2\s*Length: 0\.3\.1\s*\(Duration: 0:01:625\)/.test(text), text);
  await page.evaluate(() => { __arrange.st.range = null; __arrange.act.invalidate(); });
}

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

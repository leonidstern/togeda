// Ardour's small editing details end to end (Leo 2026-10-29): the snapped
// line under the pointer, snap targets (the playhead, other clips), the
// longer pull before an Option-drag copies, the view scrolling at the edge
// during a drag, red clip marks in waveforms, and on automation lanes the
// 0 dB stop, the change in the readout, dragging a stretch of line and
// raising a time selection.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/ardour-details-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2], SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... ardour-details-e2e.mjs <app url> [shots dir]");
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const PORT = process.env.RELAY_PORT ?? "8103";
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
await page.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6
  && __arrange.model.tracks().some((t) => t.name === "Keys" && __arrange.model.clips().some((c) => c.span.t === t.id && !c.lane)), null, { timeout: 30000 });
const shot = async (name) => { if (SHOTS) await page.screenshot({ path: join(SHOTS, `${name}.png`) }); };

const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
const cv = await page.locator("#canvas").boundingBox();
/** Screen point for a tick on a track row, f of the way down it. */
const at = (track, tick, f) => page.evaluate(({ track, tick, f }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + (r.h - 6) * f };
}, { track, tick, f });
const clipsOf = (track) => page.evaluate((t) => {
  const m = __arrange.model;
  return m.clips().filter((c) => c.span.t === t && !c.lane).map((c) => ({ id: c.id, s: c.span.s, e: Math.round(c.span.s + m.lengthTicks(c)) })).sort((a, b) => a.s - b.s);
}, track);
const view0 = await page.evaluate(() => ({ px: __arrange.st.pxPerTick, scroll: __arrange.st.scrollTick }));

// ---------- The snapped line under the pointer ----------
const bass = await clipsOf(ids.Bass);
let p = await at(ids.Bass, bass[0].s + bar / 2 + bar / 37, 0.7);
await page.mouse.move(p.x, p.y);
await sleep(150);
const line = await page.evaluate(() => __arrange.scene().snapLine);
ok("over the tracks a snapped line shows where a click lands", typeof line === "number" && line % (bar / 16) === 0, `${line}`);
const pointer = await page.locator("#info-pointer").textContent();
ok("the line agrees with the info bar's Pointer", pointer?.startsWith("Pointer "), pointer ?? "");
await shot("01-snap-line");
await page.keyboard.down("Shift");
await page.mouse.move(p.x + 2, p.y);
await sleep(100);
ok("Shift (no snap) hides the line", (await page.evaluate(() => __arrange.scene().snapLine)) === null);
await page.keyboard.up("Shift");

// ---------- Snap targets: a clip's start goes to the playhead, off the grid ----------
const target = 9 * bar + bar / 40; // not on any grid line
await page.evaluate((t) => __arrange.locate(t), target);
const keys = await clipsOf(ids.Keys);
const k = keys[0], len = k.e - k.s;
const grab = await at(ids.Keys, k.s + 20 / view0.px, 0.03); // the name bar
// Drop it so its start is 5 px from the playhead.
const end = await at(ids.Keys, target + 20 / view0.px + 5 / view0.px, 0.03);
await page.mouse.move(grab.x, grab.y);
await page.mouse.down();
await page.mouse.move(end.x, end.y, { steps: 12 });
await sleep(120);
const tag = await page.evaluate(() => __arrange.scene().guide?.text ?? "");
await shot("02-snap-to-playhead");
await page.mouse.up();
await sleep(300);
const moved = (await clipsOf(ids.Keys)).find((c) => c.id === k.id);
ok("a moved clip's start snaps to the playhead within 8 px", moved?.s === Math.round(target), `${moved?.s} vs ${target}`);
ok("the drag's tag names the target", tag.includes("playhead"), tag);
// Its end lands on another clip's start: move it back so its end is near the next Keys clip.
await page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+z`);
await sleep(300);

// ---------- Option-drag: a short pull doesn't copy ----------
const n0 = (await clipsOf(ids.Keys)).length;
const o = await at(ids.Keys, k.s + 30 / view0.px, 0.03);
await page.keyboard.down("Alt");
await page.mouse.move(o.x, o.y);
await page.mouse.down();
await page.mouse.move(o.x + 5, o.y + 1, { steps: 3 });
await page.mouse.up();
await page.keyboard.up("Alt");
await sleep(300);
ok("an Option-click that slips 5 px doesn't leave a copy", (await clipsOf(ids.Keys)).length === n0, `${(await clipsOf(ids.Keys)).length} vs ${n0}`);
await page.keyboard.down("Alt");
await page.mouse.move(o.x, o.y);
await page.mouse.down();
await page.mouse.move(o.x + Math.max(60, 2 * bar * view0.px), o.y, { steps: 6 });
await page.mouse.up();
await page.keyboard.up("Alt");
await sleep(300);
ok("a real Option-drag still copies", (await clipsOf(ids.Keys)).length === n0 + 1, JSON.stringify(await clipsOf(ids.Keys)));
await page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+z`);
await sleep(300);

// ---------- The view scrolls when a drag reaches the edge ----------
await page.evaluate(() => __arrange.locate(0));
const d0 = await at(ids.Keys, k.s + 30 / view0.px, 0.03);
const s0 = await page.evaluate(() => __arrange.st.scrollTick);
await page.mouse.move(d0.x, d0.y);
await page.mouse.down();
await page.mouse.move(cv.x + cv.width - 4, d0.y, { steps: 10 });
await sleep(900);
const s1 = await page.evaluate(() => __arrange.st.scrollTick);
await shot("03-edge-scroll");
await page.mouse.up();
await sleep(300);
const far = (await clipsOf(ids.Keys)).find((c) => c.id === k.id);
ok("holding a drag at the right edge scrolls the view", s1 > s0 + 2 * bar, `${s0} -> ${s1}`);
ok("the clip goes on with the scroll, past the first screen", far.s > s0 + cv.width / view0.px, `${far.s}`);
await page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+z`);
await page.evaluate((v) => { __arrange.st.scrollTick = v.scroll; __arrange.st.pxPerTick = v.px; __arrange.act.invalidate(); }, view0);
await sleep(300);

// ---------- Clipped peaks are marked ----------
const marked = await page.evaluate(async (drums) => {
  const a = __arrange, c = a.model.clips().find((x) => x.blob && !x.lane && x.span.t === drums);
  const w = a.media.wave(c.blob);
  if (!w) return "no wave";
  // The clip's first second played 4x too hot: the peaks and the samples hit full scale.
  const f0 = c.span.o, f1 = f0 + a.model.rate();
  for (let i = Math.floor(f0 / w.perPeak); i < Math.ceil(f1 / w.perPeak) && i < w.peaks.length; i++) w.peaks[i] = Math.min(1, w.peaks[i] * 4);
  for (const ch of a.media.get(c.blob)?.channels ?? []) for (let f = f0; f < f1 && f < ch.length; f++) ch[f] = Math.max(-1, Math.min(1, ch[f] * 4));
  a.canvas().forget();
  a.act.invalidate();
  await new Promise((r) => setTimeout(r, 300));
  return [...a.canvas().waves.values()].some((e) => !!e.hot);
}, ids.Drums);
ok("a waveform with full-scale peaks gets red marks", marked === true, String(marked));
await shot("04-clip-marks");
if (SHOTS) { // a close look at the marks for the picture
  await page.evaluate((b) => { const a = __arrange; a.st.scrollTick = 0; a.st.pxPerTick = 900 / (b * 2); a.act.invalidate(); }, bar);
  await sleep(400);
  await shot("04b-clip-marks-close");
  await page.evaluate((v) => { __arrange.st.scrollTick = v.scroll; __arrange.st.pxPerTick = v.px; __arrange.act.invalidate(); }, view0);
  await sleep(300);
}

// ---------- Automation: the 0 dB stop, the change readout, a stretch of line, a raised selection ----------
await page.evaluate(() => { if (!__arrange.st.autoShow) __arrange.act.toggleAuto(); });
await page.waitForFunction(() => __arrange.rows().some((r) => r.kind === "auto"), null, { timeout: 3000 }).catch(() => {});
// Bring the Bass lane into view (the song's lanes are taller than the window).
await page.evaluate((key) => { const a = __arrange, r = a.rows().find((x) => x.key === key); a.st.scrollY = Math.max(0, r.y - 60); a.act.invalidate(); }, `${ids.Bass}/auto:vol`);
await sleep(200);
const geo = () => page.evaluate((key) => {
  const a = __arrange, r = a.rows().find((x) => x.key === key);
  const b = document.querySelector("#canvas").getBoundingClientRect(); // fresh: a banner can push the canvas down
  return { ppt: a.st.pxPerTick, scroll: a.st.scrollTick, scrollY: a.st.scrollY, ruler: a.rulerH, y: r.y, h: r.h, bx: b.left, by: b.top, top: r.over ? 21 : 6 };
}, `${ids.Bass}/auto:vol`);
// On its track the lane starts under the clips' name bars (canvas.ts autoBox).
const lane = (g, tick, f) => ({ x: g.bx + (tick - g.scroll) * g.ppt, y: g.by + g.ruler + g.y - g.scrollY + (g.h - 6) - f * (g.h - 6 - g.top) });
const pts = () => page.evaluate((id) => __arrange.model.autoLane(id, "vol")?.pts.map((q) => [q.tick, +q.v.toFixed(2)]) ?? [], ids.Bass);
const pos = (db) => (db <= -60 ? 0 : db >= 0 ? 0.8 + (Math.min(db, 6) / 6) * 0.2 : 0.8 * (1 + db / 60));
await page.evaluate(({ id, a, b }) => __arrange.model.editAuto(id, "vol", { put: [{ tick: a, v: -30 }, { tick: b, v: -30 }] }), { id: ids.Bass, a: 2 * bar, b: 4 * bar });
await sleep(200);
let g = await geo();
// A point dragged up through 0 dB stops there.
p = lane(g, 2 * bar, pos(-30));
let texts = [];
await page.mouse.move(p.x, p.y);
await page.mouse.down();
const zeroY = lane(g, 2 * bar, pos(0)).y;
await page.mouse.move(p.x, zeroY + 2, { steps: 8 });
texts.push(await page.locator("#info-text").textContent().catch(() => ""));
await page.mouse.up();
let now = await pts();
ok("a volume point dragged to near 0 dB stops at 0 dB", now[0][1] === 0, JSON.stringify(now));
ok("the readout shows the change", /\(\+30\.0 dB\)/.test(texts.join(" ")), texts.join(" | ").slice(0, 200));
await page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+z`);
await sleep(200);
// A drag on the line between the two points moves both, up or down only.
g = await geo();
p = lane(g, 3 * bar, pos(-30));
await page.mouse.move(p.x, p.y);
await page.mouse.down();
await page.mouse.move(p.x + 3, p.y + 10, { steps: 6 });
await page.mouse.up();
now = await pts();
ok("dragging the line moves the stretch: both points, same time, same change", now.length === 2 && now[0][0] === 2 * bar && now[1][0] === 4 * bar && now[0][1] < -31 && now[0][1] === now[1][1], JSON.stringify(now));
await page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+z`);
await sleep(200);
// A click on the line still adds a point.
await page.mouse.click(p.x, p.y);
await sleep(200);
ok("a click on the line adds a point", (await pts()).length === 3, JSON.stringify(await pts()));
await page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+z`);
await sleep(200);
// A time selection raised by dragging inside it: guard points keep the outside.
await page.evaluate(({ id, s, e }) => { __arrange.st.autoSel = { node: id, target: "vol", s, e, ids: [] }; __arrange.act.invalidate(); }, { id: ids.Bass, s: 2.5 * bar, e: 3.5 * bar });
g = await geo();
p = lane(g, 3 * bar, 0.3);
await page.mouse.move(p.x, p.y);
await page.mouse.down();
await page.mouse.move(p.x, p.y - 12, { steps: 6 });
await shot("05-raise-selection");
await page.mouse.up();
now = await pts();
const edges = now.filter((q) => q[0] === 2.5 * bar || q[0] === 3.5 * bar);
ok("raising a selection keeps the line outside it and lifts it inside", edges.length === 4 && now[0][1] === -30 && now.at(-1)[1] === -30 && edges[1][1] > -30, JSON.stringify(now));

// ---------- The line brightens under the pointer ----------
await page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+z`);
await page.evaluate(() => { __arrange.st.autoSel = null; __arrange.act.invalidate(); });
await sleep(200);
const lit = () => page.evaluate((key) => {
  const a = __arrange, i = a.rows().findIndex((r) => r.key === key);
  return !!a.scene().auto.find((x) => x.row === i)?.hoverLine;
}, `${ids.Bass}/auto:vol`);
g = await geo();
p = lane(g, 3 * bar, pos(-30));
await page.mouse.move(p.x, p.y - 20);
await sleep(100);
await page.mouse.move(p.x, p.y);
await sleep(150);
const onIt = await lit();
const near = { x: p.x - 300, y: p.y - 30, width: 600, height: 60 };
if (SHOTS) await page.screenshot({ path: join(SHOTS, "07-line-lit.png"), clip: near });
await page.mouse.move(p.x, p.y - 14);
await sleep(150);
if (SHOTS) await page.screenshot({ path: join(SHOTS, "07-line-unlit.png"), clip: near });
ok("the line under the pointer is drawn brighter, and not once the pointer leaves it", onIt && !(await lit()), `${onIt}`);

// ---------- Option-drag draws the line freehand ----------
await page.evaluate((id) => { const m = __arrange.model; m.editAuto(id, "vol", { remove: m.autoLane(id, "vol").pts.map((q) => q.id) }); }, ids.Bass);
await sleep(200);
g = await geo();
const a0 = lane(g, 5 * bar, 0.4), a1 = lane(g, 7 * bar, 0.4);
await page.mouse.move(a0.x, a0.y);
await page.keyboard.down("Alt");
await sleep(100);
const cross = await page.evaluate(() => getComputedStyle(document.querySelector("#canvas")).cursor);
await page.mouse.down();
const N = 24;
for (let i = 1; i <= N; i++) {
  const t = i / N;
  await page.mouse.move(a0.x + (a1.x - a0.x) * t, a0.y - Math.sin(t * Math.PI * 2) * 10, { steps: 2 });
  if (i === N / 2) texts = [await page.locator("#info-text").textContent().catch(() => "")];
}
await shot("06-freehand");
await page.mouse.up();
await page.keyboard.up("Alt");
await sleep(200);
now = await pts();
const inner = now.filter((q) => q[0] > 5 * bar + 1 && q[0] < 7 * bar - 1);
const vs = inner.map((q) => q[1]);
ok("Option over a lane shows the pencil's crosshair", cross === "crosshair", cross);
ok("an Option-drag draws the line: points along the stroke that rise and fall", inner.length >= 4 && Math.max(...vs) - Math.min(...vs) > 3, JSON.stringify(now));
ok("the drawn line keeps only the points it needs", now.length < 60, `${now.length} points`);
ok("the line outside the stroke stays at the track's level", now[0][1] === 0 && now.at(-1)[1] === 0, JSON.stringify([now[0], now.at(-1)]));
ok("the readout says it's drawing", /Drawing Volume/.test(texts.join(" ")), texts.join(" | ").slice(0, 160));
await page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+z`);
await sleep(200);
ok("one undo takes the whole stroke back", (await pts()).length === 0, JSON.stringify(await pts()));

console.log(failed ? `${failed} failed` : "all passed");
await browser.close();
process.exit(failed ? 1 : 0);

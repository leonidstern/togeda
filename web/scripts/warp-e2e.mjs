// Warping end-to-end: a 92 BPM drum loop imported into a 120 BPM project
// comes in warped, keeps its 4 bars, plays from a render made at the project
// tempo, follows a tempo change, and exports with its hits on the beat. One
// Cmd+Z turns Warp off. Re-Pitch hits land exactly; two exports are
// identical. Step 2: Beats keeps every hit on its beat; in the Clip View a
// double-click adds a warp marker on a transient, dragging it moves only the
// audio around it (heard in the export), and a double-click deletes it.
// Step 3: a tempo change while playing is heard at once from a live stream.
// Step 4: a 40 s song comes in unwarped with an offer; Warp finds its tempo,
// puts a marker on every bar (on the beat while the band drifts), lines its
// first downbeat up with a bar, and one Cmd+Z undoes it all.
// Test rerun fixes: Re-Pitch and Beats clips keep sounding after a tempo
// change near their end (a live stream, as Complex), and a new render
// swaps in with no gap.
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/warp-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { readFile } from "node:fs/promises";
import { randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN || !process.env.DATABASE_URL) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... warp-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8096";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await new Promise((r) => setTimeout(r, 1000));

// 4 bars of drums at 92 BPM: kick on 1 and 3, snare on 2 and 4, hats on eighths.
const RATE = 48000, LOOP_BPM = 92;
let seed = 1;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;
const beat = (60 / LOOP_BPM) * RATE, loopFrames = Math.round(16 * beat);
const pcm = new Float32Array(loopFrames);
const hit = (at, len, f) => { for (let i = 0; i < len && at + i < loopFrames; i++) pcm[at + i] += f(i); };
for (let b = 0; b < 16; b++) {
  const at = Math.round(b * beat);
  if (b % 2 === 0) hit(at, 9000, (i) => 0.8 * Math.sin((2 * Math.PI * 55 * i) / RATE) * Math.exp(-i / 2500));
  else hit(at, 6000, (i) => 0.5 * rnd() * Math.exp(-i / 1500));
  for (let s = 0; s < 2; s++) hit(Math.round(at + (s * beat) / 2), 1500, (i) => 0.2 * rnd() * Math.exp(-i / 300));
}
const data = Buffer.alloc(loopFrames * 4);
for (let i = 0; i < loopFrames; i++) { const v = Math.round(Math.max(-1, Math.min(1, pcm[i])) * 32767); data.writeInt16LE(v, i * 4); data.writeInt16LE(v, i * 4 + 2); }
const head = Buffer.alloc(44);
head.write("RIFF", 0); head.writeUInt32LE(36 + data.length, 4); head.write("WAVEfmt ", 8); head.writeUInt32LE(16, 16);
head.writeUInt16LE(1, 20); head.writeUInt16LE(2, 22); head.writeUInt32LE(RATE, 24); head.writeUInt32LE(RATE * 4, 28);
head.writeUInt16LE(4, 32); head.writeUInt16LE(16, 34); head.write("data", 36); head.writeUInt32LE(data.length, 40);
const dir = mkdtempSync(join(tmpdir(), "warp-e2e-"));
const file = join(dir, "Groove.wav");
writeFileSync(file, Buffer.concat([head, data]));

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 860 } });
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("pageerror", e.message); });
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.evaluate(() => __arrange.model.setTempo(120));

// 1. Import: the loop comes in warped at its own tempo, 4 bars long at 120.
await page.setInputFiles("#file", file);
const clip = () => page.evaluate(() => {
  const m = __arrange.model, c = m.clips().find((x) => x.name === "Groove");
  return c && { id: c.id, warp: c.warp, wb: c.wb, bars: m.lengthTicks(c) / m.ticksPerBar(), n: c.span.n, span: c.span };
});
await page.waitForFunction(() => __arrange.model.clips().find((x) => x.name === "Groove")?.warp, null, { timeout: 30000 }).catch(() => {});
let c = await clip();
ok("a 4-bar loop comes in warped with its tempo found from its length", c?.warp?.on && c.warp.mode === "complex" && c.wb === LOOP_BPM, JSON.stringify(c));
ok("it is 4 bars long at 120 BPM", Math.abs(c.bars - 4) < 1e-4, String(c.bars));
const rendered = () => page.waitForFunction(() => {
  const e = __arrange.engine, c = __arrange.model.clips().find((x) => x.name === "Groove");
  return !e.warps.working() && !e.warps.pending(c, __arrange.model.bpm());
}, null, { timeout: 30000 }).then(() => true, () => false);
const t0 = Date.now();
ok("the render at 120 BPM is made", await rendered(), `${Date.now() - t0} ms for ${(loopFrames / RATE).toFixed(1)} s of stereo`);

// 2. One Cmd+Z turns Warp off; redo brings it back.
await page.evaluate(() => __arrange.sync.undo.undo());
c = await clip();
ok("undo after the import turns Warp off and keeps the clip", c && !c.warp?.on, JSON.stringify(c));
await page.evaluate(() => __arrange.sync.undo.redo());
c = await clip();
ok("redo turns it on again", c?.warp?.on);

// 3. Export: the mix's kicks and snares sit on the 120 BPM beats.
const wavFrames = (b) => {
  const fmt = b.indexOf("fmt "), d = b.indexOf("data"), ch = b.readUInt16LE(fmt + 10), bits = b.readUInt16LE(fmt + 22), code = b.readUInt16LE(fmt + 8);
  const n = b.readUInt32LE(d + 4) / (ch * bits / 8), out = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    const at = d + 8 + i * ch * (bits / 8);
    out[i] = code === 3 ? b.readFloatLE(at) : bits === 24 ? b.readIntLE(at, 3) / 8388608 : b.readInt16LE(at) / 32768;
  }
  return out;
};
async function exportMix() {
  await page.click("#export");
  await page.click('#export-dialog [data-group="kind"] [data-v="mix"]');
  const dl = page.waitForEvent("download", { timeout: 60000 });
  await page.click('#export-dialog [data-act="go"]');
  const done = await page.waitForSelector('#export-dialog [data-act="float"], #export-dialog .ok', { timeout: 60000 });
  if (await done.getAttribute("data-act")) await done.click();
  const b = await readFile(await (await dl).path());
  await page.click('#export-dialog [data-act="close"]');
  return b;
}
/** Each beat's hit: the first frame near the beat louder than half its peak, in ms from the beat. */
function beatErrors(x, bpm, beats) {
  const step = (60 / bpm) * RATE, errs = [];
  for (let b = 0; b < beats; b++) {
    const at = Math.round(b * step), lo = Math.max(0, at - 1200), hi = Math.min(x.length, at + 2400);
    let peak = 0;
    for (let i = lo; i < hi; i++) peak = Math.max(peak, Math.abs(x[i]));
    let i = lo;
    while (i < hi && Math.abs(x[i]) < peak / 2) i++;
    errs.push(((i - at) / RATE) * 1000);
  }
  return errs;
}
const fmt = (e) => e.map((v) => v.toFixed(1)).join(" ");
// Measured against the loop itself: a kick's half-peak point comes a little after its start.
const own = beatErrors(pcm, LOOP_BPM, 16);
const shift = (errs, bpm) => errs.map((e, b) => e - own[b] * (LOOP_BPM / bpm));
const mix1 = await exportMix();
const x1 = wavFrames(mix1);
const errC = shift(beatErrors(x1, 120, 16), 120);
ok("Complex: every hit within 5 ms of its 120 BPM beat", errC.every((e) => Math.abs(e) <= 5), `ms: ${fmt(errC)}`);
ok("Complex: the export is 4 bars at 120 BPM", Math.abs(x1.length - 8 * RATE) <= 2 * RATE, `${x1.length} frames`);
const mix2 = await exportMix();
// The audio, from the data chunk on: the bext time stamp says when each was written.
const audio = (b) => b.subarray(b.indexOf("data"));
ok("two exports are identical", audio(mix1).equals(audio(mix2)));

// 4. Re-Pitch: tape style, hits exact.
await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); __arrange.model.setWarp(c.id, { ...c.warp, mode: "repitch" }, null); });
ok("Re-Pitch render is made", await rendered());
const errR = shift(beatErrors(wavFrames(await exportMix()), 120, 16), 120);
ok("Re-Pitch: every hit within 1 ms of its beat", errR.every((e) => Math.abs(e) <= 1), `ms: ${fmt(errR)}`);

// 5. A tempo change: still 4 bars, a new render, hits on the 100 BPM beats.
await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); __arrange.model.setWarp(c.id, { ...c.warp, mode: "complex" }, null); __arrange.model.setTempo(100); });
c = await clip();
ok("at 100 BPM the clip is still 4 bars", Math.abs(c.bars - 4) < 1e-4, String(c.bars));
ok("the render at 100 BPM is made", await rendered());
const err100 = shift(beatErrors(wavFrames(await exportMix()), 100, 16), 100);
ok("hits within 5 ms of the 100 BPM beats", err100.every((e) => Math.abs(e) <= 5), `ms: ${fmt(err100)}`);
const held = await page.evaluate(() => [...__arrange.engine.warps["ready"].keys()]);
ok("renders for tempos no longer used are freed", held.length === 1, held.join(", "));

// 6. Beats: slices at the transients, each hit on its 100 BPM beat.
await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); __arrange.model.setWarp(c.id, { ...c.warp, mode: "beats" }, null); });
ok("Beats render is made", await rendered());
const errB = shift(beatErrors(wavFrames(await exportMix()), 100, 16), 100);
ok("Beats: every hit within 1.5 ms of its beat", errB.every((e) => Math.abs(e) <= 1.5), `ms: ${fmt(errB)}`);
await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); __arrange.model.setWarp(c.id, { ...c.warp, mode: "complex" }, null); });

// 7. Warp markers in the Clip View.
const clip0 = await clip();
const at = await page.evaluate((id) => {
  const c = __arrange.scene().clips.find((x) => x.key === id), r = __arrange.rows()[c.row];
  return { x: (c.s - __arrange.st.scrollTick) * __arrange.st.pxPerTick + 30, y: 40 + r.y - __arrange.st.scrollY + r.h / 2 };
}, clip0.id);
const canvasBox = await page.locator("#canvas").boundingBox();
await page.mouse.click(canvasBox.x + at.x, canvasBox.y + at.y);
if (!(await page.$("#clip-editor"))) await page.keyboard.press("Alt+Shift+KeyD");
await page.waitForSelector("#clip-editor", { timeout: 5000 });
// The editor's geometry (ClipEditor.tsx): the clip plus a tenth of it on either side.
const ed = await page.locator("#clip-editor").boundingBox();
const geo = await page.evaluate(() => {
  const m = __arrange.model, c = m.clips().find((x) => x.name === "Groove"), len = m.lengthTicks(c), pad = Math.max(len * 0.1, 960);
  return { s: c.span.s, v0: Math.max(0, c.span.s - pad), v1: c.span.s + len + pad };
});
const xOf = (tick) => ed.x + ((tick - geo.v0) / (geo.v1 - geo.v0)) * ed.width;
await page.waitForFunction(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); return !!__arrange.engine.warps.onsets(__arrange.media, c.blob); }, null, { timeout: 15000 });
// Double-click a little after beat 5's kick: the marker lands on the transient, with one on the clip's start.
await page.mouse.dblclick(xOf(geo.s + 4 * 960) + 3, ed.y + ed.height * 0.6);
let c7 = await page.evaluate(() => __arrange.model.clips().find((x) => x.name === "Groove"));
const hit4 = Math.round(4 * beat);
ok("double-click adds a marker on the transient, and one on the clip's start", c7.wm.length === 2 && c7.wm[0].f === 0 && Math.abs(c7.wm[1].f - hit4) < 0.0015 * RATE,
  JSON.stringify(c7.wm));
ok("adding markers changes no timing", c7.span.s === clip0.span.s && c7.span.o === clip0.span.o && c7.span.n === clip0.n);
// Drag it half a beat later.
const mx = xOf(geo.s + (c7.wm[1].b - 0) * 960) + 3, my = ed.y + 24 + 6;
await page.mouse.move(mx, my);
await page.mouse.down();
await page.mouse.move(mx + 20, my, { steps: 4 });
await page.mouse.move(xOf(geo.s + 4.5 * 960) + 3, my, { steps: 4 });
await page.mouse.up();
c7 = await page.evaluate(() => __arrange.model.clips().find((x) => x.name === "Groove"));
ok("the dragged marker sits on beat 4.5", c7.wm.length === 2 && Math.abs(c7.wm[1].b - 4.5) < 1e-9, JSON.stringify(c7.wm));
ok("the clip keeps its place and its 4 bars", c7.span.s === geo.s && c7.span.o === 0 && Math.abs((await clip()).bars - 4) < 1e-4, JSON.stringify(c7.span));
ok("the render for the new markers is made", await rendered());
// Beats 0-4 of the loop now fill 4.5 beats; everything after is half a beat later.
const want = (b) => (b <= 4 ? b * 4.5 / 4 : b + 0.5);
const xM = wavFrames(await exportMix()), spb = (60 / 100) * RATE;
const errM = Array.from({ length: 15 }, (_, b) => {
  const at = Math.round(want(b) * spb), lo = Math.max(0, at - 1200), hi = Math.min(xM.length, at + 2400);
  let peak = 0;
  for (let i = lo; i < hi; i++) peak = Math.max(peak, Math.abs(xM[i]));
  let i = lo;
  while (i < hi && Math.abs(xM[i]) < peak / 2) i++;
  return ((i - at) / RATE) * 1000 - own[b] * (LOOP_BPM / 100) * (b < 4 ? 4.5 / 4 : 1);
});
ok("export: hits before the marker stretched, hits after it half a beat later (within 5 ms)", errM.every((e) => Math.abs(e) <= 5), `ms: ${fmt(errM)}`);
if (process.env.SHOTS) await page.locator("#bottom, #clip-editor").first().screenshot({ path: `${process.env.SHOTS}/warp-markers.png` }).catch(() => {});
// Double-click the marker to delete it: straight again, and the clip whole.
await page.mouse.dblclick(xOf(geo.s + 4.5 * 960) + 3, my);
c7 = await page.evaluate(() => __arrange.model.clips().find((x) => x.name === "Groove"));
ok("double-clicking a marker deletes it; the clip is straight and whole again", c7.wm.length === 1 && c7.span.o === 0 && c7.span.n === clip0.n, JSON.stringify([c7.wm, c7.span.n, clip0.n]));

// 8. Transpose an octave up (Complex): a new render, same length.
await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); __arrange.model.setWarp(c.id, { ...c.warp, transpose: 12 }, null); });
ok("Transpose +12 renders", await rendered());
const xT = wavFrames(await exportMix());
ok("...and the export keeps its 4 bars", Math.abs(xT.length - xM.length) <= RATE / 10, `${xT.length} vs ${xM.length}`);

// 9. Live stream (step 3): with new renders held back, a tempo change while
// playing is heard at once, at the new tempo, from the engine's live stream.
await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); __arrange.model.setWarp(c.id, { ...c.warp, transpose: 0 }, null); });
ok("back to 0 st", await rendered());
const live = await page.evaluate(async () => {
  const A = __arrange, e = A.engine, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  A.play();
  // Safe latency first: a dropout back-off from Low would swap the AudioContext under the tap.
  for (let i = 0; i < 60 && !e.context(); i++) await sleep(50);
  await e.setMode("safe");
  const mod = e.module();
  for (let i = 0; i < 60 && !(e.context() && mod._daw_node()); i++) await sleep(50);
  const ctx = e.context();
  const node = mod.emscriptenGetAudioObject(mod._daw_node());
  // A worklet tap: every block reaches the page, even while the page is busy.
  const code = `registerProcessor("tap", class extends AudioWorkletProcessor {
    process(i) { if (i[0][0]) this.port.postMessage([currentFrame, i[0][0].slice()]); return true; } })`;
  await ctx.audioWorklet.addModule(URL.createObjectURL(new Blob([code], { type: "application/javascript" })));
  const tap = new AudioWorkletNode(ctx, "tap", { numberOfInputs: 1, numberOfOutputs: 0 }), rec = [];
  tap.port.onmessage = (ev) => rec.push(ev.data);
  node.connect(tap);
  await sleep(2600);
  e.warps.request = () => {}; // hold new renders back: only the stream can play the new tempo
  const changedAt = Math.round(ctx.currentTime * ctx.sampleRate);
  A.model.setTempo(80);
  await sleep(3400);
  const c = A.model.clips().find((x) => x.name === "Groove");
  const pending = e.warps.pending(c, 80);
  A.stop();
  node.disconnect(tap);
  await sleep(100);
  const f0 = rec[0][0], x = new Float32Array(rec[rec.length - 1][0] + 128 - f0);
  for (const [f, b] of rec) x.set(b, f - f0);
  // Hits (a kick or a snare on every beat): above 0.6 with none in the 300 ms before.
  const hits = [];
  let last = -1e9;
  for (let i = 0; i < x.length; i++) if (Math.abs(x[i]) > 0.6) { if (i - last > 14400) hits.push(i + f0); last = i; }
  return { hits, changedAt, pending };
});
{
  // From 0.3 s after the change: the page publishes it on its next frame, and the stream starts a little ahead.
  const after = live.hits.filter((h) => h > live.changedAt + 0.3 * RATE);
  const gaps = after.slice(1).map((h, i) => (h - after[i]) / RATE * 1000);
  const before = live.hits.filter((h) => h < live.changedAt).slice(1).map((h, i) => (h - live.hits[i]) / RATE * 1000);
  // The median, so one hit timed late (a snare's noise) doesn't count.
  const median = (g) => [...g].sort((a, b) => a - b)[g.length >> 1];
  ok("before the change: a hit every 600 ms (100 BPM)", before.length >= 2 && Math.abs(median(before) - 600) < 3, `ms: ${fmt(before)}`);
  ok("after it, with its render held back: a hit every 750 ms (80 BPM), from the live stream", gaps.length >= 3 && Math.abs(median(gaps) - 750) < 3 && live.pending,
    `ms: ${fmt(gaps)}, render pending: ${live.pending}`);
}

// 10. Auto-Warp (step 4): a 40 s song, 118 BPM drifting to 121, a 2-beat
// pickup after 1.1 s of silence: kick and bass on 1, kick on 3, snare on 2 and 4.
{
  const SONG = 40, n = SONG * RATE, song = new Float32Array(n), bars = [];
  const add = (at, len, f) => { for (let i = 0; i < len && at + i < n; i++) song[at + i] += f(i); };
  let t = 1.1, k = 2;
  while (t < SONG - 1) {
    const at = Math.round(t * RATE), b = k % 4;
    if (b === 0) { bars.push(at); add(at, 24000, (i) => 0.3 * Math.sin((2 * Math.PI * 41.2 * i) / RATE) * Math.exp(-i / 16000)); }
    if (b % 2 === 0) add(at, 9000, (i) => 0.7 * Math.sin((2 * Math.PI * 55 * i) / RATE) * Math.exp(-i / 2500));
    else add(at, 6000, (i) => 0.45 * rnd() * Math.exp(-i / 1500));
    const len = 60 / (118 + (3 * (t - 1.1)) / (SONG - 1.1));
    for (let s8 = 0; s8 < 2; s8++) add(Math.round((t + (s8 * len) / 2) * RATE), 1500, (i) => 0.15 * rnd() * Math.exp(-i / 300));
    t += len; k++;
  }
  const d = Buffer.alloc(n * 4);
  for (let i = 0; i < n; i++) { const v = Math.round(Math.max(-1, Math.min(1, song[i])) * 32767); d.writeInt16LE(v, i * 4); d.writeInt16LE(v, i * 4 + 2); }
  const h = Buffer.from(head);
  h.writeUInt32LE(36 + d.length, 4); h.writeUInt32LE(d.length, 40);
  const songFile = join(dir, "Band.wav");
  writeFileSync(songFile, Buffer.concat([h, d]));

  const p2 = await ctx.newPage();
  p2.on("pageerror", (e) => { failed++; console.log("pageerror", e.message); });
  await p2.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
  await p2.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  await p2.evaluate(() => __arrange.model.setTempo(120));
  await p2.setInputFiles("#file", songFile);
  await p2.waitForFunction(() => __arrange.model.clips().some((x) => x.name === "Band"), null, { timeout: 30000 });
  const toastText = await p2.locator("#toast").textContent({ timeout: 5000 }).catch(() => "");
  const band = () => p2.evaluate(() => {
    const m = __arrange.model, c = m.clips().find((x) => x.name === "Band");
    const map = m.warpMap(c);
    // The tick its first marker plays at, in bars.
    const first = map && c.wm.length ? (c.span.s + (map.beat(c.wm[0].f) - map.beat(c.span.o)) * 960) / m.ticksPerBar() : null;
    return { warp: c.warp, wb: c.wb, wm: c.wm, span: c.span, first };
  });
  let b = await band();
  ok("a 40 s song comes in unwarped, with a note saying how to warp it", !b.warp && /own speed/.test(toastText ?? ""), `${JSON.stringify(b.warp)} · ${toastText}`);
  if (!(await p2.$("#clip-warp"))) await p2.keyboard.press("Alt+Shift+KeyD");
  ok("the Clip View offers Warp in full text", await p2.locator("#warp-offer").isVisible().catch(() => false));
  const t1 = Date.now();
  await p2.click("#clip-warp");
  await p2.waitForFunction(() => __arrange.model.clips().find((x) => x.name === "Band")?.wm.length > 0, null, { timeout: 30000 }).catch(() => {});
  b = await band();
  ok("Warp finds its tempo (118 to 121 BPM)", b.warp?.on && b.wb > 118.5 && b.wb < 121, `${b.wb} BPM in ${Date.now() - t1} ms`);
  const off = bars.map((f) => Math.min(...b.wm.map((m) => Math.abs(m.f - f))) / RATE * 1000);
  ok("a marker on every bar, within 10 ms while the tempo drifts", b.wm.length === bars.length && off.every((ms) => ms < 10),
    `${b.wm.length} markers for ${bars.length} bars, worst ${Math.max(...off).toFixed(1)} ms`);
  ok("markers a bar apart", b.wm.every((m, i) => i === 0 || m.b - b.wm[i - 1].b === 4));
  ok("its first downbeat sits on a bar line", b.first !== null && Math.abs(b.first - Math.round(b.first)) < 1e-3 && b.span.s >= 0, `bar ${b.first}`);
  await p2.evaluate(() => __arrange.sync.undo.undo());
  b = await band();
  ok("one Cmd+Z undoes it all", !b.warp?.on && !b.wb && !b.wm.length && b.span.s === 0, JSON.stringify({ warp: b.warp, wb: b.wb, wm: b.wm.length, s: b.span.s }));
  // A render that fails (over 8x: 200 BPM from a Seg. BPM of 20) says so in the Clip View, not only in the console.
  await p2.evaluate(() => { const m = __arrange.model, c = m.clips().find((x) => x.name === "Band"); m.setTempo(200); m.setWarp(c.id, { on: true, mode: "complex", transpose: 0, formants: false }, 20); });
  ok("a failed render is shown in the Clip View", await p2.waitForSelector("#warp-failed", { timeout: 30000 }).then(() => true, () => false));
  await p2.close();
}

// 10b. Tempo detection fixes (gap plan step 5, scenario run 2026-10-28): Warp on
// an in-time 45 s loop at 120 read 119.84 and moved its Start from 1.1.1 to
// 1.4.3; Auto-Warp read a 100 BPM kick as 199 and moved it too. Found tempos
// are whole (Leo 2026-10-28); a loop made at 87.5 keeps exactly its bars.
{
  const wav = (name, sec, bpm, { kickEvery = 1, hats = true } = {}) => {
    const n = Math.round(sec * RATE), x = new Float32Array(n), bt = (60 / bpm) * RATE;
    const add = (at, len, f) => { for (let i = 0; i < len && at + i < n; i++) x[at + i] += f(i); };
    for (let k = 0; k * bt < n; k++) {
      const at = Math.round(k * bt);
      if (k % kickEvery === 0) add(at, 9000, (i) => 0.8 * Math.sin((2 * Math.PI * 55 * i) / RATE) * Math.exp(-i / 2500));
      if (kickEvery > 1 && k % 2 === 1) add(at, 6000, (i) => 0.45 * rnd() * Math.exp(-i / 1500));
      if (hats) for (let h = 0; h < 2; h++) add(Math.round(at + (h * bt) / 2), 1500, (i) => 0.3 * rnd() * Math.exp(-i / 300));
    }
    const d = Buffer.alloc(n * 4);
    for (let i = 0; i < n; i++) { const v = Math.round(Math.max(-1, Math.min(1, x[i])) * 32767); d.writeInt16LE(v, i * 4); d.writeInt16LE(v, i * 4 + 2); }
    const h = Buffer.from(head);
    h.writeUInt32LE(36 + d.length, 4); h.writeUInt32LE(d.length, 40);
    const f = join(dir, `${name}.wav`);
    writeFileSync(f, Buffer.concat([h, d]));
    return f;
  };
  const p3 = await ctx.newPage();
  p3.on("pageerror", (e) => { failed++; console.log("pageerror", e.message); });
  await p3.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
  await p3.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  const get = (name) => p3.evaluate((name) => {
    const m = __arrange.model, c = m.clips().find((x) => x.name === name);
    return c && { id: c.id, wb: c.wb, wm: c.wm.length, s: c.span.s, on: !!c.warp?.on, bars: m.lengthTicks(c) / m.ticksPerBar() };
  }, name);
  const drop = async (f, name) => {
    await p3.setInputFiles("#file", f);
    await p3.waitForFunction((name) => __arrange.model.clips().some((x) => x.name === name), name, { timeout: 30000 });
    await p3.evaluate((name) => { const m = __arrange.model, c = m.clips().find((x) => x.name === name); m.setSpan(c.id, { ...c.span, s: 0 }); }, name);
  };
  const warpIt = async (name) => {
    const id = (await get(name)).id;
    await p3.evaluate((id) => __arrange.act.warp(id, true), id);
    await p3.waitForFunction((name) => { const c = __arrange.model.clips().find((x) => x.name === name); return c?.warp?.on && c.wb; }, name, { timeout: 30000 }).catch(() => {});
    await p3.waitForTimeout(300);
    return get(name);
  };

  await p3.evaluate(() => __arrange.model.setTempo(120));
  await drop(wav("InTime", 45, 120), "InTime");
  let r = await warpIt("InTime");
  ok("Warp on an in-time 45 s loop at 120: Seg. BPM 120, a whole number", r.on && r.wb === 120, JSON.stringify(r));
  ok("and its Start stays on 1.1.1", r.s === 0, JSON.stringify(r));

  await p3.evaluate(() => __arrange.model.setTempo(100));
  // (The double-time reading itself is in tempo-test.mjs: settleBeats folds 199 to 100.)
  await drop(wav("Kick", 40, 100), "Kick");
  r = await warpIt("Kick");
  ok("Auto-Warp on a 100 BPM kick in a 100 BPM song: 100 BPM", r.on && r.wb === 100, JSON.stringify(r));
  ok("and it stays where it was", r.s === 0, JSON.stringify(r));

  await p3.evaluate(() => __arrange.model.setTempo(120));
  await drop(wav("Groove87", 8 * 4 * 60 / 87.5, 87.5, { kickEvery: 2 }), "Groove87");
  await p3.waitForFunction(() => __arrange.model.clips().find((x) => x.name === "Groove87")?.warp, null, { timeout: 30000 }).catch(() => {});
  r = await get("Groove87");
  ok("a loop made at 87.5 shows a whole 88", r.on && r.wb === 88, JSON.stringify(r));
  ok("and still lasts exactly 8 bars, pinned by a marker at each end", Math.abs(r.bars - 8) < 1e-3 && r.wm === 2, JSON.stringify(r));
  await p3.close();
}

// 11. A tempo change near the end of a long Re-Pitch or Beats clip (test
// rerun 2026-10-27): the old render ran out (2.5 s of silence) and a new
// one swapped in with a 90-125 ms gap. A steady tone shows any gap.
{
  const SEC = 64, n = SEC * RATE, d = Buffer.alloc(n * 4);
  for (let i = 0; i < n; i++) { const v = Math.round(0.2 * Math.sin((2 * Math.PI * 220 * i) / RATE) * 32767); d.writeInt16LE(v, i * 4); d.writeInt16LE(v, i * 4 + 2); }
  const h = Buffer.from(head);
  h.writeUInt32LE(36 + d.length, 4); h.writeUInt32LE(d.length, 40);
  const padFile = join(dir, "Pad.wav");
  writeFileSync(padFile, Buffer.concat([h, d]));
  const gapsAfterChange = async (mode, hold) => {
    const p3 = await ctx.newPage();
    p3.on("pageerror", (e) => { failed++; console.log("pageerror", e.message); });
    await p3.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
    await p3.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
    await p3.evaluate(() => __arrange.model.setTempo(120));
    await p3.setInputFiles("#file", padFile);
    await p3.waitForFunction(() => __arrange.model.clips().some((c) => c.name === "Pad"), null, { timeout: 30000 });
    await p3.evaluate((mode) => { const m = __arrange.model, c = m.clips().find((c) => c.name === "Pad"); m.setWarp(c.id, { on: true, mode, transpose: 0, formants: false }, 120); }, mode);
    await p3.waitForFunction(() => { const e = __arrange.engine, c = __arrange.model.clips().find((x) => x.name === "Pad");
      return !e.warps.working() && !e.warps.pending(c, 120); }, null, { timeout: 30000 }).catch(() => {});
    const gaps = await p3.evaluate(async (hold) => {
      const A = __arrange, e = A.engine, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
      A.locate(121 * 960); // 1.5 bars before the end at 120: past the old render's end within 4 s at 100
      A.play();
      for (let i = 0; i < 60 && !e.context(); i++) await sleep(50);
      await e.setMode("safe");
      const mod = e.module();
      for (let i = 0; i < 60 && !(e.context() && mod._daw_node()); i++) await sleep(50);
      const ac = e.context(), node = mod.emscriptenGetAudioObject(mod._daw_node());
      const code = `registerProcessor("tap", class extends AudioWorkletProcessor {
        process(i) { if (i[0][0]) this.port.postMessage([currentFrame, i[0][0].slice()]); return true; } })`;
      await ac.audioWorklet.addModule(URL.createObjectURL(new Blob([code], { type: "application/javascript" })));
      const tap = new AudioWorkletNode(ac, "tap", { numberOfInputs: 1, numberOfOutputs: 0 }), rec = [];
      tap.port.onmessage = (ev) => rec.push(ev.data);
      node.connect(tap);
      await sleep(1000);
      if (hold) e.warps.request = () => {};
      const changedAt = Math.round(ac.currentTime * ac.sampleRate);
      A.model.setTempo(100);
      await sleep(5000);
      A.stop(); node.disconnect(tap); await sleep(100);
      const f0 = rec[0][0], y = new Float32Array(rec[rec.length - 1][0] + 128 - f0);
      for (const [f, b] of rec) y.set(b, f - f0);
      // Runs of silent 5 ms windows after the change, in ms.
      const W = 240, out = [];
      let run = 0;
      for (let i = changedAt - f0; i + W < y.length; i += W) {
        let m = 0;
        for (let k = 0; k < W; k++) m = Math.max(m, Math.abs(y[i + k]));
        if (m < 0.01) run += W; else { if (run) out.push(run / 48); run = 0; }
      }
      if (run) out.push(run / 48);
      return out;
    }, hold);
    await p3.close();
    return gaps.map((g) => Math.round(g));
  };
  for (const mode of ["repitch", "beats"]) {
    const held = await gapsAfterChange(mode, true);
    ok(`${mode}: with its render held back, it plays on past the old render's end`, held.length === 0, `silent ms: ${JSON.stringify(held)}`);
  }
  const swap = await gapsAfterChange("repitch", false);
  ok("repitch: the new render swaps in with no gap", swap.length === 0, `silent ms: ${JSON.stringify(swap)}`);
}

// Several files at once land one by one, each on its own track and warped (stress X4).
{
  const p4 = await ctx.newPage();
  await p4.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
  await p4.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  const names = ["Loop A", "Loop B", "Loop C"];
  // Different bytes each, so none is the same media as Groove.
  const paths = names.map((n, i) => { const p = join(dir, `${n}.wav`), d = Buffer.from(data); d.writeInt16LE(100 + i, 0); writeFileSync(p, Buffer.concat([head, d])); return p; });
  const toasts = [];
  await p4.exposeFunction("__toastSeen", (t) => toasts.push(t));
  await p4.evaluate(() => new MutationObserver(() => window.__toastSeen(document.querySelector("#toast")?.textContent ?? ""))
    .observe(document.querySelector("#toast"), { childList: true, characterData: true, subtree: true }));
  await p4.setInputFiles("#file", paths);
  const all = await p4.waitForFunction((ns) => ns.every((n) => __arrange.model.clips().find((c) => c.name === n)?.warp?.on), names, { timeout: 30000 })
    .then(() => true).catch(() => false);
  ok("three files come in, each warped", all);
  const tracks = await p4.evaluate((ns) => ns.map((n) => __arrange.model.clips().find((c) => c.name === n)?.span.t), names);
  ok("each on its own track", new Set(tracks).size === 3 && tracks.every(Boolean), JSON.stringify(tracks));
  ok("the toast counts them in and says when all are in", toasts.some((t) => t.includes("2 of 3")) && toasts.some((t) => t.includes("Imported 3 files.")), JSON.stringify(toasts));
  await p4.close();
}

await browser.close();
if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("warp-e2e passed");
process.exit(0);

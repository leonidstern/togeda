// Warping end-to-end (warping step 1): a 92 BPM drum loop imported into a
// 120 BPM project comes in warped, keeps its 4 bars, plays from a render made
// at the project tempo, follows a tempo change, and exports with its hits on
// the beat. One Cmd+Z turns Warp off. Re-Pitch hits land exactly; two exports
// are identical.
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/warp-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { readFile } from "node:fs/promises";
import { randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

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
  return c && { id: c.id, warp: c.warp, wb: c.wb, bars: m.lengthTicks(c) / m.ticksPerBar(), n: c.span.n };
});
await page.waitForFunction(() => __arrange.model.clips().find((x) => x.name === "Groove")?.warp, null, { timeout: 30000 }).catch(() => {});
let c = await clip();
ok("a 4-bar loop comes in warped with its tempo found from its length", c?.warp?.on && c.warp.mode === "complex" && c.wb === LOOP_BPM, JSON.stringify(c));
ok("it is 4 bars long at 120 BPM", Math.abs(c.bars - 4) < 1e-4, String(c.bars));
const rendered = (speed) => page.waitForFunction((s) => {
  const e = __arrange.engine, c = __arrange.model.clips().find((x) => x.name === "Groove");
  return !e.warps.working() && !e.warps.pending(c, s);
}, speed, { timeout: 30000 }).then(() => true, () => false);
const t0 = Date.now();
ok("the render at 120 BPM is made", await rendered(120 / LOOP_BPM), `${Date.now() - t0} ms for ${(loopFrames / RATE).toFixed(1)} s of stereo`);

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
ok("two exports are identical", mix1.equals(mix2));

// 4. Re-Pitch: tape style, hits exact.
await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); __arrange.model.setWarp(c.id, { ...c.warp, mode: "repitch" }, null); });
ok("Re-Pitch render is made", await rendered(120 / LOOP_BPM));
const errR = shift(beatErrors(wavFrames(await exportMix()), 120, 16), 120);
ok("Re-Pitch: every hit within 1 ms of its beat", errR.every((e) => Math.abs(e) <= 1), `ms: ${fmt(errR)}`);

// 5. A tempo change: still 4 bars, a new render, hits on the 100 BPM beats.
await page.evaluate(() => { const c = __arrange.model.clips().find((x) => x.name === "Groove"); __arrange.model.setWarp(c.id, { ...c.warp, mode: "complex" }, null); __arrange.model.setTempo(100); });
c = await clip();
ok("at 100 BPM the clip is still 4 bars", Math.abs(c.bars - 4) < 1e-4, String(c.bars));
ok("the render at 100 BPM is made", await rendered(100 / LOOP_BPM));
const err100 = shift(beatErrors(wavFrames(await exportMix()), 100, 16), 100);
ok("hits within 5 ms of the 100 BPM beats", err100.every((e) => Math.abs(e) <= 5), `ms: ${fmt(err100)}`);
const held = await page.evaluate(() => [...__arrange.engine.warps["ready"].keys()]);
ok("renders for tempos no longer used are freed", held.length === 1, held.join(", "));

await browser.close();
if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("warp-e2e passed");
process.exit(0);

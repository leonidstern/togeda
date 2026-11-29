// The gliding playhead (src/arrange/smoothClock.ts): fed an engine position
// that steps (the browser's audio thread a buffer at a time, Native 20 times a
// second with late messages), each display frame moves by the time since the
// last one, stays within a few ms of the engine, and takes Play, jumps and a
// loop's wrap at once.
// Usage: node web/scripts/playhead-smooth-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/smoothClock.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "smoothClock.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.smooth-clock-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { SmoothClock } = await import(tmp.href);
rmSync(tmp);

let fails = 0;
const check = (ok, what) => { console.log(`${ok ? "ok  " : "FAIL"} ${what}`); if (!ok) fails++; };
const RATE = 48000, FRAME = 1000 / 60;

let seed = 7;
const rand = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);

/** Plays `secs` from frame 0; raw(t ms) is what the engine reports at real time t. Per-frame moves in ms. */
function run(raw, secs = 6, jitterMs = 1) {
  const c = new SmoothClock(), moves = [], errs = [], rawMoves = [];
  let last = null, lastRaw = null, lastNow = 0;
  for (let i = 0; i * FRAME < secs * 1000; i++) {
    const now = 1000 + i * FRAME + (rand() - 0.5) * jitterMs, r = raw(now - 1000);
    const p = c.read(r, true, RATE, now);
    // How far each frame's move is from the time that passed (the display's own jitter isn't a step).
    if (last !== null && i > 30) { moves.push(((p - last) / RATE) * 1000 - (now - lastNow)); rawMoves.push(((r - lastRaw) / RATE) * 1000 - (now - lastNow)); errs.push(Math.abs(p - (now - 1000) / 1000 * RATE) / RATE * 1000); }
    last = p; lastRaw = r; lastNow = now;
  }
  const spread = (a) => Math.max(...a) - Math.min(...a);
  return { spread: spread(moves), rawSpread: spread(rawMoves), err: Math.max(...errs), forward: moves.every((m) => m > -FRAME) };
}

// The browser engine: the audio thread runs a 1024-frame buffer at once (21 ms), a little late now and then.
for (const buf of [256, 512, 1024]) {
  const r = run((t) => Math.floor(((t / 1000) * RATE) / buf) * buf);
  check(r.spread < 1.5 && r.forward, `browser, ${buf}-frame buffers: each frame moves ${FRAME.toFixed(1)} ms ± ${(r.spread / 2).toFixed(2)} (the engine's own steps vary by ${r.rawSpread.toFixed(1)} ms)`);
  check(r.err < (buf / RATE) * 1000 + 2, `browser, ${buf}-frame buffers: within ${r.err.toFixed(1)} ms of the sound`);
}
// Native: a position 20 times a second, carried on from when it arrived; messages arrive 0-15 ms late.
{
  const sent = Array.from({ length: 200 }, (_, n) => ({ pos: (n * 50 / 1000) * RATE, arrived: n * 50 + rand() * 15 }));
  const r = run((t) => {
    let m = sent[0];
    for (const x of sent) if (x.arrived <= t && x.arrived >= m.arrived) m = x;
    return m.pos + Math.max(0, (t - m.arrived) / 1000) * RATE;
  });
  check(r.spread < 2 && r.forward, `native, 20 a second with late messages: each frame moves ${FRAME.toFixed(1)} ms ± ${(r.spread / 2).toFixed(2)} (unsmoothed ± ${(r.rawSpread / 2).toFixed(1)})`);
  check(r.err < 20, `native: within ${r.err.toFixed(1)} ms of the sound`);
}
// Jumps and wraps are taken at once; stopping hands back the engine's own place.
{
  const c = new SmoothClock();
  c.read(0, true, RATE, 0);
  for (let t = 16; t <= 1000; t += 16) c.read((t / 1000) * RATE, true, RATE, t);
  const back = c.read(0.2 * RATE, true, RATE, 1016); // a loop's wrap back to 0.2 s
  check(back === 0.2 * RATE, "a wrap back is taken at once");
  const ahead = c.read(30 * RATE, true, RATE, 1032);
  check(ahead === 30 * RATE, "a jump ahead is taken at once");
  check(c.read(12345, false, RATE, 1048) === 12345, "stopped: the engine's own position");
  check(c.read(500, true, RATE, 1064) === 500, "Play again starts at the engine's position");
  // Many reads in one frame (the timeline, the Clip View, the piano roll, Touch) move it no more than one.
  const d = new SmoothClock();
  d.read(0, true, RATE, 0);
  let p = 0;
  for (let k = 0; k < 6; k++) p = d.read(0.03 * RATE, true, RATE, 16.7 + k * 0.01);
  const e = new SmoothClock();
  e.read(0, true, RATE, 0);
  const q = e.read(0.03 * RATE, true, RATE, 16.75);
  check(Math.abs(p - q) < 0.002 * RATE, "reading it six times a frame follows the engine as fast as reading it once");
}

// A Play whose engine waits at its start (first pages, plug-in blocks; Native before the app answers), then
// runs: the playhead waits too, never runs ahead and snaps back, never steps back (Leo 2026-11-28, "playhead
// on start glitching").
for (const [name, wait] of [["browser, 600 ms wait", 600], ["native, 1.2 s wait", 1200]]) {
  const c = new SmoothClock(), from = 10 * RATE;
  let last = -Infinity, back = 0, lead = 0;
  for (let t = 0; t < 3000; t += FRAME) {
    const raw = t < wait ? from : from + Math.floor(((t - wait) / 1000) * RATE / 512) * 512;
    const p = c.read(raw, true, RATE, 1000 + t);
    if (p < last - 1) back++;
    lead = Math.max(lead, (p - raw) / RATE * 1000);
    last = p;
  }
  check(back === 0, `${name}: never steps back (${back} times)`);
  check(lead < 80, `${name}: at most ${lead.toFixed(0)} ms ahead of the engine while it waits`);
}
// A slow display (a frame every 50 ms) across the end of a wait: the engine's next block is no jump back.
{
  const c = new SmoothClock(), r0 = 10 * RATE;
  const a = c.read(r0, true, RATE, 1000), b = c.read(r0, true, RATE, 1050), d = c.read(r0 + 512, true, RATE, 1100);
  check(a <= b && b <= d, `50 ms frames over a wait's end: ${((b - r0) / RATE * 1000).toFixed(1)} then ${((d - r0) / RATE * 1000).toFixed(1)} ms, never back`);
}

if (fails) { console.error(`${fails} failed`); process.exit(1); }
console.log("all ok");

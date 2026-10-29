// The tempo map (src/arrange/tempomap.ts, ENG-26): frames and ticks through
// steps and ramps, both ways; bar 500 under 100 random tempo points matches a
// fine-stepped reference within one frame; signature changes keep bars whole.
// Usage: node web/scripts/tempo-map-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/tempomap.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "tempomap.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.tempo-map-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { TempoMap, PPQ } = await import(tmp.href);
rmSync(tmp);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const R = 48000, bar = 4 * PPQ;

// One tempo: the plain formula.
const one = new TempoMap(120, [], R);
ok("one tempo: bar 2 is 2 s in at 120", Math.abs(one.frameAt(bar) - 2 * R) < 1e-6);
ok("one tempo: back again", Math.abs(one.tickAt(2 * R) - bar) < 1e-6);

// A step to 60 at bar 2: bar 3 is 2 s + 4 s.
const step = new TempoMap(120, [{ id: "a", tick: bar, bpm: 60, ramp: false }], R);
ok("a step: the bar after it runs at the new tempo", Math.abs(step.frameAt(2 * bar) - 6 * R) < 1e-6, String(step.frameAt(2 * bar) / R));
ok("a step: tempo before and after", step.bpmAt(bar - 1) === 120 && step.bpmAt(bar) === 60);
// A ramp 120 -> 60 over one bar: 60/PPQ * ln(b1/b0)/k seconds, k = -60/bar.
const ramp = new TempoMap(120, [{ id: "a", tick: bar, bpm: 60, ramp: true }], R);
const want = (60 / PPQ) * (Math.log(60 / 120) / (-60 / bar));
ok("a ramp: its length is the integral of 1/tempo", Math.abs(ramp.frameAt(bar) / R - want) < 1e-9, `${ramp.frameAt(bar) / R} vs ${want}`);
ok("a ramp: half way it is at 90", Math.abs(ramp.bpmAt(bar / 2) - 90) < 1e-9);
let worst = 0;
for (let t = 0; t < 3 * bar; t += 37.3) worst = Math.max(worst, Math.abs(ramp.tickAt(ramp.frameAt(t)) - t));
ok("a ramp: ticks to frames and back", worst < 1e-6, String(worst));

// 100 random points (steps and ramps): bar 500 against a reference stepped every 1/16 tick.
let seed = 7;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
const pts = [];
for (let i = 0; i < 100; i++) pts.push({ id: `p${i}`, tick: Math.round(rnd() * 499 * bar) + 1, bpm: 40 + rnd() * 200, ramp: rnd() < 0.5 });
const map = new TempoMap(97, pts, R);
let sec = 0, comp = 0;
const end = 500 * bar, dt = 1 / 16;
for (let t = 0; t < end; t += dt) {
  const b = map.bpmAt(t + dt / 2); // midpoint rule
  const y = (60 / (PPQ * b)) * dt - comp, s2 = sec + y;
  comp = s2 - sec - y; sec = s2;
}
ok("bar 500 under 100 random points matches the reference within a frame", Math.abs(map.frameAt(end) - sec * R) < 1, `${map.frameAt(end)} vs ${sec * R}`);
worst = 0;
for (let t = 0; t < end; t += 997.7) worst = Math.max(worst, Math.abs(map.tickAt(map.frameAt(t)) - t));
ok("random map: ticks to frames and back", worst < 1e-4, String(worst));
let mono = true, last = -1;
for (let t = 0; t < end; t += 113) { const f = map.frameAt(t); if (f <= last) mono = false; last = f; }
ok("frames only go forward", mono);

// Signatures: 4/4 for 2 bars, then 3/4, then 7/8 from bar 5.
const sm = new TempoMap(120, [], R, [4, 4], [{ id: "s", bar: 2, n: 3, d: 4 }, { id: "t", bar: 5, n: 7, d: 8 }]);
ok("bar 2 starts after two 4/4 bars", sm.tickOfBar(2) === 2 * bar);
ok("bar 5 starts after three 3/4 bars", sm.tickOfBar(5) === 2 * bar + 3 * 3 * PPQ);
ok("bar 6 is a 7/8 bar later", sm.tickOfBar(6) === 2 * bar + 9 * PPQ + 7 * PPQ / 2);
const p = sm.pos(2 * bar + 3 * PPQ + PPQ + 10);
ok("pos: bar 3, beat 1, 10 ticks, 3/4", p.bar === 3 && p.beat === 1 && p.ticks === 10 && p.n === 3, JSON.stringify(p));
ok("barAt and tickOfBar agree", Math.abs(sm.tickOfBar(sm.barAt(12345)) - 12345) < 1e-6);
ok("beats in 7/8 are eighths", sm.beatTicksAt(sm.tickOfBar(5)) === PPQ / 2);
ok("bar start", sm.barStart(2 * bar + 4 * PPQ) === 2 * bar + 3 * PPQ);

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("tempo-map-test passed");

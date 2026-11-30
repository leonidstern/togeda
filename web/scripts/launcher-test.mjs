// Launching Session clips (src/arrange/launcher.ts): a launched loop's first
// sample lands on the boundary (ENG-30), loops repeat on their length,
// switching and stopping cut on the same frame, a jump keeps the loop's
// place, and the arrangement frames a launch takes over are left out.
// Usage: node web/scripts/launcher-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/launcher.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "launcher.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.launcher-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { Launcher, uncut, boundary } = await import(tmp.href);
rmSync(tmp);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
// out and srcAt: transport frames the audio lasts and the source frame at a point in it (1:1 unwarped).
const clip = (id, f = {}) => ({ id, blob: id.repeat(64).slice(0, 64), o: 0, n: 400, ch: null, gainDb: 0, len: 400, loop: true, warp: null, wb: null, wm: [],
  out: f.n ?? 400, srcAt: (into) => (f.o ?? 0) + into, ...f });
const starts = (ps, track) => ps.filter((p) => !track || p.track === track).map((p) => p.start);

// At 120 BPM, 4/4, 48 kHz: a bar is 96000 frames; PPQ 960 here.
const PPQ = 960, bpm = 120, rate = 48000;
const toTicks = (f) => (f / rate) * (bpm / 60) * PPQ, toFrames = (t) => Math.round((t / PPQ) * (60 / bpm) * rate);
ok("the next bar after a frame inside bar 2", boundary(100000, 4 * PPQ, toTicks, toFrames) === 192000);
ok("a frame on a bar stays", boundary(96000, 4 * PPQ, toTicks, toFrames) === 96000);
ok("1/4 quantise", boundary(30000, PPQ, toTicks, toFrames) === 48000);
ok("no quantise starts right there", boundary(12345, 0, toTicks, toFrames) === 12345);

const l = new Launcher();
l.launch("t1", clip("a"), 1000);
let ps = l.pieces(0);
ok("first piece starts on the launch frame", ps[0].start === 1000 && ps[0].offset === 0 && ps[0].length === 400);
ok("loop passes follow on the loop length", starts(ps).slice(0, 4).join() === "1000,1400,1800,2200");
ok("the track is off the arrangement from the launch", l.overridden("t1") && l.cuts().get("t1").from === 1000);
ok("state: pending before, playing after", l.state("t1", 500).pending === "a" && l.state("t1", 1100).playing === "a");
ok("loop position", Math.abs(l.state("t1", 1500).phase - 0.25) < 1e-9);

l.launch("t1", clip("b", { o: 50, n: 1000, len: 800 }), 2100);
ps = l.pieces(1900);
const a = ps.filter((p) => p.blob.startsWith("a")), b = ps.filter((p) => p.blob.startsWith("b"));
ok("the old clip stops on the frame the new one starts", Math.max(...a.map((p) => p.start + p.length)) === 2100 && b[0].start === 2100);
ok("the new clip starts at its own offset", b[0].offset === 50 && b[0].length === 800 && b[1].start === 2900);

l.stopTrack("t1", 3300);
ps = l.pieces(2000);
ok("a stop cuts at its frame", Math.max(...ps.map((p) => p.start + p.length)) === 3300);
ok("after a stop the track stays off the arrangement", l.overridden("t1") && l.state("t1", 3400).playing === null);

// A jump keeps the loop's place.
const j = new Launcher();
j.launch("t2", clip("c"), 0);
j.jump(500, 10000);
ps = j.pieces(10000);
// The piece under the new playhead began 100 frames before it, so playback reads frame 100 of the loop there.
ok("after a jump the loop goes on where it was", ps[0].start === 9900 && ps[0].offset === 0 && ps[1].start === 10300);

// Audio shorter than the loop leaves a gap; a one-shot plays once.
const g = new Launcher();
g.launch("t3", clip("d", { n: 300, len: 400 }), 0);
g.launch("t4", clip("e", { loop: false }), 0);
ps = g.pieces(0);
ok("audio shorter than the loop: silence to the loop end", ps.filter((p) => p.track === "t3").slice(0, 2).map((p) => `${p.start}+${p.length}`).join() === "0+300,400+300");
ok("a clip with Loop off plays once", ps.filter((p) => p.track === "t4").length === 1 && g.state("t4", 450).playing === null);

// A warped clip: 800 source frames at twice the speed fill a 400-frame loop.
const wl = new Launcher();
wl.launch("t7", clip("w", { n: 800, len: 400, out: 400, srcAt: (into) => into * 2, warp: { on: true, mode: "complex", transpose: 0, formants: false }, wb: 60 }), 0);
ps = wl.pieces(0);
ok("a warped loop fills its length in transport frames", ps[0].length === 400 && ps[1].start === 400 && ps[0].offset === 0 && ps[0].id === "w");
wl.jump(100, 1100);
ok("a jump into a warped loop reads source frames at its speed", wl.pieces(1100)[0].offset === 0 && wl.pieces(1100)[0].start === 1000);

// Pieces are made ahead and made again as the playhead moves.
ok("pieces reach a minute and a half ahead, no further", Math.max(...starts(g.pieces(0), "t3")) < 90 * 48000 && g.pieces(0).filter((p) => p.track === "t3").length > 1000);
ok("more are needed near the end of what was made", !g.needsMore(0) && g.needsMore(70 * 48000));

// Transport stop and Back to Arrangement.
g.stopped();
ok("stop: nothing plays, the tracks stay off the whole arrangement", g.pieces(0).length === 0 && g.cuts().get("t3").from === 0 && g.overriding());
// The arrangement loop waits only while a clip plays (Leo 2026-11-30, "loop suddenly stopped working after session view").
ok("stop: tracks left off the arrangement don't hold the loop", !g.playing() && g.active());
g.backToArrangement(0);
ok("Back to Arrangement gives the tracks back", !g.overriding() && !g.active());
const h = new Launcher();
h.launch("t5", clip("f"), 1000);
h.backToArrangement(5000);
ok("while playing, the arrangement comes back from that frame", !h.overriding() && h.cuts().get("t5").to === 5000 && Math.max(...h.pieces(0).map((p) => p.start + p.length)) === 5000);
h.prune(6000);
ok("ended cuts are forgotten", !h.active());

// A track stopped while the transport plays: once its clip has ended the loop runs again,
// and the track stays off its whole arrangement, so a wrap before the launch stays silent.
const lp = new Launcher();
lp.launch("t7", clip("l"), 50000);
ok("a playing clip holds the arrangement loop", lp.playing());
lp.stopTrack("t7", 60000);
ok("a stopped clip still holds it until it has ended", lp.playing());
lp.prune(70000);
ok("then the loop runs again", !lp.playing() && lp.overridden("t7"));
ok("and the track stays off its whole arrangement", lp.cuts().get("t7").from === 0 && lp.cuts().get("t7").to === Infinity);

// Arrangement clips around a cut.
ok("a clip before the cut plays whole", JSON.stringify(uncut(0, 100, { from: 200, to: Infinity })) === "[[0,100]]");
ok("a clip across the cut start is cut there", JSON.stringify(uncut(100, 200, { from: 200, to: Infinity })) === "[[100,200]]");
ok("a clip across a finished cut plays both sides", JSON.stringify(uncut(0, 1000, { from: 200, to: 600 })) === "[[0,200],[600,1000]]");
ok("a clip inside the cut is silent", uncut(300, 100, { from: 200, to: 600 }).length === 0);

// Presence summary.
const p = new Launcher();
p.launch("t6", clip("g"), 100);
ok("summary names what plays or is about to", JSON.stringify(p.summary(0)) === '{"t6":"g"}');

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all passed");

// Quantize Audio's plan (src/arrange/quantize.ts): which hits become cuts and
// where each goes, with the lead track, sensitivity, strength and swing.
// Usage: node web/scripts/quantize-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/quantize.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "quantize.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.quantize-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { PPQ, cuts, target, moves, hitDb } = await import(tmp.href);
rmSync(tmp);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};

const S16 = PPQ / 4, bar = 4 * PPQ;
const hard = { grid: S16, strength: 1, swing: 0 };

ok("a hit 30 ticks late goes back to its 16th", target(S16 * 5 + 30, 0, hard) === S16 * 5);
ok("a hit 30 ticks early goes forward to its 16th", target(S16 * 5 - 30, 0, hard) === S16 * 5);
ok("50% strength moves half way", target(S16 * 5 + 40, 0, { ...hard, strength: 0.5 }) === S16 * 5 + 20);
ok("0% strength leaves it", target(S16 * 5 + 40, 0, { ...hard, strength: 0 }) === S16 * 5 + 40);
ok("the grid counts from the bar (a 7/8 bar starting off the quarter grid)", target(bar + 100 + 10, bar + 100, { ...hard, grid: PPQ }) === bar + 100);
const sw = { ...hard, grid: PPQ / 2, swing: 1 };
ok("full swing puts the off-beat 8th on the triplet", target(PPQ / 2 + 5, 0, sw) === PPQ / 2 + PPQ / 6, String(target(PPQ / 2 + 5, 0, sw)));
ok("swing leaves the on-beat 8th", target(PPQ + 5, 0, sw) === PPQ);
ok("a late off-beat goes to the swung line, not the straight one", target(PPQ / 2 + PPQ / 6 + 3, 0, sw) === PPQ / 2 + PPQ / 6);

const hits = [
  { track: "kick", tick: 10, db: -3 }, { track: "kick", tick: PPQ + 15, db: -4 },
  { track: "snare", tick: PPQ / 2 - 20, db: -6 }, { track: "hat", tick: PPQ / 4 + 8, db: -30 },
  { track: "kick", tick: PPQ + 40, db: -5 },
];
const all = { lead: null, sensitivity: 1, merge: S16 / 2, s: 0, e: bar };
ok("all tracks: every hit, close ones joined", JSON.stringify(cuts(hits, all)) === JSON.stringify([10, PPQ / 4 + 8, PPQ / 2 - 20, PPQ + 15]), JSON.stringify(cuts(hits, all)));
ok("lead track: only its hits", JSON.stringify(cuts(hits, { ...all, lead: "kick" })) === JSON.stringify([10, PPQ + 15]));
ok("low sensitivity drops the quiet hat", !cuts(hits, { ...all, sensitivity: 0.3 }).includes(PPQ / 4 + 8));
ok("hits outside the range don't count", cuts(hits, { ...all, s: PPQ / 2, e: bar }).every((t) => t > PPQ / 2));
ok("no hits, no cuts", cuts([], all).length === 0);

const mv = moves([10, PPQ / 2 - 20, PPQ + 15], () => 0, hard);
ok("moves keep each cut and its line", JSON.stringify(mv) === JSON.stringify([{ from: 10, to: 0 }, { from: PPQ / 2 - 20, to: PPQ / 2 }, { from: PPQ + 15, to: PPQ }]), JSON.stringify(mv));
const crowd = moves([100, 130], () => 0, { ...hard, grid: PPQ });
ok("two cuts that would land on one line: the second is left out, pieces never swap", crowd.length === 1 && crowd[0].from === 100, JSON.stringify(crowd));
ok("moves are in order", moves([10, 500, 990, 1500, 2000], () => 0, hard).every((m, i, a) => !i || m.to > a[i - 1].to));

const RATE = 48000, x = new Float32Array(RATE);
for (let i = 0; i < 300; i++) x[1000 + i] = 0.5 * Math.exp(-i / 100);
ok("a hit's level is the peak of its first 10 ms", Math.abs(hitDb([x], 1000, RATE) - 20 * Math.log10(0.5)) < 0.01);
ok("silence is -120 dB", hitDb([x], 20000, RATE) === -120);

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("quantize-test passed");

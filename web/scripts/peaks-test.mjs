// Waveform levels (src/arrange/peaks.ts): the loudest sample and the
// loudness over any range read from the levels match reading every sample.
// Usage: node web/scripts/peaks-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/peaks.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "peaks.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.peaks-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { fromPcm, fromPeaks, peakIn, rmsIn } = await import(tmp.href);
rmSync(tmp);

let fails = 0;
const check = (ok, what) => { if (!ok) { fails++; console.log("FAIL", what); } };

// Two channels of bursts over quiet noise, an odd length so the last bin is short.
let seed = 7;
const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647 - 0.5;
const n = 300_001;
const pcm = [new Float32Array(n), new Float32Array(n)];
for (let f = 0; f < n; f++) { const burst = f % 9000 < 40 ? 1.6 : 0.05; pcm[0][f] = rnd() * burst; pcm[1][f] = rnd() * burst * 0.7; }
const levels = await fromPcm(pcm);

const peakOf = (a, b) => { let m = 0; for (const ch of pcm) for (let f = a; f < Math.min(b, n); f++) m = Math.max(m, Math.abs(ch[f])); return m; };
const msOf = (a, b) => { let s = 0; for (const ch of pcm) for (let f = a; f < b; f++) s += ch[f] * ch[f]; return s / ((b - a) * pcm.length); };

// Peaks are exact over any range: short, long, across bins, at the end.
for (let k = 0; k < 400; k++) {
  const len = [1, 3, 63, 64, 65, 200, 1000, 4096, 50_000][k % 9];
  const a = Math.floor(Math.abs(rnd()) * 2 * (n - 1));
  const b = Math.min(n, a + len);
  const got = peakIn(levels, pcm, a, b), want = peakOf(a, Math.max(b, a + 1));
  check(Math.abs(got - want) < 1e-6, `peak ${a}..${b}: ${got} vs ${want}`);
}
check(peakIn(levels, pcm, 0, n) === peakOf(0, n), "peak of the whole file");

// Loudness: whole bins match the samples; a short range takes the bin it starts in.
for (const [a, b] of [[0, 64], [640, 64 * 40], [128, 128 + 64 * 1000], [64 * 4000, 64 * 4500]]) {
  const got = rmsIn(levels, a, b, 64), want = Math.sqrt(msOf(a, b));
  check(Math.abs(got - want) < 1e-4 * Math.max(1, want), `loudness ${a}..${b}: ${got} vs ${want}`);
}
{
  const got = rmsIn(levels, 300, 310, 256), want = Math.sqrt(msOf(256, 512));
  check(Math.abs(got - want) < 1e-5, `a short range takes its 256-frame bin: ${got} vs ${want}`);
}
check(rmsIn(levels, n + 1000, n + 2000, 64) === 0, "past the end is silent");

// From an overview alone: every bin a range touches counts, and there is no loudness.
const over = new Float32Array(Math.ceil(n / 256));
for (let i = 0; i < over.length; i++) over[i] = peakOf(i * 256, (i + 1) * 256);
const fromOver = fromPeaks(over, 256);
for (let k = 0; k < 200; k++) {
  const a = Math.floor(Math.abs(rnd()) * 2 * (n - 1)), b = Math.min(n, a + 1 + (k * 997) % 40_000);
  const i0 = Math.floor(a / 256), i1 = Math.max(i0 + 1, Math.ceil(b / 256));
  let want = 0;
  for (let i = i0; i < i1; i++) want = Math.max(want, over[i]);
  check(peakIn(fromOver, null, a, b) === want, `overview peak ${a}..${b}`);
}
check(rmsIn(fromOver, 0, 1000, 256) === null, "no loudness without the samples");

if (fails) { console.log(`${fails} failed`); process.exit(1); }
console.log("peaks-test passed");

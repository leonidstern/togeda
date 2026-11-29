// Hearing bench (Leo 2026-11-29, "do recs" 1, 2, 3, 5 on the music perception page): the measures that follow the
// ear (headless/hearing.ts, src/arrange/consonance.ts) on sounds with a known answer, no togeda-render needed.
//  - roughness: the reference (1 kHz, 100% AM at 70 Hz) reads 1 asper; a sine, 4 Hz and 300 Hz AM about 0; two
//    sines a semitone apart rougher than a clean triad; a major third at C0 of saws rougher than a fifth at C2.
//  - tilt: pink noise 0 dB an octave, white +3; a louder kick or softer hats don't move the harsh bump.
//  - heard: 3 kHz counts more than 100 Hz at the same level; played quietly the low end weakens.
//  - consonance: chords ranked as listeners rank them (major < minor < augmented < diminished by periodicity;
//    octave < fifth < fourth < thirds < seconds by roughness), close low voicings found under middle C only.
//   node web/scripts/hearing-bench.mjs
import { createRequire } from "node:module";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..", "..");
const DIR = mkdtempSync(join(tmpdir(), "hearing-bench-"));
const { build } = createRequire(createRequire(join(ROOT, "web/package.json")).resolve("vite"))("esbuild");
const load = async (src, name) => { const out = join(DIR, `${name}.mjs`); await build({ entryPoints: [join(ROOT, src)], bundle: true, format: "esm", platform: "node", outfile: out, logLevel: "error" }); return import(pathToFileURL(out).href); };
const H = await load("web/scripts/headless/hearing.ts", "hearing"), S = await load("web/scripts/headless/spectrum.ts", "spectrum"), C = await load("web/src/arrange/consonance.ts", "consonance");
rmSync(DIR, { recursive: true, force: true });

let failed = 0;
const ok = (what, cond, got) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${got !== undefined ? `  (${got})` : ""}`); if (!cond) failed++; };
const R = 48000;
// mulberry32: a plain LCG's spectrum isn't flat enough for the noise checks.
let seed = 7; const rnd = () => { seed = (seed + 0x6d2b79f5) >>> 0; let t = seed; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return (((t ^ (t >>> 14)) >>> 0) / 2 ** 32) * 2 - 1; };
const sig = (sec, f) => Float32Array.from({ length: Math.round(sec * R) }, (_, i) => f(i / R));
const saw = (hz, t, n = 40) => { let v = 0; for (let k = 1; k <= n && hz * k < 20000; k++) v += Math.sin(2 * Math.PI * hz * k * t) / k; return v; };
const sin = (hz, t) => Math.sin(2 * Math.PI * hz * t);
const am = (fm) => sig(3, (t) => 0.25 * (1 + Math.cos(2 * Math.PI * fm * t)) * sin(1000, t));
const hz = (p) => 440 * 2 ** ((p - 69) / 12);

// ---- Roughness.
const rough = (x) => H.roughOf(x, R).median;
const ref = rough(am(70));
ok("the reference reads 1 asper", Math.abs(ref - 1) < 0.05, ref);
ok("a steady 1 kHz sine is smooth", rough(sig(3, (t) => 0.3 * sin(1000, t))) < 0.03);
ok("4 Hz AM is fluctuation, not roughness", rough(am(4)) < 0.05, rough(am(4)));
ok("300 Hz AM is past roughness", rough(am(300)) < 0.1, rough(am(300)));
ok("40 Hz AM is rough, less than 70 Hz", rough(am(40)) > 0.3 && rough(am(40)) < ref, rough(am(40)));
const m2 = rough(sig(3, (t) => 0.1 * (sin(440, t) + sin(466.16, t)))), triad = rough(sig(3, (t) => 0.1 * (sin(261.63, t) + sin(329.63, t) + sin(392, t))));
ok("two sines a semitone apart are rougher than a triad of sines", m2 > triad + 0.03, `${m2} vs ${triad}`);
const lowThird = rough(sig(3, (t) => 0.05 * (saw(hz(24), t) + saw(hz(28), t)))), fifth = rough(sig(3, (t) => 0.05 * (saw(hz(48), t) + saw(hz(55), t))));
ok("a major third of saws at C0 is rougher than a fifth at C2", lowThird > fifth + 0.2, `${lowThird} vs ${fifth}`);
ok("white noise isn't rough (its channels don't move together)", rough(sig(3, () => 0.2 * rnd())) < 0.1);

// ---- Tilt and the heard balance.
const spec = (x) => S.average(S.thirdsPerSecond(x, R));
let b = [0, 0, 0, 0, 0, 0, 0];
const pink = () => { const w = rnd(); b[0] = 0.99886 * b[0] + w * 0.0555179; b[1] = 0.99332 * b[1] + w * 0.0750759; b[2] = 0.969 * b[2] + w * 0.153852; b[3] = 0.8665 * b[3] + w * 0.3104856; b[4] = 0.55 * b[4] + w * 0.5329522; b[5] = -0.7616 * b[5] - w * 0.016898; const p = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362; b[6] = w * 0.115926; return p * 0.05; };
const tp = H.tiltOf(spec(sig(4, pink))), tw = H.tiltOf(spec(sig(4, () => 0.1 * rnd())));
ok("pink noise tilts 0 dB an octave", Math.abs(tp.dbPerOct) < 0.5, tp.dbPerOct);
ok("white noise tilts +3 dB an octave", Math.abs(tw.dbPerOct - 3) < 0.5, tw.dbPerOct);
ok("pink noise has no bumps", Math.abs(tp.mudDb) < 1.5 && Math.abs(tp.harshDb) < 1.5, `${tp.mudDb}, ${tp.harshDb}`);
const kick = (t, a) => { const u = t % 0.5, f = 50 + 100 * Math.exp(-u * 30); return Math.sin(2 * Math.PI * f * u) * Math.exp(-u * 8) * a; };
const hat = (t, a) => ((t * 4) % 1 < 0.03 ? rnd() * a : 0);
const mixOf = (k, h, lift = 0) => sig(4, (t) => 0.05 * (saw(220, t) + saw(277.18, t) + saw(329.63, t)) + kick(t, k) + hat(t, h) + lift * 0.05 * (sin(3000, t) + sin(3700, t)));
const soft = H.tiltOf(spec(mixOf(0.2, 0.1))), loud = H.tiltOf(spec(mixOf(0.9, 0.1))), quietHats = H.tiltOf(spec(mixOf(0.2, 0.02))), lifted = H.tiltOf(spec(mixOf(0.2, 0.1, 1)));
ok("a louder kick doesn't move the harsh bump", Math.abs(soft.harshDb - loud.harshDb) < 1.5, `${soft.harshDb} vs ${loud.harshDb}`);
ok("softer hats don't move it either", Math.abs(soft.harshDb - quietHats.harshDb) < 1.5, `${soft.harshDb} vs ${quietHats.harshDb}`);
ok("a 3 kHz lift shows as a harsh bump", lifted.harshDb > soft.harshDb + 5, `${lifted.harshDb} vs ${soft.harshDb}`);
const flat = H.THIRD_HZ.map((f) => (f === 100 || f === 3150 ? -20 : -80)), hb = H.heardBands(flat);
ok("at the same level 3 kHz sounds louder than 100 Hz", hb[H.THIRD_HZ.indexOf(3150)] > 2 * hb[H.THIRD_HZ.indexOf(100)], `${hb[H.THIRD_HZ.indexOf(3150)].toFixed(2)} vs ${hb[H.THIRD_HZ.indexOf(100)].toFixed(2)} sones`);
ok("1 kHz at 40 dB is 1 sone, 40 phon", Math.abs(H.phonOf(1000, 40) - 40) < 0.1 && Math.abs(H.soneOf(40) - 1) < 1e-9, H.phonOf(1000, 40).toFixed(2));
const hp = H.heardOf(spec(sig(4, pink)));
ok("played quietly, the low end weakens", hp.quietLowDb < -1, hp.quietLowDb);

// ---- Consonance from the notes.
const per = (ps) => C.periodicity(ps), cr = (ps) => C.chordRough(ps);
ok("periodicity: major < minor < augmented < diminished", per([60, 64, 67]) < per([60, 63, 67]) && per([60, 63, 67]) < per([60, 64, 68]) && per([60, 64, 68]) < per([60, 63, 66]), [per([60, 64, 67]), per([60, 63, 67]), per([60, 64, 68]), per([60, 63, 66])].join(" < "));
const dy = [12, 7, 5, 4, 2, 1].map((i) => cr([60, 60 + i]));
ok("roughness: octave < fifth < fourth < major third < second < minor second", dy.every((x, i) => i === 0 || x > dy[i - 1]), dy.join(" < "));
ok("a minor second at middle C reads 1", Math.abs(cr([60, 61]) - 1) < 1e-9);
ok("a major third is rougher two octaves down", cr([36, 40]) > cr([60, 64]) * 2, `${cr([36, 40])} vs ${cr([60, 64])}`);
ok("close low voicings: C1-E1 and E1-G1, not C3-E3 or C1-G1", C.closeLowPairs([36, 40, 43]).length === 2 && C.closeLowPairs([60, 64]).length === 0 && C.closeLowPairs([36, 43]).length === 0, C.closeLowPairs([36, 40, 43]).join("; "));
const c = C.consonanceOf([{ p: 60, s: 0, e: 4 }, { p: 64, s: 0, e: 4 }, { p: 61, s: 2, e: 4 }], 0, 4);
ok("a stretch: weighted by time, the worst moment kept", c.worstRough > c.rough && c.rough > cr([60, 64]), `${c.rough}, worst ${c.worstRough}`);

console.log(failed ? `\n${failed} failed` : "\nall passed");
process.exit(failed ? 1 : 0);

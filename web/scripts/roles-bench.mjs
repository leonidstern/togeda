// Roles, auditions and motifs bench (Leo 2026-11-28, "do other stuff like 2,3,5"): cases with a known answer for
// item 2 (roles beyond four parts: which roles a reference asks for, one entering at a time, all at the peak,
// thinning only when the reference thins, the kit in half-time), item 3 (the audition's vetoes on a worst second,
// a held note's pitch, spikes and clipping; the 1/3-octave spectrum and the masking map on parts with known
// overlaps) and item 5 (a theme stated, varied by register, timbre, rhythm and harmonic rhythm, returning changed,
// never the reference's notes). Pure: synthetic plans and sounds, no plug-ins, no files kept. Prints each group's
// hit rate and fails under the floors.
//   node web/scripts/roles-bench.mjs      (SHOW=1 prints every miss)
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..", "..");
// The generative side imports without extensions (as the page's build): bundled once with esbuild for Node.
const { build } = createRequire(createRequire(join(ROOT, "web/package.json")).resolve("vite"))("esbuild");
const DIR = mkdtempSync(join(tmpdir(), "roles-bench-")), entry = join(DIR, "entry.ts");
writeFileSync(entry, ["web/generative/like.ts", "web/generative/roles.ts", "web/scripts/headless/spectrum.ts"].map((p, i) => `export * as m${i} from ${JSON.stringify(join(ROOT, p))};`).join("\n"));
await build({ entryPoints: [entry], bundle: true, platform: "node", format: "esm", outfile: join(DIR, "b.mjs"), logLevel: "error" });
const B = await import(pathToFileURL(join(DIR, "b.mjs")).href);
rmSync(DIR, { recursive: true, force: true });
const { arrangeLike } = B.m0, { vary, themeOf } = B.m1, SP = B.m2;

const score = new Map();
const hit = (k, ok, why) => { const s = score.get(k) ?? { n: 0, ok: 0, miss: [] }; s.n++; if (ok) s.ok++; else s.miss.push(why); score.set(k, s); };

// ---- Item 2: roles. A song like Windhover's numbers: 8 sections, a quick build, peak at 68%, ends at full.
const curve = (f, n = 24) => Array.from({ length: n }, (_, i) => f(i / (n - 1)));
const base = (o = {}) => ({
  bpm: o.bpm ?? 85, minor: true, sections: [{ bars: 4, db: -17 }, { bars: 12, db: -3 }, { bars: 12, db: -2.4 }, { bars: 12, db: -3.6 }, { bars: 12, db: -8.5 }, { bars: 12, db: -1.1 }, { bars: 12, db: 0 }, { bars: 12, db: -2.1 }],
  drums: o.noDrums ? null : { kick: [0.5, 0.4, 0.4, 0.4, 0.4, 0.4, 0.3, 0.3, 0.4, 0.3, 0.3, 0.3, 0.3, 0.2, 0.4, 0.2], snare: [0.2, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0.2, 0.2, 0.1, 0.2, 0.1, 0.1, 0.2, 0.1, 0.2], hats: [0.3, 0.2, 0.3, 0.2, 0.3, 0.1, 0.4, 0.2, 0.4, 0.2, 0.4, 0.2, 0.5, 0.2, 0.5, 0.2] },
  swing: 50, feel: {}, chords: { loop: ["i", "bVI", "bVII", "i"], barsPerChord: 1.1, outside: 0 },
  melody: { range: 15, steps: 0.4, leaps: 0.2, notesPerBar: 2, offbeat: 0.3, comesBack: 0.6, rising: 0.5 },
  fillShare: o.fill ?? 0, gapShare: 0, impactShare: o.impacts ?? 0, tensionBuilt: 0.3, introBars: 2, contrastDb: 10, longestStill: 0, fullEnergyBar: 31, busyLow: 6.4, busyMid: 5.5, busyHigh: 4, breakShare: 0.2, mode: "Phrygian",
  story: { energy: o.energy ?? curve((x) => (x < 0.68 ? 0.2 + x : 0.9 + 0.1 * (x < 0.75 ? 1 : 0.5))), density: o.density ?? curve((x) => Math.min(1, 0.2 + x * 1.2)), resolves: o.resolves ?? "ends at full", atOnce: !!o.atOnce },
  layers: o.layers ?? [{ kind: "bass", score: 1 }, { kind: "pad", score: 0.93 }, { kind: "kick", score: 0.8 }, { kind: "pluck", score: 0.77 }],
  words: o.words ?? ["Dark", "Tense", "Warm", "Ambient", "Reverberant", "Pure", "Film"],
});
const KEY = { root: 9, minor: true };
const plan = (o, seed = 2) => arrangeLike([base(o)], KEY, { seed, roles: true });
const W = plan({});
const names = W.roles.map((r) => r.name);
for (const want of ["Pad", "Drone", "Texture", "Bass", "Motif", "Kick", "Rim", "Shaker", "Sub"]) hit("roles", names.includes(want), `Windhover-like: no ${want} (${names})`);
// Impacts only where the reference has them (Windhover's impact share is 0).
hit("roles", !names.includes("Impacts"), `Impacts with an impact share of 0 (${names})`);
const IMP = plan({ impacts: 0.3 });
hit("roles", IMP.roles.some((r) => r.name === "Impacts") && IMP.phrases.some((p) => p.on.includes("Impacts")), "no Impacts with an impact share of 0.3");
hit("roles", names[0] === "Pad", `first role ${names[0]}`);
// One at a time where it builds: never more than one new layered role a phrase before the peak.
const layered = (p) => p.on.filter((n) => n !== "Impacts");
{
  let ok = true, prev = 0;
  // (A role that played before may come back with others after a break; a first entry is one a phrase.)
  const seen = new Set();
  for (const p of W.phrases) { const fresh = layered(p).filter((n) => !seen.has(n)); if (fresh.length > 1) ok = false; fresh.forEach((n) => seen.add(n)); }
  void prev;
  hit("roles", ok, `more than one role entered first in a phrase: ${W.phrases.map((p) => layered(p).join("+")).join(" | ")}`);
  hit("roles", layered(W.phrases[0]).length === 1, `first phrase plays ${layered(W.phrases[0]).length}`);
  const total = W.sections.reduce((a, s) => a + s.bars, 0), pk = base({}).story.energy.indexOf(Math.max(...base({}).story.energy)) / base({}).story.energy.length;
  const peakSec = W.sections.find((s) => pk >= s.at / total && pk < (s.at + s.bars) / total);
  const inPeak = W.phrases.filter((p) => p.at >= peakSec.at && p.at < peakSec.at + peakSec.bars);
  hit("roles", inPeak.every((p) => layered(p).length === W.roles.filter((r) => r.kind !== "impact").length), `not all at the peak: ${inPeak.map((p) => layered(p).length)}`);
  const after = W.phrases.filter((p) => p.at >= peakSec.at + peakSec.bars && W.sections.find((s) => p.at >= s.at && p.at < s.at + s.bars).energy !== "break");
  hit("roles", after.every((p) => layered(p).length >= W.roles.length - 1), `thinned after the peak though the reference ends at full: ${after.map((p) => layered(p).length)}`);
  const pulse = base({}).story.density.findIndex((x) => x >= 0.6) / base({}).story.density.length;
  const firstKick = W.phrases.find((p) => p.on.includes("Kick"));
  hit("roles", !!firstKick && (firstKick.at + 2) / total >= pulse, `the kick before the pulse: bar ${firstKick?.at + 1}`);
  // Most are silent most of the time: the sparse roles play in under half the phrases.
  const sparse = ["Sub", "Texture"].map((n) => W.clips.filter((c) => c.part === n).reduce((a, c) => a + c.bars, 0) / total);
  hit("roles", sparse.every((x) => x < 0.5), `sparse roles play ${sparse.map((x) => Math.round(x * 100))}% of the bars`);
}
// Half-time at 85: the rim on beat 3 only (step 8); at 120 on 2 and 4.
const rimSteps = (p) => new Set(p.clips.filter((c) => c.part === "Rim").flatMap((c) => c.notes.filter((n) => n.velocity > 60).map((n) => Math.round((n.at % 4) * 4))));
hit("roles", [...rimSteps(W)].join() === "8", `half-time rim steps ${[...rimSteps(W)]}`);
const F = plan({ bpm: 120 });
hit("roles", [...rimSteps(F)].sort((a, b) => a - b).join() === "4,12", `120 BPM rim steps ${[...rimSteps(F)]}`);
// The shaker fills the top: 8ths early, 16ths at the loud phrases.
const shakerPerBar = (p) => { const c = p.clips.filter((x) => x.part === "Shaker"); return c.length ? Math.max(...c.map((x) => x.notes.length / x.bars)) : 0; };
hit("roles", shakerPerBar(W) >= 16, `the shaker tops out at ${shakerPerBar(W)} a bar`);
// A reference that thins: fewer roles after its peak.
const T = plan({ energy: curve((x) => (x < 0.3 ? 0.3 + 2 * x : 0.9 - x)), resolves: "thins out" });
{ const k = T.phrases.map((p) => layered(p).length), top = k.indexOf(Math.max(...k)); hit("roles", k.at(-1) < k[top], `didn't thin: ${k}`); }
// Everything in at once: the first phrase holds more than one.
const A = plan({ atOnce: true, energy: curve(() => 1) });
hit("roles", layered(A.phrases[0]).length > 1, `at once, first phrase ${layered(A.phrases[0]).length}`);
// No drums heard, no drum steps: no kit; no ambient words: no drone, texture or impacts.
const N = plan({ noDrums: true, layers: [{ kind: "pad", score: 0.9 }, { kind: "pluck", score: 0.7 }], words: ["Bright", "Pop"] });
hit("roles", !N.roles.some((r) => ["Kick", "Rim", "Shaker"].includes(r.name)), `kit without drums: ${N.roles.map((r) => r.name)}`);
hit("roles", !N.roles.some((r) => ["Drone", "Texture", "Impacts"].includes(r.name)), `ambient roles without the words: ${N.roles.map((r) => r.name)}`);
// Fills on the reference's share of section changes: none at 0, some at 0.5.
const fillBars = (p) => p.clips.filter((c) => c.part === "Rim").reduce((a, c) => a + (c.notes.filter((n) => n.at % 4 >= 3 && n.velocity < 100 && n.velocity > 60).length >= 3 ? 1 : 0), 0);
hit("roles", fillBars(W) === 0, `fills with a share of 0: ${fillBars(W)}`);
hit("roles", fillBars(plan({ fill: 0.5 })) >= 1, `no fills with a share of 0.5`);
// Seeds: the same seed, the same plan.
hit("roles", JSON.stringify(plan({}, 7).clips) === JSON.stringify(plan({}, 7).clips), "not repeatable");

// ---- Item 5: the motif.
const M = W.motif, used = M.map((v, i) => [v, i]).filter(([v]) => v !== "rest");
hit("motif", used[0]?.[0] === "statement", `first ${used[0]?.[0]}`);
hit("motif", used[1]?.[0] === "again", `second ${used[1]?.[0]}`);
for (const v of ["octave", "augmented", "diminished", "timbre", "reharmonized"]) hit("motif", M.includes(v), `no ${v} (${M.filter((x) => x !== "rest")})`);
hit("motif", used.at(-1)?.[0] === "return" && used.at(-1)[1] >= W.phrases.length * 0.7, `the last is ${used.at(-1)?.[0]} at phrase ${used.at(-1)?.[1]} of ${W.phrases.length}`);
hit("motif", M.filter((v) => v === "reharmonized").length === 1, `reharmonized ${M.filter((v) => v === "reharmonized").length} times (sparing: once)`);
hit("motif", M.filter((v) => v === "rest").length >= M.length * 0.4, `rests in ${M.filter((v) => v === "rest").length} of ${M.length} phrases`);
{
  let s = 3; const rand = () => ((s = (s * 1103515245 + 12345) >>> 0) / 2 ** 32);
  const th = themeOf({ M: { range: 15, steps: 0.4, leaps: 0.2, notes: 2, off: 0.3, back: 0.6, rising: 0.5 }, rand });
  const deg = (d) => 69 + Math.floor(d / 7) * 12 + [0, 1, 3, 5, 7, 8, 10][((d % 7) + 7) % 7];
  const st = vary(th, "statement", deg), oc = vary(th, "octave", deg), au = vary(th, "augmented", deg), di = vary(th, "diminished", deg), re = vary(th, "return", deg);
  hit("motif", oc.every((n, i) => n.pitch === st[i].pitch + 12), "octave isn't +12");
  hit("motif", au.every((n, i) => Math.abs(n.at - st[i].at * 2) < 1e-9 && au.at(-1).at < 16), "augmentation isn't twice as slow inside the phrase");
  hit("motif", di.length === st.length * 3 && di.slice(0, st.length).every((n, i) => Math.abs(n.at - st[i].at / 2) < 1e-9), "diminution isn't twice as fast");
  hit("motif", re.slice(0, -1).every((n, i) => n.at === st[i].at) && re.some((n, i) => n.pitch !== st[i].pitch) && re.at(-1).pitch === deg(0), "the return isn't the theme's rhythm, changed, ending on the tonic");
  hit("motif", th.every((n) => n.at < 8) && th.length >= 3, "the theme isn't 2 bars");
}
// The timbre phrase: the theme on the Pad (its patch), the Motif silent there.
{
  const i = M.indexOf("timbre"), at = W.phrases[i]?.at;
  const pad = W.clips.find((c) => c.part === "Pad" && at >= c.at && at < c.at + c.bars), mot = W.clips.find((c) => c.part === "Motif" && at >= c.at && at < c.at + c.bars);
  const rel = pad ? pad.notes.filter((n) => n.at >= (at - pad.at) * 4 && n.at < (at - pad.at + 4) * 4) : [];
  hit("motif", rel.length > 3 * 4 + 2, `the Pad doesn't carry the theme in the timbre phrase (${rel.length} notes)`);
  hit("motif", !mot || !mot.notes.some((n) => n.at >= (at - mot.at) * 4 && n.at < (at - mot.at + 4) * 4), "the Motif plays in the timbre phrase");
}
// The reharmonized phrase: chords change twice as often, with a bVI (F in A).
{
  const i = M.indexOf("reharmonized"), at = W.phrases[i]?.at, pad = W.clips.find((c) => c.part === "Pad" && at >= c.at && at < c.at + c.bars);
  const ns = pad ? pad.notes.filter((n) => n.at >= (at - pad.at) * 4 && n.at < (at - pad.at + 4) * 4) : [];
  hit("motif", ns.some((n) => n.at % 4 === 2) && ns.some((n) => n.pitch % 12 === 5), "no reharmonization (half-bar chords with bVI)");
}
// Never the reference's notes: the motif's 4-note interval runs against the kept top line of Windhover (when here).
{
  const dir = join(process.env.HOME ?? "", ".togeda/taste/links/music");
  const refTop = existsSync(dir) ? readdirSync(dir).map((n) => { try { return JSON.parse(readFileSync(join(dir, n), "utf8")); } catch { return null; } }).find((m) => m && Math.abs(m.seconds - 236) < 30)?.top : null;
  if (refTop?.length) {
    const grams = (ps) => { const iv = ps.slice(1).map((p, i) => p - ps[i]), g = new Set(); for (let i = 0; i + 3 <= iv.length; i++) g.add(iv.slice(i, i + 3).join(",")); return g; };
    const theirs = grams(refTop.map((n) => n.pitch));
    for (const seed of [1, 2, 3, 4, 5]) {
      const P = plan({}, seed), mine = P.clips.filter((c) => c.part === "Motif").flatMap((c) => c.notes.map((n) => n.pitch)), g = grams(mine);
      const same = [...g].filter((x) => theirs.has(x)).length;
      // Short interval runs (steps) are shared by any two lines in a mode; a copy shares most of them.
      hit("motif", same / Math.max(1, g.size) < 0.6, `seed ${seed}: ${same} of ${g.size} interval runs are Windhover's top line's`);
    }
  }
}

// ---- Item 3: vetoes (spectrum.ts) on synthetic seconds.
const R = 48000;
const sig = (sec, f) => Float32Array.from({ length: Math.round(sec * R) }, (_, i) => f(i / R));
const vt = (x, o = {}) => SP.vetoes(SP.seconds(x, R), o);
const clean = sig(6, (t) => 0.2 * Math.sin(2 * Math.PI * 220 * t) + 0.1 * Math.sin(2 * Math.PI * 440 * t));
hit("vetoes", vt(clean, { held: true, pitched: true, wobble: SP.pitchWobble(clean, R) }).why.length === 0, `a clean held note vetoed: ${vt(clean, { held: true }).why}`);
const rough = sig(6, (t) => (0.2 * Math.sin(2 * Math.PI * 220 * t)) * (0.5 + 0.5 * Math.sin(2 * Math.PI * 40 * t)));
hit("vetoes", vt(rough, { held: true }).why.some((w) => /rough/.test(w)), `40 Hz flutter not rough: ${vt(rough, { held: true }).worst.rough}`);
hit("vetoes", !vt(rough, { held: false, hit: true }).why.some((w) => /rough/.test(w)), "a hit judged on roughness");
let ph = 0; const wob = sig(6, (t) => { ph += (2 * Math.PI * 220 * 2 ** ((80 * Math.sin(2 * Math.PI * 1.5 * t)) / 1200)) / R; return 0.2 * Math.sin(ph); });
const ww = SP.pitchWobble(wob, R);
hit("vetoes", !!ww && ww.cents > SP.CEIL.wobbleCents && vt(wob, { pitched: true, wobble: ww }).why.some((w) => /wobbles/.test(w)), `±80 cents not caught: ${JSON.stringify(ww)}`);
const steadyW = SP.pitchWobble(clean, R);
hit("vetoes", !!steadyW && steadyW.cents < 10 && Math.abs(steadyW.hz - 220) < 4, `steady pitch read ${JSON.stringify(steadyW)}`);
const spike = sig(8, (t) => (t >= 4 && t < 5 ? 0.9 : 0.05) * Math.sin(2 * Math.PI * 330 * t));
hit("vetoes", vt(spike).why.some((w) => /spike/.test(w)), `a +25 dB second not a spike: ${vt(spike).why}`);
hit("vetoes", SP.vetoes(SP.seconds(clean, R), { peak: 1 }).why.includes("clips"), "a full-scale peak not clipping");
let ns = 7; const noise = () => ((ns = (ns * 1103515245 + 12345) >>> 0) / 2 ** 32) * 2 - 1;
const harshX = sig(6, (t) => 0.05 * Math.sin(2 * Math.PI * 110 * t) + 0.2 * Math.sin(2 * Math.PI * 3000 * t) + 0.05 * noise());
hit("vetoes", vt(harshX).why.some((w) => /harsh/.test(w)), `2-5 kHz noise not harsh: ${vt(harshX).worst.harsh}`);
hit("vetoes", !vt(harshX, { hit: true }).why.some((w) => /harsh/.test(w)), "a hit judged on harshness");
const mud = sig(6, (t) => 0.3 * Math.sin(2 * Math.PI * 300 * t) + 0.02 * Math.sin(2 * Math.PI * 2000 * t));
hit("vetoes", vt(mud, { mix: true }).why.some((w) => /mud/.test(w)) && !vt(mud).why.some((w) => /mud/.test(w)), "mud judged wrong (a mix: veto; a part alone: none)");

// ---- Item 3: the 1/3-octave spectrum and masking with known overlaps.
const tone = (hz, amp, sec = 6) => sig(sec, (t) => amp * Math.sin(2 * Math.PI * hz * t));
for (const hz of [50, 125, 1000, 4000]) { const th = SP.relative(SP.average(SP.thirdsPerSecond(tone(hz, 0.3), R))); hit("spectrum", SP.THIRD_HZ[th.indexOf(Math.max(...th))] === hz, `a ${hz} Hz sine peaks at ${SP.THIRD_HZ[th.indexOf(Math.max(...th))]}`); }
const mixOf = (...xs) => Float32Array.from(xs[0], (_, i) => xs.reduce((a, x) => a + x[i], 0));
const parts = [
  { name: "Pad", x: mixOf(tone(250, 0.3), tone(500, 0.15)) },
  { name: "Lead", x: mixOf(tone(250, 0.095), tone(2000, 0.2)) },  // 10 dB under the pad at 250 Hz
  { name: "Air", x: tone(8000, 0.1) },                             // alone in its band
];
const mm = SP.maskingMap(parts.map((p) => ({ name: p.name, db: SP.average(SP.thirdsPerSecond(p.x, R)) })));
const top = mm.clashes[0];
hit("masking", !!top && top.a === "Pad" && top.b === "Lead" && top.hz === 250, `top clash ${JSON.stringify(top)}`);
hit("masking", !!top && Math.abs(top.buriedDb - 10) <= 1.5, `buried ${top?.buriedDb} dB (10 dB known)`);
hit("masking", !mm.clashes.some((c) => c.a === "Air" || c.b === "Air"), "Air, alone at 8 kHz, in a clash");
hit("masking", mm.bands.find((b) => b.hz === 250).sharing.join() === "Pad,Lead", `250 Hz shared by ${mm.bands.find((b) => b.hz === 250).sharing}`);
hit("masking", (mm.hides.find((h) => h.name === "Pad").share > 0) && mm.hidden.find((h) => h.name === "Lead").share > 0.1, "the pad doesn't hide the lead");
const fx = SP.fixesFor(top ?? { hz: 250, a: "Pad", b: "Lead", masker: "Pad" }, (n) => ({ Lead: 0, Pad: 1 })[n] ?? 2, "/p", () => true);
hit("masking", /--track "Pad" --cut 250/.test(fx[0]) && fx.some((f) => /"Lead" transpose --semitones 12/.test(f)) && fx.some((f) => /--avoid 250/.test(f)), `fixes ${fx.join(" | ")}`);
const fx2 = SP.fixesFor(top ?? { hz: 250, a: "Pad", b: "Lead", masker: "Pad" }, (n) => ({ Pad: 0, Lead: 1 })[n] ?? 2, "/p", () => true);
hit("masking", /transpose/.test(fx2[0]) && /--track "Pad" --cut/.test(fx2.at(-1)), `fixes when the lead matters less: ${fx2.join(" | ")}`);

const FLOOR = { roles: 0.9, motif: 0.85, vetoes: 0.85, spectrum: 1, masking: 0.85 };
let bad = 0;
for (const [k, s] of score) {
  const rate = s.ok / s.n, low = rate < (FLOOR[k] ?? 0);
  if (low) bad++;
  console.log(`${low ? "FAIL" : "ok  "} ${k.padEnd(9)} ${s.ok}/${s.n} (${Math.round(rate * 100)}%)${s.miss.length ? `  missed: ${s.miss.slice(0, process.env.SHOW ? 99 : 3).join("; ")}` : ""}`);
}
process.exit(bad ? 1 : 0);

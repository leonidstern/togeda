// Kits that sort their hits (Leo 2026-11-30, "recs" 1 and 2 on the Demucs page; web/src/arrange/drumSort.ts) and
// pads that crossfade at their cuts (the slice check of 2026-11-30; sampler.ts padSlice), on drums made here:
// each hit named by where its energy sits and on its General MIDI key, alike hits one pad at their own
// velocities, a pad a hit with alike 1, and pads played back to back giving the audio back whole. No Mac needed
// (the sound through AUSampler: `togeda kit`'s check on a Mac).
//
//   node web/scripts/drum-sort-test.mjs
import { rmSync } from "node:fs";
import { createRequire } from "node:module";

const req = createRequire(new URL("../package.json", import.meta.url));
const { build } = createRequire(req.resolve("vite"))("esbuild");
const out = new URL("./.drum-sort-test.mjs", import.meta.url);
await build({
  stdin: { contents: `export * from "./src/arrange/drumSort.ts"; export { padSlice, PAD_FADE } from "./src/arrange/sampler.ts";`, resolveDir: new URL("..", import.meta.url).pathname, loader: "ts" },
  bundle: true, format: "esm", platform: "node", outfile: out.pathname, logLevel: "error",
});
const D = await import(out.href);
rmSync(out);

let failed = 0;
const ok = (c, what) => { console.log(`${c ? "ok  " : "FAIL"} ${what}`); if (!c) failed++; };
const SR = 48000;
let seed = 7;
const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32) * 2 - 1;

/** Drums as plain DSP: a kick's falling sine, a snare's crack of noise (to about 5 kHz) over a tone, hats' noise up high. */
const drum = {
  kick: (n, a) => { let ph = 0; return Float32Array.from({ length: n }, (_, i) => { const t = i / SR; ph += (2 * Math.PI * (50 + 90 * Math.exp(-t / 0.03))) / SR; return a * Math.sin(ph) * Math.exp(-t / 0.15); }); },
  snare: (n, a) => { let lp = 0; return Float32Array.from({ length: n }, (_, i) => { const t = i / SR; lp += 0.45 * (rnd() - lp); return a * (0.7 * lp * Math.exp(-t / 0.07) + 0.4 * Math.sin(2 * Math.PI * 190 * t) * Math.exp(-t / 0.04)); }); },
  hat: (n, a, tau = 0.02) => { let p1 = 0, p2 = 0; return Float32Array.from({ length: n }, (_, i) => { const x = rnd(), d1 = x - p1, d2 = d1 - p2; p1 = x; p2 = d1; return a * 0.5 * d2 * Math.exp(-i / SR / tau); }); },
};
// A bar of 8ths at 120 BPM: K H S H K(soft) H S OH, each hit its own (different noise), a few dB apart.
const step = SR / 4, pattern = [["kick", 0.9], ["hat", 0.5], ["snare", 0.8], ["hat", 0.35], ["kick", 0.45], ["hat", 0.5], ["snare", 0.8], ["openhat", 0.5]];
const len = step * pattern.length, mono = new Float32Array(len);
pattern.forEach(([k, a], j) => {
  const x = k === "openhat" ? drum.hat(step, a, 0.1) : drum[k](step, a);
  for (let i = 0; i < x.length; i++) mono[j * step + i] += x[i];
});
const clip = { span: { o: 0, n: len } };
const pieces = pattern.map((_, j) => ({ clip, a: Math.max(0, j * step - 96), b: j + 1 < pattern.length ? (j + 1) * step - 96 : len }));
const audio = pieces.map((p) => D.padSlice([mono], p));
const sounds = audio.map((chs) => D.hitSound(chs, SR));

const labels = sounds.map((s) => s.label).join(" ");
ok(labels === "kick hat snare hat kick hat snare openhat", `each hit named by its sound (${labels})`);
const k = D.sortKit(sounds, { group: true, maxKey: 120 });
const pads = k.pads.map((p) => `${p.key} ${p.name}`).join(", ");
ok(pads === "36 Kick, 38 Snare, 42 Hat, 46 Open Hat", `alike hits are one pad, on General MIDI's keys (${pads})`);
ok(k.of.every((x, i) => k.pads[x.pad].label === sounds[i].label), "each hit plays a pad of its own name");
const vk = k.of[4].v, vh = k.of[3].v;
ok(k.of[0].v === 127 && Math.abs(vk - 127 * Math.pow(10, (sounds[4].db - sounds[0].db) / 40)) < 1 && vk < 100 && vk > 80, `the soft kick is the loud kick's pad at a lower velocity (127 and ${vk}: 6 dB down)`);
ok(Math.max(k.of[1].v, k.of[5].v) === 127 && vh < Math.min(k.of[1].v, k.of[5].v) - 10, `the soft hat too (${vh}, the others ${k.of[1].v} and ${k.of[5].v})`);
const each = D.sortKit(sounds, { group: false, maxKey: 120 });
ok(each.pads.length === 8 && each.pads.map((p) => p.name).slice(0, 4).join() === "Kick,Kick 2,Snare,Snare 2" && each.of.every((x) => x.v === 127), `without grouping a pad a hit, named in turn (${each.pads.map((p) => `${p.key} ${p.name}`).join(", ")})`);

// The two views: a hat 6 dB down is as alike as itself; a kick and a snare aren't.
ok(D.alikeness(sounds[1], sounds[5]) > D.ALIKE_HITS && D.alikeness(sounds[0], sounds[2]) < 0.6, `alikeness: hats ${D.alikeness(sounds[1], sounds[5]).toFixed(2)}, kick and snare ${D.alikeness(sounds[0], sounds[2]).toFixed(2)}`);
// A bell-like blip high up is a perc, not a hat (no noise).
const blip = D.hitSound([Float32Array.from({ length: 9600 }, (_, i) => 0.8 * Math.sin(2 * Math.PI * 7000 * i / SR) * Math.exp(-i / 2000))], SR);
ok(blip.label === "perc", `a high tone is a perc (${blip.label}, noise ${blip.noise})`);
const cym = D.hitSound([drum.hat(SR, 0.6, 0.5)], SR);
ok(cym.label === "cymbal", `a long noise up high is a cymbal (${cym.label}, ${cym.decayMs} ms)`);

// Pads back to back give the audio back: each fades in over PAD_FADE from its cut and the one before fades out over it.
const sum = new Float32Array(len);
pieces.forEach((p, j) => { const x = audio[j][0]; for (let i = 0; i < x.length && p.a + i < len; i++) sum[p.a + i] += x[i]; });
let worst = 0;
for (let i = 0; i < len - D.PAD_FADE; i++) worst = Math.max(worst, Math.abs(sum[i] - mono[i])); // the clip's own end fades out
ok(worst < 1e-6, `pads back to back are the audio again, no dip at the cuts (largest difference ${worst.toExponential(1)})`);
ok(audio[0][0].length === pieces[0].b - pieces[0].a + D.PAD_FADE && audio[7][0].length === pieces[7].b - pieces[7].a, "a pad runs PAD_FADE past its cut, the last one ends at its clip's end");
ok(audio[0][0][0] === mono[0], "a pad on the file's start keeps its first sample (no fade-in over a hit right there)");

// Too many sounds for the keys: a clear error, not a kit that plays wrong.
let threw = "";
try { D.sortKit(Array.from({ length: 90 }, (_, i) => ({ ...sounds[0], shape: sounds[0].shape.map((v, j) => (j === i % 48 ? v - 50 : v)), db: -i })), { group: false, maxKey: 120 }); } catch (e) { threw = e.message; }
ok(/more than a kit's keys/.test(threw), `90 different sounds are refused (${threw.slice(0, 60)}…)`);

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

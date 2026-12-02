// The ear half of fake-render.sh: `togeda-render ear <wav> --bars <frames,...>` and, with FAKE_EAR=1, `music <wav>` with an
// `ear` in it, both made up from the file's name or bytes (the same input gives the same numbers). Bars have the real
// shape: 16 loudness and brightness values, three rows of 16 steps, three onset rates, three band levels, noise, level,
// width. A file name with "short" is 6 bars, with "quiet" is silent in its first bars (level -80).
import { readFileSync } from "node:fs";
import { basename } from "node:path";

const [kind, file, ...rest] = process.argv.slice(2);
const bi = rest.indexOf("--bars");
const text = kind === "ear" ? readFileSync(file).length + ":" + (bi >= 0 ? rest[bi + 1] : "") : basename(file);
let seed = 7;
for (const c of text) seed = (seed * 31 + c.charCodeAt(0)) % 2147483647;
const rnd = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648; };
const f4 = (x) => Math.round(x * 10000) / 10000;
const f1 = (x) => Math.round(x * 10) / 10;

const n = kind === "ear" ? Math.max(0, (bi >= 0 ? rest[bi + 1].split(",").length : 1) - 1) : /short/.test(file) ? 6 : /long/.test(file) ? 100 : 24 + Math.floor(rnd() * 12);
const quiet = /quiet/.test(file) || kind === "ear" && false;

function bar(i) {
  const section = Math.floor(i / 8), busy = 0.3 + 0.2 * (section % 3) + rnd() * 0.1;
  const silent = quiet && i < 2;
  const level = silent ? -80 : f1(-24 + 6 * (section % 3) + rnd() * 2);
  const db = Array.from({ length: 16 }, (_, k) => f1(level + (k % 4 === 0 ? 3 : -2) + rnd() * 2));
  const bright = Array.from({ length: 16 }, () => f4(0.02 + 0.1 * (section % 3) + rnd() * 0.05));
  const row = (p) => Array.from({ length: 16 }, (_, k) => (rnd() < p * (k % 4 === 0 ? 1.6 : 0.6) ? "x" : ".")).join("");
  const steps = silent ? ["................", "................", "................"] : [row(busy), row(busy * 0.8), row(busy * 1.2)];
  return { db, bright, hit: Array.from({ length: 16 }, () => f4(rnd())), steps, on: [f4(busy * 4), f4(busy * 6), f4(busy * 9)], band: [f1(level - 3), f1(level - 6), f1(level - 12)],
    flat: f4(0.05 + rnd() * 0.1), level, width: f4(0.2 + 0.15 * (section % 3) + rnd() * 0.05),
    pan: Math.round(rnd() * 30 - 15 + (section === 1 ? 20 : 0)), cen: Math.round(900 + 700 * (section % 3) + rnd() * 400 + i * 12), dip: f1(2 + 6 * rnd() + (i % 7 === 3 ? 14 : 0)) };
}
const bars = Array.from({ length: n }, (_, i) => bar(i));
const novelty = bars.map((_, i) => f4(i % 8 === 0 && i ? 1.5 + rnd() : 0.1 + rnd() * 0.3));
const ear = {
  bars, novelty, novelty2: novelty.map((x) => f4(x * 0.8)), novelty8: novelty.map((x) => f4(x * 1.1)), prev: novelty.map((x) => f4(x / 2)),
  still: n >= 18 ? [{ fromBar: 3, toBar: 18, most: 0.97 }] : [], copies: n >= 16 ? [{ fromBar: 9, toBar: 16, sameAsBar: 1, lag: 8 }] : [],
  feel: [{ ms: f1(rnd() * 6 - 3), jitter: f1(rnd() * 4), hits: 40 }, { ms: f1(rnd() * 6 - 3), jitter: f1(rnd() * 4), hits: 60 }, { ms: f1(rnd() * 6 - 3), hits: 90 }],
};
// The vibe read's numbers (vibe.ts): what the real tool measures, made up the same way for the same input; a name with
// "wet" is a long, wet room, with "dark" a low tone, "hard" a harsh one, "drone" a held bass note.
const wet = /wet/.test(text), dark = /dark/.test(text), hard = /hard/.test(text);
const tri = (a, b, c) => [a, b, c];
const dipv = [f1(10 + rnd() * 6), f1(wet ? 2 + rnd() * 2 : 8 + rnd() * 6), f1(12 + rnd() * 8)];
Object.assign(ear, {
  space: { dip: dipv, decay: [Math.round(80 + rnd() * 100), wet ? Math.round(900 + rnd() * 600) : Math.round(120 + rnd() * 300), Math.round(60 + rnd() * 200)], sustain: [Math.round(200 + rnd() * 100), Math.round(150 + rnd() * 400), Math.round(50 + rnd() * 100)],
    attack: [Math.round(rnd() * 8), wet ? Math.round(40 + rnd() * 60) : Math.round(2 + rnd() * 20), Math.round(rnd() * 6)], predelay: [0, Math.round(rnd() * 30), Math.round(rnd() * 10)], early: [f1(-12 - rnd() * 4), f1(-10 - rnd() * 6), f1(-14 - rnd() * 4)],
    width: [Math.round(5 + rnd() * 20), Math.round(30 + rnd() * 40), Math.round(50 + rnd() * 40)], wet: Math.round((wet ? 0.7 + rnd() * 0.25 : 0.3 + rnd() * 0.3) * 100) / 100,
    sure: { dip: tri(0.8, 0.9, 0.7), decay: tri(0.6, 0.8, 0.5), attack: tri(0.7, 0.75, 0.4) } },
  character: { flatness: f4(0.01 + rnd() * 0.1), centroid: dark ? Math.round(500 + rnd() * 300) : hard ? Math.round(3000 + rnd() * 800) : Math.round(1200 + rnd() * 1500), harsh: f4(hard ? 0.14 + rnd() * 0.05 : 0.04 + rnd() * 0.06), density: f4(0.2 + rnd() * 0.7), voicing: Math.round(200 + rnd() * 500), sure: 0.9 },
  texture: { floorDb: f1(-40 - rnd() * 20), hiss: f1(-60 + rnd() * 30), grit: f4(rnd() * 0.3), sure: 0.8 },
  pulse: [[120, 0.4], [60, 0.3], [240, 0.2]],
  pulseCurve: Array.from({ length: 161 }, (_, k) => f4(Math.max(0, 0.5 * Math.exp(-((40 + k - 120) ** 2) / 50) + 0.3 * Math.exp(-((40 + k - 60) ** 2) / 40) + 0.15 * Math.exp(-((40 + k - 90) ** 2) / 30) + rnd() * 0.03))),
  third: { hz: [25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500, 16000],
    db: Array.from({ length: 29 }, (_, k) => f1(-14 - 0.35 * k * (dark ? 1.6 : 1) + (k >= 19 && k < 23 ? (hard ? 7 : 1) : 0) - (k < 3 ? 12 : 0) + rnd() * 1.5)) },
  mod: /wob/.test(text) ? { hz: 3.1, strength: 0.9, depthDb: 8.2 } : { hz: f1(1 + rnd() * 8), strength: f4(0.3 + rnd() * 0.3), depthDb: f1(2 + rnd() * 3) },
});
if (kind === "ear") { console.log(JSON.stringify(ear)); process.exit(0); }
const CD = ["Am", "D", "Am", "G", "Am", "D", "Am", "Am"];
const CH = ["Am", "F", "C", "G", "Am", "F", "G", "C"];
const music = {
  seconds: n * 2, bpm: 120, bars: n, barsAreBeats: false, firstBarAt: 0.2, chords: bars.map((_, i) => (/dorian/.test(file) ? CD : CH)[Math.floor(i / 2) % 8]),
  sections: [{ label: "A", fromBar: 1, toBar: 8, start: 0.2, end: 16, levelDb: -20 }, { label: "B", fromBar: 9, toBar: n, start: 16, end: n * 2, levelDb: -14 }],
  key: [{ fromBar: 1, key: "Am" }], swingPercent: 12, ear, beatConfidence: f1(3 + rnd() * 6), tempo: [{ fromBar: 1, bpm: 120 }, { fromBar: 9, bpm: 121.5 }],
  bass: Array.from({ length: 24 }, (_, k) => ({ pitch: /drone/.test(file) || k % 5 ? 33 : 38, at: k * 4, length: 3 + (k % 2) })),
  top: [{ pitch: 69, at: 0, length: 1 }, { pitch: 72, at: 1, length: 1 }, { pitch: 71, at: 2, length: 2 }, { pitch: 67, at: 4, length: 1 }, { pitch: 69, at: 8, length: 1 }],
  feel: { kick: { ms: 4, spread: 0.2, hits: 40 }, snare: { ms: -2, spread: 0.3, hits: 30 }, hats: { ms: 1, spread: 0.4, hits: 120 } },
};
console.log(JSON.stringify(music));

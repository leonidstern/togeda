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

const n = kind === "ear" ? Math.max(0, (bi >= 0 ? rest[bi + 1].split(",").length : 1) - 1) : /short/.test(file) ? 6 : 24 + Math.floor(rnd() * 12);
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
    flat: f4(0.05 + rnd() * 0.1), level, width: f4(0.2 + 0.15 * (section % 3) + rnd() * 0.05) };
}
const bars = Array.from({ length: n }, (_, i) => bar(i));
const novelty = bars.map((_, i) => f4(i % 8 === 0 && i ? 1.5 + rnd() : 0.1 + rnd() * 0.3));
const ear = {
  bars, novelty, novelty2: novelty.map((x) => f4(x * 0.8)), novelty8: novelty.map((x) => f4(x * 1.1)), prev: novelty.map((x) => f4(x / 2)),
  still: n >= 18 ? [{ fromBar: 3, toBar: 18, most: 0.97 }] : [], copies: n >= 16 ? [{ fromBar: 9, toBar: 16, sameAsBar: 1, lag: 8 }] : [],
  feel: [{ ms: f1(rnd() * 6 - 3), jitter: f1(rnd() * 4), hits: 40 }, { ms: f1(rnd() * 6 - 3), jitter: f1(rnd() * 4), hits: 60 }, { ms: f1(rnd() * 6 - 3), hits: 90 }],
};
if (kind === "ear") { console.log(JSON.stringify(ear)); process.exit(0); }
const CH = ["Am", "F", "C", "G", "Am", "F", "G", "C"];
const music = {
  seconds: n * 2, bpm: 120, bars: n, barsAreBeats: false, firstBarAt: 0.2, chords: bars.map((_, i) => CH[Math.floor(i / 2) % 8]),
  sections: [{ label: "A", fromBar: 1, toBar: 8, start: 0.2, end: 16, levelDb: -20 }, { label: "B", fromBar: 9, toBar: n, start: 16, end: n * 2, levelDb: -14 }],
  key: [{ fromBar: 1, key: "Am" }], swingPercent: 12, ear,
  top: [{ pitch: 69, at: 0, length: 1 }, { pitch: 72, at: 1, length: 1 }, { pitch: 71, at: 2, length: 2 }, { pitch: 67, at: 4, length: 1 }, { pitch: 69, at: 8, length: 1 }],
  feel: { kick: { ms: 4, spread: 0.2, hits: 40 }, snare: { ms: -2, spread: 0.3, hits: 30 }, hats: { ms: 1, spread: 0.4, hits: 120 } },
};
console.log(JSON.stringify(music));

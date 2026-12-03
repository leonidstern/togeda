#!/usr/bin/env node
// The hit finder's and the kit sorter's bench (Leo 2026-11-30, "recs" 5 on the Demucs page; local-tests, silent).
// Demucs learned from songs whose stems were known; here the truth is known too. Made-up drum takes (a plain beat,
// ghost notes, a chord over the drums, soft hats on a ring, a hats loop, a kit with toms and a cymbal) are read by
// togeda-render's onsets (findHits: what Separate at Transients, Quantize Audio and `togeda kit` cut at) and each
// hit by drumSort (Kick, Snare, Hat…); each case must find its hits (F1 within 12 ms) and name them.
//
// Your own multitracks are the real truth: each drum track on its own. List projects in a JSON file kept off the
// repo ([{"project": "~/Music/Togeda/Song", "from": 9, "to": 17}], bars optional); the bench bounces each one's mix
// and its tracks dry (never played), reads the hits of every track whose name says a drum (kick, snare, hat, tom,
// cymbal, ride, crash, clap, perc) on its own, and scores the mix's hits and names against them. Reported, never
// failed. Real takes stay on your computer.
//
//   node web/scripts/hits-bench.mjs [--takes ~/.togeda/hits-takes.json] [--only <name>]
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url)), ROOT = join(HERE, "..", "..");
const TOGEDA = join(HERE, "headless", "togeda.mjs");
const SR = 48000;
const args = process.argv.slice(2), flag = (k) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
const render = process.env.TOGEDA_RENDER ?? ["build-bridge", "build"].map((d) => join(ROOT, d, "togeda-render")).find((p) => existsSync(p));
if (!render) { console.log("skip: togeda-render isn't built (cmake --build build-bridge --target togeda-render)"); process.exit(0); }
const dir = mkdtempSync(join(tmpdir(), "togeda-hits-bench-"));

const req = createRequire(new URL("../package.json", import.meta.url));
const { build } = createRequire(req.resolve("vite"))("esbuild");
const bundle = join(dir, "drumSort.mjs");
await build({ entryPoints: [join(HERE, "..", "src", "arrange", "drumSort.ts")], bundle: true, format: "esm", platform: "node", outfile: bundle, logLevel: "error" });
const D = await import(bundle);

function wav(path, x) {
  const n = x.length, b = Buffer.alloc(44 + n * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(3, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(SR, 24); b.writeUInt32LE(SR * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(32, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  for (let i = 0; i < n; i++) b.writeFloatLE(x[i], 44 + i * 4);
  writeFileSync(path, b);
}
/** A WAV's mono mix (16, 24-bit or float). */
function read(path) {
  const b = readFileSync(path);
  let o = 12, fmt = 1, bits = 16, ch = 2;
  while (o < b.length && b.toString("ascii", o, o + 4) !== "data") {
    if (b.toString("ascii", o, o + 4) === "fmt ") { fmt = b.readUInt16LE(o + 8); if (fmt === 0xfffe) fmt = b.readUInt16LE(o + 32); ch = b.readUInt16LE(o + 10); bits = b.readUInt16LE(o + 22); }
    o += 8 + b.readUInt32LE(o + 4);
  }
  const by = bits / 8, n = Math.floor((b.length - o - 8) / (by * ch)), x = new Float32Array(n);
  for (let i = 0; i < n; i++) for (let c = 0; c < ch; c++) {
    const at = o + 8 + (i * ch + c) * by;
    x[i] += (fmt === 3 ? b.readFloatLE(at) : bits === 24 ? b.readIntLE(at, 3) / 8388608 : b.readInt16LE(at) / 32768) / ch;
  }
  return x;
}
const onsets = (path) => JSON.parse(execFileSync(render, ["onsets", path], { encoding: "utf8", maxBuffer: 64 << 20 })).onsets;

/** Hits found against the truth, within 12 ms: F1, found, extra, mean error. */
function score(truth, found) {
  const used = new Set();
  let tp = 0, err = 0;
  for (const t of truth) {
    let best = -1, bd = Infinity;
    found.forEach((f, j) => { const d = Math.abs(f - t); if (!used.has(j) && d < bd) { bd = d; best = j; } });
    if (best >= 0 && bd <= SR * 0.012) { used.add(best); tp++; err += bd; }
  }
  return { f1: (2 * tp) / (2 * tp + (found.length - tp) + (truth.length - tp) || 1), tp, n: truth.length, extra: found.length - tp, ms: tp ? (err / tp / SR) * 1000 : 0 };
}
/** Each hit's name as drumSort hears it, from just before it to the next hit (as `kit` slices). */
function names(x, at) {
  return at.map((f, i) => { const a = Math.max(0, f - 96), b = Math.min(x.length, (at[i + 1] ?? x.length) - 96); return D.hitSound([x.slice(a, Math.max(a + 480, b))], SR, D.beforeOf([x], a)).label; });
}
const same = (a, b) => a === b || (a.endsWith("hat") && b.endsWith("hat"));

// ---------- Made-up drums ----------
let seed = 11;
const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32) * 2 - 1;
const add = (x, at, f, len) => { for (let i = 0; i < len && at + i < x.length; i++) x[at + i] += f(i); };
const DRUM = {
  kick: (x, at, a) => { let ph = 0; add(x, at, (i) => { const t = i / SR; ph += (2 * Math.PI * (50 + 90 * Math.exp(-t / 0.03))) / SR; return a * Math.sin(ph) * Math.exp(-t / 0.15); }, SR * 0.4); },
  snare: (x, at, a) => { let lp = 0; add(x, at, (i) => { const t = i / SR; lp += 0.45 * (rnd() - lp); return a * (0.7 * lp * Math.exp(-t / 0.07) + 0.4 * Math.sin(2 * Math.PI * 190 * t) * Math.exp(-t / 0.04)); }, SR * 0.3); },
  hat: (x, at, a, tau = 0.03) => { let p1 = 0, p2 = 0; add(x, at, (i) => { const r = rnd(), d1 = r - p1, d2 = d1 - p2; p1 = r; p2 = d1; return a * 0.5 * d2 * Math.exp(-i / SR / tau); }, SR * Math.min(1.5, tau * 8)); },
  openhat: (x, at, a) => DRUM.hat(x, at, a, 0.1),
  cymbal: (x, at, a) => DRUM.hat(x, at, a, 0.5),
  tom: (x, at, a) => { let ph = 0; add(x, at, (i) => { const t = i / SR; ph += (2 * Math.PI * (110 + 40 * Math.exp(-t / 0.05))) / SR; return a * (Math.sin(ph) * Math.exp(-t / 0.2) + 0.1 * rnd() * Math.exp(-t / 0.01)); }, SR * 0.5); },
};
const chord = (x, a) => { for (let i = 0; i < x.length; i++) { const t = i / SR; x[i] += (a / 4) * (Math.sin(2 * Math.PI * 220 * t) + Math.sin(2 * Math.PI * 277.18 * t + 1) + Math.sin(2 * Math.PI * 329.63 * t + 2) + 1.5 * Math.sin(2 * Math.PI * 55 * t)) * (0.8 + 0.2 * Math.sin(Math.PI * t)); } };

/** A take of `bars` bars at 120 BPM: `hits(bar)` gives [eighth, drum, level] for each bar. */
function take(bars, hits, pad = 0) {
  const x = new Float32Array(SR * 2 * bars + SR / 2), truth = [];
  if (pad) chord(x, pad);
  for (let b = 0; b < bars; b++) for (const [e, d, a] of hits(b)) { const at = Math.round(SR / 10 + b * 2 * SR + e * SR / 4); DRUM[d](x, at, a); truth.push({ at, d }); }
  truth.sort((p, q) => p.at - q.at);
  return { x, truth };
}
const beat = (ghosts) => () => [[0, "kick", 0.9], [1, "hat", 0.4], [2, "snare", 0.8], [3, "hat", 0.3], [4, "kick", 0.9], [5, "hat", 0.4], [6, "snare", 0.8], [7, "openhat", 0.35],
  ...(ghosts ? [[3.5, "snare", 0.12], [5.5, "snare", 0.1]] : [])];
const CASES = [
  // [name, take, least F1, least share of hits named right]
  ["beat", take(4, beat(false)), 0.97, 0.9],
  ["ghost notes", take(4, beat(true)), 0.9, 0.8],
  ["chord over the drums", take(4, beat(false), 0.3), 0.9, 0.75],
  ["chord as loud as the drums", take(4, beat(false), 0.9), 0.85, 0.75],
  ["soft hats on a ring", take(4, () => [0, 1, 2, 3, 4, 5, 6, 7].map((e) => [e, "hat", e % 2 ? 0.08 : 0.5])), 0.8, 0.9],
  ["toms and a cymbal", take(2, (b) => [[0, "kick", 0.9], [2, "tom", 0.7], [3, "tom", 0.7], [4, "snare", 0.8], [6, "cymbal", 0.5]]), 0.85, 0.9],
];

const only = flag("--only");
let failed = 0;
console.log("case                         F1     hits     extra  timing   named right");
for (const [name, t, least, named] of CASES) {
  if (only && name !== only) continue;
  const path = join(dir, `${name.replace(/\W+/g, "-")}.wav`);
  wav(path, t.x);
  const s = score(t.truth.map((h) => h.at), onsets(path));
  const nm = names(t.x, t.truth.map((h) => h.at)), right = nm.filter((l, i) => same(l, t.truth[i].d)).length / nm.length;
  const bad = s.f1 < least || right < named;
  if (bad) failed++;
  console.log(`${bad ? "FAIL" : "ok  "} ${name.padEnd(24)} ${s.f1.toFixed(3)}  ${`${s.tp}/${s.n}`.padEnd(8)} ${String(s.extra).padEnd(6)} ${s.ms.toFixed(1).padStart(4)} ms  ${(right * 100).toFixed(0)}%${right < 1 ? `  (${nm.map((l, i) => (same(l, t.truth[i].d) ? null : `${t.truth[i].d} as ${l}`)).filter(Boolean).slice(0, 3).join(", ")})` : ""}`);
}

// ---------- Your own multitracks ----------
const takesFile = flag("--takes") ?? join(homedir(), ".togeda", "hits-takes.json");
const WORDS = [[/kick|\bbd\b|bass ?drum/i, "kick"], [/snare|\bsd\b|clap|rim/i, "snare"], [/open ?h/i, "openhat"], [/hat|\bhh\b|shaker/i, "hat"], [/tom/i, "tom"], [/cym|ride|crash|splash|china/i, "cymbal"], [/perc|conga|bongo|cowbell|tamb/i, "perc"]];
if (existsSync(takesFile) && !only) {
  const home = (p) => p.replace(/^~(?=\/|$)/, homedir());
  const takes = JSON.parse(readFileSync(takesFile, "utf8"));
  console.log(`\nyour multitracks (${takesFile}): reported, never failed`);
  for (const tk of takes) {
    const P = home(tk.project), out = join(dir, "real"), range = [...(tk.from ? ["--from", String(tk.from)] : []), ...(tk.to ? ["--to", String(tk.to)] : [])];
    rmSync(out, { recursive: true, force: true });
    const cli = (...a) => execFileSync(process.execPath, [TOGEDA, ...a], { encoding: "utf8", env: { ...process.env, TOGEDA_AUTOSERVE: "0", TOGEDA_NO_WINDOW: "1" }, maxBuffer: 64 << 20, timeout: 10 * 60_000 });
    try {
      cli("bounce", P, join(out, "mix.wav"), "--dry", "--tail", "0", ...range);
      cli("bounce", P, join(out, "stems"), "--stems", "--dry", "--tail", "0", ...range);
    } catch (e) { console.log(`  ${tk.project}: couldn't bounce (${String(e.message).split("\n")[0]})`); continue; }
    const stems = readdirSync(join(out, "stems")).map((f) => ({ f, d: WORDS.find(([re]) => re.test(f))?.[1] })).filter((s) => s.d);
    if (!stems.length) { console.log(`  ${tk.project}: no track named like a drum`); continue; }
    const truth = [];
    for (const s of stems) {
      const x = read(join(out, "stems", s.f));
      for (const at of onsets(join(out, "stems", s.f))) truth.push({ at, d: s.d, alone: true, x });
    }
    truth.sort((p, q) => p.at - q.at);
    // Hits of two drums together count once; only a drum alone is named.
    const merged = [];
    for (const h of truth) { const last = merged[merged.length - 1]; if (last && h.at - last.at < SR * 0.03) last.alone = false; else merged.push(h); }
    const mix = read(join(out, "mix.wav")), s = score(merged.map((h) => h.at), onsets(join(out, "mix.wav")));
    const alone = merged.filter((h) => h.alone), nm = names(mix, merged.map((h) => h.at)).filter((_, i) => merged[i].alone);
    const right = alone.length ? nm.filter((l, i) => same(l, alone[i].d)).length / alone.length : NaN;
    const wrong = new Map();
    alone.forEach((h, i) => { if (!same(nm[i], h.d)) wrong.set(`${h.d} as ${nm[i]}`, (wrong.get(`${h.d} as ${nm[i]}`) ?? 0) + 1); });
    console.log(`  ${tk.project}${range.length ? ` bars ${tk.from ?? 1}-${tk.to ?? "end"}` : ""}: F1 ${s.f1.toFixed(3)}, ${s.tp}/${s.n} hits, ${s.extra} extra, ${s.ms.toFixed(1)} ms; named right ${Number.isNaN(right) ? "-" : `${(right * 100).toFixed(0)}%`} of ${alone.length} hits alone${wrong.size ? ` (${[...wrong].sort((a, b) => b[1] - a[1]).slice(0, 4).map(([k, n]) => `${k} ×${n}`).join(", ")})` : ""}; drums: ${stems.map((x) => `${x.f.replace(/\.wav$/, "").split(" - ").pop()}=${x.d}`).join(", ")}`);
  }
}
rmSync(dir, { recursive: true, force: true });
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Groove bench (Leo 2026-11-28, "do 6": snares in togeda music): synthetic songs with a known drum
// pattern (four on the floor, backbeat, hip-hop, drum and bass; four snare sounds: bright, crisp, dark,
// clap; two kicks; 8th swing on some), bass and chords over them. Scores togeda-render music's kick,
// snare and hats rows per 16th (F1) and the swing it hears; fails under the floors below.
//   node web/scripts/groove-bench.mjs      (SHOW=<case> prints one case's rows)
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..", "..");
const BIN = process.env.TOGEDA_RENDER ?? ["build-bridge", "build", "build/Release"].map((d) => join(ROOT, d, process.platform === "win32" ? "togeda-render.exe" : "togeda-render")).find((p) => existsSync(p));
if (!BIN) { console.log("skip: no togeda-render (cmake --build build-bridge --target togeda-render)"); process.exit(0); }
const DIR = mkdtempSync(join(tmpdir(), "groove-bench-"));
// 2026-11-28: kick 0.81, snare 0.83, hats 0.79 (first: 0.48, 0.38, 0.78); BUSY=1 0.78, 0.78, 0.86; BUSY=edm 0.63, 0.61, 0.80.
// 2026-11-29 (tempo per stretch, the kicks vote between slips): 0.88, 0.96, 0.78; BUSY=1 0.83, 0.86, 0.87; BUSY=edm 0.78, 0.74, 0.86.
// 2026-11-30 (the snares vote, round 2): 0.87, 0.94, 0.76 (drum and bass now read at 174); BUSY=1 0.83, 0.86, 0.87; BUSY=edm 0.78, 0.74, 0.86.
const FLOOR = process.env.BUSY ? { K: 0, S: 0, H: 0 } : { K: 0.84, S: 0.9, H: 0.74 };
const R = 48000;
let seed = 7; const rnd = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 2 ** 32) * 2 - 1;
function kick(o, at, kind) { const n = R * 0.4; for (let i = 0; i < n; i++) { const t = i / R, f = kind ? 45 + 120 * Math.exp(-t * 40) : 50 + 90 * Math.exp(-t * 25); o[at + i] += Math.sin(2 * Math.PI * f * t * (1 + 0)) * Math.exp(-t * (kind ? 9 : 6)) * 0.9 + (i < 200 ? rnd() * 0.3 * (1 - i / 200) : 0); } }
// bandpass-ish noise: one-pole highpass then lowpass
function snare(o, at, kind) {
  const n = R * 0.3; let lp = 0, hp = 0, prev = 0;
  const [body, bodyAmp, noiseAmp, decay, lpC] = [[190, 0.5, 0.5, 18, 0.5], [230, 0.25, 0.7, 25, 0.7], [160, 0.7, 0.3, 14, 0.35], [0, 0, 0.8, 30, 0.6]][kind];
  for (let i = 0; i < n; i++) {
    const t = i / R, x = rnd(); hp = 0.97 * (hp + x - prev); prev = x; lp += lpC * (hp - lp);
    const clap = kind === 3 ? (t < 0.03 ? (Math.floor(t / 0.01) % 2 ? 0.4 : 1) : 1) : 1;
    o[at + i] += (body ? Math.sin(2 * Math.PI * body * t) * bodyAmp * Math.exp(-t * 30) : 0) + lp * noiseAmp * Math.exp(-t * decay) * clap;
  }
}
function hat(o, at, open) { const n = R * (open ? 0.25 : 0.06); let prev = 0, hp = 0; for (let i = 0; i < n; i++) { const t = i / R, x = rnd(); hp = 0.6 * (hp + x - prev); prev = x; o[at + i] += hp * 0.25 * Math.exp(-t * (open ? 12 : 70)); } }
function tones(o, bpm, bars, root) {
  const bar = (60 / bpm) * 4 * R, chords = [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]];
  for (let b = 0; b < bars; b++) { const c = chords[b % 4], s = Math.round(b * bar);
    for (let i = 0; i < bar; i++) { const t = i / R; let v = 0; for (const k of c) v += Math.sin(2 * Math.PI * root * 2 * 2 ** (k / 12) * t) * 0.05;
      const bt = (i % (bar / 4)) / R; v += Math.sin(2 * Math.PI * root / 2 * 2 ** (c[0] / 12) * t) * 0.25 * Math.exp(-bt * 3); o[s + i] += v; } }
}

// BUSY=1 (Leo 2026-11-28, "test on busy tracks"): a dense mix on top: a saw pad, a 16th arpeggio in the
// lead's register, a shaker on every 16th, a tom fill every 4th bar, a reverb (a few feedback delays) and
// a loud master (driven into a soft clip), as a finished track has.
const BUSY = !!process.env.BUSY;
// BUSY=edm (Leo 2026-11-28, "make them busy electronic ones"): an electronic track over it instead: a
// supersaw pad ducked by the kick on every beat (sidechain), a rolling 16th bass (off-beat octaves), a
// clap on 2 and 4, open hats on the off-beats, a noise riser into every 4th bar, and a hard limiter.
const EDM = process.env.BUSY === "edm";
function edmLayers(o, bpm, bars, root, salt = 0) {
  const beat = (60 / bpm) * R, bar = 4 * beat, prog = [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]];
  let x = 77 + salt; const nz = () => ((x = (x * 1103515245 + 12345) >>> 0) / 2 ** 32) * 2 - 1;
  const detune = [-0.011, -0.006, 0, 0.005, 0.012];
  for (let b = 0; b < bars; b++) {
    const ch = prog[b % 4], s0 = Math.round(b * bar);
    for (let i = 0; i < bar; i++) {
      const t = i / R, inBeat = (i % beat) / beat;
      const duck = Math.min(1, 0.15 + inBeat * 2.2);  // sidechain: down at each beat, back by ~40% of it
      let v = 0;
      for (const k of ch) for (const d of detune) { const f = root * 2 * 2 ** (k / 12) * (1 + d); v += ((t * f + d * 13) % 1) * 2 - 1; }
      o[s0 + i] += v * 0.006 * duck;
      // rolling bass: 16ths, root and its octave off the beat
      const s16 = Math.floor(i / (beat / 4)), tt = (i % (beat / 4)) / R, f = root / 2 * 2 ** (ch[0] / 12) * (s16 % 2 ? 2 : 1);
      o[s0 + i] += (((tt * f) % 1) * 2 - 1) * 0.12 * Math.exp(-tt * 14) * duck;
    }
    for (let q = 0; q < 4; q++) {
      const at = Math.round(s0 + q * beat);
      if (q % 2) for (let k = 0; k < 3; k++) for (let i = 0; i < R * 0.12; i++) o[at + k * 300 + i] += nz() * 0.18 * Math.exp(-(i / R) * 35);  // clap
      const oh = Math.round(at + beat / 2); let prev = 0, hp = 0;
      for (let i = 0; i < R * 0.18; i++) { const n = nz(); hp = 0.55 * (hp + n - prev); prev = n; o[oh + i] += hp * 0.12 * Math.exp(-(i / R) * 14); }  // open hat
    }
    if (b % 4 === 3) for (let i = 0; i < bar; i++) o[s0 + i] += nz() * 0.05 * (i / bar) ** 2;  // riser
  }
}
function edmMaster(o) {
  let pk = 0; for (let i = 0; i < o.length; i++) pk = Math.max(pk, Math.abs(o[i]));
  for (let i = 0; i < o.length; i++) o[i] = Math.max(-1, Math.min(1, (o[i] / pk) * 4)) * 0.95;  // brickwall: hard clip at +12 dB of drive
}

function busyLayers(o, bpm, bars, root, salt = 0) {
  const beat = (60 / bpm) * R, bar = 4 * beat, prog = [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]];
  let x = 99 + salt; const nz = () => ((x = (x * 1103515245 + 12345) >>> 0) / 2 ** 32) * 2 - 1;
  for (let b = 0; b < bars; b++) {
    const ch = prog[b % 4], s0 = Math.round(b * bar);
    for (let i = 0; i < bar; i++) {  // pad: saws, slow attack
      const t = i / R; let v = 0;
      for (const k of ch) { const f = root * 2 * 2 ** (k / 12); v += ((t * f) % 1) * 2 - 1 + ((t * f * 1.006) % 1) * 2 - 1; }
      o[s0 + i] += v * 0.012 * Math.min(1, t / 0.3);
    }
    for (let s = 0; s < 16; s++) {  // arpeggio: plucks up and down the chord, two octaves up
      const at = Math.round(s0 + (s * beat) / 4), k = ch[[0, 1, 2, 1][s % 4]] + 12 * (s % 8 < 4 ? 1 : 2), f = root * 2 * 2 ** (k / 12);
      for (let i = 0; i < beat / 4; i++) { const t = i / R; o[at + i] += Math.sin(2 * Math.PI * f * t) * 0.05 * Math.exp(-t * 18); }
      for (let i = 0; i < R * 0.03; i++) o[at + i] += nz() * 0.03 * Math.exp(-(i / R) * 150);  // shaker
    }
    if (b % 4 === 3) for (const [s, f] of [[12, 160], [13, 130], [14, 110], [15, 90]]) {  // toms
      const at = Math.round(s0 + (s * beat) / 4);
      for (let i = 0; i < R * 0.25; i++) { const t = i / R; o[at + i] += Math.sin(2 * Math.PI * f * (1 + Math.exp(-t * 30) * 0.5) * t) * 0.35 * Math.exp(-t * 10); }
    }
  }
}
function busyMaster(o) {
  const taps = [[1931, 0.35], [2711, 0.3], [3547, 0.25], [4793, 0.2]];  // reverb: a few feedback delays
  const w = new Float32Array(o.length);
  for (const [d, g] of taps) { const y = new Float32Array(o.length); for (let i = 0; i < o.length; i++) y[i] = o[i] + (i >= d ? y[i - d] * g : 0); for (let i = 0; i < o.length; i++) w[i] += (y[i] - o[i]) * 0.25; }
  let pk = 0; for (let i = 0; i < o.length; i++) { o[i] += w[i]; pk = Math.max(pk, Math.abs(o[i])); }
  for (let i = 0; i < o.length; i++) o[i] = Math.tanh((o[i] / pk) * 3) / Math.tanh(3);  // loud master
}
const pats = [
  { name: "four", k: "K...K...K...K...", s: "....S.......S...", h: "H.H.H.H.H.H.H.H." },
  { name: "backbeat", k: "K......K..K.....", s: "....S.......S...", h: "H.H.H.H.H.H.H.H." },
  { name: "hiphop", k: "K.....K...K.....", s: "....S.......S..S", h: "HHHHHHHHHHHHHHHH" },
  { name: "dnb", k: "K.........K.....", s: "....S.......S...", h: "H.H.H.H.H.H.H.H." },
];
const cases = [];
let ci = 0;
for (const p of pats) for (const sn of [0, 1, 2, 3]) {
  const bpm = [96, 124, 140, 174][ci % 4] * (p.name === "dnb" ? 1 : 1), swing = ci % 3 === 0 ? 0.62 : 0.5, bars = 8, kk = ci % 2;
  if (p.name === "dnb" && bpm < 160) { ci++; continue; }
  const beat = (60 / bpm) * R, len = Math.round(bars * 4 * beat + R), o = new Float32Array(len + R);
  tones(o, bpm, bars, 110 * 2 ** ((ci % 5) / 12));
  for (let b = 0; b < bars; b++) for (let s = 0; s < 16; s++) {
    const off = s % 4 === 2 ? (swing - 0.5) * beat : 0;  // 8th swing
    const at = Math.round(b * 4 * beat + s * beat / 4 + off);
    if (p.k[s] === "K") kick(o, at, kk);
    if (p.s[s] === "S") snare(o, at, sn);
    if (p.h[s] === "H") hat(o, at, s === 14 && b % 2 === 1);
  }
  if (EDM) { edmLayers(o, bpm, bars, 110 * 2 ** ((ci % 5) / 12), ci); edmMaster(o); }
  else if (BUSY) { busyLayers(o, bpm, bars, 110 * 2 ** ((ci % 5) / 12), ci); busyMaster(o); }
  const f = join(DIR, `c${ci}.wav`), b = Buffer.alloc(44 + len * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + len * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(R, 24); b.writeUInt32LE(R * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(len * 4, 40);
  let pk = 0; for (let i = 0; i < len; i++) pk = Math.max(pk, Math.abs(o[i]));
  for (let i = 0; i < len; i++) { const v = Math.round((o[i] / pk) * 0.8 * 32767); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(f, b);
  cases.push({ f, p, sn, bpm, swing, kk });
  ci++;
}
const tot = { K: [0, 0, 0], S: [0, 0, 0], H: [0, 0, 0] }; let swingErr = [];
for (const c of cases) {
  const r = JSON.parse(execFileSync(BIN, ["music", c.f], { encoding: "utf8" }));
  
  const rows = (r.groove ?? []).slice(1, -1); // whole bars inside the song
  const line = [];
  for (const [key, want] of [["kick", c.p.k], ["snare", c.p.s], ["hats", c.p.h]]) {
    let tp = 0, fp = 0, fn = 0;
    for (const row of rows) { const got = row[key] ?? ""; for (let i = 0; i < 16; i++) { const a = got[i] && got[i] !== ".", w = want[i] !== "."; if (a && w) tp++; else if (a) fp++; else if (w) fn++; } }
    const t = tot[key[0].toUpperCase()]; t[0] += tp; t[1] += fp; t[2] += fn;
    line.push(`${key} ${tp}/${fp}/${fn}`);
    if (process.env.SHOW && c.f.endsWith(`c${process.env.SHOW}.wav`)) console.log(key, want, rows.map((r) => r[key]).join(" "));
  }
  if (c.swing > 0.5) swingErr.push(`${r.swingPercent ?? "null"}(62)`);
  console.log(`${c.p.name.padEnd(8)} snare${c.sn} ${c.bpm} bpm${c.swing > 0.5 ? " swing" : ""} bpm→${r.bpm ?? r.tempo} rows ${rows.length}: ${line.join("  ")}`);
}
const f1 = ([tp, fp, fn]) => (2 * tp / (2 * tp + fp + fn) || 0).toFixed(2);
console.log(`F1 kick ${f1(tot.K)} snare ${f1(tot.S)} hats ${f1(tot.H)}  swing ${swingErr.join(" ")}`);
// An electronic arrangement (Leo 2026-11-28, recs 5 and 7): 4 bars of chords alone, a 4-bar build (noise
// rising, snares speeding up), an 8-bar drop with kick and bass (its 4th bar a break, drums out).
let arrangeOk = true;
{
  const bpm = 128, beat = (60 / bpm) * R, bars = 16, len = Math.round(bars * 4 * beat + R), o = new Float32Array(len + R);
  for (let b = 0; b < bars; b++) {
    const at0 = Math.round(b * 4 * beat), n = Math.round(4 * beat), ch = [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]][b % 4];
    for (let i = 0; i < n; i++) { const t = i / R; let v = 0; for (const k of ch) v += Math.sin(2 * Math.PI * 220 * 2 ** (k / 12) * t) * 0.04; o[at0 + i] += v; }
    if (b >= 4 && b < 8) {  // the build: noise rising, snares in 8ths then 16ths
      for (let i = 0; i < n; i++) o[at0 + i] += rnd() * 0.02 * (1 + (b - 4) * 2 + (i / n) * 2);
      const every = b < 6 ? 2 : 1;
      for (let s16 = 0; s16 < 16; s16 += every) snare(o, at0 + Math.round(s16 * beat / 4), 1);
    }
    if (b >= 8 && b !== 11) for (let q = 0; q < 4; q++) { kick(o, at0 + Math.round(q * beat), 0); hat(o, at0 + Math.round((q + 0.5) * beat), false); if (q % 2) snare(o, at0 + Math.round(q * beat), 0); }
    if (b >= 8) for (let i = 0; i < n; i++) { const t = (i % beat) / R; o[at0 + i] += Math.sin(2 * Math.PI * 55 * 2 ** (ch[0] / 12) * i / R) * 0.3 * Math.exp(-t * 2); }
  }
  const f = join(DIR, "arrange.wav"), b = Buffer.alloc(44 + len * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + len * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(R, 24); b.writeUInt32LE(R * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(len * 4, 40);
  let pk = 0; for (let i = 0; i < len; i++) pk = Math.max(pk, Math.abs(o[i]));
  for (let i = 0; i < len; i++) { const v = Math.round((o[i] / pk) * 0.8 * 32767); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(f, b);
  const m = JSON.parse(execFileSync(process.execPath, [join(ROOT, "web/scripts/headless/togeda.mjs"), "music", f, "--json"], { encoding: "utf8" })).result;
  const builds = m.energy?.builds ?? [], drops = m.energy?.drops ?? [], changes = m.drumChanges ?? [];
  const inBuild = builds.some((x) => { const [a, z] = x.replace("bars ", "").split("-").map(Number); return a >= 4 && z <= 9 && z - a >= 2; });
  const drop9 = drops.some((x) => Math.abs(Number(x.replace("bar ", "")) - 9) <= 1);
  const break12 = changes.some((c) => Math.abs(c.bar - 12) <= 1 && /break/.test(c.what));
  if (process.env.SHOW === "arrange") console.log(JSON.stringify(m.groove), execFileSync(BIN, ["music", f], { encoding: "utf8" }).match(/"groove":\[[^\]]*\]/)?.[0]);
  console.log(`arrangement: builds ${builds.join(", ") || "none"}; drops ${drops.join(", ") || "none"}; drum changes ${changes.map((c) => `${c.bar} ${c.what}`).join(", ") || "none"}`);
  arrangeOk = inBuild && drop9 && break12;
  console.log(`  ${inBuild ? "ok  " : "FAIL"} a build in bars 5-8 · ${drop9 ? "ok  " : "FAIL"} the drop at bar 9 · ${break12 ? "ok  " : "FAIL"} the break at bar 12`);
}
if (!process.env.KEEP) rmSync(DIR, { recursive: true, force: true }); else console.log("kept", DIR);
const low = Object.entries(FLOOR).filter(([k, v]) => Number(f1(tot[k])) < v);
console.log(low.length ? `FAIL under the floor: ${low.map(([k, v]) => `${k} ${f1(tot[k])} < ${v}`).join(", ")}` : "all passed");
process.exit(low.length || !arrangeOk ? 1 : 0);

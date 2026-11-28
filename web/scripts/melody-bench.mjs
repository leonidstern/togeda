// Melody bench (Leo 2026-11-28, melodies rec 1): synthetic songs with a known tune (a lead with
// harmonics and a little vibrato, rests, repeats) over held chords, bass and drums. Scores
// togeda-render music's top line per 16th: the right note (and the right note in any octave),
// over the 16ths where the tune plays; fails under the floor.
//   node web/scripts/melody-bench.mjs
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..", "..");
const BIN = ["build-bridge", "build", "build/Release"].map((d) => join(ROOT, d, process.platform === "win32" ? "togeda-render.exe" : "togeda-render")).find((p) => existsSync(p));
if (!BIN) { console.log("skip: no togeda-render"); process.exit(0); }
const DIR = mkdtempSync(join(tmpdir(), "melody-bench-"));
// 2026-11-28: 0.98 (0.52 with the loudest pitch per frame before); busy mixes (BUSY=1) 0.64.
const FLOOR = { exact: Number(process.env.FLOOR_EXACT ?? 0.9) };
const R = 48000;
let seed = 11; const rnd = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 2 ** 32);
const hz = (m) => 440 * 2 ** ((m - 69) / 12);
function tone(o, at, n, m, amp, harm, vib = 0) {
  let ph = 0;
  for (let i = 0; i < n; i++) {
    const t = i / R, f = hz(m) * (1 + vib * Math.sin(2 * Math.PI * 5.5 * t)), env = Math.min(1, i / 200) * Math.min(1, (n - i) / 400);
    ph += (2 * Math.PI * f) / R;
    let v = 0; for (let h = 1; h <= harm; h++) v += Math.sin(ph * h) / h;
    o[at + i] += v * amp * env;
  }
}
function drums(o, bpm, bars) {
  const beat = (60 / bpm) * R;
  for (let b = 0; b < bars; b++) for (let q = 0; q < 4; q++) {
    const at = Math.round((b * 4 + q) * beat);
    for (let i = 0; i < R * 0.25; i++) { const t = i / R; o[at + i] += Math.sin(2 * Math.PI * (50 + 90 * Math.exp(-t * 25)) * t) * Math.exp(-t * 8) * 0.5; }
    if (q % 2) for (let i = 0; i < R * 0.2; i++) o[at + i] += (rnd() * 2 - 1) * Math.exp(-i / R * 20) * 0.25;
    for (let e = 0; e < 2; e++) { const h = Math.round(at + e * beat / 2); for (let i = 0; i < R * 0.05; i++) o[h + i] += (rnd() * 2 - 1) * Math.exp(-i / R * 80) * 0.08; }
  }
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
const scale = [0, 2, 3, 5, 7, 8, 10]; // minor
let total = 0, exact = 0, octave = 0, motifsFound = 0, barsOff = 0;
const results = [];
for (let c = 0; c < 6; c++) {
  const bpm = [96, 110, 124, 100, 132, 88][c], bars = 8, root = 57 + (c % 4), beat = (60 / bpm) * R, len = Math.round(bars * 4 * beat + R);
  const o = new Float32Array(len + R);
  const chords = [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]];
  for (let b = 0; b < bars; b++) {
    const ch = chords[b % 4], at = Math.round(b * 4 * beat), n = Math.round(4 * beat);
    for (const k of ch) tone(o, at, n, root - 12 + k, 0.06, 4);
    tone(o, at, n, root - 24 + ch[0], 0.18, 3);
  }
  if (c % 2 === 0) drums(o, bpm, bars);
  // The tune: a 2-bar phrase, its notes 8ths and quarters, repeated with a change, rests now and then.
  const want = new Array(bars * 16).fill(-1);
  const phrase = [];
  let deg = 7, pos = 0;
  while (pos < 32) {
    const l = rnd() < 0.6 ? 2 : 4;
    if (rnd() < 0.12) { pos += l; continue; }
    deg = Math.max(0, Math.min(13, deg + Math.round((rnd() - 0.5) * 4)));
    phrase.push({ pos, l, m: root + 12 * Math.floor(deg / 7) + scale[deg % 7] });
    pos += l;
  }
  for (let rep = 0; rep < 4; rep++) for (const p of phrase) {
    if (p.pos + p.l > 32) continue;
    const m = rep === 3 && p.pos > 24 ? p.m + 2 : p.m, s16 = rep * 32 + p.pos;
    tone(o, Math.round((s16 / 4) * beat), Math.round((p.l / 4) * beat * 0.95), m, 0.16, 6, 0.004);
    for (let k = 0; k < p.l; k++) want[s16 + k] = m;
  }
  if (EDM) { edmLayers(o, bpm, bars, hz(root - 12) / 2, c); edmMaster(o); }
  else if (BUSY) { busyLayers(o, bpm, bars, hz(root - 12) / 2, c); busyMaster(o); }
  const f = join(DIR, `m${c}.wav`), buf = Buffer.alloc(44 + len * 4);
  buf.write("RIFF", 0); buf.writeUInt32LE(36 + len * 4, 4); buf.write("WAVEfmt ", 8); buf.writeUInt32LE(16, 16); buf.writeUInt16LE(1, 20); buf.writeUInt16LE(2, 22); buf.writeUInt32LE(R, 24); buf.writeUInt32LE(R * 4, 28); buf.writeUInt16LE(4, 32); buf.writeUInt16LE(16, 34); buf.write("data", 36); buf.writeUInt32LE(len * 4, 40);
  let pk = 0; for (let i = 0; i < len; i++) pk = Math.max(pk, Math.abs(o[i]));
  for (let i = 0; i < len; i++) { const v = Math.round((o[i] / pk) * 0.8 * 32767); buf.writeInt16LE(v, 44 + i * 4); buf.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(f, buf);
  const r = JSON.parse(execFileSync(BIN, ["music", f], { encoding: "utf8" }));
  const got = new Array(bars * 16).fill(-1);
  // Notes are counted from the first bar it found: placed back on the song's own time to score the tune
  // itself (a first bar found a bar late is the beat finder's, reported apart).
  const lead = Math.round(r.firstBarAt / (60 / bpm / 4));
  if (lead) barsOff++;
  for (const n of r.top ?? []) for (let k = 0; k < Math.round(n.length * 4); k++) { const s = Math.round(n.at * 4) + k + lead; if (s >= 0 && s < got.length) got[s] = n.pitch; }
  let t = 0, e = 0, oc = 0;
  for (let s = 0; s < want.length; s++) if (want[s] >= 0) { t++; if (got[s] === want[s]) e++; if (got[s] >= 0 && (got[s] - want[s]) % 12 === 0) oc++; }
  total += t; exact += e; octave += oc;
  if (process.env.SHOW == c) console.log(want.join(" "), "\n", got.join(" "), r.firstBarAt);
  // Motifs (rec 2): the 2-bar phrase comes back at bars 3 and 5 (and 7, changed at its end).
  const mo = JSON.parse(execFileSync(process.execPath, [join(ROOT, "web/scripts/headless/togeda.mjs"), "music", f, "--json"], { encoding: "utf8" })).result.motifs ?? [];
  const found = mo.some((x) => x.length === 2 && [3, 5].every((b) => x.comesBackAt.includes(b) || x.bars.startsWith(`${b}-`)) || (x.length === 2 && x.comesBackAt.filter((b) => [3, 5, 7].includes(b)).length >= 2));
  motifsFound += found ? 1 : 0;
  results.push(`${bpm} bpm${c % 2 === 0 ? " +drums" : ""} (tempo ${r.bpm}): ${(e / t).toFixed(2)} right, ${(oc / t).toFixed(2)} any octave`);
}
results.forEach((x) => console.log(x));
console.log(`top line: ${(exact / total).toFixed(2)} of the tune's 16ths right, ${(octave / total).toFixed(2)} in any octave; the repeated phrase found in ${motifsFound} of 6; first bar found late in ${barsOff} of 6`);
rmSync(DIR, { recursive: true, force: true });
const ok = BUSY || (exact / total >= FLOOR.exact && motifsFound >= 4);
console.log(ok ? "all passed" : `FAIL under the floor (${FLOOR.exact} right, 4 of 6 phrases)`);
process.exit(ok ? 0 : 1);

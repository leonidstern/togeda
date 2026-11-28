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
// 2026-11-28: 0.87 (0.52 with the loudest pitch per frame before).
const FLOOR = { exact: Number(process.env.FLOOR_EXACT ?? 0.8) };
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
const scale = [0, 2, 3, 5, 7, 8, 10]; // minor
let total = 0, exact = 0, octave = 0, motifsFound = 0;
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
  const f = join(DIR, `m${c}.wav`), buf = Buffer.alloc(44 + len * 4);
  buf.write("RIFF", 0); buf.writeUInt32LE(36 + len * 4, 4); buf.write("WAVEfmt ", 8); buf.writeUInt32LE(16, 16); buf.writeUInt16LE(1, 20); buf.writeUInt16LE(2, 22); buf.writeUInt32LE(R, 24); buf.writeUInt32LE(R * 4, 28); buf.writeUInt16LE(4, 32); buf.writeUInt16LE(16, 34); buf.write("data", 36); buf.writeUInt32LE(len * 4, 40);
  let pk = 0; for (let i = 0; i < len; i++) pk = Math.max(pk, Math.abs(o[i]));
  for (let i = 0; i < len; i++) { const v = Math.round((o[i] / pk) * 0.8 * 32767); buf.writeInt16LE(v, 44 + i * 4); buf.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(f, buf);
  const r = JSON.parse(execFileSync(BIN, ["music", f], { encoding: "utf8" }));
  const got = new Array(bars * 16).fill(-1);
  for (const n of r.top ?? []) for (let k = 0; k < Math.round(n.length * 4); k++) { const s = Math.round(n.at * 4) + k; if (s >= 0 && s < got.length) got[s] = n.pitch; }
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
console.log(`top line: ${(exact / total).toFixed(2)} of the tune's 16ths right, ${(octave / total).toFixed(2)} in any octave; the repeated phrase found in ${motifsFound} of 6`);
rmSync(DIR, { recursive: true, force: true });
const ok = exact / total >= FLOOR.exact && motifsFound >= 4;
console.log(ok ? "all passed" : `FAIL under the floor (${FLOOR.exact} right, 4 of 6 phrases)`);
process.exit(ok ? 0 : 1);

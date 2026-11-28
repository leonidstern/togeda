// Ear bench (Leo 2026-11-28, taste ear 2-4): a synthetic electronic song with a known form, built here, then
// heard by `togeda listen` (togeda-render's ear on a project's bars and sections). Each section change has a
// known move: nothing, a drum fill, a riser, a gap with an impact, a reverse, a breakdown; bars 9-24 are one
// bar copied 16 times. Scores the transitions found (precision and recall per kind), the monotony it reports
// (the 16 copied bars still, nothing else), and onsets a second in each band against the parts' own hits.
// BUSY=1 puts a pad, a 16th arp, a shaker and a loud master on top. Fails under the floors below.
//   node web/scripts/ear-bench.mjs      (SHOW=1 prints the listening notes)
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "..", "..");
const BIN = ["build-bridge", "build", "build/Release"].map((d) => join(ROOT, d, process.platform === "win32" ? "togeda-render.exe" : "togeda-render")).find((p) => existsSync(p));
if (!BIN) { console.log("skip: no togeda-render (cmake --build build-bridge --target togeda-render)"); process.exit(0); }
const CLI = join(HERE, "headless", "togeda.mjs");
const DIR = mkdtempSync(join(tmpdir(), "ear-bench-"));
const togeda = (...a) => execFileSync(process.execPath, [CLI, ...a], { encoding: "utf8", env: { ...process.env, TOGEDA_AGENT: "bench", TOGEDA_TASTE_DIR: join(DIR, "taste") }, maxBuffer: 64 << 20 }).trim();
const BUSY = !!process.env.BUSY;
// 2026-11-28: transitions recall 1.00, precision 1.00 (busy 0.83, 1.00: the fill is lost under the 16th arp).
const FLOOR = BUSY ? { recall: 0.6, precision: 0.8 } : { recall: 0.8, precision: 0.8 };

const R = 48000, BPM = 128, beat = (60 / BPM) * R, barLen = 4 * beat, BARS = 72;
let seed = 11; const rnd = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 2 ** 32) * 2 - 1;
const o = new Float32Array(Math.round(BARS * barLen + R));
const at = (bar, step) => Math.round((bar - 1) * barLen + (step * beat) / 4);
const kick = (p, g = 0.9) => { for (let i = 0; i < R * 0.35; i++) { const t = i / R, f = 50 + 90 * Math.exp(-t * 25); o[p + i] += Math.sin(2 * Math.PI * f * t) * Math.exp(-t * 7) * g; } };
const snare = (p, g = 0.5) => { let lp = 0, hp = 0, pv = 0; for (let i = 0; i < R * 0.2; i++) { const t = i / R, x = rnd(); hp = 0.97 * (hp + x - pv); pv = x; lp += 0.5 * (hp - lp); o[p + i] += (Math.sin(2 * Math.PI * 190 * t) * 0.5 * Math.exp(-t * 30) + lp * 0.6 * Math.exp(-t * 18)) * g; } };
const hat = (p, g = 0.2) => { let pv = 0, hp = 0; for (let i = 0; i < R * 0.05; i++) { const t = i / R, x = rnd(); hp = 0.6 * (hp + x - pv); pv = x; o[p + i] += hp * g * Math.exp(-t * 80); } };
const tom = (p, f) => { for (let i = 0; i < R * 0.2; i++) { const t = i / R; o[p + i] += Math.sin(2 * Math.PI * f * (1 + Math.exp(-t * 30) * 0.4) * t) * 0.45 * Math.exp(-t * 12); } };
const PROG = [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]], ROOT_HZ = 110;
const pad = (bar, ch, g = 0.05) => { const s = at(bar, 0); for (let i = 0; i < barLen; i++) { const t = i / R; let v = 0; for (const k of ch) v += Math.sin(2 * Math.PI * ROOT_HZ * 2 * 2 ** (k / 12) * t); o[s + i] += v * g * Math.min(1, t / 0.05); } };
const bass = (bar, ch) => { for (let q = 0; q < 4; q++) { const s = at(bar, q * 4 + 2), f = (ROOT_HZ / 2) * 2 ** (ch[0] / 12); for (let i = 0; i < beat / 2; i++) { const t = i / R; o[s + i] += (((t * f) % 1) * 2 - 1) * 0.18 * Math.exp(-t * 6); } } };
const crash = (p) => { let pv = 0, hp = 0; for (let i = 0; i < R * 1.5; i++) { const t = i / R, x = rnd(); hp = 0.5 * (hp + x - pv); pv = x; o[p + i] += hp * 0.5 * Math.exp(-t * 3); } };
const silence = (a, z) => { for (let i = a; i < z; i++) o[i] = 0; };

// The form: bars, the sections at them and the move at each change (what the bench expects).
const SECTIONS = [[1, "Intro"], [9, "Groove"], [29, "Verse"], [41, "Break"], [49, "Drop"], [57, "Drop 2"], [65, "Outro"]];
const EXPECT = { 9: [], 29: ["fill"], 41: ["riser", "gap"], 49: ["gap", "impact"], 57: ["reverse"], 65: [] };
const loopBar = (b) => { for (const s of [0, 4, 8, 12]) kick(at(b, s)); for (let s = 2; s < 16; s += 4) hat(at(b, s)); bass(b, PROG[0]); };
for (let b = 1; b <= 8; b++) { for (let s = 2; s < 16; s += 4) hat(at(b, s), 0.12); pad(b, PROG[0], 0.03); }
// Groove: one bar, copied exactly 19 times (rendered once, pasted), then a fill in bar 28.
loopBar(9);
for (let b = 10; b <= 28; b++) o.copyWithin(at(b, 0), at(9, 0), at(9, 0) + Math.round(barLen));
// Verse: a backbeat, chords moving every bar, hats changing every bar; bar 40 left to the riser below.
for (let b = 29; b <= 40; b++) {
  const ch = PROG[(b - 29) % 4];
  for (const s of [0, 4, 8, 12]) kick(at(b, s));
  if (b < 40) for (const s of [4, 12]) snare(at(b, s));
  for (let s = (b % 2) * 1 + 2; s < 16; s += b % 3 ? 4 : 2) hat(at(b, s));
  bass(b, ch); pad(b, ch, 0.04);
}
// Fill into 29: snare 16ths over beat 3 and toms over beat 4 of bar 28, on top of the groove.
for (let s = 8; s < 16; s++) (s < 12 ? snare(at(28, s), 0.35 + s * 0.02) : tom(at(28, s), [200, 160, 130, 100][s - 12]));
// Riser into 41: noise rising in level and brightness over bars 39-40, then the last beat of 40 drops out.
{
  let lp = 0;
  const a = at(39, 0), z = at(40, 12);
  for (let i = a; i < z; i++) { const x = (i - a) / (z - a), c = 0.02 + 0.9 * x * x; lp += c * (rnd() - lp); o[i] += (rnd() - lp) * 0.35 * x; }
  silence(at(40, 12), at(41, 0));
}
// Break: a pad alone.
for (let b = 41; b <= 48; b++) pad(b, PROG[(b - 41) % 4], 0.05);
silence(at(48, 12), at(49, 0)); // the gap before the drop
// Drop: everything, a crash and a big kick on the one of 49; chords every bar.
const dropBar = (b) => { const ch = PROG[(b - 49) % 4]; for (const s of [0, 4, 8, 12]) kick(at(b, s)); for (const s of [4, 12]) snare(at(b, s)); for (let s = 0; s < 16; s += 2) hat(at(b, s), s % 4 ? 0.25 : 0.15); bass(b, ch); pad(b, ch, 0.05); };
for (let b = 49; b <= 64; b++) dropBar(b);
crash(at(49, 0)); kick(at(49, 0), 1.6);
// A reverse cymbal into 57: a swell over the last beat of bar 56 that cuts off at the line.
{ const a = at(56, 12), z = at(57, 0); let pv = 0, hp = 0; for (let i = a; i < z; i++) { const x = rnd(); hp = 0.5 * (hp + x - pv); pv = x; o[i] += hp * 1.2 * ((i - a) / (z - a)) ** 3; } }
// Outro: drums and pad, the bass out, nothing at the change.
for (let b = 65; b <= BARS; b++) { const ch = PROG[(b - 65) % 4]; for (const s of [0, 4, 8, 12]) kick(at(b, s)); for (let s = 2; s < 16; s += 4) hat(at(b, s)); pad(b, ch, 0.05); }
if (BUSY) {
  // A 16th arp and a shaker over everything from bar 9, then a soft-clipped loud master.
  for (let b = 9; b <= BARS; b++) for (let s = 0; s < 16; s++) {
    const p = at(b, s), f = ROOT_HZ * 4 * 2 ** (PROG[0][s % 3] / 12);
    for (let i = 0; i < beat / 4; i++) { const t = i / R; o[p + i] += Math.sin(2 * Math.PI * f * t) * 0.04 * Math.exp(-t * 18); }
    for (let i = 0; i < R * 0.02; i++) o[p + i] += rnd() * 0.02 * Math.exp(-(i / R) * 150);
  }
  let pk = 0; for (const v of o) pk = Math.max(pk, Math.abs(v));
  for (let i = 0; i < o.length; i++) o[i] = Math.tanh((o[i] / pk) * 2.5) / Math.tanh(2.5);
}
let pk = 0; for (const v of o) pk = Math.max(pk, Math.abs(v));
const len = Math.round(BARS * barLen), file = join(DIR, "song.wav"), buf = Buffer.alloc(44 + len * 4);
buf.write("RIFF", 0); buf.writeUInt32LE(36 + len * 4, 4); buf.write("WAVEfmt ", 8); buf.writeUInt32LE(16, 16); buf.writeUInt16LE(1, 20); buf.writeUInt16LE(2, 22); buf.writeUInt32LE(R, 24); buf.writeUInt32LE(R * 4, 28); buf.writeUInt16LE(4, 32); buf.writeUInt16LE(16, 34); buf.write("data", 36); buf.writeUInt32LE(len * 4, 40);
for (let i = 0; i < len; i++) { const v = Math.round((o[i] / pk) * 0.8 * 32767); buf.writeInt16LE(v, 44 + i * 4); buf.writeInt16LE(v, 46 + i * 4); }
writeFileSync(file, buf);

// As a project: the song on a track at 128 BPM, a section at each change.
const P = join(DIR, "Ear");
togeda("new", P, "--name", "Ear");
togeda("tempo", P, String(BPM));
togeda("import", P, file);
for (const [b, n] of SECTIONS) togeda("section", P, String(b), n);
const r = JSON.parse(togeda("listen", P, "--json")).result;
if (process.env.SHOW) console.log(r.notes.join("\n"));
const kinds = ["fill", "riser", "gap", "impact", "reverse"];
const lines = Object.fromEntries(r.transitions.lines.map((l) => [Number(/^bar (\d+)/.exec(l)[1]), l]));
let tp = 0, fp = 0, fn = 0;
for (const [bar, want] of Object.entries(EXPECT)) {
  const l = lines[bar] ?? "", got = kinds.filter((k) => new RegExp(`\\b${k}\\b`).test(l));
  const hit = got.filter((k) => want.includes(k)), extra = got.filter((k) => !want.includes(k)), miss = want.filter((k) => !got.includes(k));
  tp += hit.length; fp += extra.length; fn += miss.length;
  console.log(`${miss.length || extra.length ? "~   " : "ok  "} bar ${bar}: want ${want.join(" + ") || "nothing"}, heard ${got.join(" + ") || "nothing"}`);
}
const recall = tp / Math.max(1, tp + fn), precision = tp / Math.max(1, tp + fp);
// Monotony: bars 9-27 still and copied (bar 28 has the fill); no other run of 16.
const still = r.monotony.stillRuns, copies = r.monotony.copies;
const stillOk = still.length === 1 && still[0].fromBar <= 10 && still[0].toBar >= 26 && still[0].toBar <= 28;
const copyOk = copies.some((c) => c.fromBar <= 11 && c.toBar >= 26 && c.lag === 1);
console.log(`${stillOk ? "ok  " : "FAIL"} still: ${still.map((s) => `${s.fromBar}-${s.toBar}`).join(", ") || "none"} (want 9-27 only)`);
console.log(`${copyOk ? "ok  " : "FAIL"} copies: ${copies.map((c) => `${c.fromBar}-${c.toBar} of ${c.sameAsBar}`).join(", ") || "none"} (want 10-27 of 9)`);
// Onsets a second: the loop bars (9-27) have a hit on every 8th (kicks on the beat; hats and bass between them),
// 4.3 a second in each band at 128 BPM; the break (41-48, a pad) far fewer.
const ear = JSON.parse(execFileSync(BIN, ["ear", file, "--bars", Array.from({ length: BARS + 1 }, (_, i) => Math.round(i * barLen)).join(",")], { encoding: "utf8", maxBuffer: 64 << 20 }));
const rate = (a, z, k) => { const v = ear.bars.slice(a - 1, z); return v.reduce((s, b) => s + b.on[k], 0) / v.length; };
const want = (2 * BPM) / 60;
const loopR = [0, 1, 2].map((k) => rate(10, 26, k)), breakR = [0, 1, 2].map((k) => rate(42, 47, k));
const onOk = loopR.every((x) => x > want * 0.65 && x < want * 1.5) && [1, 2].every((k) => breakR[k] < loopR[k] / 2);
console.log(`${onOk || BUSY ? "ok  " : "FAIL"} onsets a second: loop ${loopR.map((x) => x.toFixed(1)).join(" / ")} (low / mid / top; ${want.toFixed(1)} played), break ${breakR.map((x) => x.toFixed(1)).join(" / ")}`);
// Feel (second round rec 6f): kick on 1 and 3, snare on 2 and 4, hats on the 8ths, at 120 BPM: straight, then the
// snare 25 ms late and the hats 10 ms early; the ear on the true bars should hear those offsets (each band against
// the straight version, which carries the detection's own lag).
function feelSong(snareMs, hatMs) {
  const bpm = 120, bt = (60 / bpm) * R, bl = 4 * bt, nb = 32, y = new Float32Array(Math.round(nb * bl + R));
  const add = (p, buf) => { for (let i = 0; i < buf.length && p + i < y.length; i++) if (p + i >= 0) y[p + i] += buf[i]; };
  const k = Float32Array.from({ length: R * 0.35 }, (_, i) => { const t = i / R; return Math.sin(2 * Math.PI * (50 + 90 * Math.exp(-t * 25)) * t) * Math.exp(-t * 7) * 0.9; });
  let lp = 0, hp = 0, pv = 0;
  const sn = Float32Array.from({ length: R * 0.2 }, (_, i) => { const t = i / R, x = rnd(); hp = 0.97 * (hp + x - pv); pv = x; lp += 0.5 * (hp - lp); return Math.sin(2 * Math.PI * 190 * t) * 0.5 * Math.exp(-t * 30) + lp * 0.6 * Math.exp(-t * 18); });
  let pv2 = 0, hp2 = 0;
  const ht = Float32Array.from({ length: R * 0.05 }, (_, i) => { const x = rnd(); hp2 = 0.6 * (hp2 + x - pv2); pv2 = x; return hp2 * 0.2 * Math.exp(-(i / R) * 80); });
  for (let b = 0; b < nb; b++) for (let q = 0; q < 4; q++) {
    const p = Math.round(b * bl + q * bt);
    if (q % 2 === 0) add(p, k); else add(p + Math.round((snareMs / 1000) * R), sn);
    for (const e of [0, 1]) add(p + Math.round((e * bt) / 2 + (hatMs / 1000) * R), ht);
  }
  let pk = 0; for (const v of y) pk = Math.max(pk, Math.abs(v));
  const f = join(DIR, `feel${snareMs}.wav`), n = Math.round(nb * bl), b2 = Buffer.alloc(44 + n * 4);
  b2.write("RIFF", 0); b2.writeUInt32LE(36 + n * 4, 4); b2.write("WAVEfmt ", 8); b2.writeUInt32LE(16, 16); b2.writeUInt16LE(1, 20); b2.writeUInt16LE(2, 22); b2.writeUInt32LE(R, 24); b2.writeUInt32LE(R * 4, 28); b2.writeUInt16LE(4, 32); b2.writeUInt16LE(16, 34); b2.write("data", 36); b2.writeUInt32LE(n * 4, 40);
  for (let i = 0; i < n; i++) { const v = Math.round((y[i] / pk) * 0.8 * 32767); b2.writeInt16LE(v, 44 + i * 4); b2.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(f, b2);
  return JSON.parse(execFileSync(BIN, ["ear", f, "--bars", Array.from({ length: nb + 1 }, (_, i) => Math.round(i * bl)).join(",")], { encoding: "utf8", maxBuffer: 64 << 20 })).feel;
}
const straight = feelSong(0, 0), pushed = feelSong(25, -10);
const dMid = pushed[1].ms - straight[1].ms, dTop = pushed[2].ms - straight[2].ms;
const feelOk = Math.abs(dMid - 25) <= 8 && Math.abs(dTop + 10) <= 5;
console.log(`${feelOk ? "ok  " : "FAIL"} feel: snare 25 ms late heard ${dMid.toFixed(1)} ms in the mids, hats 10 ms early heard ${dTop.toFixed(1)} ms on top`);
const pass = recall >= FLOOR.recall && precision >= FLOOR.precision && feelOk && (BUSY || (stillOk && copyOk && onOk));
console.log(`${pass ? "ok  " : "FAIL"} transitions: recall ${recall.toFixed(2)}, precision ${precision.toFixed(2)} (floors ${FLOOR.recall}, ${FLOOR.precision})${BUSY ? ", busy" : ""}`);
if (process.env.KEEP) console.log(`kept ${DIR}`); else rmSync(DIR, { recursive: true, force: true });
process.exit(pass ? 0 : 1);

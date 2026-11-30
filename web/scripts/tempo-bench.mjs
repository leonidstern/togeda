#!/usr/bin/env node
// The tempo finder's bench (Leo 2026-11-29, tempo recs 1, 4, 6; round 2 2026-11-30; local-tests, about 30 s, silent). Made-up takes
// with a known tempo: the traps that fooled it on real takes (a part every 5 sixteenths reads 4/5 of the tempo, a
// pad every 1.5 beats 2/3 of it), off-sixteenth bass, swing, a tempo change, a slow drift, no drums. Each is read by
// `togeda music` (the same finder as Auto-Warp, `sounds` and `loop`) and must come within 2% of the tempo played,
// for the whole take and for each stretch of a take that changes. Your own takes with the tempos they play go in a
// JSON file kept off the repo ([{"file": "…/live_jam.wav", "bpm": 136}, {"file": "…", "tempo": [[0, 136], [600, 110]]}],
// seconds and BPM): --takes <file> adds them to the table; they're reported, never failed.
//   node web/scripts/tempo-bench.mjs [--takes ~/.togeda/tempo-takes.json] [--only <name>] [--keep]
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const TOGEDA = join(HERE, "headless", "togeda.mjs");
const R = 48000;
const args = process.argv.slice(2), flag = (k) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
const dir = mkdtempSync(join(tmpdir(), "togeda-tempo-bench-"));
// No serve of its own (a serve started for a throwaway HOME waited on with nothing running: a Mac run hung at 0% CPU).
const env = { ...process.env, TOGEDA_NO_WINDOW: "1", TOGEDA_AUTOSERVE: "0", HOME: dir };
const music = (f) => JSON.parse(execFileSync(process.execPath, [TOGEDA, "music", f, "--json"], { encoding: "utf8", env, maxBuffer: 256 << 20, timeout: 10 * 60_000 })).result;

function wav(path, L, Rr) {
  const n = L.length, b = Buffer.alloc(44 + n * 8);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 8, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(3, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(R, 24); b.writeUInt32LE(R * 8, 28); b.writeUInt16LE(8, 32); b.writeUInt16LE(32, 34); b.write("data", 36); b.writeUInt32LE(n * 8, 40);
  for (let i = 0; i < n; i++) { b.writeFloatLE(L[i], 44 + i * 8); b.writeFloatLE(Rr[i], 48 + i * 8); }
  writeFileSync(path, b);
}

/**
 * A take: `tempo(sec)` in BPM, `secs` long; `parts(at, add)` gets each sixteenth (its index from the start and
 * its frame) and adds sounds. The sixteenths follow the tempo as it changes.
 */
function take(secs, tempo, parts, seed = 1, start = 0.25) {
  const n = Math.round(secs * R), L = new Float32Array(n), Rr = new Float32Array(n);
  let s = seed;
  const rnd = () => ((s = (s * 16807) % 2147483647) / 2147483647);
  const add = (i, v, pan = 0) => { i = Math.round(i); if (i >= 0 && i < n) { L[i] += v * (1 - pan); Rr[i] += v * (1 + pan); } };
  const snd = {
    kick: (f, a = 0.7) => { for (let i = 0; i < R * 0.25; i++) add(f + i, a * Math.sin(2 * Math.PI * (48 + 90 * Math.exp(-i / 700)) * (i / R)) * Math.exp(-i / 4500)); },
    hat: (f, a = 0.08) => { for (let i = 0; i < 1400; i++) add(f + i, a * (rnd() * 2 - 1) * Math.exp(-i / 280), 0.3); },
    snare: (f, a = 0.3) => { for (let i = 0; i < 7000; i++) add(f + i, a * ((rnd() * 2 - 1) * 0.8 + 0.4 * Math.sin(2 * Math.PI * 190 * (i / R))) * Math.exp(-i / 1800), -0.1); },
    bass: (f, hz = 55, len = 0.12, a = 0.45) => { for (let i = 0; i < R * len; i++) add(f + i, a * Math.sin(2 * Math.PI * hz * (i / R)) * Math.min(1, i / 48) * Math.exp(-i / (R * len * 0.6))); },
    stab: (f, chord, len = 0.18, a = 0.12) => { for (let i = 0; i < R * len; i++) { let v = 0; for (const hz of chord) v += Math.sin(2 * Math.PI * hz * (i / R)) + 0.3 * Math.sin(4 * Math.PI * hz * (i / R)); add(f + i, a * v * Math.min(1, i / 96) * Math.exp(-i / (R * len * 0.4)), 0.2); } },
    swell: (f, chord, len, a = 0.05) => { const m = R * len; for (let i = 0; i < m; i++) { let v = 0; for (const hz of chord) v += Math.sin(2 * Math.PI * hz * ((f + i) / R)); add(f + i, a * v * Math.sin((Math.PI * i) / m) ** 2, -0.2); } },
    rnd,
  };
  // The sixteenths: each a quarter of the beat the tempo gives where it starts.
  let t = start, k = 0;
  while (t < secs - (start ? 0.5 : 0.001)) { parts(k, t * R, snd); t += 60 / tempo(t) / 4; k++; }
  return [L, Rr];
}
const CH = [[220, 277.2, 329.6], [196, 246.9, 293.7], [174.6, 220, 261.6], [164.8, 207.7, 246.9]];
const chordAt = (k, every = 64) => CH[Math.floor(k / every) % 4];
const four = (k, s, f, o = {}) => {
  if (k % 4 === 0) s.kick(f, o.kick ?? 0.7);
  if (o.snare && k % 16 === 4 || o.snare && k % 16 === 12) s.snare(f);
  if (o.hats !== false && k % 2 === 1) s.hat(f, 0.06);
};

// Each case: its take, and what it plays (one tempo, or [second, bpm] stretches).
const CASES = [
  { name: "house", bpm: 128, make: () => take(40, () => 128, (k, f, s) => { four(k, s, f, { snare: true }); s.hat(f, 0.03); }) },
  { name: "off-sixteenth bass", bpm: 138, make: () => take(40, () => 138, (k, f, s) => { four(k, s, f); if (k % 4 === 3) s.bass(f, 55, 0.1, 0.55); }) },
  // A loud synth part every 5 sixteenths over a quieter four on the floor: 5 sixteenths at 136 is a beat at 108.8
  // (live_jam's misread, Mac test 2026-11-29).
  { name: "5-step synth (4/5 trap)", bpm: 136, make: () => take(60, () => 136, (k, f, s) => { four(k, s, f, { kick: 0.35 }); if (k % 5 === 0) s.stab(f, chordAt(k), 0.2, 0.22); }) },
  // A pad that swells every 6 sixteenths (1.5 beats) with soft low pulses on the beat: 2/3 of the tempo
  // (choir loop read 94.7 for 142).
  { name: "1.5-beat pad (2/3 trap)", bpm: 142, make: () => take(45, () => 142, (k, f, s) => { if (k % 4 === 0) s.bass(f, 49, 0.18, 0.3); if (k % 6 === 0) s.swell(f, chordAt(k, 48), 0.6, 0.09); if (k % 2 === 0) s.hat(f, 0.03); }) },
  { name: "3-step arp (3/4 trap)", bpm: 124, make: () => take(40, () => 124, (k, f, s) => { four(k, s, f, { kick: 0.4, hats: false }); if (k % 3 === 0) s.stab(f, chordAt(k), 0.12, 0.2); }) },
  { name: "swing hats", bpm: 96, make: () => take(40, () => 96, (k, f, s) => {
    const beat = (60 / 96) * R; if (k % 4 === 0) s.kick(f); if (k % 8 === 4) s.snare(f); if (k % 2 === 0) s.hat(f, 0.07); if (k % 4 === 2) s.hat(f + beat * 0.08, 0.05); }) },
  { name: "tempo change 136 → 110", tempo: [[0, 136], [60, 110]], make: () => take(120, (t) => (t < 60 ? 136 : 110), (k, f, s) => { four(k, s, f, { snare: true }); if (k % 8 === 6) s.bass(f, 55, 0.1); }) },
  // live_jam's last minutes (Mac test 2026-11-30): the drums thin out under the 5-step part and 4/5 read 108.8.
  { name: "5-step tail", bpm: 136, make: () => take(140, () => 136, (k, f, s) => { if (f < 100 * R) { four(k, s, f, { snare: true }); return; } four(k, s, f, { kick: 0.3, hats: false }); if (k % 5 === 0) s.stab(f, chordAt(k), 0.2, 0.25); }) },
  { name: "late change 136 → 110", tempo: [[0, 136], [100, 110]], make: () => take(140, (t) => (t < 100 ? 136 : 110), (k, f, s) => { four(k, s, f, { snare: true }); if (k % 8 === 6) s.bass(f, 55, 0.1); }) },
  { name: "drift 120 → 128", tempo: [[0, 120], [75, 124], [120, 126.4]], drift: true, make: () => take(150, (t) => 120 + (8 * t) / 150, (k, f, s) => { four(k, s, f, { snare: true }); }) },
  // Round 2 (Leo 2026-11-30, "recs" 6): drum and bass, its kick on 1 and the and of 2 with the snare on 2 and 4
  // (read 87, half, before the snare's vote); a half-time trap beat (the snare only on 3, hats in 8ths); a shuffle
  // (hats on each beat's first and last triplet); a ramp inside 8 bars, then held; bass and hats with no kick.
  { name: "drum and bass", bpm: 174, make: () => take(30, () => 174, (k, f, s) => { if (k % 16 === 0 || k % 16 === 10) s.kick(f); if (k % 8 === 4) s.snare(f); if (k % 2 === 0) s.hat(f, 0.05); if (k % 32 === 0) s.bass(f, 41, 0.6, 0.3); }) },
  { name: "half-time trap", bpm: 140, make: () => take(40, () => 140, (k, f, s) => { if (k % 32 === 0 || k % 32 === 11 || k % 32 === 22) s.kick(f); if (k % 16 === 8) s.snare(f); if (k % 2 === 0) s.hat(f, 0.05); }) },
  { name: "shuffle", bpm: 100, make: () => take(40, () => 100, (k, f, s) => {
    const beat = (60 / 100) * R; if (k % 4 === 0) { s.kick(f, k % 8 === 0 ? 0.7 : 0.4); s.hat(f, 0.06); s.hat(f + beat * 2 / 3, 0.05); } if (k % 8 === 4) s.snare(f); if (k % 4 === 0 && k % 16 !== 0) s.bass(f + beat * 2 / 3, 55, 0.12, 0.3); }) },
  { name: "ramp in 8 bars", tempo: [[8, 125], [40, 130]], drift: true, make: () => take(60, (t) => (t < 16 ? 120 + (10 * t) / 16 : 130), (k, f, s) => { four(k, s, f, { snare: true }); }) },
  { name: "bass and hats, no kick", bpm: 122, make: () => take(40, () => 122, (k, f, s) => { if (k % 4 === 0 || k % 16 === 6) s.bass(f, k % 32 < 16 ? 55 : 49, 0.15, 0.5); if (k % 2 === 1) s.hat(f, 0.07); if (k % 4 === 2) s.hat(f, 0.03); }) },
  // A loop file cut to 8 whole bars at 133 (rec 2): read exactly, to 0.1%.
  { name: "8-bar loop file", bpm: 133, exact: true, make: () => take((60 / 133) * 32, () => 133, (k, f, s) => { four(k, s, f, { snare: true }); if (k % 5 === 0) s.stab(f, chordAt(k), 0.2, 0.12); }, 3, 0) },
  // A 2-bar loop at 138 (3.5 s): files under 4.8 s had no beat at all (Loopcloud exports, Mac test 2026-11-30).
  { name: "2-bar loop file", bpm: 138, exact: true, make: () => take((60 / 138) * 8, () => 138, (k, f, s) => { four(k, s, f, { snare: true }); }, 5, 0) },
  { name: "no drums (chords every bar)", bpm: 90, soft: true, make: () => take(60, () => 90, (k, f, s) => { if (k % 16 === 0) s.swell(f, chordAt(k, 16), (60 / 90) * 4, 0.07); if (k % 4 === 0) s.bass(f, 55, 0.3, 0.2); }) },
];

const near = (a, b) => Math.abs(a - b) <= b * 0.02;
// The tempo music reports at a second: the tempo list's stretch that holds it (bars from firstBarAt by its bars).
function tempoAt(m, sec) {
  if (!m.tempoAt) return m.bpm;
  let at = m.tempoAt[0]?.bpm ?? m.bpm;
  for (const x of m.tempoAt) if (x.at <= sec) at = x.bpm;
  return at;
}
let failed = 0;
const rows = [];
try {
  for (const c of CASES) {
    if (flag("--only") && !c.name.includes(flag("--only"))) continue;
    const f = join(dir, `${c.name.replace(/[^\w]+/g, "-")}.wav`), [L, Rr] = c.make();
    wav(f, L, Rr);
    const t0 = Date.now(), m = music(f), ms = Date.now() - t0;
    const want = c.bpm ?? c.tempo[0][1];
    let good, said;
    if (c.tempo) {
      // Each stretch's tempo, a few seconds inside it (a change itself isn't asked about).
      const got = c.tempo.map(([sec, b], i) => {
        const end = c.tempo[i + 1]?.[0] ?? (L.length / R), mid = c.drift ? sec : (sec + end) / 2;
        return { want: b, got: tempoAt(m, Math.min(L.length / R - 2, Math.max(2, mid))) };
      });
      good = got.every((x) => x.got && near(x.got, x.want) || (c.drift && x.got && Math.abs(x.got - x.want) <= x.want * 0.03));
      said = got.map((x) => `${x.got ?? "-"} (${x.want})`).join(", ");
    } else {
      good = m.bpm !== null && (c.exact ? Math.abs(m.bpm - want) <= want * 0.001 : near(m.bpm, want));
      said = `${m.bpm ?? "no beat"}`;
    }
    if (!good && !c.soft) failed++;
    rows.push({ name: c.name, want: c.bpm ?? c.tempo.map((x) => x[1]).join(" → "), said, ok: good ? "ok" : c.soft ? "miss (soft)" : "FAIL", ms });
  }
  const list = flag("--takes") ?? (existsSync(join(homedir(), ".togeda", "tempo-takes.json")) ? join(homedir(), ".togeda", "tempo-takes.json") : undefined);
  if (list) {
    for (const x of JSON.parse(readFileSync(list.replace(/^~/, homedir()), "utf8"))) {
      const f = x.file.replace(/^~/, homedir());
      if (!existsSync(f)) { rows.push({ name: basename(f), want: x.bpm ?? "", said: "no file", ok: "-", ms: 0 }); continue; }
      const t0 = Date.now(), m = music(f), ms = Date.now() - t0;
      const parts = x.tempo ?? [[0, x.bpm]];
      const got = parts.map(([sec, b], i) => ({ want: b, got: tempoAt(m, Math.max(2, ((parts[i + 1]?.[0] ?? sec + 20) + sec) / 2)) }));
      rows.push({ name: `(yours) ${basename(f)}`, want: parts.map((p) => p[1]).join(" → "), said: got.map((g) => g.got ?? "-").join(", "), ok: got.every((g) => g.got && near(g.got, g.want)) ? "ok" : "miss", ms });
    }
  }
} finally {
  if (!args.includes("--keep")) rmSync(dir, { recursive: true, force: true }); else console.log(dir);
}
const w = Math.max(...rows.map((r) => r.name.length));
for (const r of rows) console.log(`${r.ok.padEnd(11)} ${r.name.padEnd(w)}  plays ${String(r.want).padEnd(11)} read ${String(r.said).padEnd(22)} ${(r.ms / 1000).toFixed(1)} s`);
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Headless render torture (Leo 2026-11-28, "what about headless render
// torture"): extreme MIDI projects made with the agents' `togeda` command
// line and bounced through the native engine (togeda-render), each WAV read
// back and checked: finite samples, the right length, sound where notes are
// and silence where none, the same file twice from the same project, the
// operators (repeats, which loop passes) heard where they should be, ranges,
// stems, and bad bounce requests failing with a message. No browser, no server.
// Usage: node web/scripts/render-torture-test.mjs [--keep]   (needs build-bridge/togeda-render)

import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const run = promisify(execFile);
const CLI = fileURLToPath(new URL("./headless/togeda.mjs", import.meta.url));
const RENDER = fileURLToPath(new URL("../../build-bridge/togeda-render", import.meta.url));
if (!existsSync(RENDER)) { console.log("togeda-render isn't built (cmake --build build-bridge --target togeda-render): skipped"); process.exit(0); }
const KEEP = process.argv.includes("--keep");
const ROOT = mkdtempSync(join(tmpdir(), "togeda-render-torture-"));

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const tg = async (...a) => (await run(process.execPath, [CLI, ...a], { maxBuffer: 256 << 20, timeout: 600_000 })).stdout.trim();
const json = async (...a) => JSON.parse(await tg(...a, "--json")).result;
let n = 0;
const file = (name, data) => { const p = join(ROOT, `${++n}-${name}.json`); writeFileSync(p, JSON.stringify(data)); return p; };
const project = async (name) => { const p = join(ROOT, name); await tg("new", p); return p; };
const timed = async (f) => { const t0 = performance.now(); const r = await f(); return [r, Math.round(performance.now() - t0)]; };

/** A WAV (16/24-bit PCM or 32-bit float) as stereo floats. */
function readWav(path) {
  const b = readFileSync(path);
  if (b.toString("ascii", 0, 4) !== "RIFF" || b.toString("ascii", 8, 12) !== "WAVE") throw new Error(`${path}: not a WAV`);
  let i = 12, fmt = null, data = null;
  while (i + 8 <= b.length) {
    const id = b.toString("ascii", i, i + 4), size = b.readUInt32LE(i + 4);
    if (id === "fmt ") fmt = { format: b.readUInt16LE(i + 8), ch: b.readUInt16LE(i + 10), rate: b.readUInt32LE(i + 12), bits: b.readUInt16LE(i + 22) };
    if (id === "data") data = b.subarray(i + 8, i + 8 + size);
    i += 8 + size + (size & 1);
  }
  const bytes = fmt.bits / 8, frames = Math.floor(data.length / (bytes * fmt.ch)), out = new Float32Array(frames * fmt.ch);
  for (let k = 0; k < frames * fmt.ch; k++) {
    const o = k * bytes;
    out[k] = fmt.format === 3 ? data.readFloatLE(o) : fmt.bits === 24 ? (data.readIntLE(o, 3) / 8388608) : data.readInt16LE(o) / 32768;
  }
  return { ...fmt, frames, s: out };
}
/** Loudest sample and RMS between two times (s), both channels. */
function level(w, a = 0, b = Infinity) {
  const f0 = Math.max(0, Math.floor(a * w.rate)), f1 = Math.min(w.frames, Math.floor(b * w.rate));
  let peak = 0, sum = 0, bad = 0;
  for (let f = f0; f < f1; f++) for (let c = 0; c < w.ch; c++) {
    const v = w.s[f * w.ch + c];
    if (!Number.isFinite(v)) { bad++; continue; }
    peak = Math.max(peak, Math.abs(v)); sum += v * v;
  }
  return { peak, rms: Math.sqrt(sum / Math.max(1, (f1 - f0) * w.ch)), bad };
}
const sha = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");
const loud = (l) => l.rms > 1e-4, quiet = (l) => l.peak < 1e-5;

try {
  // ---------- 1. Polyphony: 2,000 notes at once, all at full velocity ----------
  {
    const p = await project("Poly");
    await tg("midi-track", p, "Wall");
    const notes = Array.from({ length: 2000 }, (_, i) => ({ pitch: 24 + (i % 96), at: 0, length: 4, velocity: 127 }));
    await tg("midi", p, "Wall", "--at", "1", "--bars", "1", "--file", file("poly", notes));
    const [r, ms] = await timed(() => json("bounce", p, join(ROOT, "poly.wav"), "--tail", "0.5"));
    const w = readWav(join(ROOT, "poly.wav")), l = level(w);
    ok(`2,000 notes at once bounce (${ms} ms), every sample finite`, l.bad === 0 && Number.isFinite(r.lufs), `bad ${l.bad}, lufs ${r.lufs}`);
    ok(`…loud but no runaway: true peak ${r.truePeak} dBTP, the sum of 2,000 tones (no limiter, by design)`, Number.isFinite(r.truePeak) && r.truePeak < 80);
    ok("…and silence after the notes end", quiet(level(w, 2.05)), JSON.stringify(level(w, 2.05)));
  }

  // ---------- 2. Edges: pitch 0 and 127, notes a tick long, thousands of them ----------
  {
    const p = await project("Edges");
    await tg("midi-track", p, "Edges");
    const notes = Array.from({ length: 4000 }, (_, i) => ({ pitch: i % 2 ? 127 : 0, at: i * 0.001, length: 0.001, velocity: 1 + (i % 127) }));
    await tg("midi", p, "Edges", "--at", "1", "--bars", "2", "--file", file("edges", notes));
    const [, ms] = await timed(() => json("bounce", p, join(ROOT, "edges.wav"), "--tail", "0"));
    const w = readWav(join(ROOT, "edges.wav")), l = level(w);
    ok(`4,000 one-tick notes at pitch 0 and 127 bounce (${ms} ms), finite, not silent`, l.bad === 0 && l.peak > 0, JSON.stringify(l));
  }

  // ---------- 3. Many tracks, and every one as a stem ----------
  {
    const p = await project("Tracks");
    const T = 48;
    for (let t = 0; t < T; t++) {
      await tg("midi-track", p, `T${t}`);
      await tg("midi", p, `T${t}`, "--at", String(1 + (t % 4)), "--bars", "1", "--file", file(`t${t}`, Array.from({ length: 64 }, (_, i) => ({ pitch: 36 + t, at: i / 16, length: 1 / 32, velocity: 90 }))));
    }
    const [mix, ms] = await timed(() => json("bounce", p, join(ROOT, "tracks.wav"), "--tail", "0"));
    ok(`${T} MIDI tracks of 64 notes bounce (${ms} ms)`, Number.isFinite(mix.lufs), JSON.stringify(mix).slice(0, 120));
    const sdir = join(ROOT, "stems");
    const [st, ms2] = await timed(() => json("bounce", p, sdir, "--stems", "--tail", "0"));
    const wavs = readdirSync(sdir).filter((f) => f.endsWith(".wav"));
    const silent = wavs.filter((f) => /T\d+/.test(f) && quiet(level(readWav(join(sdir, f)))));
    ok(`…and as ${wavs.length} stems (${ms2} ms), none of the MIDI tracks' stems silent`, wavs.length >= T && silent.length === 0, `silent: ${silent.slice(0, 5).join(", ")}; ${JSON.stringify(st).slice(0, 80)}`);
    // Each track starts on its own bar (t % 4): its stem is silent before.
    const s5 = readWav(join(sdir, wavs.find((f) => / - T5\.wav$/.test(f))));
    ok("…a stem is silent before its clip and sounds in it (T5 on bar 2)", quiet(level(s5, 0, 1.95)) && loud(level(s5, 2, 2.5)), `${JSON.stringify(level(s5, 0, 1.95))} ${JSON.stringify(level(s5, 2, 2.5))}`);
  }

  // ---------- 4. Tempo extremes: the length follows the tempo ----------
  for (const bpm of [20, 300]) {
    const p = await project(`Tempo${bpm}`);
    const real = Number((await tg("tempo", p, String(bpm))).split(" ")[0]);
    await tg("midi-track", p, "Pulse");
    await tg("midi", p, "Pulse", "--at", "1", "--bars", "4", "--file", file(`tempo${bpm}`, Array.from({ length: 16 }, (_, i) => ({ pitch: "A3", at: i, length: 0.5 }))));
    const out = join(ROOT, `tempo${bpm}.wav`);
    const [, ms] = await timed(() => json("bounce", p, out, "--tail", "0"));
    const w = readWav(out), want = 16 * 60 / real;
    ok(`at ${real} BPM the 4 bars bounce to ${want.toFixed(2)} s (${(w.frames / w.rate).toFixed(2)} s, ${ms} ms)`, Math.abs(w.frames / w.rate - want) < 0.02);
    // Beat 2's note: sound in its first half, silence in its second.
    const beat = 60 / real;
    ok(`…each beat sounds for its first half and is silent for the second`, loud(level(w, beat + beat * 0.1, beat + beat * 0.4)) && quiet(level(w, beat + beat * 0.6, beat + beat * 0.9)));
  }

  // ---------- 5. A long song: 1,000 bars ----------
  {
    const p = await project("Long");
    await tg("tempo", p, "240");
    await tg("midi-track", p, "Long");
    await tg("midi", p, "Long", "--at", "1", "--bars", "1000", "--file", file("long", Array.from({ length: 1000 }, (_, i) => ({ pitch: 48 + (i % 24), at: i * 4, length: 1 }))));
    const [, ms] = await timed(() => json("bounce", p, join(ROOT, "long.wav"), "--tail", "0"));
    const w = readWav(join(ROOT, "long.wav"));
    ok(`1,000 bars (16 min 40 s at 240 BPM) bounce in ${ms} ms, ${(w.frames / w.rate / 60).toFixed(1)} min long`, Math.abs(w.frames / w.rate - 1000) < 0.1);
    ok("…bar 999 still sounds", loud(level(w, 998 * 1, 998 * 1 + 0.2)), JSON.stringify(level(w, 998, 998.2)));
  }

  // ---------- 6. The operators, heard: plays on loop passes, repeats ----------
  {
    const p = await project("Ops");
    await tg("midi-track", p, "First");
    await tg("midi-track", p, "Every2");
    await tg("midi-track", p, "Rolls");
    const one = (extra) => [{ pitch: "A3", at: 0, length: 1, ...extra }];
    const m1 = await tg("midi", p, "First", "--at", "1", "--bars", "8", "--loop", "4", "--file", file("first", one({ plays: "first" })));
    await tg("midi", p, "Every2", "--at", "1", "--bars", "8", "--loop", "4", "--file", file("every2", one({ plays: "2of2" })));
    await tg("midi-track", p, "Plain");
    await tg("midi", p, "Plain", "--at", "1", "--bars", "1", "--file", file("plain", one({ length: 2 })));
    const m3 = await tg("midi", p, "Rolls", "--at", "1", "--bars", "1", "--file", file("rolls", one({ repeats: 8, length: 2 })));
    const back = JSON.parse(await tg("notes", p, `#${m3.match(/#(\S+)/)[1]}`, "--json")).result;
    ok("an agent's repeats read back from the notes", back[0]?.repeats === 8, JSON.stringify(back[0]));
    void m1;
    const sdir = join(ROOT, "ops");
    await json("bounce", p, sdir, "--stems", "--tail", "0");
    const stem = (name) => readWav(join(sdir, readdirSync(sdir).find((f) => f.endsWith(` - ${name}.wav`))));
    const bar = 2; // 120 BPM, 4/4
    const passes = (w) => Array.from({ length: 8 }, (_, k) => loud(level(w, k * bar + 0.05, k * bar + 0.4)) ? 1 : 0).join("");
    ok("plays first: heard on the first loop pass only", passes(stem("First")) === "10000000", passes(stem("First")));
    ok("plays 2nd of every 2: heard on passes 2, 4, 6, 8", passes(stem("Every2")) === "01010101", passes(stem("Every2")));
    // 8 repeats in 2 beats (1 s): 8 hits of 1/8 s; each fades in and out (3 and 10 ms), so the level dips at the 7 joins.
    const dips = (w) => Array.from({ length: 7 }, (_, k) => { const b = (k + 1) * 0.125; return level(w, b - 0.001, b + 0.001).rms < 0.5 * level(w, b - 0.06, b - 0.03).rms ? 1 : 0; }).join("");
    ok("8 repeats in 2 beats: 8 hits, a dip at each of the 7 joins", dips(stem("Rolls")) === "1111111", dips(stem("Rolls")));
    ok("…and a plain note of the same length has none", dips(stem("Plain")) === "0000000", dips(stem("Plain")));
  }

  // ---------- 7. Chance: the same project bounces to the same file ----------
  {
    const p = await project("Chance");
    await tg("midi-track", p, "Dice");
    await tg("midi", p, "Dice", "--at", "1", "--bars", "8", "--file", file("dice", Array.from({ length: 128 }, (_, i) => ({ pitch: 40 + (i % 30), at: i / 4, length: 0.25, chance: 0.5, range: 60 }))));
    await json("bounce", p, join(ROOT, "dice1.wav"), "--tail", "0");
    await json("bounce", p, join(ROOT, "dice2.wav"), "--tail", "0");
    ok("chance and velocity range: two bounces of the same project are the same file", sha(join(ROOT, "dice1.wav")) === sha(join(ROOT, "dice2.wav")));
    const w = readWav(join(ROOT, "dice1.wav"));
    const slots = Array.from({ length: 128 }, (_, i) => loud(level(w, i * 0.125 + 0.01, i * 0.125 + 0.08)) ? 1 : 0);
    const played = slots.reduce((a, b) => a + b, 0);
    ok(`…about half the 50% notes play (${played} of 128)`, played > 40 && played < 88);
  }

  // ---------- 8. Aliases: 32 linked copies ----------
  {
    const p = await project("Alias");
    await tg("midi-track", p, "Riff");
    const ids = [];
    for (let k = 0; k < 32; k++) {
      const out = await tg("midi", p, "Riff", "--at", String(1 + k), "--bars", "1", ...(k === 0 ? ["--file", file("riff", Array.from({ length: 8 }, (_, i) => ({ pitch: 50 + i, at: i / 2, length: 0.25 })))] : []));
      ids.push(out.match(/#(\S+)/)[1]);
    }
    await tg("alias", p, ...ids.map((x) => `#${x}`));
    await tg("notes", p, `#${ids[17]}`, "--add", JSON.stringify([{ pitch: "C5", at: 3.5, length: 0.25 }]));
    const w = (await json("bounce", p, join(ROOT, "alias.wav"), "--tail", "0"), readWav(join(ROOT, "alias.wav")));
    const lastBeat = Array.from({ length: 32 }, (_, k) => loud(level(w, k * 2 + 1.76, k * 2 + 1.86)) ? 1 : 0).join("");
    ok("32 aliases: a note added to one is heard in all 32 bars", lastBeat === "1".repeat(32), lastBeat);
  }

  // ---------- 9. Nothing to hear ----------
  {
    const p = await project("Empty");
    await tg("midi-track", p, "Nothing");
    await tg("midi", p, "Nothing", "--at", "1", "--bars", "2");
    let r = null, err = "";
    try { r = await json("bounce", p, join(ROOT, "empty.wav"), "--to", "3"); } catch (e) { err = String(e.stderr ?? e.message).split("\n")[0]; }
    const l = r ? level(readWav(join(ROOT, "empty.wav"))) : null;
    ok("an empty MIDI clip bounces to silence, or says there's nothing to hear", (l && quiet(l)) || (/nothing|silen|no audio/i.test(err) && !/\n\s+at /.test(err)), err || JSON.stringify(l));
  }

  // ---------- 10. Ranges: random --from/--to, exact lengths ----------
  {
    const p = join(ROOT, "Long");
    let bad = "";
    for (let k = 0; k < 12 && !bad; k++) {
      const a = 1 + Math.floor(Math.random() * 900), b = a + 1 + Math.floor(Math.random() * 40);
      const out = join(ROOT, `range${k}.wav`);
      await json("bounce", p, out, "--from", String(a), "--to", String(b));
      const w = readWav(out), want = (b - a) * 1; // 240 BPM: a bar is 1 s
      if (Math.abs(w.frames / w.rate - want) > 0.01) bad = `bars ${a}-${b}: ${(w.frames / w.rate).toFixed(3)} s, not ${want}`;
      else if (level(w).bad) bad = `bars ${a}-${b}: not finite`;
      else if (!loud(level(w, 0, 0.2))) bad = `bars ${a}-${b}: no note at its start`;
    }
    ok("12 random ranges of the long song: exact lengths, finite, a note at each start", !bad, bad);
  }

  // ---------- 10b. No drift: 1,000 bars at an odd tempo, every note on its exact sample ----------
  {
    const p = await project("Drift");
    const real = Number((await tg("tempo", p, "143.7")).split(" ")[0]);
    await tg("midi-track", p, "Click");
    await tg("midi", p, "Click", "--at", "1", "--bars", "1000", "--file", file("drift", Array.from({ length: 1000 }, (_, i) => ({ pitch: 60, at: i * 4, length: 1 }))));
    await json("bounce", p, join(ROOT, "drift.wav"), "--tail", "0");
    const w = readWav(join(ROOT, "drift.wav")), bar = 48000 * 60 / real * 4;
    // The test tone starts at sin(0) = 0: its first sound is the sample after the note's.
    const first = (at) => { for (let f = Math.max(0, at - 2000); f < at + 2000; f++) if (Math.abs(w.s[f * w.ch]) > 1e-6) return f; return -1; };
    const off = [0, 1, 250, 500, 998, 999].map((k) => first(Math.round(k * bar)) - Math.round(k * bar));
    ok(`no drift at ${real} BPM over 1,000 bars: the file is ${w.frames} frames (${Math.round(1000 * bar)} due), each note on its sample (+1 for the tone's zero start)`,
      w.frames === Math.round(1000 * bar) && off.every((x) => x === 1), off.join(", "));
  }

  // ---------- 11. Bad requests ----------
  {
    const p = join(ROOT, "Long");
    let stack = "";
    for (const a of [["--from", "50", "--to", "10"], ["--from", "x"], ["--to", "-3"], ["--track", "No Such Track"], ["--tail", "nope"]]) {
      try { await tg("bounce", p, join(ROOT, "bad.wav"), ...a); } catch (e) { const s = String(e.stderr ?? ""); if (/\n\s+at .*:\d+:\d+/.test(s)) stack = `${a.join(" ")}: ${s.split("\n")[0]}`; }
    }
    ok("bad bounce requests fail with a message, not a stack trace", !stack, stack);
  }
} finally {
  if (KEEP) console.log(`kept: ${ROOT}`); else rmSync(ROOT, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Sample cutting for agents (Leo 2026-11-30, "do recs" 1-3 on the sample cutting page), on project folders made
// here, silent:
//
// 1. split --at with several bars, --every (Separate on Grid), --hits (Separate at Transients, each track's own
//    hits or --lead's on all), --add/--remove (hits fixed by hand), and `hits`;
// 2. trim (--start, --end, in and out, --slip), heal, cut (and --close), normalize (each and --loudest), reverse
//    (a new file, the audio backwards), consolidate (with togeda-render only: it bounces the track dry);
// 3. kit (pick 5): --hits slices a bar of drums into a sorted kit (Kick, Snare, Hat, Open Hat on General MIDI's
//    keys, alike hits one pad at their own velocities; drumSort.ts), --every keeps chops in order, no slicing a
//    named pad a clip (New Drum Kit); notes where the audio was and as long as their slices, the audio muted.
//    The sound itself, and `kit`'s check: on a Mac (bounce through AUSampler).
//
// togeda-render's onsets are stood in for when it isn't built (the frames where each hit starts).
//
//   node web/scripts/cutting-test.mjs
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "..", "..");
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-cutting-"));
let failures = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failures++; };
const built = (name) => (name === "togeda-render" && process.env.TOGEDA_RENDER) || ["build-bridge", "build"].map((d) => join(ROOT, d, name)).find((p) => existsSync(p));
const SR = 48000;

/** A 16-bit stereo WAV with a decaying burst at each time in `hits` (seconds), `amp` each, `seconds` long. */
function burstWav(path, seconds, hits, amp = 0.9) {
  const n = Math.round(seconds * SR), b = Buffer.alloc(44 + n * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(SR, 24); b.writeUInt32LE(SR * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  hits.forEach((t, j) => {
    const s0 = Math.round(t * SR), a = Array.isArray(amp) ? amp[j] : amp;
    for (let q = 0; q < 4800 && s0 + q < n; q++) { const v = Math.round(Math.sin(q * 0.2) * Math.exp(-q / 800) * a * 32767); b.writeInt16LE(v, 44 + (s0 + q) * 4); b.writeInt16LE(v, 46 + (s0 + q) * 4); }
  });
  writeFileSync(path, b);
}
/** A 16-bit stereo WAV of a bar of 8ths at 120 BPM made of plain DSP drums: K H S H K(soft) H S OH (as drum-sort-test). */
function drumsWav(path) {
  let seed = 7;
  const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32) * 2 - 1, step = SR / 4, n = step * 8, x = new Float32Array(n);
  const kick = (a) => { let ph = 0; return (i) => { const t = i / SR; ph += (2 * Math.PI * (50 + 90 * Math.exp(-t / 0.03))) / SR; return a * Math.sin(ph) * Math.exp(-t / 0.15); }; };
  const snare = (a) => { let lp = 0; return (i) => { const t = i / SR; lp += 0.45 * (rnd() - lp); return a * (0.7 * lp * Math.exp(-t / 0.07) + 0.4 * Math.sin(2 * Math.PI * 190 * t) * Math.exp(-t / 0.04)); }; };
  const hat = (a, tau) => { let p1 = 0, p2 = 0; return (i) => { const r = rnd(), d1 = r - p1, d2 = d1 - p2; p1 = r; p2 = d1; return a * 0.5 * d2 * Math.exp(-i / SR / tau); }; };
  [kick(0.9), hat(0.5, 0.02), snare(0.8), hat(0.35, 0.02), kick(0.45), hat(0.5, 0.02), snare(0.8), hat(0.5, 0.1)].forEach((g, j) => { for (let i = 0; i < step; i++) x[j * step + i] += g(i); });
  const b = Buffer.alloc(44 + n * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(SR, 24); b.writeUInt32LE(SR * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  for (let i = 0; i < n; i++) { const v = Math.max(-32768, Math.min(32767, Math.round(x[i] * 32767))); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(path, b);
}
/** A WAV's samples, left channel (16-bit PCM or 32-bit float). */
function samples(path) {
  const b = readFileSync(path);
  let o = 12, fmt = 1, bits = 16, ch = 2;
  while (o < b.length && b.toString("ascii", o, o + 4) !== "data") {
    if (b.toString("ascii", o, o + 4) === "fmt ") { fmt = b.readUInt16LE(o + 8); ch = b.readUInt16LE(o + 10); bits = b.readUInt16LE(o + 22); }
    o += 8 + b.readUInt32LE(o + 4);
  }
  const step = (bits / 8) * ch, n = Math.floor((b.length - o - 8) / step), out = new Float32Array(n);
  for (let i = 0; i < n; i++) out[i] = fmt === 3 ? b.readFloatLE(o + 8 + i * step) : b.readInt16LE(o + 8 + i * step) / 32768;
  return out;
}

try {
  const HITS = [0, 0.52, 1.03, 1.49], QUIET = [0.75]; // 120 BPM: a beat is 0.5 s; the quiet one is a ghost note
  burstWav(join(tmp, "kick.wav"), 2, [...HITS, ...QUIET], [0.9, 0.9, 0.9, 0.9, 0.02]);
  burstWav(join(tmp, "snare.wav"), 2, [0.5, 1.5]);
  drumsWav(join(tmp, "drums.wav"));
  const env = { TOGEDA_AGENT: "test", HOME: tmp };
  if (!built("togeda-render")) {
    const stub = join(tmp, "onsets-standin.mjs");
    const on = { "kick.wav": [...HITS, ...QUIET], "snare.wav": [0.5, 1.5], "drums.wav": [0, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75] };
    writeFileSync(stub, `#!/usr/bin/env node
const [cmd, file] = process.argv.slice(2);
if (cmd !== "onsets") { console.log('{"error":"stand-in"}'); process.exit(2); }
const on = ${JSON.stringify(on)};
const k = Object.keys(on).find((n) => file.endsWith(n.replace(".wav", "")) || file.endsWith(n)) ?? Object.keys(on).find((n) => file.includes(n.replace(".wav", "")));
console.log(JSON.stringify({ frames: ${2 * SR}, onsets: (on[k] ?? []).map((t) => Math.round(t * ${SR})).sort((a, b) => a - b) }));
`);
    chmodSync(stub, 0o755);
    env.TOGEDA_RENDER = stub;
  }
  const togeda = (...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "pipe"] }).trim();
  const tracks = (P) => JSON.parse(togeda("json", P)).tracks;
  const named = (P, n) => tracks(P).find((t) => t.name === n);
  const starts = (P, n) => named(P, n).clips.map((c) => c.at).sort().join(" ");

  // ---------- 1. Separate ----------
  const P = join(tmp, "Cut");
  togeda("new", P, "--name", "Cut");
  togeda("import", P, join(tmp, "kick.wav"));
  togeda("import", P, join(tmp, "snare.wav"));

  const hl = togeda("hits", P, "kick");
  ok(/kick: 4 hits/.test(hl) && /0\.5[12]\d s/.test(hl) && hl.includes("0.000 s"), `hits lists kick's 4 loud hits, the one on its start too (${hl.split("\n")[0]})`);
  ok(/kick: 5 hits/.test(togeda("hits", P, "kick", "--sensitivity", "100")), "hits --sensitivity 100 takes the ghost note in too");

  let r = togeda("split", P, "kick", "--hits");
  ok(/separated 1 clip into 4 at 3 hits/.test(r), `split --hits cuts at kick's own hits, not at its start (${r.split(":")[0]})`);
  const kicks = () => named(P, "kick").clips;
  ok(kicks().length === 4 && Math.abs(kicks().reduce((n, c) => n + c.seconds, 0) - 2) < 0.001, "the pieces keep all the audio, nothing moved");
  ok(/healed into 1 clip/.test(togeda("heal", P, "kick")) && kicks().length === 1, "heal joins the pieces again");

  r = togeda("split", P, "kick", "snare", "--hits", "--lead", "snare");
  ok(/into 6 at 2 hits of snare, the same places on each track/.test(r) && kicks().length === 3 && named(P, "snare").clips.length === 3 && starts(P, "kick") === starts(P, "snare"), `split --hits --lead cuts both tracks at the snare's hits (${starts(P, "kick")})`);
  togeda("heal", P, "kick", "snare");

  r = togeda("split", P, "kick", "--hits", "--remove", "1.2.1", "--add", "1.2.3");
  const ks = starts(P, "kick");
  ok(kicks().length === 4 && !ks.includes("1.2.1") && /1\.2\.3/.test(togeda("info", P)) !== null, `split --hits --remove/--add fixes the hits by hand (${ks})`);
  togeda("heal", P, "kick");

  r = togeda("split", P, "kick", "--every", "1/8");
  ok(kicks().length === 8 && starts(P, "kick") === "1.1.1 1.1.3 1.2.1 1.2.3 1.3.1 1.3.3 1.4.1 1.4.3", `split --every 1/8 cuts on the grid (${starts(P, "kick")})`);
  togeda("heal", P, "kick");
  togeda("split", P, "kick", "--every", "beat", "--from", "1.2", "--to", "1.4");
  ok(kicks().length === 4 && starts(P, "kick") === "1.1.1 1.2.1 1.3.1 1.4.1", `--from/--to cuts from the range's start to its end only (${starts(P, "kick")})`);
  togeda("heal", P, "kick");
  togeda("split", P, "kick", "--at", "1.2,1.4");
  ok(starts(P, "kick") === "1.1.1 1.2.1 1.4.1", "split --at takes several bars");
  togeda("heal", P, "kick");
  const quant = togeda("quantize-audio", P, "kick", "--grid", "1/8", "--remove", "1.2.1");
  ok(/quantized 2 hits of/.test(quant), `quantize-audio --remove leaves a hit out (${quant.split(" (")[0]})`);

  // ---------- 2. The small edits ----------
  const Q = join(tmp, "Small");
  togeda("new", Q, "--name", "Small");
  togeda("import", Q, join(tmp, "kick.wav"));
  const one = () => named(Q, "kick").clips[0];
  togeda("trim", Q, `#${one().id}`, "--start", "1.2", "--end", "1.4");
  ok(one().at === "1.2.1" && one().to === "1.4.1" && one().seconds === 1, `trim --start/--end trims both edges (${one().at} to ${one().to})`);
  togeda("trim", Q, `#${one().id}`, "--start", "1.1");
  ok(one().at === "1.1.1" && one().seconds === 1.5, "trim --start outward brings the audio back");
  togeda("trim", Q, `#${one().id}`, "--end", "3");
  ok(one().seconds === 2, "trim --end can't reach past the file's end");
  const sl = togeda("trim", Q, `#${one().id}`, "--start", "1.2", "--slip", "100");
  ok(/audio later by 100\.0 ms/.test(sl) && one().at === "1.2.1", `trim --slip moves the audio inside, edges stay (${sl})`);

  togeda("trim", Q, `#${one().id}`, "--start", "1.1", "--slip", "-100");
  togeda("cut", Q, "kick", "--from", "1.2", "--to", "1.3");
  ok(starts(Q, "kick") === "1.1.1 1.3.1", "cut clears the range on that track only");
  togeda("cut", Q, "kick", "--from", "1.2", "--to", "1.3", "--close");
  ok(starts(Q, "kick") === "1.1.1 1.2.1", "cut --close moves the later clips up");

  const N = join(tmp, "Norm");
  togeda("new", N, "--name", "Norm");
  togeda("import", N, join(tmp, "kick.wav"));
  togeda("split", N, "kick", "--at", "1.2.3"); // the second piece holds the quiet ghost note and two loud hits
  const nm = togeda("normalize", N, "kick", "--peak", "-3");
  const want = -3 - 20 * Math.log10(0.9);
  ok(named(N, "kick").clips.every((c) => Math.abs(c.gainDb - want) < 0.25), `normalize brings each clip to -3 dBFS (${nm.split("\n")[0]})`);
  togeda("gain", N, `#${named(N, "kick").clips[1].id}`, "-6");
  const gap = named(N, "kick").clips[0].gainDb + 6;
  togeda("normalize", N, "kick", "--peak", "-1", "--loudest");
  const g = named(N, "kick").clips.map((c) => c.gainDb);
  ok(Math.abs(g[0] - (-1 - 20 * Math.log10(0.9))) < 0.25 && Math.abs(g[0] - g[1] - gap) < 0.15, `normalize --loudest keeps their balance (${g.join(", ")} dB)`);

  const R = join(tmp, "Rev");
  togeda("new", R, "--name", "Rev");
  togeda("import", R, join(tmp, "snare.wav"));
  const rv = togeda("reverse", R, "snare");
  const files = readdirSync(join(R, "Audio Files"));
  const back = files.find((f) => /Reversed/.test(f));
  ok(/reversed 1 clip/.test(rv) && !!back, `reverse writes a reversed file (${back})`);
  if (back) {
    const a = samples(join(tmp, "snare.wav")), b = samples(join(R, "Audio Files", back));
    let worst = 0;
    for (let i = 0; i < a.length; i++) worst = Math.max(worst, Math.abs(a[i] - b[a.length - 1 - i]));
    ok(b.length === a.length && worst < 1e-4, `its samples are the original backwards (largest gap ${worst.toExponential(1)})`);
  }

  if (built("togeda-render")) {
    togeda("split", R, "snare", "--at", "1.3");
    const cn = togeda("consolidate", R, "snare");
    ok(/2 clips from 1\.1\.1 to 2\.1\.1/.test(cn) && named(R, "snare").clips.length === 1, `consolidate makes one clip of the track (${cn})`);
  } else console.log("skip: consolidate (togeda-render isn't built)");

  // ---------- 3. Drum kits (pick 5): Slice to MIDI Track and New Drum Kit ----------
  const K = join(tmp, "Kit");
  togeda("new", K, "--name", "Kit");
  togeda("import", K, join(tmp, "kick.wav"));
  togeda("import", K, join(tmp, "snare.wav"));
  togeda("import", K, join(tmp, "drums.wav"));
  // At the hits a drum kit: named, on General MIDI's keys, alike hits one pad at their own velocities (drumSort.ts).
  const kd = togeda("kit", K, "drums", "--hits");
  const kj = JSON.parse(togeda("json", K)), kitTrack = kj.tracks.find((t) => t.name === "drums Kit");
  ok(/drums Kit: 4 pads \(Kick, Snare, Hat, Open Hat\) in AUSampler on keys 36, 38, 42, 46, 8 notes/.test(kd) && !!kitTrack?.midi, `kit --hits sorts a bar of drums into 4 named pads on a new MIDI track (${kd.split("\n")[0]})`);
  ok(kj.tracks.find((t) => t.name === "drums").clips.every((c) => c.muted), "the sliced audio is muted");
  const pads = readdirSync(join(K, "Audio Files")).filter((n) => /^drums (Kick|Snare|Hat|Open Hat)\.wav$/.test(n));
  ok(pads.length === 4, `each pad is a WAV in Audio Files, named by its sound (${pads.join(", ")})`);
  const head = readFileSync(join(K, "Audio Files", pads[0]));
  ok(head.readUInt16LE(20) === 1 && head.readUInt16LE(34) === 24, "pads are 24-bit PCM (AUSampler streams 32-bit float files with gaps)");
  const dn = JSON.parse(togeda("notes", K, "drums Kit")).sort((x, y) => x.at - y.at);
  ok(dn.map((n) => n.note).join() === "36,42,38,42,36,42,38,46" && dn.every((n, i) => Math.abs(n.at - Math.max(0, i * 0.5 - 0.004)) < 0.01), `the MIDI clip plays each hit's pad where it was (${dn.map((n) => `${n.note}@${n.at}`).join(" ")})`);
  ok(dn[0].velocity === 127 && dn[4].velocity < 100 && dn[4].velocity > 80 && dn[3].velocity < dn[1].velocity, `soft hits play their pad softer (kicks ${dn[0].velocity} and ${dn[4].velocity}, hats ${dn[1].velocity} and ${dn[3].velocity})`);
  ok(dn.every((n, i) => Math.abs(n.length - ((i < 7 ? (i + 1) * 0.5 - 0.004 : 4) - Math.max(0, i * 0.5 - 0.004))) < 0.02), `each note lasts as long as its slice (${dn.map((n) => n.length).join(", ")} beats)`);
  const fx = togeda("fx", K, "drums Kit");
  ok(/^1 AUSampler/.test(fx), `AUSampler is the kit's instrument (${fx})`);
  // On the grid the chops stay in order from key 36 (an MPC's), named Slice 01 on.
  const kt = togeda("kit", K, "kick", "--every", "beat", "--no-check");
  ok(/kick Kit: 4 pads in AUSampler on keys 36-39, 4 notes/.test(kt), `kit --every keeps the chops in order (${kt.split("\n")[0]})`);
  const kn = JSON.parse(togeda("notes", K, "kick Kit")).sort((x, y) => x.at - y.at);
  ok(kn.every((n, i) => n.note === 36 + i && n.velocity === 127 && Math.abs(n.at - i) < 0.01) && readdirSync(join(K, "Audio Files")).filter((n) => /^kick Slice 0[1-4]\.wav$/.test(n)).length === 4, `chop n plays on key 36 + n where it was (${kn.map((n) => `${n.note}@${n.at}`).join(" ")})`);
  togeda("split", K, "snare", "--at", "1.3");
  const dk = togeda("kit", K, "snare");
  ok(/snare Kit: 2 pads \(Perc ×2\) in AUSampler on keys 54, 56, 2 notes/.test(dk), `kit with no slicing makes a named pad of each clip (New Drum Kit: ${dk.split("\n")[0]})`);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

// Tempo guesses for warping (src/arrange/tempo.ts): file names, ACID chunks
// and loop lengths, on made-up drum loops, one-shots, pads and noise.
// Usage: node web/scripts/tempo-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/tempo.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "tempo.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.tempo-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { bpmFromName, bpmFromAcid, bpmFromAcidFile, bpmFromLoop, guessTempo, settleBeats } = await import(tmp.href);
rmSync(tmp);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};

const RATE = 48000;
let seed = 1;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;

/** A drum loop: kick on 1 and 3, snare on 2 and 4, hats on eighths (or sixteenths). */
function loop(bpm, bars, { sixteenths = false, extra = 0, swing = 0, hats = 0.25 } = {}) {
  const beat = (60 / bpm) * RATE, frames = Math.round(bars * 4 * beat) + extra;
  const x = new Float32Array(frames);
  const hit = (at, len, f) => { for (let i = 0; i < len && at + i < frames; i++) x[at + i] += f(i); };
  for (let b = 0; b < bars * 4; b++) {
    const at = Math.round(b * beat);
    if (b % 2 === 0) hit(at, 9000, (i) => 0.9 * Math.sin((2 * Math.PI * 55 * i) / RATE) * Math.exp(-i / 2500));
    else hit(at, 6000, (i) => 0.6 * rnd() * Math.exp(-i / 1500));
    const subs = sixteenths ? 4 : 2;
    for (let s = 0; s < subs; s++) {
      const off = Math.round(at + (s * beat) / subs + (s % 2 ? swing * beat / subs : 0));
      if (hats) hit(off, 1500, (i) => hats * rnd() * Math.exp(-i / 300));
    }
  }
  return x;
}
const guess = (x) => bpmFromLoop([x], x.length, RATE);

ok("4 bars at 92", guess(loop(92, 4)) === 92, String(guess(loop(92, 4))));
ok("2 bars at 140", guess(loop(140, 2)) === 140, String(guess(loop(140, 2))));
ok("1 bar at 120", guess(loop(120, 1)) === 120, String(guess(loop(120, 1))));
ok("8 bars at 87.5 keeps the fraction", guess(loop(87.5, 8)) === 87.5, String(guess(loop(87.5, 8))));
ok("2 bars at 100 with swing", guess(loop(100, 2, { swing: 0.3 })) === 100, String(guess(loop(100, 2, { swing: 0.3 }))));
// A drum pattern repeats every two beats, so half the tempo fits too (test rerun 2026-10-27: 120 read as 60).
ok("4 bars at 120 with sixteenth hats", guess(loop(120, 4, { sixteenths: true })) === 120, String(guess(loop(120, 4, { sixteenths: true }))));
for (const bpm of [100, 120, 128, 140]) {
  const x = loop(bpm, 4, { hats: 0 });
  ok(`4 bars at ${bpm}, kick and snare only`, guess(x) === bpm, String(guess(x)));
}
// Five evenly spaced beats in 2.5 s: 120 BPM (every beat count from 2 to 64 is tried, not only the usual meters).
{
  const frames = Math.round(2.5 * RATE), five = new Float32Array(frames);
  for (let b = 0; b < 5; b++) for (let i = 0, at = Math.round(b * 0.5 * RATE); i < 9000 && at + i < frames; i++) five[at + i] += 0.9 * Math.sin((2 * Math.PI * 55 * i) / RATE) * Math.exp(-i / 2500);
  ok("five beats in 2.5 s are 120 BPM", guess(five) === 120, String(guess(five)));
}
const dnb = guess(loop(174, 8, { sixteenths: true }));
ok("8 bars at 174 (or its half time)", dnb === 174 || dnb === 87, String(dnb));
ok("MP3 padding: 4 bars at 92 plus 1105 frames", guess(loop(92, 4, { extra: 1105 })) === 92, String(guess(loop(92, 4, { extra: 1105 }))));

const oneShot = new Float32Array(RATE * 1.5).map((_, i) => 0.9 * Math.sin((2 * Math.PI * 55 * i) / RATE) * Math.exp(-i / 4000));
ok("a one-shot has no tempo", guess(oneShot) === null, String(guess(oneShot)));
const pad = new Float32Array(RATE * 8).map((_, i) => 0.3 * Math.sin((2 * Math.PI * 220 * i) / RATE) * (0.8 + 0.2 * Math.sin(i / 30000)));
ok("a pad has no tempo", guess(pad) === null, String(guess(pad)));
const scattered = new Float32Array(Math.round(RATE * 9.3));
for (let k = 0; k < 14; k++) {
  const at = Math.floor(((rnd() + 1) / 2) * (scattered.length - 5000));
  for (let i = 0; i < 4000; i++) scattered[at + i] += 0.5 * rnd() * Math.exp(-i / 800);
}
ok("scattered hits have no tempo", guess(scattered) === null, String(guess(scattered)));
// Steady sounds have no pulse (test 2026-10-28 E4: a 1 kHz sine came in warped at 72 BPM).
for (const secs of [2, 5, 10, 30]) {
  const sine = new Float32Array(RATE * secs).map((_, i) => 0.5 * Math.sin((2 * Math.PI * 1000 * i) / RATE));
  ok(`a ${secs} s 1 kHz sine has no tempo`, guess(sine) === null, String(guess(sine)));
  const tone = new Float32Array(RATE * secs).map((_, i) => 0.5 * Math.sin((2 * Math.PI * 441 * i) / RATE));
  ok(`a ${secs} s 441 Hz tone has no tempo`, guess(tone) === null, String(guess(tone)));
  for (let k = 0; k < 5; k++) {
    const noise = new Float32Array(RATE * secs).map(() => 0.3 * rnd());
    ok(`${secs} s of white noise has no tempo (${k + 1})`, guess(noise) === null, String(guess(noise)));
  }
}
const long = loop(120, 20);
ok("over 30 s is not a loop", guess(long) === null);

ok("name: Drum Loop 92bpm", bpmFromName("Drum Loop 92bpm.wav") === 92);
ok("name: 128 BPM Keys", bpmFromName("128 BPM Keys") === 128);
ok("name: bass_bpm_120", bpmFromName("bass_bpm_120") === 120);
ok("name: Groove_87.5_BPM", bpmFromName("Groove_87.5_BPM") === 87.5);
ok("name: no tempo in Kick 01", bpmFromName("Kick 01") === null);
ok("name: 2024 bpmless", bpmFromName("Mix 2024 final") === null);

function wav(acid) {
  const chunks = [["fmt ", new Uint8Array(16)], ["data", new Uint8Array(8)]];
  if (acid) chunks.push(["acid", acid]);
  const size = 12 + chunks.reduce((n, [, b]) => n + 8 + b.length, 0);
  const buf = new ArrayBuffer(size), v = new DataView(buf), u = new Uint8Array(buf);
  const tag = (at, s) => [...s].forEach((c, i) => v.setUint8(at + i, c.charCodeAt(0)));
  tag(0, "RIFF"); v.setUint32(4, size - 8, true); tag(8, "WAVE");
  let at = 12;
  for (const [id, b] of chunks) { tag(at, id); v.setUint32(at + 4, b.length, true); u.set(b, at + 8); at += 8 + b.length; }
  return buf;
}
const acid = (flags, bpm) => { const b = new Uint8Array(24), v = new DataView(b.buffer); v.setUint32(0, flags, true); v.setFloat32(20, bpm, true); return b; };
ok("ACID chunk tempo", bpmFromAcid(wav(acid(0, 96))) === 96);
ok("ACID one-shot has no tempo", bpmFromAcid(wav(acid(1, 96))) === null);
ok("ACID tempo from a file, reading only its headers", (await bpmFromAcidFile(new Blob([wav(acid(0, 96))]))) === 96 && (await bpmFromAcidFile(new Blob([wav(acid(1, 96))]))) === null);
ok("no ACID chunk", bpmFromAcid(wav(null)) === null);

const x = loop(92, 4);
ok("guess: the name wins", guessTempo("Loop 100bpm", [x], x.length, RATE, 96)?.bpm === 100);
ok("guess: then the ACID chunk", guessTempo("Loop", [x], x.length, RATE, 96)?.from === "file");
ok("guess: then the length", guessTempo("Loop", [x], x.length, RATE)?.bpm === 92);

// Auto-Warp's beats: octaves toward the song's tempo, whole BPMs (gap plan step 5).
const grid = (bpm, n, from = 0) => Array.from({ length: n }, (_, i) => Math.round(from + (i * 60 * RATE) / bpm));
const kick = settleBeats({ beats: grid(199.34, 64, 1000), bpm: 199.34, downbeat: 3 }, 100);
ok("a kick read at 199 BPM in a 100 BPM song is 100 BPM, every other beat", kick.bpm === 100 && kick.beats.length === 32 && kick.beats[kick.downbeat] === grid(199.34, 64, 1000)[3], JSON.stringify([kick.bpm, kick.beats.length, kick.downbeat]));
ok("in a 120 BPM song too (100 is nearer 120 than 199)", settleBeats({ beats: grid(199.34, 64), bpm: 199.34, downbeat: 0 }, 120).bpm === 100);
const slow = settleBeats({ beats: grid(60, 20), bpm: 60, downbeat: 1 }, 120);
ok("half time is doubled, with a beat between each", slow.bpm === 120 && slow.beats.length === 39 && slow.downbeat === 2 && slow.beats[1] === 24000, JSON.stringify([slow.bpm, slow.beats.length, slow.downbeat]));
ok("119.84 is 120", settleBeats({ beats: grid(119.84, 32), bpm: 119.84, downbeat: 0 }, 120).bpm === 120);
ok("a found 97.4 is 97: found tempos are whole", settleBeats({ beats: grid(97.4, 32), bpm: 97.4, downbeat: 0 }, 100).bpm === 97);
ok("150 in a 100 song stays 150: a real tempo isn't folded", settleBeats({ beats: grid(150, 32), bpm: 150, downbeat: 0 }, 100).bpm === 150);

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("tempo-test passed");

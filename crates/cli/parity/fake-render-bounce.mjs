// The render half of fake-render.sh: `togeda-render <song.esn1> <sources.tsv> <frames> <out.wav|-> [--from n] [--stem t=out.wav]... [--heard]`.
// It writes a small made-up WAV for the mix and each stem (same bytes for the same arguments), answers one JSON line per
// file as togeda-render does, and, when FAKE_RENDER_DUMP names a folder, keeps what it was given (the snapshot, the
// sources, the arguments) so the parity run can compare what the Node and Rust CLIs hand to the tool.
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";

import { copyFileSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [snap, tsv, framesArg, mix, ...rest] = process.argv.slice(2);
const dump = process.env.FAKE_RENDER_DUMP;
if (dump) {
  mkdirSync(dump, { recursive: true });
  const n = readdirSync(dump).filter((f) => f.endsWith(".esn1")).length;
  copyFileSync(snap, join(dump, `${n}.esn1`));
  copyFileSync(tsv, join(dump, `${n}.tsv`));
  writeFileSync(join(dump, `${n}.args`), [framesArg, mix, ...rest].join("\n"));
}
// The print calls of a bounce with plug-ins: `--order` (what FAKE_RENDER_ORDER says), `--print-inputs a,b <dir>` and
// `--print-input -1 <file>` (a made-up input a track, planar f32, the MIDI track's with a few notes), and a mix that is
// given `--prints <dir>` (it keeps a hash of every print it was given and plays them).
if (rest.includes("--order")) { console.log(process.env.FAKE_RENDER_ORDER ?? '{"order":[],"levels":[]}'); process.exit(0); }
const at0 = Number(rest[rest.indexOf("--from") + 1] ?? 0);
const input = (i, n) => { const b = Buffer.alloc(n * 8), hz = 100 * (i + 3); for (let k = 0; k < n; k++) { const v = Math.sin((2 * Math.PI * hz * (k + at0)) / 48000) * 0.5; b.writeFloatLE(v, k * 4); b.writeFloatLE(v * 0.8, (n + k) * 4); } return b; };
if (rest.includes("--print-inputs")) {
  const at = rest.indexOf("--print-inputs"), dir = rest[at + 2];
  for (const x of rest[at + 1].split(",")) { writeFileSync(join(dir, `in${x}.f32`), input(Number(x), Number(framesArg))); if (process.env.FAKE_RENDER_EVENTS === x) { const e = Buffer.alloc(24); [[0, 144, 60, 100], [30000, 128, 60, 0], [5000, 144, 64, 90]].forEach(([f, s, d1, d2], k) => { e.writeInt32LE(f, k * 8); e[k * 8 + 4] = s; e[k * 8 + 5] = d1; e[k * 8 + 6] = d2; }); writeFileSync(join(dir, `ev${x}.bin`), e); } }
  process.exit(0);
}
if (rest.includes("--print-input")) { const at = rest.indexOf("--print-input"); writeFileSync(rest[at + 2], input(Number(rest[at + 1]), Number(framesArg))); process.exit(0); }
let from = 0, prints = null; const stems = [];
for (let i = 0; i < rest.length; i++) {
  if (rest[i] === "--prints") prints = rest[++i];
  else if (rest[i] === "--from") from = Number(rest[++i]);
  else if (rest[i] === "--stem") { const v = rest[++i], k = v.indexOf("="); stems.push([Number(v.slice(0, k)), v.slice(k + 1)]); }
}
const frames = Number(framesArg);
// What it was given to play: each print's name, size and hash (kept beside the call, FAKE_RENDER_DUMP).
let printSum = 0;
if (prints) {
  const lines = readdirSync(prints).filter((f) => f.endsWith(".f32")).sort().map((f) => { const b = readFileSync(join(prints, f)); printSum += b.length % 997; return `${f} ${b.length} ${createHash("sha256").update(b).digest("hex")}`; });
  if (dump) writeFileSync(join(dump, `${readdirSync(dump).filter((f) => f.endsWith(".esn1")).length - 1}.prints`), lines.join("\n") + "\n");

let from = 0; const stems = []; const analyze = rest.includes("--analyze"); const secs = [];
for (let i = 0; i < rest.length; i++) {
  if (rest[i] === "--from") from = Number(rest[++i]);
  else if (rest[i] === "--section") { const [a, z, ...nm] = rest[++i].split(":"); secs.push([Number(a), Number(z), nm.join(":")]); }
  else if (rest[i] === "--stem") { const v = rest[++i], k = v.indexOf("="); stems.push([Number(v.slice(0, k)), v.slice(k + 1)]); }
}
const frames = Number(framesArg);
if (analyze) {
  // `--analyze`: one made-up reading of the project's mix, varying with the snapshot's bytes so two states of a project differ.
  const bytes = readFileSync(snap); let h = 7; for (const b of bytes) h = (h * 31 + b) % 100003;
  const x = (k, m = 100) => ((h * (k + 3)) % m) / 10;
  const lufs = Math.round((-24 + x(1) * 0.8) * 10) / 10;
  const num1 = (v) => (v === null ? "null" : String(Math.round(v * 10) / 10));
  const section = ([a, z, nm], i) => `{"name":${JSON.stringify(nm)},"start":${a},"end":${z},"lufs":${num1(lufs + i - 1)},"peak":${num1(-6 - i)}}`;
  const tracks = [0, 1, 2].map((t) => `{"track":${t},"lufs":${t === 2 ? "null" : num1(lufs - 3 - t * 2 + x(t + 4) * 0.1)},"peak":${num1(-8 - t)},"energyPercent":${num1(50 - t * 15 + x(t + 9) * 0.2)}}`);
  const bands = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000].map((hz, i) => `{"hz":${hz},"db":${num1(-30 + i * 2 + x(i + 2) * 0.3)}}`);
  console.log(`{"from":${from},"frames":${frames},"seconds":${Math.round((frames / 48000) * 1000) / 1000},"lufs":${num1(lufs)},"range":${num1(6 + x(2) * 0.1)},"truePeak":${num1(-2.5 - x(3) * 0.1)},"samplePeak":${num1(-2.9)},"clippedSamples":0,"balance":{"lowPercent":${num1(30 + x(5) * 0.2)},"midPercent":${num1(50)},"highPercent":${num1(20 - x(5) * 0.2)}},"mono":{"correlation":${(0.8 - x(6) * 0.01).toFixed(2)},"lufs":${num1(lufs - 0.8)},"dropLu":0.8},"silent":${frames > 96000 ? "[[48000,72000]]" : "[]"},"sections":[${secs.map(section).join(",")}],"tracks":[${tracks.join(",")}],"missing":[],"bands":[${bands.join(",")}],"dynamics":{"crestDb":${num1(11 + x(7) * 0.1)},"punchDb":${num1(4)},"transientsPerSecond":${num1(3.5)}},"tempo":{"bpm":120,"confidence":${num1(3.1)}},"key":{"name":"A minor","confidence":0.4}}`);
  process.exit(0);
}
function wav(path, track) {
  // 16-bit stereo, a quiet sine whose pitch follows the track and whose length is the asked frames (capped at 10 s).
  const n = Math.min(frames, 480000), b = Buffer.alloc(44 + n * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(192000, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  const hz = 110 * (track + 2) + (prints ? 7 : 0);
  for (let i = 0; i < n; i++) { const v = Math.round(Math.sin((2 * Math.PI * hz * (i + from)) / 48000) * 6000); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(path, b);
}
const row = (track, file) => JSON.stringify({ track, file, channels: 2, from, frames, seconds: Math.round((frames / 48000) * 1000) / 1000, lufs: -18.3, truePeak: -3.1, samplePeak: -3.4, missing: [] });
if (mix !== "-") { wav(mix, -1); console.log(row(-1, mix)); }
for (const [t, f] of stems) { wav(f, t); console.log(row(t, f)); }

// The render half of fake-render.sh: `togeda-render <song.esn1> <sources.tsv> <frames> <out.wav|-> [--from n] [--stem t=out.wav]... [--heard]`.
// It writes a small made-up WAV for the mix and each stem (same bytes for the same arguments), answers one JSON line per
// file as togeda-render does, and, when FAKE_RENDER_DUMP names a folder, keeps what it was given (the snapshot, the
// sources, the arguments) so the parity run can compare what the Node and Rust CLIs hand to the tool.
import { copyFileSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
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
let from = 0; const stems = [];
for (let i = 0; i < rest.length; i++) {
  if (rest[i] === "--from") from = Number(rest[++i]);
  else if (rest[i] === "--stem") { const v = rest[++i], k = v.indexOf("="); stems.push([Number(v.slice(0, k)), v.slice(k + 1)]); }
}
const frames = Number(framesArg);
function wav(path, track) {
  // 16-bit stereo, a quiet sine whose pitch follows the track and whose length is the asked frames (capped at 10 s).
  const n = Math.min(frames, 480000), b = Buffer.alloc(44 + n * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(192000, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  const hz = 110 * (track + 2);
  for (let i = 0; i < n; i++) { const v = Math.round(Math.sin((2 * Math.PI * hz * (i + from)) / 48000) * 6000); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(path, b);
}
const row = (track, file) => JSON.stringify({ track, file, channels: 2, from, frames, seconds: Math.round((frames / 48000) * 1000) / 1000, lufs: -18.3, truePeak: -3.1, samplePeak: -3.4, missing: [] });
if (mix !== "-") { wav(mix, -1); console.log(row(-1, mix)); }
for (const [t, f] of stems) { wav(f, t); console.log(row(t, f)); }

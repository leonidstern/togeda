// `togeda-render decode <file> <out.f32>` of fake-render.sh: a made-up mono 48 kHz sine, a second long, planar float32,
// its pitch from the file's size; answers {frames, channels} as the tool does.
import { readFileSync, writeFileSync } from "node:fs";
const [file, out] = process.argv.slice(2);
const hz = 100 + (readFileSync(file).length % 400), n = 48000, f = new Float32Array(n);
for (let i = 0; i < n; i++) f[i] = Math.sin((2 * Math.PI * hz * i) / 48000) * 0.25;
writeFileSync(out, Buffer.from(f.buffer));
console.log(JSON.stringify({ frames: n, channels: 1 }));

// `togeda-render decode <file> <out.f32>` of fake-render.sh: a made-up decode that follows the file's size and bytes (the same
// file, the same samples). Writes planar 32-bit float stereo and answers {"frames","channels"} like the real tool.
import { readFileSync, statSync, writeFileSync } from "node:fs";

const [file, out] = process.argv.slice(2);
const size = statSync(file).size;
const frames = Math.max(1, Math.min(Math.floor((size - 44) / 4), 480000));
let h = 11; for (const b of readFileSync(file).subarray(0, 4096)) h = (h * 31 + b) % 9973;
const buf = new Float32Array(frames * 2);
for (let c = 0; c < 2; c++) for (let i = 0; i < frames; i++) buf[c * frames + i] = Math.fround(0.3 * Math.sin((i * (h % 50 + 20 + c)) / 400) * (1 - (i % 24000) / 30000));
writeFileSync(out, Buffer.from(buf.buffer));
console.log(JSON.stringify({ frames, channels: 2, rate: 48000 }));

// `togeda-render decode <file> <out.f32>` of fake-render.sh: a made-up mono 48 kHz sine, a second long, planar float32,
// its pitch from the file's size; answers {frames, channels} as the tool does.
import { readFileSync, writeFileSync } from "node:fs";
const [file, out] = process.argv.slice(2);
const hz = 100 + (readFileSync(file).length % 400), n = 48000, f = new Float32Array(n);
for (let i = 0; i < n; i++) f[i] = Math.sin((2 * Math.PI * hz * i) / 48000) * 0.25;
writeFileSync(out, Buffer.from(f.buffer));
console.log(JSON.stringify({ frames: n, channels: 1 }));

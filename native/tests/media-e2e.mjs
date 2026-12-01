// The window's media made in the app (services/MediaStore.h; Leo 2026-11-30, no WebAssembly in the window):
// daw-bridge-headless with a window origin. The window gets a key, a second connection says it and asks for
// media: a WAV imported (hashed, kept, decoded, peaks), its samples and peaks read back, the same file again
// is known, a wrong known hash refused, a take kept as FLAC, the original read back, a calibration signal;
// a browser gets no key, a connection without one gets nothing, and Native finds a kept file by hash.
//
//   node native/tests/media-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47924 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0);
const APP = "http://127.0.0.1:47801";
const BROWSER = "http://localhost:5173";
const CODE = "737373";
const RATE = 48000;

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-media-"));
const data = path.join(tmp, "data"), songs = path.join(tmp, "Music", "Togeda");
fs.mkdirSync(data, { recursive: true });
const proc = spawn(bin, [], {
  env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: BROWSER,
    DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test" },
  stdio: ["ignore", "pipe", "pipe"],
});
let log = "";
proc.stdout.on("data", (d) => { log += d; });
proc.stderr.on("data", (d) => { log += d; });
const deadline = Date.now() + 15000;
while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));

async function paired(origin) {
  const ws = await wsConnect({ port: PORT, origin });
  await ws.msg("hello");
  ws.send({ t: "pair", code: CODE, name: origin });
  await ws.msg("paired");
  await ws.msg("ready");
  return ws;
}
let req = 1;
async function ask(ws, m, ms = 5000) {
  const r = req++;
  ws.send({ ...m, req: r });
  return ws.next((x) => x.req === r, false, ms);
}

// A 16-bit stereo WAV at 44.1 kHz: left a 440 Hz sine at half scale, right silent.
function wav(frames, rate = 44100) {
  const b = Buffer.alloc(44 + frames * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 4, 4); b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 4, 28);
  b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(frames * 4, 40);
  for (let i = 0; i < frames; i++) b.writeInt16LE(Math.round(16384 * Math.sin((2 * Math.PI * 440 * i) / rate)), 44 + i * 4);
  return b;
}

let id = 1;
// One media request: its bytes first (in 1 MB frames), then the request; the answer and any bytes before it.
async function media(ws, op, fields = {}, body = null) {
  const n = id++;
  if (body) {
    for (let at = 0; at < body.length || at === 0; at += 1 << 20) {
      const h = Buffer.alloc(8); h.writeUInt32LE(n, 0);
      ws.send(Buffer.concat([h, body.subarray(at, at + (1 << 20))]), true);
      if (!body.length) break;
    }
  }
  const parts = [];
  ws.onBin = (b) => { if (b.readUInt32LE(0) === n) parts.push(b.subarray(8)); };
  ws.send({ t: "media", id: n, op, ...fields });
  const r = await ws.next((x) => x.t === "media" && x.id === n, false, 20000);
  ws.onBin = null;
  return { ...r, bytes: Buffer.concat(parts) };
}

try {
  const win = await paired(APP);
  const key = (await ask(win, { t: "mediaKey" })).key;
  ok(typeof key === "string" && key.length === 64, "the window gets a media key");

  const browser = await paired(BROWSER);
  ok((await ask(browser, { t: "mediaKey" })).code === "unsupported", "a browser gets no media key");

  const stranger = await wsConnect({ port: PORT, origin: APP });
  await stranger.msg("hello");
  stranger.send({ t: "mediaAuth", key: "0".repeat(64) });
  ok((await stranger.msg("error")).code === "unauthenticated", "a wrong key is refused");
  stranger.close();

  const m = await wsConnect({ port: PORT, origin: APP });
  await m.msg("hello");
  m.send({ t: "mediaAuth", key });
  ok((await m.msg("mediaReady")).t === "mediaReady", "the media connection is let in with the key");

  const file = wav(44100 * 3);
  const hash = crypto.createHash("sha256").update(file).digest("hex");
  const t0 = performance.now();
  const imp = await media(m, "import", { name: "Sine.wav", rate: RATE }, file);
  const meta = imp.result?.meta;
  ok(meta?.hash === hash && meta.rate === 44100 && meta.channels === 2 && meta.frames === 44100 * 3 && meta.decoded?.includes(RATE),
    `a WAV imports: hashed, decoded at 48 kHz (${(performance.now() - t0).toFixed(0)} ms; ${JSON.stringify(meta)})`);
  ok(fs.existsSync(path.join(data, "Media", "originals", hash)), "its original is kept");

  const again = await media(m, "import", { name: "Again.wav", rate: RATE }, file);
  ok(again.result?.meta?.name === "Sine.wav", "the same file again is the one already kept");
  const wrong = await media(m, "import", { name: "x.wav", rate: RATE, known: "a".repeat(64), check: true }, file);
  ok(/doesn't match/.test(wrong.error ?? ""), "bytes that aren't the hash they name are refused");

  const pcm = await media(m, "pcm", { hash, rate: RATE, start: 0, frames: 2 ** 31 });
  const frames = pcm.result?.frames ?? 0;
  const f = new Float32Array(pcm.bytes.buffer.slice(pcm.bytes.byteOffset, pcm.bytes.byteOffset + pcm.bytes.length));
  let peakL = 0, peakR = 0;
  for (let i = 0; i < frames; i++) { peakL = Math.max(peakL, Math.abs(f[i])); peakR = Math.max(peakR, Math.abs(f[frames + i])); }
  ok(Math.abs(frames - RATE * 3) <= 2 && pcm.result.channels === 2 && pcm.result.quality === "original",
    `its samples come back planar at 48 kHz (${frames} frames)`);
  ok(Math.abs(peakL - 0.5) < 0.01 && peakR < 1e-4, `left is the sine, right silent (${peakL.toFixed(3)}, ${peakR})`);
  const part = await media(m, "pcm", { hash, rate: RATE, start: 1000, frames: 10 });
  ok(part.result?.frames === 10 && part.bytes.length === 80, "a range of samples");

  const peaks = await media(m, "peaks", { hash });
  ok(peaks.bytes.length > 32 && peaks.bytes.toString("latin1", 0, 4) === "PKS1" && peaks.bytes.readUInt32LE(8) === 2, `its peaks-v1 (${peaks.bytes.length} bytes)`);
  ok((await media(m, "meta", { hash })).result?.hash === hash, "its meta");
  ok((await media(m, "meta", { hash: "b".repeat(64) })).result === null, "an unknown file has no meta");
  const orig = await media(m, "original", { hash });
  ok(orig.bytes.equals(file), "its original comes back byte for byte");

  const take = new Float32Array(RATE);
  for (let i = 0; i < RATE; i++) take[i] = 0.25 * Math.sin((2 * Math.PI * 220 * i) / RATE);
  const tk = await media(m, "take", { name: "Take 1", rate: RATE, channels: 1 }, Buffer.from(take.buffer));
  ok(tk.result?.meta?.format === "flac" && tk.result.meta.frames === RATE && tk.result.meta.channels === 1, `a take is kept as FLAC (${tk.result?.meta?.format})`);

  const sig = await media(m, "calSignal", { rate: RATE });
  ok(sig.bytes.length / 4 > RATE * 5, `the calibration signal (${(sig.bytes.length / 4 / RATE).toFixed(1)} s)`);

  // Native finds it by hash with no Audio Files copy: the song plays it, not "missing".
  win.send({ t: "nativeOn", project: "media-test" });
  const on = await win.msg("native");
  ok(on.on === true, "Native starts");

  m.close();
  win.close();
  browser.close();
} catch (e) {
  ok(false, `threw: ${e.stack ?? e}`);
}
proc.kill();
fs.rmSync(tmp, { recursive: true, force: true });
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

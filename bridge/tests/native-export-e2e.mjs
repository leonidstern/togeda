// Exports made in the app (core/NativeExport.h, Bridge.cpp handleExport), as the Togeda window asks for them:
// daw-bridge-headless with a window origin and a songs folder. The window puts a WAV in a project's Audio
// Files, loads a render chain (Test Gain at x0.5) and asks for the mix and a stem with the track's plug-in
// printed. The files land in the project's Bounced Files (stems in their own folder, nothing replaced),
// progress comes on the way, the mix is half the source's level, a token reads it back, Session info.txt goes
// beside the stems; a file not in the folder answers "missing" at once; a browser can't export; Cancel works.
//
//   node bridge/tests/native-export-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47918;  // its own: song-folders-e2e has 47916
const APP = "http://127.0.0.1:47801";
const BROWSER = "http://localhost:5173";
const CODE = "626262";
const RATE = 48000;

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-export-"));
const data = path.join(tmp, "data"), songs = path.join(tmp, "Music", "Togeda");
fs.mkdirSync(data, { recursive: true });
const proc = spawn(bin, [], {
  env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: BROWSER,
    DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_TEST_VIDEO: "1" },
  stdio: ["ignore", "pipe", "pipe"],
});
let log = "";
proc.stdout.on("data", (d) => { log += d; });
proc.stderr.on("data", (d) => { log += d; });
const deadline = Date.now() + 15000;
while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));

async function paired(origin) {
  const ws = await wsConnect({ port: PORT, data, origin });
  const hello = await ws.msg("hello");
  ws.send({ t: "pair", code: CODE, name: origin });
  await ws.msg("paired");
  await ws.msg("ready");
  return { ws, hello };
}
let req = 1;
async function ask(ws, m, ms = 5000) {
  const r = req++;
  ws.send({ ...m, req: r });
  return ws.next((x) => x.req === r, false, ms);
}

// A 16-bit stereo WAV: 3 s of a 440 Hz sine at half scale.
function wav(frames) {
  const b = Buffer.alloc(44 + frames * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 4, 4); b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 4, 28);
  b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(frames * 4, 40);
  for (let i = 0; i < frames; i++) {
    const v = Math.round(16384 * Math.sin((2 * Math.PI * 440 * i) / RATE));
    b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4);
  }
  return b;
}
// An ESN1 snapshot (engine/include/daw/snapshot_io.h): one track (gain 0.8, centered, engine link 0) with
// one clip of source 0, Main at 1.
function snapshot(frames) {
  const parts = [];
  const rec = (op, f) => { const h = Buffer.alloc(5); h.writeUInt8(op, 0); h.writeUInt32LE(f.length, 1); parts.push(h, f); };
  const head = Buffer.alloc(8); head.write("ESN1", 0); head.writeUInt16LE(1, 4); head.writeUInt16LE(0, 6); parts.push(head);
  let f = Buffer.alloc(8); f.writeUInt32LE(1, 0); f.writeUInt32LE(1, 4); rec(1, f);
  f = Buffer.alloc(14); f.writeUInt32LE(0, 0); f.writeFloatLE(0.8, 4); f.writeFloatLE(0, 8); f.writeUInt8(0, 12); f.writeUInt8(0, 13);
  rec(2, Buffer.concat([f, (() => { const l = Buffer.alloc(4); l.writeInt32LE(0, 0); return l; })()]));
  f = Buffer.alloc(4); f.writeFloatLE(1, 0); rec(8, f);
  const c = Buffer.alloc(4 + 8 + 8 + 4 + 8 + 4 + 4 + 4 + 4 + 4 + 4 + 8 + 4 + 1 + 4 + 8);
  let o = 0;
  const i32 = (v) => { c.writeInt32LE(v, o); o += 4; }, f64 = (v) => { c.writeDoubleLE(v, o); o += 8; }, f32 = (v) => { c.writeFloatLE(v, o); o += 4; };
  i32(0); f64(0); f64(frames); i32(0); f64(0); i32(-1); f32(1); i32(0); i32(0); f32(2); f32(0); f64(0); i32(-1); c.writeUInt8(0, o); o += 1; i32(-1); f64(0);
  rec(11, c);
  return Buffer.concat(parts);
}
// The peak of a WAV's samples (any of 16, 24-bit or float), and its frames.
function readWav(file) {
  const b = fs.readFileSync(file);
  let at = 12, fmt = null, body = null, bext = false;
  while (at + 8 <= b.length) {
    const id = b.toString("latin1", at, at + 4), n = b.readUInt32LE(at + 4);
    if (id === "fmt ") fmt = { format: b.readUInt16LE(at + 8), channels: b.readUInt16LE(at + 10), rate: b.readUInt32LE(at + 12), bits: b.readUInt16LE(at + 22) };
    if (id === "bext") bext = true;
    if (id === "data") body = b.subarray(at + 8, at + 8 + n);
    at += 8 + n + (n & 1);
  }
  let peak = 0;
  const step = fmt.bits / 8;
  for (let i = 0; i + step <= body.length; i += step) {
    const v = fmt.bits === 24 ? body.readIntLE(i, 3) / 8388608 : fmt.bits === 16 ? body.readInt16LE(i) / 32768 : body.readFloatLE(i);
    peak = Math.max(peak, Math.abs(v));
  }
  return { ...fmt, frames: body.length / (step * fmt.channels), peak, bext };
}

try {
  const { ws: app, hello } = await paired(APP);
  ok(hello.can?.includes("exportRun"), "the app says it makes exports");
  const { ws: browser } = await paired(BROWSER);
  const refused = await ask(browser, { t: "exportRun", project: "px" });
  ok(refused.t === "error" && refused.code === "unsupported", "a browser can't export into a folder");

  const opened = await ask(app, { t: "songOpen", project: "px", name: "Export Test" });
  const folder = opened.folder;
  const FRAMES = 3 * RATE;
  const audio = wav(FRAMES), sha = crypto.createHash("sha256").update(audio).digest("hex");
  const put = await ask(app, { t: "songWrite", project: "px", kind: "audio", hash: sha, name: "tone.wav", offset: 0, size: audio.length, data: audio.toString("base64") });
  ok(put.t === "songWritten" && put.done, "the audio is in the project's folder");

  // The track's plug-in, printed: a render chain the page loads first (Test Gain at x0.5).
  app.send({ t: "chain", track: "render:1:t1", project: "px", projectName: "Export Test", rate: 48000,
    slots: [{ key: "g", plugin: "Test:Bridge:Gain:1", params: { gain: 0.25 } }] });
  const chain = await app.next((m) => m.t === "chain" && m.track === "render:1:t1" && m.slots.every((s) => s.status === "ok"), false, 10000);
  ok(!!chain, "the render chain loads");

  const snap = snapshot(FRAMES).toString("base64");
  const body = (extra = {}) => ({
    t: "exportRun", project: "px", snap, sources: [[0, sha]], start: 0, end: 2 * RATE, tail: 0, prints: [[0, "render:1:t1"]],
    bpm: 120, num: 4, den: 4, heard: false, master: 1, format: 0, rate: 48000, bext: true, stampAt: 0, folder: "",
    passes: [{ key: "mix", name: "Export Test - mix.wav", track: -1, channels: 2, measure: true, gain: 1, description: "Export Test - mix" }], ...extra,
  });
  const started = await ask(app, body());
  ok(started.t === "exportStarted" && started.job > 0, "it starts");
  const progress = [];
  const done = await app.next((m) => {
    if (m.t === "exportProgress" && m.job === started.job) progress.push(m.p);
    return m.t === "exportDone" && m.job === started.job;
  }, false, 30000);
  ok(!done.error, `the mix is made (${done.error ?? "no error"})`);
  ok(progress.length > 0 && progress.at(-1) <= 1, `progress on the way (${progress.length} steps)`);
  const mixPath = path.join(folder, "Bounced Files", "Export Test - mix.wav");
  ok(fs.existsSync(mixPath) && done.files[0]?.name === "Export Test - mix.wav", "into the project's Bounced Files");
  const w = readWav(mixPath);
  ok(w.bits === 24 && w.frames === 2 * RATE && w.bext, `24-bit, 2 s, stamped (${w.bits}, ${w.frames})`);
  ok(Math.abs(w.peak - 0.5 * 0.5 * 0.8) < 0.01, `with the plug-in printed: half the source's level, at the fader's 0.8 (peak ${w.peak.toFixed(3)})`);
  ok(typeof done.loudness?.lufs === "number" && done.loudness.lufs < 0, "with the mix's loudness");
  const back = await ask(app, { t: "openRead", token: done.files[0].token, offset: 0 });
  ok(back.t === "openFile" && back.size === fs.statSync(mixPath).size, "a token reads it back");

  // Again: nothing replaced; stems in their own folder, Session info.txt beside them.
  const again = await ask(app, body({ folder: "Export Test stems", passes: [
    { key: "mix", name: "00 Reference Mix.wav", track: -1, channels: 2, measure: true, gain: 1, description: "00 Reference Mix" },
    { key: "t1", name: "01 Tone.wav", track: 0, channels: 2, measure: false, gain: 1, description: "01 Tone" }] }));
  const stems = await app.next((m) => m.t === "exportDone" && m.job === again.job, false, 30000);
  const stemDir = path.join(folder, "Bounced Files", "Export Test stems");
  ok(!stems.error && fs.existsSync(path.join(stemDir, "01 Tone.wav")) && fs.existsSync(path.join(stemDir, "00 Reference Mix.wav")),
    `stems go into their own folder (${stems.error ?? "no error"})`);
  ok(Math.abs(readWav(path.join(stemDir, "01 Tone.wav")).peak - 0.25) < 0.01, "a stem (For Mixing: before the fader) has its track's plug-in printed");
  const noted = await ask(app, { t: "exportNote", project: "px", folder: "Export Test stems", name: "Session info.txt", text: "Session info\n" });
  ok(noted.t === "exportNoted" && fs.readFileSync(path.join(stemDir, "Session info.txt"), "utf8") === "Session info\n", "Session info.txt beside them");
  const third = await ask(app, body());
  const d3 = await app.next((m) => m.t === "exportDone" && m.job === third.job, false, 30000);
  ok(d3.files[0]?.name === "Export Test - mix 2.wav" && fs.existsSync(mixPath), `a second mix doesn't replace the first (${d3.files[0]?.name})`);
  // Discarded (a clip warning's files not kept): the file goes, the stems folder with its note too.
  app.send({ t: "exportDiscard", tokens: [d3.files[0].token, ...stems.files.map((f) => f.token)] });
  await ask(app, { t: "exportNote", project: "px", folder: "", name: "after.txt", text: "x" });  // answered after the discard
  ok(!fs.existsSync(path.join(folder, "Bounced Files", "Export Test - mix 2.wav")) && fs.existsSync(mixPath) && !fs.existsSync(stemDir),
    "exportDiscard removes only the files it names, and their emptied stems folder");
  fs.rmSync(path.join(folder, "Bounced Files", "after.txt"));
  // Bounced Files as a link to somewhere else: nothing written through it.
  const outside = path.join(tmp, "outside");
  fs.mkdirSync(outside);
  fs.renameSync(path.join(folder, "Bounced Files"), path.join(folder, "Bounced Real"));
  fs.symlinkSync(outside, path.join(folder, "Bounced Files"));
  const linked = await ask(app, body());
  const viaNote = await ask(app, { t: "exportNote", project: "px", folder: "", name: "x.txt", text: "x" });
  ok(linked.t === "error" && viaNote.t === "error" && fs.readdirSync(outside).length === 0, "nothing is written through a linked Bounced Files");
  fs.unlinkSync(path.join(folder, "Bounced Files"));
  fs.renameSync(path.join(folder, "Bounced Real"), path.join(folder, "Bounced Files"));

  // A file not in the folder: answered at once, nothing started (the page makes it then).
  const gone = "b".repeat(64);
  const miss = await ask(app, body({ sources: [[0, gone]] }));
  ok(miss.t === "exportDone" && miss.error === "missing" && miss.missing?.[0] === gone, "a file not in the folder: missing, at once");
  const bad = await ask(app, body({ passes: [{ key: "mix", name: "../out.wav", track: -1, channels: 2 }] }));
  ok(bad.t === "error", "a name with a folder in it is refused");

  // To Share (ShareVideo.h): the picture from the folder's Picture, the mix made for it and then gone. The
  // headless app's stand-in writes the job it got instead of a video (the Mac's is mac/ShareVideo.mm).
  ok(hello.can?.includes("exportVideo"), "the app says it makes To Share");
  fs.mkdirSync(path.join(folder, "Picture"), { recursive: true });
  fs.writeFileSync(path.join(folder, "Picture", "Cut 3.mov"), Buffer.alloc(1000));
  const pic = await ask(app, { t: "songPicture", project: "px", name: "Cut 3.mov" });
  const share = (v) => body({ format: 0, bext: true, tail: 48000, video: { picture: pic.token, name: "Export Test - Cut 3.mp4", first: 12, count: 48,
    fps: 24000 / 1001, w: 1280, h: 720, bitrate: 4000000, tc: { start: 86400 + 12, df: false, top: true, size: 2 }, ...v } });
  const vs = await ask(app, share());
  const vd = await app.next((m) => m.t === "exportDone" && m.job === vs.job, false, 30000);
  const mp4 = path.join(folder, "Bounced Files", "Export Test - Cut 3.mp4");
  const got = fs.existsSync(mp4) ? fs.readFileSync(mp4, "utf8") : "";
  ok(!vd.error && vd.video?.name === "Export Test - Cut 3.mp4" && vd.files.length === 0, `the video goes into Bounced Files, alone (${vd.error ?? JSON.stringify(vd.video)})`);
  ok(got.startsWith("first=12 count=48 fps=23.9760 w=1280 h=720 bitrate=4000000 burn=1 tc=01:00:00:12 top=1 size=2"), `with the picture's frames and the burn-in (${got.trim()})`);
  // The mix for it: 32-bit float, 2 s, no stamp, no tail, whatever was asked.
  const wavBytes = Number(/wav=(\d+)/.exec(got)?.[1] ?? 0);
  ok(wavBytes > 2 * RATE * 8 && wavBytes < 2 * RATE * 8 + 200, `from a float mix of the stretch, no stamp (${wavBytes} bytes)`);
  ok(!fs.existsSync(path.join(data, "export-tmp", String(vs.job))), "the mix for it is gone afterwards");
  const vback = await ask(app, { t: "openRead", token: vd.video?.token, offset: 0 });
  ok(vback.t === "openFile" && vback.size === fs.statSync(mp4).size, "a token reads the video back");
  const noPic = await ask(app, share({ picture: "f".repeat(24) }));
  ok(noPic.t === "error", "a picture not in the folder is refused");
  const plain = await ask(app, share({ tc: null }));
  const pd = await app.next((m) => m.t === "exportDone" && m.job === plain.job, false, 30000);
  ok(pd.video?.name === "Export Test - Cut 3 2.mp4" && /burn=0/.test(fs.readFileSync(path.join(folder, "Bounced Files", pd.video.name), "utf8")),
    "no burn-in when not asked, and nothing replaced");

  // Cancel: a long range, stopped at once; nothing half written stays.
  const before = fs.readdirSync(path.join(folder, "Bounced Files")).length;
  const long = await ask(app, body({ end: 600 * RATE, passes: [{ key: "mix", name: "Long.wav", track: -1, channels: 2, measure: true, gain: 1 }] }));
  app.send({ t: "exportCancel", job: long.job });
  const stopped = await app.next((m) => m.t === "exportDone" && m.job === long.job, false, 30000);
  ok(stopped.error === "cancelled" && fs.readdirSync(path.join(folder, "Bounced Files")).length === before, "Cancel stops it, nothing left behind");
  app.send({ t: "unchain", track: "render:1:t1" });
} catch (e) {
  console.log(`FAIL ${e?.stack ?? e}`);
  failures++;
} finally {
  proc.kill();
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

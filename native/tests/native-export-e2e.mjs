// Exports made in the app (services/NativeExport.h, Bridge.cpp handleExport), as the Togeda window asks for them:
// daw-bridge-headless with a window origin and a songs folder. The window puts a WAV in a project's Audio
// Files, loads a render chain (Test Gain at x0.5) and asks for the mix and a stem with the track's plug-in
// printed. The files land in the project's Bounced Files (stems in their own folder, nothing replaced),
// progress comes on the way, the mix is half the source's level, a token reads it back, Session info.txt goes
// beside the stems; a file not in the folder answers "missing" at once; a browser can't export; Cancel works.
//
//   node native/tests/native-export-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47918 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0);  // its own: song-folders-e2e has 47916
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
    DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_TEST_VIDEO: "1", DAW_BRIDGE_TEST_PICTURE: "1" },
  stdio: ["ignore", "pipe", "pipe"],
});
let log = "";
proc.stdout.on("data", (d) => { log += d; });
proc.stderr.on("data", (d) => { log += d; });
const deadline = Date.now() + 15000;
while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));

async function paired(origin) {
  const ws = await wsConnect({ port: PORT, origin });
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
// An ESN1 snapshot (native/include/daw/snapshot_io.h): one track (gain 0.8, centered, engine link 0) with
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

  // Commit Track in the app (`to` "audio", rec 4): the track's print, 32-bit float, into Audio Files as the project's
  // own sound, so the window's copy of it is skipped.
  const committed = await ask(app, body({ to: "audio", format: 1, tail: RATE, untilSilent: true,
    passes: [{ key: "t1", name: "Tone Committed.wav", track: 0, channels: 2, description: "Tone Committed" }] }));
  const cd = await app.next((m) => m.t === "exportDone" && m.job === committed.job, false, 30000);
  const cf = cd.files?.[0], cPath = path.join(folder, "Audio Files", cf?.name ?? "-");
  ok(!cd.error && cf?.name === "Tone Committed.wav" && fs.existsSync(cPath), `Commit goes into Audio Files (${cd.error ?? cf?.name})`);
  const cw = fs.existsSync(cPath) ? readWav(cPath) : {};
  ok(cw.bits === 32 && cw.bext && Math.abs(cw.peak - 0.25) < 0.01, `float, stamped, the plug-in printed (peak ${cw.peak?.toFixed(3)})`);
  ok(cf?.hash === crypto.createHash("sha256").update(fs.readFileSync(cPath)).digest("hex"), "with its hash");
  const again2 = fs.readFileSync(cPath);
  const skip = await ask(app, { t: "songWrite", project: "px", kind: "audio", hash: cf.hash, name: "Tone Committed.wav", offset: 0, size: again2.length, data: again2.subarray(0, 1024).toString("base64") });
  ok(skip.t === "songWritten" && skip.skipped, "the window's own copy of it is skipped");
  const cRead = await ask(app, { t: "openRead", token: cf.token, offset: 0 });
  ok(cRead.t === "openFile" && cRead.size === again2.length, "a token reads it");
  const cDiscard = fs.readdirSync(path.join(folder, "Audio Files")).length;
  app.send({ t: "exportDiscard", tokens: [cf.token] });
  await ask(app, { t: "exportNote", project: "px", folder: "", name: "after.txt", text: "x" });
  fs.rmSync(path.join(folder, "Bounced Files", "after.txt"));
  ok(fs.readdirSync(path.join(folder, "Audio Files")).length === cDiscard, "Discard never deletes a project's sound");

  // The page's own exports straight into Bounced Files (exportSave, rec 5): in pieces, under a free name; stems in a new folder.
  const one = Buffer.from("aaf bytes here");
  const s1 = await ask(app, { t: "exportSave", project: "px", name: "Song.aaf", offset: 0, size: one.length, data: one.toString("base64") });
  ok(s1.t === "exportSaved" && s1.done && s1.name === "Song.aaf" && fs.readFileSync(path.join(folder, "Bounced Files", "Song.aaf")).equals(one) && !!s1.token,
    `a page-made file goes into Bounced Files (${s1.message ?? s1.name})`);
  const big = Buffer.alloc(10), half = big.subarray(0, 4);
  const p1 = await ask(app, { t: "exportSave", project: "px", folder: "Song stems", fresh: true, name: "01 Kick.wav", offset: 0, size: 10, data: half.toString("base64") });
  const p2 = await ask(app, { t: "exportSave", project: "px", folder: p1.folder, name: "01 Kick.wav", offset: 4, size: 10, data: big.subarray(4).toString("base64") });
  ok(p1.folder === "Song stems" && !p1.done && p2.done && fs.statSync(path.join(folder, "Bounced Files", "Song stems", "01 Kick.wav")).size === 10,
    "in pieces, into a new stems folder");
  const s2 = await ask(app, { t: "exportSave", project: "px", name: "Song.aaf", offset: 0, size: one.length, data: one.toString("base64") });
  ok(s2.name === "Song 2.aaf", `nothing replaced (${s2.name})`);
  const p3 = await ask(app, { t: "exportSave", project: "px", folder: "Song stems", fresh: true, name: "x.wav", offset: 0, size: 1, data: "AA==" });
  ok(p3.folder === "Song stems 2", `a second stems folder gets its own name (${p3.folder})`);
  const gap = await ask(app, { t: "exportSave", project: "px", name: "gap.wav", offset: 4, size: 10, data: "AA==" });
  ok(gap.t === "error", "a piece out of order is refused");
  const bsave = await ask(browser, { t: "exportSave", project: "px", name: "b.aaf", offset: 0, size: 1, data: "AA==" });
  ok(bsave.t === "error", "a browser can't write there");

  // Render with Plug-in in the app (processRun): a stretch of the file through a chain loaded for it.
  app.send({ t: "chain", track: "render:2:proc", project: "px", projectName: "Export Test", rate: 48000,
    slots: [{ key: "p", plugin: "Test:Bridge:Gain:1", params: { gain: 0.25 } }] });
  await app.next((m) => m.t === "chain" && m.track === "render:2:proc" && m.slots.every((s) => s.status === "ok"), false, 10000);
  const proc = await ask(app, { t: "processRun", project: "px", chain: "render:2:proc", hash: sha, from: RATE / 2, to: 2 * RATE, tail: false,
    name: "tone Test Gain.wav", description: "tone Test Gain", stampAt: 10, bpm: 120, num: 4, den: 4 });
  ok(proc.t === "exportStarted", `Render with Plug-in starts (${proc.message ?? proc.t})`);
  const prd = await app.next((m) => m.t === "exportDone" && m.job === proc.job, false, 30000);
  const pf = prd.files?.[0], pPath = path.join(folder, "Audio Files", pf?.name ?? "-");
  const pw = fs.existsSync(pPath) ? readWav(pPath) : {};
  ok(!prd.error && pw.frames === 1.5 * RATE && Math.abs(pw.peak - 0.25) < 0.01 && pw.bext,
    `the stretch through the plug-in, into Audio Files (${prd.error ?? `${pw.frames} frames, peak ${pw.peak?.toFixed(3)}`})`);
  const tailed = await ask(app, { t: "processRun", project: "px", chain: "render:2:proc", hash: sha, from: 0, to: FRAMES, tail: true,
    name: "tone tail.wav", description: "", stampAt: 0 });
  const td = await app.next((m) => m.t === "exportDone" && m.job === tailed.job, false, 30000);
  ok(!td.error && td.files[0].frames >= FRAMES && td.files[0].frames < FRAMES + RATE, `with a tail cut where it falls silent (${td.files?.[0]?.frames})`);
  const nope = await ask(app, { t: "processRun", project: "px", chain: "render:2:proc", hash: "c".repeat(64), from: 0, to: RATE, name: "x.wav" });
  ok(nope.t === "exportDone" && nope.error === "missing", "a file not in the folder: missing");
  app.send({ t: "unchain", track: "render:2:proc" });

  // A file not in the folder: answered at once, nothing started (the page makes it then).
  const gone = "b".repeat(64);
  const miss = await ask(app, body({ sources: [[0, gone]] }));
  ok(miss.t === "exportDone" && miss.error === "missing" && miss.missing?.[0] === gone, "a file not in the folder: missing, at once");
  const bad = await ask(app, body({ passes: [{ key: "mix", name: "../out.wav", track: -1, channels: 2 }] }));
  ok(bad.t === "error", "a name with a folder in it is refused");

  // To Share (ShareVideo.h): the picture from the folder's Picture, the mix made for it and then gone. The
  // headless app's stand-in writes the job it got instead of a video (the Mac's is services/ShareVideo.mm).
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

  // Picture reading (PictureRead.h, rec 6): cut marks, fingerprints and the guide track read by the app. The
  // headless app's stand-in decodes with ffmpeg (the Mac's is services/ReadPicture.mm).
  ok(hello.can?.includes("pictureRead"), "the app says it reads pictures");
  const fixtures = new URL("../../web/scripts/fixtures/", import.meta.url);
  fs.copyFileSync(new URL("conform-v1.mp4", fixtures), path.join(folder, "Picture", "Cut 1.mp4"));
  fs.copyFileSync(new URL("picture-h264-pcm.mov", fixtures), path.join(folder, "Picture", "Cut 2.mov"));
  const pic1 = await ask(app, { t: "songPicture", project: "px", name: "Cut 1.mp4" });
  const pic2 = await ask(app, { t: "songPicture", project: "px", name: "Cut 2.mov" });
  const read = async (m) => {
    const st = await ask(app, { t: "pictureRead", project: "px", ...m });
    if (st.t !== "exportStarted") return st;
    return app.next((x) => x.t === "exportDone" && x.job === st.job, false, 60000);
  };
  const prints = async (token) => {
    const r = await ask(app, { t: "openRead", token, offset: 0 });
    const b = Buffer.from(r.data ?? "", "base64"), n = b.length / 152;
    return { n, at: Array.from({ length: n }, (_, i) => b.readDoubleLE(i * 152)), size: r.size };
  };
  const c1 = await read({ picture: pic1.token, read: "cuts" });
  const fr = (c1.cuts ?? []).map((t) => Math.round(t * 24000 / 1001));
  ok(!c1.error && [72, 120, 192, 240, 288].every((f) => fr.some((c) => Math.abs(c - f) <= 1)), `its cuts are found (${JSON.stringify(fr)})`);
  const pr = await prints(c1.files?.[0]?.token);
  ok(pr.n === c1.files?.[0]?.frames && pr.n === 360 && Math.abs(pr.at[24] - 24 * 1001 / 24000) < 1e-3, `with every frame's fingerprint (${pr.n} frames)`);
  // Beside an export: a picture read never makes one wait, and an export doesn't refuse for it.
  app.send({ t: "exportDiscard", tokens: [c1.files?.[0]?.token] });
  await new Promise((r) => setTimeout(r, 200));
  ok(!fs.existsSync(path.join(data, "export-tmp", String(c1.job))), "the fingerprints are gone once read");
  const part = await read({ picture: pic1.token, read: "prints", from: 3, to: 5 });
  const pp = await prints(part.files?.[0]?.token);
  ok(!part.error && pp.n === 48 && Math.abs(pp.at[0] - 72 * 1001 / 24000) < 1e-3 && part.cuts === undefined, `a stretch's fingerprints only (${pp.n}, from ${pp.at[0]?.toFixed(3)})`);
  const g = await read({ picture: pic2.token, read: "sound", name: "Cut 2 Guide.wav" });
  const gf = g.files?.[0], gpath = path.join(folder, "Audio Files", gf?.name ?? "-");
  const gw = fs.existsSync(gpath) ? readWav(gpath) : null;
  ok(!g.error && gf?.name === "Cut 2 Guide.wav" && gf.rate === 8000 && gf.channels === 2 && gw && Math.abs(gw.frames - 7.007 * 8000) < 80,
    `the guide track goes into Audio Files (${g.error ?? JSON.stringify(gf)})`);
  ok(gf?.hash === crypto.createHash("sha256").update(fs.readFileSync(gpath)).digest("hex"), "with its hash");
  const none = await read({ picture: pic1.token, read: "sound", name: "Cut 1 Guide.wav" });
  ok(none.error === "none" && !fs.existsSync(path.join(folder, "Audio Files", "Cut 1 Guide.wav")), "a picture with no sound says so");
  const odd = await ask(app, { t: "pictureRead", project: "px", picture: "f".repeat(24), read: "cuts" });
  ok(odd.t === "error", "a picture not offered is refused");

  // Print cache on disk (rec 12): a print with its chain's key is kept in the project folder's Print Cache and
  // used again while the key and what goes in are the same (a changed chain gets a new key from the page).
  const cacheDir = path.join(folder, "Print Cache");
  fs.rmSync(cacheDir, { recursive: true, force: true });
  const KEY = "a".repeat(64);
  const mixOnce = async (extra) => {
    const st = await ask(app, body({ passes: [{ key: "mix", name: "Cached.wav", track: -1, channels: 2, measure: true, gain: 1 }], ...extra }));
    const d = await app.next((m) => m.t === "exportDone" && m.job === st.job, false, 30000);
    const f = path.join(folder, "Bounced Files", d.files?.[0]?.name ?? "-");
    const peak = fs.existsSync(f) ? readWav(f).peak : NaN;
    app.send({ t: "exportDiscard", tokens: (d.files ?? []).map((x) => x.token) });
    return { d, peak };
  };
  const k1 = await mixOnce({ prints: [[0, "render:1:t1", KEY]] });
  const kept = fs.existsSync(cacheDir) ? fs.readdirSync(cacheDir).filter((n) => n.endsWith(".f32")) : [];
  ok(!k1.d.error && kept.length === 1 && fs.statSync(path.join(cacheDir, kept[0])).size === 2 * RATE * 8,
    `a print is kept in the project's Print Cache (${k1.d.error ?? kept.join(", ")})`);
  // The same key on a louder chain: the kept print plays, so the mix is as before.
  app.send({ t: "chain", track: "render:3:t1", project: "px", projectName: "Export Test", rate: 48000,
    slots: [{ key: "g", plugin: "Test:Bridge:Gain:1", params: { gain: 1 } }] });
  await app.next((m) => m.t === "chain" && m.track === "render:3:t1" && m.slots.every((s) => s.status === "ok"), false, 10000);
  const k2 = await mixOnce({ prints: [[0, "render:3:t1", KEY]] });
  ok(Math.abs(k2.peak - k1.peak) < 1e-4, `the same key and input use the kept print (${k1.peak.toFixed(3)}, ${k2.peak.toFixed(3)})`);
  const k3 = await mixOnce({ prints: [[0, "render:3:t1", "b".repeat(64)]] });
  ok(k3.peak > k1.peak + 0.05 && fs.readdirSync(cacheDir).filter((n) => n.endsWith(".f32")).length === 2, `a new key prints again (${k3.peak.toFixed(3)})`);
  const k4 = await mixOnce({ prints: [[0, "render:3:t1"]] });
  // No key from the page (the native editor): the app makes the chain's key itself (Bridge::chainPrintKey), so it's kept.
  ok(Math.abs(k4.peak - k3.peak) < 1e-4 && fs.readdirSync(cacheDir).filter((n) => n.endsWith(".f32")).length === 3, "no key: the app's own key, kept");
  const k5 = await mixOnce({ prints: [[0, "render:1:t1", KEY]], end: RATE });
  ok(!k5.d.error && fs.readdirSync(cacheDir).filter((n) => n.endsWith(".f32")).length === 4, "another range is another print");
  app.send({ t: "unchain", track: "render:3:t1" });

  // Measure Loudness (rec 13): the mix measured, nothing written.
  ok(hello.can?.includes("exportMeasure"), "the app says it measures");
  await ask(app, { t: "exportCopy", project: "px", hash: "c".repeat(64) });  // the discards above are done by its answer
  const beforeM = fs.readdirSync(path.join(folder, "Bounced Files")).join("|");
  const ms = await ask(app, body({ to: "measure", m4a: true }));
  const md = await app.next((m) => m.t === "exportDone" && m.job === ms.job, false, 30000);
  ok(!md.error && typeof md.loudness?.lufs === "number" && Math.abs(md.loudness.lufs - done.loudness.lufs) < 0.05 && md.files.length === 0,
    `Measure Loudness gives the mix's loudness (${md.error ?? md.loudness?.lufs?.toFixed(2)} LUFS)`);
  ok(fs.readdirSync(path.join(folder, "Bounced Files")).join("|") === beforeM, "and writes nothing into Bounced Files");

  // Analysis in the app (Analyze.h, rec 11): levels, hits and beats of a file in the folder.
  ok(hello.can?.includes("analyze"), "the app says it analyzes");
  const lv = await ask(app, { t: "analyze", project: "px", hash: sha, what: "levels" }, 30000);
  const lvf = lv.levels ? new Float32Array(new Uint8Array(Buffer.from(lv.levels, "base64")).buffer) : new Float32Array(0);
  ok(lv.t === "analyzed" && lv.frames === FRAMES && lvf.length === Math.ceil(FRAMES / 128) && Math.abs(Math.max(...lvf) - 0.5) < 0.01,
    `Strip Silence's levels (${lvf.length} blocks, top ${Math.max(...lvf).toFixed(3)})`);
  const hits = await ask(app, { t: "analyze", project: "px", hash: sha, what: "hits" }, 30000);
  ok(hits.t === "analyzed" && Array.isArray(hits.at), `hits (${hits.at?.length})`);
  const beats = await ask(app, { t: "analyze", project: "px", hash: sha, what: "beats" }, 30000);
  ok(beats.t === "analyzed" && Array.isArray(beats.at) && typeof beats.bpm === "number", `beats (${beats.at?.length}, ${beats.bpm})`);
  const anMiss = await ask(app, { t: "analyze", project: "px", hash: "c".repeat(64), what: "hits" });
  ok(anMiss.t === "error" && anMiss.code === "missing", "a file not in the folder: missing");

  // Save to Computer (rec 14): the project's sound copied into Bounced Files as it came in, nothing replaced.
  const cp1 = await ask(app, { t: "exportCopy", project: "px", hash: sha, name: "tone.wav" });
  const cp2 = await ask(app, { t: "exportCopy", project: "px", hash: sha, name: "tone.wav" });
  ok(cp1.t === "exportCopied" && fs.readFileSync(path.join(folder, "Bounced Files", cp1.name)).equals(audio) && cp2.name === "tone 2.wav",
    `Save to Computer copies it into Bounced Files (${cp1.name}, ${cp2.name})`);
  const cpBad = await ask(app, { t: "exportCopy", project: "px", hash: sha, name: "../x.wav" });
  ok(cpBad.t === "exportCopied" && cpBad.name === "tone 3.wav", `a name with a folder in it takes the file's own (${cpBad.name})`);

  // AAF linked media (rec 15): read from the path the AAF names, only audio, else by name in Audio Files.
  const media = path.join(tmp, "Editor Media");
  fs.mkdirSync(media);
  fs.writeFileSync(path.join(media, "A01 Dialog.wav"), audio);
  fs.writeFileSync(path.join(media, "secret.txt"), "not audio");
  const url = `file://${encodeURI(path.join(media, "A01 Dialog.wav")).replace(/#/g, "%23")}`;
  const lr = await ask(app, { t: "linkedRead", project: "px", url });
  const lback = lr.token ? await ask(app, { t: "openRead", token: lr.token, offset: 0 }) : {};
  ok(lr.t === "linkedFile" && lr.name === "A01 Dialog.wav" && lback.size === audio.length, `a linked file is read from its path (${lr.message ?? lr.name})`);
  const lt = await ask(app, { t: "linkedRead", project: "px", url: `file://${path.join(media, "secret.txt")}` });
  ok(lt.t === "error" && lt.code === "unreadable", "a file that isn't audio is refused");
  const lm = await ask(app, { t: "linkedRead", project: "px", url: "file:///Volumes/Nowhere/tone.wav" });
  ok(lm.t === "linkedFile" && lm.name === "tone.wav", "not at its path: found by name in Audio Files");
  const ln = await ask(app, { t: "linkedRead", project: "px", url: "file:///Volumes/Nowhere/none.wav" });
  ok(ln.t === "error" && ln.code === "missing", "nowhere: missing");
  const lw = await ask(app, { t: "linkedRead", project: "px", url: "https://example.com/a.wav" });
  ok(lw.t === "error", "only files on this computer");
  const lb = await ask(browser, { t: "linkedRead", project: "px", url });
  ok(lb.t === "error", "a browser can't read files from disk");

  // Apple's decoders and voice notes are the Mac app's (io/AppAudio.mm): the headless app doesn't offer them.
  ok(!hello.can?.includes("audioConvert") && !hello.can?.includes("voiceRecord"), "no Apple decoders or voice notes off a Mac");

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

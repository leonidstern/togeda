// The native engine (services/NativeEngine.h), phase 1: daw-bridge-headless with
// a window origin, a songs folder and its silent real-time output. The window
// puts a sine in the song's Audio Files, turns Native on, sends the
// engine snapshot (ESN1, as web/src/arrange/snapshot.ts writes it) with its
// source table, plays: the playhead moves, the track's and Main's meters read
// the sine's level, a source that isn't in the folder is reported missing
// once, Stop stops. A browser can't turn it on. Phase 2: the track through
// the window's own chain (Test Delay, latency 1000, then Test Gain x0.5) plays
// processed in the app: its meter reads the sine at half level.
//
//   node native/tests/native-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = Number(process.env.NATIVE_E2E_PORT ?? 47917 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0));  // its own: other tests have 47911-47916
const APP = "http://127.0.0.1:47801";
const BROWSER = "http://localhost:5173";
const CODE = "636363";

let failures = 0;
const ok = (cond, what, detail = "") => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`);
  if (!cond) failures++;
};

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-native-"));
const data = path.join(tmp, "data"), songs = path.join(tmp, "Music", "Togeda");
fs.mkdirSync(data, { recursive: true });
const proc = spawn(bin, [], {
  env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: BROWSER,
    DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_MIDI: "test" },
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
async function ask(ws, m) {
  const r = req++;
  ws.send({ ...m, req: r });
  return ws.next((x) => x.req === r, false, 5000);
}

/** 16-bit stereo WAV at 44.1 kHz (the engine resamples to 48 kHz): a sine at `amp`. */
function wav(seconds, amp) {
  const rate = 44100, frames = Math.round(seconds * rate), b = Buffer.alloc(44 + frames * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 4, 4); b.write("WAVE", 8); b.write("fmt ", 12);
  b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(rate, 24);
  b.writeUInt32LE(rate * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(frames * 4, 40);
  for (let i = 0; i < frames; i++) {
    const v = Math.round(amp * 32767 * Math.sin((2 * Math.PI * 440 * i) / rate));
    b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4);
  }
  return b;
}

/** An ESN1 snapshot (native/include/daw/snapshot_io.h): one track, `clips` = [[source, start, length]]. */
function snapshot(clips, link = -1, notes = []) {
  const recs = [];
  const rec = (op, write, n) => { const b = Buffer.alloc(5 + n); b[0] = op; b.writeUInt32LE(n, 1); write(b, 5); recs.push(b); };
  rec(1, (b, o) => { b.writeUInt32LE(1, o); b.writeUInt32LE(clips.length, o + 4); }, 8);
  rec(2, (b, o) => { b.writeUInt32LE(0, o); b.writeFloatLE(1, o + 4); b.writeFloatLE(0, o + 8); b[o + 12] = 0; b[o + 13] = 0; b.writeInt32LE(link, o + 14); }, 18);
  rec(8, (b, o) => b.writeFloatLE(1, o), 4);
  for (const [source, start, length] of clips)
    rec(11, (b, o) => {
      b.writeInt32LE(0, o); b.writeDoubleLE(start, o + 4); b.writeDoubleLE(length, o + 12); b.writeInt32LE(source, o + 20);
      b.writeDoubleLE(0, o + 24); b.writeInt32LE(-1, o + 32); b.writeFloatLE(1, o + 36); b.writeInt32LE(0, o + 40); b.writeInt32LE(0, o + 44);
      b.writeFloatLE(0, o + 48); b.writeFloatLE(0, o + 52); b.writeDoubleLE(0, o + 56); b.writeInt32LE(-1, o + 64); b[o + 68] = 0;
      b.writeInt32LE(-1, o + 69); b.writeDoubleLE(0, o + 73);
    }, 81);
  // Notes (op 12): [start, length, pitch, velocity, out]: out goes to the track's instrument (Leo 2026-11-28).
  for (const [start, length, pitch, velocity, out] of notes)
    rec(12, (b, o) => {
      b.writeInt32LE(0, o); b.writeDoubleLE(start, o + 4); b.writeDoubleLE(length, o + 12);
      b.writeDoubleLE(440 * 2 ** ((pitch - 69) / 12) / 48000, o + 20); b.writeFloatLE(0.3 * velocity / 127, o + 28);
      b[o + 32] = pitch; b[o + 33] = velocity; b[o + 34] = out ? 1 : 0;
    }, 35);
  const head = Buffer.alloc(8);
  head.write("ESN1", 0); head.writeUInt16LE(1, 4); head.writeUInt16LE(0, 6);
  return Buffer.concat([head, ...recs]);
}

try {
  const app = await paired(APP);
  const browser = await paired(BROWSER);

  const refused = await (browser.send({ t: "nativeOn", project: "p1" }), browser.msg("error"));
  ok(refused.code === "unsupported", "a browser can't turn Native on");

  const sine = wav(2, 0.5), sum = crypto.createHash("sha256").update(sine).digest("hex");
  const opened = await ask(app, { t: "songOpen", project: "p1", name: "Native Song" });
  fs.writeFileSync(path.join(opened.folder, "Audio Files", "Sine.wav"), sine);  // as the app's own import does
  const w = await ask(app, { t: "songOpen", project: "p1", name: "Native Song" });  // takes the file in by its hash
  ok(w.have.includes(sum), "the sine is in the song's Audio Files");

  app.send({ t: "nativeOn", project: "p1" });
  const on = await app.msg("native");
  ok(on.on === true && on.rate === 48000, "Native turns on at 48 kHz");
  ok(on.out?.buffer === 256 && on.out.min > 0 && on.out.max >= 2048, "its output starts at a 256-sample buffer, and says the range", JSON.stringify(on.out));
  // Buffer Size (Leo 2026-11-09): asked while on, the output changes and says so; what it can't do is clamped.
  app.send({ t: "nativeBuffer", frames: 128 });
  const b128 = await app.msg("nativeOut");
  app.send({ t: "nativeBuffer", frames: 1 << 20 });
  const bBig = await app.msg("nativeOut");
  ok(b128.out.buffer === 128 && bBig.out.buffer === bBig.out.max, "Buffer Size changes it, within what the output allows", `${b128.out.buffer}, ${bBig.out.buffer}`);
  app.send({ t: "nativeBuffer", frames: 512 });
  await app.msg("nativeOut");

  const absent = "f".repeat(64);
  app.send({ t: "nativeSong", snap: snapshot([[0, 0, 96000], [1, 96000, 48000]]).toString("base64"), sources: [[0, sum], [1, absent]] });
  await new Promise((r) => setTimeout(r, 300));  // the sine decodes on the loader thread
  app.send({ t: "nativePlay", from: 0 });
  let first = null, last = null, peak = 0, master = 0, missing = [];
  const until = Date.now() + 1500;
  while (Date.now() < until) {
    const s = await app.next((m) => m.t === "nativeState", false, 2000);
    if (s.playing) first ??= s;
    last = s;
    peak = Math.max(peak, s.peaks[0] ?? 0);
    master = Math.max(master, s.peaks[s.peaks.length - 1] ?? 0);
    missing.push(...s.missing);
  }
  const secs = (last.pos - first.pos) / 48000;
  ok(first && last.playing && secs > 1.0 && secs < 1.7, "it plays: the playhead moves in real time", `${secs.toFixed(2)} s of song in about 1.4 s`);
  ok(Math.abs(peak - 0.5) < 0.02, "the track's meter reads the sine (0.5)", peak.toFixed(4));
  ok(Math.abs(master - 0.5) < 0.02, "and Main's", master.toFixed(4));
  ok(missing.length === 1 && missing[0] === absent, "a file not in the folder is reported once", missing.join(","));

  app.send({ t: "nativeStop" });
  const stopped = await app.next((m) => m.t === "nativeState" && !m.playing, false, 2000);
  ok(!stopped.playing, "Stop stops");

  // Phase 2: the window's chain for the track (as its Track View makes it), the song naming its link.
  const gainState = Buffer.alloc(5); gainState.writeFloatLE(0.25, 0);  // Test Gain x0.5
  app.send({ t: "chain", track: "t1", project: "p1", projectName: "Native Song", rate: 48000,
    slots: [{ key: "a", plugin: "Test:Bridge:Delay:1" }, { key: "b", plugin: "Test:Bridge:Gain:1", state: gainState.toString("base64") }] });
  let chain = await app.msg("chain");
  while (chain.slots?.some((x) => x.status !== "ok")) chain = await app.msg("chain");
  ok(chain.latency === 1000, "the window's chain loads", `latency ${chain.latency}`);
  app.send({ t: "nativeSong", snap: snapshot([[0, 0, 96000]], 0).toString("base64"), sources: [[0, sum]], links: { t1: 0 } });
  await new Promise((r) => setTimeout(r, 200));
  app.send({ t: "nativePlay", from: 0, bpm: 120, num: 4, den: 4 });
  let fxPeak = 0, fxFirst = null, fxLast = null;
  const fxUntil = Date.now() + 1500;
  while (Date.now() < fxUntil) {
    const s = await app.next((m) => m.t === "nativeState", false, 2000);
    if (s.playing && s.pos > 0) fxFirst ??= s;
    fxLast = s;
    if (s.pos > 24000) fxPeak = Math.max(fxPeak, s.peaks[0] ?? 0);  // past the cue
  }
  ok(fxFirst && fxLast.playing && fxLast.pos > 24000, "it plays with the plug-in track", `at ${fxLast?.pos}`);
  ok(Math.abs(fxPeak - 0.25) < 0.01, "the track plays through its chain (Test Gain halves the sine: 0.25)", fxPeak.toFixed(4));
  // Live edits (Leo 2026-11-29): new settings go into the plug-in that plays (setState), no new copy, and the
  // track being touched (nativeFocus) leads by little, so they're heard much sooner than with the safe lead.
  app.send({ t: "nativeLoop", on: true, start: 0, end: 96000 });
  await new Promise((r) => setTimeout(r, 400));
  const gainTo = async (v, heard) => {
    const st = Buffer.alloc(5); st.writeFloatLE(v, 0);
    const sentAt = Date.now();
    let reloaded = false;
    app.send({ t: "setState", track: "t1", key: "b", data: st.toString("base64") });
    while (Date.now() < sentAt + 1500) {
      const m = await app.next((x) => x.t === "nativeState" || x.t === "chain", false, 2000);
      if (m.t === "chain") reloaded = true;
      else if (heard(m.peaks[0] ?? 0)) return { ms: Date.now() - sentAt, reloaded };
    }
    return { ms: -1, reloaded };
  };
  const safe = await gainTo(0.5, (p) => p > 0.45);  // x1: the sine's 0.5
  app.send({ t: "nativeFocus", tracks: ["t1"] });
  await new Promise((r) => setTimeout(r, 400));
  const live = await gainTo(0.25, (p) => p > 0 && p < 0.3);  // back to x0.5
  ok(safe.ms > 0 && live.ms > 0 && !safe.reloaded && !live.reloaded, "new settings go into the playing plug-in (Test Gain heard changing, no chain reload)");
  ok(live.ms < safe.ms && live.ms < 250, "a track being touched hears them sooner", `${safe.ms} ms with the safe lead, ${live.ms} ms touched`);
  app.send({ t: "nativeLoop", on: false, start: 0, end: 96000 });
  app.send({ t: "nativeFocus", tracks: [] });
  app.send({ t: "nativeStop" });
  await app.next((m) => m.t === "nativeState" && !m.playing, false, 2000);

  // Phase 3, instruments (Leo 2026-11-28): a MIDI track's notes go to its chain's first plug-in, Test Synth
  // (a square wave at 0.25 per held note), as note on/off with the blocks; no test tone.
  app.send({ t: "chain", track: "t1", project: "p1", projectName: "Native Song", rate: 48000, slots: [{ key: "s", plugin: "Test:Bridge:Synth:1" }] });
  chain = await app.msg("chain");
  while (chain.slots?.some((x) => x.status !== "ok")) chain = await app.msg("chain");
  app.send({ t: "nativeSong", snap: snapshot([], 0, [[24000, 96000, 60, 60, true]]).toString("base64"), sources: [], links: { t1: 0 } });
  await new Promise((r) => setTimeout(r, 200));
  app.send({ t: "nativePlay", from: 0, bpm: 120, num: 4, den: 4 });
  let synthPeak = 0, synthLast = null;
  const synthUntil = Date.now() + 1500;
  while (Date.now() < synthUntil) {
    const s = await app.next((m) => m.t === "nativeState", false, 2000);
    synthLast = s;
    if (s.pos > 30000 && s.pos < 110000) synthPeak = Math.max(synthPeak, s.peaks[0] ?? 0);
  }
  ok(synthLast?.playing && Math.abs(synthPeak - 0.25) < 0.01, "a note plays through the track's instrument (Test Synth's square: 0.25, not the tone's 0.14 sine)", synthPeak.toFixed(4));
  app.send({ t: "nativeStop" });
  await app.next((m) => m.t === "nativeState" && !m.playing, false, 2000);

  // Live edits (Leo 2026-11-29): play from inside a long note and it sounds at once (note chasing); a new
  // instrument in its place while it plays (another plug-in's preset, Reload) gets the held note too.
  app.send({ t: "nativeSong", snap: snapshot([], 0, [[0, 48000 * 10, 60, 60, true]]).toString("base64"), sources: [], links: { t1: 0 } });
  await new Promise((r) => setTimeout(r, 200));
  app.send({ t: "nativePlay", from: 48000 * 2, bpm: 120, num: 4, den: 4 });
  const playedAt = Date.now();
  let chased = 0;
  for (const until = Date.now() + 1000; Date.now() < until;) {
    const s = await app.next((m) => m.t === "nativeState", false, 2000);
    if (s.playing && s.pos > 48000 * 2 + 4800) chased = Math.max(chased, s.peaks[0] ?? 0);
  }
  ok(Math.abs(chased - 0.25) < 0.01, "playing from inside a long note sounds it (note chasing)", chased.toFixed(4));
  app.send({ t: "chain", track: "t1", project: "p1", projectName: "Native Song", rate: 48000, slots: [{ key: "s2", plugin: "Test:Bridge:Synth:1" }] });
  chain = await app.msg("chain");
  while (chain.slots?.some((x) => x.status !== "ok")) chain = await app.msg("chain");
  // Only what plays a lead past the swap counts (queued readings from before are the old instrument's).
  const readyAt = 48000 * 2 + ((Date.now() - playedAt) / 1000) * 48000;  // where it plays now, by the clock
  let after = Infinity, counted = 0;
  for (const until = Date.now() + 1200; Date.now() < until;) {
    const s = await app.next((m) => m.t === "nativeState", false, 2000);
    if (s.pos < readyAt + 48000 * 0.5) continue;
    after = Math.min(after, s.peaks[0] ?? 0);
    counted++;
  }
  if (!counted) after = 0;
  ok(Math.abs(after - 0.25) < 0.01, "a new instrument in the slot plays the note already held", after.toFixed(4));
  app.send({ t: "nativeStop" });
  await app.next((m) => m.t === "nativeState" && !m.playing, false, 2000);

  // Stopped, the track the controllers play runs its instrument live (live edits 5): a note from the
  // controller sounds at once, at the output's own pace, and stops with its note-off.
  app.send({ t: "midiOn" });
  await app.next((m) => m.t === "midiPorts", false, 3000);
  app.send({ t: "midiThru", track: "t1" });
  await new Promise((r) => setTimeout(r, 300));
  const sentAt = Date.now();
  app.send({ t: "midiTest", port: "Togeda Test Controller", d: [0x90, 64, 100] });
  let heardIn = -1, stoppedPeak = 0;
  for (const until = Date.now() + 1000; Date.now() < until;) {
    const s = await app.next((m) => m.t === "nativeState", false, 2000);
    if (!s.playing && (s.peaks[0] ?? 0) > 0.2) { stoppedPeak = s.peaks[0]; if (heardIn < 0) heardIn = Date.now() - sentAt; }
  }
  ok(Math.abs(stoppedPeak - 0.25) < 0.01, "stopped, a controller's note plays the track's instrument", `${stoppedPeak.toFixed(4)}, meter first moved after ${heardIn} ms`);
  app.send({ t: "midiTest", port: "Togeda Test Controller", d: [0x80, 64, 0] });
  const quietNow = await app.next((m) => m.t === "nativeState" && (m.peaks[0] ?? 0) < 0.01, false, 2000).catch(() => null);
  ok(!!quietNow, "and its note-off stops it");
  // Idle (no event for Chain::kLiveIdleMs, nothing held, silent) the chain isn't run; the next note wakes it.
  await new Promise((r) => setTimeout(r, 3600));
  app.send({ t: "midiTest", port: "Togeda Test Controller", d: [0x90, 64, 100] });
  const woke = await app.next((m) => m.t === "nativeState" && !m.playing && Math.abs((m.peaks[0] ?? 0) - 0.25) < 0.01, false, 2000).catch(() => null);
  ok(!!woke, "after it went idle, the next note plays at once");
  app.send({ t: "midiTest", port: "Togeda Test Controller", d: [0x80, 64, 0] });
  app.send({ t: "midiThru", track: null });

  app.send({ t: "nativeOff" });
  const off = await app.msg("native");
  ok(off.on === false, "Native turns off");
  app.close();
  browser.close();
} catch (e) {
  ok(false, `threw: ${e.message}`);
  console.log(log);
} finally {
  proc.kill();
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

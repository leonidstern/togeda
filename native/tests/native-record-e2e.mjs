// Recording in the native engine (Leo 2026-11-10, recording recs 1, 2 and
// 8): daw-bridge-headless with the loop-back test gear (DAW_BRIDGE_HW=
// loop:2000), whose Out 1-2 is also where the null output plays, as when the
// Mac's output is the audio interface. A song of clicks on the beats plays
// in Native:
//  - a take from the track's output lands with its clicks on the beats;
//  - Calibrate measures the interface's round trip (a click out of Out 3-4,
//    back in In 3-4), and a take from In 1-2 (the song coming back through
//    the cable at half level) lands with its clicks on the beats too;
//  - input monitoring plays In 7-8 into Main at the track's fader;
//  - a Hardware Insert on the track (Out 5-6 back into In 5-6) runs inside
//    the interface's cycle in Native, so its latency is just the round trip
//    (Leo 2026-11-11, "why its 100plus ms?", pick 1), and the song through it
//    still lands on the beats.
// All of it at the engine's 48 kHz and again at 96 kHz (the interface and the
// microphone follow the engine's rate; Leo 2026-12-02, Engine Rate).
//
//   node native/tests/native-record-e2e.mjs <path to daw-bridge-headless> [rate ...]
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect as wsConnect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = Number(process.env.NATIVE_REC_E2E_PORT ?? 47918 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0));  // its own: other tests have 47911-47917
const APP = "http://127.0.0.1:47801";
const CODE = "646464";
const RATES = process.argv.length > 3 ? process.argv.slice(3).map(Number) : [48000, 96000];
let RATE = 48000, BEAT = 24000, FIRST = 12000;  // a click every beat at 120 BPM, the first half a beat in

let failures = 0;
const ok = (cond, what, detail = "") => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`);
  if (!cond) failures++;
};

async function run() {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-native-rec-"));
  const data = path.join(tmp, "data"), songs = path.join(tmp, "Music", "Togeda");
  fs.mkdirSync(data, { recursive: true });
  const proc = spawn(bin, [], {
    env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE,
      DAW_BRIDGE_APP_ORIGIN: APP, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_HW: "loop:2000", DAW_BRIDGE_MIC: "hw" },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const gone = new Promise((r) => proc.once("exit", r));  // from the start: an early exit isn't missed
  let log = "";
  proc.stdout.on("data", (d) => { log += d; });
  proc.stderr.on("data", (d) => { log += d; });
  const deadline = Date.now() + 15000;
  while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  let req = 1;
  async function ask(ws, m, ms = 5000) {
    const r = req++;
    ws.send({ ...m, req: r });
    return ws.next((x) => x.req === r, false, ms);
  }

  /** 16-bit stereo WAV at the engine's rate: one-sample clicks (0.8) on the beats. */
  function clicks(seconds) {
    const frames = seconds * RATE, b = Buffer.alloc(44 + frames * 4);
    b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 4, 4); b.write("WAVE", 8); b.write("fmt ", 12);
    b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(RATE, 24);
    b.writeUInt32LE(RATE * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(frames * 4, 40);
    for (let f = FIRST; f < frames; f += BEAT) { b.writeInt16LE(26214, 44 + f * 4); b.writeInt16LE(26214, 46 + f * 4); }
    return b;
  }

  /** An ESN1 snapshot (native/include/daw/snapshot_io.h): one track, `clips` = [[source, start, length]], `link` its plug-in link. */
  function snapshot(clips, link = -1) {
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
    const head = Buffer.alloc(8);
    head.write("ESN1", 0); head.writeUInt16LE(1, 4); head.writeUInt16LE(0, 6);
    return Buffer.concat([head, ...recs]);
  }

  /** Records `ms` of play from the song's start with `from` ({track} or {pair}); the take and where its clicks are in the song. */
  async function take(app, from, ms) {
    const r = await ask(app, { t: "nativeRec", ...from });
    if (r.t !== "nativeRec") throw new Error(r.message ?? "nativeRec refused");
    app.send({ t: "nativePlay", from: 0, bpm: 120, num: 4, den: 4 });
    await sleep(ms);
    app.send({ t: "nativeStop" });
    const t = await ask(app, { t: "nativeRecStop" }, 5000);
    const parts = [];
    for (let offset = 0, size = 1; offset < size;) {
      const m = await ask(app, { t: "nativeTakeRead", offset });
      const b = Buffer.from(m.data, "base64");
      parts.push(b);
      size = m.size;
      offset += b.length;
      if (!b.length) break;
    }
    app.send({ t: "nativeTakeDone" });
    const buf = Buffer.concat(parts), pcm = new Float32Array(buf.buffer, buf.byteOffset, buf.length / 4);
    const hits = [];
    let peak = 0;
    for (let i = 0; i < pcm.length / 2; i++) {
      const v = Math.abs(pcm[2 * i]);
      peak = Math.max(peak, v);
      if (v > 0.2) { hits.push(t.start + i); i += 1000; }
    }
    return { start: t.start, frames: t.frames, lost: t.lost, hits, peak: +peak.toFixed(3) };
  }
  const onBeats = (hits) => hits.length >= 3 && hits.every((h) => (h - FIRST) % BEAT === 0);

  try {
    const app = await wsConnect({ port: PORT, origin: APP });
    await app.msg("hello");
    app.send({ t: "pair", code: CODE, name: APP });
    await app.msg("paired");
    await app.msg("ready");

    const wav = clicks(6), sum = crypto.createHash("sha256").update(wav).digest("hex");
    const opened = await ask(app, { t: "songOpen", project: "p1", name: "Takes" });
    fs.writeFileSync(path.join(opened.folder, "Audio Files", "Clicks.wav"), wav);  // as the app's own import does
    await ask(app, { t: "songOpen", project: "p1", name: "Takes" });  // takes the file in by its hash
    app.send({ t: "nativeOn", project: "p1", rate: RATE });
    ok((await app.msg("native")).on === true, "Native turns on");
    app.send({ t: "nativeSong", snap: snapshot([[0, 0, 6 * RATE]]).toString("base64"), sources: [[0, sum]] });
    await sleep(300);

    const fromTrack = await take(app, { track: 0 }, 2500);
    ok(fromTrack.start === 0 && fromTrack.frames > RATE && !fromTrack.lost, "a take from the track starts where play started", JSON.stringify({ ...fromTrack, hits: undefined }));
    ok(onBeats(fromTrack.hits) && Math.abs(fromTrack.peak - 0.8) < 0.01, "its clicks are on the beats, at the track's level", JSON.stringify(fromTrack.hits));

    app.send({ t: "hwStatus" });
    await app.msg("hwStatus");
    const cal = await (app.send({ t: "hwCalibrate", out: 1, in: 1 }), app.msg("hwCalibrated", 8000));
    ok(cal.ok && cal.frames >= 2000 && cal.frames < 2600, "Calibrate measures the interface's round trip", JSON.stringify(cal));
    const status = await app.msg("hwStatus");
    ok(status.roundTrip === cal.frames && status.measured === true, "the Audio menu shows it as measured", JSON.stringify({ roundTrip: status.roundTrip, measured: status.measured }));

    const fromInput = await take(app, { pair: 0 }, 2500);
    ok(fromInput.start === 0 && fromInput.frames > RATE && !fromInput.lost, "a take from In 1-2 starts where play started", JSON.stringify({ ...fromInput, hits: undefined }));
    ok(onBeats(fromInput.hits) && Math.abs(fromInput.peak - 0.4) < 0.02, "its clicks (the song back through the cable, at half level) are on the beats", JSON.stringify(fromInput.hits));

    // Outboard gear: the song through a Hardware Insert, Return +6 dB to make up the loop's 6 dB.
    const insert = Buffer.from(JSON.stringify({ v: 1, out: 2, in: 2, return: 20 * Math.log10(2) })).toString("base64");
    app.send({ t: "chain", track: "t1", project: "p1", projectName: "Takes", rate: RATE, slots: [{ key: "hw", plugin: "Hardware:Insert", state: insert }] });
    const chain = await app.next((m) => m.t === "chain" && m.track === "t1" && m.slots.every((x) => x.status === "ok"), false, 8000);
    ok(chain.latency > cal.frames + 4096, "for the page's own stream the insert's latency has the pipe on top of the round trip", `${chain.latency}`);
    app.texts.splice(0);
    app.send({ t: "nativeSong", snap: snapshot([[0, 0, 6 * RATE]], 0).toString("base64"), sources: [[0, sum]], links: { t1: 0 } });
    const lat = await app.next((m) => m.t === "latency" && m.track === "t1", false, 3000).catch(() => null);
    ok(lat?.samples === cal.frames && lat.lead > 0 && lat.lead <= 2 * 256 + 1024, "in Native it runs inside the interface's cycle: its latency is just the round trip", JSON.stringify(lat));
    await sleep(300);
    const viaGear = await take(app, { pair: 0 }, 2500);
    ok(viaGear.start === 0 && !viaGear.lost, "a take of Main through the gear starts where play started", JSON.stringify({ ...viaGear, hits: undefined }));
    ok(onBeats(viaGear.hits) && Math.abs(viaGear.peak - 0.4) < 0.03, "and the song through the gear lands on the beats", `${viaGear.hits} at ${viaGear.peak}`);
    app.send({ t: "chain", track: "t1", project: "p1", projectName: "Takes", rate: RATE, slots: [] });

    // Monitoring: In 7-8 plays into Main at the track's fader while a click goes round Out 7-8.
    app.send({ t: "nativeSong", snap: snapshot([]).toString("base64"), sources: [] });
    app.send({ t: "nativeMonitor", track: 0, pair: 3 });
    app.send({ t: "nativePlay", from: 0, bpm: 120, num: 4, den: 4 });
    await sleep(300);
    app.texts.splice(0);  // states from before (the last take's peaks)
    app.send({ t: "hwCalibrate", out: 3, in: 3 });
    let main = 0;
    const until = Date.now() + 1500;
    while (Date.now() < until) {
      const s = await app.next((m) => m.t === "nativeState", false, 2000);
      main = Math.max(main, s.peaks[s.peaks.length - 1] ?? 0);
    }
    ok(Math.abs(main - 0.25) < 0.02, "input monitoring plays In 7-8 into Main", main.toFixed(3));
    app.send({ t: "nativeMonitor", track: -1 });
    app.send({ t: "nativeStop" });

    // The microphone in Native (rec 18): here the test interface's In 1-2, which hears the Mac's output (Out 1-2)
    // 2000 frames later. Calibrate beeps out of Native into it; a take from it lands on the beats.
    app.send({ t: "nativeSong", snap: snapshot([[0, 0, 6 * RATE]]).toString("base64"), sources: [[0, sum]] });
    await sleep(300);
    const micCal = await ask(app, { t: "nativeMicCalibrate" }, 8000);
    ok(micCal.t === "nativeMicCalibrated" && micCal.ok && micCal.frames >= 2000 && micCal.frames < 2600, "Calibrate hears its beep through the microphone", JSON.stringify(micCal));
    const fromMic = await take(app, { mic: true }, 2500);
    ok(fromMic.start === 0 && fromMic.frames > RATE && !fromMic.lost, "a take from the microphone starts where play started", JSON.stringify({ ...fromMic, hits: undefined }));
    ok(onBeats(fromMic.hits) && Math.abs(fromMic.peak - 0.4) < 0.02, "its clicks (the song heard by the microphone) are on the beats", JSON.stringify(fromMic.hits));

    app.send({ t: "nativeOff" });
    await app.msg("native");
    app.close();
  } catch (e) {
    ok(false, `threw: ${e.message}`);
    console.log(log);
  } finally {
    proc.kill();
    await gone;  // its port is free for the next rate
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

for (const rate of RATES) {
  RATE = rate, BEAT = rate / 2, FIRST = rate / 4;
  console.log(`-- engine at ${rate / 1000} kHz`);
  await run();
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

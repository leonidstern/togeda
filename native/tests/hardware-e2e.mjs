// Outboard gear (plugin_host/Hardware.h) against the headless build's loop-back
// test gear (DAW_BRIDGE_HW=loop:2000): an interface whose outputs come back
// into its inputs 2000 frames later at half the level, and a test synth that
// clicks into inputs 7-8 2300 frames after a note-on and on each beat while it
// follows MIDI Clock.
//
// Hardware Insert: Ping finds the round trip (an estimate before), the chain
// reports it as latency (plus the pipe: the page's own stream, not Native's) and a lead for play, a render (an export, Commit) comes back
// from the gear lined up to the frame, a live stream too after its pre-roll,
// and on another Mac the insert passes the track through untouched until Use
// on This Mac. Hardware Instrument: Ping by a note, then MIDI Clock puts the
// synth's beats on the song's beats.
//
//   node native/tests/hardware-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { block, connect as wsConnect, parseOut } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47916 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0), CODE = "246802", ORIGIN = "http://localhost:5173";
const LOOP = 2000, PREROLL = 12000;
let PIPE = 0;  // a block (up to 4096 frames) and two interface cycles, on top of the round trip
const EST = 2 * 256 + 96;  // Delay 0: the round trip estimated, two of the loop's 256-frame cycles and 96
const data = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-hw-"));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

const signal = (seed, n) => {
  const l = new Float32Array(n), r = new Float32Array(n);
  let x = seed;
  for (let i = 0; i < n; i++) { x = (x * 1103515245 + 12345) >>> 0; l[i] = ((x >>> 8) / 2 ** 24 - 0.5) * 0.5; r[i] = -l[i] * 0.5; }
  return { l, r };
};

/** Streams `sig` from `pos` in blocks of `size` (the page's renders send 4096) (bpm, timeline = pos); output by stream position once `expect` frames are back. */
async function stream(ws, s, epoch, pos, sig, expect, size = 1024, timeout = 6000) {
  const got = new Map();
  for (let o = 0; o < sig.l.length; o += size)
    ws.send(block({ stream: s, epoch, pos: pos + o, left: sig.l.subarray(o, o + size), right: sig.r.subarray(o, o + size) }), true);
  let total = 0;
  try {
    while (total < expect) {
      const out = parseOut(await ws.next((b) => b.readInt32LE(4) === epoch, true, timeout));
      if (out.stream !== s) continue;
      for (let i = 0; i < out.frames; i++) got.set(out.pos + i, [out.left[i], out.right[i]]);
      total += out.frames;
    }
  } catch { /* timed out: what came back */ }
  return got;
}
function compare(got, pos, sig, gain, from, upTo) {
  let bad = 0, missing = 0, first = -1;
  for (let k = from; k < upTo; k++) {
    const v = got.get(pos + k);
    if (!v) { missing++; continue; }
    if (Math.abs(v[0] - sig.l[k] * gain) > 1e-6 || Math.abs(v[1] - sig.r[k] * gain) > 1e-6) {
      if (first < 0) first = k;
      bad++;
    }
  }
  return { bad, missing, first };
}

const proc = spawn(bin, [], {
  env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: ORIGIN,
    DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_HW: `loop:${LOOP}`, DAW_BRIDGE_HW_MAC: "Test Mac" },
  stdio: ["ignore", "pipe", "pipe"],
});
let log = "";
proc.stdout.on("data", (d) => (log += d));
proc.stderr.on("data", (d) => (log += d));
for (let t = Date.now(); !log.includes("listening") && Date.now() - t < 15000;) await sleep(50);

try {
  const ws = await wsConnect({ port: PORT, origin: ORIGIN });
  const hello = await ws.msg("hello");
  ok(hello.formats.includes("Hardware"), `the app offers the Hardware format: ${hello.formats}`);
  ws.send({ t: "pair", code: CODE, name: "hardware test" });
  await ws.msg("paired");
  await ws.msg("ready");
  ws.send({ t: "plugins" });
  let plugins = await ws.msg("plugins");
  while (plugins.scanning) plugins = await ws.msg("plugins");
  const ids = plugins.list.map((p) => p.id);
  ok(ids.includes("Hardware:Insert") && ids.includes("Hardware:Instrument"), "Hardware Insert and Hardware Instrument are in the plug-in list");

  ws.send({ t: "hwStatus" });
  let st = await ws.msg("hwStatus");
  ok(st.devices.some((d) => d.name === "Togeda Test Interface" && d.ins === 8) && !st.open && st.mac === "Test Mac",
    `Hardware Interface lists the interface, closed with no hardware plug-in: ${JSON.stringify(st)}`);

  // ---- Hardware Insert on Out 1-2 / In 1-2 ----
  const insertState = (o = {}) => Buffer.from(JSON.stringify({ v: 1, out: 0, in: 0, ...o })).toString("base64");
  const chainOf = (track, pred) => ws.next((m) => (m.t === "chain" && m.track === track && pred(m)) || m.t === "error", false, 8000);
  const spec = (track, state) => ({ t: "chain", track, project: "p1", projectName: "Test", rate: 48000,
    slots: [{ key: "hw", plugin: "Hardware:Insert", state }] });
  ws.send(spec("t1", insertState()));
  let chain = await chainOf("t1", (m) => m.slots.every((s) => s.status === "ok"));
  const t1 = chain.stream;
  PIPE = chain.latency - EST;
  ok(PIPE >= 4096 + 512 && PIPE < 8192 && chain.lead > 0, `an insert loads: latency ${chain.latency} (the estimated round trip and the pipe, Delay 0), lead ${chain.lead}`);
  st = await ws.next((m) => m.t === "hwStatus" && m.open, false, 5000).catch(() => null);
  ok(st?.device?.name === "Togeda Test Interface", "the interface opens while a hardware plug-in exists, and the page hears so");

  ws.send({ t: "hw", track: "t1", key: "hw", op: "ping" });
  const ping = await ws.next((m) => m.t === "hwPing" || m.t === "error", false, 5000);
  ok(ping.ok && ping.frames === LOOP, `Ping measures the round trip: ${JSON.stringify(ping)}`);
  const lat = await ws.next((m) => m.t === "latency" && m.track === "t1", false, 3000).catch(() => null);
  ok(lat?.samples === LOOP + PIPE && lat.realign && lat.lead > 0, `the round trip goes into the chain's latency: ${JSON.stringify(lat)}`);
  await ws.next((m) => m.t === "dirty" && m.key === "hw", false, 2000).then(() => ok(true, "Ping marks the settings to save"), () => ok(false, "Ping marks the settings to save"));
  ws.send({ t: "state", track: "t1", key: "hw" });
  const saved = JSON.parse(Buffer.from((await ws.msg("state")).data, "base64").toString());
  ok(saved.delay === LOOP && saved.mac?.length >= 16 && saved.macName === "Test Mac", `its settings keep the Delay and this Mac: ${JSON.stringify(saved)}`);

  // A render (an export, Commit): every frame back from the gear, at half the level (the loop takes 6 dB off), in place.
  ws.send(spec("render:t1", insertState({ delay: LOOP })));
  chain = await chainOf("render:t1", (m) => m.slots.every((s) => s.status === "ok"));
  const sig = signal(3, 1024 * 40);
  const latency = chain.latency;  // Delay (the round trip) and the pipe
  const t0 = Date.now();
  let got = await stream(ws, chain.stream, 1, 0, sig, sig.l.length - latency, 4096);
  const took = Date.now() - t0;
  let r = compare(got, 0, sig, 0.5, 0, sig.l.length - latency);
  ok(r.bad === 0 && r.missing === 0, `a render comes back from the gear lined up (${r.bad} frames off from ${r.first}, ${r.missing} missing)`);
  // Nothing missed its moment (Leo 2026-11-28, pick 13: the page prints again when something did).
  ws.send({ t: "renderLate", track: "render:t1" });
  const late0 = await ws.next((m) => m.t === "renderLate" && m.track === "render:t1", false, 2000);
  ok(late0.count === 0, `a render sent in time misses nothing (${late0.count})`);
  ws.send({ t: "unchain", track: "render:t1" });  // the export is done: playback takes Out 1-2 back
  // A hiccup: half a render, a 400 ms stall (blocks miss their moment through the gear), the rest. Counted.
  ws.send(spec("render:t9", insertState({ delay: LOOP })));
  const c9 = await chainOf("render:t9", (m) => m.slots.every((s) => s.status === "ok"));
  const half = 1024 * 16, sigH = signal(9, half * 2);
  for (let o = 0; o < half * 2; o += 4096) {
    if (o === half) await new Promise((res) => setTimeout(res, 400));
    ws.send(block({ stream: c9.stream, epoch: 9, pos: o, left: sigH.l.subarray(o, o + 4096), right: sigH.r.subarray(o, o + 4096) }), true);
  }
  for (let back = 0; back < half * 2 - c9.latency;) back += parseOut(await ws.next((b) => b.readInt32LE(4) === 9, true, 6000)).frames;
  ws.send({ t: "renderLate", track: "render:t9" });
  const late9 = await ws.next((m) => m.t === "renderLate" && m.track === "render:t9", false, 2000);
  ok(late9.count > 0, `a render that stalls mid-way counts its late blocks, so the page prints again (${late9.count})`);
  ws.send({ t: "unchain", track: "render:t9" });
  ok(took > ((sig.l.length - latency) / 48000) * 1000 * 0.8 && took < 3000, `in real time: ${sig.l.length} frames took ${took} ms`);

  // Send, Return, Mix: -6 dB out, +6 dB back, half wet.
  ws.send({ t: "params", track: "t1", key: "hw" });
  const params = (await ws.msg("params")).list;
  ok(["Output", "Input", "Send", "Return", "Mix", "Invert", "Delay", "Mac"].every((n) => params.some((p) => p.name === n)),
    `the insert's controls: ${params.map((p) => `${p.name} ${p.text}`).join(", ")}`);

  // A live stream: the pre-roll isn't sent to the gear, the rest comes back in place.
  const live = signal(4, 1024 * 40);
  got = await stream(ws, t1, 2, 0, live, live.l.length - latency);
  r = compare(got, 0, live, 0.5, PREROLL + latency, live.l.length - latency);
  ok(r.bad === 0 && r.missing === 0, `live playback after the pre-roll is lined up (${r.bad} off from ${r.first}, ${r.missing} missing)`);

  // On another Mac: the track plays through untouched, latency 0, until Use on This Mac.
  ws.send(spec("t2", insertState({ mac: "0123456789abcdef0123", macName: "Anna's Mac Studio", delay: LOOP })));
  chain = await chainOf("t2", (m) => m.slots.every((s) => s.status === "ok"));
  ok(chain.latency === 0, `on another Mac the insert adds no latency (${chain.latency})`);
  ws.send({ t: "hw", track: "t2", key: "hw" });
  let info = await ws.next((m) => m.t === "hw" && m.track === "t2", false, 3000);
  ok(!info.here && info.mac === "Anna's Mac Studio", `it says where the gear is: ${JSON.stringify(info)}`);
  const dry = signal(5, 1024 * 8);
  got = await stream(ws, chain.stream, 1, 0, dry, dry.l.length);
  r = compare(got, 0, dry, 1, 0, dry.l.length);
  ok(r.bad === 0 && r.missing === 0, `and passes the track through untouched (${r.bad} off)`);
  ws.send(spec("render:t2", insertState({ mac: "0123456789abcdef0123", macName: "Anna's Mac Studio", delay: LOOP })));
  const away = await chainOf("render:t2", (m) => m.slots.every((s) => s.status !== "loading"));
  ok(away.slots[0].status === "away" && /Anna's Mac Studio/.test(away.slots[0].error),
    `an export or Commit here fails, naming where the gear is: ${JSON.stringify(away.slots[0])}`);
  ws.send({ t: "unchain", track: "render:t2" });
  ws.send({ t: "hw", track: "t2", key: "hw", op: "here" });
  info = await ws.next((m) => m.t === "hw" && m.track === "t2", false, 3000);
  const lat2 = await ws.next((m) => m.t === "latency" && m.track === "t2", false, 3000).catch(() => null);
  ok(info.here && info.mac === "Test Mac" && lat2?.samples === LOOP + PIPE, `Use on This Mac takes the gear over here: ${JSON.stringify(info)}, latency ${lat2?.samples}`);

  // ---- Hardware Instrument: the test synth on In 7-8 ----
  const instState = Buffer.from(JSON.stringify({ v: 1, in: 3, port: "Togeda Test Synth", channel: 0 })).toString("base64");
  ws.send({ t: "chain", track: "t3", project: "p1", projectName: "Test", rate: 48000, slots: [{ key: "hw", plugin: "Hardware:Instrument", state: instState }] });
  chain = await chainOf("t3", (m) => m.slots.every((s) => s.status === "ok"));
  ws.send({ t: "hw", track: "t3", key: "hw" });
  info = await ws.next((m) => m.t === "hw" && m.track === "t3", false, 3000);
  ok(info.instrument && info.port === "Togeda Test Synth", `an instrument plays a MIDI port: ${JSON.stringify(info)}`);
  ws.send({ t: "hw", track: "t3", key: "hw", op: "ping" });
  const ping2 = await ws.next((m) => m.t === "hwPing" && m.track === "t3", false, 5000);
  ok(ping2.ok && ping2.frames === LOOP + 300, `Ping by a note measures the synth's round trip: ${JSON.stringify(ping2)}`);
  const lat3 = await ws.next((m) => m.t === "latency" && m.track === "t3", false, 3000).catch(() => null);
  ws.send({ t: "chain", track: "render:t3", project: "p1", projectName: "Test", rate: 48000,
    slots: [{ key: "hw", plugin: "Hardware:Instrument", state: Buffer.from(JSON.stringify({ v: 1, in: 3, port: "Togeda Test Synth", delay: LOOP + 300 })).toString("base64") }] });
  chain = await chainOf("render:t3", (m) => m.slots.every((s) => s.status === "ok"));
  const silent = { l: new Float32Array(1024 * 60), r: new Float32Array(1024 * 60) };  // a track with no clips: 1.28 s at 120 BPM
  const t1i = Date.now();
  got = await stream(ws, chain.stream, 1, 0, silent, silent.l.length - (LOOP + 300 + PIPE), 4096);
  console.log(`  (instrument render: ${Date.now() - t1i} ms for ${silent.l.length} frames)`);
  const hits = [];
  for (let k = 0; k < silent.l.length - (LOOP + 300 + PIPE); k++) if (Math.abs(got.get(k)?.[0] ?? 0) > 0.25) hits.push(k);
  ok(JSON.stringify(hits) === JSON.stringify([0, 24000, 48000]), `MIDI Clock puts the synth's beats on the song's beats (120 BPM: 0, 24000, 48000): ${hits}, latency ${lat3?.samples}`);

  // Live, as the page plays a track with no clips: blocks of 1024 after a
  // pre-roll, the timeline starting PREROLL before the play position.
  ws.send({ t: "chain", track: "t4", project: "p1", projectName: "Test", rate: 48000,
    slots: [{ key: "hw", plugin: "Hardware:Instrument", state: Buffer.from(JSON.stringify({ v: 1, in: 3, port: "Togeda Test Synth", delay: LOOP + 300 })).toString("base64") }] });
  chain = await chainOf("t4", (m) => m.slots.every((s) => s.status === "ok"));
  const lat4 = chain.latency;
  const quiet = { l: new Float32Array(1024 * 80), r: new Float32Array(1024 * 80) };
  // Beats heard (timeline frames) in a live epoch's output, labeled by input position.
  const liveBeats = async (epoch, send) => {
    const got = new Map();
    const reading = (async () => {
      try {
        for (let total = 0; total < quiet.l.length - lat4;) {
          const out = parseOut(await ws.next((b) => b.readInt32LE(4) === epoch, true, 6000));
          if (out.stream !== chain.stream) continue;
          for (let i = 0; i < out.frames; i++) got.set(out.pos + i, out.left[i]);
          total += out.frames;
        }
      } catch { /* timed out */ }
    })();
    await send((o) => ws.send(block({ stream: chain.stream, epoch, pos: o, timeline: o - PREROLL, left: quiet.l.subarray(o, o + 1024), right: quiet.r.subarray(o, o + 1024) }), true));
    await reading;
    const hits = [];
    for (const [k, v] of [...got].sort((a, b) => a[0] - b[0])) if (Math.abs(v) > 0.25 && (!hits.length || k - hits.at(-1) > 1000)) hits.push(k);
    return hits.map((k) => k - PREROLL).filter((b) => b >= 0);
  };
  const beats4 = await liveBeats(1, async (put) => { for (let o = 0; o < quiet.l.length; o += 1024) put(o); });
  ok(beats4.length >= 2 && beats4.every((b, i) => b === i * 24000), `live, MIDI Clock keeps the synth on every beat after the pre-roll (0, 24000, ...): ${beats4}`);
  // As the page plays: the pre-roll and cue at once, then the play starts a
  // while later and the rest follows in real time. The gear goes on from
  // there instead of into the past, the synth back on the beat.
  const beats5 = await liveBeats(2, async (put) => {
    let o = 0;
    for (; o < PREROLL + 4096; o += 1024) put(o);
    await sleep(400);
    for (const t0 = Date.now(), o0 = o; o < quiet.l.length; o += 1024) {
      put(o);
      const ahead = (o - o0) / 48 - (Date.now() - t0) - 150;  // 150 ms ahead of real time, as the page's horizon
      if (ahead > 0) await sleep(ahead);
    }
  });
  ok(beats5.length >= 2 && beats5.every((b) => b % 24000 === 0) && beats5.includes(48000),
    `live, a play that starts late still gets the synth's beats on the beats: ${beats5}`);

  ws.close();
} catch (e) {
  console.log(`FAIL ${e.stack || e}`);
  failures++;
} finally {
  proc.kill();
}
if (failures) console.log(log.split("\n").slice(-30).join("\n"));
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

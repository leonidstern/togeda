// Scheduling bench for Togeda Bridge: 8 tracks × 2 test plug-ins streamed in
// real time while every core is busy with other work, once with the old
// thread priority (DAW_BRIDGE_RT=0) and once with real-time chain threads
// (core/Realtime.cpp). One line per run: round trips, late blocks, CPU.
//
//   node bridge/tests/bridge-bench.mjs <path to daw-bridge-headless> [seconds] [load]
//
// load: DAW_BRIDGE_TEST_LOAD, multiply-adds per sample in each test plug-in.
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { block, connect } from "./ws.mjs";

const bin = process.argv[2];
const SECONDS = Number(process.argv[3] ?? 15);
const LOAD = process.argv[4] ?? "400";
const TRACKS = 8, FRAMES = 1024, RATE = 48000, PORT = 47913 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0), CODE = "246810";
const ORIGIN = "http://localhost:5173";
const BLOCK_MS = (FRAMES / RATE) * 1000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function run(rt) {
  const data = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-bench-"));
  const proc = spawn(bin, [], {
    env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE,
      DAW_BRIDGE_ORIGINS: ORIGIN, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_TEST_LOAD: LOAD, DAW_BRIDGE_RT: rt ? "1" : "0" },
    stdio: ["ignore", "pipe", "inherit"],
  });
  // Everything started is stopped in `finally`, whatever fails in between: a bridge left
  // running holds the port, and the CPU workers would spin on.
  const hogs = [];
  let ws = null;
  try {
    let out = "";
    proc.stdout.on("data", (d) => (out += d));
    for (let t = Date.now(); !out.includes("listening") && Date.now() - t < 15000;) await sleep(50);
    if (!out.includes("listening")) throw new Error(`the bridge didn't start: ${out}`);
    ws = await connect({ port: PORT, data, origin: ORIGIN });
    await ws.msg("hello");
    ws.send({ t: "pair", code: CODE, name: "bench" });
    await ws.msg("ready");
    const streams = [];
    for (let k = 0; k < TRACKS; k++) {
      ws.send({ t: "chain", track: `t${k}`, project: "bench", projectName: "Bench", rate: RATE,
        slots: [{ key: "a", plugin: "Test:Bridge:Delay:1" }, { key: "b", plugin: "Test:Bridge:Gain:1" }] });
      let c = await ws.next((m) => m.t === "chain" && m.track === `t${k}`);
      while (c.slots.some((s) => s.status !== "ok")) c = await ws.next((m) => m.t === "chain" && m.track === `t${k}`);
      streams.push(c.stream);
    }

    // Every core busy at normal priority, as with a browser and other apps open.
    for (let i = 0; i < os.availableParallelism(); i++)
      hogs.push(spawn(process.execPath, ["-e", "for(;;){}"], { stdio: "ignore" }));

    const l = new Float32Array(FRAMES).map((_, i) => Math.sin(i / 20) * 0.3), r = l.slice();
    const rtts = [], cpu = [];
    // Each measured block by stream and send time (the bridge returns the stamp, and its audio at the
    // chain's delayed positions, so the position can't name it): waiting until it comes back. One that
    // doesn't come back inside its own 300 ms is missed, whenever the sending window ended.
    const pending = new Map();
    let measured = 0, lastSend = 0;
    const warm = 2000, t0 = performance.now();
    let sent = 0;
    ws.bins.length = 0;
    // Stamp arrival in the socket handler, not the send loop below: its 2 ms
    // sleep is ~16 ms on Windows and would round every round trip up to that.
    ws.onBin = (b) => {
      const at = b.readDoubleLE(48);
      const key = `${b.readUInt16LE(2)}:${at}`;
      if (!pending.has(key)) return;  // a warm-up block, or the rest of a split one
      pending.delete(key);
      rtts.push(performance.now() - at);
    };
    while (performance.now() - t0 < SECONDS * 1000 + warm) {
      // Blocks as the browser sends them: one per track every 21.3 ms, on time.
      const due = Math.floor((performance.now() - t0) / BLOCK_MS);
      for (; sent <= due; sent++)
        for (const s of streams) {
          const b = block({ stream: s, epoch: 1, pos: sent * FRAMES, left: l, right: r });
          const at = b.readDoubleLE(48);
          if (at - t0 > warm) {
            pending.set(`${s}:${at}`, at);
            measured++;
            lastSend = at;
          }
          ws.send(b, true);
        }
      for (const m of ws.texts.splice(0)) if (m.t === "stats" && performance.now() - t0 > warm) cpu.push(m.cpu);
      await sleep(2);
    }
    // Keep receiving until every measured block is back or has had its 300 ms.
    while (pending.size && performance.now() < lastSend + 300) await sleep(5);
    const missing = pending.size;  // never came back: late, and missed

    rtts.sort((a, b) => a - b);
    const q = (p) => rtts[Math.min(rtts.length - 1, Math.floor(p * rtts.length))] ?? NaN;
    const late = rtts.filter((x) => x > BLOCK_MS).length + missing, missed = rtts.filter((x) => x > 300).length + missing;
    const avg = cpu.length ? cpu.reduce((a, b) => a + b, 0) / cpu.length : NaN;
    console.log(`${os.platform()} ${os.arch()}, ${os.availableParallelism()} cores, ${rt ? "real-time threads" : "old priority     "}: ` +
      `round trip p50 ${q(0.5).toFixed(1)} ms, p99 ${q(0.99).toFixed(1)} ms, max ${rtts.at(-1)?.toFixed(0)} ms; ` +
      `late (> one block, ${BLOCK_MS.toFixed(1)} ms) ${late}, missed (> 300 ms or never back) ${missed}, ` +
      `of ${rtts.length}/${measured} blocks; bridge CPU ${avg.toFixed(0)}% of a core`);
  } finally {
    hogs.forEach((h) => h.kill());
    ws?.close();
    proc.kill();
    await new Promise((r) => (proc.exitCode !== null || proc.signalCode !== null ? r() : proc.once("exit", r)));
  }
}

await run(false);
await run(true);
process.exit(0);

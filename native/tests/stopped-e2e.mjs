// A plug-in that stops working (option 14 of the 2026-10-29 performance
// page): daw-bridge-headless with DAW_BRIDGE_TEST_BREAK, so its first Test
// Delay fails every block from its 6th on. After a few failed blocks in a row
// the slot is stopped: the chain says so with why, the track stays in time
// (the slot passes its latency-delayed dry signal, as bypass does), and
// Reload makes a new one that processes again. A render chain (exports,
// Commit) with a stopped slot sends nothing more, so the page fails it.
//
//   node native/tests/stopped-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { block, connect as wsConnect, parseOut } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47913 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0);
const ORIGIN = "http://localhost:5173";
const CODE = "515151";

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

/** Streams the signal from `pos` in 1024-frame blocks; output by stream position once `expect` frames are back. */
async function stream(ws, s, epoch, pos, sig, expect, timeout = 5000) {
  const got = new Map();
  for (let o = 0; o < sig.l.length; o += 1024)
    ws.send(block({ stream: s, epoch, pos: pos + o, left: sig.l.subarray(o, o + 1024), right: sig.r.subarray(o, o + 1024) }), true);
  let total = 0;
  try {
    while (total < expect) {
      const out = parseOut(await ws.next((b) => b.readInt32LE(4) === epoch && b.readInt32LE(0) !== undefined, true, timeout));
      if (out.stream !== undefined && out.stream !== s) continue;
      for (let i = 0; i < out.frames; i++) got.set(out.pos + i, [out.left[i], out.right[i]]);
      total += out.frames;
    }
  } catch { /* timed out: what came back */ }
  return got;
}
function aligned(got, pos, sig, gain, upTo) {
  let bad = 0, missing = 0;
  for (let k = 0; k < upTo; k++) {
    const v = got.get(pos + k);
    if (!v) { missing++; continue; }
    if (Math.abs(v[0] - sig.l[k] * gain) > 1e-6 || Math.abs(v[1] - sig.r[k] * gain) > 1e-6) bad++;
  }
  return { bad, missing };
}

async function bridge(env, port) {
  const data = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-stopped-"));
  const proc = spawn(bin, [], {
    env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(port), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_ORIGINS: ORIGIN,
      DAW_BRIDGE_FORMATS: "test", ...env },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let log = "";
  proc.stdout.on("data", (d) => { log += d; });
  proc.stderr.on("data", (d) => { log += d; });
  const deadline = Date.now() + 15000;
  while (!log.includes("listening") && Date.now() < deadline) await new Promise((r) => setTimeout(r, 50));
  const connect = (o = {}) => wsConnect({ port, origin: ORIGIN, ...o });
  const a = await connect();
  await a.msg("hello");
  a.send({ t: "pair", code: CODE, name: "stopped test" });
  await a.msg("paired");
  await a.msg("ready");
  a.send({ t: "plugins" });
  let plugins = await a.msg("plugins");
  while (plugins.scanning) plugins = await a.msg("plugins");
  return { ws: a, proc, log: () => log };
}

const gainHalf = Buffer.alloc(5);
gainHalf.writeFloatLE(0.25, 0);  // Test Gain at 0.5x
const spec = (track) => ({ t: "chain", track, project: "p1", projectName: "Test", rate: 48000,
  slots: [{ key: "a", plugin: "Test:Bridge:Delay:1" }, { key: "b", plugin: "Test:Bridge:Gain:1", state: gainHalf.toString("base64") }] });
const chainOf = (ws, track, pred) => ws.next((m) => (m.t === "chain" && m.track === track && pred(m)) || m.t === "error", false, 5000);

let live = null, render = null;
try {
  live = await bridge({ DAW_BRIDGE_TEST_BREAK: "6" }, PORT);
  const b = live.ws;
  b.send(spec("t1"));
  let chain = await chainOf(b, "t1", (m) => m.slots.every((s) => s.status === "ok"));
  ok(chain.latency === 1000, `chain loads: Test Delay (latency 1000) then Test Gain 0.5x`);

  // 24 blocks: Test Delay fails from its 6th; after 3 in a row it is stopped.
  const sig = signal(7, 1024 * 24);
  const got = await stream(b, chain.stream, 1, 0, sig, sig.l.length - 1000);
  const stopped = await chainOf(b, "t1", (m) => m.slots.some((s) => s.status === "stopped"));
  const a = stopped.slots?.find((s) => s.key === "a");
  ok(a?.status === "stopped" && a.error === "error -66745 from its render (test)" && stopped.slots.find((s) => s.key === "b")?.status === "ok",
    `the chain says Test Delay stopped working, and why: ${JSON.stringify(a)}`);
  ok(stopped.latency === 1000, "the chain's latency holds");
  // Test Delay at its default gain passes its input, delayed by its latency; the
  // chain takes the latency out. Stopped, the slot passes the same input delayed
  // the same: every frame lines up before, during and after (never the plug-in's
  // failed output, never the undelayed input).
  const r1 = aligned(got, 0, sig, 0.5, sig.l.length - 1000);
  ok(r1.bad === 0 && r1.missing === 0, `the track stays in time through the failure (${r1.bad} frames off, ${r1.missing} missing of ${sig.l.length - 1000})`);
  // the line may reach the pipe a moment after the chain says so (a busy machine, like the Mac Studio's runner)
  for (const end = Date.now() + 3000; !/plug-in stopped working on t1: Test Delay/.test(live.log()) && Date.now() < end;)
    await new Promise((r) => setTimeout(r, 50));
  ok(/plug-in stopped working on t1: Test Delay/.test(live.log()), "Bridge logs it");

  // More audio: the stopped slot is not called again, the chain plays on aligned.
  const sig2 = signal(8, 1024 * 8);
  const got2 = await stream(b, chain.stream, 1, sig.l.length, sig2, sig2.l.length);
  const r2 = aligned(got2, sig.l.length, sig2, 0.5, sig2.l.length - 1000);
  ok(r2.bad === 0, `stopped: the chain plays on in time (${r2.bad} frames off)`);

  // Reload: a new Test Delay from the chain's settings, which works.
  b.send(spec("t1"));
  b.send({ t: "reload", track: "t1", key: "a" });
  chain = await chainOf(b, "t1", (m) => m.slots.every((s) => s.status === "ok"));
  ok(chain.slots.every((s) => s.status === "ok"), "Reload: the card's plug-in loads again");
  b.send({ t: "set", track: "t1", key: "a", i: 0, v: 0.25 });  // the new Test Delay at 0.5x
  await b.next((m) => (m.t === "param" && m.key === "a" && m.v === 0.25) || m.t === "error");
  const sig3 = signal(9, 1024 * 12);
  const got3 = await stream(b, chain.stream, 2, 0, sig3, sig3.l.length - 1000);
  const r3 = aligned(got3, 0, sig3, 0.25, sig3.l.length - 1000);
  ok(r3.bad === 0 && r3.missing === 0, `after Reload the new plug-in processes (0.5x twice), in time (${r3.bad} off)`);

  // A plug-in that crashes, in its own process (plugin_host/RemoteHost.h): the
  // helper dies, the bridge goes on; the slot stops (dry, in time), the
  // other plug-in in the chain keeps working, and Reload starts a new helper.
  if (process.env.DAW_BRIDGE_PLUGIN_PROCESS !== "off") {
    const flag = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "bridge-crash-")), "crashed");
    const crash = await bridge({ DAW_BRIDGE_TEST_CRASH: `6:${flag}` }, PORT + 2);
    const cb = crash.ws;
    cb.send(spec("t1"));
    const cc = await chainOf(cb, "t1", (m) => m.slots.every((s) => s.status === "ok"));
    const sig5 = signal(11, 1024 * 24);
    const got5 = await stream(cb, cc.stream, 1, 0, sig5, sig5.l.length - 1000);
    const cs = await chainOf(cb, "t1", (m) => m.slots.some((s) => s.status === "stopped"));
    const ca = cs.slots?.find((s) => s.key === "a");
    ok(ca?.status === "stopped" && /process ended/.test(ca.error ?? "") && cs.slots.find((s) => s.key === "b")?.status === "ok",
      `a crashing plug-in stops, its own process gone: ${JSON.stringify(ca)}`);
    ok(crash.proc.exitCode === null && fs.existsSync(flag), "the bridge itself is still running");
    const r5 = aligned(got5, 0, sig5, 0.5, sig5.l.length - 1000);
    ok(r5.bad === 0 && r5.missing === 0, `the track stays in time through the crash (${r5.bad} off, ${r5.missing} missing)`);
    cb.send(spec("t1"));
    cb.send({ t: "reload", track: "t1", key: "a" });
    const cr = await chainOf(cb, "t1", (m) => m.slots.every((s) => s.status === "ok"));
    const sig6 = signal(12, 1024 * 12);
    const got6 = await stream(cb, cr.stream, 2, 0, sig6, sig6.l.length - 1000);
    const r6 = aligned(got6, 0, sig6, 0.5, sig6.l.length - 1000);
    ok(r6.bad === 0 && r6.missing === 0, `Reload starts a new helper and it processes, in time (${r6.bad} off)`);
    crash.proc.kill("SIGTERM");
  }

  // A render chain (export, Commit): once a slot stops it sends nothing more.
  render = await bridge({ DAW_BRIDGE_TEST_BREAK: "6+" }, PORT + 1);
  const rb = render.ws;
  rb.send(spec("render:1:t1"));
  const rc = await chainOf(rb, "render:1:t1", (m) => m.slots.every((s) => s.status === "ok"));
  const sig4 = signal(10, 1024 * 40);
  const got4 = await stream(rb, rc.stream, 1, 0, sig4, sig4.l.length - 1000, 1500);
  const rs = await chainOf(rb, "render:1:t1", (m) => m.slots.some((s) => s.status === "stopped"));
  ok(rs.slots.find((s) => s.key === "a")?.status === "stopped", "a render chain says its plug-in stopped working");
  ok(got4.size < 1024 * 10, `and sends nothing after it stopped (${got4.size} of ${sig4.l.length - 1000} frames came back)`);
} catch (e) {
  console.error(e);
  failures++;
} finally {
  live?.proc.kill("SIGTERM");
  render?.proc.kill("SIGTERM");
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

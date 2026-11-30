// MIDI controllers through Togeda Bridge (core/Midi.h), against the headless
// build's test ports ("Togeda Test Controller", DAW_BRIDGE_MIDI=test): ports
// open for a paired page, input goes to the page last clicked in, feedback
// only from that page, ports switched off stay off after a restart, and the
// parser splits running status and SysEx.
//
//   node bridge/tests/midi-e2e.mjs <path to daw-bridge-headless>
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { connect } from "./ws.mjs";

const bin = process.argv[2];
const PORT = 47914 + Number(process.env.BRIDGE_TEST_PORT_SHIFT ?? 0), CODE = "135790", ORIGIN = "http://localhost:5173", NAME = "Togeda Test Controller";
const data = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-midi-"));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let failures = 0;
const ok = (cond, what) => {
  console.log(`${cond ? "ok  " : "FAIL"} ${what}`);
  if (!cond) failures++;
};

// The running bridge and the pages, kept where `finally` can reach them: a test that
// throws (a page that never says ready) still stops the child, which would otherwise
// keep Node alive and the MIDI test port taken.
let proc = null;
const pages = new Set();

async function start() {
  proc = spawn(bin, [], {
    env: { ...process.env, DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(PORT), DAW_BRIDGE_CODE: CODE,
      DAW_BRIDGE_ORIGINS: ORIGIN, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_MIDI: "test" },
    stdio: ["ignore", "pipe", "inherit"],
  });
  let out = "";
  proc.stdout.on("data", (d) => (out += d));
  for (let t = Date.now(); !out.includes("listening") && Date.now() - t < 15000;) await sleep(50);
  if (!out.includes("listening")) throw new Error(`the bridge didn't start: ${out}`);
}
async function stop() {
  if (!proc) return;
  const p = proc;
  proc = null;
  p.kill();
  await new Promise((r) => (p.exitCode !== null || p.signalCode !== null ? r() : p.once("exit", r)));
}
async function page(name) {
  const ws = await connect({ port: PORT, data, origin: ORIGIN });
  pages.add(ws);
  await ws.msg("hello");
  ws.send({ t: "pair", code: CODE, name });
  await ws.msg("ready");
  return ws;
}
const ports = (ws) => ws.next((m) => m.t === "midiPorts");
const owner = (ws) => ws.next((m) => m.t === "midiOwner");
const quiet = async (ws, t, ms = 400) => { await sleep(ms); return !ws.texts.some((m) => m.t === t); };

try {
  await start();
  const a = await page("Tab A");
  a.send({ t: "midiTest", port: NAME, d: [0xb0, 7, 100] });
  ok((await a.msg("error")).code === "midi-off", "MIDI waits until the page asks for it");

  a.send({ t: "midiOn" });
  let p = await ports(a);
  ok(p.ins.length === 1 && p.ins[0].name === NAME && p.ins[0].open && p.outs[0]?.open, `ports open for the page: ${JSON.stringify(p)}`);
  ok((await owner(a)).mine === true, "the first page owns the controllers");

  // Running status (two CCs from one status byte), clock bytes dropped, then a note.
  a.send({ t: "midiTest", port: NAME, d: [0xb0, 7, 100, 10, 64, 0xf8, 0x90, 60, 127] });
  const ev = [];
  for (let t = Date.now(); ev.length < 3 && Date.now() - t < 3000;) {
    const m = await a.next((x) => x.t === "midi");
    ev.push(...m.ev);
  }
  ok(JSON.stringify(ev) === JSON.stringify([[NAME, [0xb0, 7, 100]], [NAME, [0xb0, 10, 64]], [NAME, [0x90, 60, 127]]]),
    `messages split, running status and clock handled: ${JSON.stringify(ev)}`);

  // SysEx, then one too long to pass.
  a.send({ t: "midiTest", port: NAME, d: [0xf0, 0x00, 0x00, 0x66, 0x14, 0x12, 0x00, 0x41, 0xf7] });
  ok(JSON.stringify((await a.next((x) => x.t === "midi")).ev[0][1]) === JSON.stringify([0xf0, 0, 0, 0x66, 0x14, 0x12, 0, 0x41, 0xf7]), "SysEx comes through whole");
  a.send({ t: "midiTest", port: NAME, d: [0xf0, ...new Array(2000).fill(1), 0xf7] });
  ok(await quiet(a, "midi"), "SysEx over 1 KB is dropped");

  // Feedback: split into messages on the way out.
  a.send({ t: "midiOut", port: NAME, d: [0xb0, 7, 50, 0x90, 60, 127] });
  const s1 = await a.next((m) => m.t === "midiSent"), s2 = await a.next((m) => m.t === "midiSent");
  ok(JSON.stringify([s1.d, s2.d]) === JSON.stringify([[0xb0, 7, 50], [0x90, 60, 127]]), "feedback goes out a message at a time");

  // A second tab: input goes to the tab last clicked in, and only it lights the controller.
  const b = await page("Tab B");
  b.send({ t: "midiOn" });
  await ports(b);
  ok((await owner(b)).mine === false, "a second page doesn't take the controllers by opening");
  // Wait for the change itself: a midiOwner from b's midiOn can still be on its way to a.
  b.send({ t: "midiFocus" });
  const moved = await Promise.all([b.next((m) => m.t === "midiOwner" && m.mine, false, 3000), a.next((m) => m.t === "midiOwner" && !m.mine, false, 3000)])
    .then(() => true, () => false);
  ok(moved, "a click in the second page moves them there");
  a.texts.length = 0;
  a.send({ t: "midiTest", port: NAME, d: [0xb0, 1, 1] });
  ok((await b.next((m) => m.t === "midi")).ev[0][1][2] === 1, "input goes to that page");
  ok(await quiet(a, "midi"), "and not to the other");
  a.send({ t: "midiOut", port: NAME, d: [0xb0, 7, 1] });
  ok(await quiet(b, "midiSent"), "the other page can't send feedback");
  b.close();
  ok((await owner(a)).mine === true, "closing the owner hands the controllers back");

  // Switched off: closed now and after a restart.
  a.send({ t: "midiSet", port: NAME, dir: "in", on: false });
  p = await ports(a);
  ok(p.ins[0].on === false && p.ins[0].open === false && !p.ins[0].error, "an input switched off closes");
  a.texts.length = 0;
  a.send({ t: "midiTest", port: NAME, d: [0xb0, 1, 2] });
  ok(await quiet(a, "midi"), "and its messages don't come through");
  a.close();
  await stop();
  await start();
  const c = await page("Tab C");
  c.send({ t: "midiOn" });
  p = await ports(c);
  ok(p.ins[0].on === false && p.outs[0].on === true, "switched off stays off after a restart");
  c.send({ t: "midiSet", port: NAME, dir: "in", on: true });
  p = await ports(c);
  ok(p.ins[0].open, "and switches on again");
  c.close();
  await stop();

} finally {
  for (const ws of pages) ws.close();
  await stop();
  fs.rmSync(data, { recursive: true, force: true });
}

console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

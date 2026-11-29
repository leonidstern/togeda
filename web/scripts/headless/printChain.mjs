// One plug-in chain printed through the headless plug-in host (togeda.ts printPlugins): the chain sent,
// its input (a planar f32 file) streamed through in blocks, every frame back, the print written.
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { block, parseOut } from "../../../bridge/tests/ws.mjs";

const RATE = 48000, RENDER_BLOCK = 4096;

/** job: { id, name, trackName, project, projectName, slots, input, output, frames, at, bpm, sigNum, sigDen, keep?, epoch? }
 *  keep: the chain stays loaded for the next print (serve, headless speed rec 4); each print is a new epoch, so the
 *  plug-ins start clean (Chain flushes them on a new epoch). */
export async function printChain(ws, j) {
  ws.send({ t: "chain", track: j.id, trackName: j.trackName, project: j.project, projectName: j.projectName, rate: RATE, slots: j.slots });
  let chain;
  for (;;) {
    chain = await ws.next((x) => (x.t === "chain" && x.track === j.id) || x.t === "error", false, 120_000);
    if (chain.t === "error") throw new Error(`${j.name}'s plug-ins: ${chain.message ?? chain.code}`);
    const bad = chain.slots?.find((x) => x.status !== "ok" && x.status !== "loading");
    if (bad) throw new Error(`${j.name}: ${j.slots.find((x) => x.key === bad.key)?.plugin ?? bad.key} didn't load (${bad.status}${bad.error ? `: ${bad.error}` : ""})`);
    if (chain.slots?.every((x) => x.status === "ok")) break;
  }
  // Every plug-in or none: a host that takes fewer than it's sent (it had a cap of 16) never drops the rest quietly.
  if ((chain.slots?.length ?? 0) < j.slots.length) throw new Error(`${j.name}: the plug-in host took ${chain.slots?.length ?? 0} of its ${j.slots.length} plug-ins`);
  const { frames, at, bpm, sigNum, sigDen } = j;
  const buf = readFileSync(j.input), inL = new Float32Array(buf.buffer, buf.byteOffset, frames), inR = new Float32Array(buf.buffer, buf.byteOffset + frames * 4, frames);
  // Input goes on past the end (silence) until every frame came back: a plug-in whose latency grows while it
  // prints (AUPitch with some settings, plugin-torture-test) needs more, and its realigned positions come
  // round again (Chain::processBlock), the later copy wins. The cap: 10 s past the end.
  // An instrument's notes (Leo 2026-11-28): 8-byte events (int32 frame from the print's start, status, data1,
  // data2, pad) from togeda-render, each sent with the block it falls in (bridge Protocol.h MidiEvent).
  const evFile = j.events && existsSync(j.events) ? readFileSync(j.events) : null;
  const evAt = (i) => evFile.readInt32LE(i * 8), nEv = evFile ? evFile.length / 8 : 0;
  let ei = 0;
  const out = new Float32Array(frames * 2), latency = chain.latency ?? 0, end = frames + Math.max(latency, 10 * RATE);
  const zero = new Float32Array(RENDER_BLOCK);
  let sent = 0, got = 0;
  while (got < frames) {
    while (sent < end && sent - got < 8 * RENDER_BLOCK) {
      const k = Math.min(RENDER_BLOCK, end - sent), have = Math.max(0, Math.min(k, frames - sent));
      const l = new Float32Array(k), r = new Float32Array(k);
      if (have > 0) { l.set(inL.subarray(sent, sent + have)); r.set(inR.subarray(sent, sent + have)); } else { l.set(zero.subarray(0, k)); r.set(zero.subarray(0, k)); }
      let b = block({ stream: chain.stream, epoch: j.epoch ?? 1, pos: sent, left: l, right: r, timeline: at + sent, bpm });
      b.writeInt32LE(sigNum, 20); b.writeInt32LE(sigDen, 24);
      if (ei < nEv && evAt(ei) < sent + k) {
        const from = ei;
        while (ei < nEv && evAt(ei) < sent + k && ei - from < 1024) ei++;
        const evs = Buffer.from(evFile.subarray(from * 8, ei * 8));
        for (let x = 0; x < ei - from; x++) evs.writeInt32LE(Math.max(0, evs.readInt32LE(x * 8) - sent), x * 8);
        b.writeInt32LE(ei - from, 28);
        b = Buffer.concat([b, evs]);
      }
      ws.send(b, true);
      sent += k;
    }
    const r = parseOut(await ws.next((x) => x.readUInt16LE(2) === chain.stream, true, 30_000));
    // A kept chain: what was still on its way from the last print (an older epoch) is dropped.
    if (j.keep && r.epoch !== (j.epoch ?? 1)) continue;
    if (r.pos > got) throw new Error(`${j.name}: the plug-in host skipped audio (${got} to ${r.pos})`);
    const keep = Math.max(0, Math.min(r.frames, frames - r.pos));
    if (keep > 0) { out.set(r.left.subarray(0, keep), r.pos); out.set(r.right.subarray(0, keep), frames + r.pos); }
    got = r.pos + r.frames;
  }
  if (!j.keep) ws.send({ t: "unchain", track: j.id });
  writeFileSync(j.output, Buffer.from(out.buffer));
  rmSync(j.input, { force: true });
  if (j.events) rmSync(j.events, { force: true });
}

/** A paired connection to the host (plain WebSocket on loopback, zero mask: the audio is all local). */
export async function pairedHost(connect, { port, data, origin, code }) {
  const ws = await connect({ port, data, origin, secure: false, zeroMask: true });
  if (!ws.send) throw new Error(`the plug-in host refused: ${ws.status}`);
  await ws.msg("hello");
  ws.send({ t: "pair", code, name: "togeda" });
  const paired = await ws.msg("paired", 15000);
  if (paired.code) throw new Error(`the plug-in host didn't pair: ${paired.code}`);
  return ws;
}

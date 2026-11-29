// One plug-in chain printed through the headless plug-in host (togeda.ts printPlugins): the chain sent,
// its input (a planar f32 file) streamed through in blocks, every frame back, the print written.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { block, parseOut } from "../../../bridge/tests/ws.mjs";

const RATE = 48000, RENDER_BLOCK = 4096;

/** job: { id, name, trackName, project, projectName, slots, input, output, frames, at, bpm, sigNum, sigDen } */
export async function printChain(ws, j) {
  // Kept chains (the sound map, j.keep: a Map on the warm host): a chain already open for this id gets only its
  // plug-ins' new settings ("setState"), so Omnisphere isn't made again for every print; it stays open after.
  let chain = j.keep?.get(j.id);
  const cost = { loadMs: null, memKb: null, renderMs: null };
  if (chain) {
    // One chain's settings at a time (the sound map's cost per patch: how long it loads, how much the host grows).
    // (Only when the cost is wanted, TOGEDA_MAP_COST: one after another is slower than side by side.)
    const serial = !!process.env.TOGEDA_MAP_COST;
    const turn = (serial ? j.keep.turn ?? Promise.resolve() : Promise.resolve()).then(async () => {
      // (The plug-ins run in the host's helper process: its memory, not the host's.)
      if (j.hostPid && !j.keep.helper) { try { j.keep.helper = Number(execFileSync("pgrep", ["-P", String(j.hostPid)], { encoding: "utf8" }).trim().split("\n")[0]) || null; } catch { j.keep.helper = null; } }
      const rss = () => { try { return Number(execFileSync("ps", ["-o", "rss=", "-p", String(j.keep.helper ?? j.hostPid)], { encoding: "utf8" }).trim()) || null; } catch { return null; } };
      const m0 = j.hostPid ? rss() : null, t0 = Date.now();
      for (const sl of j.slots) {
        if (!sl.state) continue;
        ws.send({ t: "setState", track: j.id, key: sl.key, data: sl.state });
        const r = await ws.next((x) => (x.t === "stateSet" && x.track === j.id && x.key === sl.key) || (x.t === "error" && x.track === j.id), false, 60_000);
        if (r.t === "error" || !r.ok) throw new Error(`${j.name}: ${sl.plugin} didn't take its settings${r.message ? ` (${r.message})` : ""}`);
        chain = { ...chain, latency: r.latency ?? chain.latency };
      }
      cost.loadMs = Date.now() - t0;
      const m1 = j.hostPid ? rss() : null;
      if (m0 !== null && m1 !== null) cost.memKb = m1 - m0;
    });
    if (serial) j.keep.turn = turn.catch(() => {});
    await turn;
  } else {
    // (A first print: the plug-in made and loaded, both in its cost.)
    const t0 = Date.now(); chain = await openChain(ws, j); cost.loadMs = Date.now() - t0;
  }
  if (j.keep) j.keep.set(j.id, chain);
  const t1 = Date.now();
  await streamThrough(ws, j, chain);
  cost.renderMs = Date.now() - t1;
  if (j.keep) (j.keep.costs ??= new Map()).set(j.id, cost);
}
async function openChain(ws, j) {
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
  return chain;
}
async function streamThrough(ws, j, chain) {
  const { frames, at, bpm, sigNum, sigDen } = j;
  // A new epoch each print: the chain is flushed (a kept chain's last patch leaves no tail in this one).
  const epoch = j.keep ? (j.keep.epoch = (j.keep.epoch ?? 1) + 1) : 1;
  const buf = readFileSync(j.input), inL = new Float32Array(buf.buffer, buf.byteOffset, frames), inR = new Float32Array(buf.buffer, buf.byteOffset + frames * 4, frames);
  // Input goes on past the end (silence) until every frame came back: a plug-in whose latency grows while it
  // prints (AUPitch with some settings, plugin-torture-test) needs more, and its realigned positions come
  // round again (Chain::processBlock), the later copy wins. The cap: 10 s past the end.
  // An instrument's notes (Leo 2026-11-28): 8-byte events (int32 frame from the print's start, status, data1,
  // data2, pad) from togeda-render, each sent with the block it falls in (bridge Protocol.h MidiEvent).
  // Extra events (the sound map's mod wheel: CC1), merged into the notes' by frame.
  let evFile = j.events && existsSync(j.events) ? readFileSync(j.events) : null;
  if (j.extraEvents?.length) {
    const all = [];
    for (let i = 0; evFile && i < evFile.length / 8; i++) all.push(Buffer.from(evFile.subarray(i * 8, i * 8 + 8)));
    for (const [f, st, d1, d2] of j.extraEvents) { const b = Buffer.alloc(8); b.writeInt32LE(f, 0); b[4] = st; b[5] = d1; b[6] = d2; all.push(b); }
    all.sort((p, q) => p.readInt32LE(0) - q.readInt32LE(0));
    evFile = Buffer.concat(all);
  }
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
      let b = block({ stream: chain.stream, epoch, pos: sent, left: l, right: r, timeline: at + sent, bpm });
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
    const r = parseOut(await ws.next((x) => x.readUInt16LE(2) === chain.stream && (!j.keep || x.readInt32LE(4) === epoch), true, 30_000));
    if (r.pos > got) throw new Error(`${j.name}: the plug-in host skipped audio (${got} to ${r.pos})`);
    const keep = Math.max(0, Math.min(r.frames, frames - r.pos));
    if (keep > 0) { out.set(r.left.subarray(0, keep), r.pos); out.set(r.right.subarray(0, keep), frames + r.pos); }
    got = r.pos + r.frames;
  }
  if (!j.keep) ws.send({ t: "unchain", track: j.id });
  else {
    // A kept chain: the blocks sent past what was needed come back first, so the next print starts clean.
    while (got < sent) { const r = parseOut(await ws.next((x) => x.readUInt16LE(2) === chain.stream && x.readInt32LE(4) === epoch, true, 30_000)); got = Math.max(got, r.pos + r.frames); }
  }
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

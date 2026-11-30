// Bridge worker: owns the WebSocket to Togeda Bridge (bridge/ in the repo) and
// moves audio between it and the engine's shared links (engine/include/daw/
// bridge.h), so audio never touches the main thread (host critique 3).
// Binary frames only for audio. JSON commands pass through to the page.
//
// Offsets below mirror daw::BridgeLink; engine/src/bridge.cpp asserts them.

import { parseBridgeMessage, type BridgeMessage } from "./messages";

const BLOCK = 1024, SLOTS = 32, RET = 1 << 16;
const EVENTS = 128; // an instrument's notes per block, 8 bytes each after the audio (engine/include/daw/bridge.h)
const SLOT_BYTES = 64 + 8 * BLOCK + 8 * EVENTS;
const RET_OFF = 64 + SLOTS * SLOT_BYTES;
const W = { on: 0, epoch: 1, sendW: 2, sendR: 3, latency: 4, horizon: 5, dropouts: 6, warmup: 7, playPos: 8,
  sendPos: 9, minAhead: 10, resetReq: 11, cue: 14 }; // int32 words
const RET_WORD = 6;                         // int64 word at byte 48
const BASE_HORIZON = 14400;                  // 300 ms at 48 kHz, on top of the chain latency
const MAX_HORIZON = RET - 4 * BLOCK;
const LIVE_QUEUE = 32 * (64 + 8 * BLOCK);    // live audio the socket may hold unsent: about 0.7 s, then newer audio is worth more than older

export type ToWorker =
  | { type: "init"; buffer: SharedArrayBuffer | null; links: number; linkSize: number } // null: no engine in the page (the window plays Native)
  | { type: "connect"; url: string }
  | { type: "close" }
  | { type: "json"; msg: unknown }
  | { type: "links"; tracks: Record<string, number> }   // track id -> link index
  | { type: "render"; stream: number; on: boolean }     // a render chain's output goes to the page (client.render)
  | { type: "block"; data: ArrayBuffer }                // a render chain's input block, sent as is
  | { type: "focus"; tracks: { track: string; below: string[] }[] }; // tracks being touched, and the ones that take their audio

export type LinkStats = { track: string; rtt50: number; rtt95: number; rttMax: number; minAheadMs: number;
  dropouts: number; warmup: number; latency: number; blocks: number };
export type FromWorker =
  | { type: "open"; url: string }
  | { type: "closed"; code: number }
  | { type: "json"; msg: BridgeMessage }
  | { type: "stats"; links: LinkStats[]; sentKBs: number; recvKBs: number }
  | { type: "rendered"; data: ArrayBuffer };

let buf: SharedArrayBuffer | null = null;
let linksPtr = 0, linkSize = 0;
let i32: Int32Array, i64: BigInt64Array, f32: Float32Array;
let ws: WebSocket | null = null;
const trackOfLink = new Map<number, string>();
const linkOfTrack = new Map<string, number>();
const linkOfStream = new Map<number, number>();
const streamOfLink = new Map<number, number>();
const rtts = new Map<number, number[]>();
// The Browser engine's live lead (Leo 2026-11-29, live edits 3): a lane being touched leads by what its round trips
// need, not 300 ms; the lanes that take its audio (below) leave room for theirs. A dropout sends it back to the safe lead
// until the focus moves away and comes back, as Native does (bridge/src/core/NativeEngine.cpp linkThread).
const recent = new Map<number, number[]>();   // the last round trips per link, ms
const focusBelow = new Map<number, number[]>(); // focused link -> the links that take its audio
const liveDrops = new Map<number, number>(), liveOff = new Set<number>();
const QUANTUM = 128, RATE = 48000;
const renderStreams = new Set<number>();
let sentBytes = 0, recvBytes = 0;

const post = (m: FromWorker) => (self as unknown as Worker).postMessage(m);
const word = (k: number, w: number) => ((linksPtr + k * linkSize) >> 2) + w;

function views() {
  i32 = new Int32Array(buf!);
  i64 = new BigInt64Array(buf!, 0, buf!.byteLength >> 3);
  f32 = new Float32Array(buf!);
}

function setLatency(k: number, samples: number, realign = false, lead = 0) {
  if (!buf) return;
  // Outboard gear (bridge/src/core/Hardware.h): play waits this long for it.
  Atomics.store(i32, word(k, W.cue), Math.max(0, lead | 0));
  const old = Atomics.load(i32, word(k, W.latency));
  Atomics.store(i32, word(k, W.latency), samples);
  Atomics.store(i32, word(k, W.horizon), horizonOf(k, samples));
  // The running epoch is aligned for the old latency. A bridge that realigns
  // fades it into the new one; with an older one, restart the stream.
  if (old !== samples && !realign) Atomics.store(i32, word(k, W.resetReq), 1);
}

function horizonOf(k: number, latency: number) {
  const safe = Math.min(MAX_HORIZON, BASE_HORIZON + latency);
  const below = focusBelow.get(k);
  if (!below || liveOff.has(k)) return safe;
  const list = [...(recent.get(k) ?? [])].sort((a, b) => a - b);
  if (list.length < 8) return safe;  // no round trips measured yet
  const p99 = list[Math.min(list.length - 1, Math.floor(0.99 * list.length))];
  const net = Math.max(1536, Math.ceil(((p99 * 1.5 + 4) * RATE) / 1000) + 2 * QUANTUM);
  let lead = latency + BLOCK + net;
  for (const d of below) lead += Math.max(0, Atomics.load(i32, word(d, W.latency))) + 2 * BLOCK;
  return Math.min(safe, lead);
}

// The tracks the page last said are touched, by track: resolved to links again whenever the links change.
let focusAsked: { track: string; below: string[] }[] = [];
function resolveFocus() {
  focusBelow.clear();
  for (const f of focusAsked) {
    const k = linkOfTrack.get(f.track);
    if (k !== undefined) focusBelow.set(k, f.below.map((t) => linkOfTrack.get(t)).filter((d): d is number => d !== undefined && d !== k));
  }
  leads();
}

function leads() {
  if (!buf) return;
  for (const k of trackOfLink.keys()) {
    const drops = Atomics.load(i32, word(k, W.dropouts));
    if (!focusBelow.has(k)) { liveDrops.delete(k); liveOff.delete(k); }
    else if (!liveDrops.has(k) || drops < liveDrops.get(k)!) liveDrops.set(k, drops);  // from now (a new play counts from 0)
    else if (drops > liveDrops.get(k)!) liveOff.add(k);
    Atomics.store(i32, word(k, W.horizon), horizonOf(k, Atomics.load(i32, word(k, W.latency))));
  }
}

// Engine -> bridge: send every block written since last time.
function pump() {
  if (!ws || ws.readyState !== WebSocket.OPEN || !buf) return;
  for (const [k, stream] of streamOfLink) {
    const epoch = Atomics.load(i32, word(k, W.epoch));
    const w = Atomics.load(i32, word(k, W.sendW));
    let r = Atomics.load(i32, word(k, W.sendR));
    if (w - r > SLOTS) r = w - SLOTS; // engine lapped us (tab was asleep): skip to what's still there
    for (; r < w; r++) {
      // A socket that drains slower than the engine plays: drop what is queued behind and restart the stream, so current audio isn't waiting behind old blocks.
      if (ws.bufferedAmount > LIVE_QUEUE) { r = w; Atomics.store(i32, word(k, W.resetReq), 1); break; }
      const slot = linksPtr + k * linkSize + 64 + (r % SLOTS) * SLOT_BYTES;
      const h = new Int32Array(buf, slot, 8);
      if (h[0] !== epoch) continue; // an old epoch's block: the bridge would only reset twice
      const frames = h[2], events = Math.max(0, Math.min(EVENTS, h[6]));
      const out = new ArrayBuffer(64 + frames * 8 + events * 8);
      const dv = new DataView(out);
      const hd = new Float64Array(buf, slot + 32, 2);
      dv.setUint8(0, 1); dv.setUint8(1, 2); dv.setUint16(2, stream, true);
      dv.setInt32(4, h[0], true); dv.setInt32(8, h[1], true); dv.setInt32(12, frames, true);
      dv.setInt32(16, h[3], true); dv.setInt32(20, h[4], true); dv.setInt32(24, h[5], true); dv.setInt32(28, events, true);
      dv.setFloat64(32, hd[0], true); dv.setFloat64(40, hd[1], true); dv.setFloat64(48, performance.now(), true);
      // left[BLOCK] then right[BLOCK] in the slot; the wire wants planar with `frames` per channel.
      const audio = new Float32Array(out, 64);
      audio.set(f32.subarray((slot + 64) >> 2, ((slot + 64) >> 2) + frames), 0);
      audio.set(f32.subarray((slot + 64 + 4 * BLOCK) >> 2, ((slot + 64 + 4 * BLOCK) >> 2) + frames), frames);
      // The notes for its instrument, as the bridge reads them (Protocol.h MidiEvent).
      if (events) new Uint8Array(out, 64 + frames * 8).set(new Uint8Array(buf, slot + 64 + 8 * BLOCK, events * 8));
      ws.send(out);
      sentBytes += out.byteLength;
    }
    Atomics.store(i32, word(k, W.sendR), r);
  }
}

// Bridge -> engine: write processed audio at its stream position, then publish.
function receive(data: ArrayBuffer) {
  recvBytes += data.byteLength;
  const dv = new DataView(data);
  if (dv.getUint8(0) !== 2) return;
  if (renderStreams.has(dv.getUint16(2, true))) return (self as unknown as Worker).postMessage({ type: "rendered", data } satisfies FromWorker, [data]);
  if (!buf) return;
  const k = linkOfStream.get(dv.getUint16(2, true));
  if (k === undefined) return;
  const epoch = dv.getInt32(4, true), pos = dv.getInt32(8, true), frames = dv.getInt32(12, true);
  if (Atomics.load(i32, word(k, W.epoch)) !== epoch) return;
  const audio = new Float32Array(data, 64, frames * 2);
  const base = linksPtr + k * linkSize;
  const left = (base + RET_OFF) >> 2, right = left + RET;
  for (let i = 0; i < frames; i++) {
    const at = (pos + i) % RET;
    f32[left + at] = audio[i];
    f32[right + at] = audio[frames + i];
  }
  const idx = ((base >> 3) + RET_WORD);
  const next = (BigInt(epoch) << 32n) | BigInt(pos + frames);
  for (;;) {
    const cur = Atomics.load(i64, idx);
    if (Number(cur >> 32n) !== epoch || BigInt.asUintN(32, cur) >= BigInt(pos + frames)) break;
    if (Atomics.compareExchange(i64, idx, cur, next) === cur) break;
  }
  const sent = dv.getFloat64(48, true);
  if (sent > 0) {
    const list = rtts.get(k) ?? [];
    list.push(performance.now() - sent);
    rtts.set(k, list);
    const last = recent.get(k) ?? recent.set(k, []).get(k)!;
    last.push(performance.now() - sent);
    if (last.length > 128) last.shift();
  }
}

function onJson(msg: BridgeMessage) {
  const k = "track" in msg && msg.track ? linkOfTrack.get(msg.track) : undefined;
  if (msg.t === "chain" && k !== undefined) {
    const old = streamOfLink.get(k);
    if (old !== undefined && old !== msg.stream) linkOfStream.delete(old);
    streamOfLink.set(k, msg.stream);
    linkOfStream.set(msg.stream, k);
    setLatency(k, msg.latency, msg.realign, msg.lead);
  }
  if (msg.t === "latency" && k !== undefined) setLatency(k, msg.samples, msg.realign, msg.lead);
  post({ type: "json", msg });
}

function stats() {
  if (!buf) return;
  const links: LinkStats[] = [];
  for (const [k, track] of trackOfLink) {
    const list = (rtts.get(k) ?? []).sort((a, b) => a - b);
    rtts.set(k, []);
    const q = (p: number) => (list.length ? list[Math.min(list.length - 1, Math.floor(p * list.length))] : 0);
    const minAhead = Atomics.exchange(i32, word(k, W.minAhead), 0x7fffffff);
    links.push({ track, rtt50: q(0.5), rtt95: q(0.95), rttMax: list.at(-1) ?? 0, blocks: list.length,
      minAheadMs: minAhead === 0x7fffffff ? -1 : (minAhead / 48000) * 1000,
      dropouts: Atomics.load(i32, word(k, W.dropouts)), warmup: Atomics.load(i32, word(k, W.warmup)),
      latency: Atomics.load(i32, word(k, W.latency)) });
  }
  post({ type: "stats", links, sentKBs: sentBytes / 1024, recvKBs: recvBytes / 1024 });
  sentBytes = recvBytes = 0;
}

self.onmessage = (ev: MessageEvent<ToWorker>) => {
  const m = ev.data;
  switch (m.type) {
    case "init":
      buf = m.buffer; linksPtr = m.links; linkSize = m.linkSize;
      if (buf) views(); // no WebAssembly in the window: no shared memory, the app plays (arrange/main.tsx appOnly)
      break;
    case "connect": {
      if (ws) { ws.close(); streamOfLink.clear(); linkOfStream.clear(); renderStreams.clear(); } // the old bridge's stream ids mean nothing to the new one
      const s = new WebSocket(m.url);
      s.binaryType = "arraybuffer";
      s.onopen = () => post({ type: "open", url: m.url });
      s.onclose = (e) => { if (ws === s) { ws = null; streamOfLink.clear(); linkOfStream.clear(); renderStreams.clear(); post({ type: "closed", code: e.code }); } };
      s.onmessage = (e) => {
        if (typeof e.data !== "string") return receive(e.data);
        const msg = parseBridgeMessage(e.data);
        if (msg) onJson(msg);
      };
      ws = s;
      break;
    }
    case "close":
      ws?.close();
      break;
    case "json":
      if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify(m.msg));
      break;
    case "render":
      if (m.on) renderStreams.add(m.stream); else renderStreams.delete(m.stream);
      break;
    case "block":
      if (ws?.readyState === WebSocket.OPEN) { ws.send(m.data); sentBytes += m.data.byteLength; }
      break;
    case "focus":
      focusAsked = m.tracks;
      resolveFocus();
      break;
    case "links":
      trackOfLink.clear(); linkOfTrack.clear();
      for (const [track, k] of Object.entries(m.tracks)) { trackOfLink.set(k, track); linkOfTrack.set(track, k); }
      for (const k of [...streamOfLink.keys()]) if (!trackOfLink.has(k)) {
        linkOfStream.delete(streamOfLink.get(k)!); streamOfLink.delete(k);
        if (buf) Atomics.store(i32, word(k, W.cue), 0);
      }
      resolveFocus();  // a track that just got a plug-in, still touched, leads short at once
      break;
  }
};

setInterval(pump, 2);
setInterval(stats, 1000);
setInterval(leads, 50);

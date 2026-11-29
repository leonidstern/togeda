// An M4A copy of an exported mix, for listening (Export review step 2, Leo
// 2026-10-28): AAC-LC at 256 kbps. The browser's WebCodecs encoder does the
// AAC and mp4-muxer (MIT) wraps it. Firefox has no AAC encoder, so the
// dialog greys the choice out there. MP3 is left out: LAME and Shine are LGPL.
//
// The file's header is ours, not the encoder's (Leo 2026-11-28, the Togeda
// window's M4A that macOS couldn't open): WebKit hands an esds as the
// decoder description, which the muxer then nested inside another, so the
// AudioSpecificConfig is built here from the settings. And the encoder's
// priming (2112 samples from Apple's AAC) is cut by an edit list, so the
// copy starts on the WAV's first sample and is exactly as long.

import { ArrayBufferTarget, Muxer } from "mp4-muxer";

// TypeScript 5.6's DOM lib has WebCodecs' video half only; the audio half
// the copy is encoded with, as far as it's used here (as in ./video-worker.ts).
type AudioEncoderConfig = { codec: string; sampleRate: number; numberOfChannels: number; bitrate: number };
declare class EncodedAudioChunk {
  constructor(init: { type: "key" | "delta"; timestamp: number; data: BufferSource });
  readonly byteLength: number; readonly type: "key" | "delta"; readonly timestamp: number;
  copyTo(dest: Uint8Array): void;
}
declare class AudioData {
  constructor(init: { format: "f32-planar"; sampleRate: number; numberOfFrames: number; numberOfChannels: number; timestamp: number; data: BufferSource });
  readonly numberOfFrames: number;
  copyTo(dest: Float32Array, o: { planeIndex: number; format?: "f32-planar" }): void;
  close(): void;
}
declare class AudioDecoder {
  constructor(init: { output: (d: AudioData) => void; error: (e: DOMException) => void });
  readonly state: "unconfigured" | "configured" | "closed";
  configure(c: { codec: string; sampleRate: number; numberOfChannels: number; description: BufferSource }): void;
  decode(c: EncodedAudioChunk): void; flush(): Promise<void>; close(): void;
}
declare class AudioEncoder {
  constructor(init: { output: (c: EncodedAudioChunk, meta?: object) => void; error: (e: DOMException) => void });
  static isConfigSupported(c: AudioEncoderConfig): Promise<{ supported?: boolean }>;
  readonly encodeQueueSize: number;
  readonly state: "unconfigured" | "configured" | "closed";
  configure(c: AudioEncoderConfig): void; encode(d: AudioData): void; flush(): Promise<void>; close(): void;
}

export const M4A_KBPS = 256;
const config = (sampleRate: number): AudioEncoderConfig =>
  ({ codec: "mp4a.40.2", sampleRate, numberOfChannels: 2, bitrate: M4A_KBPS * 1000 });

const RATES = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000];
/** The AudioSpecificConfig of stereo AAC-LC at `rate` (ISO 14496-3 1.6.2.1): 0x11 0x90 at 48 kHz. */
export function aacConfig(rate: number): Uint8Array {
  const i = RATES.indexOf(rate);
  if (i >= 0) return new Uint8Array([(2 << 3) | (i >> 1), ((i & 1) << 7) | (2 << 3)]);
  // Any other rate: index 15 and the rate in 24 bits.
  const bits = 2 * 2 ** 35 + 15 * 2 ** 31 + rate * 2 ** 7 + 2 * 2 ** 3; // 5 + 4 + 24 + 4 + 3 = 40 bits
  return new Uint8Array([4, 3, 2, 1, 0].map((k) => Math.floor(bits / 2 ** (k * 8)) % 256));
}

/** Whether this browser can encode AAC at `rate`. */
export async function m4aSupported(rate: number): Promise<boolean> {
  if (typeof AudioEncoder === "undefined") return false;
  try { return !!(await AudioEncoder.isConfigSupported(config(rate))).supported; } catch { return false; }
}

// ---------- Priming ----------

const primed = new Map<number, Promise<number>>();
/** Samples the encoder puts before the input's first at `rate` (2112 for Apple's AAC), found once a session. */
export function priming(rate: number): Promise<number> {
  let p = primed.get(rate);
  if (!p) {
    p = Promise.race([measurePriming(rate), new Promise<number>((_, no) => setTimeout(() => no(new Error("timeout")), 5000))]).catch(() => 2112);
    primed.set(rate, p);
  }
  return p;
}

/** Encodes a click and decodes it again: where it comes out, less where it went in. */
async function measurePriming(rate: number): Promise<number> {
  const n = 16384, click = 3000;
  const pcm = new Float32Array(n * 2);
  pcm[click] = pcm[n + click] = 0.5;
  const chunks: EncodedAudioChunk[] = [];
  let failed: Error | null = null;
  const enc = new AudioEncoder({ output: (c) => chunks.push(c), error: (e) => { failed = e; } });
  try {
    enc.configure(config(rate));
    const d = new AudioData({ format: "f32-planar", sampleRate: rate, numberOfFrames: n, numberOfChannels: 2, timestamp: 0, data: pcm });
    enc.encode(d);
    d.close();
    await enc.flush();
  } finally { if (enc.state !== "closed") enc.close(); }
  if (failed) throw failed;
  const out: Float32Array[] = [];
  const dec = new AudioDecoder({
    output: (a) => { const l = new Float32Array(a.numberOfFrames); a.copyTo(l, { planeIndex: 0, format: "f32-planar" }); out.push(l); a.close(); },
    error: (e) => { failed = e; },
  });
  try {
    dec.configure({ codec: "mp4a.40.2", sampleRate: rate, numberOfChannels: 2, description: aacConfig(rate) });
    for (const c of chunks) {
      const b = new Uint8Array(c.byteLength);
      c.copyTo(b);
      dec.decode(new EncodedAudioChunk({ type: c.type, timestamp: c.timestamp, data: b }));
    }
    await dec.flush();
  } finally { if (dec.state !== "closed") dec.close(); }
  if (failed) throw failed;
  let at = 0, best = -1, peak = 0;
  for (const l of out) { for (let i = 0; i < l.length; i++) if (Math.abs(l[i]) > peak) { peak = Math.abs(l[i]); best = at + i; } at += l.length; }
  const p = best - click;
  if (best < 0 || p < 0 || p > 8192) throw new Error("no click");
  // A click comes back smeared by a sample or two: the encoders' usual delays, when it's that close.
  return [0, 1024, 2048, 2112].find((x) => Math.abs(x - p) <= 4) ?? p;
}

// ---------- Edit list ----------

type Box = { type: string; at: number; size: number; head: number };
function boxes(v: DataView, from: number, to: number): Box[] {
  const out: Box[] = [];
  for (let at = from; at + 8 <= to;) {
    let size = v.getUint32(at), head = 8;
    if (size === 1) { size = Number(v.getBigUint64(at + 8)); head = 16; } else if (size === 0) size = to - at;
    if (size < head || at + size > to) break;
    out.push({ type: String.fromCharCode(v.getUint8(at + 4), v.getUint8(at + 5), v.getUint8(at + 6), v.getUint8(at + 7)), at, size, head });
    at += size;
  }
  return out;
}
const child = (v: DataView, b: Box | undefined, type: string, skip = 0) => b && boxes(v, b.at + b.head + skip, b.at + b.size).find((x) => x.type === type);

/**
 * Starts the file's one audio track `priming` samples into its media and
 * plays `frames` of it (an elst), with the movie's timescale at the sample
 * rate so the length is exact, and marks every packet as needing the one
 * before it (a "roll" sample group, distance -1), as Apple's AAC files do for
 * this edit. The muxer writes moov before mdat (fastStart), so the chunk
 * offsets move by the boxes added.
 */
export function withEditList(file: ArrayBuffer, rate: number, frames: number, primingFrames: number): Uint8Array {
  const v0 = new DataView(file);
  const top = boxes(v0, 0, file.byteLength);
  const moov = top.find((b) => b.type === "moov"), mdat = top.find((b) => b.type === "mdat");
  const trak = child(v0, moov, "trak"), tkhd = child(v0, trak, "tkhd");
  const mdia = child(v0, trak, "mdia"), minf = child(v0, mdia, "minf"), stbl = child(v0, minf, "stbl");
  const stsz = child(v0, stbl, "stsz", 0);
  if (!moov || !mdat || !trak || !tkhd || !stbl || !stsz || moov.at > mdat.at || child(v0, trak, "edts") || child(v0, stbl, "sgpd")) return new Uint8Array(file);
  const packets = v0.getUint32(stsz.at + 16);
  const tag = (o: Uint8Array, at: number, t: string) => { for (let i = 0; i < 4; i++) o[at + i] = t.charCodeAt(i); };
  // edts > elst (version 0): one edit, from the first heard sample, at normal speed.
  const edts = new Uint8Array(36), e = new DataView(edts.buffer);
  e.setUint32(0, 36); tag(edts, 4, "edts"); e.setUint32(8, 28); tag(edts, 12, "elst");
  e.setUint32(20, 1); e.setUint32(24, frames); e.setInt32(28, primingFrames); e.setUint32(32, 1 << 16);
  // sgpd (version 1, roll, 2 bytes an entry: -1) and sbgp (every packet in it).
  const roll = new Uint8Array(26 + 28), r = new DataView(roll.buffer);
  r.setUint32(0, 26); tag(roll, 4, "sgpd"); r.setUint8(8, 1); tag(roll, 12, "roll"); r.setUint32(16, 2); r.setUint32(20, 1); r.setInt16(24, -1);
  r.setUint32(26, 28); tag(roll, 30, "sbgp"); tag(roll, 38, "roll"); r.setUint32(42, 1); r.setUint32(46, packets); r.setUint32(50, 1);
  const cut = tkhd.at + tkhd.size, stblEnd = stbl.at + stbl.size, added = edts.length + roll.length;
  const out = new Uint8Array(file.byteLength + added), src = new Uint8Array(file);
  out.set(src.subarray(0, cut));
  out.set(edts, cut);
  out.set(src.subarray(cut, stblEnd), cut + edts.length);
  out.set(roll, stblEnd + edts.length);
  out.set(src.subarray(stblEnd), stblEnd + added);
  const v = new DataView(out.buffer);
  v.setUint32(moov.at, moov.size + added);
  v.setUint32(trak.at, trak.size + added);
  for (const b of [mdia!, minf!, stbl]) v.setUint32(b.at + edts.length, b.size + roll.length);
  // The movie's clock at the sample rate; its length and the track's are the edit's.
  const mvhd = child(v, { ...moov, size: moov.size + added }, "mvhd")!;
  let p = mvhd.at + 8;
  if (v.getUint8(p) === 1) { v.setUint32(p + 20, rate); v.setBigUint64(p + 24, BigInt(frames)); }
  else { v.setUint32(p + 12, rate); v.setUint32(p + 16, frames); }
  p = tkhd.at + 8;
  if (v.getUint8(p) === 1) v.setBigUint64(p + 28, BigInt(frames));
  else v.setUint32(p + 20, frames);
  // Chunk offsets point into mdat, now `added` further on.
  const stbl2 = { ...stbl, at: stbl.at + edts.length, size: stbl.size + roll.length };
  const stco = child(v, stbl2, "stco"), co64 = child(v, stbl2, "co64");
  if (stco) for (let i = 0, n = v.getUint32(stco.at + 12); i < n; i++) { const o = stco.at + 16 + i * 4; v.setUint32(o, v.getUint32(o) + added); }
  if (co64) for (let i = 0, n = v.getUint32(co64.at + 12); i < n; i++) { const o = co64.at + 16 + i * 8; v.setBigUint64(o, v.getBigUint64(o) + BigInt(added)); }
  return out;
}

type Wav = { rate: number; channels: number; bits: number; float: boolean; data: number; bytes: number };

async function readWav(wav: Blob): Promise<Wav> {
  const v = new DataView(await wav.slice(0, 4096).arrayBuffer()); // room for a bext chunk (bwf.ts) before data
  const tag = (at: number) => String.fromCharCode(v.getUint8(at), v.getUint8(at + 1), v.getUint8(at + 2), v.getUint8(at + 3));
  let fmt: Omit<Wav, "data" | "bytes"> | null = null;
  for (let at = 12; at + 8 <= v.byteLength;) {
    const id = tag(at), size = v.getUint32(at + 4, true);
    if (id === "fmt ") {
      const code = v.getUint16(at + 8, true), bits = v.getUint16(at + 22, true);
      const ext = code === 0xfffe ? v.getUint16(at + 32, true) : code; // WAVE_FORMAT_EXTENSIBLE: the sub-format
      fmt = { channels: v.getUint16(at + 10, true), rate: v.getUint32(at + 12, true), bits, float: ext === 3 };
    } else if (id === "data" && fmt) return { ...fmt, data: at + 8, bytes: Math.min(size, wav.size - at - 8) };
    at += 8 + size + (size & 1);
  }
  throw new Error("The mix file couldn't be read for the M4A copy.");
}

/** Encodes a stereo WAV from the export (16-bit, 24-bit or 32-bit float) as M4A. */
export async function wavToM4a(wav: Blob, signal?: AbortSignal): Promise<Blob> {
  const w = await readWav(wav);
  if (w.channels !== 2) throw new Error("The M4A copy needs a stereo mix.");
  const skip = await priming(w.rate);
  const target = new ArrayBufferTarget();
  const muxer = new Muxer({ target, audio: { codec: "aac", numberOfChannels: 2, sampleRate: w.rate }, fastStart: "in-memory" });
  let failed: Error | null = null;
  // Our own decoder description, never the encoder's (see the top).
  const meta = { decoderConfig: { codec: "mp4a.40.2", sampleRate: w.rate, numberOfChannels: 2, description: aacConfig(w.rate) } };
  const enc = new AudioEncoder({ output: (c) => muxer.addAudioChunk(c as never, meta as never), error: (e) => { failed = e; } });
  enc.configure(config(w.rate));
  const size = w.bits / 8, frameBytes = size * 2;
  const block = w.rate; // one second per AudioData
  const total = Math.floor(w.bytes / frameBytes);
  try {
    for (let at = 0; at < total; at += block) {
      if (signal?.aborted) throw new Error("cancelled");
      if (failed) throw failed;
      const n = Math.min(block, total - at);
      const v = new DataView(await wav.slice(w.data + at * frameBytes, w.data + (at + n) * frameBytes).arrayBuffer());
      const pcm = new Float32Array(n * 2); // planar: left, then right
      for (let i = 0; i < n; i++) for (let c = 0; c < 2; c++) {
        const o = (i * 2 + c) * size;
        pcm[c * n + i] = w.float ? v.getFloat32(o, true)
          : size === 2 ? v.getInt16(o, true) / 32768
          : ((v.getUint8(o) | (v.getUint8(o + 1) << 8) | (v.getInt8(o + 2) << 16)) / 8388608);
      }
      const d = new AudioData({ format: "f32-planar", sampleRate: w.rate, numberOfFrames: n, numberOfChannels: 2,
        timestamp: Math.round((at / w.rate) * 1e6), data: pcm });
      enc.encode(d);
      d.close();
      while (enc.encodeQueueSize > 4) await new Promise((r) => setTimeout(r, 0));
    }
    await enc.flush();
    if (failed) throw failed;
  } finally {
    if (enc.state !== "closed") enc.close();
  }
  muxer.finalize();
  return new Blob([withEditList(target.buffer, w.rate, total, skip) as BlobPart], { type: "audio/mp4" });
}

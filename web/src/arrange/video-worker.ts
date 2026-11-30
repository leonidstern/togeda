// The picture track's file work, off the page (video design, section A):
// reads a linked .mp4 or .mov (frame rate, size, length, start timecode from
// its timecode track) with mp4box.js (BSD-3), and finds where the picture
// cuts by decoding every frame with WebCodecs and comparing each one, shrunk
// to 32×18, with the one before; and makes the 720p copy collaborators play
// (section B): every frame re-encoded at its own time, H.264 in an .mp4 with
// mp4-muxer (MIT), hashed for upload; and reads the video's own sound for a
// guide track (AAC or Opus through WebCodecs, or the PCM in an editor's
// .mov, read by ./mov.ts) into a 24-bit WAV; keeps a fingerprint of every
// frame (16×9 brightness) for finding the 2-pop's flash and comparing two
// cuts (./conform.ts); and makes the small mix
// reviewers play (section F): the printed mix encoded as AAC (Opus where the
// browser can't make AAC) in an .mp4, with its waveform. Nothing leaves the
// computer here.

import { SYNC_FRAMES } from "../review/mix";
import { createFile, DataStream, Endianness, MP4BoxBuffer, type ISOFile, type Movie, type Sample } from "mp4box";
import { ArrayBufferTarget, FileSystemWritableFileStreamTarget, Muxer, StreamTarget } from "mp4-muxer";
import { hiding, readPcm, soundTracks, type SoundTrack } from "./mov";
import { isMatroska, mkvFrames, mkvInfo, mkvRate } from "./mkv";
import { framesToTc, type Rate } from "./timecode";

// TypeScript 5.6's DOM lib has WebCodecs' video half only; the audio half
// the guide track reads with, as far as it's used here.
type AudioDecoderConfig = { codec: string; sampleRate: number; numberOfChannels: number; description?: BufferSource };
declare class EncodedAudioChunk { constructor(init: { type: "key" | "delta"; timestamp: number; duration?: number; data: BufferSource }); }
declare class AudioData {
  constructor(init: { format: "f32"; sampleRate: number; numberOfFrames: number; numberOfChannels: number; timestamp: number; data: BufferSource });
  readonly numberOfFrames: number; readonly numberOfChannels: number;
  copyTo(dst: Float32Array, o: { planeIndex: number; format: "f32-planar" }): void; close(): void;
}
type AudioEncoderConfig = { codec: string; sampleRate: number; numberOfChannels: number; bitrate?: number };
type EncodedAudioChunkMeta = { decoderConfig?: { codec: string; sampleRate: number; numberOfChannels: number; description?: BufferSource } };
declare class AudioEncoder {
  constructor(init: { output: (c: EncodedAudioChunk, meta?: EncodedAudioChunkMeta) => void; error: (e: DOMException) => void });
  static isConfigSupported(c: AudioEncoderConfig): Promise<{ supported?: boolean }>;
  readonly encodeQueueSize: number;
  configure(c: AudioEncoderConfig): void; encode(d: AudioData): void; flush(): Promise<void>; close(): void;
}
declare class AudioDecoder {
  constructor(init: { output: (d: AudioData) => void; error: (e: DOMException) => void });
  static isConfigSupported(c: AudioDecoderConfig): Promise<{ supported?: boolean }>;
  readonly decodeQueueSize: number;
  configure(c: AudioDecoderConfig): void; decode(c: EncodedAudioChunk): void; flush(): Promise<void>; close(): void;
}

export type Probe = {
  dur: number; w: number; h: number; fps: number; df: boolean; tc: number; codec: string;
  /** WebCodecs can decode it here (cut marks need that; playing needs the browser's video element). */
  decodable: boolean;
};
/** The shared copy (section B): at most 720 lines, every frame at its own time. */
export type Copy = { blob: Blob; hash: string; size: number; w: number; h: number; codec: string };
/**
 * The mix reviewers play: an .mp4 with one sound track, its hash, and up to
 * 2,000 levels (0..255) for its waveform. `sync` is SYNC_FRAMES of the mix
 * itself (mono, 8-bit, base64) from frame `at`: encoders put a short silence
 * before the sound, of a length that depends on the browser, so the review
 * page finds this piece in what it decoded and lines the mix up with the
 * picture to the sample (../review/mix.ts).
 */
export type ReviewMix = { blob: Blob; hash: string; codec: string; dur: number; peaks: number[]; sync: { at: number; data: string } | null };
/**
 * Export Video, To Share: frames [first, first + count) of the picture
 * (counted from its first frame at `fps`) at w×h, H.264 at `bitrate`, with the
 * mix (a 32-bit float WAV of exactly that stretch) as AAC at 256 kbps.
 */
export type ShareJob = {
  file: File; wav: Blob; first: number; count: number; fps: number; w: number; h: number; bitrate: number;
  /** Burn-in: the first frame's timecode (a frame count) and its rate, at the top or bottom, three sizes; null: none. */
  tc: { start: number; rate: Rate; top?: boolean; size?: "small" | "medium" | "large" } | null;
  /**
   * The file in the export folder to write, as folder names from the storage
   * root (export.ts exportFilePath); null: in memory (a private window). Never
   * the file's handle: WebKit (Safari, the Mac app) can't clone one into a
   * worker, and Export Video failed with "The object can not be cloned".
   */
  out: string[] | null;
  /** Opus instead of AAC: only for tests in browsers that can't make AAC (headless Chromium). */
  opus?: boolean;
};
export type ToWorker = { kind: "probe"; file: File } | { kind: "cuts"; file: File } | { kind: "copy"; file: File } | { kind: "audio"; file: File }
  | { kind: "mix"; wav: Blob } | { kind: "share"; job: ShareJob }
  /** Fingerprints only, of the whole file or of seconds [from, to) as it plays. */
  | { kind: "prints"; file: File; from?: number; to?: number };
/**
 * A fingerprint per decoded frame: its picture shrunk to 16×9 brightness
 * values (PRINT bytes each, in `data`), and the second it plays at (`at`, in
 * the file's own clock, edit list applied).
 */
export type Prints = { at: Float64Array; data: Uint8Array };
export const PRINT_W = 16, PRINT_H = 9, PRINT = PRINT_W * PRINT_H;
export type FromWorker =
  | { kind: "probe"; probe: Probe | null; error?: string }
  | { kind: "progress"; done: number }
  | { kind: "cuts"; at: number[]; prints: Prints }
  | { kind: "prints"; prints: Prints }
  | { kind: "copy"; copy: Copy }
  /** The video's own sound as a WAV, or null when it has none. */
  | { kind: "audio"; wav: Blob | null }
  | { kind: "mix"; mix: ReviewMix }
  | { kind: "share"; blob: Blob | null; codec: string }
  | { kind: "error"; error: string };

const CHUNK = 4 << 20;

type Read = (pos: number, end: number) => Promise<ArrayBuffer>;

/** Feeds the file to mp4box from `from`, following where it asks to read next, until `stop` says so. */
async function feed(file: File, read: Read, mp4: ISOFile, stop: () => boolean, from = 0, wait?: () => Promise<void>, onRead?: (pos: number) => void) {
  let pos = from;
  while (pos < file.size && !stop()) {
    const ab = MP4BoxBuffer.fromArrayBuffer(await read(pos, pos + CHUNK), pos);
    const next = mp4.appendBuffer(ab, pos + CHUNK >= file.size);
    pos = next > pos ? next : pos + ab.byteLength;
    onRead?.(pos);
    if (wait) await wait();
  }
}

/**
 * The moov box, read without going through the media data. Sound tracks are
 * hidden from mp4box (./mov.ts) except `keep`: the picture's work needs none,
 * and an editor's PCM sound would take gigabytes as mp4box reads it.
 */
async function open(file: File, keep?: SoundTrack): Promise<{ mp4: ISOFile; info: Movie; read: Read }> {
  const read = hiding(file, (await soundTracks(file)).filter((t) => t !== keep && t.typeAt !== keep?.typeAt));
  const mp4 = createFile();
  let info: Movie | null = null, error = "";
  mp4.onReady = (i) => { info = i; };
  mp4.onError = (_m, e) => { error = String(e); };
  await feed(file, read, mp4, () => !!info || !!error);
  if (!info) { mp4.flush(); if (!info) throw new Error(error || "no movie header"); }
  return { mp4, info, read };
}

/**
 * Seconds to add to a video sample's time to get the time the file plays it
 * at: the edit list's empty lead, less where its first edit starts in the
 * media. Encoders with B-frames (x264, Apple) start the first frame's time at
 * two frames and an edit list takes them back to 0, as the video element does.
 */
function editShift(mp4: ISOFile, info: Movie, id: number, timescale: number): number {
  const trak = mp4.getTrackById(id) as unknown as { edts?: { elst?: { entries: { segment_duration: number; media_time: number }[] } } };
  let empty = 0;
  for (const e of trak.edts?.elst?.entries ?? []) {
    if (e.media_time < 0) { empty += e.segment_duration; continue; }
    return empty / info.timescale - e.media_time / timescale;
  }
  return empty / info.timescale;
}

function description(mp4: ISOFile, id: number): Uint8Array | undefined {
  const entry = mp4.getTrackById(id).mdia.minf.stbl.stsd.entries[0] as unknown as Record<string, { write(s: DataStream): void } | undefined>;
  const box = entry.avcC ?? entry.hvcC ?? entry.vpcC ?? entry.av1C;
  if (!box) return undefined;
  const s = new DataStream(undefined, 0, Endianness.BIG_ENDIAN);
  box.write(s);
  return new Uint8Array(s.buffer, 8); // without the box header
}

/**
 * The file's picture track. mp4box lists only the codecs it knows as video tracks, so a ProRes, DNxHD or MPEG-2
 * .mov would read as "no picture": a track with QuickTime's video handler counts too (its size from the track header).
 */
function videoTrack(mp4: ISOFile, info: Movie): Movie["tracks"][number] | undefined {
  return info.videoTracks[0] ?? info.tracks.find((t) => (mp4.getTrackById(t.id) as unknown as { mdia?: { hdlr?: { handler?: string } } }).mdia?.hdlr?.handler === "vide");
}

async function probe(file: File): Promise<Probe> {
  if (await isMatroska(file)) return probeMkv(file);
  const { mp4, info } = await open(file);
  const v = videoTrack(mp4, info);
  if (!v) throw new Error("no picture in the file");
  const trak = mp4.getTrackById(v.id);
  // Frame rate from the most common frame length (a variable rate file's first frames can be odd).
  const stts = trak.mdia.minf.stbl.stts as unknown as { sample_counts: number[]; sample_deltas: number[] };
  let delta = 0, most = -1;
  stts.sample_deltas.forEach((d, i) => { if (stts.sample_counts[i] > most) { most = stts.sample_counts[i]; delta = d; } });
  const fps = delta ? v.timescale / delta : v.nb_samples / Math.max(1e-6, v.duration / v.timescale);
  // Start timecode: QuickTime's timecode track holds the first frame's number (4 bytes), its sample entry the drop-frame flag.
  let tc = 0, df = false;
  const tm = info.tracks.find((t) => t.codec === "tmcd");
  if (tm) {
    const tt = mp4.getTrackById(tm.id) as unknown as { samples?: Sample[]; mdia: { minf: { stbl: { stsd: { entries: { data?: Uint8Array }[] } } } } };
    const data = tt.mdia.minf.stbl.stsd.entries[0]?.data;
    if (data && data.length >= 8) df = (new DataView(data.buffer, data.byteOffset).getUint32(4) & 1) === 1;
    const s = tt.samples?.[0];
    if (s && s.size >= 4) tc = new DataView(await file.slice(s.offset, s.offset + 4).arrayBuffer()).getUint32(0);
  }
  const config: VideoDecoderConfig = { codec: v.codec, codedWidth: v.video?.width ?? v.track_width, codedHeight: v.video?.height ?? v.track_height, description: description(mp4, v.id) };
  let decodable = false;
  try { decodable = typeof VideoDecoder !== "undefined" && !!(await VideoDecoder.isConfigSupported(config)).supported; } catch { /* unknown codec string */ }
  const dur = v.duration ? v.duration / v.timescale : info.duration / info.timescale;
  return { dur, w: v.video?.width ?? v.track_width, h: v.video?.height ?? v.track_height, fps, df, tc, codec: v.codec, decodable };
}

/** A WebM or Matroska file (./mkv.ts, rec 9): no timecode track there, so it starts at 0. */
async function probeMkv(file: File): Promise<Probe> {
  const info = await mkvInfo(file), t = info.track;
  const fps = await mkvRate(file, info);
  let dur = info.dur;
  if (!(dur > 0)) { let last = 0; await mkvFrames(file, info, (f) => { last = Math.max(last, f.t); }); dur = last + 1 / fps; }
  const config: VideoDecoderConfig = { codec: t.codec, codedWidth: t.w, codedHeight: t.h, ...(t.description ? { description: t.description } : {}) };
  let decodable = false;
  try { decodable = typeof VideoDecoder !== "undefined" && !!(await VideoDecoder.isConfigSupported(config)).supported; } catch { /* unknown codec string */ }
  return { dur, w: t.w, h: t.h, fps, df: false, tc: 0, codec: t.codec, decodable };
}

/** decodeAll for WebM and Matroska: the same frames in the same order, from ./mkv.ts instead of mp4box. */
async function decodeAllMkv(file: File, onFrame: (frame: VideoFrame, shift: number) => void, post: (m: FromWorker) => void, busy: () => boolean, from: number, done: () => boolean) {
  const info = await mkvInfo(file), t = info.track;
  const total = Math.max(1, Math.round(info.dur * (t.frameNs ? 1e9 / t.frameNs : 25)));
  let decoded = 0, failed: unknown = null, started = from <= 0;
  const decoder = new VideoDecoder({
    output: (frame) => {
      if (failed || done()) { frame.close(); return; }
      try { onFrame(frame, 0); decoded++; } catch (e) { failed ??= e; }
    },
    error: (e) => { failed ??= e; },
  });
  decoder.configure({ codec: t.codec, codedWidth: t.w, codedHeight: t.h, ...(t.description ? { description: t.description } : {}) });
  const waiting: EncodedVideoChunk[] = [];
  let lastKey: EncodedVideoChunk[] = [];
  let lastPost = 0;
  const drain = async () => {
    while (waiting.length && !failed && !done()) {
      while (decoder.decodeQueueSize > 4 || busy()) await new Promise((ok) => setTimeout(ok, 2));
      decoder.decode(waiting.shift()!);
      if (performance.now() - lastPost > 500) { lastPost = performance.now(); post({ kind: "progress", done: Math.min(0.99, decoded / total) }); }
    }
  };
  await mkvFrames(file, info, (f) => {
    if (failed || done()) return true;
    const chunk = new EncodedVideoChunk({ type: f.key ? "key" : "delta", timestamp: Math.round(f.t * 1e6), data: f.data });
    if (!started) {
      // From the keyframe before `from`: the frames since the last keyframe wait until it's reached.
      if (f.key) lastKey = [];
      lastKey.push(chunk);
      if (f.t >= from - 1e-6) { started = true; waiting.push(...lastKey); lastKey = []; }
      return false;
    }
    waiting.push(chunk);
    return false;
  }, drain);
  if (!done()) await drain();
  if (!failed) await decoder.flush().catch((e) => { failed ??= e; });
  decoder.close();
  if (failed) throw failed instanceof Error ? failed : new Error(String(failed));
  return { v: { nb_samples: decoded }, decoded, shift: 0 };
}

/**
 * Decodes every frame of the file's picture in order, handing each to
 * `onFrame` (which closes it) with the seconds to add to its time (editShift),
 * with backpressure so memory stays flat. With `from` (seconds, as the file
 * plays) it starts at the keyframe before; `done` stops it early.
 */
async function decodeAll(file: File, onFrame: (frame: VideoFrame, shift: number) => void, post: (m: FromWorker) => void, busy: () => boolean = () => false,
  from = 0, done: () => boolean = () => false) {
  if (await isMatroska(file)) return decodeAllMkv(file, onFrame, post, busy, from, done);
  const { mp4, info, read } = await open(file);
  const v = videoTrack(mp4, info);
  if (!v) throw new Error("no picture in the file");
  const shift = editShift(mp4, info, v.id, v.timescale);
  let decoded = 0, failed: unknown = null;
  const decoder = new VideoDecoder({
    output: (frame) => {
      if (failed || done()) { frame.close(); return; }
      try { onFrame(frame, shift); decoded++; } catch (e) { failed ??= e; }
    },
    error: (e) => { failed ??= e; },
  });
  decoder.configure({ codec: v.codec, codedWidth: v.video?.width ?? v.track_width, codedHeight: v.video?.height ?? v.track_height, description: description(mp4, v.id) });
  // Samples wait here (compressed, small) and go to the decoder only as fast as the frames are used.
  const waiting: EncodedVideoChunk[] = [];
  mp4.onSamples = (id, _u, samples) => {
    for (const s of samples) {
      if (!s.data) continue;
      waiting.push(new EncodedVideoChunk({ type: s.is_sync ? "key" : "delta", timestamp: (s.cts * 1e6) / s.timescale, duration: (s.duration * 1e6) / s.timescale, data: s.data }));
    }
    mp4.releaseUsedSamples(id, samples[samples.length - 1].number + 1);
  };
  let lastPost = 0;
  const drain = async () => {
    while (waiting.length && !failed && !done()) {
      while (decoder.decodeQueueSize > 4 || busy()) await new Promise((ok) => setTimeout(ok, 2));
      decoder.decode(waiting.shift()!);
      if (performance.now() - lastPost > 500) { lastPost = performance.now(); post({ kind: "progress", done: Math.min(0.99, decoded / Math.max(1, v.nb_samples)) }); }
    }
  };
  mp4.setExtractionOptions(v.id, undefined, { nbSamples: 60 });
  mp4.start();
  // From the first frame's data on (after the header in most files, before it in some), or the keyframe before `from`.
  await feed(file, read, mp4, () => !!failed || done(), mp4.seek(Math.max(0, from - shift), true).offset, drain);
  if (!done()) { mp4.flush(); await drain(); }
  if (!failed) await decoder.flush().catch((e) => { failed ??= e; });
  decoder.close();
  if (failed) throw failed instanceof Error ? failed : new Error(String(failed));
  return { v, decoded, shift };
}

/** Collects fingerprints from 32×18 RGBA pictures: each 2×2 block's brightness. */
/**
 * Frames scaled down to w×h in halves from 8×, smoothing each step: one step
 * from 1080 lines reads only a few pixels of each block, so grain and
 * compression would count as much as the picture.
 */
function shrinker(w: number, h: number) {
  const steps = [3, 2, 1, 0].map((k) => {
    const c = new OffscreenCanvas(w << k, h << k), g = c.getContext("2d", { willReadFrequently: k === 0 })!;
    g.imageSmoothingQuality = "high";
    return { c, g };
  });
  const last = steps[steps.length - 1].g;
  return (frame: VideoFrame): Uint8ClampedArray => {
    let src: CanvasImageSource = frame;
    for (const s of steps) { s.g.drawImage(src, 0, 0, s.c.width, s.c.height); src = s.c; }
    return last.getImageData(0, 0, w, h).data;
  };
}
function printer() {
  let at = new Float64Array(4096), data = new Uint8Array(4096 * PRINT), n = 0;
  return {
    add(t: number, px: Uint8ClampedArray) {
      if (n === at.length) {
        const a = new Float64Array(n * 2), d = new Uint8Array(n * 2 * PRINT);
        a.set(at); d.set(data); at = a; data = d;
      }
      at[n] = t;
      const o = n * PRINT;
      for (let y = 0; y < PRINT_H; y++) for (let x = 0; x < PRINT_W; x++) {
        let sum = 0;
        for (const [dx, dy] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
          const i = ((y * 2 + dy) * PRINT_W * 2 + x * 2 + dx) * 4;
          sum += px[i] * 0.299 + px[i + 1] * 0.587 + px[i + 2] * 0.114;
        }
        data[o + y * PRINT_W + x] = Math.round(sum / 4);
      }
      n++;
    },
    done(shift: number): Prints {
      const a = at.slice(0, n);
      for (let i = 0; i < n; i++) a[i] += shift;
      return { at: a, data: data.slice(0, n * PRINT) };
    },
  };
}

/**
 * Cuts: a frame whose brightness spread differs a lot from the one before,
 * and much more than the frames just before differed from each other (so a
 * flash or a fast pan isn't one). At least half a second apart. Every
 * frame's fingerprint comes back too.
 */
async function cuts(file: File, post: (m: FromWorker) => void) {
  const W = PRINT_W * 2, H = PRINT_H * 2, BINS = 16;
  const shrink = shrinker(W, H);
  let prev: Float32Array | null = null;
  const recent: number[] = [];
  const found: number[] = [];
  const prints = printer();
  let lastCut = -Infinity;
  const done = await decodeAll(file, (frame) => {
    const t = frame.timestamp / 1e6;
    const px = shrink(frame), hist = new Float32Array(BINS * 3);
    frame.close();
    prints.add(t, px);
    for (let i = 0; i < px.length; i += 4) { hist[px[i] >> 4]++; hist[BINS + (px[i + 1] >> 4)]++; hist[2 * BINS + (px[i + 2] >> 4)]++; }
    if (prev) {
      let d = 0;
      for (let i = 0; i < hist.length; i++) d += Math.abs(hist[i] - prev[i]);
      d /= 2 * 3 * W * H; // 0: same colours, 1: none in common
      const usual = recent.length ? recent.reduce((a, b) => a + b, 0) / recent.length : 0;
      if (d > 0.3 && d > 3 * usual + 0.05 && t - lastCut >= 0.5) { found.push(t); lastCut = t; }
      recent.push(d);
      if (recent.length > 8) recent.shift();
    }
    prev = hist;
  }, post);
  // Frame times are the samples' own; the file plays them at the edit list's times.
  const { shift } = done;
  post({ kind: "cuts", at: found.map((t) => t + shift).filter((t) => t > 0), prints: prints.done(shift) });
}

/** Fingerprints of the frames playing in seconds [from, to) of the file (all of it without them). */
async function printsOf(file: File, post: (m: FromWorker) => void, from = 0, to = Infinity) {
  const shrink = shrinker(PRINT_W * 2, PRINT_H * 2);
  const prints = printer();
  let shift = 0, past = false;
  await decodeAll(file, (frame, s) => {
    shift = s;
    const t = frame.timestamp / 1e6 + s;
    if (t >= to) { past = true; frame.close(); return; }
    if (t < from - 1e-6) { frame.close(); return; }
    const px = shrink(frame);
    frame.close();
    prints.add(t - s, px);
  }, post, () => false, from, () => past);
  post({ kind: "prints", prints: prints.done(shift) });
}

/** H.264 where this browser encodes it (every current one does), else VP9. */
const CODECS = [
  { codec: "avc1.640028", mux: "avc" as const }, // High 4.0
  { codec: "avc1.4d0028", mux: "avc" as const }, // Main 4.0
  { codec: "vp09.00.40.08", mux: "vp9" as const },
];
const COPY_LINES = 720;
/** About 180 MB for 20 minutes at 1280×720; less for smaller pictures. */
const COPY_BITRATE = 1_200_000;

/**
 * The shared copy: every frame scaled to at most 720 lines and encoded at the
 * time it had, so the copy's frame N is the original's frame N. A keyframe
 * each second keeps seeking quick. The picture only; the song is the sound.
 */
async function copy(file: File, post: (m: FromWorker) => void) {
  const p = await probe(file);
  if (!p.decodable) throw new Error(`this browser can't read its picture (${p.codec.split(".")[0]})`);
  const h = Math.min(COPY_LINES, p.h) & ~1, w = Math.round((p.w * h) / p.h / 2) * 2;
  const bitrate = Math.max(300_000, Math.round((COPY_BITRATE * w * h) / (1280 * 720)));
  const fps = p.fps || 24;
  let pick: (typeof CODECS)[number] | null = null;
  for (const c of CODECS) {
    const sup = await VideoEncoder.isConfigSupported({ codec: c.codec, width: w, height: h, bitrate, framerate: fps, ...(c.mux === "avc" ? { avc: { format: "avc" } } : {}) }).catch(() => null);
    if (sup?.supported) { pick = c; break; }
  }
  if (!pick) throw new Error("this browser can't make video files");
  const muxer = new Muxer({ target: new ArrayBufferTarget(), video: { codec: pick.mux, width: w, height: h }, fastStart: "in-memory", firstTimestampBehavior: "offset" });
  let failed: unknown = null;
  const encoder = new VideoEncoder({
    output: (chunk, meta) => muxer.addVideoChunk(chunk, meta),
    error: (e) => { failed ??= e; },
  });
  encoder.configure({ codec: pick.codec, width: w, height: h, bitrate, framerate: fps, latencyMode: "quality", ...(pick.mux === "avc" ? { avc: { format: "avc" as const } } : {}) });
  const canvas = new OffscreenCanvas(w, h), g = canvas.getContext("2d")!;
  const keyEvery = Math.max(1, Math.round(fps));
  const each = Math.round(1e6 / fps);
  let n = 0, started = false;
  const put = (timestamp: number, duration: number) => {
    const out = new VideoFrame(canvas, { timestamp, duration });
    encoder.encode(out, { keyFrame: n++ % keyEvery === 0 });
    out.close();
  };
  // Frames go in at the time the file plays them (its edit list: an empty lead, a trimmed start), so the copy's clock is the original's.
  await decodeAll(file, (frame, shift) => {
    if (failed) { frame.close(); throw failed; }
    const at = Math.round(frame.timestamp + shift * 1e6);
    if (at < -each / 2) { frame.close(); return; } // before the edit's start: not played
    g.drawImage(frame, 0, 0, w, h);
    const duration = frame.duration ?? each;
    frame.close();
    // A leading empty edit: the muxer starts at 0, so the first picture holds until its time.
    if (!started) { started = true; for (let t = 0; t + each / 2 < at; t += each) put(t, each); }
    put(Math.max(0, at), duration);
  }, post, () => encoder.encodeQueueSize > 8);
  await encoder.flush();
  encoder.close();
  if (failed) throw failed;
  muxer.finalize();
  const buf = muxer.target.buffer;
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", buf));
  const hash = Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("");
  post({ kind: "copy", copy: { blob: new Blob([buf], { type: "video/mp4" }), hash, size: buf.byteLength, w, h, codec: pick.codec } });
}

/** A 24-bit WAV of `ch` channels. */
function wav(chans: Float32Array[], rate: number): Blob {
  const n = chans[0]?.length ?? 0, ch = chans.length, data = n * ch * 3;
  const out = new Uint8Array(44 + data), dv = new DataView(out.buffer);
  const str = (o: number, t: string) => { for (let i = 0; i < t.length; i++) out[o + i] = t.charCodeAt(i); };
  str(0, "RIFF"); dv.setUint32(4, 36 + data, true); str(8, "WAVE"); str(12, "fmt ");
  dv.setUint32(16, 16, true); dv.setUint16(20, 1, true); dv.setUint16(22, ch, true); dv.setUint32(24, rate, true);
  dv.setUint32(28, rate * ch * 3, true); dv.setUint16(32, ch * 3, true); dv.setUint16(34, 24, true); str(36, "data"); dv.setUint32(40, data, true);
  let o = 44;
  for (let i = 0; i < n; i++) for (let c = 0; c < ch; c++) {
    const v = Math.round(Math.max(-1, Math.min(1, chans[c][i])) * 8388607);
    out[o++] = v & 255; out[o++] = (v >> 8) & 255; out[o++] = (v >> 16) & 255;
  }
  return new Blob([out], { type: "audio/wav" });
}

/**
 * The guide track: the file's first sound track, decoded whole, starting
 * where the video's first frame is (the encoder's lead-in that the edit list
 * skips is left out, so the sound stays on the picture's frames). PCM (an
 * editor's .mov) is read straight from the file (./mov.ts); AAC and Opus go
 * through WebCodecs.
 */
async function sound(file: File, post: (m: FromWorker) => void) {
  if (await isMatroska(file)) throw new Error("Togeda doesn't read a WebM or MKV file's own sound yet: use the sound as a WAV");
  const first = (await soundTracks(file))[0];
  if (first?.pcm) {
    const chans = await readPcm(file, first, (done) => post({ kind: "progress", done: Math.min(0.99, done) }));
    post({ kind: "audio", wav: chans[0]?.length ? wav(chans, first.rate) : null });
    return;
  }
  const { mp4, info, read } = await open(file, first);
  const a = info.audioTracks[0];
  if (!a?.audio) { post({ kind: "audio", wav: null }); return; }
  const rate = a.audio.sample_rate, ch = Math.max(1, Math.min(8, a.audio.channel_count));
  const trak = mp4.getTrackById(a.id) as unknown as {
    edts?: { elst?: { entries: { media_time: number; segment_duration: number }[] } };
    mdia: { minf: { stbl: { stsd: { entries: Record<string, unknown>[] } } } };
  };
  const entry = trak.mdia.minf.stbl.stsd.entries[0] as { type?: string; esds?: { esd?: { descs?: { descs?: { data?: Uint8Array }[] }[] } } };
  const lead = Math.max(0, trak.edts?.elst?.entries.find((e) => e.media_time >= 0)?.media_time ?? 0) * rate / a.timescale;
  // The edit list's empty lead (in movie time) is silence before the sound; the picture starts at time 0.
  let emptyLead = 0;
  for (const e of trak.edts?.elst?.entries ?? []) { if (e.media_time >= 0) break; emptyLead += e.segment_duration; }
  const silence = Math.round((emptyLead / info.timescale) * rate);
  const parts: Float32Array[][] = Array.from({ length: ch }, () => []);
  let failed: unknown = null;
  const decoder = new AudioDecoder({
    output: (d) => {
      try {
        for (let c = 0; c < ch; c++) {
          const buf = new Float32Array(d.numberOfFrames);
          d.copyTo(buf, { planeIndex: Math.min(c, d.numberOfChannels - 1), format: "f32-planar" });
          parts[c].push(buf);
        }
      } catch (e) { failed ??= e; }
      d.close();
    },
    error: (e) => { failed ??= e; },
  });
  const desc = entry.esds?.esd?.descs?.[0]?.descs?.[0]?.data;
  const config: AudioDecoderConfig = { codec: a.codec.startsWith("mp4a") ? a.codec : a.codec.toLowerCase(), sampleRate: rate, numberOfChannels: ch, ...(desc ? { description: desc } : {}) };
  if (!(await AudioDecoder.isConfigSupported(config).catch(() => null))?.supported) throw new Error(`this browser can't read its sound (${a.codec})`);
  decoder.configure(config);
  const waiting: EncodedAudioChunk[] = [];
  let got = 0;
  mp4.onSamples = (id, _u, samples) => {
    for (const s of samples) {
      if (!s.data) continue;
      got++;
      waiting.push(new EncodedAudioChunk({ type: "key", timestamp: (s.cts * 1e6) / s.timescale, duration: (s.duration * 1e6) / s.timescale, data: s.data }));
    }
    mp4.releaseUsedSamples(id, samples[samples.length - 1].number + 1);
  };
  let lastPost = 0;
  const drain = async () => {
    while (waiting.length && !failed) {
      while (decoder.decodeQueueSize > 16) await new Promise((ok) => setTimeout(ok, 2));
      decoder.decode(waiting.shift()!);
    }
    if (performance.now() - lastPost > 500) { lastPost = performance.now(); post({ kind: "progress", done: Math.min(0.99, got / Math.max(1, a.nb_samples)) }); }
  };
  mp4.setExtractionOptions(a.id, undefined, { nbSamples: 200 });
  mp4.start();
  await feed(file, read, mp4, () => !!failed, mp4.seek(0, true).offset, drain);
  mp4.flush();
  await drain();
  if (!failed) await decoder.flush().catch((e) => { failed ??= e; });
  decoder.close();
  if (failed) throw failed instanceof Error ? failed : new Error(String(failed));
  const skip = Math.round(lead);
  const chans = parts.map((list) => {
    const all = new Float32Array(list.reduce((n, x) => n + x.length, 0));
    let o = 0;
    for (const x of list) { all.set(x, o); o += x.length; }
    const played = all.subarray(Math.min(skip, all.length));
    if (!silence || !played.length) return played;
    const out = new Float32Array(silence + played.length);
    out.set(played, silence);
    return out;
  });
  post({ kind: "audio", wav: chans[0].length ? wav(chans, rate) : null });
}

/** The parts of a WAV file the mix needs: where its samples are and how they're stored. */
async function wavInfo(wav: Blob) {
  const head = new DataView(await wav.slice(0, Math.min(wav.size, 4096)).arrayBuffer());
  const tag = (o: number) => String.fromCharCode(head.getUint8(o), head.getUint8(o + 1), head.getUint8(o + 2), head.getUint8(o + 3));
  if (head.byteLength < 12 || tag(0) !== "RIFF" || tag(8) !== "WAVE") throw new Error("the mix isn't a WAV file");
  let o = 12, ch = 0, rate = 0, bits = 0, float = false;
  while (o + 8 <= head.byteLength) {
    const id = tag(o), size = head.getUint32(o + 4, true);
    if (id === "fmt ") {
      const fmt = head.getUint16(o + 8, true);
      ch = head.getUint16(o + 10, true); rate = head.getUint32(o + 12, true); bits = head.getUint16(o + 22, true);
      float = fmt === 3 || (fmt === 0xfffe && head.getUint16(o + 32, true) === 3);
    } else if (id === "data") {
      if (!float || bits !== 32 || !ch) throw new Error("the mix must be 32-bit float");
      return { ch, rate, start: o + 8, frames: Math.floor(Math.min(size, wav.size - o - 8) / (4 * ch)) };
    }
    o += 8 + size + (size & 1);
  }
  throw new Error("the mix has no samples");
}

/**
 * The review mix: AAC at 256 kbps (iPhones and every browser play it), or
 * Opus at 192 kbps where this browser can't encode AAC (Firefox, Linux).
 */
async function reviewMix(wav: Blob, post: (m: FromWorker) => void) {
  const { ch, rate, start, frames } = await wavInfo(wav);
  const channels = Math.min(2, ch);
  const aac: AudioEncoderConfig = { codec: "mp4a.40.2", sampleRate: rate, numberOfChannels: channels, bitrate: 256_000 };
  const opus: AudioEncoderConfig = { codec: "opus", sampleRate: rate, numberOfChannels: channels, bitrate: 192_000 };
  const useAac = !!(await AudioEncoder.isConfigSupported(aac).catch(() => null))?.supported;
  if (!useAac && !(await AudioEncoder.isConfigSupported(opus).catch(() => null))?.supported) throw new Error("this browser can't make the review mix");
  const muxer = new Muxer({ target: new ArrayBufferTarget(), audio: { codec: useAac ? "aac" : "opus", sampleRate: rate, numberOfChannels: channels }, fastStart: "in-memory", firstTimestampBehavior: "offset" });
  let failed: unknown = null;
  const encoder = new AudioEncoder({
    output: (c, meta) => { try { muxer.addAudioChunk(c as never, meta as never); } catch (e) { failed ??= e; } },
    error: (e) => { failed ??= e; },
  });
  encoder.configure(useAac ? aac : opus);
  const BUCKETS = Math.min(2000, Math.max(1, Math.ceil(frames / 256)));
  const peaks = new Float32Array(BUCKETS);
  const STEP = rate; // a second at a time
  // Where the sound starts most sharply in the first two minutes (the loudest jump between 1,024-frame blocks), for `sync`.
  const BLOCK = 1024, scan = Math.min(frames, 120 * rate);
  let prev = 0, best = { at: -1, jump: 0 }, acc = 0;
  let lastPost = 0;
  for (let f = 0; f < frames && !failed; f += STEP) {
    const n = Math.min(STEP, frames - f);
    const src = new Float32Array(await wav.slice(start + f * 4 * ch, start + (f + n) * 4 * ch).arrayBuffer());
    const data = new Float32Array(n * channels);
    for (let i = 0; i < n; i++) {
      let peak = 0;
      for (let c = 0; c < channels; c++) { const v = src[i * ch + c]; data[i * channels + c] = v; peak = Math.max(peak, Math.abs(v)); }
      const b = Math.min(BUCKETS - 1, Math.floor(((f + i) / frames) * BUCKETS));
      if (peak > peaks[b]) peaks[b] = peak;
      const at = f + i;
      if (at < scan) {
        acc += src[i * ch] * src[i * ch];
        if ((at + 1) % BLOCK === 0) {
          const rms = Math.sqrt(acc / BLOCK);
          if (rms - prev > best.jump) best = { at: at + 1 - BLOCK, jump: rms - prev };
          prev = rms;
          acc = 0;
        }
      }
    }
    while (encoder.encodeQueueSize > 8) await new Promise((ok) => setTimeout(ok, 1));
    encoder.encode(new AudioData({ format: "f32", sampleRate: rate, numberOfFrames: n, numberOfChannels: channels, timestamp: Math.round((f / rate) * 1e6), data }));
    if (performance.now() - lastPost > 300) { lastPost = performance.now(); post({ kind: "progress", done: Math.min(0.99, f / frames) }); }
  }
  if (!failed) await encoder.flush().catch((e) => { failed ??= e; });
  encoder.close();
  if (failed) throw failed instanceof Error ? failed : new Error(String(failed));
  muxer.finalize();
  const buf = muxer.target.buffer;
  let sync: ReviewMix["sync"] = null;
  if (best.at >= 0 && frames >= SYNC_FRAMES) {
    const at = Math.max(0, Math.min(frames - SYNC_FRAMES, best.at - SYNC_FRAMES / 4));
    const src = new Float32Array(await wav.slice(start + at * 4 * ch, start + (at + SYNC_FRAMES) * 4 * ch).arrayBuffer());
    let top = 1e-9;
    for (let i = 0; i < SYNC_FRAMES; i++) top = Math.max(top, Math.abs(src[i * ch]));
    const bytes = new Uint8Array(SYNC_FRAMES);
    for (let i = 0; i < SYNC_FRAMES; i++) bytes[i] = Math.round((src[i * ch] / top) * 127) & 0xff;
    sync = { at, data: btoa(String.fromCharCode(...bytes)) };
  }
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", buf));
  const hash = Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("");
  post({ kind: "mix", mix: {
    blob: new Blob([buf], { type: "audio/mp4" }), hash, codec: useAac ? "aac" : "opus", dur: frames / rate,
    peaks: Array.from(peaks, (p) => Math.round(Math.min(1, p) * 255)), sync,
  } });
}

type SyncHandle = { write(b: Uint8Array, o: { at: number }): number; flush(): void; close(): void };
/**
 * The export folder's file at `path`, opened here: a writable stream where
 * the worker has one, else a sync access handle (Safari before 26 has only
 * that in a worker). Null when it can't be opened: the .mp4 is made in memory.
 */
async function diskTarget(path: string[]) {
  try {
    let dir = await navigator.storage.getDirectory();
    for (const d of path.slice(0, -1)) dir = await dir.getDirectoryHandle(d);
    const fh = await dir.getFileHandle(path[path.length - 1], { create: true });
    if ("createWritable" in fh) {
      const s = await fh.createWritable();
      return { target: new FileSystemWritableFileStreamTarget(s), close: () => s.close(), abort: () => s.abort() };
    }
    const h = await (fh as unknown as { createSyncAccessHandle(): Promise<SyncHandle> }).createSyncAccessHandle();
    return {
      target: new StreamTarget({ onData: (data, at) => { h.write(data, { at }); } }),
      close: async () => { h.flush(); h.close(); }, abort: async () => h.close(),
    };
  } catch {
    return null;
  }
}

/** Where muxed bytes go without the disk: in order, with the few later writes (box sizes) patched into what's there. */
function memoryTarget() {
  const parts: Uint8Array[] = [];
  let size = 0;
  const target = new StreamTarget({ chunked: true, onData: (data, pos) => {
    let at = 0;
    for (const p of parts) {
      const s = Math.max(pos, at), e = Math.min(pos + data.length, at + p.length);
      if (s < e) p.set(data.subarray(s - pos, e - pos), s - at);
      at += p.length;
    }
    if (pos + data.length > size) { parts.push(data.slice(Math.max(0, size - pos))); size = pos + data.length; }
  } });
  return { target, blob: () => new Blob(parts as BlobPart[], { type: "video/mp4" }) };
}

/**
 * To Share: each frame of the stretch decoded, scaled, with its timecode
 * drawn on it if asked, and encoded at its place (frame N of the file is
 * frame first + N of the picture, at exact frame times); the mix encoded
 * alongside, a second ahead of the picture, so the two interleave in the
 * file. Keyframes every two seconds.
 */
async function share(j: ShareJob, post: (m: FromWorker) => void) {
  const { w, h, fps } = j;
  let pick = "";
  const levels = fps > 30.5 ? ["avc1.64002a", "avc1.640033", "avc1.4d002a"] : ["avc1.640028", "avc1.64002a", "avc1.4d0028"];
  for (const codec of levels) {
    const sup = await VideoEncoder.isConfigSupported({ codec, width: w, height: h, bitrate: j.bitrate, framerate: fps, avc: { format: "avc" } }).catch(() => null);
    if (sup?.supported) { pick = codec; break; }
  }
  if (!pick) throw new Error(`this browser can't make H.264 at ${w}×${h}`);
  const { ch, rate, start, frames } = await wavInfo(j.wav);
  const channels = Math.min(2, ch);
  const audio: AudioEncoderConfig = j.opus ? { codec: "opus", sampleRate: rate, numberOfChannels: channels, bitrate: 192_000 }
    : { codec: "mp4a.40.2", sampleRate: rate, numberOfChannels: channels, bitrate: 256_000 };
  if (!(await AudioEncoder.isConfigSupported(audio).catch(() => null))?.supported) throw new Error("this browser can't make AAC");

  const disk = j.out ? await diskTarget(j.out) : null;
  const mem = disk ? null : memoryTarget();
  const muxer = new Muxer({ target: disk ? disk.target : mem!.target, fastStart: false,
    video: { codec: "avc", width: w, height: h }, audio: { codec: j.opus ? "opus" : "aac", sampleRate: rate, numberOfChannels: channels } });
  let failed: unknown = null;
  const fail = (e: unknown) => { failed ??= e; };
  const venc = new VideoEncoder({ output: (c, meta) => { try { muxer.addVideoChunk(c, meta); } catch (e) { fail(e); } }, error: fail });
  venc.configure({ codec: pick, width: w, height: h, bitrate: j.bitrate, framerate: fps, latencyMode: "quality", avc: { format: "avc" } });
  const aenc = new AudioEncoder({ output: (c, meta) => { try { muxer.addAudioChunk(c as never, meta as never); } catch (e) { fail(e); } }, error: fail });
  aenc.configure(audio);

  // The mix, a second at a time, never more than a second ahead of the picture.
  let made = 0, videoDone = false, af = 0;
  const pump = (async () => {
    try {
    while (af < frames && !failed) {
      if (!videoDone && af > ((made + 1) / fps) * rate + rate) { await new Promise((ok) => setTimeout(ok, 4)); continue; }
      while (aenc.encodeQueueSize > 8) await new Promise((ok) => setTimeout(ok, 1));
      const n = Math.min(rate, frames - af);
      const src = new Float32Array(await j.wav.slice(start + af * 4 * ch, start + (af + n) * 4 * ch).arrayBuffer());
      let data = src;
      if (channels !== ch) { data = new Float32Array(n * channels); for (let i = 0; i < n; i++) for (let c = 0; c < channels; c++) data[i * channels + c] = src[i * ch + c]; }
      aenc.encode(new AudioData({ format: "f32", sampleRate: rate, numberOfFrames: n, numberOfChannels: channels, timestamp: Math.round((af / rate) * 1e6), data }));
      af += n;
    }
    } catch (e) { fail(e); }
  })();

  const canvas = new OffscreenCanvas(w, h), g = canvas.getContext("2d")!;
  // The picture as it came (no burn-in), so a slot the file skips can repeat it with its own timecode.
  const pic = new OffscreenCanvas(w, h), pg = pic.getContext("2d")!;
  // Burn-in: white on a dark box at the bottom (or top), sized to the picture (Medium: about 28 px of type at 1080 lines).
  const px = Math.max(12, Math.round(h * { small: 0.019, medium: 0.026, large: 0.036 }[j.tc?.size ?? "medium"]));
  g.font = `500 ${px}px ui-monospace, "SF Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace`;
  const boxW = Math.ceil(g.measureText("00:00:00:00").width + px), boxH = Math.round(px * 1.5);
  const keyEvery = Math.max(1, Math.round(fps * 2));
  const slot = (at: number) => {
    g.drawImage(pic, 0, 0);
    if (j.tc) {
      const x = Math.round((w - boxW) / 2), y = j.tc.top ? Math.round(px * 0.8) : h - boxH - Math.round(px * 0.8);
      g.fillStyle = "rgba(0,0,0,0.75)";
      g.fillRect(x, y, boxW, boxH);
      g.fillStyle = "#fff";
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillText(framesToTc(j.tc.start + at, j.tc.rate), w / 2, y + boxH / 2 + 1);
    }
    const out = new VideoFrame(canvas, { timestamp: Math.round((at * 1e6) / fps), duration: Math.round(1e6 / fps) });
    venc.encode(out, { keyFrame: at % keyEvery === 0 });
    out.close();
  };
  let lastPost = 0, have = false;
  try {
    await decodeAll(j.file, (frame, shift) => {
      const n = Math.round((frame.timestamp / 1e6 + shift) * fps) - j.first; // this frame's place in the stretch
      if (failed) { frame.close(); throw failed; }
      if (n < made) { frame.close(); return; } // before the stretch (from the keyframe before it), or a repeat
      // A frame the file skips (a gap) repeats the one before, so frame N stays frame first + N.
      if (have) while (made < n && made < j.count) slot(made++);
      pg.drawImage(frame, 0, 0, w, h);
      frame.close();
      have = true;
      while (made <= n && made < j.count) slot(made++); // the frame's own slot (the first one also fills any before it)
      if (performance.now() - lastPost > 300) { lastPost = performance.now(); post({ kind: "progress", done: Math.min(0.99, made / j.count) }); }
    }, () => {}, () => venc.encodeQueueSize > 8, j.first / fps, () => made >= j.count || !!failed);
  } catch (e) { fail(e); } // the encoders, the mix and the file are closed below, whatever stopped it
  if (!failed && made < j.count) failed = new Error(`the picture ended after ${made} of ${j.count} frames`);
  videoDone = true;
  await pump;
  if (!failed) await venc.flush().catch(fail);
  if (!failed) await aenc.flush().catch(fail);
  for (const e of [venc, aenc]) { try { e.close(); } catch { /* already closed */ } }
  if (failed) { await disk?.abort().catch(() => {}); throw failed instanceof Error ? failed : new Error(String(failed)); }
  muxer.finalize();
  await disk?.close();
  post({ kind: "share", blob: mem ? mem.blob() : null, codec: pick });
}

self.onmessage = async (e: MessageEvent<ToWorker>) => {
  const post = (m: FromWorker) => (self as unknown as Worker).postMessage(m);
  const m = e.data;
  try {
    if (m.kind === "probe") post({ kind: "probe", probe: await probe(m.file) });
    else if (m.kind === "copy") await copy(m.file, post);
    else if (m.kind === "audio") await sound(m.file, post);
    else if (m.kind === "mix") await reviewMix(m.wav, post);
    else if (m.kind === "share") await share(m.job, post);
    else if (m.kind === "prints") await printsOf(m.file, post, m.from, m.to);
    else await cuts(m.file, post);
  } catch (err) {
    if (m.kind === "probe") post({ kind: "probe", probe: null, error: String((err as Error)?.message ?? err) });
    else post({ kind: "error", error: String((err as Error)?.message ?? err) });
  }
};

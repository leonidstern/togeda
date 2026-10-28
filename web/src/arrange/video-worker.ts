// The picture track's file work, off the page (video design, section A):
// reads a linked .mp4 or .mov (frame rate, size, length, start timecode from
// its timecode track) with mp4box.js (BSD-3), and finds where the picture
// cuts by decoding every frame with WebCodecs and comparing each one, shrunk
// to 32×18, with the one before. Nothing leaves the computer.

import { createFile, DataStream, Endianness, MP4BoxBuffer, type ISOFile, type Movie, type Sample } from "mp4box";

export type Probe = {
  dur: number; w: number; h: number; fps: number; df: boolean; tc: number; codec: string;
  /** WebCodecs can decode it here (cut marks need that; playing needs the browser's video element). */
  decodable: boolean;
};
export type ToWorker = { kind: "probe"; file: File } | { kind: "cuts"; file: File };
export type FromWorker =
  | { kind: "probe"; probe: Probe | null; error?: string }
  | { kind: "progress"; done: number }
  | { kind: "cuts"; at: number[] }
  | { kind: "error"; error: string };

const CHUNK = 4 << 20;

/** Feeds the file to mp4box from `from`, following where it asks to read next, until `stop` says so. */
async function feed(file: File, mp4: ISOFile, stop: () => boolean, from = 0, wait?: () => Promise<void>, onRead?: (pos: number) => void) {
  let pos = from;
  while (pos < file.size && !stop()) {
    const ab = MP4BoxBuffer.fromArrayBuffer(await file.slice(pos, pos + CHUNK).arrayBuffer(), pos);
    const next = mp4.appendBuffer(ab, pos + CHUNK >= file.size);
    pos = next > pos ? next : pos + ab.byteLength;
    onRead?.(pos);
    if (wait) await wait();
  }
}

/** The moov box, read without going through the media data. */
async function open(file: File): Promise<{ mp4: ISOFile; info: Movie }> {
  const mp4 = createFile();
  let info: Movie | null = null, error = "";
  mp4.onReady = (i) => { info = i; };
  mp4.onError = (_m, e) => { error = String(e); };
  await feed(file, mp4, () => !!info || !!error);
  if (!info) { mp4.flush(); if (!info) throw new Error(error || "no movie header"); }
  return { mp4, info };
}

function description(mp4: ISOFile, id: number): Uint8Array | undefined {
  const entry = mp4.getTrackById(id).mdia.minf.stbl.stsd.entries[0] as unknown as Record<string, { write(s: DataStream): void } | undefined>;
  const box = entry.avcC ?? entry.hvcC ?? entry.vpcC ?? entry.av1C;
  if (!box) return undefined;
  const s = new DataStream(undefined, 0, Endianness.BIG_ENDIAN);
  box.write(s);
  return new Uint8Array(s.buffer, 8); // without the box header
}

async function probe(file: File): Promise<Probe> {
  const { mp4, info } = await open(file);
  const v = info.videoTracks[0];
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

/**
 * Cuts: a frame whose brightness spread differs a lot from the one before,
 * and much more than the frames just before differed from each other (so a
 * flash or a fast pan isn't one). At least half a second apart.
 */
async function cuts(file: File, post: (m: FromWorker) => void) {
  const { mp4, info } = await open(file);
  const v = info.videoTracks[0];
  if (!v) throw new Error("no picture in the file");
  const W = 32, H = 18, BINS = 16;
  const canvas = new OffscreenCanvas(W, H), g = canvas.getContext("2d", { willReadFrequently: true })!;
  let prev: Float32Array | null = null;
  const recent: number[] = [];
  const found: number[] = [];
  let lastCut = -1, decoded = 0;
  const decoder = new VideoDecoder({
    output: (frame) => {
      const t = frame.timestamp / 1e6;
      g.drawImage(frame, 0, 0, W, H);
      frame.close();
      const px = g.getImageData(0, 0, W, H).data, hist = new Float32Array(BINS * 3);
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
      decoded++;
    },
    error: (e) => post({ kind: "error", error: String(e) }),
  });
  decoder.configure({ codec: v.codec, codedWidth: v.video?.width ?? v.track_width, codedHeight: v.video?.height ?? v.track_height, description: description(mp4, v.id) });
  mp4.onSamples = (id, _u, samples) => {
    for (const s of samples) {
      if (!s.data) continue;
      decoder.decode(new EncodedVideoChunk({ type: s.is_sync ? "key" : "delta", timestamp: (s.cts * 1e6) / s.timescale, duration: (s.duration * 1e6) / s.timescale, data: s.data }));
    }
    mp4.releaseUsedSamples(id, samples[samples.length - 1].number + 1);
  };
  mp4.setExtractionOptions(v.id, undefined, { nbSamples: 60 });
  mp4.start();
  let lastPost = 0;
  // From the first frame's data on: after the header in most files, before it in some.
  await feed(file, mp4, () => false, mp4.seek(0, true).offset, async () => {
    while (decoder.decodeQueueSize > 30) await new Promise((ok) => setTimeout(ok, 5));
    if (performance.now() - lastPost > 500) { lastPost = performance.now(); post({ kind: "progress", done: Math.min(0.99, decoded / Math.max(1, v.nb_samples)) }); }
  });
  mp4.flush();
  await decoder.flush();
  decoder.close();
  post({ kind: "cuts", at: found });
}

self.onmessage = async (e: MessageEvent<ToWorker>) => {
  const post = (m: FromWorker) => (self as unknown as Worker).postMessage(m);
  const m = e.data;
  try {
    if (m.kind === "probe") post({ kind: "probe", probe: await probe(m.file) });
    else await cuts(m.file, post);
  } catch (err) {
    if (m.kind === "probe") post({ kind: "probe", probe: null, error: String((err as Error)?.message ?? err) });
    else post({ kind: "error", error: String((err as Error)?.message ?? err) });
  }
};

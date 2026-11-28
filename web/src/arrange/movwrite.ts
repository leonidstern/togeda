// Export Video, For the Editor (step 4 of the video design): a QuickTime
// movie with the picture copied from the linked file as it is, sample for
// sample, and the Main mix as uncompressed PCM, as Pro Tools' Same as Source.
// Nothing is decoded or read into memory: the movie is a Blob made of slices
// of the original file and of the rendered WAV, between a few header bytes,
// so a 4 GB ProRes cut costs no memory and any codec the file has works.
//
// Every track but sound is copied with its own header (the picture, and the
// timecode track that gives the editor the start timecode); only its chunk
// offsets change. The video's own sound tracks are left out. The new sound
// track starts at the movie's time 0, the picture's first frame, which is
// where the export render starts too.

import { boxes, child, moov, path, type Box } from "./mov";

/** A track copied from the source: its `trak` box and its chunks (file offset, bytes, start time in seconds). */
type Copied = { trak: Box; offsets: Box; id: number; chunks: { at: number; size: number; t: number }[] };

export type MovSource = {
  file: File;
  /** "ProRes 422 HQ", "H.264": the picture's codec, by its sample entry. */
  codec: string;
  /** The picture's length in seconds (its track's media duration). */
  dur: number;
  /** Why the picture can't be copied (the dialog says so), else null. */
  problem: string | null;
  moov: Uint8Array;
  mvhd: Box | null;
  timescale: number;
  tracks: Copied[];
};

const CODECS: Record<string, string> = {
  avc1: "H.264", avc3: "H.264", hvc1: "H.265", hev1: "H.265", vp09: "VP9", av01: "AV1", mp4v: "MPEG-4",
  apch: "ProRes 422 HQ", apcn: "ProRes 422", apcs: "ProRes 422 LT", apco: "ProRes 422 Proxy", ap4h: "ProRes 4444", ap4x: "ProRes 4444 XQ",
  AVdh: "DNxHR", AVdn: "DNxHD", jpeg: "Photo JPEG", mjpa: "Motion JPEG",
};

const str = (b: Uint8Array, at: number) => String.fromCharCode(b[at], b[at + 1], b[at + 2], b[at + 3]);

/** Reads what Export Video needs from the linked file's header. */
export async function readSource(file: File): Promise<MovSource> {
  const fail = (problem: string): MovSource => ({ file, codec: "", dur: 0, problem, moov: new Uint8Array(0), mvhd: null, timescale: 0, tracks: [] });
  const m = await moov(file).catch(() => null);
  if (!m) return fail(`Togeda can't read ${file.name}'s header.`);
  const b = m.b, dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const root: Box = { type: "moov", at: 0, size: b.length, body: 8 };
  if (child(b, root, "mvex")) return fail(`${file.name} is a fragmented MP4, which can't be copied yet. Export an ordinary MP4 or MOV from the editing app.`);
  const mvhd = child(b, root, "mvhd");
  if (!mvhd) return fail(`${file.name} has no movie header.`);
  const timescale = dv.getUint32(mvhd.body + (b[mvhd.body] === 1 ? 20 : 12));
  const tracks: Copied[] = [];
  let codec = "", dur = 0;
  for (const trak of boxes(b, 8, b.length)) {
    if (trak.type !== "trak") continue;
    const hdlr = path(b, trak, "mdia", "hdlr");
    const kind = hdlr ? str(b, hdlr.body + 8) : "";
    if (kind === "soun") continue; // the video's own sound: replaced by the mix
    const tkhd = child(b, trak, "tkhd"), mdhd = path(b, trak, "mdia", "mdhd"), stbl = path(b, trak, "mdia", "minf", "stbl");
    if (!tkhd || !mdhd || !stbl) continue;
    const id = dv.getUint32(tkhd.body + (b[tkhd.body] === 1 ? 20 : 12));
    const v1 = b[mdhd.body] === 1, scale = dv.getUint32(mdhd.body + (v1 ? 20 : 12));
    const mediaDur = v1 ? Number(dv.getBigUint64(mdhd.body + 24)) : dv.getUint32(mdhd.body + 16);
    const dref = path(b, trak, "mdia", "minf", "dinf", "dref");
    if (dref) for (const e of boxes(b, dref.body + 8, dref.at + dref.size)) {
      if (!(dv.getUint32(e.body) & 1)) return fail(`${file.name} plays its picture from other files (a reference movie). Export a self-contained movie from the editing app.`);
    }
    const offsets = child(b, stbl, "stco") ?? child(b, stbl, "co64"), stsc = child(b, stbl, "stsc"), stsz = child(b, stbl, "stsz"), stts = child(b, stbl, "stts");
    if (!offsets || !stsc || !stts || !stsz) {
      if (kind === "vide") return fail(`Togeda can't read where ${file.name}'s frames are.`);
      continue;
    }
    // Sample sizes, decode times, and samples per chunk.
    const n = dv.getUint32(stsz.body + 8), fixed = dv.getUint32(stsz.body + 4);
    const size = (i: number) => fixed || dv.getUint32(stsz.body + 12 + i * 4);
    const runs: [number, number][] = [];
    for (let i = 0, k = dv.getUint32(stsc.body + 4); i < k; i++) runs.push([dv.getUint32(stsc.body + 8 + i * 12), dv.getUint32(stsc.body + 12 + i * 12)]);
    const deltas: [number, number][] = [];
    for (let i = 0, k = dv.getUint32(stts.body + 4); i < k; i++) deltas.push([dv.getUint32(stts.body + 8 + i * 8), dv.getUint32(stts.body + 12 + i * 8)]);
    const wide = offsets.type === "co64", count = dv.getUint32(offsets.body + 4);
    const chunks: Copied["chunks"] = [];
    let r = 0, sample = 0, d = 0, left = deltas[0]?.[0] ?? 0, time = 0;
    for (let c = 0; c < count && sample < n; c++) {
      while (r + 1 < runs.length && runs[r + 1][0] <= c + 1) r++;
      const at = wide ? Number(dv.getBigUint64(offsets.body + 8 + c * 8)) : dv.getUint32(offsets.body + 8 + c * 4);
      let bytes = 0;
      const t = time / scale;
      for (let k = 0; k < (runs[r]?.[1] ?? 0) && sample < n; k++, sample++) {
        bytes += size(sample);
        while (left === 0 && d + 1 < deltas.length) left = deltas[++d][0];
        time += deltas[d]?.[1] ?? 0;
        left--;
      }
      if (at + bytes > file.size) return fail(`${file.name} is shorter than its header says: it may still be copying, or be damaged.`);
      chunks.push({ at, size: bytes, t });
    }
    if (kind === "vide" && !codec) {
      const stsd = child(b, stbl, "stsd");
      const entry = stsd ? boxes(b, stsd.body + 8, stsd.at + stsd.size).next().value : undefined;
      codec = entry ? CODECS[entry.type] ?? entry.type.trim() : "video";
      dur = scale ? mediaDur / scale : 0;
    }
    tracks.push({ trak, offsets, id, chunks });
  }
  if (!codec) return fail(`${file.name} has no picture track.`);
  return { file, codec, dur, problem: null, moov: b, mvhd, timescale, tracks };
}

// ---------- Writing ----------

function bytes(n: number, fill: (dv: DataView) => void): Uint8Array {
  const u = new Uint8Array(n);
  fill(new DataView(u.buffer));
  return u;
}
const u16 = (v: number) => bytes(2, (d) => d.setUint16(0, v));
const u32 = (...v: number[]) => bytes(4 * v.length, (d) => v.forEach((x, i) => d.setUint32(i * 4, x >>> 0)));
const u64 = (v: number) => bytes(8, (d) => d.setBigUint64(0, BigInt(v)));
/** A table of 64-bit values as one piece (never one argument each: a long movie has hundreds of thousands of chunks). */
const u64s = (v: number[]) => bytes(8 * v.length, (d) => v.forEach((x, i) => d.setBigUint64(i * 8, BigInt(x))));
const f64 = (v: number) => bytes(8, (d) => d.setFloat64(0, v));
const fourcc = (s: string) => new Uint8Array([...s].map((c) => c.charCodeAt(0)));
const pascal = (s: string) => new Uint8Array([s.length, ...[...s].map((c) => c.charCodeAt(0))]);
function box(type: string, ...parts: Uint8Array[]): Uint8Array {
  const n = 8 + parts.reduce((a, p) => a + p.length, 0);
  const out = new Uint8Array(n);
  new DataView(out.buffer).setUint32(0, n);
  out.set(fourcc(type), 4);
  let o = 8;
  for (const p of parts) { out.set(p, o); o += p.length; }
  return out;
}
const full = (type: string, version: number, flags: number, ...parts: Uint8Array[]) => box(type, u32(((version & 255) << 24) | (flags & 0xffffff)), ...parts);

/** A copy of `b`'s box with `swap` boxes replaced, rebuilding the containers around them. */
function rebuild(b: Uint8Array, x: Box, swap: Map<number, Uint8Array>): Uint8Array {
  const s = swap.get(x.at);
  if (s) return s;
  if (!["trak", "mdia", "minf", "stbl"].includes(x.type)) return b.subarray(x.at, x.at + x.size);
  return box(x.type, ...[...boxes(b, x.body, x.at + x.size)].map((c) => rebuild(b, c, swap)));
}

const IDENTITY = u32(0x00010000, 0, 0, 0, 0x00010000, 0, 0, 0, 0x40000000);

/** The Main mix's track: `lpcm` (sound description version 2), little-endian signed integers. */
function soundTrak(id: number, movieScale: number, rate: number, ch: number, bits: number, frames: number, chunkFrames: number, offsets: number[]): Uint8Array {
  const frame = ch * (bits / 8);
  const long = frames > 0xffffffff || Math.round((frames / rate) * movieScale) > 0xffffffff;
  const dur = (v: number) => (long ? u64(v) : u32(v));
  const movieDur = Math.round((frames / rate) * movieScale);
  const tkhd = full("tkhd", long ? 1 : 0, 0x7, long ? u64(0) : u32(0), long ? u64(0) : u32(0), u32(id, 0), dur(movieDur), u32(0, 0),
    u16(0), u16(0), u16(0x0100), u16(0), IDENTITY, u32(0, 0));
  const mdhd = full("mdhd", long ? 1 : 0, 0, long ? u64(0) : u32(0), long ? u64(0) : u32(0), u32(rate), dur(frames), u16(0x55c4), u16(0)); // "und"
  const hdlr = full("hdlr", 0, 0, fourcc("mhlr"), fourcc("soun"), u32(0, 0, 0), pascal("Main"));
  const entry = box("lpcm", new Uint8Array(6), u16(1), // reserved, data reference 1
    u16(2), u16(0), u32(0), // version 2, revision, vendor
    u16(3), u16(16), u16(0xfffe), u16(0), u32(0x00010000), u32(72), // the version 2 constants, size of the struct
    f64(rate), u32(ch), u32(0x7f000000), u32(bits), u32(4 | 8), u32(frame), u32(1)); // signed, packed, little-endian
  const chunks = offsets.length, last = frames - (chunks - 1) * chunkFrames;
  const stsc = last === chunkFrames || chunks === 1
    ? full("stsc", 0, 0, u32(1, 1, chunks === 1 ? frames : chunkFrames, 1))
    : full("stsc", 0, 0, u32(2, 1, chunkFrames, 1, chunks, last, 1));
  const stbl = box("stbl",
    full("stsd", 0, 0, u32(1), entry),
    full("stts", 0, 0, u32(1, frames, 1)),
    stsc,
    full("stsz", 0, 0, u32(frame, frames)),
    full("co64", 0, 0, u32(chunks), u64s(offsets)));
  const minf = box("minf",
    full("smhd", 0, 0, u16(0), u16(0)),
    full("hdlr", 0, 0, fourcc("dhlr"), fourcc("alis"), u32(0, 0, 0), pascal("")),
    box("dinf", full("dref", 0, 0, u32(1), full("alis", 0, 1))),
    stbl);
  return box("trak", tkhd, box("mdia", mdhd, hdlr, minf));
}

/** Where a WAV's sample data starts and how many bytes it has. */
async function wavData(wav: Blob): Promise<{ at: number; size: number }> {
  let at = 12;
  while (at + 8 <= wav.size) {
    const h = new DataView(await wav.slice(at, at + 8).arrayBuffer());
    const id = String.fromCharCode(h.getUint8(0), h.getUint8(1), h.getUint8(2), h.getUint8(3)), size = h.getUint32(4, true);
    if (id === "data") return { at: at + 8, size: Math.min(size, wav.size - at - 8) };
    at += 8 + size + (size & 1);
  }
  throw new Error("the rendered mix has no sound data");
}

/**
 * The movie: `src`'s picture (and timecode) with the WAV's sound, chunks of
 * each interleaved by time, one second of sound per chunk.
 */
export async function writeMov(src: MovSource, wav: Blob, sound: { rate: number; ch: number; bits: 16 | 24 }): Promise<Blob> {
  const { at: dataAt, size: dataSize } = await wavData(wav);
  const frame = sound.ch * (sound.bits / 8), frames = Math.floor(dataSize / frame);
  const per = sound.rate; // frames in a chunk: one second
  type Item = { t: number; order: number; size: number; part: Blob; track: number; chunk: number };
  const items: Item[] = [];
  src.tracks.forEach((tr, ti) => tr.chunks.forEach((c, ci) => items.push({ t: c.t, order: ti, size: c.size, part: src.file.slice(c.at, c.at + c.size), track: ti, chunk: ci })));
  const sounds = Math.max(1, Math.ceil(frames / per));
  for (let i = 0; i < sounds; i++) {
    const n = Math.min(per, frames - i * per) * frame;
    items.push({ t: i, order: src.tracks.length, size: n, part: wav.slice(dataAt + i * per * frame, dataAt + i * per * frame + n), track: -1, chunk: i });
  }
  items.sort((a, b) => a.t - b.t || a.order - b.order || a.chunk - b.chunk);

  const ftyp = box("ftyp", fourcc("qt  "), u32(0x20050300), fourcc("qt  "));
  let at = ftyp.length + 16; // after the mdat's 64-bit header
  const moved = src.tracks.map((t) => new Array<number>(t.chunks.length));
  const soundAt = new Array<number>(sounds);
  for (const it of items) {
    if (it.track < 0) soundAt[it.chunk] = at; else moved[it.track][it.chunk] = at;
    at += it.size;
  }
  const mdat = new Uint8Array(16);
  const mv = new DataView(mdat.buffer);
  mv.setUint32(0, 1);
  mdat.set(fourcc("mdat"), 4);
  mv.setBigUint64(8, BigInt(at - ftyp.length));

  const b = src.moov;
  const id = Math.max(0, ...src.tracks.map((t) => t.id)) + 1;
  const mvhd = b.slice(src.mvhd!.at, src.mvhd!.at + src.mvhd!.size);
  new DataView(mvhd.buffer).setUint32(mvhd.length - 4, id + 1); // next track id
  const traks = src.tracks.map((t, i) => rebuild(b, t.trak, new Map([[t.offsets.at, full("co64", 0, 0, u32(moved[i].length), u64s(moved[i]))]])));
  const moovBox = box("moov", mvhd, ...traks, soundTrak(id, src.timescale, sound.rate, sound.ch, sound.bits, frames, per, soundAt));
  return new Blob([ftyp, mdat, ...items.map((i) => i.part), moovBox] as BlobPart[], { type: "video/quicktime" });
}

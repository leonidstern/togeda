// QuickTime and MP4 boxes read by hand, for what mp4box.js (./video-worker.ts)
// can't do within memory: an editor's .mov keeps its sound as uncompressed
// PCM with one table entry per sample frame, and mp4box makes an object for
// each when it reads the header (955 MB for a minute of 48 kHz sound, out of
// memory for ten). So the worker hides sound tracks from mp4box by renaming
// their `trak` box to `free` as it feeds the file (sizes and offsets stay as
// they are), and reads PCM sound itself, chunk by chunk, from the sample table.

/** One box: where it starts in the buffer, its whole size, and where its contents start. */
export type Box = { type: string; at: number; size: number; body: number };

export function* boxes(b: Uint8Array, from: number, to: number): Generator<Box> {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let at = from;
  while (at + 8 <= to) {
    let size = dv.getUint32(at), body = at + 8;
    const type = String.fromCharCode(b[at + 4], b[at + 5], b[at + 6], b[at + 7]);
    if (size === 1) { if (at + 16 > to) return; size = Number(dv.getBigUint64(at + 8)); body = at + 16; }
    else if (size === 0) size = to - at;
    if (size < body - at || at + size > to) return;
    yield { type, at, size, body };
    at += size;
  }
}
export const child = (b: Uint8Array, box: Box, type: string) => {
  for (const c of boxes(b, box.body, box.at + box.size)) if (c.type === type) return c;
  return null;
};
export const path = (b: Uint8Array, box: Box | null, ...types: string[]) => {
  for (const t of types) box = box && child(b, box, t);
  return box;
};

/** The file's moov box, found by reading only the top-level box headers. */
export async function moov(file: File): Promise<{ at: number; b: Uint8Array } | null> {
  let at = 0;
  while (at + 8 <= file.size) {
    const h = new DataView(await file.slice(at, at + 16).arrayBuffer());
    let size = h.getUint32(0);
    const type = String.fromCharCode(h.getUint8(4), h.getUint8(5), h.getUint8(6), h.getUint8(7));
    if (size === 1 && h.byteLength >= 16) size = Number(h.getBigUint64(8));
    else if (size === 0) size = file.size - at;
    if (size < 8) return null;
    if (type === "moov") return size > 256 << 20 ? null : { at, b: new Uint8Array(await file.slice(at, at + size).arrayBuffer()) };
    at += size;
  }
  return null;
}

/** A sound track's header and sample table, read from the moov. */
export type SoundTrack = {
  /** Where its `trak` box's type is in the file (what hiding it renames). */
  typeAt: number;
  id: number; timescale: number; format: string;
  /** Where the edit list starts the sound, in its timescale (the encoder's lead-in), else 0. */
  lead: number;
  ch: number; rate: number;
  /** Uncompressed: bytes per channel sample, bytes per frame, float, big-endian. Null for anything else. */
  pcm: { bytes: number; frame: number; float: boolean; be: boolean } | null;
  /** Chunks: file offset and frames in each. */
  chunks: { at: number; frames: number }[];
};

/** Uncompressed sound in QuickTime files: bytes per channel sample, big-endian unless `enda` says so, float. */
const PCM: Record<string, { bytes: number; be: boolean; float?: boolean }> = {
  sowt: { bytes: 2, be: false }, twos: { bytes: 2, be: true }, in24: { bytes: 3, be: true }, in32: { bytes: 4, be: true },
  fl32: { bytes: 4, be: true, float: true }, fl64: { bytes: 8, be: true, float: true },
};

function readTrak(b: Uint8Array, trak: Box, base: number): SoundTrack | null {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const hdlr = path(b, trak, "mdia", "hdlr");
  if (!hdlr || String.fromCharCode(...b.subarray(hdlr.body + 8, hdlr.body + 12)) !== "soun") return null;
  const tkhd = child(b, trak, "tkhd"), mdhd = path(b, trak, "mdia", "mdhd");
  const id = tkhd ? dv.getUint32(tkhd.body + (b[tkhd.body] === 1 ? 20 : 12)) : 0;
  const timescale = mdhd ? dv.getUint32(mdhd.body + (b[mdhd.body] === 1 ? 20 : 12)) : 0;
  const stbl = path(b, trak, "mdia", "minf", "stbl");
  const stsd = stbl && child(b, stbl, "stsd");
  const entry = stsd ? boxes(b, stsd.body + 8, stsd.at + stsd.size).next().value : undefined;
  if (!stbl || !entry || !timescale) return null;
  const e = entry.at, version = dv.getUint16(e + 16);
  let ch = dv.getUint16(e + 24), bits = dv.getUint16(e + 26), rate = dv.getUint32(e + 32) / 65536, ext = e + 36;
  let flags = 0, packet = 0, perPacket = 1;
  if (version === 1) ext = e + 52;
  else if (version === 2) {
    rate = dv.getFloat64(e + 40); ch = dv.getUint32(e + 48); bits = dv.getUint32(e + 56);
    flags = dv.getUint32(e + 60); packet = dv.getUint32(e + 64); perPacket = Math.max(1, dv.getUint32(e + 68)); ext = e + 72;
  }
  // `enda` (in a `wave` box, or on its own) set: little-endian, as ffmpeg writes 24-bit sound.
  let little = false;
  for (const x of boxes(b, ext, e + entry.size)) {
    const enda = x.type === "enda" ? x : x.type === "wave" ? child(b, x, "enda") : null;
    if (enda && enda.size >= 10) little = dv.getUint16(enda.body) !== 0;
  }
  let pcm: SoundTrack["pcm"] = null;
  const known = PCM[entry.type];
  // `twos` also holds 8-bit signed sound: one byte a sample, as its sample description says.
  const width = entry.type === "twos" && bits === 8 ? 1 : known?.bytes ?? 0;
  if (known) pcm = { bytes: width, frame: width * ch, float: !!known.float, be: known.be && !little };
  else if (entry.type === "lpcm" && bits % 8 === 0 && bits >= 16 && bits <= 64) {
    // Version 2 (Final Cut, Resolve, QuickTime): the format is in the flags.
    const bytes = bits / 8;
    pcm = { bytes, frame: packet || bytes * ch, float: (flags & 1) !== 0, be: (flags & 2) !== 0 };
  }
  // The edit list: where the sound starts (the first edit that isn't empty).
  let lead = 0;
  const elst = path(b, trak, "edts", "elst");
  if (elst) {
    const v1 = b[elst.body] === 1, n = dv.getUint32(elst.body + 4), step = v1 ? 20 : 12;
    for (let i = 0, o = elst.body + 8; i < n && o + step <= elst.at + elst.size; i++, o += step) {
      const t = v1 ? Number(dv.getBigInt64(o + 8)) : dv.getInt32(o + 4);
      if (t >= 0) { lead = t; break; }
    }
  }
  // Chunk offsets, and samples per chunk (stsc runs). A PCM "sample" is one frame (one packet in version 2).
  const chunks: SoundTrack["chunks"] = [];
  const stco = child(b, stbl, "stco") ?? child(b, stbl, "co64"), stsc = child(b, stbl, "stsc");
  if (pcm && stco && stsc) {
    const wide = stco.type === "co64", n = dv.getUint32(stco.body + 4);
    const runs: [number, number][] = [];
    for (let i = 0, k = dv.getUint32(stsc.body + 4); i < k; i++) runs.push([dv.getUint32(stsc.body + 8 + i * 12), dv.getUint32(stsc.body + 12 + i * 12)]);
    let r = 0;
    for (let i = 0; i < n; i++) {
      while (r + 1 < runs.length && runs[r + 1][0] <= i + 1) r++;
      const at = wide ? Number(dv.getBigUint64(stco.body + 8 + i * 8)) : dv.getUint32(stco.body + 8 + i * 4);
      chunks.push({ at, frames: (runs[r]?.[1] ?? 0) * perPacket });
    }
  }
  return { typeAt: base + trak.at + 4, id, timescale, format: entry.type, lead, ch: Math.max(1, ch), rate: Math.round(rate), pcm, chunks };
}

/** The file's sound tracks, in order. Empty when the header can't be read here (mp4box then reads it as before). */
export async function soundTracks(file: File): Promise<SoundTrack[]> {
  const m = await moov(file).catch(() => null);
  if (!m) return [];
  const out: SoundTrack[] = [];
  for (const t of boxes(m.b, 8, m.b.length)) {
    if (t.type !== "trak") continue;
    try { const s = readTrak(m.b, t, m.at); if (s) out.push(s); } catch { /* an odd track: left to mp4box */ }
  }
  return out;
}

/** Reads `file` from `pos`, with the given sound tracks' `trak` boxes renamed `free` so mp4box skips them. */
export function hiding(file: File, hide: SoundTrack[]) {
  const free = [102, 114, 101, 101]; // "free"
  return async (pos: number, end: number): Promise<ArrayBuffer> => {
    const ab = await file.slice(pos, end).arrayBuffer(), b = new Uint8Array(ab);
    for (const t of hide) for (let i = 0; i < 4; i++) { const o = t.typeAt + i - pos; if (o >= 0 && o < b.length) b[o] = free[i]; }
    return ab;
  };
}

const WINDOW = 4 << 20;

/**
 * A PCM sound track, decoded to one Float32Array per channel (at most 8),
 * the edit list's lead-in left out. Reads the chunks in order, a few MB at a
 * time, so memory is the sound itself.
 */
export async function readPcm(file: File, t: SoundTrack, progress: (done: number) => void): Promise<Float32Array[]> {
  const fmt = t.pcm!, ch = Math.min(8, t.ch), total = t.chunks.reduce((n, c) => n + c.frames, 0);
  const out = Array.from({ length: ch }, () => new Float32Array(total));
  let win = new Uint8Array(0), winAt = 0, o = 0;
  for (const [i, c] of t.chunks.entries()) {
    const len = c.frames * fmt.frame;
    if (c.at < winAt || c.at + len > winAt + win.length) {
      winAt = c.at;
      win = new Uint8Array(await file.slice(c.at, c.at + Math.max(WINDOW, len)).arrayBuffer());
      progress(i / t.chunks.length);
    }
    const dv = new DataView(win.buffer, c.at - winAt, Math.min(len, win.length - (c.at - winAt)));
    const n = Math.min(c.frames, Math.floor(dv.byteLength / fmt.frame));
    for (let f = 0; f < n; f++, o++) for (let k = 0; k < ch; k++) {
      const p = f * fmt.frame + k * fmt.bytes, le = !fmt.be;
      out[k][o] = fmt.float ? (fmt.bytes === 8 ? dv.getFloat64(p, le) : dv.getFloat32(p, le))
        : fmt.bytes === 1 ? dv.getInt8(p) / 128
        : fmt.bytes === 2 ? dv.getInt16(p, le) / 32768
        : fmt.bytes === 4 ? dv.getInt32(p, le) / 2147483648
        : fmt.bytes === 3 ? ((le ? dv.getUint8(p) | (dv.getUint8(p + 1) << 8) | (dv.getUint8(p + 2) << 16)
          : (dv.getUint8(p) << 16) | (dv.getUint8(p + 1) << 8) | dv.getUint8(p + 2)) << 8 >> 8) / 8388608
        : 0;
    }
  }
  const skip = Math.min(o, Math.round((t.lead * t.rate) / t.timescale));
  return out.map((x) => x.subarray(skip, o));
}

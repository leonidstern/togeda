// WebM and Matroska (.webm, .mkv) for the picture track (Leo 2026-11-29,
// "accept more formats there, including web ones", rec 9 of the picture pins
// page): a small reader of our own beside mp4box, no new dependency. It reads
// what the picture's work needs: the first video track's codec, size, frame
// rate and length (probe), and its frames in order with their times and
// keyframe flags (cut finding, fingerprints, Share Copy, To Share), for
// WebCodecs to decode. Matroska is EBML: elements of an id and a size, both
// variable-length numbers; a live recording's Segment and Clusters can have an
// unknown size, read here as "until the next element that can't be inside".

/** The four bytes every EBML file starts with. */
const EBML = 0x1a45dfa3;
const ID = {
  Segment: 0x18538067, Info: 0x1549a966, TimecodeScale: 0x2ad7b1, Duration: 0x4489,
  Tracks: 0x1654ae6b, TrackEntry: 0xae, TrackNumber: 0xd7, TrackType: 0x83, CodecID: 0x86, CodecPrivate: 0x63a2, DefaultDuration: 0x23e383,
  Video: 0xe0, PixelWidth: 0xb0, PixelHeight: 0xba, DisplayWidth: 0x54b0, DisplayHeight: 0x54ba,
  Cluster: 0x1f43b675, Timecode: 0xe7, SimpleBlock: 0xa3, BlockGroup: 0xa0, Block: 0xa1, ReferenceBlock: 0xfb,
  Cues: 0x1c53bb6b, Tags: 0x1254c367, Chapters: 0x1043a770, Attachments: 0x1941a469, SeekHead: 0x114d9b74,
} as const;
/** Top-level children of a Segment: an unknown-size Cluster ends where one of these (or another Cluster) starts. */
const TOP = new Set<number>([ID.Info, ID.Tracks, ID.Cluster, ID.Cues, ID.Tags, ID.Chapters, ID.Attachments, ID.SeekHead]);

export type MkvTrack = { number: number; codecId: string; codec: string; w: number; h: number; description?: Uint8Array; frameNs: number };
export type MkvInfo = { dur: number; scale: number; track: MkvTrack; firstCluster: number };
export type MkvFrame = { t: number; key: boolean; data: Uint8Array };

/** Whether a file is EBML (WebM, Matroska), from its first bytes or its name. */
export async function isMatroska(file: Blob & { name?: string }): Promise<boolean> {
  const b = new DataView(await file.slice(0, 4).arrayBuffer());
  return b.byteLength === 4 && b.getUint32(0) === EBML;
}

/** A variable-length number at `o`: its value and length. `id` keeps the marker bit (element ids are written that way). */
function vint(b: Uint8Array, o: number, id = false): { v: number; n: number; unknown: boolean } | null {
  if (o >= b.length) return null;
  const first = b[o];
  let n = 1, mask = 0x80;
  while (n <= 8 && !(first & mask)) { n++; mask >>= 1; }
  if (n > 8 || o + n > b.length) return null;
  let v = id ? first : first & (mask - 1), all = (first & (mask - 1)) === mask - 1;
  for (let i = 1; i < n; i++) { v = v * 256 + b[o + i]; if (b[o + i] !== 0xff) all = false; }
  return { v, n, unknown: !id && all };
}
const uint = (b: Uint8Array) => { let v = 0; for (const x of b) v = v * 256 + x; return v; };
const float = (b: Uint8Array) => { const d = new DataView(b.buffer, b.byteOffset, b.byteLength); return b.length === 4 ? d.getFloat32(0) : b.length === 8 ? d.getFloat64(0) : 0; };
const str = (b: Uint8Array) => new TextDecoder().decode(b).replace(/\0+$/, "");

/** The children of one element's bytes. */
function* children(b: Uint8Array, from = 0, to = b.length): Generator<{ id: number; start: number; at: number; data: Uint8Array }> {
  let o = from;
  while (o < to) {
    const id = vint(b, o, true);
    if (!id) return;
    const size = vint(b, o + id.n);
    if (!size) return;
    const at = o + id.n + size.n, end = size.unknown ? to : Math.min(to, at + size.v);
    yield { id: id.v, start: o, at, data: b.subarray(at, end) };
    o = end;
  }
}

/** The WebCodecs codec string for a Matroska codec id, with its private data (avcC, av1C, hvcC) where it has one. */
export function codecString(codecId: string, priv?: Uint8Array): string | null {
  if (codecId === "V_VP8") return "vp8";
  if (codecId === "V_VP9") return "vp09.00.10.08";
  if (codecId === "V_AV1") {
    // av1C: marker/version, then seq_profile (3 bits) and level (5), tier (1), high bit depth, twelve bit.
    if (!priv || priv.length < 3) return "av01.0.08M.08";
    const profile = priv[1] >> 5, level = priv[1] & 31, tier = priv[2] >> 7 ? "H" : "M", depth = priv[2] & 0x40 ? (priv[2] & 0x20 ? 12 : 10) : 8;
    return `av01.${profile}.${String(level).padStart(2, "0")}${tier}.${String(depth).padStart(2, "0")}`;
  }
  if (codecId === "V_MPEG4/ISO/AVC") {
    if (!priv || priv.length < 4) return null;
    const hex = (x: number) => x.toString(16).padStart(2, "0");
    return `avc1.${hex(priv[1])}${hex(priv[2])}${hex(priv[3])}`;
  }
  if (codecId === "V_MPEGH/ISO/HEVC") {
    // hvcC: profile space, tier and profile idc; compatibility flags (reversed bits); level.
    if (!priv || priv.length < 13) return null;
    const space = ["", "A", "B", "C"][priv[1] >> 6], tier = priv[1] & 0x20 ? "H" : "L", idc = priv[1] & 31;
    let flags = (priv[2] << 24 | priv[3] << 16 | priv[4] << 8 | priv[5]) >>> 0, rev = 0;
    for (let i = 0; i < 32; i++) { rev = (rev << 1) | (flags & 1); flags >>>= 1; }
    return `hvc1.${space}${idc}.${(rev >>> 0).toString(16)}.${tier}${priv[12]}.B0`;
  }
  return null;
}

/**
 * The header: Info and Tracks, read from the front of the file (they come before the first Cluster in every muxer
 * that writes WebM for the web; a file that puts them after is refused). Reads at most the first 4 MB.
 */
export async function mkvInfo(file: Blob): Promise<MkvInfo> {
  const head = new Uint8Array(await file.slice(0, Math.min(file.size, 4 << 20)).arrayBuffer());
  const top = [...children(head)];
  if (top[0]?.id !== EBML) throw new Error("not a WebM or Matroska file");
  const seg = top.find((x) => x.id === ID.Segment);
  if (!seg) throw new Error("no Segment in the file");
  let scale = 1e6, durTicks = 0, track: MkvTrack | null = null, firstCluster = -1;
  for (const el of children(head, seg.at)) {
    if (el.id === ID.Cluster) { firstCluster = el.start; break; }
    if (el.id === ID.Info) for (const x of children(el.data)) {
      if (x.id === ID.TimecodeScale) scale = uint(x.data) || 1e6;
      if (x.id === ID.Duration) durTicks = float(x.data);
    }
    if (el.id === ID.Tracks) for (const te of children(el.data)) {
      if (te.id !== ID.TrackEntry || track) continue;
      let number = 0, type = 0, codecId = "", priv: Uint8Array | undefined, frameNs = 0, w = 0, h = 0;
      for (const x of children(te.data)) {
        if (x.id === ID.TrackNumber) number = uint(x.data);
        else if (x.id === ID.TrackType) type = uint(x.data);
        else if (x.id === ID.CodecID) codecId = str(x.data);
        else if (x.id === ID.CodecPrivate) priv = x.data.slice();
        else if (x.id === ID.DefaultDuration) frameNs = uint(x.data);
        else if (x.id === ID.Video) for (const y of children(x.data)) {
          if (y.id === ID.PixelWidth) w = uint(y.data);
          if (y.id === ID.PixelHeight) h = uint(y.data);
        }
      }
      if (type !== 1) continue;
      const codec = codecString(codecId, priv);
      if (!codec) throw new Error(`its picture's codec (${codecId}) isn't one a browser plays`);
      // VP8 and VP9 need no description; AV1, H.264 and HEVC take their private data as one.
      track = { number, codecId, codec, w, h, frameNs, ...(priv && codecId !== "V_VP8" && codecId !== "V_VP9" ? { description: priv } : {}) };
    }
  }
  if (!track) throw new Error("no picture in the file");
  return { dur: (durTicks * scale) / 1e9, scale, track, firstCluster: firstCluster < 0 ? seg.at : firstCluster };
}
/**
 * Every frame of the video track, in file order, from the first Cluster on, read in pieces of 4 MB: `onFrame` gets
 * each one (its time in seconds, whether it's a keyframe, its bytes); returning true stops. `wait` runs after each
 * piece, so the caller can let the decoder catch up.
 */
export async function mkvFrames(file: Blob, info: MkvInfo, onFrame: (f: MkvFrame) => boolean | void, wait?: () => Promise<void>, onRead?: (pos: number) => void): Promise<void> {
  const CHUNK = 4 << 20;
  let pos = info.firstCluster, buf = new Uint8Array(0), cluster = 0, inCluster = false, stop = false;
  const sec = (ticks: number) => (ticks * info.scale) / 1e9;
  const block = (d: Uint8Array, key: boolean | null) => {
    const tn = vint(d, 0);
    if (!tn || tn.v !== info.track.number || d.length < tn.n + 3) return;
    const rel = new DataView(d.buffer, d.byteOffset + tn.n, 2).getInt16(0), flags = d[tn.n + 2];
    if (flags & 0x06) throw new Error("this WebM or MKV file packs several video frames in one block (lacing), which Togeda doesn't read: use Make Playable Copy…, or an MP4 or MOV");
    if (onFrame({ t: sec(cluster + rel), key: key ?? !!(flags & 0x80), data: d.subarray(tn.n + 3) })) stop = true;
  };
  while (!stop && (pos < file.size || buf.length)) {
    if (pos < file.size) {
      const more = new Uint8Array(await file.slice(pos, Math.min(file.size, pos + CHUNK)).arrayBuffer());
      pos += more.length;
      const b = new Uint8Array(buf.length + more.length);
      b.set(buf); b.set(more, buf.length);
      buf = b;
      onRead?.(pos);
    }
    const last = pos >= file.size;
    let o = 0;
    // Elements whole in what's read so far; a Cluster is entered (its header skipped) so its blocks come one by one.
    while (!stop && o < buf.length) {
      const id = vint(buf, o, true), size = id && vint(buf, o + id.n);
      if (!id || !size) break;
      const at = o + id.n + size.n;
      if (id.v === ID.Cluster) { inCluster = true; o = at; continue; }
      if (TOP.has(id.v) || id.v === ID.Segment) {
        inCluster = false;
        if (id.v === ID.Segment) { o = at; continue; }
        if (size.unknown) break; // nothing after it can be read: a broken file
        if (at + size.v > buf.length) { if (last) { o = buf.length; } break; }
        o = at + size.v;
        continue;
      }
      if (size.unknown || at + size.v > buf.length) { if (last) o = buf.length; break; }
      const d = buf.subarray(at, at + size.v);
      if (inCluster) {
        if (id.v === ID.Timecode) cluster = uint(d);
        else if (id.v === ID.SimpleBlock) block(d, null);
        else if (id.v === ID.BlockGroup) {
          let b: Uint8Array | null = null, ref = false;
          for (const x of children(d)) { if (x.id === ID.Block) b = x.data; if (x.id === ID.ReferenceBlock) ref = true; }
          if (b) block(b, !ref);
        }
      }
      o = at + size.v;
    }
    buf = buf.slice(o);
    if (wait) await wait();
    if (last && o === 0) break;
  }
}

/**
 * The frame rate: from the track's frame length, else the most common gap between the first frames' times. Reads
 * at most a hundred frames.
 */
export async function mkvRate(file: Blob, info: MkvInfo): Promise<number> {
  if (info.track.frameNs > 0) return 1e9 / info.track.frameNs;
  const ts: number[] = [];
  await mkvFrames(file, info, (f) => { ts.push(f.t); return ts.length >= 100; });
  ts.sort((a, b) => a - b);
  const gaps = new Map<number, number>();
  for (let i = 1; i < ts.length; i++) { const g = Math.round((ts[i] - ts[i - 1]) * 1e4); if (g > 0) gaps.set(g, (gaps.get(g) ?? 0) + 1); }
  let best = 0, most = -1;
  for (const [g, n] of gaps) if (n > most) { most = n; best = g; }
  return best ? 1e4 / best : 24;
}

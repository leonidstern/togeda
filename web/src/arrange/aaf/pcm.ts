// Joins mono PCM files (WAV or AIFF, as editors embed them in an AAF) into
// one interleaved WAV, so a stereo clip that Premiere or Media Composer keeps
// as one file per channel plays as one stereo clip here. Read and written in
// pieces, so an hour of audio never sits in memory twice.

import { wavHeader } from "./read";

export type Pcm = { channels: number; rate: number; bits: number; float: boolean; big: boolean; start: number; bytes: number };

/** Where a WAV or AIFF file's samples are and how they're stored; null for anything else. */
export async function pcmOf(file: Blob): Promise<Pcm | null> {
  const bytes = async (o: number, n: number) => new Uint8Array(await file.slice(o, Math.min(file.size, o + n)).arrayBuffer());
  const head = await bytes(0, 12);
  if (head.length < 12) return null;
  const tag = (b: Uint8Array, o: number) => String.fromCharCode(...b.subarray(o, o + 4));
  // Chunks are read at their own offsets in the file, so a big chunk before the samples (JUNK, a picture) is skipped, not loaded.
  const LIMIT = 100000;
  if ((tag(head, 0) === "RIFF" || tag(head, 0) === "RF64") && tag(head, 8) === "WAVE") {
    let fmt: Omit<Pcm, "start" | "bytes"> | null = null;
    for (let o = 12, n = 0; o + 8 <= file.size && n++ < LIMIT; ) {
      const h = await bytes(o, 8), id = tag(h, 0), size = new DataView(h.buffer).getUint32(4, true);
      if (id === "fmt " && size >= 16) {
        const b = await bytes(o, 8 + Math.min(size, 40)), v = new DataView(b.buffer);
        const code = v.getUint16(8, true), ext = code === 0xfffe && b.length >= 34 ? v.getUint16(32, true) : code;
        if (ext !== 1 && ext !== 3) return null;
        fmt = { channels: v.getUint16(10, true), rate: v.getUint32(12, true), bits: v.getUint16(22, true), float: ext === 3, big: false };
      } else if (id === "data" && fmt) {
        const len = size === 0xffffffff || o + 8 + size > file.size ? file.size - o - 8 : size;
        return { ...fmt, start: o + 8, bytes: len };
      }
      o += 8 + size + (size & 1);
    }
    return null;
  }
  if (tag(head, 0) === "FORM" && (tag(head, 8) === "AIFF" || tag(head, 8) === "AIFC")) {
    const aifc = tag(head, 8) === "AIFC";
    let fmt: Omit<Pcm, "start" | "bytes"> | null = null;
    for (let o = 12, n = 0; o + 8 <= file.size && n++ < LIMIT; ) {
      const h = await bytes(o, 8), id = tag(h, 0), size = new DataView(h.buffer).getUint32(4, false);
      if (id === "COMM" && size >= 18) {
        const b = await bytes(o, 8 + Math.min(size, 24)), v = new DataView(b.buffer);
        const kind = aifc && b.length >= 30 ? tag(b, 26) : "NONE";
        if (kind !== "NONE" && kind !== "sowt" && kind !== "fl32" && kind !== "FL32") return null;
        fmt = { channels: v.getUint16(8, false), bits: v.getUint16(14, false), rate: extended(b, 16),
          float: kind === "fl32" || kind === "FL32", big: kind !== "sowt" };
      } else if (id === "SSND" && fmt) {
        const skip = new DataView((await bytes(o + 8, 4)).buffer).getUint32(0, false), start = o + 16 + skip;
        return { ...fmt, start, bytes: Math.min(size - 8 - skip, file.size - start) };
      }
      o += 8 + size + (size & 1);
    }
  }
  return null;
}

/** An 80-bit IEEE extended float (AIFF's sample rate). */
function extended(b: Uint8Array, o: number): number {
  const exp = ((b[o] & 0x7f) << 8) | b[o + 1];
  let mant = 0;
  for (let i = 0; i < 8; i++) mant = mant * 256 + b[o + 2 + i];
  return Math.round(mant * 2 ** (exp - 16383 - 63));
}

/** Mono files of one format as one interleaved little-endian WAV; null when they don't match. */
export async function interleave(files: Blob[]): Promise<Blob | null> {
  const pcms = await Promise.all(files.map(pcmOf));
  const a = pcms[0];
  if (!a || pcms.some((p) => !p || p.channels !== 1 || p.rate !== a.rate || p.bits !== a.bits || p.float !== a.float)) return null;
  const size = Math.ceil(a.bits / 8), frames = Math.min(...pcms.map((p) => Math.floor(p!.bytes / size)));
  const n = files.length, step = 1 << 16, parts: BlobPart[] = [wavHeader(frames * size * n, n, a.rate, a.bits)];
  if (a.float) (parts[0] as Uint8Array)[20] = 3; // WAVE_FORMAT_IEEE_FLOAT
  for (let f = 0; f < frames; f += step) {
    const count = Math.min(step, frames - f);
    const ins = await Promise.all(pcms.map(async (p, i) => new Uint8Array(await files[i].slice(p!.start + f * size, p!.start + (f + count) * size).arrayBuffer())));
    const out = new Uint8Array(count * size * n);
    for (let c = 0; c < n; c++) {
      const src = ins[c], big = pcms[c]!.big;
      for (let k = 0; k < count; k++) {
        const o = (k * n + c) * size, s = k * size;
        if (big) for (let b = 0; b < size; b++) out[o + b] = src[s + size - 1 - b];
        else for (let b = 0; b < size; b++) out[o + b] = src[s + b];
      }
    }
    parts.push(out);
  }
  return new Blob(parts, { type: "audio/wav" });
}

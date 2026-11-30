// The CLI's one WAV reader (togeda.ts probe and pcmOf, spectrum.ts readWav): RIFF WAVE (or BWF) with PCM or IEEE
// float samples, plain or WAVE_FORMAT_EXTENSIBLE of those. Only formats with one frame per block: ADPCM and other
// compressed ones count blocks, not frames, and RF64 has no RIFF size; togeda-render's probe and decode read those.
import { readFileSync } from "node:fs";

export type WavHead = { format: 1 | 3; channels: number; rate: number; bits: number; frames: number; dataAt: number };

/** A WAV's format, length and where its samples start, from its header. `total` is the file's size when `b` holds only its start. */
export function wavHead(b: Uint8Array, total = b.length): WavHead | null {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength), tag = (o: number) => String.fromCharCode(b[o], b[o + 1], b[o + 2], b[o + 3]);
  if (b.length < 12 || tag(0) !== "RIFF" || tag(8) !== "WAVE") return null;
  let fmt: Omit<WavHead, "frames" | "dataAt"> | null = null;
  for (let o = 12; o + 8 <= b.length;) {
    const id = tag(o), size = v.getUint32(o + 4, true);
    if (id === "fmt ") {
      if (size < 16 || o + 8 + size > b.length) return null;
      let format = v.getUint16(o + 8, true);
      if (format === 0xfffe) { if (size < 40) return null; format = v.getUint16(o + 32, true); }
      const channels = v.getUint16(o + 10, true), rate = v.getUint32(o + 12, true), align = v.getUint16(o + 20, true), bits = v.getUint16(o + 22, true);
      if ((format !== 1 && format !== 3) || !channels || !rate || !bits || align !== channels * Math.ceil(bits / 8)) return null;
      fmt = { format, channels, rate, bits };
    }
    if (id === "data") return fmt ? { ...fmt, frames: Math.floor(Math.min(size, total - o - 8) / (fmt.channels * Math.ceil(fmt.bits / 8))), dataAt: o + 8 } : null;
    o += 8 + size + (size & 1);
  }
  return null;
}

/** Whether wavSamples reads these samples: PCM of 8, 16, 24 or 32 bits, or float of 32 or 64 bits. */
export const decodable = (h: WavHead) => (h.format === 1 ? [8, 16, 24, 32] : [32, 64]).includes(h.bits);

/** A WAV's samples as float channels (full scale ±1); null when it isn't a WAV wavSamples reads. `b` is the whole file. */
export function wavSamples(b: Uint8Array, h = wavHead(b)): Float32Array[] | null {
  if (!h || !decodable(h)) return null;
  const { channels: ch, bits, frames, dataAt: at } = h, float = h.format === 3, bytes = bits / 8, start = b.byteOffset + at;
  const out = Array.from({ length: ch }, () => new Float32Array(frames));
  // 16-bit and 32-bit float as typed arrays (a DataView read a sample was most of a long take's read).
  if ((!float && bits === 16 && start % 2 === 0) || (float && bits === 32 && start % 4 === 0)) {
    const src = float ? new Float32Array(b.buffer, start, frames * ch) : new Int16Array(b.buffer, start, frames * ch), k = float ? 1 : 1 / 32768;
    for (let c = 0; c < ch; c++) { const d = out[c]; for (let f = 0, q = c; f < frames; f++, q += ch) d[f] = src[q] * k; }
    return out;
  }
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  for (let f = 0, q = at; f < frames; f++) for (let c = 0; c < ch; c++, q += bytes)
    out[c][f] = float ? (bits === 64 ? v.getFloat64(q, true) : v.getFloat32(q, true))
      : bits === 8 ? (b[q] - 128) / 128 : bits === 16 ? v.getInt16(q, true) / 32768
      : bits === 24 ? ((b[q] | (b[q + 1] << 8) | (b[q + 2] << 16)) << 8 >> 8) / 8388608 : v.getInt32(q, true) / 2147483648;
  return out;
}

/** A WAV file's rate and float channels, or an error naming the file. */
export function readWav(file: string): { rate: number; ch: Float32Array[] } {
  const b = readFileSync(file), h = wavHead(b);
  if (!h) throw new Error(`${file}: not a WAV`);
  const ch = wavSamples(b, h);
  if (!ch) throw new Error(`${file}: ${h.bits}-bit ${h.format === 3 ? "float" : "PCM"} isn't read here`);
  return { rate: h.rate, ch };
}

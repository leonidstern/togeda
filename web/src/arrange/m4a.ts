// An M4A copy of an exported mix, for listening (Export review step 2, Leo
// 2026-10-28): AAC-LC at 256 kbps. The browser's WebCodecs encoder does the
// AAC and mp4-muxer (MIT) wraps it. Firefox has no AAC encoder, so the
// dialog greys the choice out there. MP3 is left out: LAME and Shine are LGPL.

import { ArrayBufferTarget, Muxer } from "mp4-muxer";

// TypeScript 5.6's DOM lib has WebCodecs' video half only; the audio half
// the copy is encoded with, as far as it's used here (as in ./video-worker.ts).
type AudioEncoderConfig = { codec: string; sampleRate: number; numberOfChannels: number; bitrate: number };
declare class EncodedAudioChunk { readonly byteLength: number; }
declare class AudioData {
  constructor(init: { format: "f32-planar"; sampleRate: number; numberOfFrames: number; numberOfChannels: number; timestamp: number; data: BufferSource });
  close(): void;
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

/** Whether this browser can encode AAC at `rate`. */
export async function m4aSupported(rate: number): Promise<boolean> {
  if (typeof AudioEncoder === "undefined") return false;
  try { return !!(await AudioEncoder.isConfigSupported(config(rate))).supported; } catch { return false; }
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
  const target = new ArrayBufferTarget();
  const muxer = new Muxer({ target, audio: { codec: "aac", numberOfChannels: 2, sampleRate: w.rate }, fastStart: "in-memory" });
  let failed: Error | null = null;
  const enc = new AudioEncoder({ output: (c, meta) => muxer.addAudioChunk(c as never, meta as never), error: (e) => { failed = e; } });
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
  return new Blob([target.buffer], { type: "audio/mp4" });
}

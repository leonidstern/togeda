// Renders warped clips for ./warp.ts with media.wasm's media_warp_clip, and finds
// files' transients with media_onsets and songs' beats with media_beats,
// off the main thread and apart from
// the media worker, so imports don't wait on it.

type MediaModule = {
  HEAPF32: Float32Array;
  HEAPF64: Float64Array;
  HEAPU32: Uint32Array;
  _malloc(n: number): number;
  _free(p: number): void;
  _media_warp_clip(src: number, frames: number, channels: number, rate: number, map: number, points: number, mode: number,
    transpose: number, formants: number, outFrames: number): number;
  _media_onsets(src: number, frames: number, channels: number, rate: number, count: number): number;
  _media_beats(src: number, frames: number, channels: number, rate: number, perBar: number, info: number): number;
};
type Job =
  | { kind: "warp"; key: string; channels: Float32Array[]; rate: number; map: number[]; mode: number; transpose: number; formants: boolean }
  | { kind: "onsets"; key: string; channels: Float32Array[]; rate: number }
  | { kind: "beats"; key: string; channels: Float32Array[]; rate: number; perBar: number };

let error = "";
const ready: Promise<MediaModule> = (async () => {
  const { default: create } = (await import(/* @vite-ignore */ `${__ENGINE__}daw_media.js`)) as {
    default: (m: object) => Promise<MediaModule>;
  };
  return create({
    readSource: () => -1,
    onInfo() {}, onPcm() {}, onPeaks() {}, onProgress() {},
    onError: (m: string) => { error = m; },
  });
})();

/** Copies channels into the heap, interleaved. Returns the pointer (free it). */
function interleave(mod: MediaModule, channels: Float32Array[]): number {
  const ch = channels.length, frames = channels[0]?.length ?? 0;
  const src = mod._malloc(Math.max(1, frames * ch * 4));
  if (!src) throw new Error("out of memory");
  const heap = mod.HEAPF32, base = src >> 2;
  for (let c = 0; c < ch; c++) { const from = channels[c]; for (let i = 0; i < frames; i++) heap[base + i * ch + c] = from[i]; }
  return src;
}

// Set at once: messages that arrive while the module loads wait on `ready`.
self.onmessage = async (e: MessageEvent<Job>) => {
  const job = e.data;
  const post = (msg: object, transfer: Transferable[] = []) => (self as unknown as Worker).postMessage(msg, transfer);
  const ch = job.channels.length, frames = job.channels[0]?.length ?? 0;
  // Everything this job takes from the heap is freed at the end, whether it finished or failed, so a failed big job leaves room for a small retry.
  let mod: MediaModule | null = null;
  const held = new Set<number>();
  const take = (p: number) => { if (p) held.add(p); return p; };
  try {
    mod = await ready;
    const m = mod;
    const src = take(interleave(m, job.channels)), info = take(m._malloc(32));
    if (!info) throw new Error("out of memory");
    error = "";
    if (job.kind === "beats") {
      const out = take(m._media_beats(src, frames, ch, job.rate, job.perBar, info));
      const [n, bpm, downbeat, confidence] = m.HEAPF64.slice(info >> 3, (info >> 3) + 4);
      const beats = out ? m.HEAPU32.slice(out >> 2, (out >> 2) + n) : new Uint32Array(0);
      post({ key: job.key, beats, bpm, downbeat, confidence }, [beats.buffer]);
      return;
    }
    if (job.kind === "onsets") {
      const out = take(m._media_onsets(src, frames, ch, job.rate, info));
      const n = m.HEAPU32[info >> 2];
      const onsets = out ? m.HEAPU32.slice(out >> 2, (out >> 2) + n) : new Uint32Array(0);
      post({ key: job.key, onsets }, [onsets.buffer]);
      return;
    }
    const map = take(m._malloc(job.map.length * 8));
    if (!map) throw new Error("out of memory");
    m.HEAPF64.set(job.map, map >> 3);
    const out = take(m._media_warp_clip(src, frames, ch, job.rate, map, job.map.length / 2, job.mode, job.transpose, job.formants ? 1 : 0, info));
    const n = m.HEAPU32[info >> 2];
    if (!out) throw new Error(error || "could not warp this audio");
    const heap = m.HEAPF32; // memory may have grown
    const result = Array.from({ length: ch }, () => new Float32Array(n));
    for (let c = 0; c < ch; c++) { const to = result[c], base = out >> 2; for (let i = 0; i < n; i++) to[i] = heap[base + i * ch + c]; }
    post({ key: job.key, channels: result }, result.map((r) => r.buffer));
  } catch (err) {
    post({ key: job.key, channels: null, onsets: null, error: err instanceof Error ? err.message : String(err) });
  } finally {
    if (mod) for (const p of held) mod._free(p);
  }
};

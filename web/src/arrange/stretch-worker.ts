// Renders warped clips for ./warp.ts with media.wasm's media_speed, off the
// main thread and apart from the media worker, so imports don't wait on it.

type MediaModule = {
  HEAPF32: Float32Array;
  HEAPU32: Uint32Array;
  _malloc(n: number): number;
  _free(p: number): void;
  _media_speed(src: number, frames: number, channels: number, rate: number, speed: number, mode: number, outFrames: number): number;
};
type Job = { key: string; channels: Float32Array[]; rate: number; speed: number; mode: number };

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

// Set at once: messages that arrive while the module loads wait on `ready`.
self.onmessage = async (e: MessageEvent<Job>) => {
  const { key, channels, rate, speed, mode } = e.data;
  const post = (msg: object, transfer: Transferable[] = []) => (self as unknown as Worker).postMessage(msg, transfer);
  try {
    const mod = await ready;
    const ch = channels.length, frames = channels[0]?.length ?? 0;
    const src = mod._malloc(frames * ch * 4), info = mod._malloc(4);
    if (!src || !info) throw new Error("out of memory");
    let heap = mod.HEAPF32;
    for (let c = 0; c < ch; c++) { const from = channels[c], base = src >> 2; for (let i = 0; i < frames; i++) heap[base + i * ch + c] = from[i]; }
    error = "";
    const out = mod._media_speed(src, frames, ch, rate, speed, mode, info);
    mod._free(src);
    const n = mod.HEAPU32[info >> 2];
    mod._free(info);
    if (!out) throw new Error(error || "could not warp this audio");
    heap = mod.HEAPF32; // memory may have grown
    const result = Array.from({ length: ch }, () => new Float32Array(n));
    for (let c = 0; c < ch; c++) { const to = result[c], base = out >> 2; for (let i = 0; i < n; i++) to[i] = heap[base + i * ch + c]; }
    mod._free(out);
    post({ key, channels: result }, result.map((r) => r.buffer));
  } catch (err) {
    post({ key, channels: null, error: err instanceof Error ? err.message : String(err) });
  }
};

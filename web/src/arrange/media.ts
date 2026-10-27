// Audio for the arrangement view: a thin adapter over the project's
// MediaPipeline (web/src/media/), which imports, uploads, caches and fetches
// sources by content hash. This keeps what the canvas and the engine need:
// whole decoded sources at the device rate (MVP: the engine holds sources in
// its heap; render-ahead workers come later) and a mono overview for the
// waveform, from the pipeline's peaks before the audio itself arrives.
// `gen:` blobs are synthesized demo stems that every client can rebuild.

import type { BlobStatus, MediaPipeline, Meta, OpenItem } from "../media";

export const RATE = 48000;
export const PEAK_FRAMES = 256; // frames per peak in an overview built from PCM

export type MediaInfo = { hash: string; name: string; rate: number; channels: number; frames: number };
export type Audio = {
  channels: Float32Array[];
  frames: number;
  /** Bumped when better audio replaces it (proxy, then original). */
  version: number;
};
/** Mono overview: max |sample| per `perPeak` device frames, 0..1. */
export type Wave = { peaks: Float32Array; perPeak: number };

function overview(channels: Float32Array[], frames: number): Float32Array {
  const n = Math.ceil(frames / PEAK_FRAMES);
  const out = new Float32Array(n);
  for (const ch of channels) {
    for (let i = 0; i < n; i++) {
      let m = out[i];
      const end = Math.min(frames, (i + 1) * PEAK_FRAMES);
      for (let f = i * PEAK_FRAMES; f < end; f++) { const v = Math.abs(ch[f]); if (v > m) m = v; }
      out[i] = m;
    }
  }
  return out;
}

// ---------- Synthesized demo stems ----------

function rng(seed: number) {
  let s = seed >>> 0 || 1;
  return () => { s ^= s << 13; s ^= s >>> 17; s ^= s << 5; return ((s >>> 0) % 100000) / 100000; };
}

/** `gen:<kind>:<bpm>:<bars>:<seed>`, mono, at RATE. */
export function synthesize(blob: string): Float32Array | null {
  const [, kind, bpmS, barsS, seedS] = blob.split(":");
  const bpm = Number(bpmS), bars = Number(barsS), seed = Number(seedS);
  if (!kind || !(bpm > 0) || !(bars > 0)) return null;
  const beat = (60 / bpm) * RATE;
  const frames = Math.round(bars * 4 * beat);
  const out = new Float32Array(frames);
  const r = rng(seed * 7919 + kind.length);
  const add = (at: number, len: number, fn: (t: number, i: number) => number) => {
    const a = Math.round(at);
    for (let i = 0; i < len && a + i < frames; i++) out[a + i] += fn(i / RATE, i);
  };
  const roots = [45, 41, 48, 43]; // A F C G, one per bar
  const hz = (m: number) => 440 * Math.pow(2, (m - 69) / 12);
  for (let bar = 0; bar < bars; bar++) {
    const b0 = bar * 4 * beat;
    const root = roots[bar % 4];
    if (kind === "drums") {
      for (let q = 0; q < 4; q++) {
        if (q % 2 === 0) add(b0 + q * beat, 9000, (t) => Math.sin(2 * Math.PI * (50 + 120 * Math.exp(-t * 30)) * t) * Math.exp(-t * 9) * 0.8);
        else add(b0 + q * beat, 7000, () => (r() * 2 - 1) * 0.45);
        for (let e = 0; e < 2; e++) add(b0 + (q + e / 2) * beat, 2500, (t) => (r() * 2 - 1) * 0.18 * Math.exp(-t * 60));
      }
      // shape the snare noise with a decay
      for (let q = 1; q < 4; q += 2) {
        const a = Math.round(b0 + q * beat);
        for (let i = 0; i < 7000 && a + i < frames; i++) out[a + i] *= Math.exp(-i / RATE * 18) + 0.02;
      }
    } else if (kind === "bass") {
      for (let e = 0; e < 8; e++) {
        const f = hz(root - 12 + (e === 6 ? 7 : 0));
        add(b0 + e * beat / 2, Math.round(beat / 2 * 0.9), (t) => {
          const ph = (f * t) % 1;
          return (ph * 2 - 1) * 0.35 * Math.min(1, t * 200) * Math.exp(-t * 3);
        });
      }
    } else if (kind === "keys") {
      for (const iv of [0, 4, 7, 12]) {
        const f = hz(root + 12 + (iv === 4 && root === 45 ? 3 : iv));
        add(b0, Math.round(4 * beat), (t) => Math.sin(2 * Math.PI * f * t) * 0.09 * Math.min(1, t * 20) * (0.6 + 0.4 * Math.exp(-t * 1.5)));
      }
    } else if (kind === "vox" || kind === "gtr") {
      const scale = [0, 2, 3, 5, 7, 9, 10, 12];
      const steps = kind === "vox" ? 4 : 8;
      for (let n = 0; n < steps; n++) {
        if (r() < 0.3) continue;
        const f = hz(root + 24 + scale[Math.floor(r() * scale.length)] - (kind === "gtr" ? 12 : 0));
        const len = Math.round((4 * beat / steps) * (kind === "vox" ? 0.85 : 0.6));
        add(b0 + n * 4 * beat / steps, len, (t) => {
          const vib = kind === "vox" ? 1 + 0.006 * Math.sin(2 * Math.PI * 5.5 * t) : 1;
          const env = kind === "vox" ? Math.min(1, t * 12) * Math.min(1, (len / RATE - t) * 12) : Math.exp(-t * 6);
          const p = 2 * Math.PI * f * vib * t;
          return (Math.sin(p) + 0.5 * Math.sin(2 * p) + 0.25 * Math.sin(3 * p)) * 0.16 * env;
        });
      }
    }
  }
  return out;
}

// ---------- Media store ----------

export class Media {
  private audio = new Map<string, Audio>();
  private waves = new Map<string, Wave>();
  private names = new Map<string, string>();
  private mine = new Set<string>(); // imported or recorded here
  private loading = new Map<string, Promise<void>>();
  private listeners: ((hash: string) => void)[] = [];
  private opened = "";

  constructor(private pipe: MediaPipeline) {
    pipe.addEventListener("peaks", (e) => void this.loadPeaks((e as CustomEvent<{ hash: string }>).detail.hash));
    pipe.addEventListener("pcm", (e) => void this.loadPcm((e as CustomEvent<{ hash: string }>).detail.hash));
    pipe.addEventListener("state", (e) => this.notify((e as CustomEvent<{ hash: string }>).detail.hash));
  }

  onReady(cb: (hash: string) => void) { this.listeners.push(cb); }
  private notify(hash: string) { for (const cb of this.listeners) cb(hash); }

  get(hash: string): Audio | undefined { return this.audio.get(hash); }
  wave(hash: string): Wave | undefined { return this.waves.get(hash); }
  name(hash: string): string | undefined { return this.names.get(hash); }
  state(hash: string): BlobStatus | undefined { return hash.startsWith("gen:") ? undefined : this.pipe.state(hash); }
  local(): { hash: string; name: string; frames: number }[] {
    return [...this.mine].map((hash) => ({ hash, name: this.names.get(hash) ?? hash.slice(0, 8), frames: this.audio.get(hash)?.frames ?? 0 }));
  }

  /** Cold open (CD-84): what the project shows, nearest the playhead first. Cheap to call often. */
  open(items: OpenItem[]) {
    const real = items.filter((i) => !i.hash.startsWith("gen:"));
    const key = real.map((i) => `${i.hash}${i.visible ? 1 : 0}`).sort().join();
    if (key === this.opened) return;
    this.opened = key;
    this.pipe.open(real);
  }

  /** Makes the audio for `hash` playable if this browser has it: demo stems, local originals or cached proxies. */
  ensure(hash: string): Promise<void> {
    if (this.audio.has(hash)) return Promise.resolve();
    let p = this.loading.get(hash);
    if (p) return p;
    p = hash.startsWith("gen:")
      ? Promise.resolve().then(() => {
          const pcm = synthesize(hash);
          if (pcm) this.putPcm(hash, [pcm]);
        })
      : Promise.all([this.loadPeaks(hash), this.loadPcm(hash)]).then(() => {});
    this.loading.set(hash, p.catch((e) => console.warn("media", hash, e)));
    return p;
  }

  /**
   * The engine copied this audio into its heap (engine.ts source): use its
   * copy and let the JS one go, so decoded audio is held once.
   */
  useEngineCopy(hash: string, version: number, channels: Float32Array[]) {
    const a = this.audio.get(hash);
    if (a && a.version === version) a.channels = channels;
  }

  private putPcm(hash: string, channels: Float32Array[]) {
    const frames = channels[0]?.length ?? 0;
    this.audio.set(hash, { channels, frames, version: (this.audio.get(hash)?.version ?? 0) + 1 });
    if (!this.waves.has(hash)) this.waves.set(hash, { peaks: overview(channels, frames), perPeak: PEAK_FRAMES });
    this.notify(hash);
  }

  private async loadPeaks(hash: string) {
    const p = await this.pipe.peaks(hash);
    if (!p || !p.levels.length) return;
    // The finest level; the canvas picks columns from it.
    const l = p.levels[0];
    const out = new Float32Array(l.count);
    for (let i = 0; i < l.count; i++) {
      let m = 0;
      for (let c = 0; c < p.channels; c++) {
        const k = (i * p.channels + c) * 2;
        m = Math.max(m, -l.data[k], l.data[k + 1]);
      }
      out[i] = m / 127;
    }
    this.waves.set(hash, { peaks: out, perPeak: (l.framesPerPeak * RATE) / p.rate });
    this.notify(hash);
  }

  private async loadPcm(hash: string) {
    const meta = await this.pipe.meta(hash);
    if (!meta) return;
    this.remember(meta);
    const frames = Math.ceil((meta.frames * RATE) / meta.rate);
    const r = await this.pipe.pcm(hash, 0, frames);
    if (r?.channels.length) this.putPcm(hash, r.channels.slice(0, 2));
  }

  private remember(meta: Meta) {
    const name = meta.name.replace(/\.[^.]+$/, "");
    if (name) this.names.set(meta.hash, name);
  }

  async importFiles(files: File[]): Promise<MediaInfo[]> {
    const out: MediaInfo[] = [];
    for (const r of await this.pipe.importFiles(files)) {
      if ("error" in r) { console.warn("import failed", r.file.name, r.error); continue; }
      out.push(await this.added(r.meta));
    }
    return out;
  }

  /** One file, throwing with the reason when it can't be imported. */
  async importFile(file: File): Promise<MediaInfo> {
    const [r] = await this.pipe.importFiles([file]);
    if (!r || "error" in r) throw new Error(r && "error" in r ? r.error : "import failed");
    return this.added(r.meta);
  }

  /** A warped clip rendered at its stretched length (MediaPipeline.importWarped). */
  async importWarped(blob: Blob, map: number[], name: string, onProgress?: (done: number) => void): Promise<MediaInfo> {
    return this.added(await this.pipe.importWarped(blob, map, name, onProgress));
  }

  /** My Library: makes a verified file from another project usable here, without uploading (MediaPipeline.adopt). */
  async adopt(hash: string, size: number, name: string): Promise<boolean> {
    if (!this.names.has(hash)) this.names.set(hash, name.replace(/\.[^.]+$/, ""));
    return this.pipe.adopt(hash, size);
  }

  /** The file as it came in, with its file name (Save to Computer). */
  async original(hash: string): Promise<{ blob: Blob; name: string } | null> {
    const [blob, meta] = await Promise.all([this.pipe.original(hash), this.pipe.meta(hash)]);
    if (!blob) return null;
    let name = meta?.name || this.names.get(hash) || "Audio";
    if (!/\.[a-z0-9]{2,5}$/i.test(name)) name += `.${(meta?.format || "flac").toLowerCase()}`;
    return { blob, name };
  }

  /** A recorded take, already imported by the recorder. */
  added(meta: Meta): Promise<MediaInfo> {
    this.remember(meta);
    this.mine.add(meta.hash);
    return this.loadPcm(meta.hash).then(() => ({
      hash: meta.hash, name: this.names.get(meta.hash) ?? "Audio", rate: RATE, channels: meta.channels,
      frames: this.audio.get(meta.hash)?.frames ?? Math.ceil((meta.frames * RATE) / meta.rate),
    }));
  }
}

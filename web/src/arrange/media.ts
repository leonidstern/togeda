// Audio for the arrangement view: a thin adapter over the project's
// MediaPipeline (web/src/media/), which imports, uploads, caches and fetches
// sources by content hash. This keeps what the canvas and the engine need:
// whole decoded sources at the device rate (MVP: the engine holds sources in
// its heap; render-ahead workers come later) and a mono overview for the
// waveform, from the pipeline's peaks before the audio itself arrives.
// `gen:` blobs are synthesized demo stems that every client can rebuild.

import type { BlobStatus, MediaPipeline, Meta, OpenItem } from "../media";

import { overview, PEAK_FRAMES, RATE } from "./synth";
export { PEAK_FRAMES, RATE };

export type MediaInfo = { hash: string; name: string; rate: number; channels: number; frames: number };
export type Audio = {
  channels: Float32Array[];
  frames: number;
  /** Bumped when better audio replaces it (proxy, then original). */
  version: number;
};
/** Mono overview: max |sample| per `perPeak` device frames, 0..1. */
export type Wave = { peaks: Float32Array; perPeak: number };

// ---------- Media store ----------

export class Media {
  private audio = new Map<string, Audio>();
  private waves = new Map<string, Wave>();
  private names = new Map<string, string>();
  private mine = new Set<string>(); // imported or recorded here
  private renders = new Set<string>(); // warp renders (putRender), not files
  private held = new Set<string>(); // decoded here (hold), not by the pipeline
  private loading = new Map<string, Promise<void>>();
  private listeners: ((hash: string) => void)[] = [];
  private opened = "";

  constructor(private pipe: MediaPipeline) {
    pipe.addEventListener("peaks", (e) => void this.loadPeaks((e as CustomEvent<{ hash: string }>).detail.hash));
    pipe.addEventListener("pcm", (e) => void this.loadPcm((e as CustomEvent<{ hash: string }>).detail.hash));
    pipe.addEventListener("state", (e) => this.notify((e as CustomEvent<{ hash: string }>).detail.hash));
    pipe.addEventListener("progress", (e) => { for (const cb of this.progressListeners) cb((e as CustomEvent<{ hash: string }>).detail.hash); });
  }
  private progressListeners: ((hash: string) => void)[] = [];
  /** A download moved on (downloading()). */
  onProgress(cb: (hash: string) => void) { this.progressListeners.push(cb); }
  /** How much of `hash`'s audio has come in (0..1) while it downloads, else undefined. */
  downloading(hash: string): number | undefined { return this.pipe.downloading(hash); }

  onReady(cb: (hash: string) => void) { this.listeners.push(cb); }
  private notify(hash: string) { for (const cb of this.listeners) cb(hash); }

  /** Another project opens in this page: downloads stop and the demo worker goes. */
  close() {
    this.pipe.close();
    this.synth?.terminate();
    this.synth = null;
    this.listeners = [];
    this.progressListeners = [];
  }

  get(hash: string): Audio | undefined { return this.audio.get(hash); }
  wave(hash: string): Wave | undefined { return this.waves.get(hash); }
  name(hash: string): string | undefined { return this.names.get(hash); }
  state(hash: string): BlobStatus | undefined { return hash.startsWith("gen:") || this.held.has(hash) ? undefined : this.pipe.state(hash); }
  local(): { hash: string; name: string; frames: number }[] {
    return [...this.mine].map((hash) => ({ hash, name: this.names.get(hash) ?? hash.slice(0, 8), frames: this.audio.get(hash)?.frames ?? 0 }));
  }

  /** Cold open (CD-84): what the project shows, nearest the playhead first. Cheap to call often. */
  open(items: OpenItem[]) {
    const real = items.filter((i) => !i.hash.startsWith("gen:") && !this.held.has(i.hash));
    const key = real.map((i) => `${i.hash}${i.visible ? 1 : 0}`).sort().join();
    if (key === this.opened) return;
    this.opened = key;
    this.pipe.open(real);
  }

  /** Makes the audio for `hash` playable if this browser has it: demo stems, local originals or cached proxies. */
  ensure(hash: string): Promise<void> {
    if (this.audio.has(hash) || this.held.has(hash)) return Promise.resolve();
    let p = this.loading.get(hash);
    if (p) return p;
    p = hash.startsWith("gen:")
      ? this.synthesize(hash)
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
    if (a && a.version === version) { a.channels = channels; this.notify(hash); }
  }

  /**
   * Audio this page decodes itself (a review's mix, ../review/mix.ts): never
   * asked of the pipeline. `peaks` (0..1, `perPeak` frames each) draws it
   * until the audio is in.
   */
  hold(hash: string, peaks: Float32Array, perPeak: number) {
    this.held.add(hash);
    this.waves.set(hash, { peaks, perPeak });
    this.notify(hash);
  }
  putHeld(hash: string, channels: Float32Array[]) {
    const frames = channels[0]?.length ?? 0;
    this.audio.set(hash, { channels, frames, version: (this.audio.get(hash)?.version ?? 0) + 1 });
    this.waves.set(hash, { peaks: overview(channels, frames), perPeak: PEAK_FRAMES });
    this.notify(hash);
  }

  /** A warped clip's render (./warp.ts): playable by its key like a source, but not a file. */
  putRender(key: string, channels: Float32Array[]) {
    this.renders.add(key);
    this.audio.set(key, { channels, frames: channels[0]?.length ?? 0, version: (this.audio.get(key)?.version ?? 0) + 1 });
    this.notify(key);
  }
  dropRender(key: string) { this.audio.delete(key); this.renders.delete(key); }

  /** Files whose decoded audio is held (not warp renders). */
  files(): string[] { return [...this.audio.keys()].filter((k) => !this.renders.has(k) && !this.held.has(k)); }
  /**
   * Lets a file's decoded audio go (engine.ts prune): nothing uses it. The
   * waveform stays; ensure() loads the audio again, from this browser's cache.
   */
  drop(hash: string) {
    this.audio.delete(hash);
    this.loading.delete(hash);
  }

  private putPcm(hash: string, channels: Float32Array[], peaks?: Float32Array) {
    const frames = channels[0]?.length ?? 0;
    this.audio.set(hash, { channels, frames, version: (this.audio.get(hash)?.version ?? 0) + 1 });
    if (!this.waves.has(hash)) this.waves.set(hash, { peaks: peaks ?? overview(channels, frames), perPeak: PEAK_FRAMES });
    this.notify(hash);
  }

  // Demo stems are made in a worker: on the main thread they froze the page
  // for 2.5 s at every open of the demo (S3).
  private synth: Worker | null = null;
  private synthWaiting = new Map<string, () => void>();
  private synthesize(hash: string): Promise<void> {
    if (!this.synth) {
      this.synth = new Worker(new URL("./synth-worker.ts", import.meta.url), { type: "module" });
      this.synth.onmessage = (e: MessageEvent<{ blob: string; pcm: Float32Array | null; peaks: Float32Array | null }>) => {
        const { blob, pcm, peaks } = e.data;
        if (pcm && peaks) this.putPcm(blob, [pcm], peaks);
        this.synthWaiting.get(blob)?.();
        this.synthWaiting.delete(blob);
      };
    }
    return new Promise((done) => {
      this.synthWaiting.set(hash, done);
      this.synth!.postMessage(hash);
    });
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

  /** `onProgress` hears each file's share done, 0 to 1 (reading, then decoding). */
  async importFiles(files: File[], onProgress?: (file: File, done: number) => void): Promise<MediaInfo[]> {
    const out: MediaInfo[] = [];
    const progress = onProgress && ((f: File, phase: string, done: number) => onProgress(f, phase === "hash" ? done / 2 : 0.5 + done / 2));
    for (const r of await this.pipe.importFiles(files, progress)) {
      if ("error" in r) {
        console.warn("import failed", r.file.name, r.error);
        for (const cb of this.failedListeners) cb(r.file.name, r.error);
        continue;
      }
      out.push(await this.added(r.meta));
    }
    return out;
  }

  private failedListeners: ((name: string, error: string) => void)[] = [];
  /** A file that couldn't be imported (importFiles skips it), with the reason. */
  onImportFailed(cb: (name: string, error: string) => void) { this.failedListeners.push(cb); }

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
    return this.loadPcm(meta.hash).then(() => {
      const info = {
        hash: meta.hash, name: this.names.get(meta.hash) ?? "Audio", rate: RATE, channels: meta.channels,
        frames: this.audio.get(meta.hash)?.frames ?? Math.ceil((meta.frames * RATE) / meta.rate),
      };
      for (const cb of this.addedListeners) cb(info);
      return info;
    });
  }
  private addedListeners: ((m: MediaInfo) => void)[] = [];
  /** Each file this browser imports or records, once it is ready (Project Audio lists it for everyone). */
  onAdded(cb: (m: MediaInfo) => void) { this.addedListeners.push(cb); }
}

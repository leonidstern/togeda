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
  /** The samples, per channel; null when the file plays from disk (`disk`): read it with Media.pcm(). */
  channels: Float32Array[] | null;
  /** How many channels it plays (at most 2). */
  count: number;
  frames: number;
  /** A long file this browser has decoded on disk: the engine streams it (./streamer.ts), nothing holds it all. */
  disk?: DiskFile;
  /** Bumped when better audio replaces it (proxy, then original). */
  version: number;
  /**
   * Made by the Togeda app in the project's folder (rec 1): Native plays it from there, this page has only its
   * waveform until its own copy comes in behind it (Media.takeMade). The browser engine hears silence meanwhile.
   */
  app?: boolean;
};

/** A file the app made in the project's Audio Files (./nativeExport.ts MadeFile): what it said, and a reader. */
export type Made = { hash: string; name: string; frames: number; channels: number; size: number; peaks: Uint8Array | null; read(): Promise<File> };
/** A decoded file in this browser's storage (web/src/media/worker.ts layout): interleaved float32, `stride` channels. */
export type DiskFile = { path: string; stride: number };
/** Files at least this long (device frames, 30 s) play from disk once decoded there, when streaming is on. */
export const DISK_FRAMES = 30 * RATE;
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
  /** A shared project's originals waiting for Download Originals (cloud upload pick 9), else null. */
  originalsHeld(): { bytes: number; files: number } | null { return this.pipe.originalsHeld(); }
  releaseOriginals(): void { this.pipe.releaseOriginals(); }
  /** How much of `hash`'s audio has come in (0..1) while it downloads, else undefined. */
  downloading(hash: string): number | undefined { return this.pipe.downloading(hash); }

  onReady(cb: (hash: string) => void) { this.listeners.push(cb); }
  /** Calls `cb` when any file's state or download moves on; returns a stop function (the info bar's audio line). */
  watch(cb: () => void): () => void {
    const f = () => cb();
    this.listeners.push(f);
    this.progressListeners.push(f);
    return () => {
      this.listeners = this.listeners.filter((x) => x !== f);
      this.progressListeners = this.progressListeners.filter((x) => x !== f);
    };
  }
  private notify(hash: string) { for (const cb of this.listeners) cb(hash); }
  /** Tells the page `hash` changed (the engine took a new copy of it). */
  refresh(hash: string) { this.notify(hash); }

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
    if (a && a.version === version && a.channels) { a.channels = channels; this.notify(hash); }
  }

  /**
   * Streaming from disk (./streamer.ts): asked whether a long decoded file
   * can play from disk here; false keeps it in memory (no storage, or the
   * file can't be opened). Unset: everything stays in memory.
   */
  diskOk: ((hash: string, f: DiskFile, frames: number) => Promise<boolean>) | null = null;

  /**
   * The samples of `hash` from `start` for `frames` (all by default), per
   * channel, from memory or, for a file that plays from disk, read from
   * there (a fresh copy: let it go when done). Null when it isn't here.
   */
  async pcm(hash: string, start = 0, frames?: number): Promise<Float32Array[] | null> {
    const a = this.audio.get(hash);
    if (!a) return null;
    const end = frames === undefined ? a.frames : Math.min(a.frames, start + frames);
    if (a.channels) return start === 0 && end === a.frames ? a.channels : a.channels.map((c) => c.subarray(start, end));
    const r = await this.pipe.pcm(hash, start, Math.max(0, end - start));
    return r?.channels.length ? r.channels.slice(0, 2) : null;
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
    this.audio.set(hash, { channels, count: channels.length, frames, version: (this.audio.get(hash)?.version ?? 0) + 1 });
    this.waves.set(hash, { peaks: overview(channels, frames), perPeak: PEAK_FRAMES });
    this.notify(hash);
  }

  /** A warped clip's render (./warp.ts): playable by its key like a source, but not a file. */
  putRender(key: string, channels: Float32Array[]) {
    this.renders.add(key);
    this.audio.set(key, { channels, count: channels.length, frames: channels[0]?.length ?? 0, version: (this.audio.get(key)?.version ?? 0) + 1 });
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
    this.audio.set(hash, { channels, count: channels.length, frames, version: (this.audio.get(hash)?.version ?? 0) + 1 });
    if (!this.waves.has(hash)) this.waves.set(hash, { peaks: peaks ?? overview(channels, frames), perPeak: PEAK_FRAMES });
    this.notify(hash);
  }

  // Demo stems are made in a worker: on the main thread they froze the page
  // for 2.5 s at every open of the demo (S3).
  private synth: Worker | null = null;
  private synthWaiting = new Map<string, () => void>();
  /** Demo stems (`gen:`) kept in the app by their real hash: the app's engine finds them by that. */
  private aliases = new Map<string, string>();
  /** The name the app's engine knows `hash` by. */
  nativeHash(hash: string): string { return this.aliases.get(hash) ?? hash; }

  private synthesize(hash: string): Promise<void> {
    if (!this.synth) {
      this.synth = new Worker(new URL("./synth-worker.ts", import.meta.url), { type: "module" });
      this.synth.onmessage = (e: MessageEvent<{ blob: string; pcm: Float32Array | null; peaks: Float32Array | null }>) => {
        const { blob, pcm, peaks } = e.data;
        const done = () => {
          if (pcm && peaks) this.putPcm(blob, [pcm], peaks);
          this.synthWaiting.get(blob)?.();
          this.synthWaiting.delete(blob);
        };
        // With no WebAssembly the app plays it: it keeps the stem by its real hash, which the song's sources name.
        if (!this.appOnly || !pcm) return done();
        void this.pipe.importFiles([floatWav(pcm, `${blob.slice(4)}.wav`)])
          .then(([r]) => { if (r && !("error" in r)) this.aliases.set(blob, r.meta.hash); }, () => {})
          .finally(done);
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

  /**
   * The window with no WebAssembly (Leo 2026-11-30): the app holds and plays every file (bridge core/MediaStore.h);
   * this page keeps only the waveform and reads samples from the app when a job needs them (pcm()).
   */
  appOnly = false;

  private async loadPcm(hash: string) {
    let meta = await this.pipe.meta(hash);
    if (!meta) return;
    this.remember(meta);
    if (this.appOnly) {
      // Decoded at the device rate first (one frame's read does it), so its length is known and Native's copy is ready.
      if (!meta.decoded.includes(RATE) && !meta.proxies.includes(RATE)) {
        const r = await this.pipe.pcm(hash, 0, 1);
        meta = (await this.pipe.meta(hash)) ?? meta;
        if (!r) return;
      }
      const frames = meta.rate > 0 && Number.isFinite(meta.frames) ? Math.ceil((meta.frames * RATE) / meta.rate) : 0;
      if (!frames) return;
      this.audio.set(hash, { channels: null, count: Math.min(2, meta.channels), frames, version: (this.audio.get(hash)?.version ?? 0) + 1, app: true });
      if (!this.waves.has(hash)) await this.loadPeaks(hash);
      this.notify(hash);
      this.played(hash, !meta.decoded.includes(RATE));
      return;
    }
    // A length the meta doesn't know (a proxy stored by an older page) reads to the end.
    const known = meta.rate > 0 && Number.isFinite(meta.frames);
    const frames = known ? Math.ceil((meta.frames * RATE) / meta.rate) : undefined;
    if (frames !== undefined && frames >= DISK_FRAMES && this.diskOk && await this.toDisk(hash, meta, frames)) {
      this.played(hash, !!this.audio.get(hash)?.disk?.path.endsWith(".pxy"));
      return;
    }
    const r = await this.pipe.pcm(hash, 0, frames ?? 2 ** 31);
    if (!r?.channels[0]?.length) return;
    this.putPcm(hash, r.channels.slice(0, 2));
    this.played(hash, r.quality === "proxy");
  }
  /** Files playing from their Opus proxy, until the original is in. */
  private proxied = new Set<string>();
  // The original replacing a proxy: the waveform's levels (canvas.ts, kept
  // by the overview array) are made again from it, with a new overview array.
  private played(hash: string, proxy: boolean) {
    if (proxy) {
      if (!this.proxied.has(hash)) { this.proxied.add(hash); this.notify(hash); }
      return;
    }
    if (!this.proxied.delete(hash)) return;
    const w = this.waves.get(hash);
    if (w) this.waves.set(hash, { ...w, peaks: w.peaks.slice() });
    this.notify(hash);
  }
  /**
   * `hash` plays from its quick copy (the Opus proxy) until its original is
   * here: the clip says "Quick copy" and prints wait (quick-copy marker picks
   * 1-3, Leo 2026-11-10).
   */
  quick(hash: string): boolean { return this.proxied.has(hash); }
  /** The files of `hashes` still playing from quick copies, once each. */
  quickOf(hashes: Iterable<string | null | undefined>): string[] {
    const out = new Set<string>();
    for (const h of hashes) if (h && this.proxied.has(h)) out.add(h);
    return [...out];
  }

  /**
   * Reads files that play from disk into memory for a job that wants every
   * file's samples at once (DAWproject and AAF exports): get() has their
   * channels until the returned function lets them go.
   */
  async inMemory(hashes: Iterable<string>): Promise<() => void> {
    const held: string[] = [];
    for (const h of new Set(hashes)) {
      const a = this.audio.get(h);
      if (!a || (a.channels && !a.disk)) continue;
      // Each caller holds the file itself, so a later release can't take the samples from an export still using them.
      this.memHolds.set(h, (this.memHolds.get(h) ?? 0) + 1);
      held.push(h);
      if (a.channels) continue;
      const pcm = await this.pcm(h);
      if (pcm && this.audio.get(h) === a && !a.channels) a.channels = pcm;
    }
    let released = false;
    return () => {
      if (released) return;
      released = true;
      for (const h of held) {
        const n = (this.memHolds.get(h) ?? 1) - 1;
        if (n > 0) { this.memHolds.set(h, n); continue; }
        this.memHolds.delete(h);
        const a = this.audio.get(h);
        if (a?.disk) a.channels = null;
      }
    };
  }
  private memHolds = new Map<string, number>();

  /**
   * Files that must be in memory whole (warped clips, Session clips): one
   * that plays from disk is read in, and plays from memory from then on.
   */
  keep(hashes: Set<string>) {
    for (const h of hashes) {
      const a = this.audio.get(h);
      if (!a?.disk || this.keeping.has(h)) continue;
      this.keeping.add(h);
      void this.pcm(h).then((pcm) => {
        this.keeping.delete(h);
        if (pcm && this.audio.get(h) === a) this.putPcm(h, pcm);
      });
    }
  }
  private keeping = new Set<string>();

  /** A long file plays from its decoded copy on disk: no samples held, the waveform from its peaks. */
  private async toDisk(hash: string, meta: Meta, frames: number): Promise<boolean> {
    // Not decoded at this rate yet: one frame's read decodes it (worker.ts pcm).
    if (!meta.decoded.includes(RATE) && !meta.proxies.includes(RATE)) {
      await this.pipe.pcm(hash, 0, 1);
      meta = (await this.pipe.meta(hash)) ?? meta;
    }
    const kind = meta.decoded.includes(RATE) ? "f32" : meta.proxies.includes(RATE) ? "pxy" : null;
    if (!kind) return false;
    const disk: DiskFile = { path: `cache/${hash}@${RATE}.${kind}`, stride: meta.channels };
    if (!await this.diskOk!(hash, disk, frames)) return false;
    this.audio.set(hash, { channels: null, count: Math.min(2, meta.channels), frames, disk, version: (this.audio.get(hash)?.version ?? 0) + 1 });
    this.notify(hash);
    return true;
  }

  private remember(meta: Meta) {
    const name = meta.name.replace(/\.[^.]+$/, "");
    if (name) this.names.set(meta.hash, name);
  }

  /** `onProgress` hears each file's share done, 0 to 1 (reading, then decoding). */
  async importFiles(files: File[], onProgress?: (file: File, done: number) => void, tag?: unknown): Promise<MediaInfo[]> {
    const out: MediaInfo[] = [];
    const progress = onProgress && ((f: File, phase: string, done: number) => onProgress(f, phase === "hash" ? done / 2 : 0.5 + done / 2));
    for (const r of await this.pipe.importFiles(files, progress)) {
      if ("error" in r) {
        console.warn("import failed", r.file.name, r.error);
        for (const cb of this.failedListeners) cb(r.file.name, r.error);
        continue;
      }
      out.push(await this.added(r.meta, tag));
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

  /**
   * A file the Togeda app made in the project's folder (Leo 2026-11-30, rec 1): with its hash, length and
   * waveform it is the project's at once (Native plays it from the folder), and this page's own copy is read and
   * kept behind it. Without them (an older app) it is read and imported first, as before.
   */
  async takeMade(m: Made): Promise<MediaInfo> {
    const have = this.audio.get(m.hash);
    if (have && !have.app) return this.infoOf(m.hash, m.channels, m.frames); // the same sound again (a print kept, a redo)
    if (!have && (!m.peaks || !(m.frames > 0) || !(await this.pipe.keepPeaks(m.hash, m.peaks)))) return this.importFile(await m.read());
    const name = m.name.replace(/\.[^.]+$/, "");
    if (name) this.names.set(m.hash, name);
    this.mine.add(m.hash);
    if (!have) {
      this.audio.set(m.hash, { channels: null, count: Math.min(2, m.channels), frames: m.frames, version: 1, app: true });
      await this.loadPeaks(m.hash);
      this.notify(m.hash);
      if (!this.appOnly) void this.copyMade(m); // with no WebAssembly the app's store reads it from Audio Files when asked
    }
    const info = this.infoOf(m.hash, m.channels, m.frames);
    for (const cb of this.addedListeners) cb(info);
    return info;
  }
  private infoOf(hash: string, channels: number, frames: number): MediaInfo {
    return { hash, name: this.names.get(hash) ?? "Audio", rate: RATE, channels, frames: this.audio.get(hash)?.frames ?? frames };
  }
  /** The page's own copy of a file the app made: read, kept and loaded as an import's, then it replaces the stand-in. */
  private async copyMade(m: Made) {
    for (let tries = 0; tries < 3; tries++) {
      try {
        await this.pipe.importKnown(await m.read(), m.hash);
        await this.loadPcm(m.hash);
        return;
      } catch (e) {
        console.warn("media: the app's file didn't come in", m.hash, e);
        await new Promise((ok) => setTimeout(ok, 2000 * (tries + 1)));
      }
    }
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
  added(meta: Meta, tag?: unknown): Promise<MediaInfo> {
    this.remember(meta);
    this.mine.add(meta.hash);
    return this.loadPcm(meta.hash).then(() => {
      const info = {
        hash: meta.hash, name: this.names.get(meta.hash) ?? "Audio", rate: RATE, channels: meta.channels,
        frames: this.audio.get(meta.hash)?.frames ?? Math.ceil((meta.frames * RATE) / meta.rate),
      };
      for (const cb of this.addedListeners) cb(info, tag);
      return info;
    });
  }
  private addedListeners: ((m: MediaInfo, tag?: unknown) => void)[] = [];
  /** Each file this browser imports or records, once it is ready (Project Audio lists it for everyone). */
  /** `tag` is what the importer passed with its files (Project Audio's folder). */
  onAdded(cb: (m: MediaInfo, tag?: unknown) => void) { this.addedListeners.push(cb); }
}

/** The project's audio in this browser (Pro Tools' Upload All New Changes and Download All Shared Tracks, Leo 2026-10-29). */
export type AudioLoad = {
  /** Files still on their way up from this browser, and how far they are together (0..1). */
  up: number; upDone: number;
  /** Files the project plays, and how many of them are here. */
  total: number; here: number;
  /** Files it plays from their quick copies, until the originals are here. */
  quick: number;
  /** Files only a collaborator has, by who has them ("" when unknown). */
  waiting: Map<string, number>;
};

/** `uploads`: every file of the project; `plays`: the files its clips play. */
export function audioLoad(media: Media, uploads: Iterable<string>, plays: Iterable<string>): AudioLoad {
  let up = 0, upDone = 0;
  for (const h of new Set(uploads)) {
    const s = media.state(h);
    if (s?.state === "local" || s?.state === "uploading" || s?.state === "verifying") { up++; upDone += s.state === "uploading" ? s.progress ?? 0 : s.state === "verifying" ? 1 : 0; }
  }
  let total = 0, here = 0, quick = 0;
  const waiting = new Map<string, number>();
  for (const h of new Set(plays)) {
    if (h.startsWith("gen:")) continue;
    total++;
    if (media.get(h)) { here++; if (media.quick(h)) quick++; continue; }
    const s = media.state(h);
    if (s?.state === "waiting") waiting.set(s.holderName ?? "", (waiting.get(s.holderName ?? "") ?? 0) + 1);
  }
  return { up, upDone: up ? upDone / up : 1, total, here, quick, waiting };
}

/** A mono 32-bit float WAV at RATE (a demo stem handed to the app). */
function floatWav(pcm: Float32Array, name: string): File {
  const data = pcm.length * 4, b = new ArrayBuffer(44 + data), v = new DataView(b);
  const tag = (o: number, t: string) => { for (let i = 0; i < 4; i++) v.setUint8(o + i, t.charCodeAt(i)); };
  tag(0, "RIFF"); v.setUint32(4, 36 + data, true); tag(8, "WAVE"); tag(12, "fmt "); v.setUint32(16, 16, true);
  v.setUint16(20, 3, true); v.setUint16(22, 1, true); v.setUint32(24, RATE, true); v.setUint32(28, RATE * 4, true);
  v.setUint16(32, 4, true); v.setUint16(34, 32, true); tag(36, "data"); v.setUint32(40, data, true);
  new Float32Array(b, 44).set(pcm);
  return new File([b], name, { type: "audio/wav" });
}

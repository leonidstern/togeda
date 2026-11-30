// Model bridge to the Wasm engine (ENG-110): builds a playback snapshot from
// the Loro doc plus local state (solo, take audition) and publishes it to
// engine/src/arrange_main.cpp, which plays it on the Audio Worklet thread.
// Transport and loop are local commands (ENG-117). No audio in JS.

import { ccEvents } from "./ccLanes";
import { roll } from "./midiTools";
import { DEFAULT_FADE_FRAMES, instrumentOf, isWarped, Model, playedIn, type Note, sendKey, shapeCode, type AutoTarget, type Clip, type Fades, type Track } from "./model";
import { dbToPos } from "./values";
import { Media, RATE } from "./media";
import { STREAMING } from "./features";
import { Warps, type LiveWarp, type RenderSpec } from "./warp";
import { AHEAD_S, CUE_S, SLOTS, Streamer, type DiskSpan } from "./streamer";
import { SnapshotWriter } from "./snapshot";
import type { NativeOut } from "./native";
import type { EngineHandle } from "../media/recorder";
import { uncut, type Piece } from "./launcher";
import { createContext, deviceRate, dropouts, DropoutWatch, saveMode, savedMode, type LatencyMode } from "./latency";

export type DawArrange = {
  HEAPF32: Float32Array;
  HEAPU8: Uint8Array;
  HEAPF64: Float64Array;
  _malloc(bytes: number): number;
  _free(ptr: number): void;
  _daw_export_length(): number;
  _daw_export_range(start: number, end: number): void;
  _daw_export_channels(track: number): number;
  _daw_export_begin(track: number, mode: number, masterGain: number, channels: number, measure: number, rate: number, outRate: number): number;
  _daw_export_out_frames(frames: number, rate: number, outRate: number): number;
  _daw_export_position(): number;
  _daw_export_render(frames: number, format: number, gain: number, out: number): number;
  _daw_export_peak(): number;
  _daw_export_overs(): number;
  _daw_export_loudness(out: number): void;
  _daw_export_end(): void;
  _daw_export_print(track: number, data: number): void;
  _daw_export_print_window(at: number, frames: number): void;
  _daw_export_order(out: number): number;
  /** Each track's routing level (engine/src/arrange_main.cpp); missing in a Wasm build from before it. */
  _daw_export_levels?(out: number): number;
  _daw_export_input(track: number, pos: number, frames: number, out: number): void;
  _daw_export_events(track: number, pos: number, frames: number, out: number, max: number): number;
  _daw_wav_header(channels: number, rate: number, format: number, frames: number, out: number): number;
  _daw_start(ctx: number): void;
  _daw_switched(): number;
  _daw_force_handoff(): void;
  emscriptenRegisterAudioObject(o: unknown): number;
  _daw_source_new(frames: number, channels: number): number;
  _daw_source_free(id: number): void;
  _daw_source_data(id: number): number;
  _daw_pages_new(slots: number): number;
  _daw_source_paged(frames: number, channels: number): number;
  _daw_source_table(id: number): number;
  _daw_disk_misses(): number;
  /** One snapshot's bytes (./snapshot.ts): mode 0 plays it, 1 keeps it for export. 1 published, 0 unchanged, -1 bad. */
  _daw_project_load(ptr: number, size: number, mode: number): number;
  _daw_live_set(i: number, what: number, v: number): void;
  _daw_play(from: number): void;
  _daw_stop(): void;
  _daw_set_loop(on: number, start: number, end: number): void;
  _daw_playing(): number;
  _daw_position(): number;
  _daw_take_peak(track: number): number;
  _daw_quanta(): number;
  _daw_bridge_links(): number;
  _daw_bridge_link_size(): number;
  _daw_bridge_set(k: number, on: number, horizon: number): void;
  _daw_set_tempo(bpm: number, num: number, den: number): void;
  _daw_loudness(out: number, reset: number): void;
  _daw_set_mono(on: number): void;
  _daw_stream_set(slot: number, source: number, channel: number, map: number, points: number, transpose: number,
    formants: number, core: number, spans: number, count: number, ready: number): void;
  _daw_stream_clear(slot: number): void;
  _daw_stream_done(slot: number): number;
};

const COPY_SLICE = 1 << 20; // samples per slice when a long file goes into the engine heap (a few ms)
const PRUNE_AFTER_MS = 30_000; // unused audio is freed after this, or at once when memory is full
const STREAM_SLOTS = 32; // WarpStreams::kSlots

/** A live warp stream (engine/include/daw/stream.h) of one wanted render. */
type LiveStream = { slot: number; core: number; source: number; ch: number; points: number[]; transpose: number;
  formants: boolean; ready: boolean; spans: number[]; used: boolean; sent: string };

/** FNV-1a over a string, as a number (a stream's core). */
function hash32(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193);
  return h >>> 0;
}
export const dbToGain = (db: number) => (db <= -60 ? 0 : Math.pow(10, db / 20));

export type LocalPlayState = {
  solo: Set<string>;                              // local (PUX-121)
  audition: { track: string; lane: string } | null; // one take heard throughout
  /** Launched Session clips (./launcher.ts): their pieces, and the arrangement frames they take over per track. */
  launch?: { pieces: Piece[]; cuts: Map<string, { from: number; to: number }> };
  /** Exports with a tail (./export.ts): clips stop at this timeline frame, so only plug-ins ring on past it. */
  until?: number;
  /** Before / After on an agent's edit (ui/Collab.tsx): these clips play these notes instead, not saved. */
  notesOver?: Map<string, Note[]> | null;
  /** Tracks an agent added and is still building (../agentHold.ts): they play muted for this person until it's done. */
  held?: Set<string>;
};

async function makeModule(): Promise<DawArrange> {
  const w = window as unknown as { createDawArrange?: () => Promise<DawArrange> };
  if (!w.createDawArrange) {
    await new Promise<void>((ok, err) => {
      const s = document.createElement("script");
      s.src = `${__ENGINE__}daw_arrange.js`;
      s.onload = () => ok();
      s.onerror = () => err(new Error("engine files missing"));
      document.head.append(s);
    });
  }
  return w.createDawArrange!();
}
/**
 * What prepareExport gives in the window with no WebAssembly: the app makes every print from exportSnap
 * (../nativeExport.ts), so only a pass's channel count (0: the app picks the track's), the project's length and the end
 * are asked of it;
 * any other export call means a path the page would have run itself, which can't run here.
 */
function appExport(length: number): DawArrange {
  const has = { _daw_export_channels: () => 0, _daw_export_end: () => {}, _daw_export_length: () => length };
  return new Proxy(has as unknown as DawArrange, {
    get(t, k) {
      if (k in t) return (t as unknown as Record<string | symbol, unknown>)[k];
      if (k === "then") return undefined;
      throw new Error("This print isn't made in the Togeda app yet.");
    },
  });
}

let early: Promise<DawArrange> | null = null;
/** Starts fetching and compiling the engine now (main.tsx, at the page's start); the first Engine.load() takes it. */
export function preloadEngine(): void {
  if (early) return;
  early = makeModule();
  early.catch(() => {}); // load() says it
}

export class Engine {
  private mod: DawArrange | null = null;
  /**
   * Native (./native.ts, the Togeda window): the song plays in the app's own
   * engine; this one stays stopped and only writes the snapshots.
   */
  private native: NativeOut | null = null;
  private lastSong: Uint8Array | null = null;
  private sentSong: Uint8Array | null = null;
  private loopNow: [boolean, number, number] = [false, 0, 0];
  /** Native on (an adapter) or off (null): the transport stops either way. */
  setNative(n: NativeOut | null) {
    if (this.playing()) this.stop();
    this.native?.stop();
    this.native = n;
    this.sentSong = null;
    if (n) {
      this.mod?._daw_stop();
      n.loop(...this.loopNow);
      n.mono(this.monoOn);
      this.sendSong();
    }
  }
  get nativeOn(): boolean { return !!this.native; }
  /** The last snapshot and which engine source is which file, to the app's engine (when it changed). */
  private sendSong() {
    const b = this.lastSong;
    if (!this.native || !b) return;
    if (this.sentSong && this.sentSong.length === b.length && this.sentSong.every((x, i) => x === b[i])) return;
    this.sentSong = b;
    const keys = [...this.sources.keys()];
    const renders = this.lastMedia ? keys.filter((k) => k.startsWith("warp:")).flatMap((k) => this.warps.renderSpec(this.lastMedia!, k) ?? []) : [];
    const named = (h: string) => this.lastMedia?.nativeHash(h) ?? h;
    this.native.song(b, [...this.sources].map(([hash, v]): [number, string] => [v.id, named(hash)]), renders);
  }
  private trackIndex = new Map<string, number>();
  private returnIndex = new Map<string, number>();
  started = false;
  /** Which roll of the notes' chance and velocity range plays (pick 27); main.tsx play() rolls again. */
  noteSeed = 1;
  reroll() { this.noteSeed = (this.noteSeed * 1664525 + 1013904223) >>> 0; }

  private loadedOk: () => void = () => {};
  /** Settles once load() has finished, well or not. */
  readonly loaded = new Promise<void>((ok) => { this.loadedOk = ok; });

  async load(): Promise<void> {
    try { await this.loadModule(); } finally { this.loadedOk(); }
  }
  /** No engine on this page (the listen view): nothing loads, and what waits for load() goes on without it. */
  noLoad(): void { this.loadedOk(); }
  /**
   * The Togeda window with no WebAssembly (Leo 2026-11-30, "so can all be native instead and remove webassembly?"):
   * no engine loads here; the snapshots are written in TypeScript and go straight to the app's Native engine, which
   * plays every file from the app's media store or the project's Audio Files and makes warped clips' renders itself.
   * Sources are numbered here, as the Wasm engine numbered them.
   */
  appOnly = false;
  noModule(): void { this.appOnly = true; this.loadedOk(); }
  private nextSource = 0;
  private async loadModule(): Promise<void> {
    const made = early ?? makeModule();
    early = null;
    this.mod = await made;
    // Streaming from disk: the page cache, made once (an older engine build has none).
    if (STREAMING && this.mod._daw_pages_new) {
      const pool = this.mod._daw_pages_new(SLOTS);
      if (pool) {
        this.streamer.start(this.mod.HEAPU8.buffer as SharedArrayBuffer, pool, 2);
        setInterval(() => {
          if (this.behind) return; // a tab behind plays nothing; its first tick in front asks again
          // Right after a jump while playing, the new place is still being read: expected, not a dropout.
          if (performance.now() - this.playedAt < 600) this.mod?._daw_disk_misses();
          this.wantPages();
        }, 50);
      }
    }
  }

  /** Reads long files from disk into the engine's page cache (./streamer.ts). */
  readonly streamer = new Streamer();
  /** Where streamed files play in the live snapshot and in the last export one. */
  private diskSpans: DiskSpan[] = [];
  private exportSpans: DiskSpan[] = [];
  private pagedIds = new Set<number>(); // source ids streamed from disk
  private wantedAt = 0;
  private wantedKey = "";

  /** Asks for the pages what plays next needs: ahead of the playhead while playing, the cue at it while stopped. */
  private wantPages() {
    if (!this.streamer.started) return;
    const playing = this.playing(), now = performance.now(), pos = playing ? this.position() : this.parkedAt ?? this.position();
    const key = `${playing}|${playing ? 0 : pos}|${this.loopStart}|${this.diskSpans.length}|${this.diskSpans[0]?.join()}`;
    if (key === this.wantedKey && (!playing || now - this.wantedAt < 100)) return;
    this.wantedKey = key;
    this.wantedAt = now;
    void this.streamer.want(this.diskSpans, pos, playing ? AHEAD_S : CUE_S, RATE, this.loopStart);
  }
  private loopStart: number | null = null;
  private parkedAt: number | null = null;
  private behind = false; // pause(true): a tab behind
  private playedAt = 0;

  /** Where the stopped playhead is (the page's own, which the engine doesn't follow): its start is read, so Play starts at once. */
  parked(frame: number) {
    this.parkedAt = frame;
    this.wantPages();
  }
  /** Before Play, or a locate while playing, from `from`: waits (a moment at most) for the first `seconds` there; null when nothing streams. */
  cue(from: number, seconds = CUE_S): Promise<void> | null {
    if (!this.diskSpans.length) return null;
    return Promise.race([this.streamer.want(this.diskSpans, from, seconds, RATE, null, true), new Promise<void>((ok) => setTimeout(ok, 400))]);
  }
  /** Export (./export.ts): waits for the pages of the next `frames` from `from` in the export snapshot. */
  async cueExport(from: number, frames: number): Promise<void> {
    if (!this.exportSpans.length) return;
    await this.streamer.want(this.exportSpans, from, frames / RATE, RATE, null, true);
  }
  /** Frames heard silent since the last call because the disk was too slow (a page wasn't in). */
  takeDiskMisses(): number { return performance.now() - this.playedAt < 600 ? 0 : this.mod?._daw_disk_misses?.() ?? 0; }
  get ready(): boolean { return !!this.mod || this.appOnly; }
  /** The module, for the recorder (web/src/media/recorder.ts). */
  handle(): EngineHandle | null { return this.mod as unknown as EngineHandle | null; }

  /** Must run inside a user gesture. */
  start() {
    if (!this.mod) return;
    if (!this.ctx) {
      this.ctx = createContext(this.mode);
      this.mod._daw_start(this.mod.emscriptenRegisterAudioObject(this.ctx));
      void deviceRate().then((r) => { this.deviceRate = r; this.changed(); });
    } else this.mod._daw_start(0); // resume
    this.started = true;
  }

  /** The audio context, once started: the browser panel's preview plays on it, outside the mix. */
  context(): AudioContext | null { return this.ctx; }

  // ---------- Output latency (./latency.ts) ----------

  private ctx: AudioContext | null = null;
  mode: LatencyMode = savedMode();
  deviceRate: number | null = null;
  private watch = new DropoutWatch();
  /** Dropouts of the contexts a mode change replaced: the Audio menu counts the whole session. */
  private pastDropouts = 0;
  /** The running total checkDropouts last saw, and the dropouts heard while playing since takeDropouts. */
  private logged: number | null = null;
  private heardDrops = 0;
  /** Dropouts while playing since the last call (the Audio menu's log, ../dropouts.ts). */
  takeDropouts(): number { const n = this.heardDrops; this.heardDrops = 0; return n; }
  /** When Togeda last moved to Safe by itself (ms since the epoch), for the Audio menu. */
  backedOff: number | null = null;
  private switching = false;
  private listeners = new Set<() => void>();
  /** Called after a mode change and when the device rate is known. */
  onChange(f: () => void): () => void { this.listeners.add(f); return () => this.listeners.delete(f); }
  private changed() { this.listeners.forEach((f) => f()); }

  /** What the Audio menu shows. Latencies in ms; dropouts null outside Chrome. */
  audioStatus() {
    const c = this.ctx;
    return {
      mode: this.mode,
      rate: c?.sampleRate ?? null,
      deviceRate: this.deviceRate,
      baseMs: c ? (c.baseLatency ?? 0) * 1000 : null,
      outputMs: c ? (c.outputLatency ?? 0) * 1000 : null,
      dropouts: c && dropouts(c) !== null ? this.pastDropouts + dropouts(c)! : null,
      backedOff: this.backedOff,
      /** Long files playing from disk, and the last second's reads (Pro Tools' Disk meter); null when nothing streams. */
      disk: this.pagedIds.size ? { files: this.pagedIds.size, mbs: this.streamer.stats.mbs, broken: this.streamer.stats.broken } : null,
    };
  }

  /**
   * Replaces the AudioContext with one at the new buffer size. The old one
   * keeps playing until the new worklet takes over at a block boundary
   * (daw_switched), so playback goes on without a gap. A microphone opened on
   * the old context must be opened again (the caller's onChange does that).
   */
  async setMode(mode: LatencyMode): Promise<void> {
    // A switch still waiting for its worklet decides the context: another choice now would be shown and saved but never played.
    if (this.switching) return;
    saveMode(mode);
    if (mode === this.mode) return;
    this.mode = mode;
    const m = this.mod, old = this.ctx;
    if (!m || !old) { this.changed(); return; }
    this.switching = true;
    this.pastDropouts += dropouts(old) ?? 0;
    try {
      const ctx = createContext(mode);
      void ctx.resume(); // now, while a click may still count as the gesture (Safari)
      m._daw_start(m.emscriptenRegisterAudioObject(ctx));
      this.ctx = ctx;
      for (let i = 0; i < 100 && !m._daw_switched() && old.state === "running"; i++) await new Promise((r) => setTimeout(r, 20));
      await old.close();
      // A suspended old context never hands over: it can't run again now, so take over.
      if (!m._daw_switched()) m._daw_force_handoff();
      this.watch.reset();
      this.logged = null;
    } finally {
      this.switching = false;
      this.changed();
    }
  }

  /**
   * Call about once a second. At Low, BACKOFF_EVENTS dropouts within
   * BACKOFF_WINDOW_MS while playing move to Safe; returns true when it did.
   * hold: true while a take is recording, so the switch waits for the take to
   * end. Dropouts while stopped are silent (a page or Togeda Bridge starting
   * up, a busy tab) and don't count.
   */
  checkDropouts(hold: boolean): boolean {
    const c = this.ctx;
    const n = c && c.state === "running" ? dropouts(c) : null;
    if (n !== null && !this.switching) {
      if (this.logged !== null && n > this.logged && this.playing()) this.heardDrops += n - this.logged;
      this.logged = n;
    }
    if (n === null || this.mode !== "low" || this.switching) return false;
    if (!this.playing()) { this.watch.skip(n); return false; }
    if (!this.watch.update(n, performance.now()) || hold) return false;
    this.backedOff = Date.now();
    void this.setMode("safe");
    return true;
  }

  // Sources by hash: the engine copy of the newest version media has.
  private sources = new Map<string, { version: number; id: number }>();
  private refused = new Set<string>(); // `hash#version` the heap had no room for; retried after a free
  private copying = new Set<string>(); // `hash#version` going into the heap a slice at a time
  private fullListeners = new Set<() => void>();
  /** Called when the engine runs out of memory for audio (once until memory is freed). */
  onMemoryFull(f: () => void): () => void { this.fullListeners.add(f); return () => this.fullListeners.delete(f); }

  /** Warped clips' renders at the project tempo (./warp.ts). */
  readonly warps = new Warps();
  /** Frees the engine's copy of a source nothing plays any more (a stale warp render). */
  private release(key: string) {
    const known = this.sources.get(key);
    if (!known || (!this.mod && !this.appOnly)) return;
    this.freeSource(known.id);
    this.sources.delete(key);
    this.refused.clear();
  }
  /** Frees an engine source; a streamed one once the streamer has stopped filling its page table. */
  private freeSource(id: number) {
    if (!this.pagedIds.delete(id)) { this.mod?._daw_source_free(id); return; }
    // Its pages leave their table at once on a drop, so it waits until the
    // snapshot the audio thread plays has moved on (a frame or two; a hidden tab's are 100 ms).
    setTimeout(() => void this.streamer.drop(id).then(() => this.mod?._daw_source_free(id)), 1000);
  }

  // Audio nothing needs, by hash: since when (N6).
  private unusedSince = new Map<string, number>();
  /**
   * Frees the audio of files no clip, Session slot or preview uses any more
   * (deleted clips, a deleted track): the engine's copy and media's (N6).
   * Waveforms stay, and undo loads the audio again from this browser's cache.
   * Waits PRUNE_AFTER_MS so undo right after a delete doesn't reload, unless
   * the engine is out of memory. True when it freed something.
   */
  prune(media: Media, needed: Set<string>, now = performance.now()): boolean {
    const urgent = this.refused.size > 0;
    let freed = false;
    for (const hash of media.files()) {
      if (needed.has(hash)) { this.unusedSince.delete(hash); continue; }
      const since = this.unusedSince.get(hash) ?? now;
      this.unusedSince.set(hash, since);
      if (!urgent && now - since < PRUNE_AFTER_MS) continue;
      this.unusedSince.delete(hash);
      this.release(hash);
      media.drop(hash);
      freed = true;
    }
    return freed;
  }

  private source(media: Media, hash: string | null): number {
    if (this.appOnly && hash) return this.appSource(media, hash);
    if (!this.mod || !hash) return -1;
    const m = media.get(hash);
    if (!m || !(m.frames > 0)) return -1;
    if (m.app) return this.standIn(hash, m.version, m.frames, m.count);
    if (m.disk) return this.paged(media, hash, m.version, m.frames, m.count);
    if (!m.channels?.length) return -1;
    const a = { version: m.version, frames: m.frames, channels: m.channels };
    const known = this.sources.get(hash);
    if (known?.version === a.version) return known.id;
    // A proxy replaced by the original: the old copy plays until the new one
    // is in (N4), and adopt() frees it.
    const old = known?.id ?? -1;
    const key = `${hash}#${a.version}`;
    if (this.refused.has(key) || this.copying.has(key)) return old;
    const id = this.mod._daw_source_new(a.frames, a.channels.length);
    if (id < 0) {
      // Near the 2 GB ceiling it is memory (ENG-69); otherwise log it, but don't blame memory.
      const heap = this.mod.HEAPU8.length;
      if (heap + a.frames * a.channels.length * 4 > 1.9 * 2 ** 30) {
        if (!this.refused.size) this.fullListeners.forEach((f) => f());
      } else console.warn("engine refused a source", hash, a.frames, a.channels.length, heap);
      this.refused.add(key);
      return old;
    }
    if (a.frames * a.channels.length > COPY_SLICE) { // a long file: copy it in slices, play it once it is in
      this.copying.add(key);
      void this.copyIn(media, hash, a, id).finally(() => this.copying.delete(key));
      return old;
    }
    const base = this.mod._daw_source_data(id) >>> 2;
    const heap = this.mod.HEAPF32; // read after the allocation: memory may have grown
    a.channels.forEach((ch, c) => heap.set(ch, base + c * a.frames));
    this.adopt(media, hash, a, id);
    return id;
  }

  /** A source in the window with no WebAssembly: only a number, which the app's engine maps to the file (sendSong). */
  private appSource(media: Media, key: string): number {
    const known = this.sources.get(key);
    if (key.startsWith("warp:")) {
      if (known) return known.id;
      const id = this.nextSource++;
      this.sources.set(key, { version: 1, id });
      return id;
    }
    const m = media.get(key);
    if (!m || !(m.frames > 0)) return -1;
    if (known?.version === m.version) return known.id;
    const id = known?.id ?? this.nextSource++;
    this.sources.set(key, { version: m.version, id });
    return id;
  }

  /**
   * A file the Togeda app made that this page has no samples of yet (media.ts takeMade, rec 1): a source with no
   * pages, so the song names it and Native plays it from the project's folder; the browser engine hears silence
   * until the page's own copy replaces it (as a proxy's original does).
   */
  private standIn(hash: string, version: number, frames: number, channels: number): number {
    const known = this.sources.get(hash);
    if (known?.version === version) return known.id;
    if (known) return known.id;
    const id = this.mod!._daw_source_paged(frames, channels);
    if (id < 0) return -1;
    this.sources.set(hash, { version, id });
    return id;
  }

  /** A long file that plays from disk: the engine reads it from the page cache the streamer fills (./streamer.ts). */
  private paged(media: Media, hash: string, version: number, frames: number, channels: number): number {
    const m = this.mod!, known = this.sources.get(hash);
    if (known?.version === version) return known.id;
    const key = `${hash}#${version}`;
    if (known && this.swapping.has(key)) return known.id;
    const disk = media.get(hash)?.disk;
    const id = disk ? m._daw_source_paged(frames, channels) : -1;
    if (id < 0) return known?.id ?? -1;
    this.streamer.grew(m.HEAPU8.buffer as SharedArrayBuffer); // the table can sit past where the worker's view ends
    this.streamer.add(id, hash, disk!, frames, channels, m._daw_source_table(id));
    this.pagedIds.add(id);
    if (!known) {
      this.sources.set(hash, { version, id });
      return id;
    }
    // A proxy replaced by the original (or a copy in memory by one on disk):
    // the old one plays on until the new one's pages where it plays are in
    // (as N4 for memory), then the next snapshot takes the new one.
    this.swapping.add(key);
    const spans = this.diskSpans.filter((sp) => sp[0] === known.id).map((sp): DiskSpan => [id, sp[1], sp[2], sp[3]]);
    const from = this.playing() ? this.position() : this.parkedAt ?? this.position();
    void Promise.race([this.streamer.want(spans, from, CUE_S, RATE, this.loopStart, true), new Promise<void>((ok) => setTimeout(ok, 1000))]).then(() => {
      this.swapping.delete(key);
      const now = this.sources.get(hash);
      if (media.get(hash)?.version !== version || !now || now.version === version) { this.freeSource(id); return; }
      this.freeSource(now.id);
      this.refused.clear();
      this.sources.set(hash, { version, id });
      media.refresh(hash); // the page publishes the project again
    });
    return known.id;
  }
  private swapping = new Set<string>(); // `hash#version` paged copies waiting for their first pages

  // Copying a long file in one go held the page up (about half a second for
  // 30 MB of WAV), so it goes in slices between frames.
  private async copyIn(media: Media, hash: string, a: { version: number; frames: number; channels: Float32Array[] }, id: number) {
    const base = this.mod!._daw_source_data(id) >>> 2;
    for (let c = 0; c < a.channels.length; c++)
      for (let f = 0; f < a.frames; f += COPY_SLICE) {
        await new Promise((ok) => setTimeout(ok));
        if (!this.mod) return;
        // Read each time: memory may have grown.
        this.mod.HEAPF32.set(a.channels[c].subarray(f, Math.min(a.frames, f + COPY_SLICE)), base + c * a.frames + f);
      }
    if (media.get(hash)?.version !== a.version || this.sources.get(hash)?.version === a.version) { this.mod?._daw_source_free(id); return; }
    this.adopt(media, hash, a, id);
  }

  // One copy of the audio: media reads the engine's from now on (and redraws).
  // Views on shared memory stay valid when the heap grows.
  private adopt(media: Media, hash: string, a: { version: number; frames: number; channels: Float32Array[] }, id: number) {
    const heap = this.mod!.HEAPF32, base = this.mod!._daw_source_data(id) >>> 2;
    const old = this.sources.get(hash);
    if (old && old.id !== id) { // the copy it replaces: freed once the audio thread moves on
      this.freeSource(old.id);
      this.refused.clear();
    }
    this.sources.set(hash, { version: a.version, id });
    media.useEngineCopy(hash, a.version, a.channels.map((_, c) => heap.subarray(base + c * a.frames, base + (c + 1) * a.frames)));
  }

  /**
   * Publishes the whole project. Cheap at MVP sizes; called once per frame at most.
   * linkOf: the bridge link a track plays through (./bridge/client.ts), or -1.
   */
  sync(model: Model, media: Media, local: LocalPlayState,
    liveVol: Map<string, number> = new Map(), livePan: Map<string, number> = new Map(),
    linkOf: (trackId: string) => number = () => -1) {
    const m = this.mod;
    if (!m && !this.appOnly) return;
    const w = model.reading(() => this.fill(m, model, media, local, (t) => dbToGain(liveVol.get(t.id) ?? t.volumeDb), livePan, linkOf, liveVol, true));
    w.master(dbToGain(liveVol.get("master") ?? model.master().volumeDb));
    const masterId = model.masterId();
    w.masterLink(masterId ? linkOf(masterId) : -1);
    // Plug-ins hear the tempo and signature where the playhead is (the tempo map changes them along the song).
    this.tempoHere(model, model.framesToTicks(this.position()));
    this.publish(m, w, 0);
  }
  /**
   * A fader (dB), pan or send (dB) being dragged, heard from the next audio
   * block without publishing the whole project again: Ardour keeps control
   * values apart from the graph, and a drag used to rebuild every clip each
   * frame. The next sync carries the value itself. False when it needs a
   * sync instead (an older engine, or a track the engine doesn't have yet).
   */
  live(id: string, what: "vol" | "pan" | { ret: string }, v: number): boolean {
    const mod = this.mod;
    if (!mod && !this.appOnly) return false;
    // The app's engine hears the drag too when it plays (./native.ts).
    const m = { _daw_live_set: (i: number, w: number, x: number) => { mod?._daw_live_set(i, w, x); this.native?.live(i, w, x); } };
    if (id === "master") {
      if (what !== "vol") return false;
      m._daw_live_set(-1, 0, dbToGain(v));
      return true;
    }
    const i = this.trackIndex.get(id);
    if (i === undefined) return false;
    if (what === "vol") m._daw_live_set(i, 0, dbToGain(v));
    else if (what === "pan") m._daw_live_set(i, 1, v);
    else {
      const r = this.returnIndex.get(what.ret);
      if (r === undefined) return false;
      m._daw_live_set(i, 2 + r, dbToGain(v));
    }
    return true;
  }
  /** Plug-ins hear the tempo and signature at tick `at` (Togeda Bridge's host tempo). */
  tempoHere(model: Model, at: number) {
    const [num, den] = model.sigAt(at);
    this.mod?._daw_set_tempo(model.bpmAt(at), num, den);
    this.native?.tempo(model.bpmAt(at), num, den);
  }
  /** The module, for the bridge client. */
  module(): DawArrange | null { return this.mod; }

  /**
   * Builds the export snapshot: shared state only (saved faders without the
   * master, shared mute, no local solo or audition, PUX-152) and returns the
   * engine for the export passes (./export.ts).
   */
  prepareExport(model: Model, media: Media, until?: number): DawArrange | null {
    const m = this.mod;
    if (!m && !this.appOnly) return null;
    // The engine turned the snapshot down: no export pass may run on whatever it held before (callers say it isn't ready).
    const w = model.reading(() => this.fill(m, model, media, { solo: new Set(), audition: null, until }, (t) => dbToGain(t.volumeDb), new Map()));
    if (this.publish(m, w, 1) < 0) return null;
    this.exportIndex = new Map(this.trackIndex);
    // The same snapshot for an export the app makes (../nativeExport.ts): its bytes, which source is which file, warped renders.
    const keys = [...this.sources.keys()];
    this.exportSnap = {
      snap: w.bytes().slice(),
      sources: [...this.sources].map(([hash, v]): [number, string] => [v.id, media.nativeHash(hash)]),
      renders: keys.filter((k) => k.startsWith("warp:")).flatMap((k) => this.warps.renderSpec(media, k) ?? []),
    };
    return m ?? appExport(model.ticksToFrames(model.songEndTick()));
  }
  /** The last prepareExport's snapshot as the app's export takes it (bridge exportRun). */
  exportSnap: { snap: Uint8Array; sources: [number, string][]; renders: RenderSpec[] } | null = null;
  trackIndexOf(trackId: string): number | undefined { return this.trackIndex.get(trackId); }
  /** Where a track is in the export snapshot: playback rebuilds trackIndex while a long export or commit runs. */
  private exportIndex = new Map<string, number>();
  exportIndexOf(trackId: string): number | undefined { return this.exportIndex.get(trackId); }

  // Live warp streams by render key (./warp.ts live), on engine slots.
  private streams = new Map<string, LiveStream>();
  private freeSlots = Array.from({ length: STREAM_SLOTS }, (_, i) => STREAM_SLOTS - 1 - i);

  /**
   * The stream a clip plays while its wanted render is made, or until the
   * stream hands back to it at a jump. null: play the render or the source.
   */
  private streamFor(m: DawArrange | null, media: Media, blob: string, ch: number, live: LiveWarp): LiveStream | null {
    if (!m) return null; // the app's engine streams a warped clip itself while its render is made
    let st = this.streams.get(live.key);
    if (st && live.ready && m._daw_stream_done(st.slot)) { this.dropStream(m, live.key); return null; }
    if (!st) {
      const audio = media.get(blob);
      if (live.ready || !audio || !this.freeSlots.length) return null;
      const source = this.source(media, blob);
      if (source < 0) return null;
      st = { slot: this.freeSlots.pop()!, core: hash32(`${live.key}#${source}#${ch}`), source, ch, points: live.points(audio.frames),
        transpose: live.transpose, formants: live.formants, ready: false, spans: [], used: false, sent: "" };
      this.streams.set(live.key, st);
    }
    if (!st.used) { st.used = true; st.spans = []; }
    st.ready = live.ready;
    return st;
  }
  private dropStream(m: DawArrange, key: string) {
    const st = this.streams.get(key);
    if (!st) return;
    m._daw_stream_clear(st.slot);
    this.freeSlots.push(st.slot);
    this.streams.delete(key);
  }
  /** After a pass: sends changed plans, clears the streams nothing played. */
  private sendStreams(m: DawArrange) {
    for (const [key, st] of this.streams) {
      if (!st.used) { this.dropStream(m, key); continue; }
      st.used = false;
      const sig = `${st.core}|${st.ready}|${st.spans.join(",")}`;
      if (sig === st.sent) continue;
      st.sent = sig;
      const n = st.points.length, k = st.spans.length;
      const ptr = m._malloc(8 * (n + k));
      m.HEAPF64.set(st.points, ptr >> 3);
      m.HEAPF64.set(st.spans, (ptr >> 3) + n);
      m._daw_stream_set(st.slot, st.source, st.ch, ptr, n / 2, st.transpose, st.formants ? 1 : 0, st.core, ptr + 8 * n, k / 3, st.ready ? 1 : 0);
      m._free(ptr);
    }
  }

  // Audio tracks, then the return tracks (ENG-24: A to D), each with the
  // tracks' sends to them and Audio To. Gains here leave out the master volume.
  // live: playback (not export), which may play live warp streams.
  /** Where each track's sound goes (its Output, its sends' returns, Main), from the last pass. */
  private into = new Map<string, string[]>();
  /** The tracks a change on these tracks is heard through: themselves and every one they play or send into, down to
   *  Main (a fader into a plug-in on a return or Main is heard through that plug-in; live edits 2). */
  downstream(tracks: Iterable<string>): Set<string> {
    const out = new Set<string>(), todo = [...tracks];
    for (let t = todo.pop(); t !== undefined; t = todo.pop()) {
      if (out.has(t)) continue;
      out.add(t);
      todo.push(...(this.into.get(t) ?? []));
    }
    return out;
  }
  /** The media store the last pass read, for render recipes (sendSong). */
  private lastMedia: Media | null = null;
  private fill(m: DawArrange | null, model: Model, media: Media, local: LocalPlayState,
    gain: (t: Track) => number, livePan: Map<string, number>, linkOf: (trackId: string) => number = () => -1,
    liveVol: Map<string, number> = new Map(), live = false): SnapshotWriter {
    const sw = this.writer;
    const tracks = model.tracks();
    const returns = model.returns();
    const clips = model.clips();
    this.trackIndex = new Map([...tracks, ...returns].map((t, i) => [t.id, i]));
    this.returnIndex = new Map(returns.map((r, i) => [r.id, i]));
    sw.begin(tracks.length + returns.length, clips.length);
    // A VCA mutes, solos and turns its tracks (Pro Tools' VCA Master); it plays nothing itself.
    const byId = new Map(tracks.map((t) => [t.id, t]));
    const vcaOf = (t: Track) => { const v = t.vcaOf ? byId.get(t.vcaOf) : undefined; return v?.vca ? v : undefined; };
    // Solo Safe: while a track (or a return) is soloed, a safe one of the same kind plays as if soloed too.
    const soloT = tracks.some((t) => !t.off && local.solo.has(t.id)), soloR = returns.some((t) => !t.off && local.solo.has(t.id));
    [...tracks, ...returns].forEach((t, i) => {
      const v = vcaOf(t);
      // An inactive track (Make Inactive) plays nothing and can't solo.
      sw.track(i, t.vca ? 0 : gain(t), livePan.get(t.id) ?? t.pan, !!(t.mute || t.off || v?.mute || local.held?.has(t.id)),
        !t.off && (local.solo.has(t.id) || (!!v && !v.off && local.solo.has(v.id)) || (!!t.safe && (t.kind === "return" ? soloR : soloT))), linkOf(t.id));
      if (v) sw.vca(i, gain(v));
    });
    returns.forEach((r, ri) => {
      sw.ret(tracks.length + ri, ri);
      tracks.forEach((t, i) => {
        const s = t.sends[r.id];
        if (s) sw.send(i, ri, dbToGain(liveVol.get(sendKey(t.id, r.id)) ?? s[0]), !!s[1]);
      });
    });
    // Automation (AUT-30): lanes in Read with points, unless I'm holding that
    // control (an override or a touch I hear live, AUT-54).
    const auto = (i: number, kind: number, node: string, target: AutoTarget, held: boolean) => {
      const l = held ? undefined : model.autoPlays(node, target);
      if (!l?.pts.length) return;
      sw.auto(i, kind, l.pts.length, (k) => [model.ticksToFrames(l.pts[k].tick), target === "vol" ? dbToPos(l.pts[k].v) : l.pts[k].v]);
    };
    [...tracks, ...returns].forEach((t, i) => {
      auto(i, 0, t.id, "vol", liveVol.has(t.id));
      auto(i, 1, t.id, "pan", livePan.has(t.id));
      const v = vcaOf(t);
      if (v) auto(i, 2, v.id, "vol", liveVol.has(v.id));
    });
    const mainId = model.masterId();
    if (mainId) auto(-1, 0, mainId, "vol", liveVol.has("master"));
    const into = new Map<string, string[]>();
    returns.forEach((r) => tracks.forEach((t) => { if (t.sends[r.id]) (into.get(t.id) ?? into.set(t.id, []).get(t.id)!).push(r.id); }));
    for (const [id, r] of model.routes(tracks, returns)) {
      const i = this.trackIndex.get(id), to = r.to === null ? undefined : this.trackIndex.get(r.to);
      if (i !== undefined && to !== undefined) sw.out(i, to);
      if (mainId || r.to !== null) (into.get(id) ?? into.set(id, []).get(id)!).push(r.to ?? mainId!);
    }
    this.into = into;

    // Spans, fades and offsets are in the clip's source frames. A warped clip
    // plays its render at the project tempo (./warp.ts), which says where in
    // it each source frame is heard (`at`); anything else plays its source.
    this.warps.begin();
    this.lastMedia = media;
    const same = (f: number) => f;
    // The 4 ms declick (PUX-69) goes only on edges that cut into the audio,
    // so a kick on the file's first sample plays and exports untouched.
    const declick = (key: string | null, offset: number, length: number): [number, number] => {
      const frames = key ? media.get(key)?.frames ?? Infinity : Infinity;
      return [offset > 0 ? DEFAULT_FADE_FRAMES : 0, offset + length < frames ? DEFAULT_FADE_FRAMES : 0];
    };
    const cuts = local.launch?.cuts;
    const envs = new Map<string, number>();
    // Clips are gathered first, so a crossfade can reach into both of its clips.
    type Part = { ti: number; a: number; len: number; src: number; fo: number; c: Clip; f: Fades; d: [number, number];
      x: number; env: (() => number) | null; st: LiveStream | null; ro: number;
      head: boolean; tail: boolean; pre: number; after: number };
    const pieces: Part[] = [];
    const spans: DiskSpan[] = [], keep = new Set<string>();
    // A MIDI clip's notes between ticks s and e, each as the engine's test tone (stage 1).
    const rate = model.rate(), fpt = model.midiFramesPerTick();
    const midiNotes = (ti: number, c: Clip, s: number, e: number) => {
      const tr = model.track(c.span.t), inst = !!tr && !!instrumentOf(tr);
      const quiet = inst ? model.quietPads(c.span.t) : null; // a kit's muted pads, or the ones a solo leaves out
      const o = c.span.o / fpt, a = o + (s - c.span.s), b = Math.min(o + c.span.n / fpt, o + (e - c.span.s));
      for (const n of playedIn(c, a, b)) {
        // Chance and velocity range (pick 27): rolled again on each play (Engine.reroll), the same within one.
        if (n.off || (n.c !== undefined && roll(this.noteSeed, n.id, n.t) >= n.c)) continue; // deactivated (pick 40), or not this time
        if (quiet?.(n.p)) continue;
        const v = n.r ? Math.max(1, n.v - Math.round(roll(this.noteSeed ^ 0x5bd1e995, n.id, n.t) * n.r)) : n.v;
        const t0 = c.span.s + Math.max(n.t, a) - o, t1 = c.span.s + Math.min(n.t + n.d, b) - o;
        const f0 = model.ticksToFrames(t0), f1 = model.ticksToFrames(t1);
        // With an instrument first on the track, its chain plays the note (note on/off); else the test tone.
        if (f1 > f0) sw.note(ti, f0, f1 - f0, 440 * Math.pow(2, (n.p - 69) / 12) / rate, 0.3 * (v / 127), n.p, v, inst);
      }
      // Controller lanes (pick 2, ccLanes.ts): only an instrument hears them, at most one change a lane every 2 ms.
      if (inst && c.cc) for (const x of ccEvents(c, a, b, (0.002 * rate) / fpt)) sw.ctrl(ti, model.ticksToFrames(c.span.s + x.t - o), x.st, x.d1, x.d2);
    };
    const push = (ti: number, c: (typeof clips)[number], s: number, e: number) => {
      if (c.mute) return; // Clip Mute: on the timeline, not heard or exported
      if (c.notes) { // a MIDI clip: its notes (an instrument's, else the test tone)
        const played = local.notesOver?.has(c.id) ? { ...c, notes: local.notesOver.get(c.id)! } : c;
        const cut = cuts?.get(c.span.t);
        if (!cut) { midiNotes(ti, played, s, e); return; }
        // Bars a launched Session clip takes over are left out, as on audio.
        const f0 = model.ticksToFrames(s), f1 = model.ticksToFrames(e);
        for (const [a, b] of uncut(f0, f1 - f0, cut)) midiNotes(ti, played, a === f0 ? s : model.framesToTicks(a), b === f1 ? e : model.framesToTicks(b));
        return;
      }
      // A Time clip's start to the frame (model.ts Clip.tf).
      const start = s === c.span.s ? model.clipFrame(c) : model.ticksToFrames(s);
      const bpm = isWarped(c) ? model.warpTempo(c, media.get(c.blob!)?.frames ?? c.span.o + c.span.n) : 0;
      const w = isWarped(c) ? this.warps.play(media, c, bpm, live ? (k) => this.source(media, k) >= 0 : undefined) : null;
      const key = w?.key ?? c.blob, played = w?.at ?? same;
      // While a warped clip's new render is made, a live stream of it plays
      // (falling back to what `w` plays), so the clip sits where the new map puts it.
      const lw = live && c.blob && isWarped(c) ? this.warps.live(c, bpm) : null;
      const st = lw ? this.streamFor(m, media, c.blob!, c.ch ?? -1, lw) : null;
      const at = st ? lw!.at : played;
      const o = c.span.o, so = o + model.ticksToSrc(c, s - c.span.s);
      const r0 = Math.round(at(so)), f0 = Math.round(played(so));
      // To the clip's end: all of its audio (a Time clip's frame isn't its tick's); a piece of it: to the tick it ends on.
      const toEnd = e >= c.span.s + model.lengthTicks(c);
      const length = Math.min(Math.round(at(o + c.span.n)) - r0, toEnd ? Infinity : model.ticksToFrames(e) - start);
      if (length <= 0) return;
      // Saved fades, measured where they sit in the render.
      const fin = c.fades ? Math.round(at(o + c.fades[0]) - at(o)) : 0;
      const fout = c.fades ? Math.round(at(o + c.span.n) - at(o + c.span.n - c.fades[1])) : 0;
      // The clip's gain line at the timeline frames its points are heard on,
      // made once and shared by the clip's pieces.
      // Pieces of one clip split apart share it (same points, same sound at the same
      // place), so the player sees them as seamless and puts no declick at the cut.
      const envKey = `${key}|${Math.round(start - at(so))}|${JSON.stringify(c.gp)}`;
      const env = () => {
        let i = envs.get(envKey);
        if (i === undefined) {
          i = sw.env(c.gp.length, (k) => [start + at(c.gp[k][0]) - at(so), c.gp[k][1]]);
          envs.set(envKey, i);
        }
        return i;
      };
      // Frames a launched Session clip takes over are left out, with declicks on the new edges.
      const keyFrames = (key && media.get(key)?.frames) || Infinity;
      for (const [a, b] of uncut(start, length, cuts?.get(c.span.t))) {
        const ro = r0 + (a - start), fo = f0 + (a - start), d = declick(key, fo, b - a);
        // The saved fades belong to the clip's own edges; a comp piece cut inside the clip takes the cut's fade there.
        const head = a === start && s === c.span.s && c.fades, tail = b === start + length && toEnd && c.fades;
        const f: Fades = [head ? fin : d[0], tail ? fout : d[1], head ? c.fades![2] : "lin", tail ? c.fades![3] : "lin"];
        // A crossfade's part before the edit, as far as the audio reaches back.
        const whole = a === start && s === c.span.s;
        const pre = whole && c.xf !== null && !st ? Math.min(fo, Math.round(at(o) - at(Math.max(0, o - c.xf)))) : 0;
        pieces.push({ ti, a, len: b - a, src: this.source(media, key), fo, c, f, d, x: 0, env: c.gp.length ? env : null, st, ro,
          head: whole, tail: b === start + length && e === c.span.s + model.lengthTicks(c) && !st, pre, after: keyFrames - (fo + b - a) });
      }
    };
    // An inactive track's clips aren't read at all (its CPU is free).
    const off = new Set(tracks.filter((t) => t.off).map((t) => t.id));
    for (const c of clips) {
      const ti = this.trackIndex.get(c.span.t);
      if (ti === undefined || c.lane || off.has(c.span.t)) continue; // lane clips play through the comp below
      push(ti, c, c.span.s, c.span.s + model.lengthTicks(c));
    }
    for (const t of tracks) {
      if (t.off) continue;
      const audition = local.audition?.track === t.id ? local.audition.lane : null;
      for (const p of model.compPieces(t, clips, audition)) push(this.trackIndex.get(t.id)!, p.clip, p.s, p.e);
    }
    // Crossfades (model.ts Clip.xf): the clip after the edit starts early by
    // the part before it and fades in over the whole crossfade; the clip
    // before plays on to the end of it, fading out. Each reaches only as far
    // as its audio does.
    const ends = new Map<string, Part>();
    for (const p of pieces) if (p.tail) ends.set(`${p.ti}:${p.a + p.len}`, p);
    for (const b of pieces) {
      if (!b.head || b.c.xf === null) continue;
      // Split pieces can be a frame apart once ticks are rounded to frames.
      const near = (d: number) => ends.get(`${b.ti}:${b.a + d}`);
      const a = near(0) ?? near(-1) ?? near(1) ?? near(-2) ?? near(2);
      const pre = a && a !== b ? Math.min(b.pre, a.len) : 0;
      const post = a && a !== b ? Math.min(b.c.fades ? b.f[0] : 0, a.after, b.len) : 0;
      if (!a || pre + post <= 0) {
        b.f[0] = Math.max(b.f[0], b.d[0]); // no clip to cross into: declick as any edit
        continue;
      }
      // Equal power, but equal gain across a cut in one recording, where both sides are the same sound and would add up louder.
      // A cut in one recording: equal gain, and the two sides lined up to the frame so
      // the blend isn't a copy one or two samples late (as model.crossfades draws it).
      // The Fades dialog can set the link (Clip.xs).
      const same = a.c.blob === b.c.blob && a.c.ch === b.c.ch && !isWarped(a.c) && !isWarped(b.c) && Math.abs(a.fo + a.len - b.fo) <= 2;
      if (same) b.fo = a.fo + a.len;
      const shape = b.c.xs ?? (same ? "lin" : "eqp");
      b.a -= pre; b.len += pre; b.fo -= pre;
      b.f[0] = pre + post; b.f[2] = shape; b.x |= 1;
      a.len += post; a.f[1] = pre + post; a.f[3] = shape; a.x |= 2;
    }
    for (const p of pieces) {
      if (local.until !== undefined) { // a tail: the clip stops at the end, with the declick of any cut
        if (p.a >= local.until) continue;
        if (p.a + p.len > local.until) { p.len = local.until - p.a; p.f[1] = Math.min(p.len, DEFAULT_FADE_FRAMES); p.f[3] = "lin"; p.x &= ~2; }
      }
      sw.clip(p.ti, p.a, p.len, p.src, p.fo, p.c.ch ?? -1, dbToGain(p.c.gainDb), p.f[0], p.f[1], shapeCode(p.f[2]), shapeCode(p.f[3]),
        p.c.ct, p.env ? p.env() : -1, p.x, p.st ? p.st.slot : -1, p.st ? p.ro : 0);
      if (this.pagedIds.has(p.src)) spans.push([p.src, p.a, p.len, p.fo]);
      if (p.st) p.st.spans.push(p.a, p.len, p.ro);
    }
    for (const p of local.launch?.pieces ?? []) {
      const ti = this.trackIndex.get(p.track);
      if (ti === undefined || off.has(p.track)) continue;
      if (p.notes) {
        // A launched MIDI clip: this pass's notes, as if a MIDI clip sat on the timeline from the piece's start.
        const s = model.framesToTicks(p.start), e = model.framesToTicks(p.start + p.length);
        const at = { id: p.id, notes: p.notes, ...(p.ml ? { ml: p.ml } : {}), span: { t: p.track, s, o: p.offset, n: (e - s) * fpt } } as unknown as Clip;
        if (e > s) midiNotes(ti, at, s, e);
        continue;
      }
      const w = isWarped(p) ? this.warps.play(media, p, model.bpmAt(model.framesToTicks(p.start))) : null;
      const key = w?.key ?? p.blob, ro = Math.round((w?.at ?? same)(p.offset));
      const d = declick(key, ro, p.length);
      if (p.blob) keep.add(p.blob);
      sw.clip(ti, p.start, p.length, this.source(media, key), ro, p.ch ?? -1, dbToGain(p.gainDb), d[0], d[1], 0, 0, p.order);
    }
    // Warped clips and Session clips play from memory: a live warp stream
    // and a launch anywhere in a file need all of it at hand.
    for (const c of clips) if (c.blob && isWarped(c)) keep.add(c.blob);
    media.keep(keep);
    if (live) { this.diskSpans = spans; this.wantPages(); } else this.exportSpans = spans;
    this.warps.end(media, (key) => this.release(key));
    if (live && m) this.sendStreams(m);
    return sw;
  }

  private writer = new SnapshotWriter();
  private loadBuf = { ptr: 0, size: 0 };
  /** Hands the written snapshot to the engine in one call (ENG-123); playback skips one that didn't change. */
  private publish(m: DawArrange | null, w: SnapshotWriter, mode: 0 | 1): number {
    const b = w.bytes();
    if (!m) { // the window with no WebAssembly: the app's engine is the only one
      if (mode === 0) { this.lastSong = b.slice(); this.sendSong(); }
      return 0;
    }
    if (this.loadBuf.size < b.length) {
      if (this.loadBuf.ptr) m._free(this.loadBuf.ptr);
      this.loadBuf.size = Math.max(b.length, 2 * this.loadBuf.size, 1 << 16);
      this.loadBuf.ptr = m._malloc(this.loadBuf.size);
    }
    m.HEAPU8.set(b, this.loadBuf.ptr);
    const r = m._daw_project_load(this.loadBuf.ptr, b.length, mode);
    if (r < 0) console.error("engine: bad snapshot");
    if (mode === 0) {
      this.lastSong = b.slice();
      this.sendSong();
    }
    return r;
  }

  // Commands take effect on the next audio quantum; until the worklet has
  // seen them, report the requested state so the UI does not flicker back.
  private cmd: { playing: boolean; from: number; quanta: number } | null = null;
  private settled(): boolean {
    if (this.cmd && this.quanta() > this.cmd.quanta + 1) this.cmd = null;
    return !this.cmd;
  }
  /** The frame the last Play or jump started from. */
  from = 0;
  play(fromFrame: number) {
    if (!this.mod && !this.native) return;
    this.from = fromFrame;
    if (this.native) { this.native.play(fromFrame); this.playedAt = performance.now(); return; }
    this.cmd = { playing: true, from: fromFrame, quanta: this.quanta() };
    this.mod!._daw_play(fromFrame);
    this.playedAt = performance.now();
    this.wantPages();
  }
  /**
   * A tab behind in the Togeda window (project tabs, Leo 2026-11-30): the sound card's clock stops for this page, so a
   * tab that can't be heard costs nothing; it runs again when the tab comes to the front. The disk pages' 50 ms
   * check waits too.
   */
  pause(on: boolean) {
    this.behind = on;
    const c = this.ctx;
    if (!c || c.state === "closed") return;
    void (on ? c.suspend() : c.resume()).catch(() => {});
  }

  /** Play (from `at`) or Stop that the Togeda app did itself on a key, in Native (./appKeys.ts). */
  appDid(playing: boolean, at: number) {
    if (!this.native) return;
    if (playing) { this.from = at; this.playedAt = performance.now(); }
    this.native.did(playing, at);
  }
  stop() {
    if (this.native) { this.native.stop(); return; }
    if (!this.mod) return;
    this.cmd = { playing: false, from: this.position(), quanta: this.quanta() };
    this.mod._daw_stop();
  }
  setLoop(on: boolean, start: number, end: number) {
    this.loopStart = on ? start : null;
    this.loopNow = [on, start, end];
    this.native?.loop(on, start, end);
    this.mod?._daw_set_loop(on ? 1 : 0, start, end);
  }
  playing(): boolean {
    if (this.native) return this.native.playing();
    return this.settled() ? !!this.mod?._daw_playing() : this.cmd!.playing;
  }
  position(): number {
    if (this.native) return this.native.position();
    return this.settled() ? this.mod?._daw_position() ?? 0 : this.cmd!.from;
  }
  quanta(): number { return this.mod?._daw_quanta() ?? 0; }
  private loudBuf = 0;
  /** Main's loudness while playing (LUFS; true peak in dBTP), -Infinity before there is any. reset: integrated and true peak start again. */
  loudness(reset = false): { momentary: number; shortTerm: number; integrated: number; truePeak: number } | null {
    const m = this.mod;
    if (this.native) return this.native.loudness(reset); // measured in the app's engine
    if (!m) return null;
    if (!this.loudBuf) this.loudBuf = m._malloc(32);
    m._daw_loudness(this.loudBuf, reset ? 1 : 0);
    const v = m.HEAPF64.subarray(this.loudBuf >> 3, (this.loudBuf >> 3) + 4);
    return { momentary: v[0], shortTerm: v[1], integrated: v[2], truePeak: v[3] };
  }
  /** Main folded to mono, for me only (a mono check). */
  setMono(on: boolean) { this.monoOn = on; this.mod?._daw_set_mono(on ? 1 : 0); this.native?.mono(on); }
  private monoOn = false;
  /** Peak since the last call, linear. null id is the master. */
  peak(trackId: string | null): number {
    if (!this.mod && !this.native) return 0; // Native's meters come from the app's engine (rec 22), even without the Wasm one
    const take = (i: number) => (this.native ? this.native.peak(i) : this.mod!._daw_take_peak(i));
    if (trackId === null) return take(-1);
    const i = this.trackIndex.get(trackId);
    return i === undefined ? 0 : take(i);
  }
}

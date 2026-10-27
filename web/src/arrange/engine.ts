// Model bridge to the Wasm engine (ENG-110): builds a playback snapshot from
// the Loro doc plus local state (solo, take audition) and publishes it to
// engine/src/arrange_main.cpp, which plays it on the Audio Worklet thread.
// Transport and loop are local commands (ENG-117). No audio in JS.

import { DEFAULT_FADE_FRAMES, isWarped, Model, sendKey, shapeCode, type Fades, type Track } from "./model";
import { Media } from "./media";
import { Warps } from "./warp";
import type { EngineHandle } from "../media/recorder";
import { uncut, type Piece } from "./launcher";
import { createContext, deviceRate, dropouts, DropoutWatch, saveMode, savedMode, type LatencyMode } from "./latency";

export type DawArrange = {
  HEAPF32: Float32Array;
  HEAPU8: Uint8Array;
  HEAPF64: Float64Array;
  _malloc(bytes: number): number;
  _free(ptr: number): void;
  _daw_project_commit_export(): void;
  _daw_export_length(): number;
  _daw_export_channels(track: number): number;
  _daw_export_begin(track: number, mode: number, masterGain: number, channels: number, measure: number, rate: number): number;
  _daw_export_render(frames: number, format: number, gain: number, out: number): number;
  _daw_export_peak(): number;
  _daw_export_overs(): number;
  _daw_export_loudness(out: number): void;
  _daw_export_end(): void;
  _daw_wav_header(channels: number, rate: number, format: number, frames: number, out: number): number;
  _daw_start(ctx: number): void;
  _daw_switched(): number;
  _daw_force_handoff(): void;
  emscriptenRegisterAudioObject(o: unknown): number;
  _daw_source_new(frames: number, channels: number): number;
  _daw_source_free(id: number): void;
  _daw_source_data(id: number): number;
  _daw_project_begin(tracks: number, clips: number): void;
  _daw_project_track(i: number, gain: number, pan: number, mute: number, solo: number, link: number): void;
  _daw_project_return(i: number, ret: number): void;
  _daw_project_send(i: number, ret: number, gain: number, pre: number): void;
  _daw_project_out(i: number, to: number): void;
  _daw_project_master(gain: number): void;
  _daw_project_master_link?(link: number): void; // optional: engine builds before master plug-ins
  _daw_project_clip(track: number, start: number, length: number, source: number, offset: number, channel: number,
    gain: number, fadeIn: number, fadeOut: number, inShape: number, outShape: number, order: number): void; // shape: 2 equal power, else a bend -1..1
  _daw_project_commit(): void;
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
};

const COPY_SLICE = 1 << 20; // samples per slice when a long file goes into the engine heap (a few ms)
export const dbToGain = (db: number) => (db <= -60 ? 0 : Math.pow(10, db / 20));

export type LocalPlayState = {
  solo: Set<string>;                              // local (PUX-121)
  audition: { track: string; lane: string } | null; // one take heard throughout
  /** Launched Session clips (./launcher.ts): their pieces, and the arrangement frames they take over per track. */
  launch?: { pieces: Piece[]; cuts: Map<string, { from: number; to: number }> };
};

export class Engine {
  private mod: DawArrange | null = null;
  private trackIndex = new Map<string, number>();
  started = false;

  async load(): Promise<void> {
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
    this.mod = await w.createDawArrange!();
  }
  get ready(): boolean { return !!this.mod; }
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
      dropouts: c ? dropouts(c) : null,
    };
  }

  /**
   * Replaces the AudioContext with one at the new buffer size. The old one
   * keeps playing until the new worklet takes over at a block boundary
   * (daw_switched), so playback goes on without a gap. A microphone opened on
   * the old context must be opened again (the caller's onChange does that).
   */
  async setMode(mode: LatencyMode): Promise<void> {
    saveMode(mode);
    if (mode === this.mode || this.switching) { this.mode = mode; return; }
    this.mode = mode;
    const m = this.mod, old = this.ctx;
    if (!m || !old) { this.changed(); return; }
    this.switching = true;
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
    } finally {
      this.switching = false;
      this.changed();
    }
  }

  /**
   * Call about once a second. At Low, BACKOFF_EVENTS dropouts within
   * BACKOFF_WINDOW_MS move to Safe; returns true when it did. hold: true
   * while a take is recording, so the switch waits for the take to end.
   */
  checkDropouts(hold: boolean): boolean {
    const c = this.ctx;
    const n = c && c.state === "running" ? dropouts(c) : null;
    if (n === null || this.mode !== "low" || this.switching) return false;
    if (!this.watch.update(n, performance.now()) || hold) return false;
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
    if (!known || !this.mod) return;
    this.mod._daw_source_free(known.id);
    this.sources.delete(key);
    this.refused.clear();
  }

  private source(media: Media, hash: string | null): number {
    if (!this.mod || !hash) return -1;
    const a = media.get(hash);
    if (!a || !(a.frames > 0) || !a.channels.length) return -1;
    const known = this.sources.get(hash);
    if (known?.version === a.version) return known.id;
    if (known) { // a proxy replaced by the original: drop the old copy
      this.mod._daw_source_free(known.id);
      this.sources.delete(hash);
      this.refused.clear();
    }
    const key = `${hash}#${a.version}`;
    if (this.refused.has(key) || this.copying.has(key)) return -1;
    const id = this.mod._daw_source_new(a.frames, a.channels.length);
    if (id < 0) {
      // Near the 2 GB ceiling it is memory (ENG-69); otherwise log it, but don't blame memory.
      const heap = this.mod.HEAPU8.length;
      if (heap + a.frames * a.channels.length * 4 > 1.9 * 2 ** 30) {
        if (!this.refused.size) this.fullListeners.forEach((f) => f());
      } else console.warn("engine refused a source", hash, a.frames, a.channels.length, heap);
      this.refused.add(key);
      return -1;
    }
    if (a.frames * a.channels.length > COPY_SLICE) { // a long file: copy it in slices, play it once it is in
      this.copying.add(key);
      void this.copyIn(media, hash, a, id).finally(() => this.copying.delete(key));
      return -1;
    }
    const base = this.mod._daw_source_data(id) >>> 2;
    const heap = this.mod.HEAPF32; // read after the allocation: memory may have grown
    a.channels.forEach((ch, c) => heap.set(ch, base + c * a.frames));
    this.adopt(media, hash, a, id);
    return id;
  }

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
    if (media.get(hash)?.version !== a.version || this.sources.has(hash)) { this.mod?._daw_source_free(id); return; }
    this.adopt(media, hash, a, id);
  }

  // One copy of the audio: media reads the engine's from now on (and redraws).
  // Views on shared memory stay valid when the heap grows.
  private adopt(media: Media, hash: string, a: { version: number; frames: number; channels: Float32Array[] }, id: number) {
    const heap = this.mod!.HEAPF32, base = this.mod!._daw_source_data(id) >>> 2;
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
    if (!m) return;
    this.fill(m, model, media, local, (t) => dbToGain(liveVol.get(t.id) ?? t.volumeDb), livePan, linkOf, liveVol);
    m._daw_project_master(dbToGain(liveVol.get("master") ?? model.master().volumeDb));
    const masterId = model.masterId();
    m._daw_project_master_link?.(masterId ? linkOf(masterId) : -1);
    const [num, den] = model.sig();
    m._daw_set_tempo(model.bpm(), num, den);
    m._daw_project_commit();
  }
  /** The module, for the bridge client. */
  module(): DawArrange | null { return this.mod; }

  /**
   * Builds the export snapshot: shared state only (saved faders without the
   * master, shared mute, no local solo or audition, PUX-152) and returns the
   * engine for the export passes (./export.ts).
   */
  prepareExport(model: Model, media: Media): DawArrange | null {
    const m = this.mod;
    if (!m) return null;
    this.fill(m, model, media, { solo: new Set(), audition: null }, (t) => dbToGain(t.volumeDb), new Map());
    m._daw_project_commit_export();
    return m;
  }
  trackIndexOf(trackId: string): number | undefined { return this.trackIndex.get(trackId); }

  // Audio tracks, then the return tracks (ENG-24: A to D), each with the
  // tracks' sends to them and Audio To. Gains here leave out the master volume.
  private fill(m: DawArrange, model: Model, media: Media, local: LocalPlayState,
    gain: (t: Track) => number, livePan: Map<string, number>, linkOf: (trackId: string) => number = () => -1,
    liveVol: Map<string, number> = new Map()) {
    const tracks = model.tracks();
    const returns = model.returns();
    const clips = model.clips();
    this.trackIndex = new Map([...tracks, ...returns].map((t, i) => [t.id, i]));
    m._daw_project_begin(tracks.length + returns.length, clips.length);
    [...tracks, ...returns].forEach((t, i) =>
      m._daw_project_track(i, gain(t), livePan.get(t.id) ?? t.pan, t.mute ? 1 : 0, local.solo.has(t.id) ? 1 : 0, linkOf(t.id)));
    returns.forEach((r, ri) => {
      m._daw_project_return(tracks.length + ri, ri);
      tracks.forEach((t, i) => {
        const s = t.sends[r.id];
        if (s) m._daw_project_send(i, ri, dbToGain(liveVol.get(sendKey(t.id, r.id)) ?? s[0]), s[1] ? 1 : 0);
      });
    });
    for (const [id, r] of model.routes(tracks, returns)) {
      const i = this.trackIndex.get(id), to = r.to === null ? undefined : this.trackIndex.get(r.to);
      if (i !== undefined && to !== undefined) m._daw_project_out(i, to);
    }

    // Spans, fades and offsets are in the clip's source frames. A warped clip
    // plays its render at the project tempo (./warp.ts): source frame f is
    // render frame f / speed, where speed is what the render was made at.
    this.warps.begin();
    // The 4 ms declick (PUX-69) goes only on edges that cut into the source,
    // so a kick on the file's first sample plays and exports untouched.
    const declick = (blob: string | null, srcOffset: number, srcLength: number): [number, number] => {
      const frames = blob ? media.get(blob)?.frames ?? Infinity : Infinity;
      return [srcOffset > 0 ? DEFAULT_FADE_FRAMES : 0, srcOffset + srcLength < frames ? DEFAULT_FADE_FRAMES : 0];
    };
    const cuts = local.launch?.cuts;
    const push = (ti: number, c: (typeof clips)[number], s: number, e: number) => {
      const start = model.ticksToFrames(s);
      const skip = model.ticksToSrc(c, s - c.span.s);
      const want = model.warpSpeed(c);
      const length = Math.min(Math.floor((c.span.n - skip) / want), model.ticksToFrames(e) - start);
      if (length <= 0) return;
      const w = isWarped(c) ? this.warps.play(media, c, want) : null;
      const key = w?.key ?? c.blob, speed = w?.speed ?? 1;
      const srcOffset = c.span.o + skip;
      // Frames a launched Session clip takes over are left out, with declicks on the new edges.
      for (const [a, b] of uncut(start, length, cuts?.get(c.span.t))) {
        const so = srcOffset + Math.round((a - start) * want), d = declick(c.blob, so, Math.round((b - a) * want));
        const head = a === start && c.fades, tail = b === start + length && c.fades;
        const f: Fades = [head ? c.fades![0] : d[0], tail ? c.fades![1] : d[1], head ? c.fades![2] : "lin", tail ? c.fades![3] : "lin"];
        m._daw_project_clip(ti, a, b - a, this.source(media, key), Math.round(so / speed), c.ch ?? -1,
          dbToGain(c.gainDb), Math.round(f[0] / want), Math.round(f[1] / want), shapeCode(f[2]), shapeCode(f[3]), c.ct);
      }
    };
    for (const c of clips) {
      const ti = this.trackIndex.get(c.span.t);
      if (ti === undefined || c.lane) continue; // lane clips play through the comp below
      push(ti, c, c.span.s, c.span.s + model.lengthTicks(c));
    }
    for (const t of tracks) {
      const audition = local.audition?.track === t.id ? local.audition.lane : null;
      for (const p of model.compPieces(t, clips, audition)) push(this.trackIndex.get(t.id)!, p.clip, p.s, p.e);
    }
    for (const p of local.launch?.pieces ?? []) {
      const ti = this.trackIndex.get(p.track);
      if (ti === undefined) continue;
      const w = isWarped(p) ? this.warps.play(media, p, p.speed) : null;
      const key = w?.key ?? p.blob, speed = w?.speed ?? 1;
      const d = declick(p.blob, p.offset, Math.round(p.length * p.speed));
      m._daw_project_clip(ti, p.start, p.length, this.source(media, key), Math.round(p.offset / speed), p.ch ?? -1, dbToGain(p.gainDb),
        Math.round(d[0] / p.speed), Math.round(d[1] / p.speed), 0, 0, p.order);
    }
    this.warps.end(media, (key) => this.release(key));
  }

  // Commands take effect on the next audio quantum; until the worklet has
  // seen them, report the requested state so the UI does not flicker back.
  private cmd: { playing: boolean; from: number; quanta: number } | null = null;
  private settled(): boolean {
    if (this.cmd && this.quanta() > this.cmd.quanta + 1) this.cmd = null;
    return !this.cmd;
  }
  play(fromFrame: number) {
    if (!this.mod) return;
    this.cmd = { playing: true, from: fromFrame, quanta: this.quanta() };
    this.mod._daw_play(fromFrame);
  }
  stop() {
    if (!this.mod) return;
    this.cmd = { playing: false, from: this.position(), quanta: this.quanta() };
    this.mod._daw_stop();
  }
  setLoop(on: boolean, start: number, end: number) { this.mod?._daw_set_loop(on ? 1 : 0, start, end); }
  playing(): boolean { return this.settled() ? !!this.mod?._daw_playing() : this.cmd!.playing; }
  position(): number { return this.settled() ? this.mod?._daw_position() ?? 0 : this.cmd!.from; }
  quanta(): number { return this.mod?._daw_quanta() ?? 0; }
  /** Peak since the last call, linear. null id is the master. */
  peak(trackId: string | null): number {
    if (!this.mod) return 0;
    if (trackId === null) return this.mod._daw_take_peak(-1);
    const i = this.trackIndex.get(trackId);
    return i === undefined ? 0 : this.mod._daw_take_peak(i);
  }
}

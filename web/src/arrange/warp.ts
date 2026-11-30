// Warped clips at the project tempo (ENG-81). A warped clip's whole source is
// rendered along its warp map (Seg. BPM and warp markers, ./warpmap.ts) at
// the project tempo in a stretch worker, then the engine plays that render
// like any other source. Renders are local: never synced or uploaded, and the
// same on every machine (fixed-seed Signalsmith Stretch), so everyone hears
// the same and export matches playback. While a new render is made (after a
// tempo change or a marker drag), the clip plays a live stream of it
// (`live`, engine/include/daw/stream.h) rendered by the engine's workers
// ahead of the playhead, so the change is heard at once (Re-Pitch and Beats
// stream with Complex as a stand-in). A new render plays only once the
// engine holds it; until then the last one plays on. The worker also finds each file's
// transients, which the Clip View draws and snaps markers to, and a song's
// beats for Auto-Warp.

import type { Warp, WarpMode } from "./model";
import type { Media } from "./media";
import { RATE } from "./media";
import { WarpMap, type WarpMarker } from "./warpmap";
import { PPQ, type TempoMap } from "./tempomap";

/** What a clip plays: the audio by key, and where in it each source frame is heard. */
export type WarpPlay = { key: string; at: (srcFrame: number) => number };
/** What a render needs from a clip (arrangement or Session). */
export type Warpable = { id: string; blob: string | null; warp: Warp | null; wb: number | null; wm?: readonly WarpMarker[] };

/**
 * The song's tempo where a warped clip plays: one tempo, or (when the tempo
 * map changes under the clip) the map, the tick its source's first frame
 * falls on (`t0`) and the tick its last does (`t1`), as Model.warpTempo gives.
 */
export type WarpTempo = number | { map: TempoMap; t0: number; t1: number };

const MODE_CODE: Record<WarpMode, number> = { complex: 0, repitch: 1, beats: 2 };
type Job = { key: string; group: string; blob: string; warp: Warp; bpm: number; map: WarpMap; curve: { map: TempoMap; t0: number; t1: number } | null };

/** FNV-1a, for short render keys. */
function hash(s: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193);
  return (h >>> 0).toString(36);
}

/** Source frame → render frame for a job: its clip beats at the song's tempo, from source frame 0. */
function placer(job: Pick<Job, "map" | "bpm" | "curve">): (f: number) => number {
  const { map, bpm, curve } = job, b0 = map.beat(0);
  if (curve) {
    // Through the tempo map: the beat's tick in the song, then that tick's frame.
    const f0 = curve.map.frameAt(curve.t0);
    return (f) => curve.map.frameAt(curve.t0 + (map.beat(f) - b0) * PPQ) - f0;
  }
  const perBeat = (RATE * 60) / bpm;
  return (f) => (map.beat(f) - b0) * perBeat;
}

/**
 * A job's map over a file of `frames`: [render frame, source frame] at its
 * ends and every marker inside it, and through a tempo map at each tempo
 * point and every half beat of a ramp.
 */
function mapPoints(job: Job, frames: number): number[] {
  const at = placer(job);
  const fs = new Set([0, ...job.map.markers.map((m) => m.f).filter((f) => f > 0 && f < frames), frames]);
  const c = job.curve;
  if (c) {
    const b0 = job.map.beat(0), src = (t: number) => Math.round(job.map.frame(b0 + (t - c.t0) / PPQ));
    for (const p of c.map.between(c.t0, c.t1)) fs.add(src(p.tick));
    const ramps = c.map.between(c.t0, Infinity).some((p) => p.ramp);
    if (ramps) for (let t = Math.ceil(c.t0 / (PPQ / 2)) * (PPQ / 2); t < c.t1; t += PPQ / 2) if (!c.map.steadyOver(t, t + PPQ / 2)) fs.add(src(t));
  }
  return [...fs].filter((f) => f >= 0 && f <= frames).sort((a, b) => a - b).flatMap((f) => [at(f), f]);
}

/** A song's beats (source frames), its tempo, which beat starts a bar, and how sure (over 2 is clear). */
export type BeatGrid = { beats: Uint32Array; bpm: number; downbeat: number; confidence: number };

/** What a live stream of a clip's wanted render needs (Complex only). */
export type LiveWarp = { key: string; at: (srcFrame: number) => number; points: (frames: number) => number[];
  transpose: number; formants: boolean; ready: boolean };

/** A fresh copy of a source's first `frames` (from memory or disk) to hand to the worker, or null when it isn't here. */
async function copyOf(media: Media, key: string, frames: number): Promise<Float32Array[] | null> {
  const a = media.get(key);
  // A file in memory may live in the engine's shared heap: copy it. One from disk is a fresh read already.
  if (a?.channels) return a.channels.map((ch) => ch.slice(0, frames));
  return media.pcm(key, 0, frames);
}

/** How a warped clip's render is made, for the app's native engine to make the same one (./native.ts). */
export type RenderSpec = { key: string; blob: string; map: number[]; mode: number; transpose: number; formants: boolean };

export class Warps {
  private ready = new Map<string, Job>();      // renders the media store holds
  private latest = new Map<string, Job>();     // per clip: its newest render, played until the wanted one is ready
  private queue: Job[] = [];
  private busy: string | null = null;
  private wanted = new Map<string, Job>();     // asked for in the current pass
  private worker: Worker | null = null;
  private idleWaiters: (() => void)[] = [];
  private failed = new Map<string, number>(); // render key → the source version it failed on
  private onsetsOf = new Map<string, Uint32Array>();
  private onsetQueue: string[] = [];
  private beatsOf = new Map<string, Promise<BeatGrid | null>>();
  private beatQueue: { blob: string; done: (g: BeatGrid | null) => void }[] = [];
  /**
   * The app finds beats and hits itself when it can (rec 11, bridge core/Analyze.h: natively from the project's
   * Audio Files, on every core); null from it, or no hook: the worker finds them here.
   */
  inApp: ((blob: string, what: "beats" | "hits") => Promise<{ at: number[]; bpm?: number; downbeat?: number; confidence?: number } | null>) | null = null;
  /**
   * The window with no WebAssembly (Leo 2026-11-30): the app's engine makes every render itself from its recipe
   * (renderSpec, bridge NativeEngine), streaming the clip meanwhile, and finds beats and hits (inApp); the page
   * renders nothing and has no stretch worker.
   */
  appOnly = false;
  /** Called when a file's transients arrive or a render fails (the Clip View redraws). */
  onChange: () => void = () => {};

  /** Call before a pass over the clips (Engine.fill). */
  begin() { this.wanted.clear(); this.fallbacks.clear(); }
  /** Renders a clip still plays while its new one is made, by clip: renders are shared by key, but each waiting clip keeps its own. */
  private fallbacks = new Map<string, string>();

  /** The render a clip wants at the song's tempo, or null when it plays its source as it is. */
  private job(c: Warpable, tempo: WarpTempo): Job | null {
    if (!c.blob || !c.warp?.on || !c.wb) return null;
    const markers = c.wm ?? [];
    const warp = c.warp.mode === "repitch" ? { ...c.warp, transpose: 0, formants: false } : c.warp;
    const curve = typeof tempo === "number" ? null : tempo, bpm = curve ? curve.map.bpmAt(curve.t0) : (tempo as number);
    if (!curve && !markers.length && Math.abs(bpm - c.wb) < 1e-9 && !warp.transpose) return null;
    const map = new WarpMap(markers, c.wb, RATE);
    // Under a changing tempo the render depends on where the clip sits: its start tick and the points it spans.
    const where = curve ? [Math.round(curve.t0 * 1000) / 1000, curve.map.between(curve.t0, curve.t1).map((p) => [p.tick - curve.t0, p.bpm, p.ramp]),
      curve.map.bpmAt(curve.t1)] : null;
    const key = `warp:${c.blob}:${hash(JSON.stringify([warp.mode, warp.transpose, warp.formants, bpm, map.sig(), ...(where ? [where] : [])]))}`;
    return { key, group: c.id, blob: c.blob, warp, bpm, map, curve };
  }

  /**
   * What clip `c` plays at the project tempo `bpm`: its render when ready
   * and `has` it (the engine holds a copy; asking starts the copy), else the
   * last render it had, else (null) its source as it is. So a long render
   * going into the engine leaves no gap.
   */
  play(media: Media, c: Warpable, bpm: WarpTempo, has: (key: string) => boolean = () => true): WarpPlay | null {
    const job = this.job(c, bpm);
    if (!job) return null;
    this.wanted.set(job.key, job);
    if (this.appOnly) { // the app makes it: its recipe is all the page keeps
      if (!media.get(job.blob)?.frames) return null;
      this.ready.set(job.key, job);
      this.latest.set(job.group, job);
      return { key: job.key, at: placer(job) };
    }
    if (this.ready.has(job.key) && media.get(job.key)) {
      if (has(job.key)) { this.latest.set(job.group, job); return { key: job.key, at: placer(job) }; }
    } else this.request(media, job);
    const last = this.latest.get(job.group);
    if (last) this.fallbacks.set(job.group, last.key);
    return last && media.get(last.key) ? { key: last.key, at: placer(last) } : null;
  }

  /**
   * Call after the pass: frees renders nothing plays any more (the engine
   * frees its copy through `release`), keeping a clip's last render while
   * its new one is on the way.
   */
  end(media: Media, release: (key: string) => void) {
    const keep = new Set([...this.wanted.keys(), ...this.fallbacks.values()]);
    for (const [g, job] of this.latest) if (!keep.has(job.key)) this.latest.delete(g);
    for (const key of this.ready.keys()) {
      if (keep.has(key)) continue;
      this.ready.delete(key);
      media.dropRender(key);
      release(key);
    }
    this.queue = this.queue.filter((j) => this.wanted.has(j.key));
  }

  /**
   * A clip's wanted render, for a live stream while it is made (and until
   * the stream hands back to it): key, placer, map, settings, and whether
   * the render is ready and playing (after `play` in the same pass). Re-Pitch
   * and Beats stream as Complex; Re-Pitch at the pitch its speed gives. null
   * with no warp.
   */
  live(c: Warpable, bpm: WarpTempo): LiveWarp | null {
    const job = this.job(c, bpm);
    if (!job || this.failed.has(job.key)) return null;
    const transpose = job.warp.mode === "repitch" ? 12 * Math.log2(job.bpm / c.wb!) : job.warp.transpose;
    return { key: job.key, at: placer(job), points: (frames) => mapPoints(job, frames),
      transpose, formants: job.warp.mode === "complex" && job.warp.formants, ready: this.latest.get(job.group)?.key === job.key };
  }

  /** A ready render's recipe: the source, the map and the settings it was made with (null: not one of these). */
  renderSpec(media: Media, key: string): RenderSpec | null {
    const job = this.ready.get(key), src = job && media.get(job.blob);
    if (!job || !src?.frames) return null;
    return { key, blob: job.blob, map: mapPoints(job, src.frames), mode: MODE_CODE[job.warp.mode], transpose: job.warp.transpose,
      formants: job.warp.formants };
  }

  /** Whether a clip's render failed (it plays its source as it is); tried again when better audio arrives. */
  failedFor(c: Warpable, bpm: WarpTempo): boolean {
    const job = this.job(c, bpm);
    return !!job && this.failed.has(job.key);
  }
  /** Whether a clip's wanted render is still on the way. */
  pending(c: Warpable, bpm: WarpTempo): boolean {
    const job = this.job(c, bpm);
    return !!job && !this.ready.has(job.key) && !this.failed.has(job.key);
  }
  /** Renders queued or running. */
  working(): boolean { return !!this.busy || this.queue.length > 0; }
  /** Resolves when nothing is queued or running (export waits for this). */
  idle(): Promise<void> {
    return this.working() ? new Promise((done) => this.idleWaiters.push(done)) : Promise.resolve();
  }

  /** A file's transients in source frames, once found (asks the worker the first time). */
  onsets(media: Media, blob: string): Uint32Array | null {
    const got = this.onsetsOf.get(blob);
    if (got) return got;
    if (!this.onsetQueue.includes(blob) && this.busy !== `onsets:${blob}` && media.get(blob)) {
      this.onsetQueue.push(blob);
      this.next(media);
    }
    return null;
  }

  /** A file's beats in 4/4 (asks the worker the first time); null when it has none. */
  beats(media: Media, blob: string): Promise<BeatGrid | null> {
    let got = this.beatsOf.get(blob);
    if (!got) {
      got = (async () => {
        if (!media.get(blob)) await media.ensure(blob);
        if (!media.get(blob)) return null;
        return new Promise<BeatGrid | null>((done) => { this.beatQueue.push({ blob, done }); this.next(media); });
      })();
      this.beatsOf.set(blob, got);
      void got.then((g) => { if (!g) this.beatsOf.delete(blob); });
    }
    return got;
  }

  private request(media: Media, job: Job) {
    const failedOn = this.failed.get(job.key);
    if (failedOn !== undefined) {
      if (failedOn === media.get(job.blob)?.version) return;
      this.failed.delete(job.key); // a proxy replaced by the original, or audio still loading then: try again
    }
    if (this.busy === job.key || this.queue.some((j) => j.key === job.key)) return;
    if (!media.get(job.blob)) { void media.ensure(job.blob); return; } // asked again once the source arrives
    this.queue.push(job);
    this.next(media);
  }

  /** What the running job does when its worker fails to load, crashes, or can't be sent to: the job ends and the queue goes on. */
  private crash: (() => void) | null = null;
  private lost(w: Worker) {
    if (this.worker !== w) return;
    this.worker = null; // the next job starts a new one
    w.terminate();
    const f = this.crash;
    this.crash = null;
    f?.();
  }
  private post(msg: object, transfer: Transferable[]) {
    let w: Worker | null = null;
    try {
      if (!this.worker) {
        const made = new Worker(new URL("./stretch-worker.ts", import.meta.url), { type: "module" });
        made.onerror = () => this.lost(made);
        this.worker = made;
      }
      w = this.worker;
      w.postMessage(msg, transfer);
    } catch {
      if (w) this.lost(w); else this.crash?.();
    }
  }

  private next(media: Media) {
    if (this.busy) return;
    // Renders first: they are what plays.
    const job = this.queue.shift();
    if (job) {
      const src = media.get(job.blob);
      if (!src?.frames) { this.next(media); return; } // asked again once the audio is in
      this.busy = job.key;
      const version = src.version;
      const N = src.frames, map = mapPoints(job, N);
      const failed = () => { this.crash = null; this.busy = null; this.failed.set(job.key, version); this.onChange(); this.next(media); };
      void copyOf(media, job.blob, N).catch(() => null).then((channels) => {
        if (!channels) { failed(); return; }
        this.crash = failed;
        this.post({ kind: "warp", key: job.key, channels, rate: RATE, map, mode: MODE_CODE[job.warp.mode], transpose: job.warp.transpose,
          formants: job.warp.formants }, channels.map((c) => c.buffer));
        if (!this.worker) return;
        this.worker.onmessage = (e: MessageEvent<{ key: string; channels: Float32Array[] | null; error?: string }>) => {
          const { key, channels: out, error } = e.data;
          this.crash = null;
          this.busy = null;
          if (out) {
            this.ready.set(key, job);
            media.putRender(key, out);
          } else {
            console.warn("warp render failed", key, error);
            this.failed.set(key, version);
            this.onChange(); // nothing else redraws on a failure: no render reaches the media store
          }
          this.next(media);
        };
      });
      return;
    }
    const blob = this.onsetQueue.shift();
    if (blob) {
      const src = media.get(blob);
      if (!src) { this.next(media); return; }
      this.busy = `onsets:${blob}`;
      const failed = () => { this.crash = null; this.busy = null; this.onsetsOf.set(blob, new Uint32Array(0)); this.onChange(); this.next(media); };
      void (this.inApp?.(blob, "hits") ?? Promise.resolve(null)).catch(() => null).then((app) => {
        if (!app) return this.appOnly ? null : copyOf(media, blob, src.frames).catch(() => null);
        this.busy = null;
        this.onsetsOf.set(blob, Uint32Array.from(app.at));
        this.onChange();
        this.next(media);
        return undefined;
      }).then((channels) => {
        if (channels === undefined) return; // the app found them
        if (!channels) { failed(); return; }
        this.crash = failed;
        this.post({ kind: "onsets", key: blob, channels, rate: RATE }, channels.map((c) => c.buffer));
        if (!this.worker) return;
        this.worker.onmessage = (e: MessageEvent<{ key: string; onsets: Uint32Array | null }>) => {
          this.crash = null;
          this.busy = null;
          this.onsetsOf.set(blob, e.data.onsets ?? new Uint32Array(0));
          this.onChange();
          this.next(media);
        };
      });
      return;
    }
    const want = this.beatQueue.shift();
    if (want) {
      const src = media.get(want.blob);
      if (!src) { want.done(null); this.next(media); return; }
      this.busy = `beats:${want.blob}`;
      const failed = () => { this.crash = null; this.busy = null; want.done(null); this.next(media); };
      void (this.inApp?.(want.blob, "beats") ?? Promise.resolve(null)).catch(() => null).then((app) => {
        if (!app) return this.appOnly ? null : copyOf(media, want.blob, src.frames).catch(() => null);
        this.busy = null;
        want.done(app.at.length ? { beats: Uint32Array.from(app.at), bpm: app.bpm ?? 0, downbeat: app.downbeat ?? 0, confidence: app.confidence ?? 0 } : null);
        this.next(media);
        return undefined;
      }).then((channels) => {
        if (channels === undefined) return; // the app found them
        if (!channels) { failed(); return; }
        this.crash = failed;
        this.post({ kind: "beats", key: want.blob, channels, rate: RATE, perBar: 4 }, channels.map((c) => c.buffer));
        if (!this.worker) return;
        this.worker.onmessage = (e: MessageEvent<BeatGrid & { key: string; beats: Uint32Array | null }>) => {
          this.crash = null;
          this.busy = null;
          const { beats, bpm, downbeat, confidence } = e.data;
          want.done(beats?.length ? { beats, bpm, downbeat, confidence } : null);
          this.next(media);
        };
      });
      return;
    }
    const w = this.idleWaiters;
    this.idleWaiters = [];
    w.forEach((f) => f());
  }
}

// Warped clips at the project tempo (ENG-81). A warped clip's whole source is
// rendered along its warp map (Seg. BPM and warp markers, ./warpmap.ts) at
// the project tempo by the app's engine (bridge NativeEngine): the page keeps only each render's recipe
// (`renderSpec`) and a key, and the engine streams the clip while its render is made. Renders are local: never
// synced or uploaded, and the same on every machine (fixed-seed Signalsmith Stretch), so everyone hears the
// same and export matches playback. The app also finds each file's transients, which the Clip View draws and
// snaps markers to, and a song's beats for Auto-Warp (`inApp`).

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

/** How a warped clip's render is made, for the app's native engine to make the same one (./native.ts). */
export type RenderSpec = { key: string; blob: string; map: number[]; mode: number; transpose: number; formants: boolean };

export class Warps {
  private ready = new Map<string, Job>();      // renders the app makes (their recipes)
  private latest = new Map<string, Job>();     // per clip: its newest render
  private wanted = new Map<string, Job>();     // asked for in the current pass
  private onsetsOf = new Map<string, Uint32Array>();
  private onsetAsked = new Set<string>();
  private beatsOf = new Map<string, Promise<BeatGrid | null>>();
  /** The app finds beats and hits (bridge core/Analyze.h: natively from the project's Audio Files, on every core). */
  inApp: ((blob: string, what: "beats" | "hits") => Promise<{ at: number[]; bpm?: number; downbeat?: number; confidence?: number } | null>) | null = null;
  /** Called when a file's transients arrive (the Clip View redraws). */
  onChange: () => void = () => {};

  /** Call before a pass over the clips (Engine.fill). */
  begin() { this.wanted.clear(); }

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
   * What clip `c` plays at the project tempo `bpm`: its render's key and where in it each source frame is heard
   * (the app makes the render from its recipe), or null (its source as it is, or the source isn't here yet).
   */
  play(media: Media, c: Warpable, bpm: WarpTempo): WarpPlay | null {
    const job = this.job(c, bpm);
    if (!job) return null;
    this.wanted.set(job.key, job);
    if (!media.get(job.blob)?.frames) return null;
    this.ready.set(job.key, job);
    this.latest.set(job.group, job);
    return { key: job.key, at: placer(job) };
  }

  /** Call after the pass: forgets renders nothing plays any more (`release` drops the engine's source for each). */
  end(release: (key: string) => void) {
    for (const [g, job] of this.latest) if (!this.wanted.has(job.key)) this.latest.delete(g);
    for (const key of this.ready.keys()) {
      if (this.wanted.has(key)) continue;
      this.ready.delete(key);
      release(key);
    }
  }

  /** A clip's wanted render: key, placer, map points and settings (Re-Pitch at the pitch its speed gives). null with no warp. */
  live(c: Warpable, bpm: WarpTempo): LiveWarp | null {
    const job = this.job(c, bpm);
    if (!job) return null;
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

  /** Whether a clip's wanted render isn't in the page's recipes yet (its source isn't here). */
  pending(c: Warpable, bpm: WarpTempo): boolean {
    const job = this.job(c, bpm);
    return !!job && !this.ready.has(job.key);
  }

  /** A file's transients in source frames, once found (asks the app the first time). */
  onsets(media: Media, blob: string): Uint32Array | null {
    const got = this.onsetsOf.get(blob);
    if (got) return got;
    if (!this.onsetAsked.has(blob) && media.get(blob)) {
      this.onsetAsked.add(blob);
      void (this.inApp?.(blob, "hits") ?? Promise.resolve(null)).catch(() => null).then((app) => {
        this.onsetsOf.set(blob, app ? Uint32Array.from(app.at) : new Uint32Array(0));
        this.onChange();
      });
    }
    return null;
  }

  /** A file's beats in 4/4 (asks the app the first time); null when it has none. */
  beats(media: Media, blob: string): Promise<BeatGrid | null> {
    let got = this.beatsOf.get(blob);
    if (!got) {
      got = (async () => {
        if (!media.get(blob)) await media.ensure(blob);
        if (!media.get(blob)) return null;
        const app = await (this.inApp?.(blob, "beats") ?? Promise.resolve(null)).catch(() => null);
        return app?.at.length ? { beats: Uint32Array.from(app.at), bpm: app.bpm ?? 0, downbeat: app.downbeat ?? 0, confidence: app.confidence ?? 0 } : null;
      })();
      this.beatsOf.set(blob, got);
      void got.then((g) => { if (!g) this.beatsOf.delete(blob); });
    }
    return got;
  }
}

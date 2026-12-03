// Launching Session clips (step 2 of the Session View, Leo 2026-10-27).
// Launches are this browser's, like play and stop (PUX-3): nothing here
// goes into the doc, only a summary goes out with presence so others see
// what I play. The engine plays one list of clips on the timeline, so a
// launched clip becomes pieces on its track's timeline, one per loop pass,
// from the launch frame on, and the track's arrangement clips are cut out
// of the frames the Session overrides (Live: "Back to Arrangement" brings
// them back). The pieces are made a minute or two ahead and made again as
// the playhead moves (horizon()), so a loop plays on for as long as the
// transport runs. All positions are transport frames.

import type { Note, Warp } from "./model";
import type { WarpMarker } from "./warpmap";

/** What a launch needs from a Session clip. o and n are source frames, len transport frames. */
export type LaunchClip = {
  id: string; blob: string | null; o: number; n: number; ch: number | null; gainDb: number;
  len: number;   // loop length in frames
  loop: boolean; // false: plays once, then the track is silent
  out: number;   // transport frames the clip's audio lasts (warped clips follow the tempo)
  srcAt: (into: number) => number; // the source frame heard `into` transport frames after the clip's start
  warp: Warp | null; wb: number | null; wm: readonly WarpMarker[];
  /** A MIDI clip's notes and loop (o, n and srcAt are then its steady MIDI_BPM source frames). */
  notes?: Note[]; ml?: [number, number];
};
type Seg = { track: string; clip: LaunchClip; anchor: number; start: number; end: number };
/** A piece of audio for the engine: a clip edge at `start`, `length` transport frames from source frame `offset`. */
export type Piece = {
  id: string; track: string; start: number; length: number; blob: string | null; offset: number; ch: number | null; gainDb: number; order: number;
  warp: Warp | null; wb: number | null; wm: readonly WarpMarker[];
  /** A MIDI piece: the notes heard from source frame `offset` on (engine.ts plays them as an arrangement MIDI clip's). */
  notes?: Note[]; ml?: [number, number];
};
export type TrackState = { playing: string | null; pending: string | null; stopping: boolean; phase: number };

const AHEAD = 90 * 48000;   // pieces are made this far ahead of the playhead...
const REMAKE = 30 * 48000;  // ...and made again when less than this is left

export class Launcher {
  private segs: Seg[] = [];
  /** Tracks whose arrangement is off, from a frame on (Infinity: until Back to Arrangement), or until `to`. */
  private over = new Map<string, { from: number; to: number }>();
  private madeTo = 0;
  /** Bumped on every change, for the UI and presence. */
  version = 0;

  /** Starts `clip` on `track` at frame `at`; what the track played stops there. */
  launch(track: string, clip: LaunchClip, at: number) {
    this.cut(track, at);
    this.segs.push({ track, clip, anchor: at, start: at, end: clip.loop ? Infinity : at + Math.min(clip.out, clip.len) });
    const o = this.over.get(track);
    if (!o || o.to !== Infinity) this.over.set(track, { from: Math.min(at, o && o.to > at ? o.from : at), to: Infinity });
    this.changed();
  }
  /** Stops what `track` plays at `at`. The track stays off the arrangement (Live). */
  stopTrack(track: string, at: number) {
    this.cut(track, at);
    this.changed();
  }
  stopAll(at: number) {
    for (const t of new Set(this.segs.map((s) => s.track))) this.cut(t, at);
    this.changed();
  }
  /** Every track plays its arrangement again from `at`. */
  backToArrangement(at: number) {
    for (const t of new Set(this.segs.map((s) => s.track))) this.cut(t, at);
    for (const [t, o] of this.over) {
      if (o.from >= at) this.over.delete(t);
      else o.to = Math.min(o.to, at);
    }
    this.changed();
  }
  /** The transport stopped: clips stop, and the tracks they took over stay off the whole arrangement until Back to Arrangement. */
  stopped() {
    this.segs = [];
    for (const [t, o] of this.over) {
      if (o.to === Infinity) this.over.set(t, { from: 0, to: Infinity });
      else this.over.delete(t);
    }
    this.changed();
  }
  /** The playhead jumped while playing: clips play on from where they were. */
  jump(from: number, to: number) {
    const d = to - from;
    if (!d) return;
    for (const s of this.segs) { s.anchor += d; s.start += d; s.end += d; }
    for (const o of this.over.values()) { o.from = Math.max(0, o.from + d); o.to += d; }
    this.changed();
  }
  /** Forgets what ended before `pos`. A track the Session took over that plays nothing now stays off its whole arrangement (Live), so the arrangement loop can run again. */
  prune(pos: number) {
    const n = this.segs.length, m = this.over.size;
    this.segs = this.segs.filter((s) => s.end > pos);
    let moved = false;
    for (const [t, o] of this.over) {
      if (o.to <= pos) this.over.delete(t);
      else if (o.to === Infinity && o.from > 0 && !this.segs.some((s) => s.track === t)) { o.from = 0; moved = true; }
    }
    if (this.segs.length !== n || this.over.size !== m || moved) this.changed();
  }

  /** True while anything is launched or a track is off the arrangement. */
  active(): boolean { return this.segs.length > 0 || this.over.size > 0; }
  /**
   * True while a launched clip plays or waits to start: the arrangement loop waits meanwhile
   * (each clip keeps its own loop). Tracks only left off the arrangement don't stop it.
   */
  playing(): boolean { return this.segs.length > 0; }
  /** True while any track is off the arrangement ("Back to Arrangement" lights up). */
  overriding(): boolean { return [...this.over.values()].some((o) => o.to === Infinity); }
  overridden(track: string): boolean { return this.over.get(track)?.to === Infinity; }
  /** Arrangement frames to leave out per track. */
  cuts(): Map<string, { from: number; to: number }> { return this.over; }

  /** What a track plays at `pos`, what waits to start, and the loop position (0..1). */
  state(track: string, pos: number): TrackState {
    let playing: Seg | null = null, pending: Seg | null = null;
    for (const s of this.segs) {
      if (s.track !== track) continue;
      if (s.start <= pos && pos < s.end) playing = s;
      else if (s.start > pos) pending = s;
    }
    const L = playing ? Math.max(1, playing.clip.len) : 1;
    return {
      playing: playing?.clip.id ?? null, pending: pending?.clip.id ?? null,
      stopping: !!playing && playing.end !== Infinity && playing.clip.loop && !pending,
      phase: playing ? (((pos - playing.anchor) % L) + L) % L / L : 0,
    };
  }
  /** Clip per track, playing or about to: what goes out with presence. */
  summary(pos: number): Record<string, string> {
    const out: Record<string, string> = {};
    for (const s of this.segs) if (s.end > pos) out[s.track] = s.clip.id;
    return out;
  }

  /** The pieces to play from `pos` on. */
  pieces(pos: number): Piece[] {
    this.madeTo = pos + AHEAD;
    const out: Piece[] = [];
    for (const s of this.segs) {
      const L = Math.max(1, s.clip.len), to = Math.min(s.end, this.madeTo);
      for (let k = Math.max(0, Math.floor((Math.max(s.start, pos) - s.anchor) / L)); s.anchor + k * L < to; k++) {
        const p0 = s.anchor + k * L;
        const ps = Math.max(p0, s.start), pe = Math.min(p0 + L, to);
        const c = s.clip, into = ps - p0, length = Math.min(pe - ps, c.out - into);
        if (length > 0) out.push({ id: c.id, track: s.track, start: ps, length, blob: c.blob, offset: c.srcAt(into), ch: c.ch, gainDb: c.gainDb, order: 0,
          warp: c.warp, wb: c.wb, wm: c.wm, ...(c.notes ? { notes: c.notes, ...(c.ml ? { ml: c.ml } : {}) } : {}) });
        if (!s.clip.loop) break;
      }
    }
    return out;
  }
  /** True when the pieces made last run out soon: publish again. */
  needsMore(pos: number): boolean { return this.segs.some((s) => s.end > pos) && this.madeTo - pos < REMAKE; }

  private cut(track: string, at: number) {
    this.segs = this.segs.filter((s) => s.track !== track || s.start < at);
    for (const s of this.segs) if (s.track === track && s.end > at) s.end = at;
  }
  private changed() { this.version++; }
}

/** Frames of the arrangement clip [start, start + length) left after the Session's cuts on its track. */
export function uncut(start: number, length: number, cut: { from: number; to: number } | undefined): [number, number][] {
  const end = start + length;
  if (!cut || cut.to <= start || cut.from >= end) return [[start, end]];
  const out: [number, number][] = [];
  if (cut.from > start) out.push([start, cut.from]);
  if (cut.to < end) out.push([cut.to, end]);
  return out;
}

/** The first frame at or after `pos` on a `q`-tick grid from the song's start (q 0: `pos` itself). */
export function boundary(pos: number, q: number, toTicks: (f: number) => number, toFrames: (t: number) => number): number {
  return q ? toFrames(Math.ceil(toTicks(pos) / q - 1e-9) * q) : pos;
}

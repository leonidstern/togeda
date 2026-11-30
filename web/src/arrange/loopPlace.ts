// Making a loop found in a recording (loops.ts) into clips: `togeda loop --pick` and the page's Find Loop (Leo
// 2026-11-30, sample cutting pick 4) both go through here, so a loop sounds the same made either way. The loop goes
// on its own track (or the one given), warped to exactly its bars at the project's tempo with a marker on each of
// its bar lines when the take drifts, repeated, each repeat crossfaded in from the take's own audio before the loop,
// or (wrap) with the take playing on past each seam into the repeat.

import type { LoopFound } from "./loops";
import { PPQ, type Clip, type Fades, type Model, type WarpMode } from "./model";

export type LoopPlace = {
  /** Where it starts (ticks); default: where it plays in the take, on the nearest bar. */
  at?: number;
  /** A track's id; default: a new track named "<clip> Loop". */
  track?: string;
  /** How many times it plays (default 4), or up to this tick. */
  times?: number;
  to?: number;
  /** The crossfade into each repeat (ms, default 15), or the take playing on past each seam over `wrap` frames (true: a beat). */
  xfMs?: number;
  wrap?: number | true;
  /** How alike the take's audio past the loop's end is to its start over n frames (-1 to 1): equal gain from 0.9. */
  alike?: (s: number, e: number, n: number) => number;
  mode?: WarpMode;
  noWarp?: boolean;
  beatsPerBar: number;
  rate: number;
};

/** Makes it; returns the first clip, its repeats and what was done in words. Throws when the track can't take it. */
export function placeLoop(m: Model, c: Clip, pick: LoopFound, o: LoopPlace): { id: string; reps: string[]; track: string; warped: boolean } {
  const RATE = o.rate;
  const [n, d] = m.sig(), barTicks = (PPQ * 4 * n) / d;
  const at = o.at ?? Math.round((c.span.s + m.srcToTicks(c, pick.s - c.span.o)) / barTicks) * barTicks;
  const t = o.track ?? m.addTrack(`${c.name} Loop`);
  if (!m.fitsAt(c.id, t, true)) throw new Error(`${m.track(t)?.name ?? "That track"} can't hold ${c.name}`);
  const id = m.copyClip(c.id, { t, s: at, o: pick.s, n: pick.e - pick.s });
  if (!id) throw new Error(`${m.track(t)?.name} is protected`);
  // No crossfade or fades carried over from the recording's clip.
  m.setFades([{ id, fades: [0, 0, "eqp", "eqp"], xf: null }]);
  m.setClip(id, { name: `${c.name} Loop` });
  // Exactly its bars at the project's tempo: Warp at its own tempo, a marker on each of its bar lines (a jam's
  // bars aren't all the same length), unless it already fits to a millisecond.
  const beats = pick.bars * n * (4 / d), proj = m.bpmAt(at);
  const fits = Math.abs((pick.e - pick.s) - (beats * 60 * RATE) / proj) < RATE * 0.001;
  let warped = false;
  if (!o.noWarp && !fits) {
    // Its tempo to the last digit (the list's is rounded): a length a part of a tick off whole bars left the first
    // repeat's start 12 frames before the loop's end, too far apart for the engine to crossfade them (Mac test 2026-11-29).
    m.setWarp(id, { on: true, mode: o.mode ?? "complex", transpose: c.warp?.transpose ?? 0, formants: !!c.warp?.formants }, (beats * 60 * RATE) / (pick.e - pick.s));
    const w0 = m.clipById(id)!, map = m.warpMap(w0);
    if (map && pick.driftMs > 1) {
      const b0 = map.beat(pick.s), per = beats / pick.bars;
      m.setWarpMarkers(id, pick.lines.map((f, k) => ({ f, b: b0 + k * per })));
    }
    warped = true;
  }
  // Repeats end to end, each crossfaded in from the audio before the loop (what the player led into it with), or
  // with wrap (rec 2) the take playing on past each seam (its ringing tail with it) into the repeat over a beat.
  // `times` counts the clip's own length (a warped length can be a part of a tick off whole bars).
  const end = o.to ?? at + (o.times ?? 4) * m.lengthTicks(m.clipById(id)!);
  const reps = m.loopClip(id, end);
  const xfMs = o.xfMs ?? 15;
  if (reps.length && o.wrap !== undefined) {
    const src = m.clipById(id)!, beat = Math.round((pick.e - pick.s) / (pick.bars * o.beatsPerBar));
    const post = Math.min(o.wrap === true ? beat : Math.round(o.wrap * m.warpSpeed(src)), Math.floor((pick.e - pick.s) / 2));
    // Equal gain when what plays on past the end is what the start plays (they add up to one), equal power when
    // it's other playing (a chord change: equal gain would dip 3 dB in the middle).
    const shape = (o.alike?.(pick.s, pick.e, post) ?? 0) >= 0.9 ? "lin" as const : "eqp" as const;
    if (post > 0) m.setFades(reps.map((r) => ({ id: r, fades: [post, 0, shape, "eqp"] as Fades, xf: 0, xs: shape })));
  } else if (reps.length && xfMs > 0) {
    const src = m.clipById(id)!, pre = Math.min(Math.round((xfMs / 1000) * RATE * m.warpSpeed(src)), pick.s, Math.floor((pick.e - pick.s) / 4));
    if (pre > 0) m.setFades(reps.map((r) => ({ id: r, fades: [0, 0, "eqp", "eqp"] as Fades, xf: pre })));
  }
  // The first starts on a 2 ms fade-in (it has no repeat before it to cross from), the last ends on a 10 ms fade-out.
  if (reps.length) { const fc = m.clipById(id)!; m.setFades([{ id, fades: [Math.min(Math.round(0.002 * RATE), Math.floor(fc.span.n / 4)), 0, "eqp", "eqp"], xf: null }]); }
  const last = reps.length ? reps[reps.length - 1] : id, lc = m.clipById(last)!;
  m.setFades([{ id: last, fades: [last === id ? Math.min(Math.round(0.002 * RATE), Math.floor(lc.span.n / 4)) : lc.fades?.[0] ?? 0, Math.min(Math.round(0.01 * RATE), Math.floor(lc.span.n / 4)), lc.fades?.[2] ?? "eqp", "eqp"], xf: lc.xf }]);
  return { id, reps, track: t, warped };
}

/** The list shown (what --pick and the page count in): each length's best by score, then the rest by score. */
export function bestLoops(loops: LoopFound[], max: number): LoopFound[] {
  const lead = [...new Set(loops.map((x) => x.bars))].map((L) => loops.find((x) => x.bars === L)!).sort((x, y) => y.score - x.score || y.bars - x.bars);
  return [...lead, ...loops.filter((x) => !lead.includes(x))].slice(0, max);
}

/** How alike two stretches of a take are (the mid of its channels), -1 to 1: wrap's equal gain or power. */
export function alikeIn(ch: Float32Array[]): (s: number, e: number, n: number) => number {
  return (s, e, n) => {
    const mid = (i: number) => ch.reduce((t, c) => t + (c[i] ?? 0), 0);
    let xy = 0, xx = 0, yy = 0;
    for (let i = 0; i < n; i++) { const x = mid(e + i), y = mid(s + i); xy += x * y; xx += x * x; yy += y * y; }
    return xy / Math.sqrt(xx * yy + 1e-20);
  };
}

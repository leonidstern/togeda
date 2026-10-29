// Quantize Audio (gap plan step 5, Pro Tools' Beat Detective and Logic's
// audio quantize): finds the hits in a range on some tracks, from one lead
// track or from all of them, and moves each onto the grid, the same cut on
// every track so a multitrack drum kit stays in phase. Slices cuts the audio
// at each hit and moves the pieces (main.tsx then calls Model.sliceAudio);
// Warp Markers (step 5c) pins each hit with a marker instead. Pure: no model,
// so scripts/quantize-test.mjs loads it on its own.

export const PPQ = 960;

export type QuantizeSettings = {
  method: "slices" | "warp";
  /** The track whose hits decide, or null for the hits of all of them. */
  lead: string | null;
  /** The grid step in ticks (a quarter is 960). */
  grid: number;
  /** 0 to 1: how far each hit moves toward its grid line. */
  strength: number;
  /** 0 to 1: how late every other grid line sits (1: a triplet feel). */
  swing: number;
  /** 0 to 1: how quiet a hit may be and still count (1: the quietest). */
  sensitivity: number;
  /** Slices: fill the gaps the moves leave and crossfade every cut. */
  fill: boolean;
  /** The crossfade at each cut, ms. */
  xfadeMs: number;
};

export const DEFAULT_QUANTIZE: QuantizeSettings = {
  method: "slices", lead: null, grid: PPQ / 4, strength: 1, swing: 0, sensitivity: 0.5, fill: true, xfadeMs: 5,
};

/** A hit found in a track's audio: where it is heard, in ticks, and how loud its attack is (dB). */
export type Hit = { track: string; tick: number; db: number };
/** A cut and where it goes. */
export type Move = { from: number; to: number };

/** How loud a hit at source frame f is: the peak of its first 10 ms, in dB. */
export function hitDb(channels: Float32Array[], f: number, rate: number): number {
  let peak = 0;
  const end = Math.min(f + Math.round(rate * 0.01), channels[0]?.length ?? 0);
  for (const ch of channels) for (let i = Math.max(0, f); i < end; i++) { const v = Math.abs(ch[i]); if (v > peak) peak = v; }
  return peak > 0 ? 20 * Math.log10(peak) : -120;
}

/**
 * The cuts: the lead track's hits (or every track's), the quiet ones left
 * out by the sensitivity (0 keeps hits within 6 dB of the loudest, 1 within
 * 48 dB), and hits closer than `merge` ticks to the one before joined into it.
 */
export function cuts(hits: Hit[], o: { lead: string | null; sensitivity: number; merge: number; s: number; e: number }): number[] {
  const mine = hits.filter((h) => (o.lead === null || h.track === o.lead) && h.tick > o.s && h.tick < o.e);
  if (!mine.length) return [];
  const loud = Math.max(...mine.map((h) => h.db)), floor = loud - 6 - 42 * Math.min(1, Math.max(0, o.sensitivity));
  const out: number[] = [];
  for (const t of mine.filter((h) => h.db >= floor).map((h) => h.tick).sort((a, b) => a - b))
    if (!out.length || t - out[out.length - 1] >= o.merge) out.push(Math.round(t));
  return out;
}

/**
 * Where a hit at tick t goes: the nearest grid line counted from its bar
 * (`barStart`), every other line late by `swing` thirds of a step, then
 * moved `strength` of the way.
 */
export function target(t: number, barStart: number, s: Pick<QuantizeSettings, "grid" | "strength" | "swing">): number {
  const g = s.grid, k0 = Math.floor((t - barStart) / g);
  const line = (k: number) => barStart + k * g + (k % 2 !== 0 ? (s.swing * g) / 3 : 0);
  let best = line(k0);
  for (const k of [k0 - 1, k0 + 1]) if (Math.abs(line(k) - t) < Math.abs(best - t)) best = line(k);
  return Math.round(t + (best - t) * Math.min(1, Math.max(0, s.strength)));
}

/**
 * The moves for a range: each cut and where it goes, in order. A cut whose
 * target would land on or before the one before it is left out, so pieces
 * never swap places.
 */
export function moves(points: number[], barStart: (t: number) => number, s: Pick<QuantizeSettings, "grid" | "strength" | "swing">): Move[] {
  const out: Move[] = [];
  for (const p of points) {
    const to = target(p, barStart(p), s);
    if (out.length && to <= out[out.length - 1].to) continue;
    out.push({ from: p, to });
  }
  return out;
}

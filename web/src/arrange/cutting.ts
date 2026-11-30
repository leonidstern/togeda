// Sample cutting shared by the page and `togeda` (Leo 2026-11-30, "do recs" 1-3
// on the sample cutting page): Separate Clip at Transients and on Grid (Pro
// Tools' Edit › Separate Clip), hits you add and remove before cutting, and the
// pieces of Reverse and Normalize the command line runs too. Pure: it reads a
// model it is given and returns pieces; the caller writes them (Model.cutInto).

import { gainLineDb, type Clip, type GainPt, type Model } from "./model";
import type { WarpMarker } from "./warpmap";

/** Cuts closer than this to a clip's edge or to each other are left out: 10 ms at 48 kHz. */
export const MIN_PIECE = 480;
/** A cut sits this far ahead of its hit, so no attack is cut into (as Quantize Audio's slices). */
export const PRE_HIT = 96; // 2 ms

/**
 * Hits you fixed by hand (Beat Detective's Edit): `remove` takes out the found
 * hits within `tol` ticks of each, `add` puts hits in. Sorted, no two within tol.
 */
export type HitEdits = { add: number[]; remove: number[] };
export function editHits(found: number[], edits: HitEdits | null, tol: number): number[] {
  if (!edits || (!edits.add.length && !edits.remove.length)) return found;
  const kept = found.filter((t) => !edits.remove.some((r) => Math.abs(r - t) <= tol));
  const out: number[] = [];
  for (const t of [...kept, ...edits.add].sort((a, b) => a - b)) if (!out.length || t - out[out.length - 1] > tol) out.push(Math.round(t));
  return out;
}

/** Grid lines from s to e (both edges in), counted from each bar's start: Separate Clip on Grid. `step` in ticks. */
export function gridLines(s: number, e: number, step: number, bar: { barStart(t: number): number; ticksPerBarAt(t: number): number }): number[] {
  const out: number[] = [];
  if (!(step > 0) || e <= s) return out;
  for (let b = bar.barStart(Math.max(0, s)); b <= e; ) {
    const tpb = bar.ticksPerBarAt(b);
    for (let t = b; t < b + tpb - 0.5 && t <= e; t += step) if (t >= s) out.push(Math.round(t));
    if (!(tpb > 0)) break;
    b += tpb;
  }
  return out;
}

/**
 * The pieces each clip becomes when cut at these ticks (each track's own list),
 * in source frames for Model.cutInto: everything kept, only cut. A range limits
 * the cuts to it. A cut under MIN_PIECE from an edge or the cut before is left out.
 */
export function piecesAt(model: Model, clips: Clip[], at: (c: Clip) => number[], range?: { s: number; e: number }): Map<string, [number, number][]> {
  const out = new Map<string, [number, number][]>();
  for (const c of clips) {
    if (!c.blob || c.notes) continue;
    const o = c.span.o, end = o + c.span.n, c0 = c.span.s, c1 = c0 + model.lengthTicks(c);
    const lo = Math.max(c0, range?.s ?? -Infinity), hi = Math.min(c1, range?.e ?? Infinity);
    const frames: number[] = [];
    for (const t of at(c)) {
      if (t < lo || t > hi) continue; // a cut on a clip's own edge goes by MIN_PIECE
      const f = Math.round(o + model.ticksToSrc(c, t - c0));
      if (f - o < MIN_PIECE || end - f < MIN_PIECE || (frames.length && f - frames[frames.length - 1] < MIN_PIECE)) continue;
      frames.push(f);
    }
    if (!frames.length) continue;
    const ps: [number, number][] = [];
    let a = o;
    for (const f of frames) { ps.push([a, f]); a = f; }
    ps.push([a, end]);
    out.set(c.id, ps);
  }
  return out;
}

/**
 * Where a reversed clip plays from (Reverse): the clip's audio between source frames lo and hi
 * written backwards as a new file, so a place f in the old file is at hi - f in the new one.
 */
export function reversedPlace(c: Pick<Clip, "span" | "gp" | "wm">, lo: number, hi: number): { o: number; gp: GainPt[]; wm: WarpMarker[] } {
  const at = (f: number) => hi - f;
  const gp = c.gp.filter(([f]) => f >= lo && f <= hi).map(([f, db]): GainPt => [at(f), db]).sort((a, b) => a[0] - b[0]);
  const inside = c.wm.filter((w) => w.f >= lo && w.f <= hi);
  const k = inside.length ? inside[0].b + inside[inside.length - 1].b : 0;
  const wm = inside.map((w) => ({ f: at(w.f), b: k - w.b })).sort((a, b) => a.f - b.f);
  return { o: at(c.span.o + c.span.n), gp, wm };
}

/** A clip's peak in dB with its gain line but without its Gain (what Normalize sets), over the part it plays. -Infinity when silent. */
export function peakDb(chans: Float32Array[], c: Pick<Clip, "span" | "gp">): number {
  const line = { gainDb: 0, gp: c.gp };
  let peak = 0;
  const end = Math.min(c.span.o + c.span.n, chans[0]?.length ?? 0);
  for (let f0 = Math.max(0, c.span.o); f0 < end; f0 += 256) { // the line in dB per 256 frames, the louder end
    const f1 = Math.min(end, f0 + 256);
    let m = 0;
    for (const ch of chans) for (let f = f0; f < f1; f++) { const v = Math.abs(ch[f]); if (v > m) m = v; }
    if (!m) continue;
    const g = c.gp.length ? 10 ** (Math.max(gainLineDb(line, f0), gainLineDb(line, f1)) / 20) : 1;
    if (m * g > peak) peak = m * g;
  }
  return peak > 0 ? 20 * Math.log10(peak) : -Infinity;
}

/** Normalize's gains: each clip to the peak, or the loudest of them and the rest keep their balance. Clamped to -60..+36 dB. */
export function normalGains(clips: Pick<Clip, "gainDb">[], peaks: number[], target: number, each: boolean): number[] {
  const clamp = (db: number) => Math.round(Math.max(-60, Math.min(36, db)) * 10) / 10;
  const loud = Math.max(...peaks.map((p, i) => p + clips[i].gainDb));
  return clips.map((c, i) => (!Number.isFinite(peaks[i]) || !Number.isFinite(loud) ? c.gainDb : clamp(each ? target - peaks[i] : c.gainDb + target - loud)));
}

// Waveform levels for the arrangement canvas, like REAPER's peak mipmaps:
// the loudest sample and the sum of squares per bin, at bins of `per` frames
// and at every 4x coarser size above. A column of any width then reads a
// handful of values instead of every bin or sample under it, so building a
// waveform costs what the screen costs, not what the audio costs.

/** Bins of `per`, `per`×4, `per`×16… frames. `sq` is null until the samples have been read (peaks only). */
export type Levels = { per: number; peak: Float32Array[]; sq: Float32Array[] | null; channels: number };

const FACTOR = 4;
/** Frames per finest bin when built from samples. */
export const LEVEL_FRAMES = 64;

/** The coarser levels over `base` (max of four, or sum of four). */
function pyramid(base: Float32Array, sum: boolean): Float32Array[] {
  const out = [base];
  for (let a = base; a.length > 1;) {
    const b = new Float32Array(Math.ceil(a.length / FACTOR));
    for (let j = 0; j < b.length; j++) {
      let v = sum ? 0 : a[j * FACTOR];
      for (let i = j * FACTOR + (sum ? 0 : 1); i < Math.min(a.length, (j + 1) * FACTOR); i++) v = sum ? v + a[i] : Math.max(v, a[i]);
      b[j] = v;
    }
    out.push(b);
    a = b;
  }
  return out;
}

/** Levels from an overview alone (before the samples arrive): peaks, no loudness. */
export function fromPeaks(peaks: Float32Array, per: number): Levels {
  return { per, peak: pyramid(peaks, false), sq: null, channels: 1 };
}

/**
 * Levels from the samples, a slice at a time so a long file never holds up
 * the page (the loudness used to be made the same way, makeRms).
 */
export function fromPcm(pcm: Float32Array[]): Promise<Levels> {
  return fromReads(pcm[0].length, pcm.length, async (start, n) => pcm.map((ch) => ch.subarray(start, start + n))) as Promise<Levels>;
}

/**
 * The same from reads of `frames` in slices (a file that plays from disk:
 * only a slice is ever held). Null when a read fails.
 */
export async function fromReads(n: number, channels: number, read: (start: number, frames: number) => Promise<Float32Array[] | null>): Promise<Levels | null> {
  const bins = Math.ceil(n / LEVEL_FRAMES);
  const peak = new Float32Array(bins), sq = new Float32Array(bins);
  const STEP = 1 << 20; // frames per slice, a couple of ms
  for (let start = 0; start < bins;) {
    const end = Math.min(bins, start + STEP / LEVEL_FRAMES), f0 = start * LEVEL_FRAMES;
    const part = await read(f0, Math.min(n, end * LEVEL_FRAMES) - f0);
    if (!part) return null;
    for (const ch of part)
      for (let i = start; i < end; i++) {
        let m = peak[i], s = 0;
        for (let f = i * LEVEL_FRAMES - f0, e = Math.min(ch.length, f + LEVEL_FRAMES); f < e; f++) { const v = ch[f]; s += v * v; if (v > m) m = v; else if (-v > m) m = -v; }
        peak[i] = m;
        sq[i] += s;
      }
    start = end;
    if (start < bins) await new Promise((ok) => setTimeout(ok));
  }
  return { per: LEVEL_FRAMES, peak: pyramid(peak, false), sq: pyramid(sq, true), channels };
}

/** The largest of bins [i0, i1) of level 0, climbing to coarser levels for the middle. */
function binMax(levels: Float32Array[], i0: number, i1: number): number {
  let m = 0;
  for (let k = 0; i0 < i1; k++) {
    const a = levels[k];
    if (i1 - i0 <= 2 * FACTOR || k === levels.length - 1) {
      for (let i = i0; i < i1 && i < a.length; i++) if (a[i] > m) m = a[i];
      return m;
    }
    while (i0 % FACTOR && i0 < i1) { if (a[i0] > m) m = a[i0]; i0++; }
    while (i1 % FACTOR && i1 > i0) { i1--; if (i1 < a.length && a[i1] > m) m = a[i1]; }
    i0 /= FACTOR; i1 /= FACTOR;
  }
  return m;
}

/** The sum of bins [i0, i1) of level 0, the same way. */
function binSum(levels: Float32Array[], i0: number, i1: number): number {
  let s = 0;
  for (let k = 0; i0 < i1; k++) {
    const a = levels[k];
    if (i1 - i0 <= 2 * FACTOR || k === levels.length - 1) {
      for (let i = i0; i < i1 && i < a.length; i++) s += a[i];
      return s;
    }
    while (i0 % FACTOR && i0 < i1) s += a[i0++];
    while (i1 % FACTOR && i1 > i0) { i1--; if (i1 < a.length) s += a[i1]; }
    i0 /= FACTOR; i1 /= FACTOR;
  }
  return s;
}

/**
 * The loudest |sample| in frames [f0, f1). With the samples it is exact: the
 * ends that don't fill a bin are read from them, so a column never borrows
 * its neighbour's peak. From an overview alone, every bin it touches counts.
 */
export function peakIn(l: Levels, pcm: Float32Array[] | null, f0: number, f1: number): number {
  const a = Math.max(0, Math.floor(f0)), b = Math.max(Math.floor(f1), Math.floor(f0) + 1);
  if (!pcm) return binMax(l.peak, Math.floor(a / l.per), Math.max(Math.floor(a / l.per) + 1, Math.ceil(b / l.per)));
  const n = pcm[0].length, per = l.per, e = Math.min(b, n);
  const i0 = Math.ceil(a / per), i1 = Math.floor(e / per);
  let m = 0;
  const raw = (from: number, to: number) => { for (const ch of pcm) for (let f = from; f < to; f++) { const v = Math.abs(ch[f]); if (v > m) m = v; } };
  if (i0 >= i1) { raw(a, e); return m; }
  raw(a, i0 * per);
  raw(i1 * per, e);
  const bm = binMax(l.peak, i0, i1);
  return bm > m ? bm : m;
}

/**
 * The loudness (RMS) over frames [f0, f1), never over less than `min` frames
 * (over a few samples it would be the peak): a shorter column takes the
 * `min`-sized bin it starts in. Null without the samples.
 */
export function rmsIn(l: Levels, f0: number, f1: number, min: number): number | null {
  if (!l.sq) return null;
  const per = l.per;
  let i0: number, i1: number;
  if (f1 - f0 < min) {
    const k = Math.max(1, Math.round(min / per));
    i0 = Math.floor(Math.max(0, f0) / (per * k)) * k; i1 = i0 + k;
  } else {
    i0 = Math.floor(Math.max(0, f0) / per); i1 = Math.max(i0 + 1, Math.ceil(f1 / per));
  }
  const total = l.sq[0].length;
  if (i0 >= total) return 0;
  i1 = Math.min(i1, total);
  return Math.sqrt(binSum(l.sq, i0, i1) / ((i1 - i0) * per * l.channels));
}

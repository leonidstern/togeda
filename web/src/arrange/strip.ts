// Strip Silence (Pro Tools' Strip Silence, Leo's pick 2, 2026-10-28): finds
// the loud stretches of a clip's audio from its level, for the live preview
// on the timeline and for Strip and Separate (main.tsx). Pure: levels in,
// stretches of source frames out.

/** Threshold in dBFS; the rest in ms. */
export type StripSettings = {
  /** Audio under this level counts as silence. */
  db: number;
  /** A quiet stretch shorter than this stays (Pro Tools' Minimum Strip Duration). */
  silence: number;
  /** A loud stretch shorter than this goes (a click, a breath). */
  clip: number;
  /** Kept before each loud stretch, so its attack stays (Clip Start Pad). */
  pre: number;
  /** Kept after it, so its tail rings out (Clip End Pad). */
  post: number;
};
export const STRIP_DEFAULTS: StripSettings = { db: -48, silence: 250, clip: 50, pre: 10, post: 80 };

/** Frames per level value made from the audio itself (under 3 ms at 48 kHz). */
export const STRIP_BLOCK = 128;

/** The loudest sample (|x|) of every STRIP_BLOCK frames: of channel `ch`, or of all channels when null. */
export function levels(channels: Float32Array[], ch: number | null): Float32Array {
  const use = ch !== null && channels[ch] ? [channels[ch]] : channels;
  const frames = use[0]?.length ?? 0;
  const out = new Float32Array(Math.ceil(frames / STRIP_BLOCK));
  for (const x of use) {
    for (let b = 0; b < out.length; b++) {
      let m = out[b];
      for (let i = b * STRIP_BLOCK, end = Math.min(frames, i + STRIP_BLOCK); i < end; i++) {
        const v = x[i] < 0 ? -x[i] : x[i];
        if (v > m) m = v;
      }
      out[b] = m;
    }
  }
  return out;
}

/**
 * The stretches of [from, to) (source frames) to keep: louder than the
 * threshold after the clip's gain, quiet gaps shorter than the minimum joined
 * up, loud bits shorter than the minimum dropped, then the pads added.
 * `lv` holds one level per `block` frames from frame 0.
 */
export function loudParts(lv: Float32Array, block: number, from: number, to: number, s: StripSettings, rate: number, gainDb = 0): [number, number][] {
  const ms = (v: number) => Math.max(0, (v / 1000) * rate);
  const thr = Math.pow(10, (s.db - gainDb) / 20);
  const runs: [number, number][] = [];
  const b0 = Math.max(0, Math.floor(from / block)), b1 = Math.min(lv.length, Math.ceil(to / block));
  for (let b = b0; b < b1; b++) {
    if (lv[b] < thr) continue;
    const a = Math.max(from, b * block), e = Math.min(to, (b + 1) * block);
    const last = runs.at(-1);
    if (last && last[1] >= a) last[1] = e; else runs.push([a, e]);
  }
  const joined: [number, number][] = [];
  for (const r of runs) {
    const last = joined.at(-1);
    if (last && r[0] - last[1] < ms(s.silence)) last[1] = r[1]; else joined.push([r[0], r[1]]);
  }
  const out: [number, number][] = [];
  for (const [a, e] of joined) {
    if (e - a < ms(s.clip)) continue;
    const pa = Math.max(from, Math.round(a - ms(s.pre))), pe = Math.min(to, Math.round(e + ms(s.post)));
    const last = out.at(-1);
    if (last && last[1] >= pa) last[1] = Math.max(last[1], pe); else out.push([pa, pe]);
  }
  return out;
}

/** Separate: [from, to) cut at every edge of the kept stretches, nothing taken out. */
export function separateParts(keep: [number, number][], from: number, to: number): [number, number][] {
  const cuts = [...new Set([from, ...keep.flat(), to])].filter((f) => f >= from && f <= to).sort((a, b) => a - b);
  return cuts.slice(1).map((e, i) => [cuts[i], e] as [number, number]).filter(([a, e]) => e > a);
}

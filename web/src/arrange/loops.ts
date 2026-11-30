// Loops from a recording (Leo 2026-11-29, "yes" to a command that makes a clean loop from a long jam): where
// each bar really starts, the 1, 2, 4 and 8 bar loops in it ranked, and how clean each one's seam is. Pure: the
// audio, its bars and hits in, the candidates out, so `togeda loop` (web/scripts/headless) and the page can both
// use it. The bars come from the beat finder (togeda-render music `barStarts`, the page's Warps.beats), the hits
// from findOnsets (Quantize Audio's).
//
// A loop from bar s to bar e plays e → s at its seam. It sounds seamless when what it plays after the seam (the
// audio at s) is what the recording played after e, and what leads into the seam (the end of bar e - 1) is like
// what led into s. So each seam is judged by comparing the recording's own audio around both bar lines:
//   cut tail   sound still ringing at e that the start doesn't have (a cut-off reverb, a held chord), in dB
//   carry-in   sound at s left over from before it (a tail without its cause), in dB
//   level      the end against what leads into s in the take, K weighted, over 200 ms, a beat and 1 s, in dB
//   tone       their spectra apart, in dB a band
//   click      the jump between the last sample and the first, against the audio's own steps there
// and, over the loop, how steady the tempo is (drift) and how much the next loop's length sounds like it (repeats,
// a phrase the player came back to).

/** Bumped when what findLoops finds changes, or what togeda-render music gives it (togeda keeps each file's loops by it;
 * 7: the tempo per stretch; 8: the seam's level heard at three lengths, its harmony, round 2's tempo; 10: tonal from 1.6; 11: chroma of the tonal part only). */
export const LOOPS_VERSION = 11;
/** Loop lengths tried, in bars (rec 6: jams run in 3, 6 and 12 bar phrases too). */
export const LENGTHS = [1, 2, 3, 4, 6, 8, 12, 16];
/** Bands for tone and tails: edges in Hz. */
const BANDS = [30, 60, 120, 250, 500, 1000, 2000, 4000, 8000, 16000];
const N = 2048;

export type LoopInput = {
  /** The audio, a channel each, at `rate`. */
  ch: Float32Array[];
  rate: number;
  /** The first frame of each bar, in order (the beat finder's bars). */
  bars: number[];
  /** Every beat (the beat finder's, togeda-render music `beatStarts`) and which starts bar 1: then the bars are
   * made here, `beatsPerBar` to a bar, with beat 1 chosen again by where the changes land; `bars` is the fallback. */
  beats?: number[];
  downbeat?: number;
  /** Hits (attack frames, findOnsets), in order; snaps the bar lines onto them. */
  onsets?: number[];
  beatsPerBar?: number;
  /** Only loops inside these frames (a clip's span). */
  from?: number;
  to?: number;
  /** Loop lengths in bars. */
  lengths?: number[];
  /** Where sections start (frames): a phrase starts there, and a loop shouldn't cross one. */
  sections?: number[];
  /** Crossfade the seam will get (ms): a click under it doesn't count. */
  xfMs?: number;
};

export type Seam = { cutTailDb: number; carryInDb: number; levelDb: number; toneDb: number; clickDb: number };
export type LoopFound = {
  /** Its first bar (index into the input's bars) and its length in bars. */
  bar: number; bars: number;
  /** Source frames: the loop is [s, e). */
  s: number; e: number;
  /** Its bar lines as snapped, s first and e last. */
  lines: number[];
  /** Its own tempo (its length over its beats). */
  bpm: number;
  /** 0-100, higher is cleaner. */
  score: number;
  seam: Seam;
  /** 0-1: how much the loop's length after it (or before) sounds like it. */
  repeats: number;
  /** The largest bar length off the loop's mean, in ms. */
  driftMs: number;
  /** The first bar's chord against the bar the take played after the loop's end (0-1; 1 when unpitched). */
  chordMatch: number;
  /** The harmony around the seam against the take's own there (0-1, cosine over 12 beats each side; 1 without harmony). */
  seamHarmony: number;
  /** The seam's waveforms alike after the end was moved (by `shift` frames) to line them up, -1 to 1. */
  match: number;
  shift: number;
  /** Its bar lines that landed on a hit. */
  onHits: number;
  /** Plain words for what's wrong ("cuts a tail 4.1 dB", "crosses a section"). */
  notes: string[];
  /** The first bars of the same loop played again elsewhere in the take (as alike as `ALIKE`), each left out of the list. */
  also?: number[];
};

/** How alike (0-1) two places of one length must sound to count as the same loop played again (Leo 2026-11-30, "wont be spammy?"). */
export const ALIKE = 0.8;

// The FFT's tables per size (bit reversal, twiddles), made once.
const tables = new Map<number, { rev: Uint32Array; cos: Float64Array; sin: Float64Array }>();
function fftTables(n: number) {
  let t = tables.get(n);
  if (!t) {
    const rev = new Uint32Array(n);
    for (let i = 0, j = 0; i < n; i++) { rev[i] = j; let bit = n >> 1; for (; j & bit; bit >>= 1) j ^= bit; j ^= bit; }
    const cos = new Float64Array(n / 2), sin = new Float64Array(n / 2);
    for (let k = 0; k < n / 2; k++) { cos[k] = Math.cos((-2 * Math.PI * k) / n); sin[k] = Math.sin((-2 * Math.PI * k) / n); }
    tables.set(n, t = { rev, cos, sin });
  }
  return t;
}

/** In-place radix-2 FFT (the length a power of 2); drumSort.ts uses it too. */
export function fft(re: Float64Array, im: Float64Array) {
  const n = re.length, { rev, cos, sin } = fftTables(n);
  for (let i = 0; i < n; i++) { const j = rev[i]; if (i < j) { let t = re[i]; re[i] = re[j]; re[j] = t; t = im[i]; im[i] = im[j]; im[j] = t; } }
  for (let len = 2; len <= n; len <<= 1) {
    const half = len >> 1, step = n / len;
    for (let i = 0; i < n; i += len) {
      for (let k = 0; k < half; k++) {
        const p = i + k, q = p + half, cr = cos[k * step], ci = sin[k * step];
        const xr = re[q] * cr - im[q] * ci, xi = re[q] * ci + im[q] * cr;
        re[q] = re[p] - xr; im[q] = im[p] - xi; re[p] += xr; im[p] += xi;
      }
    }
  }
}

const hann = (() => { const w = new Float64Array(N); for (let i = 0; i < N; i++) w[i] = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (N - 1)); return w; })();
/** Each FFT bin's band (-1 outside them), per rate. */
const bandsAt = new Map<number, Int8Array>();
function binBands(rate: number): Int8Array {
  let t = bandsAt.get(rate);
  if (!t) {
    t = new Int8Array(N / 2).fill(-1);
    for (let k = 1; k < N / 2; k++) {
      const f = (k * rate) / N;
      if (f < BANDS[0] || f >= BANDS[BANDS.length - 1]) continue;
      let band = 0;
      while (f >= BANDS[band + 1]) band++;
      t[k] = band;
    }
    bandsAt.set(rate, t);
  }
  return t;
}
const fre = new Float64Array(N), fim = new Float64Array(N);

/**
 * Mean power in each band over [a, b) of the mid channel: FFT frames of 2048 every `hop` (1024: half overlapped;
 * a whole bar's summary samples it sparser), one frame when shorter.
 */
function bandPower(mid: Float32Array, a: number, b: number, rate: number, hop = N / 2): Float64Array {
  const out = new Float64Array(BANDS.length - 1), bins = binBands(rate);
  a = Math.max(0, Math.floor(a)); b = Math.min(mid.length, Math.floor(b));
  if (b - a < 64) return out;
  hop = Math.max(1, Math.round(hop));
  let frames = 0;
  for (let at = a; ; at += hop) {
    const len = Math.min(N, b - at);
    if (len < 64 || (frames && len < N / 2)) break;
    fre.fill(0); fim.fill(0);
    // A short window is windowed by its own length's Hann.
    if (len === N) for (let i = 0; i < N; i++) fre[i] = mid[at + i] * hann[i];
    else for (let i = 0; i < len; i++) fre[i] = mid[at + i] * (0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (len - 1)));
    fft(fre, fim);
    for (let k = 1; k < N / 2; k++) { const band = bins[k]; if (band >= 0) out[band] += fre[k] * fre[k] + fim[k] * fim[k]; }
    frames++;
    if (len < N) break;
  }
  for (let i = 0; i < out.length; i++) out[i] /= Math.max(1, frames);
  return out;
}

// Chroma: the 12 pitch classes' energy, 110 Hz to 2 kHz, from one 8192-point frame (5.9 Hz a bin).
const CN = 8192;
const chromaBins = new Map<number, Int8Array>();
const cre = new Float64Array(CN), cim = new Float64Array(CN), mag = new Float64Array(CN / 2);
const chann = (() => { const w = new Float64Array(CN); for (let i = 0; i < CN; i++) w[i] = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (CN - 1)); return w; })();
function chromaAt(mid: Float32Array, center: number, rate: number): Float64Array {
  let bins = chromaBins.get(rate);
  if (!bins) {
    bins = new Int8Array(CN / 2).fill(-1);
    for (let k = 1; k < CN / 2; k++) { const f = (k * rate) / CN; if (f >= 110 && f <= 2000) bins[k] = ((Math.round(12 * Math.log2(f / 440) + 69) % 12) + 12) % 12; }
    chromaBins.set(rate, bins);
  }
  const out = new Float64Array(12), a = Math.round(center - CN / 2);
  for (let i = 0; i < CN; i++) { const f = a + i; cre[i] = f >= 0 && f < mid.length ? mid[f] * chann[i] : 0; cim[i] = 0; }
  fft(cre, cim);
  // The tonal part only (Leo 2026-11-30, "recs" 4 on the Demucs page: hits and tones apart): a hit spreads over
  // every frequency, so each bin keeps only what it has over the median of the 17 bins around it (the percussive
  // estimate of harmonic-percussive separation, across frequency), and drums no longer smear the chord.
  const lo = Math.floor((110 * CN) / rate) - 8, hi = Math.ceil((2000 * CN) / rate) + 8;
  for (let k = Math.max(1, lo); k <= Math.min(CN / 2 - 1, hi); k++) mag[k] = Math.sqrt(cre[k] * cre[k] + cim[k] * cim[k]);
  const win: number[] = [];
  for (let k = 1; k < CN / 2; k++) {
    const c = bins[k];
    if (c < 0) continue;
    win.length = 0;
    for (let j = k - 8; j <= k + 8; j++) win.push(mag[j] ?? 0);
    win.sort((x, y) => x - y);
    out[c] += Math.max(0, mag[k] - win[8]);
  }
  return out;
}
/** Two chromas alike, 0-1 (cosine). */
const cosine = (x: Float64Array, y: Float64Array) => {
  let xy = 0, xx = 0, yy = 0;
  for (let i = 0; i < 12; i++) { xy += x[i] * y[i]; xx += x[i] * x[i]; yy += y[i] * y[i]; }
  return xx && yy ? xy / Math.sqrt(xx * yy) : 1;
};
/** How clearly pitched a chroma is: its loudest class over the mean (a drum loop's is near 1). */
const pitched = (x: Float64Array) => { const m = x.reduce((p, q) => p + q, 0) / 12; return m ? Math.max(...x) / m : 0; };

/**
 * Beat 1 chosen by where the changes land (rec 5): the beat finder can put bar 1 a beat early or late, but chords
 * change, bass notes and kicks hit hardest and the sound changes most on beat 1. Each of the bar's beats is scored by
 * the chord change into it, the sound change into it and the low end's rise on it, over the whole take; the
 * finder's own beat 1 stays unless another is clearly ahead. Returns the index of the first beat 1 in `beats`.
 */
export function chooseDownbeat(mid: Float32Array, rate: number, beats: number[], bpb: number, given: number, low = lowRise(mid, rate)): { downbeat: number; chroma: Float64Array[] } {
  const n = beats.length, chroma: Float64Array[] = [];
  for (let j = 0; j < n; j++) chroma.push(chromaAt(mid, beats[j] + (j + 1 < n ? beats[j + 1] - beats[j] : beats[j] - beats[j - 1] || rate / 2) / 2, rate));
  if (n < bpb * 4) return { downbeat: given % bpb, chroma };
  const band = beats.map((b, j) => bandPower(mid, b, j + 1 < n ? beats[j + 1] : b + (b - beats[j - 1]), rate, N * 2));
  const harm: number[] = [], sound: number[] = [], hit: number[] = [];
  for (let j = 0; j < n; j++) {
    harm.push(j ? 1 - cosine(chroma[j - 1], chroma[j]) : 0);
    sound.push(j ? toneDb(band[j - 1], band[j]) : 0);
    const h = Math.round(beats[j] / low.hop);
    let r = 0;
    for (let q = h - 4; q <= h + 4; q++) r = Math.max(r, low.rise[q] ?? 0);
    hit.push(r);
  }
  const norm = (x: number[]) => { const m = x.reduce((p, q) => p + q, 0) / x.length || 1; return x.map((v) => v / m); };
  const [H, S, K] = [norm(harm), norm(sound), norm(hit)];
  const score = Array.from({ length: bpb }, (_, k) => { let t = 0; for (let j = k; j < n; j += bpb) t += 2 * H[j] + S[j] + K[j]; return t; });
  const was = given % bpb;
  let best = was;
  for (let k = 0; k < bpb; k++) if (score[k] > score[best]) best = k;
  return { downbeat: score[best] > score[was] * 1.15 ? best : was, chroma };
}

const db = (x: number) => 10 * Math.log10(x + 1e-12);
/**
 * The mid channel weighted as ears hear loudness (BS.1770's K weighting: a shelf up above about 1.5 kHz, the low
 * end rolled off under 100 Hz), at 48 kHz; other rates stay as they are.
 */
function kWeighted(mid: Float32Array, rate: number): Float32Array {
  if (rate !== 48000) return mid;
  const out = new Float32Array(mid.length);
  const st = [[1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585], [1, -2, 1, -1.99004745483398, 0.99007225036621]];
  let src: Float32Array = mid;
  for (const [b0, b1, b2, a1, a2] of st) {
    let x1 = 0, x2 = 0, y1 = 0, y2 = 0;
    for (let i = 0; i < src.length; i++) { const x = src[i], y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2; x2 = x1; x1 = x; y2 = y1; y1 = y; out[i] = y; }
    src = out;
  }
  return out;
}
/** A level reader: the mean square over any span in O(1), from running sums of a channel's squares. */
function levels(mid: Float32Array) {
  const sum = new Float64Array(mid.length + 1);
  for (let i = 0; i < mid.length; i++) sum[i + 1] = sum[i] + mid[i] * mid[i];
  return (a: number, b: number) => {
    a = Math.max(0, Math.floor(a)); b = Math.min(mid.length, Math.floor(b));
    return b > a ? db((sum[b] - sum[a]) / (b - a)) : db(0);
  };
}
/**
 * How much louder `want` is than `have` where it is louder, in dB: the mean over the bands one can hear in either
 * (within 50 dB of the loudest), each band on its own, so a crash's hiss over a kick counts as much as the kick.
 * 0 dB when `have` holds all of it.
 */
const missingDb = (want: Float64Array, have: Float64Array) => {
  const top = Math.max(...want, ...have);
  if (top <= 0) return 0;
  let d = 0, k = 0;
  for (let i = 0; i < want.length; i++) {
    if (Math.max(want[i], have[i]) < top * 1e-5) continue;
    d += Math.max(0, Math.min(30, db(want[i]) - db(have[i]))); k++;
  }
  return k ? d / k : 0;
};
/** Spectra apart: the mean band difference in dB, weighted by how loud each band is (quiet bands don't count much). */
const toneDb = (x: Float64Array, y: Float64Array) => {
  let w = 0, d = 0;
  const top = Math.max(...x, ...y);
  for (let i = 0; i < x.length; i++) {
    const wt = Math.max(x[i], y[i]) / (top || 1);
    if (wt < 1e-4) continue;
    w += wt; d += wt * Math.abs(db(x[i]) - db(y[i]));
  }
  return w ? d / w : 0;
};

/**
 * The bar lines moved together onto the low end's hits. On busy material (a hat on every sixteenth) the beat
 * finder can lock onto a sixteenth that isn't the beat; the kick or bass decides: the shift, within half a beat,
 * where the low band (under 150 Hz) rises most at the beats. Kept as found unless another shift is clearly better.
 */
/** The low band's (under 150 Hz) rise in dB over 10 ms, every 2.5 ms: where kicks and bass notes start. */
function lowRise(mid: Float32Array, rate: number): { hop: number; rise: Float32Array; env: Float32Array } {
  const hop = Math.round(rate * 0.0025), a = 1 - Math.exp((-2 * Math.PI * 150) / rate);
  const env = new Float32Array(Math.floor(mid.length / hop));
  // Four one-pole stages (24 dB an octave): hats' and snares' low spill stays well under a kick.
  let l1 = 0, l2 = 0, l3 = 0, lp = 0, e = 0, k = 0, n = 0;
  for (let i = 0; i < mid.length && n < env.length; i++) { l1 += a * (mid[i] - l1); l2 += a * (l1 - l2); l3 += a * (l2 - l3); lp += a * (l3 - lp); e += lp * lp; if (++k === hop) { env[n++] = 10 * Math.log10(e / hop + 1e-10); e = 0; k = 0; } }
  const rise = new Float32Array(env.length);
  for (let i = 4; i < env.length; i++) rise[i] = Math.max(0, env[i] - env[i - 4]);
  return { hop, rise, env };
}

/** The low band's clear hits (frames): the strongest rise within 40 ms, 6 dB or more and at least half the take's strong ones. */
function lowHits(low: { hop: number; rise: Float32Array; env: Float32Array }, rate: number): number[] {
  const { hop, rise, env } = low, w = Math.round((0.04 * rate) / hop), peaks: number[] = [];
  // Loud in the low end too: a hat's spill rises many dB out of near silence, but stays far under the kicks.
  const levels = Array.from(env).filter((x) => x > -90).sort((x, y) => x - y), loud = (levels[Math.floor(levels.length * 0.95)] ?? 0) - 15;
  for (let i = 0; i < rise.length; i++) {
    if (rise[i] < 6) continue;
    const peak = Math.max(env[i], env[i + 1] ?? -Infinity, env[i + 2] ?? -Infinity, env[i + 3] ?? -Infinity, env[i + 4] ?? -Infinity);
    if (peak < loud) continue;
    let top = true;
    for (let j = Math.max(0, i - w); j <= Math.min(rise.length - 1, i + w) && top; j++) if (rise[j] > rise[i] || (rise[j] === rise[i] && j < i)) top = false;
    if (top) peaks.push(i);
  }
  const sorted = peaks.map((i) => rise[i]).sort((x, y) => x - y), strong = sorted[Math.floor(sorted.length * 0.9)] ?? 0;
  return peaks.filter((i) => rise[i] >= strong / 2).map((i) => i * hop);
}


export function phaseFix(mid: Float32Array, rate: number, bars: number[], beatsPerBar = 4, low = lowRise(mid, rate)): number[] {
  if (bars.length < 3) return bars;
  const { hop, rise } = low;
  const beat = (bars[bars.length - 1] - bars[0]) / (bars.length - 1) / beatsPerBar;
  const strength = (d: number) => {
    let sum = 0;
    for (let i = 0; i + 1 < bars.length; i++) for (let q = 0; q < beatsPerBar; q++) {
      const h = Math.round((bars[i] + q * ((bars[i + 1] - bars[i]) / beatsPerBar) + d) / hop);
      let best = 0;
      for (let j = h - 2; j <= h + 2; j++) best = Math.max(best, rise[j] ?? 0);
      sum += q === 0 ? 2 * best : best;
    }
    return sum;
  };
  const here = strength(0);
  let bestD = 0, best = here;
  for (let d = -beat / 2; d <= beat / 2; d += hop) { const v = strength(d); if (v > best) { best = v; bestD = d; } }
  if (best < here * 1.25 + 1) return bars;
  return bars.map((b) => Math.max(0, Math.round(b + bestD)));
}

/**
 * Each bar line moved onto its hit: the nearest attack within a sixteenth (at most 40 ms), then 1 ms ahead of it
 * so the attack is whole, then to the quietest sample within 0.5 ms (a cut there is softest). A bar with no hit
 * near keeps the beat finder's line.
 */
export function snapBars(ch: Float32Array[], rate: number, bars: number[], onsets: number[] = [], beatsPerBar = 4, mid = midOf(ch), hit: boolean[] = []): number[] {
  const out: number[] = [];
  let k = 0;
  for (let i = 0; i < bars.length; i++) {
    const b = bars[i], bar = i + 1 < bars.length ? bars[i + 1] - b : i ? b - bars[i - 1] : rate * 2;
    const reach = Math.min(rate * 0.04, bar / beatsPerBar / 4);
    while (k < onsets.length && onsets[k] < b - reach) k++;
    let best = -1;
    for (let j = k; j < onsets.length && onsets[j] <= b + reach; j++) if (best < 0 || Math.abs(onsets[j] - b) < Math.abs(onsets[best] - b)) best = j;
    let at = best >= 0 ? onsets[best] - Math.round(rate * 0.001) : b;
    const r = Math.round(rate * 0.0005);
    let q = at, low = Infinity;
    for (let f = Math.max(0, at - r); f <= Math.min(mid.length - 1, at + r); f++) { const v = Math.abs(mid[f]); if (v < low) { low = v; q = f; } }
    at = Math.max(0, q);
    const kept = !(i && at <= out[i - 1]);
    out.push(kept ? at : b);
    hit.push(kept && best >= 0);
  }
  return out;
}

/**
 * Lines up the seam's waveforms (rec 1): the loop's end moved by up to ±2 ms to where the audio around it is most
 * like the audio around the start (normalized correlation over ±10 ms), so the crossfade blends two copies in
 * phase and nothing cancels (a hollow blip on bass and pads). Sets `e`, its last line, `shift` and `match`.
 */
export function alignSeam(mid: Float32Array, rate: number, c: LoopFound) {
  const X = Math.round(rate * 0.01), R = Math.round(rate * 0.002), s = c.s, e0 = c.e;
  if (s - X < 0 || e0 + R + X > mid.length) return;
  let ss = 0;
  for (let i = -X; i < X; i++) ss += mid[s + i] * mid[s + i];
  const corr = (e: number) => {
    let xy = 0, ee = 0;
    for (let i = -X; i < X; i++) { const a = mid[s + i], b = mid[e + i]; xy += a * b; ee += b * b; }
    return ss && ee ? xy / Math.sqrt(ss * ee) : 0;
  };
  let best = 0, bestC = corr(e0);
  for (let d = -R; d <= R; d++) { if (!d) continue; const v = corr(e0 + d); if (v > bestC + 1e-9) { bestC = v; best = d; } }
  c.e = e0 + best; c.lines = [...c.lines.slice(0, -1), c.e]; c.shift = best; c.match = Math.round(bestC * 100) / 100;
  c.bpm = Math.round(((c.bpm * (e0 - s)) / (c.e - s)) * 100) / 100;
}

/** The first kick at or after frame `s` (binary search). */
function firstKick(kicks: number[], s: number): number {
  let lo = 0, hi = kicks.length;
  while (lo < hi) { const mid = (lo + hi) >> 1; if (kicks[mid] < s) lo = mid + 1; else hi = mid; }
  return lo;
}

function midOf(ch: Float32Array[]): Float32Array {
  if (ch.length === 1) return ch[0];
  if (ch.length === 2) { const [l, r] = ch, m = new Float32Array(l.length); for (let i = 0; i < m.length; i++) m[i] = 0.5 * (l[i] + r[i]); return m; }
  const m = new Float32Array(ch[0].length);
  for (const c of ch) for (let i = 0; i < m.length; i++) m[i] += c[i] / ch.length;
  return m;
}

/** The loop candidates, best first: the best few of each length, then the rest by score. */
export function findLoops(inp: LoopInput): LoopFound[] {
  const { ch, rate } = inp, bpb = inp.beatsPerBar ?? 4, lengths = inp.lengths ?? LENGTHS;
  const frames = ch[0]?.length ?? 0, mid = midOf(ch), rmsDb = levels(mid), heardDb = levels(kWeighted(mid, rate));
  const from = inp.from ?? 0, to = Math.min(inp.to ?? frames, frames);
  const low = lowRise(mid, rate), kicks = lowHits(low, rate);
  // Bars from the beats, beat 1 voted on (rec 5); else the bars given.
  let raw = inp.bars.filter((b) => b < frames), beatChroma: Float64Array[] | null = null, firstBeat = 0;
  const beats = (inp.beats ?? []).filter((b) => b < frames);
  if (beats.length >= bpb * 2) {
    const v = chooseDownbeat(mid, rate, beats, bpb, inp.downbeat ?? 0, low);
    beatChroma = v.chroma; firstBeat = v.downbeat;
    raw = [];
    // The bar before the first beat 1 when its beats are mostly there (a pickup is a bar of the take too).
    for (let j = firstBeat; j < beats.length; j += bpb) raw.push(beats[j]);
  }
  if (raw.length < 2) return [];
  // The bar after the last one found ends the audio's last whole bar: its own length past it.
  const onHit: boolean[] = [], onsets = inp.onsets ?? [];
  const lines = snapBars(ch, rate, phaseFix(mid, rate, raw, bpb, low), onsets, bpb, mid, onHit);
  const last = lines[lines.length - 1] + (lines[lines.length - 1] - lines[lines.length - 2]);
  if (last <= frames) lines.push(last);
  const beat = (lines[lines.length - 1] - lines[0]) / (lines.length - 1) / bpb;
  const W = Math.round(Math.min(rate * 0.1, beat / 2)); // the seam's windows: 100 ms, or half a beat when faster
  const heads = new Map<number, Float64Array>(), beatTail = new Map<number, Float64Array>();
  const at = <T>(m: Map<number, T>, i: number, f: () => T) => { let v = m.get(i); if (!v) { v = f(); m.set(i, v); } return v; };
  const head = (i: number) => at(heads, i, () => bandPower(mid, lines[i], lines[i] + W, rate));
  const lastBeat = (i: number) => at(beatTail, i, () => bandPower(mid, lines[i] - beat, lines[i], rate));
  // A bar's sound for repeats: 16 frames across it are plenty (every 1024 was 10x the FFTs on a long take).
  const barBands = lines.slice(0, -1).map((b, i) => bandPower(mid, b, lines[i + 1], rate, Math.max(N / 2, (lines[i + 1] - b - N) / 15)).map((x) => db(x)));
  const barDb = lines.slice(0, -1).map((b, i) => rmsDb(b, lines[i + 1]));
  // Each bar's harmony (rec 4): its beats' chroma summed (the vote's), else read at each beat of it.
  const barChroma = lines.slice(0, -1).map((b, i) => {
    const out = new Float64Array(12), len = lines[i + 1] - b;
    for (let q = 0; q < bpb; q++) {
      const c = beatChroma?.[firstBeat + i * bpb + q] ?? chromaAt(mid, b + (q + 0.5) * (len / bpb), rate);
      for (let k = 0; k < 12; k++) out[k] += c[k];
    }
    return out;
  });
  // A take with harmony to follow: its bars' chroma clearly pitched, on the whole.
  const tonal = barChroma.filter((c) => pitched(c) > 1.6).length > barChroma.length / 2;
  const loud = Math.max(...barDb);
  // Each section's start as the bar line nearest it.
  const sections = new Set((inp.sections ?? []).map((f) => { let b = 0; for (let k = 1; k < lines.length; k++) if (Math.abs(lines[k] - f) < Math.abs(lines[b] - f)) b = k; return b; }).filter((b) => b > 0));
  const xf = (inp.xfMs ?? 0) > 0;
  // Two bar runs alike (0-1): the mean band difference of bar against bar, 12 dB apart counts as nothing alike.
  // With harmony, half of it is the chords coming round again (chroma bar against bar; 0.6 alike counts as nothing).
  const alike = (a: number, b: number, n: number) => {
    let d = 0, k = 0, h = 0;
    for (let j = 0; j < n; j++) {
      const x = barBands[a + j], y = barBands[b + j];
      if (!x || !y) return 0;
      for (let q = 0; q < x.length; q++) { d += Math.min(24, Math.abs(Math.max(x[q], -90) - Math.max(y[q], -90))); k++; }
      h += Math.max(0, (cosine(barChroma[a + j], barChroma[b + j]) - 0.6) / 0.4);
    }
    const sound = k ? Math.max(0, 1 - d / k / 12) : 0;
    return tonal ? 0.5 * sound + 0.5 * (h / n) : sound;
  };
  const out: LoopFound[] = [];
  for (const L of lengths) {
    for (let i = 0; i + L < lines.length; i++) {
      const s = lines[i], e = lines[i + L];
      if (s < from || e > to) continue;
      const body = barDb.slice(i, i + L);
      if (Math.max(...body) < Math.max(-50, loud - 30)) continue; // silence, or far quieter than the playing
      const cutTailDb = missingDb(head(i + L), head(i)), carryInDb = missingDb(head(i), head(i + L));
      // The level into the seam against the level into the start in the take, as ears weigh it (K weighting), over
      // 200 ms, a beat and 1 s: the largest of the three (casio's best loop dropped 3.6 dB over its last 200 ms and
      // scored clean on the beat alone; Mac test 2026-11-29).
      const levelDb = [0.2 * rate, beat, rate].map((x) => heardDb(e - x, e) - heardDb(Math.max(0, s - x), s)).reduce((x, y) => (Math.abs(y) > Math.abs(x) ? y : x), 0);
      // The harmony around the seam (12 beats each side, in bars): what leads into the end against what leads into
      // the start in the take, and what follows the start against what follows the end.
      const around = Math.max(1, Math.round(12 / bpb));
      const harmonyNear = (a: number, b: number) => { let c = 0, n = 0; for (let j = 0; j < around; j++) if (barChroma[a + j] && barChroma[b + j]) { c += cosine(barChroma[a + j], barChroma[b + j]); n++; } return n ? c / n : 1; };
      const seamHarmony = tonal && i - around >= 0 && i + L + around <= barChroma.length ? Math.min(harmonyNear(i + L - around, i - around), harmonyNear(i, i + L)) : 1;
      const harmonyOff = seamHarmony < 0.8;
      const tone = s >= beat ? toneDb(lastBeat(i + L), lastBeat(i)) : toneDb(lastBeat(i + L), bandPower(mid, s, s + beat, rate));
      // The click: the hard cut's jump against the audio's own sample steps around both edges.
      let jump = 0, step = 1e-9, steps = 0;
      for (const c of ch) {
        jump = Math.max(jump, Math.abs(c[s] - c[e - 1]));
        for (const x of [s, e]) for (let f = Math.max(1, x - 24); f < Math.min(c.length, x + 24); f++) { step += Math.abs(c[f] - c[f - 1]); steps++; }
      }
      const clickDb = 20 * Math.log10(jump / (step / Math.max(1, steps)) + 1e-9);
      const lens = Array.from({ length: L }, (_, j) => lines[i + j + 1] - lines[i + j]), mean = (e - s) / L;
      const driftMs = (Math.max(...lens.map((x) => Math.abs(x - mean))) / rate) * 1000;
      const repeats = Math.max(i + 2 * L < lines.length ? alike(i, i + L, L) : 0, i - L >= 0 ? alike(i, i - L, L) : 0);
      // Running from inside one section into the next is a cut a player wouldn't make; a phrase that starts with its section may run on.
      const crosses = !sections.has(i) && [...sections].some((b) => b > i && b < i + L);
      const phrase = sections.has(i) || [...sections].some((b) => b <= i && (i - b) % L === 0);
      const click = !xf && clickDb > 12 && Math.abs(jump) > 0.003;
      // A tempo the playing doesn't follow (a 23-minute jam read 108.8 for 136, a choir loop 94.7 for 142; Mac tests
      // 2026-11-29): the low end's hits inside the loop are held against a sixteenth grid from its start, at the tempo
      // found and at the beat finder's usual slips (x 2/3, 3/4, 4/5, 5/4, 4/3, 3/2). Each hit's phase in a sixteenth;
      // how much they gather (circular mean length) says how well a grid fits. Only a slip that fits clearly better
      // than the tempo found marks the loop: held against eighths alone, bass on the off-sixteenths spread the phases
      // and 10 of 12 real takes were marked (house at 4-22% together).
      let hitLines = 0;
      for (let j = 0; j <= L; j++) if (onHit[i + j]) hitLines++;
      const q0 = firstKick(kicks, s), six = (e - s) / (L * bpb * 4);
      let lowIn = 0;
      while (q0 + lowIn < kicks.length && kicks[q0 + lowIn] < e) lowIn++;
      const gather = (period: number) => {
        let cx = 0, cy = 0;
        for (let q = q0; q < q0 + lowIn; q++) { const ph = (2 * Math.PI * (kicks[q] - s)) / period; cx += Math.cos(ph); cy += Math.sin(ph); }
        return lowIn ? Math.hypot(cx, cy) / lowIn : 1;
      };
      const together = gather(six);
      const slip = lowIn >= L * bpb && together < 0.3 ? Math.max(...[2 / 3, 3 / 4, 4 / 5, 5 / 4, 4 / 3, 3 / 2].map((r) => gather(six / r))) : 0;
      const offGrid = slip > together + 0.25;
      const slipBy = offGrid ? [2 / 3, 3 / 4, 4 / 5, 5 / 4, 4 / 3, 3 / 2].find((r) => gather(six / r) === slip)! : 1;
      const ratio = (r: number) => ({ [2 / 3]: "2/3", [3 / 4]: "3/4", [4 / 5]: "4/5", [5 / 4]: "5/4", [4 / 3]: "4/3", [3 / 2]: "3/2" } as Record<number, string>)[r];
      // The chord after its end in the take against its first: a loop goes back to a chord the take didn't go to.
      // Only a change matters: a last bar on the loop's first chord goes back to it seamlessly.
      const chordMatch = tonal && barChroma[i + L] ? cosine(barChroma[i], barChroma[i + L]) : 1;
      const newChord = chordMatch < 0.85 && cosine(barChroma[i + L - 1], barChroma[i]) < 0.85;
      const penalty = (offGrid ? 8 : 0) + (newChord ? 3 : 0) + (harmonyOff && !newChord ? 2 : 0) + 2.5 * Math.max(0, cutTailDb - 0.5) + 2 * Math.max(0, carryInDb - 0.5) + 1.5 * Math.abs(levelDb) + 1.2 * tone
        + (click ? 4 : 0) + Math.max(0, driftMs - 5) / 4 + (crosses ? 4 : 0) + (s - W < 0 ? 1 : 0);
      const score = Math.round(100 * Math.exp(-penalty / 12) * (0.55 + 0.35 * repeats + (phrase ? 0.1 : 0)));
      const notes: string[] = [];
      if (cutTailDb > 1.5) notes.push(`cuts a tail (${r1(cutTailDb)} dB rings on past the end)`);
      if (carryInDb > 1.5) notes.push(`starts with a tail from before (${r1(carryInDb)} dB)`);
      if (Math.abs(levelDb) > 1.5) notes.push(`level jumps ${levelDb > 0 ? "down" : "up"} ${r1(Math.abs(levelDb))} dB at the seam`);
      if (harmonyOff && !newChord) notes.push(`the harmony around its seam isn't the take's own (${Math.round(100 * seamHarmony)}% alike over 12 beats)`);
      if (tone > 4) notes.push(`tone changes at the seam (${r1(tone)} dB a band)`);
      if (click) notes.push("clicks without a crossfade");
      if (driftMs > 15) notes.push(`tempo drifts ${Math.round(driftMs)} ms a bar`);
      if (crosses) notes.push("crosses a section change");
      if (newChord) notes.push("its seam is a chord change the take didn't make (its next chord isn't its first)");
      if (offGrid) notes.push(`its kicks drift across its beats (${Math.round(100 * together)}% together, ${Math.round(100 * slip)}% at ${ratio(slipBy)} of the tempo, ${Math.round(((L * bpb * 60 * rate) / (e - s)) * slipBy)} BPM): the tempo found is wrong here, or it changes`);
      out.push({ bar: i, bars: L, s, e, lines: lines.slice(i, i + L + 1), bpm: Math.round(((L * bpb * 60 * rate) / (e - s)) * 100) / 100, score,
        seam: { cutTailDb: r1(cutTailDb), carryInDb: r1(carryInDb), levelDb: r1(levelDb), toneDb: r1(tone), clickDb: r1(clickDb) },
        repeats: Math.round(repeats * 100) / 100, driftMs: r1(driftMs), chordMatch: Math.round(chordMatch * 100) / 100, seamHarmony: Math.round(seamHarmony * 100) / 100, match: 0, shift: 0, onHits: hitLines, notes });
    }
  }
  out.sort((x, y) => y.score - x.score || y.bars - x.bars || x.bar - y.bar);
  // Best first, then no near copies: a loop overlapping a better one of the same length by most of it is left out.
  const kept: LoopFound[] = [];
  for (const c of out) if (!kept.some((k) => k.bars === c.bars && Math.min(k.e, c.e) - Math.max(k.s, c.s) > 0.5 * (c.e - c.s))) kept.push(c);
  // The same loop played again later (a steady groove's bars 5-8, 9-12, 13-16) is one loop: its best place stays,
  // the others go into its `also`, so each row of a list is a different loop.
  const groups: LoopFound[] = [];
  for (const c of kept) {
    const g = groups.find((k) => k.bars === c.bars && alike(k.bar, c.bar, c.bars) >= ALIKE);
    if (g) (g.also ??= []).push(c.bar); else groups.push(c);
  }
  for (const g of groups) g.also?.sort((x, y) => x - y);
  kept.length = 0; kept.push(...groups);
  // The seam's waveforms lined up (rec 1) for the ones anyone will look at: the end moved by up to 2 ms.
  for (const c of kept.slice(0, 80)) alignSeam(mid, rate, c);
  return kept;
}

const r1 = (x: number) => Math.round(x * 10) / 10;

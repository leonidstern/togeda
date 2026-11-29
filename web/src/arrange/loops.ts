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
//   level      the last beat against the beat before s, in dB
//   tone       their spectra apart, in dB a band
//   click      the jump between the last sample and the first, against the audio's own steps there
// and, over the loop, how steady the tempo is (drift) and how much the next loop's length sounds like it (repeats,
// a phrase the player came back to).

/** Bands for tone and tails: edges in Hz. */
const BANDS = [30, 60, 120, 250, 500, 1000, 2000, 4000, 8000, 16000];
const N = 2048;

export type LoopInput = {
  /** The audio, a channel each, at `rate`. */
  ch: Float32Array[];
  rate: number;
  /** The first frame of each bar, in order (the beat finder's bars). */
  bars: number[];
  /** Hits (attack frames, findOnsets), in order; snaps the bar lines onto them. */
  onsets?: number[];
  beatsPerBar?: number;
  /** Only loops inside these frames (a clip's span). */
  from?: number;
  to?: number;
  /** Loop lengths in bars. */
  lengths?: number[];
  /** Bars that start a section (index into `bars`): a phrase starts there, and a loop shouldn't cross one. */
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
  /** Its bar lines that landed on a hit. */
  onHits: number;
  /** Plain words for what's wrong ("cuts a tail 4.1 dB", "crosses a section"). */
  notes: string[];
};

// The FFT's tables for N (bit reversal, twiddles), made once.
const REV = (() => { const r = new Uint32Array(N); for (let i = 0, j = 0; i < N; i++) { r[i] = j; let bit = N >> 1; for (; j & bit; bit >>= 1) j ^= bit; j ^= bit; } return r; })();
const COS = new Float64Array(N / 2), SIN = new Float64Array(N / 2);
for (let k = 0; k < N / 2; k++) { COS[k] = Math.cos((-2 * Math.PI * k) / N); SIN[k] = Math.sin((-2 * Math.PI * k) / N); }

/** In-place radix-2 FFT of N points. */
function fft(re: Float64Array, im: Float64Array) {
  for (let i = 0; i < N; i++) { const j = REV[i]; if (i < j) { let t = re[i]; re[i] = re[j]; re[j] = t; t = im[i]; im[i] = im[j]; im[j] = t; } }
  for (let len = 2; len <= N; len <<= 1) {
    const half = len >> 1, step = N / len;
    for (let i = 0; i < N; i += len) {
      for (let k = 0; k < half; k++) {
        const p = i + k, q = p + half, cr = COS[k * step], ci = SIN[k * step];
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

const db = (x: number) => 10 * Math.log10(x + 1e-12);
/** A level reader: the mean square over any span in O(1), from running sums of the mid channel's squares. */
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

function midOf(ch: Float32Array[]): Float32Array {
  if (ch.length === 1) return ch[0];
  if (ch.length === 2) { const [l, r] = ch, m = new Float32Array(l.length); for (let i = 0; i < m.length; i++) m[i] = 0.5 * (l[i] + r[i]); return m; }
  const m = new Float32Array(ch[0].length);
  for (const c of ch) for (let i = 0; i < m.length; i++) m[i] += c[i] / ch.length;
  return m;
}

/** The loop candidates, best first: the best few of each length, then the rest by score. */
export function findLoops(inp: LoopInput): LoopFound[] {
  const { ch, rate } = inp, bpb = inp.beatsPerBar ?? 4, lengths = inp.lengths ?? [1, 2, 4, 8];
  const frames = ch[0]?.length ?? 0, mid = midOf(ch), rmsDb = levels(mid);
  const from = inp.from ?? 0, to = Math.min(inp.to ?? frames, frames);
  const raw = inp.bars.filter((b) => b < frames);
  if (raw.length < 2) return [];
  // The bar after the last one found ends the audio's last whole bar: its own length past it.
  const onHit: boolean[] = [], onsets = inp.onsets ?? [];
  const low = lowRise(mid, rate), kicks = lowHits(low, rate);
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
  const loud = Math.max(...barDb);
  const sections = new Set(inp.sections ?? []);
  const xf = (inp.xfMs ?? 0) > 0;
  // Two bar runs alike (0-1): the mean band difference of bar against bar, 12 dB apart counts as nothing alike.
  const alike = (a: number, b: number, n: number) => {
    let d = 0, k = 0;
    for (let j = 0; j < n; j++) { const x = barBands[a + j], y = barBands[b + j]; if (!x || !y) return 0; for (let q = 0; q < x.length; q++) { d += Math.min(24, Math.abs(Math.max(x[q], -90) - Math.max(y[q], -90))); k++; } }
    return k ? Math.max(0, 1 - d / k / 12) : 0;
  };
  const out: LoopFound[] = [];
  for (const L of lengths) {
    for (let i = 0; i + L < lines.length; i++) {
      const s = lines[i], e = lines[i + L];
      if (s < from || e > to) continue;
      const body = barDb.slice(i, i + L);
      if (Math.max(...body) < Math.max(-50, loud - 30)) continue; // silence, or far quieter than the playing
      const cutTailDb = missingDb(head(i + L), head(i)), carryInDb = missingDb(head(i), head(i + L));
      const levelDb = rmsDb(e - beat, e) - rmsDb(s - beat, s);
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
      // Bar lines that miss the playing: hits all through the loop (one a beat or more) but few on its lines means the
      // bars don't follow it (a tempo change or a free part: a 23-minute jam read 108.8 for 136, Mac test 2026-11-29).
      // On busy material every bar line finds some hit, so the low end decides: its hits inside the loop should sit
      // on the loop's own eighth notes (within 20 ms). At 4/5 of the tempo a kick on every beat lands 0.4 of an eighth off.
      let hitLines = 0, lowIn = 0, lowOn = 0;
      for (let j = 0; j <= L; j++) if (onHit[i + j]) hitLines++;
      for (let q = 0, j = 0; q < kicks.length; q++) {
        const f = kicks[q];
        if (f < s) continue;
        if (f >= e) break;
        while (j + 1 < L && lines[i + j + 1] <= f) j++;
        const b0 = lines[i + j], len = lines[i + j + 1] - b0, eighth = len / (bpb * 2), pos = (f - b0) / eighth;
        lowIn++;
        if (Math.abs(pos - Math.round(pos)) * eighth < rate * 0.02) lowOn++;
      }
      const offGrid = lowIn >= L * 2 && lowOn / lowIn < 0.6;
      const penalty = (offGrid ? 8 : 0) + 2.5 * Math.max(0, cutTailDb - 0.5) + 2 * Math.max(0, carryInDb - 0.5) + 1.5 * Math.abs(levelDb) + 1.2 * tone
        + (click ? 4 : 0) + Math.max(0, driftMs - 5) / 4 + (crosses ? 4 : 0) + (s - W < 0 ? 1 : 0);
      const score = Math.round(100 * Math.exp(-penalty / 12) * (0.55 + 0.35 * repeats + (phrase ? 0.1 : 0)));
      const notes: string[] = [];
      if (cutTailDb > 1.5) notes.push(`cuts a tail (${r1(cutTailDb)} dB rings on past the end)`);
      if (carryInDb > 1.5) notes.push(`starts with a tail from before (${r1(carryInDb)} dB)`);
      if (Math.abs(levelDb) > 1.5) notes.push(`level jumps ${levelDb > 0 ? "down" : "up"} ${r1(Math.abs(levelDb))} dB at the seam`);
      if (tone > 4) notes.push(`tone changes at the seam (${r1(tone)} dB a band)`);
      if (click) notes.push("clicks without a crossfade");
      if (driftMs > 15) notes.push(`tempo drifts ${Math.round(driftMs)} ms a bar`);
      if (crosses) notes.push("crosses a section change");
      if (offGrid) notes.push(`its kicks miss its beats (${Math.round((100 * lowOn) / lowIn)}% on the eighths): the tempo found is wrong here, or it changes`);
      out.push({ bar: i, bars: L, s, e, lines: lines.slice(i, i + L + 1), bpm: Math.round(((L * bpb * 60 * rate) / (e - s)) * 100) / 100, score,
        seam: { cutTailDb: r1(cutTailDb), carryInDb: r1(carryInDb), levelDb: r1(levelDb), toneDb: r1(tone), clickDb: r1(clickDb) },
        repeats: Math.round(repeats * 100) / 100, driftMs: r1(driftMs), onHits: hitLines, notes });
    }
  }
  out.sort((x, y) => y.score - x.score || y.bars - x.bars || x.bar - y.bar);
  // Best first, then no near copies: a loop overlapping a better one of the same length by most of it is left out.
  const kept: LoopFound[] = [];
  for (const c of out) if (!kept.some((k) => k.bars === c.bars && Math.min(k.e, c.e) - Math.max(k.s, c.s) > 0.5 * (c.e - c.s))) kept.push(c);
  return kept;
}

const r1 = (x: number) => Math.round(x * 10) / 10;

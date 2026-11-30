// Hearing (Leo 2026-11-29, "do recs" 1, 2, 3 on the music perception page): the frequency measures as the ear
// weighs them, plain DSP from published formulas, no learned models.
//  1. Bands as heard: each 1/3-octave band's loudness in sones at a listening level (ISO 226:2003 equal-loudness
//     contours; the lowest bands joined into critical bands as ISO 532-1 does), so 3 kHz counts as much as the
//     ear counts it and a quiet playback's lost bass shows.
//  2. Tilt: the spectrum's slope in dB per octave (500 Hz-10 kHz, 1/3-octave bands: pink noise is 0, white +3),
//     with mud (200-500 Hz) and harshness (2-5 kHz) read as bumps in dB over the mids' own line, so a louder kick
//     or softer hats don't change how harsh the top is.
//  3. Roughness in asper: envelopes in 1-ERB-wide channels (gammatone-shaped, Glasberg and Moore's ERB), their
//     modulation weighted to peak at 70 Hz (15-300 Hz, Zwicker and Fastl; Daniel and Weber 1997), counted only
//     where neighbouring channels move together (beating and buzz, not noise), and calibrated so a 1 kHz tone
//     100% amplitude-modulated at 70 Hz reads 1 asper. (Written from the papers, not ECMA-418-2's own code.)
// Docs: docs/dev/agents.md "Hearing".
/** The ISO 1/3-octave bands, 25 Hz to 16 kHz (spectrum.ts and togeda-render's ear `third` use the same). */
export const THIRD_HZ = [25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500, 16000];

// ---------- 1. Equal loudness ----------

/** ISO 226:2003 table: frequency, exponent af, magnitude Lu (dB), hearing threshold Tf (dB SPL). */
const ISO_F = [20, 25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500];
const ISO_AF = [0.532, 0.506, 0.48, 0.455, 0.432, 0.409, 0.387, 0.367, 0.349, 0.33, 0.315, 0.301, 0.288, 0.276, 0.267, 0.259, 0.253, 0.25, 0.246, 0.244, 0.243, 0.243, 0.243, 0.242, 0.242, 0.245, 0.254, 0.271, 0.301];
const ISO_LU = [-31.6, -27.2, -23.0, -19.1, -15.9, -13.0, -10.3, -8.1, -6.2, -4.5, -3.1, -2.0, -1.1, -0.4, 0.0, 0.3, 0.5, 0.0, -2.7, -4.1, -1.0, 1.7, 2.5, 1.2, -2.1, -7.1, -11.2, -10.7, -3.1];
const ISO_TF = [78.5, 68.7, 59.5, 51.1, 44.0, 37.5, 31.5, 26.5, 22.1, 17.9, 14.4, 11.4, 8.6, 6.2, 4.4, 3.0, 2.2, 2.4, 3.5, 1.7, -1.3, -4.2, -6.0, -5.4, -1.5, 6.0, 12.6, 13.9, 12.3];
const isoAt = (hz: number) => {
  const f = Math.min(ISO_F[ISO_F.length - 1], Math.max(ISO_F[0], hz)), x = Math.log(f);
  let i = 0;
  while (i < ISO_F.length - 2 && ISO_F[i + 1] < f) i++;
  const t = (x - Math.log(ISO_F[i])) / (Math.log(ISO_F[i + 1]) - Math.log(ISO_F[i]));
  const lerp = (a: number[]) => a[i] + (a[i + 1] - a[i]) * t;
  return { af: lerp(ISO_AF), lu: lerp(ISO_LU), tf: lerp(ISO_TF) };
};
/** Loudness level (phon) of a tone or band at `hz` and `spl` dB SPL (ISO 226:2003 solved for the level); 0 under threshold. */
export function phonOf(hz: number, spl: number): number {
  const { af, lu, tf } = isoAt(hz);
  const A = 10 ** ((af * (spl + lu - 94)) / 10), B = (0.4 * 10 ** ((tf + lu) / 10 - 9)) ** af;
  if (A <= B) return 0;
  return Math.max(0, 40 * Math.log10((A - B) / 4.47e-3 + 1.15));
}
/** Sones from phons (40 phon = 1 sone, twice as loud every 10 phon; Stevens' steeper curve under 40). */
export const soneOf = (phon: number) => (phon <= 0 ? 0 : phon >= 40 ? 2 ** ((phon - 40) / 10) : (phon / 40) ** 2.642);

/** Listening levels (dB SPL of the whole sound): a mix at a studio level, played quietly, and on a club system. */
export const LISTEN = { loud: 80, quiet: 60, club: 100 };
// ISO 532-1's critical bands at the bottom: 1/3-octave bands 25-80 Hz, 100-160 Hz and 200-315 Hz are each one band.
const GROUPS: number[][] = (() => {
  const g: number[][] = [[], [], []];
  const out: number[][] = [];
  THIRD_HZ.forEach((hz, b) => { if (hz <= 80) g[0].push(b); else if (hz <= 160) g[1].push(b); else if (hz <= 315) g[2].push(b); else out.push([b]); });
  return [...g.filter((x) => x.length), ...out];
})();

/**
 * Each 1/3-octave band's loudness in sones, the whole played at `spl` dB SPL: `abs` is each band's level in dB on
 * any scale (as spectrum.ts `average` gives, or the ear's `third` against the whole). A joined critical band's
 * sones go back to its 1/3-octave bands by their power.
 */
export function heardBands(abs: number[], spl: number = LISTEN.loud): number[] {
  const pw = abs.map((d) => (Number.isFinite(d) ? 10 ** (d / 10) : 0)), all = pw.reduce((a, p) => a + p, 0);
  const out = new Array(abs.length).fill(0);
  if (all <= 0) return out;
  for (const g of GROUPS) {
    const p = g.reduce((a, b) => a + pw[b], 0);
    if (p <= 0) continue;
    const hz = Math.exp(g.reduce((a, b) => a + Math.log(THIRD_HZ[b]) * pw[b], 0) / p);  // the group's power-weighted middle
    const n = soneOf(phonOf(hz, spl + 10 * Math.log10(p / all)));
    for (const b of g) out[b] = (n * pw[b]) / p;
  }
  return out;
}
const shareIn = (v: number[], lo: number, hi: number) => { const all = v.reduce((a, x) => a + x, 0); return all > 0 ? v.reduce((a, x, b) => a + (THIRD_HZ[b] >= lo && THIRD_HZ[b] < hi ? x : 0), 0) / all : 0; };
const r2 = (x: number) => Math.round(x * 100) / 100, r1 = (x: number) => Math.round(x * 10) / 10;

export type Heard = {
  /** Shares of the loudness the ear hears, played at a studio level: under 160 Hz, mud 200-500 Hz, presence 2-5 kHz, air over 8 kHz. */
  low: number; mud: number; harsh: number; air: number;
  /** The whole's loudness in sones at that level (a sum of bands: for comparing, not ISO 532's number). */
  sones: number;
  /** How much weaker the low end sounds played quietly (dB, 60 against 80 dB SPL): the ear's bass loss. */
  quietLowDb: number;
  /** Under 160 Hz's share of the loudness heard on a club system (100 dB SPL), where the contours flatten and the low end weighs more. */
  clubLow: number;
  /**
   * Very low bass: the 25 and 31.5 Hz bands (22-36 Hz, felt more than heard: Cameron et al. 2022) against the bass's
   * 50-100 Hz, in dB of power (null with no bass at all). A club sub reproduces it, most speakers don't.
   */
  subDb: number | null;
};
/** The ear's balance of a spectrum (`abs`: 1/3-octave levels, dB). */
export function heardOf(abs: number[]): Heard {
  const loud = heardBands(abs, LISTEN.loud), quiet = heardBands(abs, LISTEN.quiet);
  const lo = shareIn(loud, 0, 160), lq = shareIn(quiet, 0, 160);
  return { low: r2(lo), mud: r2(shareIn(loud, 200, 500)), harsh: r2(shareIn(loud, 2000, 5000)), air: r2(shareIn(loud, 8000, 1e9)), sones: r1(loud.reduce((a, x) => a + x, 0)),
    quietLowDb: lo > 0 && lq > 0 ? r1(10 * Math.log10(lq / lo)) : 0, clubLow: r2(shareIn(heardBands(abs, LISTEN.club), 0, 160)), subDb: subOf(abs) };
}
/** The 25 and 31.5 Hz bands against 50-100 Hz (dB of power), null when 50-100 Hz holds nothing (no bass). */
export function subOf(abs: number[]): number | null {
  const pw = (lo: number, hi: number) => THIRD_HZ.reduce((a, hz, b) => a + (hz >= lo && hz <= hi && Number.isFinite(abs[b]) ? 10 ** (abs[b] / 10) : 0), 0);
  const sub = pw(0, 31.5), bass = pw(50, 100), all = pw(0, 1e9);
  return bass > 1e-6 * all ? r1(10 * Math.log10(sub / bass + 1e-9)) : null;
}

// ---------- 2. Tilt ----------

export type Tilt = {
  /** dB per octave, 500 Hz-10 kHz on 1/3-octave bands (pink noise 0, white +3; mixes fall, darker ones more). */
  dbPerOct: number;
  /** dB over the mids' own line (500 Hz-2 kHz carried on): low-mids 200-500 Hz (mud), 2-5 kHz (harshness), lows 40-100 Hz, air 12.5-16 kHz. */
  mudDb: number; harshDb: number; lowDb: number; airDb: number;
};
const inMud = (hz: number) => hz >= 200 && hz < 500, inHarsh = (hz: number) => hz >= 2000 && hz < 5000;
/**
 * The slope of a spectrum (`db` per band at `hz`, any scale; 1/3-octave bands by default) and its bumps. The slope
 * is fitted on 500 Hz-10 kHz without 2-5 kHz. The bumps are against the mids' own line (500 Hz-2 kHz) carried up
 * and down: neither the kick and bass (a louder kick moved a line fitted from 100 Hz by 2 dB an octave) nor the
 * hats and air (soft hats moved one fitted to 10 kHz by 4 dB) can move it, and a pad rolling off above 2 kHz
 * reads under its line, not harsh. Octave bands (togeda-render analyze) work too.
 */
export function tiltOf(db: number[], hz: number[] = THIRD_HZ): Tilt | null {
  const pts = hz.map((f, b) => ({ x: Math.log2(f / 1000), y: db[b], f })).filter((p) => Number.isFinite(p.y) && p.y > -150);
  const lineOf = (ps: typeof pts) => {
    if (ps.length < 2) return null;
    const mx = ps.reduce((a, p) => a + p.x, 0) / ps.length, my = ps.reduce((a, p) => a + p.y, 0) / ps.length;
    const sxx = ps.reduce((a, p) => a + (p.x - mx) ** 2, 0), sxy = ps.reduce((a, p) => a + (p.x - mx) * (p.y - my), 0);
    const k = sxx > 0 ? sxy / sxx : 0;
    return { k, at: (x: number) => my + k * (x - mx) };
  };
  const whole = lineOf(pts.filter((p) => p.f >= 500 && p.f <= 10000 && !inHarsh(p.f)));
  const mids = lineOf(pts.filter((p) => p.f >= 500 && p.f < 2000));
  if (!whole || !mids || pts.filter((p) => p.f >= 500 && p.f <= 10000).length < 4) return null;
  const bump = (pick: (f: number) => boolean) => { const ps = pts.filter((p) => pick(p.f)); return ps.length ? r1(10 * Math.log10(ps.reduce((a, p) => a + 10 ** ((p.y - mids.at(p.x)) / 10), 0) / ps.length)) : 0; };
  return { dbPerOct: r1(whole.k), mudDb: bump(inMud), harshDb: bump(inHarsh), lowDb: bump((f) => f >= 40 && f < 100), airDb: bump((f) => f >= 12500) };
}

// ---------- 3. Roughness ----------

function fft(re: Float64Array, im: Float64Array) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) { let bit = n >> 1; for (; j & bit; bit >>= 1) j ^= bit; j ^= bit; if (i < j) { let t = re[i]; re[i] = re[j]; re[j] = t; t = im[i]; im[i] = im[j]; im[j] = t; } }
  const tw = twiddles(n);
  for (let len = 2; len <= n; len <<= 1) {
    const half = len >> 1, step = n / len;
    for (let i = 0; i < n; i += len) for (let k = 0; k < half; k++) {
      const wr = tw.c[k * step], wi = tw.s[k * step], u = i + k, v = u + half;
      const vr = re[v] * wr - im[v] * wi, vi = re[v] * wi + im[v] * wr;
      re[v] = re[u] - vr; im[v] = im[u] - vi; re[u] += vr; im[u] += vi;
    }
  }
}
const TW = new Map<number, { c: Float64Array; s: Float64Array }>();
function twiddles(n: number) {
  let t = TW.get(n);
  if (!t) { t = { c: new Float64Array(n / 2), s: new Float64Array(n / 2) }; for (let k = 0; k < n / 2; k++) { t.c[k] = Math.cos((-2 * Math.PI * k) / n); t.s[k] = Math.sin((-2 * Math.PI * k) / n); } TW.set(n, t); }
  return t;
}
/** Glasberg and Moore's equivalent rectangular bandwidth (Hz) at `hz`, and the ERB-number scale. */
export const erbOf = (hz: number) => 24.7 * (4.37 * (hz / 1000) + 1);
const erbNumber = (hz: number) => 21.4 * Math.log10(4.37e-3 * hz + 1), fromErbNumber = (e: number) => (10 ** (e / 21.4) - 1) / 4.37e-3;
/**
 * The modulation weighting: at 1 kHz and up a peak at 70 Hz, half at 35 and 140 Hz, little under 15 or over 300 Hz;
 * lower channels peak lower (about 55 Hz at 500 Hz, 35 Hz at 125 Hz: Zwicker and Fastl's roughness against
 * carrier), so two close notes in the mids beating 20-30 Hz apart count, as Plomp and Levelt heard them.
 */
export const modPeak = (fc: number) => 70 * Math.min(1, (fc / 1000) ** 0.35);
export const modWeight = (fm: number, fc = 1000) => (fm <= 0 ? 0 : Math.exp(-(Math.log2(fm / modPeak(fc)) ** 2) / (2 * 0.85 ** 2)));

const nextPow2 = (n: number) => 2 ** Math.ceil(Math.log2(n));
let ASPER = 0;  // the scale that makes the reference read 1 (calibrate() sets it on first use)

/**
 * Roughness of each whole second of a mono signal (asper; 0 for a clean sine, 1 for the reference: 1 kHz at a
 * steady level, 100% AM at 70 Hz). Channels 1 ERB apart from 50 Hz to 12 kHz; each second is one block. Seconds
 * shorter than half a second at the end are left out.
 */
export function roughSeconds(x: Float32Array, rate: number): number[] {
  if (!ASPER) calibrate();
  const N = nextPow2(rate * 1.25), B = 2048, hop = N / B, env = 1024;
  const out: number[] = [];
  const lo = erbNumber(50), hi = erbNumber(Math.min(12000, rate * 0.45));
  const fcs: number[] = [];
  for (let e = lo; e <= hi; e += 1) fcs.push(fromErbNumber(e));
  const re = new Float64Array(N), im = new Float64Array(N), zr = new Float64Array(B), zi = new Float64Array(B);
  const er = new Float64Array(env), ei = new Float64Array(env);
  const binHz = rate / N, modHz = rate / hop / env;
  const W = fcs.map((fc) => Float64Array.from({ length: env }, (_, k) => modWeight((k <= env / 2 ? k : env - k) * modHz, fc)));
  // Only the middle of the block's envelope: clear of the taper at either end (10% each).
  const usable = Math.floor(rate / hop), from = Math.max(0, Math.floor((usable - env) / 2));
  for (let s = 0; (s + 0.5) * rate <= x.length; s++) {
    const a = s * rate, n = Math.min(rate, x.length - a);
    if (n < env * hop * 0.9) break;
    re.fill(0); im.fill(0);
    const taper = Math.floor(n * 0.1);
    for (let i = 0; i < n; i++) { const w = i < taper ? 0.5 - 0.5 * Math.cos((Math.PI * i) / taper) : i >= n - taper ? 0.5 - 0.5 * Math.cos((Math.PI * (n - 1 - i)) / taper) : 1; re[i] = x[a + i] * w; }
    fft(re, im);
    const chans: { m: Float64Array; level: number; mean: number }[] = [];
    for (let ci = 0; ci < fcs.length; ci++) {
      const fc = fcs[ci], Wc = W[ci], bw = 1.019 * erbOf(fc), kc = Math.round(fc / binHz);
      zr.fill(0); zi.fill(0);
      for (let j = -B / 2; j < B / 2; j++) {
        const k = kc + j;
        if (k <= 0 || k >= N / 2) continue;
        const g = (1 + ((k * binHz - fc) / bw) ** 2) ** -2;  // a 4th-order gammatone's magnitude
        if (g < 1e-4) continue;
        const idx = (j + B) % B;
        // Inverse FFT through the forward one (conjugate in, conjugate out): only the magnitude is kept.
        zr[idx] = re[k] * g; zi[idx] = -im[k] * g;
      }
      fft(zr, zi);
      // The envelope's middle, its slow trend taken off (a line), then weighted by modulation rate.
      let mean = 0;
      for (let i = 0; i < env; i++) { const v = Math.hypot(zr[from + i], zi[from + i]); er[i] = v; mean += v; }
      mean /= env;
      let sx = 0, sxy = 0;
      for (let i = 0; i < env; i++) { const t = i - env / 2; sx += t * t; sxy += t * (er[i] - mean); }
      const slope = sx ? sxy / sx : 0;
      for (let i = 0; i < env; i++) { er[i] = er[i] - mean - slope * (i - env / 2); ei[i] = 0; }
      fft(er, ei);
      for (let k = 0; k < env; k++) { er[k] *= Wc[k]; ei[k] *= -Wc[k]; }
      fft(er, ei);
      const m = new Float64Array(env);
      for (let i = 0; i < env; i++) m[i] = er[i] / env;
      chans.push({ m, level: mean * mean, mean });
    }
    const top = Math.max(...chans.map((c) => c.level), 1e-30);
    let R = 0;
    for (let c = 0; c < chans.length; c++) {
      const ch = chans[c], ldb = 10 * Math.log10(ch.level / top + 1e-30);
      if (ldb < -30 || ch.mean <= 0) continue;
      // Depth: √2 × rms of the weighted envelope over its mean (a sine of depth m reads m).
      let sq = 0;
      for (let i = 0; i < env; i++) sq += ch.m[i] * ch.m[i];
      const depth = Math.min(1.2, (Math.SQRT2 * Math.sqrt(sq / env)) / ch.mean);
      const corr = (o: number) => {
        const d = chans[c + o];
        if (!d) return 1;
        let p = 0, q = 0, pq = 0;
        for (let i = 0; i < env; i++) { p += ch.m[i] ** 2; q += d.m[i] ** 2; pq += ch.m[i] * d.m[i]; }
        return p > 0 && q > 0 ? Math.max(0, pq / Math.sqrt(p * q)) : 0;
      };
      // Audible channels count by level: full from 10 dB under the loudest, none at 30 dB under.
      const audible = Math.min(1, (ldb + 30) / 20);
      R += (depth * corr(-1) * corr(1) * audible) ** 2;
    }
    out.push(R);
  }
  return out.map((r) => Math.round((r / ASPER) * 100) / 100);
}
// The reference: 1 kHz, 100% AM at 70 Hz, 2 s at 48 kHz. Measured on the first roughness asked, not at
// import (about 80 ms that every command paid). Its own pass reads with ASPER 1.
function calibrate() {
  const rate = 48000, x = Float32Array.from({ length: 2 * rate }, (_, i) => 0.25 * (1 + Math.cos((2 * Math.PI * 70 * i) / rate)) * Math.sin((2 * Math.PI * 1000 * i) / rate));
  ASPER = 1;
  const r = roughSeconds(x, rate);
  ASPER = Math.max(1e-6, r.reduce((a, b) => a + b, 0) / r.length);
}
/** A whole signal's roughness: the louder half of its seconds' median and its worst second (asper). */
export function roughOf(x: Float32Array, rate: number): { median: number; worst: number } {
  const r = roughSeconds(x, rate);
  if (!r.length) return { median: 0, worst: 0 };
  const s = [...r].sort((a, b) => a - b);
  return { median: s[Math.floor(s.length / 2)], worst: s[s.length - 1] };
}

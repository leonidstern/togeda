// Frequencies (Leo 2026-11-28, "for frequencies no?", with item 3 of "2,3,5"): plain DSP on bounced WAVs, no
// learned models. A part's 1/3-octave spectrum (the ISO bands 25 Hz to 16 kHz, as togeda-render's ear `third`),
// second by second too, for the audition's vetoes: the worst second's level, mud (200-500 Hz), harshness (2-5 kHz)
// and roughness, and a held note's pitch wobble. Then the overlap and
// masking map between parts heard as stems: per band, who shares energy there and how many dB each is buried.
// Since 2026-11-29 (the music perception recs 1-3, hearing.ts) the vetoes judge mud and harshness as the ear hears
// them (their share of the loudness in sones and their bump over the mids' line) and roughness in asper; the old
// shares and the flutter stay in each second's row for comparing.
import { readFileSync } from "node:fs";
import { heardOf, roughSeconds, tiltOf } from "./hearing";

import { THIRD_HZ } from "./hearing";
export { THIRD_HZ };

/** A spectrum's centroid (Hz) from absolute 1/3-octave levels. */
export const centroidOf = (abs: number[]) => { let w = 0, a = 0; abs.forEach((d, b) => { const p = 10 ** (d / 10); w += p * THIRD_HZ[b]; a += p; }); return a ? w / a : 0; };
/** A WAV's channels as floats (PCM 16, 24 or 32 bits, or 32-bit float). */
export function readWav(file: string): { rate: number; ch: Float32Array[] } {
  const b = readFileSync(file);
  if (b.toString("ascii", 0, 4) !== "RIFF" || b.toString("ascii", 8, 12) !== "WAVE") throw new Error(`${file}: not a WAV`);
  let at = 12, fmt = 1, chans = 2, rate = 48000, bits = 16;
  while (at + 8 <= b.length) {
    const id = b.toString("ascii", at, at + 4), len = b.readUInt32LE(at + 4), body = at + 8;
    if (id === "fmt ") { fmt = b.readUInt16LE(body); chans = b.readUInt16LE(body + 2); rate = b.readUInt32LE(body + 4); bits = b.readUInt16LE(body + 14); if (fmt === 0xfffe) fmt = b.readUInt16LE(body + 24); }
    if (id === "data") {
      const bytes = bits / 8, n = Math.floor(Math.min(len, b.length - body) / (bytes * chans)), ch = Array.from({ length: chans }, () => new Float32Array(n));
      for (let i = 0; i < n; i++) for (let c = 0; c < chans; c++) {
        const o = body + (i * chans + c) * bytes;
        ch[c][i] = fmt === 3 ? (bits === 64 ? b.readDoubleLE(o) : b.readFloatLE(o)) : bits === 16 ? b.readInt16LE(o) / 32768 : bits === 24 ? b.readIntLE(o, 3) / 8388608 : b.readInt32LE(o) / 2147483648;
      }
      return { rate, ch };
    }
    at = body + len + (len & 1);
  }
  throw new Error(`${file}: no audio`);
}
export const monoOf = (ch: Float32Array[]) => (ch.length === 1 ? ch[0] : Float32Array.from(ch[0], (v, i) => (v + ch[1][i]) / 2));

function fft(re: Float64Array, im: Float64Array) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) { let bit = n >> 1; for (; j & bit; bit >>= 1) j ^= bit; j ^= bit; if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; } }
  for (let len = 2; len <= n; len <<= 1) {
    const a = (-2 * Math.PI) / len, wr = Math.cos(a), wi = Math.sin(a);
    for (let i = 0; i < n; i += len) {
      let cr = 1, ci = 0;
      for (let k = 0; k < len / 2; k++) {
        const ur = re[i + k], ui = im[i + k], vr = re[i + k + len / 2] * cr - im[i + k + len / 2] * ci, vi = re[i + k + len / 2] * ci + im[i + k + len / 2] * cr;
        re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + len / 2] = ur - vr; im[i + k + len / 2] = ui - vi;
        const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t;
      }
    }
  }
}

/** Per 1-second window: power in each 1/3-octave band (absolute, the WAV's own scale). 8192-point frames, half overlapped. */
export function thirdsPerSecond(x: Float32Array, rate: number): number[][] {
  const M = 8192, H = 4096, w = Float64Array.from({ length: M }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (M - 1)));
  const edges = THIRD_HZ.map((hz) => [hz / 2 ** (1 / 6), hz * 2 ** (1 / 6)]);
  const binBand = Int16Array.from({ length: M / 2 }, (_, k) => { const hz = (k * rate) / M; return edges.findIndex(([lo, hi]) => hz >= lo && hz < hi); });
  const secs: number[][] = [], count: number[] = [];
  const re = new Float64Array(M), im = new Float64Array(M);
  for (let at = 0; at + M <= x.length; at += H) {
    for (let i = 0; i < M; i++) { re[i] = x[at + i] * w[i]; im[i] = 0; }
    fft(re, im);
    const s = Math.floor((at + M / 2) / rate);
    while (secs.length <= s) { secs.push(new Array(THIRD_HZ.length).fill(0)); count.push(0); }
    for (let k = 1; k < M / 2; k++) { const b = binBand[k]; if (b >= 0) secs[s][b] += (re[k] * re[k] + im[k] * im[k]) / (M * M); }
    count[s]++;
  }
  return secs.map((v, i) => v.map((p) => (count[i] ? p / count[i] : 0)));
}
const db = (p: number) => 10 * Math.log10(p + 1e-14);
/** The average spectrum over seconds, absolute dB per band. */
export const average = (secs: number[][]) => THIRD_HZ.map((_, b) => db(secs.reduce((a, s) => a + s[b], 0) / Math.max(1, secs.length)));
/** A spectrum against its own whole (dB under the total), as togeda-render's ear `third`. */
export const relative = (abs: number[]) => { const all = abs.reduce((a, d) => a + 10 ** (d / 10), 0); return abs.map((d) => Math.round((d - 10 * Math.log10(all + 1e-14)) * 10) / 10); };

/**
 * The level's flutter at 20-90 Hz (dB), as togeda-render's ear `dirt.rough`: 21 ms Hann-windowed frames every
 * 5.3 ms (a low note's period ripple stays under the window), each against its ±25 ms mean, in one second.
 */
function flutter(x: Float32Array, rate: number, from: number, to: number): number {
  const M = 1024, H = 256, w = Float64Array.from({ length: M }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (M - 1))), lv: number[] = [];
  for (let at = from; at + M <= to; at += H) { let s = 0; for (let i = 0; i < M; i++) s += (x[at + i] * w[i]) ** 2; lv.push(db(s / M)); }
  const k5 = Math.max(2, Math.round((0.025 * rate) / H));
  let sq = 0, n = 0;
  for (let i = k5; i + k5 < lv.length; i++) { let m = 0; for (let k = -k5; k <= k5; k++) m += lv[i + k]; m /= 2 * k5 + 1; if (lv[i] > -60) { sq += (lv[i] - m) ** 2; n++; } }
  return n ? Math.sqrt(sq / n) : 0;
}

export type Second = {
  level: number; mud: number; harsh: number; rough: number;
  /** As heard (hearing.ts): 200-500 Hz's and 2-5 kHz's share of the loudness, their bumps over the mids' line (dB), roughness in asper (null when not read). */
  heardMud: number; heardHarsh: number; mudDb: number; harshDb: number; asper: number | null;
};
export type Seconds = Second[];
/**
 * Each second's level (dB RMS), mud and harshness (old shares, and as heard), roughness (the old flutter, and in
 * asper unless `rough: false`: a mix's or a hit's roughness isn't judged, and it costs about 25 ms a second);
 * quiet seconds (40 dB under the loudest) left out.
 */
export function seconds(x: Float32Array, rate: number, secs = thirdsPerSecond(x, rate), o: { rough?: boolean } = {}): Seconds {
  const band = (s: number[], lo: number, hi: number) => s.reduce((a, p, b) => a + (THIRD_HZ[b] >= lo && THIRD_HZ[b] < hi ? p : 0), 0);
  const asper = o.rough === false ? [] : roughSeconds(x, rate);
  const rows = secs.map((s, i) => {
    let e = 0; const a = i * rate, z = Math.min(x.length, a + rate);
    for (let k = a; k < z; k++) e += x[k] * x[k];
    const all = s.reduce((p, q) => p + q, 0) || 1e-14, abs = s.map((p) => db(p)), h = heardOf(abs), t = tiltOf(abs);
    return { level: db(e / Math.max(1, z - a)), mud: band(s, 200, 500) / all, harsh: band(s, 2000, 5000) / all, rough: flutter(x, rate, a, z),
      heardMud: h.mud, heardHarsh: h.harsh, mudDb: t?.mudDb ?? 0, harshDb: t?.harshDb ?? 0, asper: asper[i] ?? null };
  });
  const top = Math.max(...rows.map((r) => r.level));
  return rows.filter((r) => r.level > top - 40);
}

/** A held note's pitch wobble (cents, the spread around its median over the voiced frames), by autocorrelation. */
export function pitchWobble(x: Float32Array, rate: number, from = 0, to = x.length): { cents: number; hz: number } | null {
  // (At most 40 frames, spread over the note: each costs about 2 million steps.)
  const N = 2048, hop = Math.max(1024, Math.floor((to - from) / 40)), found: number[] = [];
  for (let at = from; at + N <= to; at += hop) {
    let e = 0; for (let i = 0; i < N; i++) e += x[at + i] ** 2;
    if (e / N < 1e-6) continue;
    // YIN's difference function, cumulative mean normalized, first dip under 0.15 between 50 Hz and 1 kHz.
    const lo = Math.floor(rate / 1000), hi = Math.floor(rate / 50), d = new Float64Array(hi + 1);
    for (let t = lo; t <= hi; t++) { let s = 0; for (let i = 0; i < N - hi; i++) { const q = x[at + i] - x[at + i + t]; s += q * q; } d[t] = s; }
    let run = 0, best = -1;
    for (let t = 1; t <= hi; t++) { if (t < lo) { run += d[t]; continue; } run += d[t]; const nd = (d[t] * t) / (run || 1); if (nd < 0.15) { while (t + 1 <= hi && d[t + 1] < d[t]) t++; best = t; break; } }
    if (best > 0) found.push(rate / best);
  }
  if (found.length < 4) return null;
  const med = [...found].sort((a, b) => a - b)[Math.floor(found.length / 2)], cents = found.map((f) => 1200 * Math.log2(f / med)).filter((c) => Math.abs(c) < 600);
  return { cents: Math.round(Math.sqrt(cents.reduce((a, c) => a + c * c, 0) / Math.max(1, cents.length))), hz: Math.round(med) };
}

/**
 * Ceilings a candidate may not pass (vetoes, before any ranking). Mud and harshness as heard: a share of the
 * loudness heard and a bump over the mids' line, both past their ceilings (pink noise holds 0.29 of its loudness at
 * 2-5 kHz with no bump; vibe-bench's bright saw chords 0.34 with 9 dB). Roughness in asper: a clean triad of saws
 * 0.05, two sines a semitone apart 0.13, a fifth of saws at C2 0.2-0.3, a major third at C0 0.7.
 */
export const CEIL = { heardMud: 0.3, mudDb: 8, heardHarsh: 0.4, harshDb: 6, asper: [0.3, 0.5], spikeDb: 12, wobbleCents: 40, clip: 0.999 };
type Worst = { level: number; mud: number; harsh: number; rough: number; heardMud: number; heardHarsh: number; mudDb: number; harshDb: number; asper: number | null };
/**
 * The worst second and why a candidate is out (none: it's in). `pure`: a profile heard as Pure gets lower ceilings.
 * What is judged where: mud only for a whole mix (`mix`), since a bass or a pad alone lives there; roughness only for
 * held parts (`held`), since a hit's own attack is a flutter; harshness not for hits (`hit`: a rim or a shaker lives
 * at 2-5 kHz). A second is harsh (or muddy) only when both its share heard and its bump are over their ceilings.
 */
export function vetoes(secs: Seconds, o: { pure?: boolean; peak?: number; wobble?: { cents: number } | null; pitched?: boolean; mix?: boolean; held?: boolean; hit?: boolean; spike?: boolean; cen?: number | null } = {}): { worst: Worst; why: string[] } {
  const why: string[] = [], mx = (k: "level" | "mud" | "harsh" | "rough" | "heardMud" | "heardHarsh" | "mudDb" | "harshDb") => (secs.length ? Math.max(...secs.map((s) => s[k])) : 0);
  const levels = secs.map((s) => s.level).sort((a, b) => a - b), p75 = levels[Math.floor(levels.length * 0.75)] ?? -120;
  const k = o.pure ? 0.85 : 1, r2 = (x: number) => Math.round(x * 100) / 100, r1 = (x: number) => Math.round(x * 10) / 10;
  const asp = secs.map((s) => s.asper).filter((x): x is number => x !== null);
  const worst: Worst = { level: r1(mx("level")), mud: r2(mx("mud")), harsh: Math.round(mx("harsh") * 1000) / 1000, rough: r2(mx("rough")),
    heardMud: r2(mx("heardMud")), heardHarsh: r2(mx("heardHarsh")), mudDb: r1(mx("mudDb")), harshDb: r1(mx("harshDb")), asper: asp.length ? r2(Math.max(...asp)) : null };
  // The worst second that passes both of a pair's ceilings.
  const both = (a: "heardMud" | "heardHarsh", b: "mudDb" | "harshDb", ca: number, cb: number) => secs.filter((s) => s[a] > ca && s[b] > cb).sort((x, y) => y[a] - x[a])[0];
  if (o.mix) {
    const m = both("heardMud", "mudDb", CEIL.heardMud * k, CEIL.mudDb * k);
    if (m) why.push(`mud: 200-500 Hz holds ${Math.round(m.heardMud * 100)}% of what's heard, ${r1(m.mudDb)} dB over the mids' line, in its worst second (ceilings ${Math.round(CEIL.heardMud * k * 100)}%, ${r1(CEIL.mudDb * k)} dB)`);
  }
  // (A part whose tone sits at 1.5 kHz or over has its own notes at 2-5 kHz: that's its register, not harshness.)
  if (!o.hit && (o.cen ?? 0) < 1500) {
    const h = both("heardHarsh", "harshDb", CEIL.heardHarsh * k, CEIL.harshDb * k);
    if (h) why.push(`harsh: 2-5 kHz holds ${Math.round(h.heardHarsh * 100)}% of what's heard, ${r1(h.harshDb)} dB over the mids' line, in its worst second (ceilings ${Math.round(CEIL.heardHarsh * k * 100)}%, ${r1(CEIL.harshDb * k)} dB)`);
  }
  const ca = CEIL.asper[o.pure ? 0 : 1];
  if (o.held && worst.asper !== null && worst.asper > ca) why.push(`rough ${worst.asper} asper in its worst second (ceiling ${ca})`);
  // A spike: one second far over the loud three quarters (a probe of soft and loud notes, or an impact, passes `spike: false`).
  if (o.spike !== false && worst.level - p75 > CEIL.spikeDb) why.push(`a second ${Math.round(worst.level - p75)} dB over its loudest quarter (a spike)`);
  if ((o.peak ?? 0) >= CEIL.clip) why.push("clips");
  if (o.pitched && o.wobble && o.wobble.cents > CEIL.wobbleCents) why.push(`pitch wobbles ${o.wobble.cents} cents on a held note`);
  return { worst, why };
}

export type Part = { name: string; db: number[] };
/**
 * Overlap and masking between parts (each part's absolute 1/3-octave levels as heard in the mix): per band, the
 * parts within 15 dB of its loudest share it; a part is buried by the others' sum there (dB, positive = buried).
 * A clash: a part buried by 3 dB or more in a band holding 5% or more of its own energy, by the loudest other part
 * there (the masker, which holds 5% of its own energy there too: both live in that band); per pair its worst band,
 * ranked by how much of the hidden part goes (its share there times how deep it's buried, up to 20 dB).
 */
export function maskingMap(parts: Part[]) {
  const pow = (d: number) => 10 ** (d / 10);
  const share = parts.map((p) => { const all = p.db.reduce((a, d) => a + pow(d), 0) || 1e-14; return p.db.map((d) => pow(d) / all); });
  const bands = THIRD_HZ.map((hz, b) => {
    const lv = parts.map((p) => p.db[b]), top = Math.max(...lv);
    const sharing = parts.filter((_, i) => lv[i] > top - 15 && lv[i] > -100).map((p) => p.name);
    const buried = parts.map((p, i) => { const others = parts.reduce((a, q, j) => a + (j === i ? 0 : pow(q.db[b])), 0); return { name: p.name, db: Math.round((10 * Math.log10(others + 1e-14) - lv[i]) * 10) / 10 }; });
    return { hz, sharing, loudest: parts[lv.indexOf(top)]?.name ?? "", buried };
  });
  const worst = new Map<string, { hz: number; a: string; b: string; gapDb: number; shareA: number; shareB: number; masker: string; buriedDb: number; severity: number }>();
  for (let b = 0; b < THIRD_HZ.length; b++) for (let i = 0; i < parts.length; i++) {
    const bur = bands[b].buried[i].db;
    if (bur < 3 || share[i][b] < 0.05) continue;
    // The masker: the loudest other part in this band.
    let j = -1;
    for (let k = 0; k < parts.length; k++) if (k !== i && (j < 0 || parts[k].db[b] > parts[j].db[b])) j = k;
    if (j < 0 || share[j][b] < 0.05) continue;
    const severity = Math.round(share[i][b] * Math.min(20, bur) / 20 * 1000) / 1000, key = `${parts[i].name}|${parts[j].name}`;
    if ((worst.get(key)?.severity ?? -1) >= severity) continue;
    worst.set(key, { hz: THIRD_HZ[b], a: parts[j].name, b: parts[i].name, gapDb: Math.round((parts[j].db[b] - parts[i].db[b]) * 10) / 10, shareA: Math.round(share[j][b] * 100) / 100, shareB: Math.round(share[i][b] * 100) / 100, masker: parts[j].name, buriedDb: bur, severity });
  }
  const clashes = [...worst.values()];
  clashes.sort((x, y) => y.severity - x.severity);
  // How much each part hides the others: the others' energy in bands where it's the loudest, weighted by their shares.
  const hides = parts.map((p, i) => ({ name: p.name, share: Math.round(parts.reduce((a, _, j) => a + (j === i ? 0 : THIRD_HZ.reduce((s, _2, b) => s + (bands[b].loudest === p.name && parts[i].db[b] - parts[j].db[b] > 3 ? share[j][b] : 0), 0)), 0) / Math.max(1, parts.length - 1) * 100) / 100 }));
  const hidden = parts.map((p, i) => ({ name: p.name, share: Math.round(THIRD_HZ.reduce((s, _, b) => s + (bands[b].buried[i].db > 3 ? share[i][b] : 0), 0) * 100) / 100 }));
  return { bands, clashes, hides, hidden };
}

/**
 * A clash's fixes (`a` hides `b` at `hz`), as togeda commands, the likeliest first: when the hidden part matters more
 * (it enters earlier: `rank` lower), a cut on the masker there; a register move of the hidden part (tonal parts); a
 * patch for the hidden part ranked away from that band; else a cut on the hidden part, which then gives way.
 */
export function fixesFor(c: { hz: number; a: string; b: string; masker: string }, rank: (name: string) => number, project: string, tonal: (name: string) => boolean): string[] {
  const q = JSON.stringify(project), out: string[] = [], masker = c.a, hidden = c.b;
  const cut = (who: string, why: string) => `togeda match ${q} --track ${JSON.stringify(who)} --cut ${c.hz} --db -4   (${why})`;
  if (rank(hidden) <= rank(masker)) out.push(cut(masker, `a cut on ${masker} at ${c.hz} Hz, to let ${hidden} through`));
  if (tonal(hidden)) out.push(`togeda transform ${q} ${JSON.stringify(hidden)} transpose --semitones ${c.hz < 500 ? 12 : -12}   (${hidden} an octave ${c.hz < 500 ? "up" : "down"}, out of ${c.hz} Hz)`);
  out.push(`togeda fx ${q} ${JSON.stringify(hidden)} patch 1 --like <profile> --audition 6 --avoid ${c.hz}   (another patch for ${hidden}, ranked away from ${c.hz} Hz)`);
  if (rank(hidden) > rank(masker)) out.push(cut(masker, `a cut on ${masker} at ${c.hz} Hz (${hidden} matters less: or leave it under)`));
  return out;
}

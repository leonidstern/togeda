// Consonance from the notes (Leo 2026-11-29, rec 5 on the music perception page): what a set of notes sounding at
// once does to the ear, before anything is bounced. Plain formulas, no learned models:
//  - roughness: Sethares' fit of Plomp and Levelt's curve summed over every pair of partials (6 harmonics each,
//    falling 0.88 a step), so close notes and low close voicings beat; 0 for one note, a minor second near 1.
//  - periodicity: Stolzenburg's relative periodicity (2015), how many periods of the lowest note pass before the
//    chord repeats (each interval as the simplest fraction within 1%): major 4, minor 10, diminished 60; its
//    log2 ranks chords as listeners do and stands in for harmonicity (McDermott, Lehr and Oxenham 2010).
//  - close low voicings: two notes under middle C whose fundamentals are nearer than 3/4 of an ERB (Glasberg and
//    Moore), the lower interval limits arrangers learn by ear (in Togeda's names a major third under about A1, a
//    minor third under about E2): the usual start of mud in an arrangement.
// Pitches are MIDI numbers (C3 = 60 is middle C, as everywhere in Togeda; 440 Hz = 69).

const hz = (p: number) => 440 * 2 ** ((p - 69) / 12);
const PARTIALS = 6, FALL = 0.88;

/** Sethares' dissonance of two pure partials (Hz, amplitudes). */
function pairRough(f1: number, f2: number, a1: number, a2: number): number {
  const lo = Math.min(f1, f2), d = Math.abs(f2 - f1), s = 0.24 / (0.0207 * lo + 18.96);
  return Math.min(a1, a2) * (Math.exp(-3.5 * s * d) - Math.exp(-5.75 * s * d));
}
/** The roughness of two harmonic notes (MIDI pitches, loudness 0-1 each), over every pair of their partials. */
export function notePairRough(p: number, q: number, va = 1, vb = 1): number {
  let r = 0;
  for (let i = 1; i <= PARTIALS; i++) for (let j = 1; j <= PARTIALS; j++) r += pairRough(hz(p) * i, hz(q) * j, va * FALL ** (i - 1), vb * FALL ** (j - 1));
  return r;
}
// A minor second at middle C (each note full): the scale's 1.
const M2 = notePairRough(60, 61);

/** The roughness of notes sounding together (0 for one note; a minor second at middle C is 1). */
export function chordRough(pitches: number[], vel: number[] = []): number {
  let r = 0;
  for (let i = 0; i < pitches.length; i++) for (let j = i + 1; j < pitches.length; j++) {
    if (pitches[i] === pitches[j]) continue;
    r += notePairRough(pitches[i], pitches[j], vel[i] ?? 1, vel[j] ?? 1);
  }
  return Math.round((r / M2) * 100) / 100;
}

/** The simplest fraction within `tol` of `x` (denominators to 128): its denominator. */
function denominator(x: number, tol = 0.01): number {
  for (let q = 1; q <= 128; q++) { const p = Math.round(x * q); if (p > 0 && Math.abs(p / q - x) / x <= tol) return q; }
  return 128;
}
const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);
/** Stolzenburg's relative periodicity: periods of the lowest note until the notes all line up again (1 for one note or octaves). */
export function periodicity(pitches: number[]): number {
  const ps = [...new Set(pitches)].sort((a, b) => a - b);
  if (ps.length < 2) return 1;
  let l = 1;
  for (const p of ps.slice(1)) { const q = denominator(2 ** ((p - ps[0]) / 12)); l = (l * q) / gcd(l, q); if (l > 1e6) return 1e6; }
  return l;
}

const NAMES = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
const nameOf = (p: number) => `${NAMES[((p % 12) + 12) % 12]}${Math.floor(p / 12) - 2}`;
const INTERVALS = ["unison", "minor second", "second", "minor third", "major third", "fourth", "tritone", "fifth", "minor sixth", "sixth", "minor seventh", "major seventh"];
const erb = (f: number) => 24.7 * (4.37 * (f / 1000) + 1);
/** Pairs of notes under middle C (C3) closer than 3/4 of an ERB at their middle: "C1 and E1 (major third)". */
export function closeLowPairs(pitches: number[]): string[] {
  const ps = [...new Set(pitches)].sort((a, b) => a - b), out: string[] = [];
  for (let i = 0; i < ps.length; i++) for (let j = i + 1; j < ps.length; j++) {
    const a = ps[i], b = ps[j];
    if (a >= 60 || b - a >= 12 || b === a) continue;
    const fa = hz(a), fb = hz(b);
    if (fb - fa < 0.75 * erb((fa + fb) / 2)) out.push(`${nameOf(a)} and ${nameOf(b)} (${INTERVALS[(b - a) % 12]})`);
  }
  return out;
}

export type Sounding = { p: number; s: number; e: number; v?: number };
/**
 * A stretch of notes (start `s`, end `e` in any time unit) read every time the sounding set changes: roughness and
 * periodicity weighted by how long each set lasts, the worst moment, and the close low pairs.
 */
export function consonanceOf(notes: Sounding[], from: number, to: number) {
  const cuts = [...new Set([from, to, ...notes.flatMap((n) => [n.s, n.e]).filter((t) => t > from && t < to)])].sort((a, b) => a - b);
  let rough = 0, per = 0, len = 0, worst = 0;
  const low = new Set<string>();
  for (let k = 0; k + 1 < cuts.length; k++) {
    const a = cuts[k], b = cuts[k + 1], on = notes.filter((n) => n.s <= a && n.e >= b);
    if (on.length < 2) continue;
    const r = chordRough(on.map((n) => n.p), on.map((n) => (n.v ?? 100) / 127)), q = Math.log2(periodicity(on.map((n) => n.p)));
    rough += r * (b - a); per += q * (b - a); len += b - a; worst = Math.max(worst, r);
    for (const x of closeLowPairs(on.map((n) => n.p))) low.add(x);
  }
  return { rough: len ? Math.round((rough / len) * 100) / 100 : 0, worstRough: worst, periodicity: len ? Math.round((per / len) * 10) / 10 : 0, low: [...low] };
}

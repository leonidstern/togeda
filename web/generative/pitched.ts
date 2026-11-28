// Pitched generators (Leo 2026-11-28, "do recs" 4): basslines that lock to a kick (on it, or in its gaps),
// Euclidean arps on chord tones, and melodies grown from a motif, all in the key and over the 4-bar
// progression the rules use. Pure.
import { euclid } from "./algos";
import { K, seeded, type Key, type NoteIn } from "./common";
import { progression } from "./rules";
import { bassPitch, chordClasses, voicing } from "./score";

const SCALE = { minor: [0, 2, 3, 5, 7, 8, 10], major: [0, 2, 4, 5, 7, 9, 11] };
/** The kick's 16th steps in each bar of some drum notes (General MIDI 35/36). */
export function kickSteps(drums: NoteIn[], bars: number): number[][] {
  const out: number[][] = Array.from({ length: bars }, () => []);
  for (const n of drums) if (Number(n.pitch) === K || Number(n.pitch) === 35) { const s = Math.round(n.at * 4), b = Math.floor(s / 16); if (b >= 0 && b < bars) out[b].push(s % 16); }
  return out;
}
/**
 * A bassline locked to a kick: `on` plays the chord's root with every kick (the classic house and techno
 * lock), `gaps` plays in the 8ths the kick leaves free (offbeat, rolling feel), an octave up on offbeats.
 */
export function bassFromKick(kicks: number[][], key: Key, mode: "on" | "gaps"): NoteIn[] {
  const prog = progression(key), base = 36 + key.root, out: NoteIn[] = [];
  kicks.forEach((ks, b) => {
    const h = key.chordAt?.(b), r = h ? bassPitch(h) : base + prog[b % 4][0];
    const steps = mode === "on" ? ks : Array.from({ length: 8 }, (_, i) => i * 2).filter((s) => !ks.includes(s) && !ks.includes(s + 1) && !ks.includes(s - 1));
    for (const s of steps) out.push({ pitch: r + (mode === "gaps" && s % 4 === 2 ? 12 : 0), at: b * 4 + s / 4, length: mode === "on" ? 0.45 : 0.22, velocity: s % 4 === 0 ? 110 : 92 });
  });
  return out;
}
/** A Euclidean arp: k hits a bar (rotated), walking up the chord's tones and an octave over them. */
export function euclidArp(bars: number, key: Key, k = 5, rot = 0): NoteIn[] {
  const prog = progression(key), row = euclid(k, rot), out: NoteIn[] = [];
  let step = 0, prev: number[] | undefined;
  for (let b = 0; b < bars; b++) {
    const h = key.chordAt?.(b);
    const ch = h ? (prev = voicing(h, { max: 4, center: 64, prev })) : prog[b % 4].map((x) => 60 + key.root + x - (key.root > 6 ? 12 : 0)), tones = [...ch, ch[0] + 12, ch[1] + 12];
    for (let s = 0; s < 16; s++) if (row[s] === "x") out.push({ pitch: tones[step++ % tones.length], at: b * 4 + s / 4, length: 0.2, velocity: s % 4 === 0 ? 105 : 88 });
  }
  return out;
}
/**
 * A melody grown from a 1-bar motif (scale degrees on a Euclidean rhythm, seeded): bar 1 the motif, bar 2
 * it again a step up, bar 3 upside down, bar 4 an answer that comes home to the chord's root; then over.
 * Notes land on chord tones on the beat where they can, as a tune does.
 */
export function motifMelody(bars: number, key: Key, seed = 1): NoteIn[] {
  const rand = seeded(seed * 97 + 13), scale = key.minor ? SCALE.minor : SCALE.major, prog = progression(key);
  const hits = euclid([3, 4, 5, 6][Math.floor(rand() * 4)], [0, 2, 3][Math.floor(rand() * 3)]);
  const steps = [...hits].flatMap((c, i) => (c === "x" ? [i] : []));
  let d = 0;
  const motif = steps.map(() => (d += [-2, -1, 1, 1, 2, 0][Math.floor(rand() * 6)]));
  const deg = (x: number) => 72 + key.root - (key.root > 6 ? 12 : 0) + Math.floor(x / 7) * 12 + scale[((x % 7) + 7) % 7];
  const out: NoteIn[] = [];
  for (let b = 0; b < bars; b++) {
    const h = key.chordAt?.(b), phase = b % 4, ch = h ? chordClasses(h) : prog[b % 4].map((x) => ((key.root + x) % 12 + 12) % 12);
    // Every other 4 bars the first half goes up a third, so 8 bars don't repeat note for note (with a plan).
    const lift = h && Math.floor(b / 4) % 2 && phase < 2 ? 2 : 0;
    const line = (phase === 0 ? motif : phase === 1 ? motif.map((x) => x + 1) : phase === 2 ? motif.map((x) => -x) : motif.map((x, i) => (i === motif.length - 1 ? 0 : x - 1))).map((x) => x + lift);
    steps.forEach((s, i) => {
      let p = deg(line[i]);
      const cls = (q: number) => ((q % 12) + 12) % 12;
      // On a beat, the nearest chord tone; off it, a scale note a semitone from a chord tone moves onto it (the plan's A7 has C#).
      if (s % 4 === 0) { for (const dd of [0, -1, 1, -2, 2]) if (ch.includes(cls(p + dd))) { p += dd; break; } }
      else if (h && !ch.includes(cls(p))) { const dd = [1, -1].find((x) => ch.includes(cls(p + x))); if (dd !== undefined) p += dd; }
      const next = steps[i + 1] ?? 16;
      out.push({ pitch: p, at: b * 4 + s / 4, length: Math.max(0.25, (next - s) / 4 - 0.05), velocity: s % 4 === 0 ? 100 : 85 });
    });
  }
  return out;
}

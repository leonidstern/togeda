// Togeda's generative side (Leo 2026-11-28, "add it all as generative side thing so easy to fill or
// clean"): patterns to place, from sources that each live in their own module and register in ./index.ts.
// This file: what every source shares. Pure: no file system, so the page can use rules and algorithms too.
import type { NoteIn } from "../src/arrange/midiOps";
export type { NoteIn };

// General MIDI drums.
export const K = 36, S = 38, CLAP = 39, RIM = 37, CH = 42, PH = 44, OH = 46, CRASH = 49, RIDE = 51, TL = 41, TM = 45, TH = 48;

export type Pattern = { name: string; source: string; kind: "drums" | "bass" | "chords" | "arp";
  style: string; bpm: number; bars: number; fill?: boolean; tags: string[]; file?: string; credit?: string; drummer?: string;
  /** Repeats (Leo 2026-11-28, "check for repetitive patterns somehow safely"): the take's main loop, its length in
   *  bars and the bar it first plays at, how many times it comes back, and the group of takes sharing it (first is shown). */
  loop?: { bars: number; at: number; repeats: number; key: string }; group?: string; sameAs?: number;
  /** Notes kept inside the pattern (the lean source): [pitch, beat, length, velocity], one unit of `bars`. */
  notes?: [number, number, number, number][] };


/** The key, and (from the score plan or --chords) the chord at each bar of the part (0-based): the pitched rules follow it. */
export type Key = { root: number; minor: boolean; chordAt?: (bar: number) => import("./score").Harm | null };
/** A small seeded random number generator: the same seed, the same pattern. */
export function seeded(seed: number) { let x = seed >>> 0 || 1; return () => ((x = (x * 1103515245 + 12345) >>> 0) / 2 ** 32); }
/** A loop's bars by drum (0 kick, 1 snare, 2 hats) as 16-step rows, with its style: what style-aware algorithms learn from. */
export type LoopBars = { style: string; rows: string[][] };
/**
 * The time a pattern is made in (Leo 2026-11-28, "make it time independent, feels too restricted"): the
 * bar's length in beats (quarter notes: 4/4 is 4, 7/8 is 3.5, 6/8 is 3) and how many steps it has (16ths of
 * 4/4 are 16; 12 is triplet 8ths). Patterns follow the project's signature; nothing assumes 4/4 or 16ths.
 */
export type Time = { beats: number; steps: number };
export const TIME_44: Time = { beats: 4, steps: 16 };
export const timeOf = (sig: [number, number], steps?: number): Time => {
  const beats = (sig[0] * 4) / sig[1];
  return { beats, steps: Math.max(1, Math.round(steps ?? beats * 4)) };
};
/**
 * Notes written in 4/4 16ths, fitted to another time: a shorter bar keeps its first beats, a longer one
 * plays its start again in the extra beats; another grid moves each note to its nearest step there.
 * Notes keep their human timing when the grid is 16ths.
 */
export function fitTime(notes: NoteIn[], bars: number, t: Time): NoteIn[] {
  if (t.beats === 4 && t.steps === 16) return notes;
  const spb = t.steps / t.beats, out: NoteIn[] = [];
  const place = (n: NoteIn, b: number, pos: number) => {
    const q = spb === 4 ? pos : Math.round(pos * spb) / spb;
    if (q < t.beats - 1e-6 && b < bars) out.push({ ...n, at: Math.round((b * t.beats + q) * 1000) / 1000, length: Math.min(n.length, t.beats) });
  };
  for (const n of notes) {
    const b = Math.floor(n.at / 4 + 1e-9), pos = n.at - b * 4;
    place(n, b, pos);
    for (let extra = 4; extra < t.beats; extra += 4) place(n, b, pos + extra);
  }
  return out.sort((a, b) => a.at - b.at);
}
/** A row of hits resampled to another number of steps (a hit lands on its nearest step). */
export function resample(row: string, steps: number): string {
  if (row.length === steps) return row;
  const out = Array(steps).fill(".");
  [...row].forEach((c, i) => { if (c === "x") out[Math.round((i * steps) / row.length) % steps] = "x"; });
  return out.join("");
}

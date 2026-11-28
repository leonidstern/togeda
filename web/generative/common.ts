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


export type Key = { root: number; minor: boolean };
/** A small seeded random number generator: the same seed, the same pattern. */
export function seeded(seed: number) { let x = seed >>> 0 || 1; return () => ((x = (x * 1103515245 + 12345) >>> 0) / 2 ** 32); }
/** A loop's bars by drum (0 kick, 1 snare, 2 hats) as 16-step rows, with its style: what style-aware algorithms learn from. */
export type LoopBars = { style: string; rows: string[][] };

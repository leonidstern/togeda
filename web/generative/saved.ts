// Saved parts (Leo 2026-11-28, "do recs" 3 on "how can we fix it so better be from u and generators together"):
// a part someone wrote by hand (take 4's swing, velocities and kick placement), kept on this computer as a
// pattern the generators reuse: `togeda pattern <project> <name>` plays its notes again (a pitched part follows
// the plan's chords), and `--feel <name>` lays its timing and accents on any other pattern. In
// ~/.togeda/patterns/saved/<name>.json; nothing leaves the computer.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Key, NoteIn, Pattern } from "./common";
import { DATA_DIR } from "./groove";
import { chordClasses } from "./score";

export type Saved = Pattern & { feel: { offset: number[]; velocity: number[] }; madeFrom: string; tracks: string[];
  /** For a pitched part: each bar's chord root (pitch class) when it was written, so it can follow other chords. */
  roots?: (number | null)[] };
const DIR = () => join(DATA_DIR, "saved");
const file = (name: string) => join(DIR(), `${name.replace(/[^\w .-]+/g, "_")}.json`);
export function savedPatterns(): Saved[] {
  if (!existsSync(DIR())) return [];
  return readdirSync(DIR()).filter((f) => f.endsWith(".json")).flatMap((f) => { try { return [JSON.parse(readFileSync(join(DIR(), f), "utf8")) as Saved]; } catch { return []; } });
}
export const savedPattern = (name: string) => savedPatterns().find((p) => p.name.toLowerCase() === name.toLowerCase()) ?? null;
export function removeSaved(name: string): boolean { const f = file(name); if (!existsSync(f)) return false; rmSync(f); return true; }

/**
 * A part kept: its notes over `bars` bars (beats from the first), and its feel: each 16th's median timing off the
 * grid and its loudness against the part's mean (as the drummers' feels are read).
 */
export function savePart(o: { name: string; kind: Pattern["kind"]; bars: number; notes: (NoteIn & { velocity: number })[]; madeFrom: string; tracks: string[]; bpm: number; relativeTo?: (bar: number) => number | null }): Saved {
  const off: number[][] = Array.from({ length: 16 }, () => []), vel: number[][] = Array.from({ length: 16 }, () => []);
  for (const n of o.notes) {
    const s = Math.round(n.at * 4), slot = ((s % 16) + 16) % 16;
    off[slot].push(n.at - s / 4);
    vel[slot].push(n.velocity);
  }
  const median = (v: number[]) => (v.length ? [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)] : 0);
  const all = vel.flat(), mean = all.length ? all.reduce((a, b) => a + b, 0) / all.length : 100;
  const feel = { offset: off.map((v) => Math.round(median(v) * 1000) / 1000), velocity: vel.map((v) => (v.length ? Math.round((v.reduce((a, b) => a + b, 0) / v.length / mean) * 100) / 100 : 1)) };
  const roots = o.relativeTo && o.kind !== "drums" ? Array.from({ length: o.bars }, (_, b) => o.relativeTo!(b)) : undefined;
  const notes = o.notes.map((n) => [Number(n.pitch), Math.round(n.at * 1000) / 1000, Math.round(n.length * 1000) / 1000, n.velocity] as [number, number, number, number]);
  const p: Saved = { name: o.name, source: "saved", kind: o.kind, style: "saved", bpm: o.bpm, bars: o.bars, tags: [`kept from ${o.madeFrom} (${o.tracks.join(", ")})`], notes, feel, madeFrom: o.madeFrom, tracks: o.tracks, ...(roots?.some((r) => r !== null) ? { roots } : {}) };
  mkdirSync(DIR(), { recursive: true });
  writeFileSync(file(o.name), JSON.stringify(p));
  return p;
}

/** A saved part's notes over `bars` bars: played again from its start; a pitched part moves each bar to the chord there (the nearest way). */
export function savedNotes(p: Saved, bars: number, key: Key): NoteIn[] {
  const out: NoteIn[] = [];
  for (let b = 0; b < bars; b += p.bars) for (const [pitch, at, length, velocity] of p.notes ?? []) {
    if (b * 4 + at >= bars * 4) continue;
    const bar = Math.floor(at / 4), was = p.roots?.[bar], now = key.chordAt?.(b + bar)?.root;
    const move = was === null || was === undefined || now === undefined ? 0 : ((((now - was) % 12) + 18) % 12) - 6;
    let q = pitch + move;
    // A tone the new chord doesn't have, a semitone off one it has, moves onto it (a maj7's 3rd on a m7).
    const h = key.chordAt?.(b + bar);
    if (h && move) { const cls = chordClasses(h), c = (x: number) => ((x % 12) + 12) % 12; if (!cls.includes(c(q))) { const d = [-1, 1].find((x) => cls.includes(c(q + x))); if (d !== undefined) q += d; } }
    out.push({ pitch: q, at: b * 4 + at, length, velocity });
  }
  return out;
}

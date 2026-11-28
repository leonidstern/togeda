// MIDI notes for agents and scripts (Leo 2026-11-28, piano roll stage 1,
// "edit after agents"): the same model calls the piano roll makes, in words an
// agent writes. The headless `togeda` command line (web/scripts/headless) and
// any other script call these with a Model; each call is one commit with a
// name ("Claude: Add Notes on Bass"), so the project's history says who wrote
// what.
//
// A note is { pitch, at, length, velocity }: pitch a name ("C3" is middle C,
// 60, as in Live; "F#2", "Bb1") or a number 0-127; `at` and `length` in beats
// from the clip's start (0 is its first beat; 0.25 a sixteenth); velocity
// 1-127, 100 when left out.

import { PPQ, type Model, type Note } from "./model";

export type NoteIn = { pitch: string | number; at: number; length: number; velocity?: number };
export type NoteOut = { id: string; pitch: string; note: number; at: number; length: number; velocity: number; locked?: true };

const NAMES: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };
const SHOWN = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/** "C3" → 60 (middle C), "F#2" → 54, "Bb-1" → 10, 64 → 64; null when it isn't a pitch. */
export function pitchOf(v: string | number): number | null {
  if (typeof v === "number") return Number.isInteger(v) && v >= 0 && v <= 127 ? v : null;
  const m = /^\s*([A-Ga-g])([#♯b♭]?)(-?\d+)\s*$/.exec(v);
  if (!m) return /^\s*\d+\s*$/.test(v) ? pitchOf(Number(v)) : null;
  const acc = m[2] === "#" || m[2] === "♯" ? 1 : m[2] === "b" || m[2] === "♭" ? -1 : 0;
  const p = NAMES[m[1].toUpperCase()] + acc + (Number(m[3]) + 2) * 12;
  return p >= 0 && p <= 127 ? p : null;
}
export const pitchName = (p: number) => `${SHOWN[p % 12]}${Math.floor(p / 12) - 2}`;

/** The beats of a quarter note's length (the signature's beat counts as 1 in 4/4, 0.5 in 6/8's eighths… kept as quarters). */
const BEAT = PPQ;

/** A clip's notes as an agent reads them: beats from the clip's start, in time order. */
export function readNotes(model: Model, clipId: string): NoteOut[] {
  const c = model.clipById(clipId);
  if (!c?.notes) throw new Error(`clip ${clipId} isn't a MIDI clip`);
  const o = c.span.o / model.midiFramesPerTick();
  return c.notes.map((n) => ({ id: n.id, pitch: pitchName(n.p), note: n.p, at: round((n.t - o) / BEAT), length: round(n.d / BEAT), velocity: n.v, ...(n.lk ? { locked: true as const } : {}) }));
}
const round = (v: number) => Math.round(v * 1000) / 1000;

function toNote(model: Model, clipId: string, n: NoteIn, i: number): Omit<Note, "id"> {
  const p = pitchOf(n.pitch);
  if (p === null) throw new Error(`note ${i + 1}: "${n.pitch}" isn't a pitch (C3 is middle C, or 0-127)`);
  if (!Number.isFinite(n.at) || n.at < 0) throw new Error(`note ${i + 1}: at ${n.at} (beats from the clip's start, 0 or more)`);
  if (!Number.isFinite(n.length) || n.length <= 0) throw new Error(`note ${i + 1}: length ${n.length} (beats, more than 0)`);
  const v = n.velocity ?? 100;
  if (!Number.isFinite(v) || v < 1 || v > 127) throw new Error(`note ${i + 1}: velocity ${v} (1-127)`);
  const c = model.clipById(clipId)!, o = c.span.o / model.midiFramesPerTick();
  return { p, t: Math.round(o + n.at * BEAT), d: Math.max(1, Math.round(n.length * BEAT)), v: Math.round(v) };
}

/** Names the next commit, so the history says who wrote it ("Claude: Add Notes on Bass"). */
function named(model: Model, by: string, what: string) {
  const doc = model.doc as unknown as { setNextCommitMessage?: (m: string) => void };
  doc.setNextCommitMessage?.(`${by}: ${what}`);
}

/** Says (on stderr, once per call) that some notes were locked and left alone; the rest of the edit still went in. */
let lockedNote = (n: number) => { console.warn(`${n} locked note${n === 1 ? "" : "s"} left as ${n === 1 ? "it is" : "they are"} (locked for agents)`); };
export function onLocked(f: (n: number) => void) { lockedNote = f; }

/** A new MIDI track; returns its id. */
export function midiTrack(model: Model, name: string, opts: { after?: string | null; by?: string } = {}): string {
  named(model, opts.by ?? "Agent", `New MIDI Track ${name}`);
  return model.addMidiTrack(name, undefined, opts.after ?? null);
}

/** A MIDI clip on a MIDI track from `tick`, `bars` long, with these notes; returns its id. */
export function midiClip(model: Model, track: string, tick: number, bars: number, notes: NoteIn[] = [], opts: { name?: string; by?: string } = {}): string {
  const t = model.track(track);
  if (!t?.midi) throw new Error(`${t?.name ?? track} isn't a MIDI track`);
  if (!(bars > 0)) throw new Error(`bars ${bars}: more than 0`);
  named(model, opts.by ?? "Agent", `Add MIDI Clip on ${t.name}`);
  const id = model.addMidiClip({ track, tick, ticks: bars * model.ticksPerBarAt(tick), name: opts.name ?? "MIDI" });
  if (!id) throw new Error(`${t.name} is protected`);
  if (notes.length) setNotes(model, id, { add: notes }, opts);
  return id;
}

/**
 * Edits a MIDI clip's notes in one commit: `clear` takes them all out first,
 * `remove` takes out notes by id, `add` puts new ones in. Returns the new ids.
 */
export function setNotes(model: Model, clipId: string, edit: { add?: NoteIn[]; remove?: string[]; clear?: boolean }, opts: { by?: string } = {}): string[] {
  const c = model.clipById(clipId);
  if (!c?.notes) throw new Error(`clip ${clipId} isn't a MIDI clip`);
  const put = (edit.add ?? []).map((n, i) => toNote(model, clipId, n, i));
  const remove = edit.clear ? c.notes.map((n) => n.id) : edit.remove ?? [];
  const t = model.track(c.span.t);
  named(model, opts.by ?? "Agent", `${put.length && !remove.length ? "Add Notes" : !put.length ? "Delete Notes" : "Change Notes"} on ${t?.name ?? "a track"}`);
  const ids = model.editNotes(clipId, { put, remove }, true, "agent");
  // Locked for agents (pick 15): the person's locked notes stay as they are, and the agent hears why.
  if (!ids) throw new Error(c.nl ? `${c.name} on ${t?.name ?? "its track"} is locked for agents: its notes stay as they are` : `${t?.name ?? "the track"} is protected`);
  if (model.lockedOut) lockedNote(model.lockedOut);
  return ids;
}

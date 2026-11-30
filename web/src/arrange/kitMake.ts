// Slice to MIDI Track and New Drum Kit (Leo 2026-11-30, sample cutting pick 5): pieces of audio become pads of an
// AUSampler kit (sampler.ts) on a new MIDI track, and a MIDI clip plays them where the audio played, so it sounds
// as before and the notes can be moved, quantized or replaced. The page (main.tsx) and `togeda kit` both make the
// slice files their own way (Project Audio, Audio Files) and come here for the rest.

import { newId, PPQ, type Clip, type Model } from "./model";
import { KIT_FIRST_KEY, KIT_MAX, SAMPLER, kitState } from "./sampler";

/** A piece of a clip's file, [a, b) in source frames: one pad. */
export type KitPiece = { clip: Clip; a: number; b: number };

/** Pads in order (the same audio twice is one pad) and the notes that play them where the pieces sat. */
export function kitPlan(m: Model, pieces: KitPiece[]): { pads: KitPiece[]; notes: { pad: number; tick: number; ticks: number }[]; s: number; e: number } {
  if (!pieces.length) throw new Error("Nothing to make pads from.");
  const pads: KitPiece[] = [], notes: { pad: number; tick: number; ticks: number }[] = [];
  const sorted = [...pieces].sort((x, y) => x.clip.span.s + m.srcToTicks(x.clip, x.a - x.clip.span.o) - (y.clip.span.s + m.srcToTicks(y.clip, y.a - y.clip.span.o)));
  for (const p of sorted) {
    let pad = pads.findIndex((q) => q.clip.blob === p.clip.blob && (q.clip.ch ?? null) === (p.clip.ch ?? null) && q.a === p.a && q.b === p.b);
    if (pad < 0) { pad = pads.length; pads.push(p); }
    const tick = p.clip.span.s + m.srcToTicks(p.clip, p.a - p.clip.span.o);
    // As long as the slice plays (AUSampler has no one-shot: a note-off ends it), at the project's tempo there.
    notes.push({ pad, tick, ticks: Math.max(1, Math.ceil(m.ticksFor(tick, p.b - p.a))) });
  }
  if (pads.length > KIT_MAX) throw new Error(`That's ${pads.length} sounds: a kit holds ${KIT_MAX}. Pick a coarser grid or fewer hits.`);
  const s = Math.min(...pieces.map((p) => p.clip.span.s)), e = Math.max(...pieces.map((p) => m.clipEnd(p.clip)));
  return { pads, notes, s, e };
}

/**
 * The kit on a new MIDI track after `after`: AUSampler first with Togeda's state (pad n on key 36 + n, its file
 * `hashes[n]`), and one MIDI clip over [s, e) on whole bars playing the notes. Returns the track, slot and clip.
 */
export function placeKit(m: Model, plan: ReturnType<typeof kitPlan>, hashes: string[], o: { name: string; after?: string | null }): { track: string; key: string; clip: string } {
  if (hashes.length !== plan.pads.length) throw new Error("A pad has no file.");
  const track = m.addMidiTrack(o.name, undefined, o.after ?? null);
  m.setTrackRole(track, "drums");
  const key = newId();
  m.addFx(track, { key, plugin: SAMPLER.id, name: SAMPLER.name, vendor: SAMPLER.vendor, format: SAMPLER.format, inst: true });
  if (!m.setKit(track, key, kitState(hashes.map((hash, i) => ({ key: KIT_FIRST_KEY + i, hash }))))) throw new Error(`${o.name} can't take the kit`);
  // The clip on whole bars around the pieces, so it loops and copies like any other.
  const tm = m.tempoMap(), b0 = tm.tickOfBar(Math.floor(tm.barAt(plan.s) + 1e-9)), last = Math.max(...plan.notes.map((n) => n.tick + n.ticks), plan.e);
  const b1 = Math.max(tm.tickOfBar(Math.ceil(tm.barAt(last) - 1e-9)), b0 + PPQ);
  const clip = m.addMidiClip({ track, tick: b0, ticks: b1 - b0, name: o.name, notes: plan.notes.map((n) => ({ p: KIT_FIRST_KEY + n.pad, t: n.tick - b0, d: n.ticks, v: 127 })) });
  if (!clip) throw new Error(`${o.name} can't take a MIDI clip`);
  return { track, key, clip };
}

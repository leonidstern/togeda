// Slice to MIDI Track and New Drum Kit (Leo 2026-11-30, sample cutting pick 5): pieces of audio become pads of an
// AUSampler kit (sampler.ts) on a new MIDI track, and a MIDI clip plays them where the audio played, so it sounds
// as before and the notes can be moved, quantized or replaced. The page (main.tsx) and `togeda kit` both make the
// slice files their own way (Project Audio, Audio Files) and come here for the rest.
//
// Kits sort their hits (Leo 2026-11-30, "recs" 1 and 2 on the Demucs page; drumSort.ts): sliced at transients,
// hits that sound alike are one pad, named and keyed as General MIDI's drums (Kick 36, Snare 38, Hat 42), each
// note at its own velocity; New Drum Kit from Clips names and keys a pad a clip; on the grid, the chops stay in
// order from key 36, as an MPC's.

import { newId, PPQ, type Clip, type Model } from "./model";
import { KIT_FIRST_KEY, KIT_LAST_KEY, KIT_MAX, SAMPLER, kitState } from "./sampler";
import { sortKit, type DrumLabel, type HitSound } from "./drumSort";

/** A piece of a clip's file, [a, b) in source frames. */
export type KitPiece = { clip: Clip; a: number; b: number };
/** How a kit's pads are made: "drums" sorts the hits (alike ones share a pad), "clips" names a pad a piece, "chops" keeps them in order. */
export type KitMode = "drums" | "clips" | "chops";

/** The pieces (the same audio twice is one) and the notes that play them where they sat. */
export function kitPlan(m: Model, pieces: KitPiece[]): { pieces: KitPiece[]; notes: { piece: number; tick: number; ticks: number }[]; s: number; e: number } {
  if (!pieces.length) throw new Error("Nothing to make pads from.");
  const uniq: KitPiece[] = [], notes: { piece: number; tick: number; ticks: number }[] = [];
  const sorted = [...pieces].sort((x, y) => x.clip.span.s + m.srcToTicks(x.clip, x.a - x.clip.span.o) - (y.clip.span.s + m.srcToTicks(y.clip, y.a - y.clip.span.o)));
  for (const p of sorted) {
    let i = uniq.findIndex((q) => q.clip.blob === p.clip.blob && (q.clip.ch ?? null) === (p.clip.ch ?? null) && q.a === p.a && q.b === p.b);
    if (i < 0) { i = uniq.length; uniq.push(p); }
    const tick = p.clip.span.s + m.srcToTicks(p.clip, p.a - p.clip.span.o), end = p.clip.span.s + m.srcToTicks(p.clip, p.b - p.clip.span.o);
    // As long as the slice played (AUSampler has no one-shot: a note-off ends it), at the project's tempo there.
    notes.push({ piece: i, tick, ticks: Math.max(1, Math.ceil(Math.max(end - tick, m.ticksFor(tick, p.b - p.a)))) });
  }
  const s = Math.min(...pieces.map((p) => p.clip.span.s)), e = Math.max(...pieces.map((p) => m.clipEnd(p.clip)));
  return { pieces: uniq, notes, s, e };
}

export type KitLayout = {
  pads: { piece: KitPiece; key: number; name: string; label?: DrumLabel }[];
  /** `lag`: frames the note plays after `tick`, so a shared pad's hit lands where this piece's did (placeKit turns it into ticks). */
  notes: { pad: number; tick: number; ticks: number; v: number; lag: number }[];
  s: number; e: number;
};

/**
 * The pads and the notes that play them: `sounds` are the plan's pieces' (drumSort.hitSound), needed for "drums"
 * and "clips"; `alike` how alike hits must sound to share a pad ("drums"; 1 keeps a pad a hit).
 */
export function kitLayout(plan: ReturnType<typeof kitPlan>, mode: KitMode, sounds?: HitSound[], alike?: number): KitLayout {
  let pads: KitLayout["pads"], of: { pad: number; v: number; lag: number }[];
  if (mode === "chops") {
    if (plan.pieces.length > KIT_MAX) throw new Error(`That's ${plan.pieces.length} sounds: a kit holds ${KIT_MAX}. Pick a coarser grid or fewer hits.`);
    pads = plan.pieces.map((piece, i) => ({ piece, key: KIT_FIRST_KEY + i, name: `Slice ${String(i + 1).padStart(2, "0")}` }));
    of = plan.pieces.map((_, i) => ({ pad: i, v: 127, lag: 0 }));
  } else {
    if (!sounds || sounds.length !== plan.pieces.length) throw new Error("A piece has no sound read.");
    const k = sortKit(sounds, { group: mode === "drums" && (alike ?? 0) < 1, alike, maxKey: KIT_LAST_KEY });
    pads = k.pads.map((p) => ({ piece: plan.pieces[p.piece], key: p.key, name: p.name, label: p.label }));
    of = k.of;
  }
  return { pads, notes: plan.notes.map((n) => ({ pad: of[n.piece].pad, tick: n.tick, ticks: n.ticks, v: of[n.piece].v, lag: of[n.piece].lag })), s: plan.s, e: plan.e };
}

/** "on keys 36, 38, 42" or "on keys 36-47": a kit's keys in words. */
export function keysText(layout: KitLayout): string {
  const ks = layout.pads.map((p) => p.key).sort((a, b) => a - b);
  if (ks.length === 1) return `on key ${ks[0]}`;
  const run = ks.every((k, i) => !i || k === ks[i - 1] + 1);
  return run ? `on keys ${ks[0]}-${ks[ks.length - 1]}` : `on keys ${ks.join(", ")}`;
}

/** The pads by name, "Kick, Snare, Hat ×2, Open Hat": what a kit is made of in words (null for chops). */
export function padsText(layout: KitLayout): string | null {
  if (!layout.pads.some((p) => p.label)) return null;
  const n = new Map<string, number>();
  for (const p of layout.pads) { const w = p.name.replace(/ \d+$/, ""); n.set(w, (n.get(w) ?? 0) + 1); }
  return [...n].map(([w, c]) => (c > 1 ? `${w} ×${c}` : w)).join(", ");
}

/**
 * The kit on a new MIDI track after `after`: AUSampler first with Togeda's state (each pad on its key, its file
 * `hashes[n]`), and one MIDI clip over [s, e) on whole bars playing the notes. Returns the track, slot and clip.
 */
export function placeKit(m: Model, layout: KitLayout, hashes: string[], o: { name: string; after?: string | null; drums?: boolean; color?: number }): { track: string; key: string; clip: string } {
  if (hashes.length !== layout.pads.length) throw new Error("A pad has no file.");
  const track = m.addMidiTrack(o.name, o.color, o.after ?? null);
  // A drum kit's keys read as drums (GM names); a kit of other one-shots (kitTracks.ts) reads as notes.
  if (o.drums !== false) m.setTrackRole(track, "drums");
  const key = newId();
  m.addFx(track, { key, plugin: SAMPLER.id, name: SAMPLER.name, vendor: SAMPLER.vendor, format: SAMPLER.format, inst: true });
  if (!m.setKit(track, key, kitState(layout.pads.map((p, i) => ({ key: p.key, hash: hashes[i] }))))) throw new Error(`${o.name} can't take the kit`);
  // The clip on whole bars around the pieces, so it loops and copies like any other.
  const tm = m.tempoMap(), b0 = tm.tickOfBar(Math.floor(tm.barAt(layout.s) + 1e-9)), last = Math.max(...layout.notes.map((n) => n.tick + n.ticks), layout.e);
  const b1 = Math.max(tm.tickOfBar(Math.ceil(tm.barAt(last) - 1e-9)), b0 + PPQ);
  const at = (n: KitLayout["notes"][number]) => Math.max(b0, n.tick + (n.lag >= 0 ? m.ticksFor(n.tick, n.lag) : -m.ticksFor(n.tick, -n.lag)));
  const clip = m.addMidiClip({ track, tick: b0, ticks: b1 - b0, name: o.name, notes: layout.notes.map((n) => ({ p: layout.pads[n.pad].key, t: at(n) - b0, d: n.ticks, v: n.v })) });
  if (!clip) throw new Error(`${o.name} can't take a MIDI clip`);
  return { track, key, clip };
}

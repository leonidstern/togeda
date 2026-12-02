// Grouping similar sounds (Leo 2026-11-30, "do recs" 1, 2 and 4 on the sound groups page): a project with many
// tracks of the same kind gets tidier in two ways, both undone in one step.
//
// - Beds that share a name (Whoosh A-D, Wheel Pulse and Wheel Rise) go into a group track that starts closed
//   (`groupTracks(…, { closed: true })`): each keeps its patch, fader and plug-ins.
// - Short one-shots (Tick, UI Tap, UI Row, UI Chime: hits under about a second, sparse) become pads of one
//   AUSampler kit (kitMake.ts, sampler.ts): each source track is printed through its instrument, cut at its own
//   notes (so no hit finding is needed), hits that sound alike share a pad at their own velocities (drumSort.ts),
//   pads named after their track. The kit track remembers where each pad came from (`kitFrom`), so Update Kit
//   prints the sources again into the same pads, notes left as they are. The sources go into a closed, inactive
//   group under the kit: their plug-ins don't load or play, and they're there to go back to.
//
// The page (main.tsx Combine into Kit, Update Kit) and `togeda kit --tracks`, `togeda tidy` and `togeda score`'s
// own grouping come here for everything but printing (the page's prints.ts, the CLI's togeda-render stems).

import { instrumentOf, PPQ, playedIn, type Clip, type KitSource, type Model, type Track } from "./model";
import { guessRole } from "./midiOps";
import { hitSound, sortKit } from "./drumSort";
import { KIT_FIRST_KEY, KIT_LAST_KEY, kitState, kitZones } from "./sampler";
import type { KitLayout, KitPiece } from "./kitMake";

export type { KitSource };
/** A source track's note as heard: song ticks, pitch and velocity. */
type TrackHit = { tick: number; end: number; p: number; v: number };
/** A source track's print (pre-fader, through its plug-ins): channels from timeline frame `at`. */
export type SourceAudio = { track: string; at: number; chs: Float32Array[] };

/** A track's notes in song ticks, as the engine plays them (loops, repeats and occurrences; chance ignored). */
export function trackHits(m: Model, trackId: string): TrackHit[] {
  const fpt = m.midiFramesPerTick(), out: TrackHit[] = [];
  for (const c of m.clips()) {
    if (c.span.t !== trackId || c.lane || !c.notes || c.mute) continue;
    const o = c.span.o / fpt, b = o + c.span.n / fpt;
    for (const n of playedIn(c, o, b)) {
      if (n.off) continue;
      const tick = c.span.s + Math.max(n.t, o) - o;
      out.push({ tick, end: c.span.s + Math.min(n.t + n.d, b) - o, p: n.p, v: n.v });
    }
  }
  return out.sort((a, b) => a.tick - b.tick || a.p - b.p);
}

/** Longest hit a kit takes (beats): longer notes are held sounds, not one-shots. */
const MAX_NOTE_BEATS = 2;
/** Hits per beat a one-shot track plays at most, on average from its first hit to its last. */
const MAX_DENSITY = 2;
/** A hit that rings longer than this (ms, to 50 dB under its peak) is a bed, not a one-shot. */
export const MAX_RING_MS = 1500;

/**
 * Why a track can't be a kit's source, or null when it can: a MIDI track playing an instrument (its first plug-in,
 * nothing on after it), short and sparse notes, and not a bass, chords or pad by its role or name.
 */
function oneShotProblem(m: Model, t: Track): string | null {
  if (!t.midi || t.group || t.vca || t.off) return `${t.name} isn't a MIDI track that plays`;
  // An instrument first (else, with no plug-ins at all, the engine's test tone plays the notes).
  if (!instrumentOf(t) && t.fx.some((s) => !s.bypass)) return `${t.name} has no instrument first`;
  if (t.fx.slice(1).some((s) => !s.bypass)) return `${t.name} has plug-ins after its instrument (a kit has none per pad)`;
  const role = t.role ?? guessRole(t.name);
  if (role === "bass" || role === "chords" || role === "pad") return `${t.name} is a ${role} part`;
  const hits = trackHits(m, t.id);
  if (!hits.length) return `${t.name} has no notes`;
  if (hits.some((h) => h.end - h.tick > MAX_NOTE_BEATS * PPQ)) return `${t.name} holds notes longer than ${MAX_NOTE_BEATS} beats`;
  const span = (hits[hits.length - 1].tick - hits[0].tick) / PPQ;
  if (hits.length > 1 && hits.length / Math.max(1, span) > MAX_DENSITY) return `${t.name} plays more than ${MAX_DENSITY} hits a beat`;
  return null;
}

/** A track name's family: "Whoosh A" and "Whoosh 2" → Whooshes, "UI Tap" → UI; one word has none. */
export function familyOf(name: string): { key: string; name: string } | null {
  const n = name.trim().replace(/\s+/g, " ");
  const lettered = /^(.*\S)\s+([A-Z]|\d{1,3})$/.exec(n);
  if (lettered) {
    const base = lettered[1];
    const plural = /(s|sh|ch|x|z)$/i.test(base) ? `${base}es` : /[^aeiou]y$/i.test(base) ? `${base.slice(0, -1)}ies` : `${base}s`;
    return { key: base.toLowerCase(), name: plural };
  }
  const words = n.split(" ");
  if (words.length < 2 || words[0].length < 2) return null;
  return { key: words[0].toLowerCase(), name: words[0] };
}

type TidyPlan = {
  /** Groups to make (each closed), by family. */
  groups: { name: string; ids: string[] }[];
  /** The one-shots that would share a kit (by their notes; the sound is checked when it's made), or null. */
  kit: { name: string; ids: string[] } | null;
  /** Tracks left as they are. */
  kept: string[];
};
/** Fewest tracks for a kit, and for a group. */
const KIT_MIN = 3, GROUP_MIN = 2;

/**
 * How a project's top-level tracks would be tidied: one-shots (oneShotProblem) into one kit when there are
 * KIT_MIN or more, then the rest by family into groups of GROUP_MIN or more. `kit: false` makes groups only;
 * `notKit` are tracks a kit turned away (they ring too long), which go by family instead.
 */
export function tidyPlan(m: Model, o: { kit?: boolean; notKit?: string[] } = {}): TidyPlan {
  const loose = m.tracks().filter((t) => t.kind === "audio" && !t.group && !t.vca && !t.off && !t.parent);
  const shots = o.kit === false ? [] : loose.filter((t) => !o.notKit?.includes(t.id) && !oneShotProblem(m, t));
  const kitIds = shots.length >= KIT_MIN ? shots.map((t) => t.id) : [];
  const kit = kitIds.length ? { name: kitName(shots), ids: kitIds } : null;
  const fams = new Map<string, { name: string; ids: string[] }>();
  for (const t of loose) {
    if (kitIds.includes(t.id)) continue;
    const f = familyOf(t.name);
    if (!f) continue;
    const g = fams.get(f.key) ?? fams.set(f.key, { name: f.name, ids: [] }).get(f.key)!;
    g.ids.push(t.id);
  }
  const groups = [...fams.values()].filter((g) => g.ids.length >= GROUP_MIN);
  const used = new Set([...kitIds, ...groups.flatMap((g) => g.ids)]);
  return { groups, kit, kept: loose.filter((t) => !used.has(t.id)).map((t) => t.id) };
}

/** "UI Kit" when most of the sources share a family, else "One-Shots". */
function kitName(ts: Track[]): string {
  const n = new Map<string, { name: string; k: number }>();
  for (const t of ts) { const f = familyOf(t.name); if (f) { const x = n.get(f.key) ?? n.set(f.key, { name: f.name, k: 0 }).get(f.key)!; x.k++; } }
  const top = [...n.values()].sort((a, b) => b.k - a.k)[0];
  return top && top.k * 2 >= ts.length ? `${top.name} Kit` : "One-Shots";
}

/** A pad's name: the track's, without the kit's own family word ("UI Tap" in UI Kit → "Tap"). */
function padName(track: string, kit: string): string {
  const word = kit.replace(/ Kit$/, "").toLowerCase(), parts = track.trim().split(/\s+/);
  return parts.length > 1 && parts[0].toLowerCase() === word ? parts.slice(1).join(" ") : track.trim();
}

/** Frames before a note's start a slice begins (a soft attack's first samples), and the longest slice. */
const PRE = 48, MAX_SLICE = 6 * 48000;

/** How long a slice rings: frames to its last sample within 60 dB of its peak (10 ms after it), at least 10 ms. */
function ringEnd(chs: Float32Array[], a: number, b: number, rate: number): number {
  let peak = 0;
  for (const ch of chs) for (let i = a; i < b; i++) peak = Math.max(peak, Math.abs(ch[i]));
  const floor = Math.max(1e-6, peak * 1e-3);
  let last = a;
  for (const ch of chs) for (let i = b - 1; i > last; i--) if (Math.abs(ch[i]) > floor) { last = i; break; }
  return Math.min(b, Math.max(a + Math.round(rate * 0.01), last + Math.round(rate * 0.01)));
}
/** How long a slice rings to 50 dB under its peak, ms (the one-shot check). */
function ringMs(chs: Float32Array[], rate: number): number {
  let peak = 0, at = 0;
  for (const ch of chs) for (let i = 0; i < ch.length; i++) if (Math.abs(ch[i]) > peak) { peak = Math.abs(ch[i]); at = i; }
  const floor = peak * Math.pow(10, -50 / 20);
  let last = at;
  for (const ch of chs) for (let i = ch.length - 1; i > last; i--) if (Math.abs(ch[i]) > floor) { last = i; break; }
  return (last / rate) * 1000;
}
const cut = (chs: Float32Array[], a: number, b: number) => chs.map((ch) => ch.slice(a, b));

/**
 * A kit from source tracks' prints: each track's notes cut its print into hits (from just before a note to where it
 * falls silent, at most to the next note), alike hits of one track share a pad, keys from 36 in track order.
 * `rings` gives each track's longest ring (ms), for the one-shot check. Throws with a sentence for the person.
 */
export function kitFromAudio(m: Model, sources: SourceAudio[], kit: string, rate: number): {
  layout: KitLayout; audio: Float32Array[][]; from: Omit<KitSource, "hash">[]; rings: Map<string, number>;
} {
  const pads: KitLayout["pads"] = [], audio: Float32Array[][] = [], from: Omit<KitSource, "hash">[] = [], notes: KitLayout["notes"] = [];
  const rings = new Map<string, number>();
  let key = KIT_FIRST_KEY, s = Infinity, e = 0;
  for (const src of sources) {
    const t = m.track(src.track);
    if (!t) continue;
    const hits = trackHits(m, src.track), len = src.chs[0]?.length ?? 0;
    if (!hits.length || !len) throw new Error(`${t.name} has no notes to make pads of.`);
    // Each hit's slice in the print: from just before the note, to where it falls silent before the next note.
    const slices = hits.map((h, i) => {
      const a = Math.max(0, m.ticksToFrames(h.tick) - src.at - PRE);
      const next = hits.slice(i + 1).find((x) => x.tick > h.tick);
      const limit = Math.min(len, a + MAX_SLICE, next ? Math.max(a + 1, m.ticksToFrames(next.tick) - src.at - PRE) : len);
      return { h, a, b: ringEnd(src.chs, a, limit, rate) };
    }).filter((x) => x.b > x.a);
    if (!slices.length) throw new Error(`${t.name} is silent where its notes are.`);
    const chs = slices.map((x) => cut(src.chs, x.a, x.b));
    rings.set(src.track, Math.max(...chs.map((c) => ringMs(c, rate))));
    const sounds = chs.map((c, i) => hitSound(c, rate, cut(src.chs, Math.max(0, slices[i].a - 2048), slices[i].a)));
    // Hits of one pitch that sound alike share a pad (a pitched sound's other notes are pads of their own).
    const byPitch = new Map<number, number[]>();
    slices.forEach((sl, i) => (byPitch.get(sl.h.p) ?? byPitch.set(sl.h.p, []).get(sl.h.p)!).push(i));
    const sorted: { pads: { piece: number }[]; of: { pad: number; v: number; lag: number }[] } = { pads: [], of: new Array(slices.length) };
    for (const idx of byPitch.values()) {
      const k = sortKit(idx.map((i) => sounds[i]), { group: true, maxKey: KIT_LAST_KEY }), at = sorted.pads.length;
      sorted.pads.push(...k.pads.map((p) => ({ piece: idx[p.piece] })));
      idx.forEach((i, j) => { sorted.of[i] = { ...k.of[j], pad: at + k.of[j].pad }; });
    }
    const base = padName(t.name, kit), first = pads.length;
    for (const [n, p] of sorted.pads.entries()) {
      if (key > KIT_LAST_KEY) throw new Error(`That's more than ${KIT_LAST_KEY - KIT_FIRST_KEY + 1} pads: a kit's keys run out. Pick fewer tracks.`);
      const sl = slices[p.piece], name = n ? `${base} ${n + 1}` : base;
      pads.push({ piece: { clip: null as unknown as Clip, a: sl.a, b: sl.b } as KitPiece, key, name });
      audio.push(chs[p.piece]);
      // The pad at its source's fader level: the prints are pre-fader, so the kit keeps the balance they had.
      from.push({ key: key++, name, track: src.track, tick: sl.h.tick, frames: sl.b - sl.a, gainDb: Math.round(t.volumeDb * 10) / 10 });
    }
    slices.forEach((sl, i) => {
      // The note starts where its slice does, so the pad's hit lands where the source's did.
      const of = sorted.of[i], f0 = sl.a + src.at, frames = sl.b - sl.a, tick = m.framesToTicks(f0);
      s = Math.min(s, tick); e = Math.max(e, m.framesToTicks(f0 + frames));
      // A hit played as hard as its pad's own is that loud: what sets them apart is the instrument's round robin, not
      // dynamics (the kit check on the Mac, 2026-12-02: kicks at 127 written at 118 by their attacks came out 1.5 dB soft).
      const v = sl.h.v >= slices[sorted.pads[of.pad].piece].h.v ? 127 : of.v;
      notes.push({ pad: first + of.pad, tick, ticks: Math.max(1, Math.ceil(m.ticksFor(tick, frames))), v, lag: of.lag });
    });
  }
  if (!pads.length) throw new Error("Nothing to make pads of.");
  return { layout: { pads, notes: notes.sort((a, b) => a.tick - b.tick), s, e }, audio, from, rings };
}

/** A pad's audio again from a fresh print of its source (Update Kit): the same place and length. */
export function padAgain(m: Model, src: SourceAudio, k: KitSource): Float32Array[] {
  const a = Math.max(0, m.ticksToFrames(k.tick) - src.at - PRE);
  return cut(src.chs, a, Math.min(src.chs[0]?.length ?? 0, a + k.frames));
}

/** The kit's state from its pads: each pad's file at its own level. */
export const kitStateOf = (from: KitSource[]) => kitState(from.map((k) => ({ key: k.key, hash: k.hash, gainDb: k.gainDb })));

/**
 * After placeKit: the kit track remembers its pads (`hashes` in the pads' order) and their sources, each pad at its
 * source's fader level, and the sources go into a closed, inactive group "<kit> Sources" where the first one was.
 * Returns the group's id (null when they couldn't be grouped: they stay inactive where they were).
 */
export function keepSources(m: Model, kitTrack: string, slot: string, pads: Omit<KitSource, "hash">[], hashes: string[]): string | null {
  const from = pads.map((k, i) => ({ ...k, hash: hashes[i] }));
  m.setKitSources(kitTrack, from);
  m.setKit(kitTrack, slot, kitStateOf(from));
  const ids = [...new Set(from.map((k) => k.track))];
  const g = m.groupTracks(ids, `${m.track(kitTrack)?.name ?? "Kit"} Sources`.slice(0, 64), { closed: true });
  m.setInactive(g ? [g, ...ids] : ids, true);
  return g;
}

/** The sources a kit's Update Kit prints: its source tracks still here, and the group they're kept in. */
export function kitSourceTracks(m: Model, kitTrack: string): { ids: string[]; group: string | null; gone: string[] } {
  const from = m.kitSources(kitTrack), ids: string[] = [], gone: string[] = [];
  for (const id of new Set(from.map((k) => k.track))) (m.track(id) ? ids : gone).push(id);
  const parents = new Set(ids.map((id) => m.track(id)?.parent ?? null));
  const group = parents.size === 1 ? [...parents][0] : null;
  return { ids, group: group && m.track(group)?.group ? group : null, gone };
}

/** Tracks at which `togeda score` groups by itself (rec 4): this many loose tracks or more. */
export const SCORE_TIDY_AT = 8;

/**
 * Groups made (closed), each into a group track of that name when one is there already, else a new one where its
 * first track was. Returns a line each.
 */
export function makeGroups(m: Model, groups: { name: string; ids: string[] }[]): string[] {
  const out: string[] = [];
  for (const g of groups) {
    const ids = g.ids.filter((id) => m.track(id));
    if (!ids.length) continue;
    const have = m.tracks().find((t) => t.group && t.name.toLowerCase() === g.name.toLowerCase());
    if (have) { for (const id of ids) if (!m.inside(id, have.id)) m.moveIntoGroup(id, have.id); }
    else if (!m.groupTracks(ids, g.name, { closed: true })) { out.push(`${g.name}: couldn't group ${ids.map((id) => m.track(id)?.name).join(", ")}`); continue; }
    out.push(`${g.name} (group): ${ids.map((id) => m.track(id)?.name).join(", ")}`);
  }
  return out;
}

/** A pad as the kit card shows it (ui/Kit.tsx): its key, file, level, name, and the track it came from (if any). */
export type KitPad = { key: number; hash: string; gainDb: number; name: string; from: string | null };

/**
 * A kit's pads, from its state (sampler.ts kitZones): named as Combine into Kit named them (`kitFrom`), else by
 * their file ("Loop Kick" in "Loop Kit" → "Kick").
 */
export function kitPads(m: Model, trackId: string, slot: { state?: string | null }): KitPad[] {
  const t = m.track(trackId), from = m.kitSources(trackId), files = m.files();
  const base = (t?.name ?? "").replace(/ Kit$/, "");
  return kitZones(slot.state).map((z) => {
    const src = from.find((k) => k.key === z.key);
    const file = files.find((f) => f.hash === z.hash)?.name.replace(/\.wav$/i, "") ?? `Pad ${z.key}`;
    const name = src?.name ?? (base && file.startsWith(`${base} `) ? file.slice(base.length + 1) : file);
    return { key: z.key, hash: z.hash, gainDb: z.gainDb ?? 0, name, from: src ? src.track : null };
  });
}

/** One pad's level (AUSampler's zone gain, -60 to +12 dB): the kit's state written again, `kitFrom` too. */
export function setPadLevel(m: Model, trackId: string, slotKey: string, key: number, db: number): boolean {
  const slot = m.track(trackId)?.fx.find((x) => x.key === slotKey);
  const zones = kitZones(slot?.state);
  const z = zones.find((x) => x.key === key);
  if (!slot || !z) return false;
  z.gainDb = Math.max(-60, Math.min(12, Math.round(db * 10) / 10));
  const from = m.kitSources(trackId), k = from.find((x) => x.key === key);
  if (k) { k.gainDb = z.gainDb; m.setKitSources(trackId, from, false); }
  return m.setKit(trackId, slotKey, kitState(zones));
}

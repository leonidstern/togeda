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

import { notesIn, PPQ, type Clip, type Model, type Note, type TrackRole } from "./model";
import { readSmf, writeSmf, type SmfTrack } from "./smf";
import { CC_NAMED, ccName, isCcLane, type CcPt } from "./ccLanes";
import { DRUMS, drumName, inScale, parseScale, PLAYS, playsOf, scaleName, SCALES, TOOLS, transform, type Tool, type ToolSettings } from "./midiTools";
import { consonanceOf } from "./consonance";

/** chance: 0-1 that it plays (1); range: how much softer it may play, at random (0). */
/** repeats: 2-16 hits inside the note, curve: -1 slowing down to 1 speeding up; plays: which loop passes (midiTools PLAYS ids). */
export type NoteIn = { pitch: string | number; at: number; length: number; velocity?: number; chance?: number; range?: number; repeats?: number; curve?: number; plays?: string };
export type NoteOut = { id: string; pitch: string; note: number; at: number; length: number; velocity: number; locked?: true; chance?: number; range?: number; repeats?: number; curve?: number; plays?: string };

const NAMES: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };
const SHOWN = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/** "C3" → 60 (middle C), "F#2" → 54, "Bb-1" → 10, 64 → 64; null when it isn't a pitch. */
export function pitchOf(v: string | number): number | null {
  if (typeof v === "number") return Number.isInteger(v) && v >= 0 && v <= 127 ? v : null;
  // A drum's name (pick 57): "kick", "snare", "open hat"…, on any track.
  const drum = DRUMS[v.trim().toLowerCase().replace(/\s+/g, " ")];
  if (drum !== undefined) return drum;
  const m = /^\s*([A-Ga-g])([#♯b♭]?)(-?\d+)\s*$/.exec(v);
  if (!m) return /^\s*\d+\s*$/.test(v) ? pitchOf(Number(v)) : null;
  const acc = m[2] === "#" || m[2] === "♯" ? 1 : m[2] === "b" || m[2] === "♭" ? -1 : 0;
  const p = NAMES[m[1].toUpperCase()] + acc + (Number(m[3]) + 2) * 12;
  return p >= 0 && p <= 127 ? p : null;
}
export const pitchName = (p: number) => `${SHOWN[p % 12]}${Math.floor(p / 12) - 2}`;
/** A pitch as a track's part reads it: a drum's name on a drum track (pick 57), else the note. */
export const nameOn = (model: Model, track: string, p: number) => (model.track(track)?.role === "drums" ? drumName(p) ?? pitchName(p) : pitchName(p));

/** The beats of a quarter note's length (the signature's beat counts as 1 in 4/4, 0.5 in 6/8's eighths… kept as quarters). */
const BEAT = PPQ;

/** A clip's notes as an agent reads them: beats from the clip's start, in time order. */
export function readNotes(model: Model, clipId: string): NoteOut[] {
  const c = model.clipById(clipId);
  if (!c?.notes) throw new Error(`clip ${clipId} isn't a MIDI clip`);
  const o = c.span.o / model.midiFramesPerTick();
  return c.notes.map((n) => ({ id: n.id, pitch: nameOn(model, c.span.t, n.p), note: n.p, at: round((n.t - o) / BEAT), length: round(n.d / BEAT), velocity: n.v, ...(n.lk ? { locked: true as const } : {}), ...(n.c !== undefined ? { chance: n.c } : {}), ...(n.r ? { range: n.r } : {}),
    ...(n.op?.rp ? { repeats: n.op.rp } : {}), ...(n.op?.rc ? { curve: n.op.rc } : {}), ...(n.op?.oc || n.op?.rec ? { plays: playsOf(n.op) } : {}) }));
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
  return { p, t: Math.round(o + n.at * BEAT), d: Math.max(1, Math.round(n.length * BEAT)), v: Math.round(v), ...noteExtras(n, i) };
}
/** A note's chance, range, repeats and plays, checked. */
function noteExtras(n: NoteIn, i: number): Pick<Note, "c" | "r" | "op"> {
  if (n.chance !== undefined && !(n.chance >= 0 && n.chance <= 1)) throw new Error(`note ${i + 1}: chance ${n.chance} (0-1)`);
  if (n.range !== undefined && !(n.range >= 0 && n.range <= 126)) throw new Error(`note ${i + 1}: range ${n.range} (0-126)`);
  if (n.repeats !== undefined && !(Number.isInteger(n.repeats) && n.repeats >= 1 && n.repeats <= 16)) throw new Error(`note ${i + 1}: repeats ${n.repeats} (1-16)`);
  if (n.curve !== undefined && !(n.curve >= -1 && n.curve <= 1)) throw new Error(`note ${i + 1}: curve ${n.curve} (-1 to 1)`);
  const plays = n.plays === undefined ? undefined : PLAYS.find((x) => x.id === n.plays);
  if (n.plays !== undefined && !plays) throw new Error(`note ${i + 1}: plays "${n.plays}" (${PLAYS.map((x) => x.id).join(", ")})`);
  const op = { ...(n.repeats && n.repeats > 1 ? { rp: n.repeats, ...(n.curve ? { rc: n.curve } : {}) } : {}), ...(plays?.oc ? { oc: plays.oc } : {}), ...(plays?.rec ? { rec: plays.rec } : {}) };
  return { ...(n.chance !== undefined && n.chance < 1 ? { c: n.chance } : {}), ...(n.range ? { r: Math.round(n.range) } : {}), ...(Object.keys(op).length ? { op } : {}) };
}

/** Notes change only on a MIDI track (Leo 2026-11-28): a MIDI clip left on an audio track moves to one first. */
function onMidiTrack(model: Model, c: Clip) {
  const t = model.track(c.span.t);
  if (!t?.midi) throw new Error(`${c.name} is on ${t?.name ?? "a track"}, an audio track: notes are edited only on MIDI tracks (togeda move #${c.id} --track <MIDI track>)`);
}

/** Names the next commit, so the history says who wrote it ("Claude: Add Notes on Bass"). */
function named(model: Model, by: string | null, what: string) {
  if (by === null) return; // the window's own edit, not an agent's
  const doc = model.doc as unknown as { setNextCommitMessage?: (m: string) => void };
  doc.setNextCommitMessage?.(`${by}: ${what}`);
}

/** Says (on stderr, once per call) that some notes were locked and left alone; the rest of the edit still went in. */
let lockedNote = (n: number) => { console.warn(`${n} locked note${n === 1 ? "" : "s"} left as ${n === 1 ? "it is" : "they are"} (locked for agents)`); };
export function onLocked(f: (n: number) => void) { lockedNote = f; }

/** A new MIDI track; returns its id. */
export function midiTrack(model: Model, name: string, opts: { after?: string | null; by?: string; role?: TrackRole | null } = {}): string {
  named(model, opts.by ?? "Agent", `New MIDI Track ${name}`);
  const id = model.addMidiTrack(name, undefined, opts.after ?? null);
  // A role from the name when none is given: Drums, Bass, Chords/Keys, Lead/Melody/Top, Pad.
  const role = opts.role !== undefined ? opts.role : guessRole(name);
  if (role) model.setTrackRole(id, role);
  return id;
}
/** A role (pick 60) from a track's name, or null. */
export function guessRole(name: string): TrackRole | null {
  const n = name.toLowerCase();
  return /drum|beat|perc|kit/.test(n) ? "drums" : /bass|sub/.test(n) ? "bass" : /chord|keys|piano|rhodes|organ|comp/.test(n) ? "chords" : /lead|melod|top|hook|vocal/.test(n) ? "lead" : /pad|string|atmo/.test(n) ? "pad" : null;
}

/** A MIDI clip on a MIDI track from `tick`, `bars` long, with these notes; returns its id. */
export function midiClip(model: Model, track: string, tick: number, bars: number, notes: NoteIn[] = [], opts: { name?: string; by?: string } = {}): string {
  const t = model.track(track);
  if (!t?.midi) throw new Error(`${t?.name ?? track} is an audio track: MIDI clips go on MIDI tracks (togeda midi-track)`);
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
  onMidiTrack(model, c);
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

// ---------- Controller lanes (pick 2) ----------

/** A lane by id or name: "pb", "pitch bend", "mod", "mod wheel", "cc1", "1", "sustain", "pressure"… */
export function ccLaneOf(v: string): string {
  const w = v.trim().toLowerCase().replace(/[\s_-]+/g, " ");
  const named = CC_NAMED.find((x) => x.id === w || x.name.toLowerCase() === w);
  if (named) return named.id;
  const alias: Record<string, string> = { bend: "pb", "pitch bend": "pb", pitchbend: "pb", mod: "1", modwheel: "1", expr: "11", sus: "64", pedal: "64", vol: "7", brightness: "74", cutoff: "74", aftertouch: "at", pressure: "at" };
  if (alias[w]) return alias[w];
  const n = w.replace(/^cc ?/, "");
  if (isCcLane(n)) return String(+n);
  throw new Error(`lane ${v}: pitch bend, pressure, a CC number 0-119, or one of ${CC_NAMED.map((x) => x.name).join(", ")}`);
}
/** A clip's controller lanes as beats from its start and values (pitch bend −1..1, the rest 0..127). */
export function readCc(model: Model, clipId: string): Record<string, [beat: number, value: number][]> {
  const c = model.clipById(clipId);
  if (!c?.notes) throw new Error(`clip ${clipId} isn't a MIDI clip`);
  const o = c.span.o / model.midiFramesPerTick(), out: Record<string, [number, number][]> = {};
  for (const [id, pts] of Object.entries(c.cc ?? {}))
    out[ccName(id)] = pts.map(([t, v]) => [Math.round(((t - o) / PPQ) * 1000) / 1000, id === "pb" ? Math.round((v * 2 - 1) * 1000) / 1000 : Math.round(v * 127)]);
  return out;
}
/**
 * A clip's controller lane, in one commit: points as [beat from the clip's start, value] (pitch bend −1..1 with 0 the
 * middle, the rest 0..127), straight lines between; null clears the lane. Only a track's instrument hears it.
 */
export function setCc(model: Model, clipId: string, lane: string, points: [number, number][] | null, opts: { by?: string } = {}): number {
  const c = model.clipById(clipId);
  if (!c?.notes) throw new Error(`clip ${clipId} isn't a MIDI clip`);
  onMidiTrack(model, c);
  if (c.nl) throw new Error(`${c.name} is locked for agents: its lanes stay as they are`);
  const id = ccLaneOf(lane), o = c.span.o / model.midiFramesPerTick();
  const pts: CcPt[] | null = points && points.length ? points.map(([b, v]) => {
    if (!Number.isFinite(b) || !Number.isFinite(v)) throw new Error(`point [${b}, ${v}]: two numbers, a beat and a value`);
    return [Math.max(0, o + b * PPQ), id === "pb" ? Math.min(1, Math.max(0, (v + 1) / 2)) : Math.min(1, Math.max(0, v / 127))];
  }) : null;
  named(model, opts.by ?? "Agent", `${pts ? "Draw" : "Clear"} ${ccName(id)} on ${model.track(c.span.t)?.name ?? "a track"}`);
  model.setClipCC(clipId, id, pts);
  return model.clipById(clipId)?.cc?.[id]?.length ?? 0;
}

// ---------- Scale and note tools (picks 26, 28, Quantize) ----------

/** "1/16", "1/8t", "1/4" → ticks; a number is beats. */
export function gridOf(v: string | number): number {
  if (typeof v === "number") return Math.max(1, Math.round(v * BEAT));
  const m = /^\s*1\/(\d+)(t?)\s*$/.exec(v);
  if (m) return Math.round(((BEAT * 4) / Number(m[1])) * (m[2] ? 2 / 3 : 1));
  const n = Number(v);
  if (Number.isFinite(n) && n > 0) return Math.max(1, Math.round(n * BEAT));
  throw new Error(`"${v}" isn't a grid (1/16, 1/8t, or beats)`);
}

/** The project's scale, or none: "A minor", "F# dorian", "none". */
export function setProjectScale(model: Model, scale: string, opts: { by?: string } = {}): string {
  if (/^(none|off|chromatic)$/i.test(scale.trim())) { named(model, opts.by ?? "Agent", "Scale: none"); model.setScale(null); return "no scale"; }
  const s = parseScale(scale);
  if (!s) throw new Error(`"${scale}" isn't a scale: a root and a name, like "A minor" (${Object.values(SCALES).map((x) => x.label).join(", ")})`);
  named(model, opts.by ?? "Agent", `Scale: ${scaleName(s)}`);
  model.setScale(s);
  return scaleName(s);
}

/** Runs a note tool (midiTools.ts) on a MIDI clip's notes (these ids, or all), as one commit. Returns how many notes it wrote. */
/** The note tools agents can run (the piano roll's, and Pitch and Time's). */
function knownTool(tool: Tool) {
  const known = [...TOOLS.map((t) => t.id), "fit", "humanize", "reverse", "invert", "stretch", "length"];
  if (!known.includes(tool)) throw new Error(`no tool "${tool}": ${known.join(", ")}`);
}

export function transformNotes(model: Model, clipId: string, tool: Tool, settings: ToolSettings, ids: string[] | null = null, opts: { by?: string } = {}): number {
  const c = model.clipById(clipId);
  if (!c?.notes) throw new Error(`clip ${clipId} isn't a MIDI clip`);
  onMidiTrack(model, c);
  knownTool(tool);
  const picked = ids ? c.notes.filter((n) => ids.includes(n.id)) : c.notes;
  const origin = model.midiSourceTick(c, model.tempoMap().tickOfBar(Math.floor(model.tempoMap().barAt(c.span.s) + 1e-9)));
  const ch = transform(tool, picked, settings, model.scale(), origin);
  named(model, opts.by ?? "Agent", `${TOOLS.find((t) => t.id === tool)?.label ?? tool} on ${model.track(c.span.t)?.name ?? "a track"}`);
  const done = model.editNotes(clipId, { put: ch.put, remove: ch.remove }, true, "agent");
  if (!done) throw new Error(c.nl ? `${c.name} is locked for agents` : "the track is protected");
  return done.length;
}

// ---------- Bars (pick 51), .mid (pick 52), harmony (pick 50) ----------

/** "5-8" (or "5") → timeline ticks [start of bar 5, end of bar 8). */
export function barsRange(model: Model, bars: string): [number, number] {
  const m = /^\s*(\d+)\s*(?:-\s*(\d+))?\s*$/.exec(bars);
  if (!m) throw new Error(`"${bars}" isn't bars: like 5-8 or 5`);
  const a = Number(m[1]), b = Number(m[2] ?? m[1]);
  if (a < 1 || b < a) throw new Error(`bars ${bars}: from 1 up, first to last`);
  const map = model.tempoMap();
  return [map.tickOfBar(a - 1), map.tickOfBar(b)];
}

/** The MIDI clips of a track that overlap timeline ticks [a, b). */
function clipsOver(model: Model, track: string, a: number, b: number) {
  return model.clips().filter((c) => c.span.t === track && c.notes && !c.lane && c.span.s < b && model.clipEnd(c) > a);
}

/** A track's notes in bars [a, b) as an agent reads them: beats from bar a's start. */
export function readBars(model: Model, track: string, bars: string): (NoteOut & { clip: string })[] {
  const [a, b] = barsRange(model, bars);
  return clipsOver(model, track, a, b).flatMap((c) => (c.notes ?? []).flatMap((n) => {
    const t = model.midiTickOnTimeline(c, n.t);
    return t >= a && t < b ? [{ id: n.id, clip: c.id, pitch: nameOn(model, track, n.p), note: n.p, at: round((t - a) / BEAT), length: round(n.d / BEAT), velocity: n.v, ...(n.lk ? { locked: true as const } : {}), ...(n.c !== undefined && n.c < 1 ? { chance: n.c } : {}) }] : [];
  })).sort((x, y) => x.at - y.at || x.note - y.note);
}

/**
 * Bar-level edits on a track (pick 51): `clear` takes out the notes that start in those bars, `add` puts
 * notes in with `at` in beats from the first bar's start (into the clip there, or a new one over the bars).
 */
export function editBars(model: Model, track: string, bars: string, edit: { clear?: boolean; add?: NoteIn[] }, opts: { by?: string } = {}): string {
  const t = model.track(track);
  if (!t?.midi) throw new Error(`${t?.name ?? track} is an audio track: notes go on MIDI tracks (togeda midi-track)`);
  const [a, b] = barsRange(model, bars);
  let clips = clipsOver(model, track, a, b), made = 0, gone = 0;
  named(model, opts.by ?? "Agent", `${edit.clear && edit.add?.length ? "Replace" : edit.clear ? "Clear" : "Add to"} bars ${bars} on ${t.name}`);
  if (edit.clear) for (const c of clips) {
    const ids = (c.notes ?? []).filter((n) => { const x = model.midiTickOnTimeline(c, n.t); return x >= a && x < b; }).map((n) => n.id);
    const before = model.clipById(c.id)!.notes!.length;
    model.editNotes(c.id, { remove: ids }, false, "agent");
    gone += before - (model.clipById(c.id)?.notes?.length ?? before);
  }
  if (edit.add?.length) {
    if (!clips.length) {
      const id = model.addMidiClip({ track, tick: a, ticks: b - a, name: "MIDI" }, false);
      if (!id) throw new Error(`${t.name} is protected`);
      clips = [model.clipById(id)!];
    }
    for (const [i, n] of edit.add.entries()) {
      const p = pitchOf(n.pitch);
      if (p === null || !(n.at >= 0) || !(n.length > 0)) throw new Error(`note ${i + 1}: pitch, at (beats from bar ${bars.split("-")[0]}) and length please`);
      const at = a + n.at * BEAT, c = clips.find((x) => x.span.s <= at && model.clipEnd(x) > at) ?? clips[0];
      const r = model.editNotes(c.id, { put: [{ p, t: Math.max(0, Math.round(model.midiSourceTick(c, at))), d: Math.max(1, Math.round(n.length * BEAT)), v: Math.round(n.velocity ?? 100),
        ...noteExtras(n, i) }] }, false, "agent");
      if (r?.length) made++;
    }
  }
  model.doc.commit();
  if (model.lockedOut) lockedNote(model.lockedOut);
  return `bars ${bars} on ${t.name}: ${gone} taken out, ${made} put in`;
}

/** Copies a track's notes in some bars to start at another bar (pick 51), optionally through a note tool. */
export function copyBars(model: Model, track: string, bars: string, toBar: number, opts: { to?: string; tool?: Tool; settings?: ToolSettings; by?: string } = {}): string {
  const src = readBars(model, track, bars);
  const [a, b] = barsRange(model, bars), len = b - a;
  const dest = opts.to ?? track, map = model.tempoMap(), t0 = map.tickOfBar(toBar - 1);
  const lastBar = Math.floor(map.barAt(t0 + len - 1) + 1e-9) + 1;
  let notes = src.map((n) => ({ id: n.id, p: n.note, t: Math.round(n.at * BEAT), d: Math.round(n.length * BEAT), v: n.velocity }));
  if (opts.tool) {
    knownTool(opts.tool);
    const ch = transform(opts.tool, notes, opts.settings ?? {}, model.scale(), 0);
    const keep = notes.filter((n) => !ch.remove.includes(n.id) && !ch.put.some((x) => x.id === n.id));
    notes = [...keep, ...ch.put.map((x, i) => ({ id: x.id ?? `new${i}`, p: x.p, t: x.t, d: x.d, v: x.v }))];
  }
  return editBars(model, dest, `${toBar}-${lastBar}`, { add: notes.map((n) => ({ pitch: n.p, at: n.t / BEAT, length: n.d / BEAT, velocity: n.v })) }, { by: opts.by })
    .replace(/^bars/, `copied bars ${bars} to`);
}

/** MIDI clips (or every MIDI clip) as a .mid: a part per clip, as it plays (its loop repeated), from the earliest one's bar. */
export function exportMid(model: Model, clipIds: string[] | null = null): Uint8Array {
  const clips = model.clips().filter((c) => c.notes && !c.lane && !c.mute && (!clipIds || clipIds.includes(c.id)));
  if (!clips.length) throw new Error("no MIDI clips to export");
  const map = model.tempoMap(), origin = map.tickOfBar(Math.floor(map.barAt(Math.min(...clips.map((c) => c.span.s))) + 1e-9));
  const fpt = model.midiFramesPerTick();
  // A part per track, its clips' notes together, as they play.
  const parts = new Map<string, SmfTrack>();
  for (const c of clips) {
    const o = c.span.o / fpt, part = parts.get(c.span.t) ?? parts.set(c.span.t, { name: model.track(c.span.t)?.name ?? "MIDI", notes: [] }).get(c.span.t)!;
    part.notes.push(...notesIn(c, o, o + c.span.n / fpt).filter((n) => !n.off && n.t >= o).map((n) => ({ p: n.p, t: (model.midiTickOnTimeline(c, n.t) - origin) / BEAT, d: n.d / BEAT, v: n.v, ch: 0 })));
  }
  return writeSmf([...parts.values()], model.bpm(), model.sig());
}

/**
 * A .mid into the project (pick 52): each of its parts on a new MIDI track named after it (or all onto
 * `track`), from `tick`; clips cover whole bars. Returns the clips made.
 */
export function importMid(model: Model, bytes: Uint8Array, opts: { tick?: number; track?: string | null; name?: string; by?: string | null } = {}): { clip: string; track: string; notes: number }[] {
  const smf = readSmf(bytes);
  if (!smf.tracks.length) throw new Error("the MIDI file has no notes");
  const tick = opts.tick ?? 0, bar = model.ticksPerBarAt(tick);
  named(model, opts.by === null ? null : opts.by ?? "Agent", `Import MIDI${opts.name ? ` ${opts.name}` : ""}`);
  const out: { clip: string; track: string; notes: number }[] = [];
  if (opts.track && !model.track(opts.track)?.midi) throw new Error(`${model.track(opts.track)?.name ?? opts.track} is an audio track: a .mid goes onto a MIDI track, or onto new ones`);
  for (const [i, part] of smf.tracks.entries()) {
    const track = opts.track ?? model.addMidiTrack(part.name || `${opts.name ?? "MIDI"}${smf.tracks.length > 1 ? ` ${i + 1}` : ""}`);
    const end = Math.max(...part.notes.map((n) => n.t + n.d)) * BEAT;
    const ticks = Math.max(bar, Math.ceil(end / bar) * bar);
    const id = model.addMidiClip({ track, tick, ticks, name: part.name || opts.name || "MIDI",
      notes: part.notes.map((n) => ({ p: n.p, t: Math.round(n.t * BEAT), d: Math.max(1, Math.round(n.d * BEAT)), v: n.v })) }, false);
    if (id) out.push({ clip: id, track, notes: part.notes.length });
  }
  model.doc.commit();
  return out;
}

// ---------- Harmony (pick 50) ----------

const CHORDS: { suffix: string; tones: number[] }[] = [
  { suffix: "", tones: [0, 4, 7] }, { suffix: "m", tones: [0, 3, 7] }, { suffix: "7", tones: [0, 4, 7, 10] }, { suffix: "maj7", tones: [0, 4, 7, 11] },
  { suffix: "m7", tones: [0, 3, 7, 10] }, { suffix: "dim", tones: [0, 3, 6] }, { suffix: "aug", tones: [0, 4, 8] }, { suffix: "sus4", tones: [0, 5, 7] }, { suffix: "sus2", tones: [0, 2, 7] },
];
const CHORD_ROOTS = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];

/** The chord a set of pitch-class weights fits best ("Am", "F", "G7"), or "N" for none. */
export function chordOf(w: number[]): string {
  const total = w.reduce((a, b) => a + b, 0);
  if (total <= 0) return "N";
  let best = "N", score = 0;
  for (let r = 0; r < 12; r++) for (const c of CHORDS) {
    const inside = c.tones.reduce((a, t) => a + w[(r + t) % 12], 0);
    // Tones in the chord, less what's outside it, a little less for longer chords (prefer triads); the root counts double.
    const s = inside - (total - inside) - 0.05 * total * (c.tones.length - 3) + 0.5 * w[r];
    if (s > score) { score = s; best = CHORD_ROOTS[r] + c.suffix; }
  }
  return best;
}

export type HarmonyBar = { bar: number; chord: string; outOfScale: string[]; clashes: string[]; notes: Record<string, number>;
  /** How the notes sound together (consonance.ts): roughness (a minor second at middle C is 1), its worst moment, periodicity (log2: a major triad 2, minor 3.3), close low pairs. */
  rough: number; worstRough: number; periodicity: number; low: string[] };

/**
 * The MIDI tracks' harmony bar by bar (pick 50): the chord the notes make (weighted by length), notes
 * outside the project's scale, clashes (two tracks a semitone or a minor 9th apart at once), and notes per
 * track. `bass`: notes on a track named Bass (or the lowest one) above C3. Each bar's consonance as the ear hears
 * the notes together (Leo 2026-11-29, rec 5 on the music perception page; consonance.ts): roughness, periodicity
 * and close low voicings, every track's notes at once (clashes between tracks and inside one).
 */
export function harmony(model: Model, bars?: string): { scale: string | null; bars: HarmonyBar[]; bassHigh: string[] } {
  // Drum tracks (pick 60) make no chords and have no key.
  const tracks = model.tracks().filter((t) => t.midi && t.role !== "drums");
  const scale = model.scale();
  const map = model.tempoMap();
  type P = { track: string; p: number; s: number; e: number; v: number };
  const all: P[] = [];
  for (const c of model.clips()) {
    if (!c.notes || c.lane || c.mute || !tracks.some((t) => t.id === c.span.t)) continue;
    const fpt = model.midiFramesPerTick(), o = c.span.o / fpt;
    for (const n of notesIn(c, o, o + c.span.n / fpt)) if (!n.off) all.push({ track: model.track(c.span.t)!.name, p: n.p, v: n.v, s: model.midiTickOnTimeline(c, Math.max(n.t, o)), e: model.midiTickOnTimeline(c, Math.min(n.t + n.d, o + c.span.n / fpt)) });
  }
  const last = all.length ? Math.ceil(map.barAt(Math.max(...all.map((x) => x.e))) - 1e-9) : 0;
  const [b0, b1] = bars ? barsRange(model, bars).map((t) => Math.round(map.barAt(t))) : [0, last];
  const out: HarmonyBar[] = [];
  for (let b = b0; b < Math.max(b1, b0 + 1) && b < last; b++) {
    const s = map.tickOfBar(b), e = map.tickOfBar(b + 1), w = Array(12).fill(0);
    const here = all.filter((x) => x.s < e && x.e > s);
    for (const x of here) w[x.p % 12] += Math.min(x.e, e) - Math.max(x.s, s);
    const outOf = scale ? [...new Set(here.filter((x) => !inScale(scale, x.p)).map((x) => `${pitchName(x.p)} on ${x.track}`))] : [];
    const clashes: string[] = [];
    for (let i = 0; i < here.length; i++) for (let j = i + 1; j < here.length; j++) {
      const x = here[i], y = here[j], d = Math.abs(x.p - y.p);
      if (x.track !== y.track && (d === 1 || d === 13) && x.s < y.e && y.s < x.e) clashes.push(`${pitchName(x.p)} (${x.track}) against ${pitchName(y.p)} (${y.track})`);
    }
    const notes: Record<string, number> = {};
    for (const x of here) if (x.s >= s) notes[x.track] = (notes[x.track] ?? 0) + 1;
    const cons = consonanceOf(here.map((x) => ({ p: x.p, s: x.s, e: x.e, v: x.v })), s, e);
    out.push({ bar: b + 1, chord: chordOf(w), outOfScale: outOf, clashes: [...new Set(clashes)].slice(0, 8), notes, rough: cons.rough, worstRough: Math.round(cons.worstRough * 100) / 100, periodicity: cons.periodicity, low: cons.low.slice(0, 6) });
  }
  const avg = (name: string) => { const ps = all.filter((x) => x.track === name).map((x) => x.p); return ps.length ? ps.reduce((a, c) => a + c, 0) / ps.length : 999; };
  const bass = tracks.find((t) => t.role === "bass")?.name ?? tracks.find((t) => /bass/i.test(t.name))?.name ?? [...tracks].sort((a, c) => avg(a.name) - avg(c.name))[0]?.name;
  const bassHigh = bass ? [...new Set(all.filter((x) => x.track === bass && x.p > 60).map((x) => `${pitchName(x.p)} in bar ${Math.floor(map.barAt(x.s)) + 1}`))].slice(0, 12) : [];
  return { scale: scale ? scaleName(scale) : null, bars: out, bassHigh };
}

// ---------- Notes as text (pick 49) ----------

/**
 * MIDI tracks' notes in some bars as a step grid a model can read like a drum machine: a row per pitch
 * that plays (high to low), a column per step (a 16th unless `step`), `|` at each bar. A cell is `X` where a
 * loud note (velocity 100+) starts, `x` a medium one, `o` a soft one (under 60), `-` while one holds, `.` rest.
 */
export function gridText(model: Model, bars: string, opts: { tracks?: string[]; step?: number } = {}): string {
  const [a, b] = barsRange(model, bars), step = opts.step ?? BEAT / 4, map = model.tempoMap();
  const cells = Math.max(1, Math.round((b - a) / step));
  const out: string[] = [`bars ${bars}, a column every ${step === BEAT / 4 ? "16th" : `${round(step / BEAT)} beat`}: X loud, x medium, o soft, - holds, . rest`];
  const tracks = model.tracks().filter((t) => t.midi && (!opts.tracks || opts.tracks.includes(t.id)));
  for (const t of tracks) {
    const rows = new Map<number, string[]>();
    for (const c of clipsOver(model, t.id, a, b)) {
      const fpt = model.midiFramesPerTick(), o = c.span.o / fpt;
      for (const n of notesIn(c, o, o + c.span.n / fpt)) {
        if (n.off) continue;
        const s = model.midiTickOnTimeline(c, Math.max(n.t, o)), e = model.midiTickOnTimeline(c, Math.min(n.t + n.d, o + c.span.n / fpt));
        if (e <= a || s >= b) continue;
        const row = rows.get(n.p) ?? rows.set(n.p, Array(cells).fill(".")).get(n.p)!;
        const i0 = Math.round((s - a) / step), i1 = Math.max(i0 + 1, Math.round((e - a) / step));
        for (let i = Math.max(0, i0); i < Math.min(cells, i1); i++) {
          if (i === i0) row[i] = n.v >= 100 ? "X" : n.v < 60 ? "o" : "x";
          else if (row[i] === ".") row[i] = "-";
        }
      }
    }
    out.push("", `${t.name}${rows.size ? "" : "  (no notes in these bars)"}`);
    const pad = t.role === "drums" ? 11 : 6;
    if (!rows.size) continue;
    // Bar lines: where each bar starts, in cells.
    const marks = new Set<number>();
    for (let bar = Math.round(map.barAt(a)); map.tickOfBar(bar) < b; bar++) marks.add(Math.round((map.tickOfBar(bar) - a) / step));
    const line = (r: string[]) => r.map((ch, i) => (marks.has(i) ? `|${ch}` : ch)).join("") + "|";
    const head = Array(cells).fill(" ").map((_, i) => (marks.has(i) ? String(Math.round(map.barAt(a + i * step)) + 1) : " "));
    out.push(`${" ".repeat(pad)}${line(head).replace(/\| /g, "|").replace(/\|(\d+)/g, (_m, d) => `|${d}`)}`);
    for (const [p, r] of [...rows].sort((x, y) => y[0] - x[0])) out.push(`${nameOn(model, t.id, p).padEnd(t.role === "drums" ? 10 : 5)} ${line(r)}`);
  }
  return out.join("\n");
}

// ---------- Check the brief's rules (pick 59) ----------

type Hit = { track: string; role: string | null; p: number; s: number; e: number };
/** Every playing note of the MIDI tracks, on the timeline. */
function allNotes(model: Model): Hit[] {
  const out: Hit[] = [];
  for (const c of model.clips()) {
    if (!c.notes || c.lane || c.mute) continue;
    const t = model.track(c.span.t);
    if (!t?.midi) continue;
    const fpt = model.midiFramesPerTick(), o = c.span.o / fpt, end = o + c.span.n / fpt;
    for (const n of notesIn(c, o, end)) if (!n.off) out.push({ track: t.name, role: t.role ?? null, p: n.p, s: model.midiTickOnTimeline(c, Math.max(n.t, o)), e: model.midiTickOnTimeline(c, Math.min(n.t + n.d, end)) });
  }
  return out;
}

/**
 * The brief's rules (`togeda brief`, the project's Notes), checked against the MIDI (pick 59). A line is a
 * rule when it reads as one of:
 *   "in scale" / "stay in key"                      every note (not drums) in the project's scale
 *   "<part> below C3", "<part> above A1"            a track (by name or role: bass, chords, lead, pad)
 *   "no <part or drum> in bars 1-8"                 e.g. "no hats in bars 1-8", "no Keys bars 9-12"
 *   "max 4 notes a beat [on <part>]"                notes starting in any beat
 * Other lines are read as words for agents and left alone. Returns the rules it understood and what breaks them.
 */
export function checkBrief(model: Model, brief: string): { rules: string[]; broken: string[] } {
  const notes = allNotes(model), map = model.tempoMap(), scale = model.scale(), rules: string[] = [], broken: string[] = [];
  const barOf = (t: number) => Math.floor(map.barAt(t) + 1e-9) + 1;
  const part = (w: string) => {
    const k = w.trim().toLowerCase().replace(/s$/, "");
    const drum = Object.entries(DRUMS).filter(([n]) => n === k || n.endsWith(` ${k}`) || n.startsWith(`${k} `)).map(([, p]) => p);
    const w2 = w.trim().toLowerCase();
    return (h: Hit) => h.track.toLowerCase() === w2 || h.track.toLowerCase().replace(/s$/, "") === k || h.role === w2 || h.role === k || (h.role === "drums" && drum.includes(h.p));
  };
  const at = (h: Hit) => `${h.role === "drums" ? drumName(h.p) ?? pitchName(h.p) : pitchName(h.p)} on ${h.track} in bar ${barOf(h.s)}`;
  const list = (hs: Hit[]) => [...new Set(hs.map(at))];
  for (const raw of brief.split("\n")) {
    const line = raw.replace(/^[\s\-*•]+/, "").trim(), l = line.toLowerCase();
    if (!l) continue;
    let m: RegExpExecArray | null;
    if (/\bno (close |muddy )?low voicings?\b|^no mud\b|^clear low end\b/.test(l)) {
      // Close low voicings (consonance.ts): two notes under middle C nearer than 3/4 of an ERB, any tracks.
      rules.push(line);
      for (const b of harmony(model).bars) for (const x of b.low) broken.push(`"${line}": ${x} in bar ${b.bar}`);
    } else if (/\b(in (the )?(scale|key))\b/.test(l)) {
      rules.push(line);
      if (!scale) broken.push(`"${line}": no scale set (togeda scale)`);
      else for (const x of list(notes.filter((h) => h.role !== "drums" && !inScale(scale, h.p)))) broken.push(`"${line}": ${x} is outside ${scaleName(scale)}`);
    } else if ((m = /^(?:keep )?(?:the )?([\w ]+?) (below|under|above|over) ([a-g][#b]?-?\d)\b/i.exec(line))) {
      const lim = pitchOf(m[3][0].toUpperCase() + m[3].slice(1));
      if (lim === null) continue;
      rules.push(line);
      const below = /below|under/.test(m[2].toLowerCase()), is = part(m[1]);
      for (const x of list(notes.filter((h) => is(h) && (below ? h.p >= lim : h.p <= lim)))) broken.push(`"${line}": ${x}`);
    } else if ((m = /^no ([\w ]+?) (?:in |on )?bars? (\d+)(?:\s*-\s*(\d+))?/i.exec(line))) {
      rules.push(line);
      const a = Number(m[2]), b = Number(m[3] ?? m[2]), is = part(m[1]);
      for (const x of list(notes.filter((h) => is(h) && barOf(h.s) >= a && barOf(h.s) <= b))) broken.push(`"${line}": ${x}`);
    } else if ((m = /^max(?:imum)? (\d+) notes? (?:a|per) beat(?: on ([\w ]+))?/i.exec(line))) {
      rules.push(line);
      const max = Number(m[1]), is = m[2] ? part(m[2]) : () => true, beats = new Map<number, Hit[]>();
      for (const h of notes) if (is(h)) { const k = Math.floor(h.s / BEAT); (beats.get(k) ?? beats.set(k, []).get(k)!).push(h); }
      for (const [k, hs] of beats) if (hs.length > max) broken.push(`"${line}": ${hs.length} notes in bar ${barOf(k * BEAT)}, beat ${Math.floor((k * BEAT - map.tickOfBar(barOf(k * BEAT) - 1)) / BEAT) + 1}`);
    }
  }
  return { rules, broken };
}

// ---------- Match a reference (pick 61) ----------

export type RefAnalysis = { groove?: { bar: number; kick: string; snare: string; hats: string }[]; bass?: { pitch: number; at: number; length: number }[]; grooveTemplate?: { offsets: number[]; accents: number[] } | null };
const KIT: Record<"kick" | "snare" | "hats", number[]> = { kick: [35, 36], snare: [37, 38, 39, 40], hats: [42, 44, 46] };
/** A drum hit's kit piece: by its track's name when the kit is split into roles (Kick, Rim, Shaker: roles.ts), else its GM pitch. */
const kitOf = (h: { track: string; p: number }): "kick" | "snare" | "hats" | null => {
  const n = h.track.toLowerCase();
  if (/kick|low perc/.test(n)) return "kick";
  if (/\brim\b|snare|clack|clap/.test(n)) return "snare";
  if (/shaker|\btop\b|hats?\b/.test(n)) return "hats";
  return (["kick", "snare", "hats"] as const).find((k) => KIT[k].includes(h.p)) ?? null;
};

/**
 * An agent's parts against what `togeda music` heard in a reference (pick 61): each bar's kick, snare and
 * hats against the reference's 16ths (shared hits over all hits), and the bass's pitch per 16th against the
 * reference bassline (same pitch class where the reference plays). The reference's bar 1 lines up with
 * `atBar` here. Returns percentages and the bars that differ most.
 */
export function matchReference(model: Model, ref: RefAnalysis, atBar = 1) {
  const map = model.tempoMap(), notes = allNotes(model), S16 = BEAT / 4;
  const origin = map.tickOfBar(atBar - 1);
  const slotOf = (t: number) => Math.round((t - origin) / S16);
  const drums = notes.filter((h) => h.role === "drums");
  const out: { drums: Record<string, number | null>; bass: number | null; bars: { bar: number; score: number; detail: string }[]; steps: Record<string, number | null>; timingMs: number | null } = { drums: {}, bass: null, bars: [], steps: {}, timingMs: null };
  const perBar = new Map<number, number[]>();
  for (const k of ["kick", "snare", "hats"] as const) {
    let both = 0, any = 0;
    for (const g of ref.groove ?? []) {
      const mine = new Set(drums.filter((h) => kitOf(h) === k).map((h) => slotOf(h.s)).filter((x) => Math.floor(x / 16) === g.bar - 1).map((x) => x % 16));
      let b = 0, a = 0;
      for (let i = 0; i < 16; i++) { const r = g[k][i] !== "."; const m = mine.has(i); if (r && m) b++; if (r || m) a++; }
      both += b; any += a;
      if (a) (perBar.get(g.bar) ?? perBar.set(g.bar, []).get(g.bar)!).push(b / a);
    }
    out.drums[k] = drums.length && any ? Math.round((100 * both) / any) : null;
  }
  const bassTrack = model.tracks().find((t) => t.role === "bass")?.name ?? model.tracks().find((t) => t.midi && /bass/i.test(t.name))?.name;
  if (bassTrack && ref.bass?.length) {
    const mine = notes.filter((h) => h.track === bassTrack), refEnd = Math.max(...ref.bass.map((n) => n.at + n.length)) * 4;
    let same = 0, plays = 0;
    for (let i = 0; i < refEnd; i++) {
      const r = ref.bass.find((n) => i >= n.at * 4 && i < (n.at + n.length) * 4);
      if (!r) continue;
      plays++;
      const t = origin + i * S16, m = mine.find((h) => t >= h.s && t < h.e);
      if (m && m.p % 12 === r.pitch % 12) same++;
    }
    out.bass = plays ? Math.round((100 * same) / plays) : null;
  }
  // The groove as statistics (Leo 2026-11-28, v5's drums "grooved from Windhover's template"), never bar for bar:
  // each step's chance of a hit across the bars the drums play, against the reference's; and where my hits sit off
  // the grid by step against its groove template (ms, at this tempo).
  const playing = [...new Set(drums.map((h) => Math.floor(slotOf(h.s) / 16)))];
  for (const k of ["kick", "snare", "hats"] as const) {
    const refBars = ref.groove ?? [];
    if (!refBars.length || !playing.length) { out.steps[k] = null; continue; }
    const theirs = Array.from({ length: 16 }, (_, i) => refBars.filter((g) => g[k][i] !== ".").length / refBars.length);
    const hits = drums.filter((h) => kitOf(h) === k);
    const mine = Array.from({ length: 16 }, (_, i) => playing.filter((b) => hits.some((h) => slotOf(h.s) === b * 16 + i)).length / playing.length);
    out.steps[k] = hits.length ? Math.round(100 * (1 - mine.reduce((a, x, i) => a + Math.abs(x - theirs[i]), 0) / 16)) : null;
  }
  if (ref.grooveTemplate && drums.length) {
    const msPer16 = (60_000 / model.bpm()) / 4, offs: number[][] = Array.from({ length: 16 }, () => []);
    for (const h of drums) { const x = (h.s - origin) / S16, st = Math.round(x); offs[((st % 16) + 16) % 16].push(x - st); }
    const med = (v: number[]) => { const q = [...v].sort((a, b) => a - b); return q[Math.floor(q.length / 2)]; };
    const used = offs.map((v, i) => (v.length ? Math.abs(med(v) - ref.grooveTemplate!.offsets[i]) * msPer16 : null)).filter((x): x is number => x !== null);
    out.timingMs = used.length ? Math.round((used.reduce((a, x) => a + x, 0) / used.length) * 10) / 10 : null;
  }
  out.bars = [...perBar].map(([bar, xs]) => ({ bar: bar + atBar - 1, score: Math.round((100 * xs.reduce((a, b) => a + b, 0)) / xs.length), detail: "" }))
    .sort((a, b) => a.score - b.score).slice(0, 6);
  return out;
}

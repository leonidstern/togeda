// Project model helpers for the arrangement view (collab-data.md CD-8 to
// CD-28). Reads the Loro doc and writes edits, one commit per user action so
// each is one undo step (CD-39).
//
// Takes (MVP decision, Leo 2026-10-26 11:46): a track can hold take lanes.
// Lane metadata lives in the track's data map under flat keys `lane:<id>`;
// clips in a lane carry `lane: <id>`. The first lane plays unless a range of
// another was copied to the main track, as Pro Tools' Copy Selection to Target
// Playlist (Leo 2026-10-28): each copy is its own flat key `cmp:<id>`
// {s, e, lane, at} and a later copy wins where they overlap. Projects from
// before that chose a lane per section (`comp:<sectionKey>`); those still play,
// under any range copied since. Flat keys keep concurrent choices conflict-free.
// Takes edit like Live's and Pro Tools' (Leo 2026-11-08, "make takes like in
// live/protools"): moved, trimmed, faded or dragged to another lane or onto
// the track, and the comp sounds the same, as a main playlist of copies does:
// what the edit takes out of the comp first becomes the track's own clips,
// and a copy whose lane is "" plays no take there (keepComp).

import { LoroDoc, LoroMap, LoroText, LoroTree, type LoroEvent, type LoroEventBatch, type LoroTreeNode, type TreeID } from "loro-crdt/web";
import * as peer from "./peer";
import { dbToPos, posToDb } from "./values";
import { MAX_MARKERS, readMarkers, WarpMap, type WarpMarker } from "./warpmap";
import { nearestRate, nominal, RATES, type Rate } from "./timecode";
import { PPQ, TempoMap, MAX_BPM, MIN_BPM, type SigChange, type TempoPoint } from "./tempomap";

export { PPQ };
export const DEFAULT_FADE_FRAMES = 192; // 4 ms at 48 kHz (PUX-69)

export type Span = { t: string; s: number; o: number; n: number }; // ticks, frames, frames
/** "lin", "eqp", or a bend from -1 (slow start) to 1 (fast start), 0 straight: Live's fade diamond. */
export type FadeShape = "lin" | "eqp" | number;
export type Fades = [number, number, FadeShape, FadeShape];
/** A fade's gain at x (0..1 of the way from silence to full), as the engine plays it. */
export function fadeGain(shape: FadeShape, x: number): number {
  if (shape === "eqp") return Math.sin((x * Math.PI) / 2);
  return typeof shape === "number" && shape !== 0 ? Math.pow(x, Math.pow(2, -2 * shape)) : x;
}
/** A shape as a bend: equal power is about 0.37 (x^0.6). */
export const bendOf = (shape: FadeShape) => (shape === "eqp" ? 0.37 : typeof shape === "number" ? shape : 0);
/** The engine's code for a shape: 2 for equal power, otherwise the bend. */
export const shapeCode = (shape: FadeShape) => (shape === "eqp" ? 2 : bendOf(shape));

export type Lane = { id: string; name: string; by: string; src: string; n: number };
/** A range of a take copied to the main track: ticks, the lane, when (a later one wins where they overlap). */
export type Comp = { id: string; s: number; e: number; lane: string; at: number };
/**
 * One insert on a track, run by Togeda Bridge (bridge/). Each slot is its own
 * map under the track key `fx:<key>`, so two people inserting, bypassing,
 * moving or tweaking plug-ins on one track never overwrite each other: every
 * field merges on its own (last writer wins per field). `pos` orders the
 * chain (a move picks a number between its new neighbours); a removed slot
 * keeps its map with `deleted` set, so a concurrent edit can't bring it back.
 * Parameter values are fields `p:<param id>` (normalised 0..1), written as
 * they change; `sh` is the SHA-256 of the plug-in's own settings, saved
 * after a quiet moment to the bucket (api fxstates.rs, ./fxstates.ts), so a
 * tweak adds a hash to the history instead of the whole blob (Leo
 * 2026-10-27). `state` holds the blob itself (base64, capped at
 * MAX_FX_STATE) in projects from before, and when the upload can't happen
 * (offline); a slot uses `sh` when it has one. The bridge loads the blob and
 * then the values on top, so two people tweaking different knobs both win
 * even though one blob overwrites the other. `info` keeps parameter names
 * and shown values for people without the plug-in. `by` is who changed it
 * last, which the bridge shows before it loads the plug-in. Projects saved
 * before this hold the whole chain under `fx`; the first edit moves it.
 * `rack` names the rack (FxRack) the slot is grouped in.
 */
export type FxSlot = {
  key: string; plugin: string; name: string; vendor: string; format: string;
  bypass: boolean; state: string | null; stateHash: string | null; by: string; pos: number;
  params: Record<string, number>; info: FxParamInfo[] | null; rack: string | null;
  /** Configure (Leo 2026-10-27, as Live's): the picture kind ("none" for none) and the knobs shown, by parameter id; null for automatic. */
  look: { kind: string | null; knobs: string[] | null };
  /** The plug-in preset it was loaded from or saved as (PresetRef), else null. */
  preset: PresetRef | null;
  /** Folded to a narrow strip in Track View, as Live's devices (shared, like a rack's fold). */
  folded: boolean;
  /** An instrument (Leo 2026-11-28, "just instrument on track"): first on a MIDI track it plays the notes. */
  inst?: boolean;
  /**
   * A drum kit Togeda made (AUSampler, Leo 2026-11-30, sample cutting pick 5): its state is Togeda's own XML with
   * the slices as `togeda-audio:<hash>` (sampler.ts), which each Mac's app points at its own Audio Files; what the
   * plug-in hands back never replaces it (it holds this Mac's paths, or AUSampler's default after a missing file).
   */
  kit?: boolean;
  /** A kit's pads muted and soloed (Live's Drum Rack pads, Leo 2026-11-30 "recs" on the kit card): keys, for
   *  everyone, as a track's M and S. The engine leaves out those notes (Engine.fill `midiNotes`, `quietPads`). */
  pads?: { mute: number[]; solo: number[] };
  /** Before surfing (Leo 2026-11-30, "save state if was changed by user so i can return to it"): its settings from
   *  before the last preset surf that kept another sound, tweaks and all; one per slot, not a preset. */
  was?: SurfWas | null;
  /** Sounds an agent offered for it (./offers.ts): plug-in settings, or a kit's pads' files (`pad`). */
  offers?: SoundOffer[];
  /** A kit's pads: which offered sound each plays now (pad key → offer id; none: its first, the original). */
  padOn?: Record<string, string>;
};
/**
 * A sound an agent offered for one place (Leo 2026-11-30, "do recs" on the sound options page, ./offers.ts): a
 * plug-in's settings (`st` or `sh`, values `p`), a kit pad's file (`pad`, `b`) or a clip's audio (`b` from `o`,
 * the clip's own start then `bo`, its tempo `wb`, channel, markers). `db`: its level against the original, so
 * every option plays as loud. `bars`: the ticks it was offered for.
 */
export type SoundOffer = import("zod/mini").output<typeof peer.soundOffer>;
/** A slot's settings as they were (preset surfing's Before surfing): by hash, else inline; its kept values; its name then. */
export type SurfWas = { sh: string | null; st: string | null; p: Record<string, number>; name: string | null };
/**
 * Plug-ins grouped together, as Live's Audio Effect Rack (Leo 2026-10-27;
 * macros come later). Its own map under the track key `rack:<id>` holds the
 * name, a switch that turns all of it off, and whether it is folded; the
 * slots name it in their `rack` field. Its slots always play one after
 * another: readFx pulls them together at the first one's place, so two
 * people moving slots at once can't split a rack. A rack with no slots
 * left isn't shown; ungrouping marks it `deleted`.
 */
export type FxRack = {
  id: string; name: string; bypass: boolean; folded: boolean;
  /** Live's view column (Leo 2026-10-29, compact rack A): the macros and the devices, each shown or hidden. */
  showMacros: boolean; showDevices: boolean;
  /** Macros 1 to this many show even unmapped (+ Macro); mapped or named ones always show. */
  macroCount: number;
  macros: Macro[]; preset: PresetRef | null;
};
/**
 * A rack's macro knob, as in Live. Its value is in the rack map at `mv:<n>`,
 * a name someone gave it at `mn:<n>`, and each parameter it turns at
 * `map:<n>:<slot key>:<param id>` = [min, max] (0..1 each, min above max
 * turns it backwards). One key per mapping, so two people mapping at once
 * both keep theirs. The parameters' own values (`p:`) still carry the sound:
 * moving a macro writes them, so the bridge, export and anyone without the
 * rack open hear it the same.
 */
export type Macro = { v: number; name: string | null; maps: MacroMap[] };
export type MacroMap = { slot: string; param: string; min: number; max: number };
export const MACROS = 8;
/** What a mapped parameter is at a macro value. */
export const macroValue = (m: MacroMap, v: number) => m.min + (m.max - m.min) * v;
/**
 * A rack or plug-in preset (Leo 2026-10-29, presets.ts): the plug-ins in
 * chain order with their settings by hash, parameter values, on/off and
 * Configure look, and for a rack its name, switch and macros (mappings name
 * plug-ins by their place in `slots`). In the account the hashes name
 * settings in the person's preset storage; in a project, in the project's.
 */
export type PresetSlot = Pick<FxSlot, "plugin" | "name" | "vendor" | "format" | "bypass" | "params" | "info" | "look"> & { sh: string | null };
export type PresetRack = {
  name: string; bypass: boolean; showMacros: boolean;
  macros: { v: number; name: string | null; maps: { slot: number; param: string; min: number; max: number }[] }[];
};
export type PresetBody = { v: 1; slots: PresetSlot[]; rack: PresetRack | null };
/**
 * Which preset a rack or slot came from, kept with it in the project under
 * `preset` so everyone sees its name. `base` is the preset as loaded (or as
 * last saved), with settings by the project's hashes: Changed compares with
 * it and Compare and Back To bring it back, for collaborators too. `id` is
 * the owner's preset (null for a plug-in's own factory preset).
 */
export type PresetRef = { id: string | null; name: string; by: string; factory?: boolean; base: PresetBody | null;
  /** A plug-in's own or library sound's folder (preset surfing opens its list there). */
  folder?: string };
/** Parameter values as Changed compares them: to three places. */
const print = (b: PresetBody) => JSON.stringify([
  b.slots.map((s) => [s.plugin, s.bypass, s.look.kind, s.look.knobs,
    Object.keys(s.params).sort().map((k) => [k, Math.round(s.params[k] * 1000)])]),
  b.rack && [b.rack.bypass, b.rack.macros.map((m) => [Math.round(m.v * 1000), m.name, m.maps.map((x) => [x.slot, x.param, Math.round(x.min * 1000), Math.round(x.max * 1000)])])],
]);
/**
 * Whether a rack or plug-in as it is now (`now`) sounds and turns the same as
 * its preset (names, settings blobs and looks of parameter lists aside). A
 * value the preset has but the project doesn't was never touched since: a
 * preset saved from a running plug-in holds every value.
 */
export const samePreset = (now: PresetBody, preset: PresetBody) => print(now) === print({
  ...preset, slots: preset.slots.map((s, i) => ({ ...s, params: Object.fromEntries(Object.keys(now.slots[i]?.params ?? {}).map((k) => [k, s.params[k] ?? NaN])) })),
});

/**
 * A rack (`rack:<id>`) or slot of a track as a preset, settings by the
 * project's hashes, and its slots (for settings that are still inline);
 * null when it isn't there.
 */
export function presetOf(t: Track, unit: string): { body: PresetBody; slots: FxSlot[] } | null {
  const rackId = unit.startsWith("rack:") ? unit.slice(5) : null;
  const slots = t.fx.filter((s) => (rackId ? s.rack === rackId : s.key === unit));
  if (!slots.length) return null;
  const rack = rackId ? t.racks.find((r) => r.id === rackId) : undefined;
  return {
    slots,
    body: {
      v: 1,
      slots: slots.map((s) => ({ plugin: s.plugin, name: s.name, vendor: s.vendor, format: s.format, bypass: s.bypass, sh: s.stateHash,
        params: { ...s.params }, info: s.info, look: { ...s.look } })),
      rack: rack ? {
        name: rack.name, bypass: rack.bypass, showMacros: rack.showMacros,
        macros: rack.macros.map((m) => ({ v: m.v, name: m.name, maps: m.maps.flatMap((x) => {
          const i = slots.findIndex((s) => s.key === x.slot);
          return i < 0 ? [] : [{ slot: i, param: x.param, min: x.min, max: x.max }];
        }) })),
      } : null,
    },
  };
}

/** Whether a slot is off: its own switch, or its rack's. */
/** A plug-in that doesn't run: bypassed, in a bypassed rack, or on an inactive track. */
/** The instrument that plays a MIDI track's notes: its first plug-in, when that is one and is on. */
export const instrumentOf = (t: Pick<Track, "racks" | "off" | "fx" | "midi">): FxSlot | null =>
  t.midi && t.fx[0]?.inst && !fxOff(t, t.fx[0]) ? t.fx[0] : null;
export const fxOff = (t: Pick<Track, "racks" | "off">, s: FxSlot) => !!t.off || s.bypass || (!!s.rack && !!t.racks.find((r) => r.id === s.rack)?.bypass);
/** A saved parameter: `steps` is how many values it has when it steps (2: on/off), absent when smooth. */
export type FxParamInfo = { id: string; name: string; unit: string; text: string; steps?: number };
// base64 chars, 180 KB of settings: one doc update has to fit the relay's
// 256 KiB message cap (CD-50), and the DAWproject importer uses the same cap.
export const MAX_FX_STATE = 240_000;
export const MAX_FX_INFO = 512;        // parameters kept with names
/** What `info` keeps of a plug-in's parameters. */
/**
 * A slot's kept parameter values (`p:<id>`, which Togeda Bridge sets on top of
 * the settings blob) to what the plug-in reported with the settings just read.
 * A patch or preset loaded in the plug-in's own window moves no parameter, so
 * values kept from before it would undo part of it in every print, bounce and
 * reopen (Leo 2026-11-28, "its not what in togeda"). A parameter its lane plays
 * keeps its value (the reply has the lane's), and so does one changed after the
 * settings were read (`kept`: the values when the reply came). Returns whether any changed.
 */
function syncParams(m: LoroMap, params: (FxParamInfo & { v: number })[], laned: Set<string>, kept?: Record<string, number>): boolean {
  if (!params.length) return false;
  const now = new Map(params.filter((p) => !laned.has(p.id)).map((p) => [p.id, p.v]));
  let changed = false;
  for (const k of m.keys()) {
    if (!k.startsWith("p:")) continue;
    const v = now.get(k.slice(2));
    // Changed since the settings were read (`kept`: the values then): the newer value stays.
    if (kept && Math.abs((kept[k.slice(2)] ?? -1) - ((m.get(k) as number) ?? -1)) > 1e-6) continue;
    if (v === undefined || !Number.isFinite(v) || Math.abs(((m.get(k) as number) ?? -1) - v) < 1e-6) continue;
    m.set(k, Math.min(1, Math.max(0, v)));
    changed = true;
  }
  return changed;
}
const fxInfo = (params: (FxParamInfo & { v: number })[]) =>
  params.slice(0, MAX_FX_INFO).map(({ id, name, unit, text, steps }) => (steps && steps > 1 ? { id, name, unit, text, steps } : { id, name, unit, text }));
/**
 * An audio track or a return track (ENG-24, CD-9: tree node kind "return").
 * Returns have no clips, lanes or sends. A track's sends are flat keys
 * `send:<returnId> → [db, pre]` on its node (-200 dB is off, CD-4); a key
 * naming a deleted or missing return is ignored.
 *
 * Routing between tracks (Audio To / Audio From, like Live's I/O): the key
 * `out` names the track or return this audio track plays into (absent or
 * null: the master); `in` names the track a take records from (absent or
 * null: the microphone). Both are shared, so everyone hears the same mix.
 * A route that would close a loop (two people routing A into B and B into
 * A at once) is dropped in track order by routes(), and the engine
 * (Snapshot::prepare) drops the same one.
 */
export type Track = {
  id: string; kind: "audio" | "return"; name: string; color: number; volumeDb: number; pan: number; mute: boolean;
  lanes: Lane[]; comp: Record<string, string>; comps: Comp[]; fx: FxSlot[]; racks: FxRack[]; sends: Record<string, Send>;
  out: string | null; input: string | null;
  /**
   * Pro Tools' track timebase (Leo 2026-10-28): "bars" clips and automation
   * keep their bar when the tempo changes; "time" ones keep their time, as
   * the picture does. The `tb` key when someone chose; otherwise audio tracks
   * are Time in a project with a picture, Bars without. The guide track is Time.
   */
  timebase: Timebase;
  /**
   * A group track (Logic's summing stack, Live's group): an audio track with
   * no clips whose members are its children in the track tree. A member
   * with no Audio To plays into it. Groups can hold groups.
   */
  group?: boolean;
  /**
   * A group made closed (an agent's or Combine into Kit's, Leo 2026-11-30 sound groups): it starts closed for
   * each person until they open it (their own fold after that, main.tsx closedGroups).
   */
  closed?: boolean;
  /** The group this track is in, or null at the top. */
  parent?: string | null;
  /** How many groups deep (0 at the top). */
  depth?: number;
  /**
   * A VCA (Pro Tools' VCA Master, Logic's VCA): a fader with no audio that
   * moves the tracks following it (`vcaOf`) by as much, with its mute, solo
   * and volume automation. No clips, Out, sends or plug-ins.
   */
  vca?: boolean;
  /** The VCA this track follows. */
  vcaOf?: string | null;
  /** The mix group (Pro Tools) this track is in: volume, mute, solo and selection move together. */
  mix?: string | null;
  /** Solo Safe (Pro Tools' Cmd-click on S): soloing other tracks never mutes it. Shared. */
  safe?: boolean;
  /** Inactive (Pro Tools' Make Inactive): plays nothing, its plug-ins don't run, it can't solo. Shared. */
  off?: boolean;
  /**
   * A MIDI track (Leo 2026-11-28, piano roll stage 1): an audio track whose
   * clips are MIDI clips (notes, no audio). Its notes play the engine's test
   * tone for now; inserts, fader, sends and Output work as on any track.
   */
  midi?: boolean;
  /** What the part does (Leo 2026-11-28, pick 60): agents, the harmony check and drum names (pick 57) read it. */
  role?: TrackRole;
  /**
   * Protect Track (Logic's, Leo 2026-10-29): locked for everyone, nothing on
   * it moves (clips, gain, fades, automation, plug-ins, fader, mute) until
   * someone who can edit unprotects it. Who did it, by name for the toast.
   */
  protect?: Protection;
};
export type Protection = { by: string; name: string; at: number };
/** A kit pad's source (kitTracks.ts): its key, name and file, the source track, the hit's song tick, the slice's frames, its level. */
export type KitSource = { key: number; name: string; hash: string; track: string; tick: number; frames: number; gainDb: number };
export const TRACK_ROLES = ["drums", "bass", "chords", "lead", "pad"] as const;
export type TrackRole = (typeof TRACK_ROLES)[number];
/** Whether a track can hold clips: a group or a VCA can't. */
export const holdsClips = (t: Track | undefined) => !!t && t.kind === "audio" && !t.group && !t.vca;
/**
 * MIDI and audio stay apart (Leo 2026-11-28, "make midi tools not work in audio tracks"): MIDI clips
 * (notes, the piano roll, the note tools) only on MIDI tracks, audio clips only on audio tracks.
 */
export const fitsTrack = (c: Pick<Clip, "notes">, t: Track | undefined) => holdsClips(t) && !!c.notes === !!t!.midi;
/** A mix group: tracks whose volume (relative), mute, solo and selection move together while it's on. */
export type MixGroup = { id: string; name: string; color: number; on: boolean };
export type Timebase = "bars" | "time";
/** Where a track plays, after loop checks. `wanted` is what its Audio To says. */
export type Route = { to: string | null; wanted: string | null; problem: "loop" | "missing" | null };
export type Send = [db: number, pre: boolean];
export const MAX_RETURNS = 4;     // ENG-24, PUX-228
export const SEND_OFF_DB = -200;  // -inf (CD-4)
/** A grouped track's Output when Main was picked on purpose (an unset Output plays into its group). */
export const MAIN_OUT = "master";
export const returnLetter = (i: number) => String.fromCharCode(65 + i);
/** Key for a send drag's live value in LocalState.liveVol. */
export const sendKey = (track: string, ret: string) => `send:${track}:${ret}`;
export type Clip = {
  id: string; span: Span; name: string; blob: string | null; ch: number | null;
  gainDb: number; fades: Fades | null; ct: number; lane: string | null;
  warp: Warp | null; wb: number | null; wm: WarpMarker[];
  /** Clip gain line points, by source frame (GainPt). Empty: a flat line at gainDb. */
  gp: GainPt[];
  /**
   * A crossfade with the clip that ends where this one starts (Pro Tools'
   * crossfades, Leo 2026-10-28): it starts `xf` source frames before the edit,
   * which this clip plays from its earlier audio, and runs to the end of its
   * fade-in; that clip plays on under it to there. Both fades are equal power.
   * Null: an ordinary fade-in.
   */
  xf: number | null;
  /** The crossfade's link, set in the Fades dialog: equal power or equal gain. Left out: equal gain across a cut in one recording, else equal power. */
  xs?: "eqp" | "lin";
  /** Process Clip: the steps rendered onto this clip's audio, or null. `blob` is the one playing. */
  pv: ClipProc | null;
  /**
   * Spotted to the picture (Spot to a timecode): the clip keeps its time, not
   * its bar, when the tempo changes, as the picture does. The guide track's
   * clips do too, without the mark.
   */
  spot?: boolean;
  /**
   * Where a clip on a Time track (or spotted) is heard, to the frame: its
   * start tick then, the frame, and the tempo map's hash then (Model.mapHash).
   * Ticks can't hold a time exactly, so this keeps a Time clip on its frame
   * through any number of tempo changes. Used only while all three still hold.
   */
  tf?: [number, number, string];
  /** Muted (Pro Tools' Clip Mute, Live's 0): kept on the timeline, greyed, not heard or exported. */
  mute?: boolean;
  /** Locked (Pro Tools' Time Lock, Ardour's Lock): it can't be moved or trimmed until unlocked. Shared. */
  lock?: boolean;
  /** Its own color (a track color index), else the track's. */
  color?: number;
  /** A repeat made by dragging the loop corner (Logic's loop pointer): the id of the clip it repeats. */
  lg?: string;
  /**
   * A MIDI clip's notes (keys `n:<id>` on the clip, one per note, so two
   * people editing different notes of one clip both keep theirs). Their
   * ticks count from the clip's source start: a MIDI clip's "source" is
   * MIDI_BPM steady time, so trims, splits, slips and copies work on it as
   * on warped audio (its span is in those frames). Absent on audio clips.
   */
  notes?: Note[];
  /** A MIDI clip's loop (Live's clip loop): source ticks [start, start + length) repeat over the whole clip. */
  ml?: [number, number];
  /** Lock for Agents on the whole clip (pick 15): agents can't touch any of its notes. */
  nl?: boolean;
  /** Clip Aliases (pick 69, Bitwig 6's): clips with the same id play the same notes; an edit to one is an edit to all. */
  alias?: string;
  /** Controller lanes (pick 2, ccLanes.ts): pitch bend, pressure and CCs by lane id, points in source ticks. */
  cc?: CcLanes;
  /** Other audio an agent offered for this clip (./offers.ts), the original first; `offerOn` the one it plays. */
  offers?: SoundOffer[];
  offerOn?: string;
};
/** A MIDI note: pitch 0-127, start and length in ticks from the clip's source start, velocity 1-127. */
/** `lk`: locked for agents (Leo 2026-11-28, pick 15): an agent can't change, move or delete it; you still can. */
/**
 * `c`: chance it plays, 0-1 (Live's note chance, pick 27; left out: always);
 * `r`: velocity range, it plays up to this much softer, at random (left out: none).
 */
export type Note = { id: string; p: number; t: number; d: number; v: number; lk?: boolean; c?: number; r?: number;
  /** Deactivated (Live's, 0, pick 40): kept, drawn grey, not heard. */
  off?: boolean;
  /** Bitwig's Operators (picks 63, 64): repeats, and which loop passes it plays on. */
  op?: NoteOps };
/**
 * `rp`: repeats, 2-16 hits inside the note's length; `rc`: their curve, below 0 slowing down, above 0 speeding
 * up. `oc`: occurrence, "first" pass of the clip's loop only, or "later" ones only. `rec`: recurrence,
 * [length 1-16, mask]: on loop pass i it plays when bit (i % length) of mask is set.
 */
export type NoteOps = { rp?: number; rc?: number; oc?: "first" | "later"; rec?: [number, number] };
function readOps(v: unknown): NoteOps | null {
  if (!v || typeof v !== "object") return null;
  const o = v as Record<string, unknown>, out: NoteOps = {};
  if (typeof o.rp === "number" && o.rp >= 2) out.rp = Math.min(16, Math.round(o.rp));
  if (typeof o.rc === "number" && Number.isFinite(o.rc)) out.rc = Math.max(-1, Math.min(1, o.rc));
  if (o.oc === "first" || o.oc === "later") out.oc = o.oc;
  if (Array.isArray(o.rec) && o.rec.length === 2 && o.rec.every((x) => typeof x === "number") && o.rec[0] >= 1) out.rec = [Math.min(16, Math.round(o.rec[0] as number)), (o.rec[1] as number) & 0xffff];
  return Object.keys(out).length ? out : null;
}
/** A note as stored: [pitch, tick, length, velocity], then 1 when it's locked for agents, then its chance and velocity range when set. */
export const noteValue = (n: Omit<Note, "id">) => {
  const c = n.c !== undefined && n.c < 1 ? n.c : null, r = n.r ? n.r : null;
  if (n.op && Object.keys(n.op).length) return [n.p, n.t, n.d, n.v, n.lk ? 1 : 0, c ?? 1, r ?? 0, n.off ? 1 : 0, n.op];
  if (n.off) return [n.p, n.t, n.d, n.v, n.lk ? 1 : 0, c ?? 1, r ?? 0, 1];
  return c !== null || r !== null ? [n.p, n.t, n.d, n.v, n.lk ? 1 : 0, c ?? 1, r ?? 0] : n.lk ? [n.p, n.t, n.d, n.v, 1] : [n.p, n.t, n.d, n.v];
};
/**
 * Versions of some bars of a MIDI clip, source ticks [s, e); each take's notes
 * are [pitch, tick, length, velocity] in the clip's source ticks. Only `togeda
 * taste rank` makes them now, to rank an agent's ideas before it writes one
 * (A/B/C takes on replies were removed 2026-11-29: agents offer versions as scenes).
 */
export type Takes = { clip: string; s: number; e: number; list: { label: string; notes: [number, number, number, number][] }[] };
export const takeNotes = (t: Takes, i: number): Note[] => (t.list[i]?.notes ?? []).flatMap(([p, tk, d, v], k) => {
  const n = readNote(`take${i}-${k}`, [p, tk, d, v]);
  return n ? [n] : [];
});
/** A MIDI clip's source runs at this tempo: its frames and ticks are one fixed ratio apart. */
export const MIDI_BPM = 120;
export const NOTES_PER_CLIP_MAX = 20_000;

// Controller lanes on MIDI clips (pick 2): the stored shape; drawing and playing them is in ccLanes.ts.
export type CcPt = [tick: number, v: number];
export type CcLanes = Record<string, CcPt[]>;

export const CC_POINTS_MAX = 4000;
/** A lane id is pb, at or a control change 0-119 (120-127 are channel mode messages). */
export const isCcLane = (id: string) => id === "pb" || id === "at" || (/^\d{1,3}$/.test(id) && +id >= 0 && +id <= 119);
/** A lane's points as stored, cleaned: finite, ticks ≥ 0, values clamped, sorted, at most CC_POINTS_MAX. */
export function readCcPts(v: unknown): CcPt[] | null {
  if (!Array.isArray(v)) return null;
  const pts: CcPt[] = [];
  for (const p of v) {
    if (!Array.isArray(p) || p.length < 2 || !Number.isFinite(p[0]) || !Number.isFinite(p[1]) || p[0] < 0) continue;
    pts.push([p[0], Math.min(1, Math.max(0, p[1]))]);
    if (pts.length >= CC_POINTS_MAX) break;
  }
  pts.sort((a, b) => a[0] - b[0]);
  return pts.length ? pts : null;
}

/** The longest note, ticks (1,024 bars of 4/4): torture tests asked for 10⁹ and the roll and engine choked. */
export const NOTE_LEN_MAX = 1024 * 4 * 960;
/** The warp a MIDI clip carries so the clip follows the project's tempo (no audio is warped). */
export const MIDI_WARP: Warp = { on: true, mode: "repitch", transpose: 0, formants: false };
export function readNote(id: string, v: unknown): Note | null {
  if (!Array.isArray(v) || v.length < 4) return null;
  const [p, t, d, vel] = v as number[];
  if (![p, t, d, vel].every(Number.isFinite) || p < 0 || p > 127 || t < 0 || d <= 0) return null;
  const [, , , , lk, ch, rg, off, ops] = v as unknown[];
  const op = readOps(ops);
  return { id, p: Math.round(p), t, d: Math.min(d, NOTE_LEN_MAX), v: Math.max(1, Math.min(127, Math.round(vel))), ...(lk === 1 ? { lk: true } : {}),
    ...(typeof ch === "number" && ch >= 0 && ch < 1 ? { c: Math.round(ch * 100) / 100 } : {}),
    ...(typeof rg === "number" && rg > 0 ? { r: Math.min(126, Math.round(rg)) } : {}), ...(off === 1 ? { off: true } : {}), ...(op ? { op } : {}) };
}
/** The notes a clip plays in source ticks [a, b): its own, or its loop's repeated across. Each keeps its id (repeats share it). */
export function notesIn(c: Pick<Clip, "notes" | "ml">, a: number, b: number): (Note & { pass?: number })[] {
  const notes = c.notes ?? [];
  if (!c.ml) return notes.filter((n) => n.t < b && n.t + n.d > a);
  const [ls, ll] = c.ml;
  const out: (Note & { pass?: number })[] = [];
  if (ll <= 0) return out;
  const inLoop = notes.filter((n) => n.t >= ls && n.t < ls + ll);
  for (let k = Math.floor((a - ls) / ll) - 1; ls + k * ll < b; k++) {
    for (const n of inLoop) {
      const t = n.t + k * ll, d = Math.min(n.d, ls + ll - n.t);
      if (t < b && t + d > a && t >= 0) out.push({ ...n, t, d, pass: Math.max(0, k) });
    }
  }
  return out;
}
/**
 * The notes a clip plays in source ticks [a, b) with Bitwig's Operators applied (picks 63, 64): a note that
 * isn't on this loop pass (occurrence, recurrence) is left out, and one with repeats becomes its hits.
 */
export function playedIn(c: Pick<Clip, "notes" | "ml">, a: number, b: number): Note[] {
  return notesIn(c, a, b).flatMap((n) => {
    const op = n.op, pass = n.pass ?? 0;
    if (op?.oc === "first" && pass > 0) return [];
    if (op?.oc === "later" && pass === 0) return [];
    if (op?.rec && !((op.rec[1] >> (pass % op.rec[0])) & 1)) return [];
    if (!op?.rp || op.rp < 2) return [n];
    const k = op.rp, e = Math.pow(2, -(op.rc ?? 0)), at = (i: number) => n.t + Math.round(n.d * Math.pow(i / k, e));
    // Only the hits inside [a, b): a long note's other hits belong to other windows.
    return Array.from({ length: k }, (_, i) => ({ ...n, id: `${n.id}~${i}`, t: at(i), d: Math.max(1, at(i + 1) - at(i)) })).filter((h) => h.t < b && h.t + h.d > a);
  });
}
/**
 * Process Clip (Pro Tools' AudioSuite, Leo 2026-10-28): plug-ins rendered
 * onto a clip's audio, one step at a time, the original kept. Each step is a
 * file of the original's frames [at, at + n) through the step before it and
 * then its plug-in (`p`, settings `sh` by hash or `st` inline, values `v`).
 * `on` steps play: 0 is the original, and the clip's `blob` is always the
 * file that plays, so the engine and exports need nothing new. Copies and
 * split pieces carry the same value and are processed together.
 */
export type ProcStep = { b: string; at: number; n: number; p: { id: string; name: string; vendor: string; format: string };
  sh: string | null; st: string | null; v: Record<string, number>; by: string; t: number };
/** `ch`: the original's channel the clip played (steps are that channel alone). */
export type ClipProc = { ob: string; ch?: number | null; on: number; steps: ProcStep[] };
/** Where the clip's playing file starts in the original's frames. */
export const procAt = (pv: ClipProc | null) => (pv && pv.on > 0 ? pv.steps[pv.on - 1].at : 0);
/**
 * A point on a clip's gain line, one atomic value `gp` per clip: the source
 * frame it sits on (so trimming, splitting and copying keep it on the same
 * sound) and dB on top of the clip's gain, so the Gain field moves the whole
 * line. Straight in dB between points, flat before the first and after the
 * last (engine: daw/player.h GainEnv).
 */
export type GainPt = [f: number, db: number];
export const GAIN_PTS_MAX = 1000;

/** Automation (automation.md AUT-10 to AUT-14): volume in dB (-60 and below is off), pan -1..1. */
export type AutoTarget = "vol" | "pan";
export type AutoPt = { id: string; tick: number; v: number; sub: number };
/** One lane: `node` is the track id, or Main's id (model.masterId()). Points sort by tick, then sub. */
export type AutoLane = { node: string; target: string; read: boolean; pts: AutoPt[] };
export const AUTO_PTS_MAX = 10_000; // per lane (AUT-14)
export const autoRef = (node: string, target: string) => `${node}/${target}`;
/** A value inside the target's range. */
export function autoClamp(target: string, v: number): number {
  return target === "pan" ? Math.max(-1, Math.min(1, v)) : target === "vol" ? Math.max(-60, Math.min(6, v)) : Math.max(0, Math.min(1, v));
}
/** A lane's value at `tick` (AUT-13): flat outside its points, straight between; volume runs in fader position. */
export function autoValueAt(pts: readonly AutoPt[], target: string, tick: number): number {
  if (!pts.length) return 0;
  let lo = 0, hi = pts.length; // first point after tick
  while (lo < hi) { const m = (lo + hi) >> 1; if (pts[m].tick <= tick) lo = m + 1; else hi = m; }
  if (lo === 0) return pts[0].v;
  if (lo === pts.length) return pts[lo - 1].v;
  const a = pts[lo - 1], b = pts[lo], u = (tick - a.tick) / (b.tick - a.tick);
  if (target !== "vol") return a.v + (b.v - a.v) * u;
  const pa = dbToPos(a.v), pb = dbToPos(b.v);
  return posToDb(pa + (pb - pa) * u);
}
/** A clip's gain line in dB at source frame f: its gain plus the line. */
export function gainLineDb(c: Pick<Clip, "gainDb" | "gp">, f: number): number {
  const p = c.gp;
  if (!p.length) return c.gainDb;
  if (f <= p[0][0]) return c.gainDb + p[0][1];
  for (let i = 1; i < p.length; i++) {
    if (f < p[i][0]) return c.gainDb + p[i - 1][1] + ((p[i][1] - p[i - 1][1]) * (f - p[i - 1][0])) / (p[i][0] - p[i - 1][0]);
  }
  return c.gainDb + p[p.length - 1][1];
}
/** Points sorted by frame, one per frame, rounded (frames whole, dB to 0.1). */
export function tidyGainPts(pts: readonly GainPt[]): GainPt[] {
  const out: GainPt[] = [];
  for (const [f, db] of [...pts].sort((a, b) => a[0] - b[0])) {
    const p: GainPt = [Math.max(0, Math.round(f)), Math.round(Math.max(-96, Math.min(48, db)) * 10) / 10];
    if (out.length && out[out.length - 1][0] === p[0]) out[out.length - 1] = p; else out.push(p);
  }
  return out.slice(0, GAIN_PTS_MAX);
}
/** Warp modes (ENG-81, Live's names): Complex keeps the pitch, Re-Pitch is tape style, Beats slices at transients. */
export type WarpMode = "complex" | "repitch" | "beats";
export const WARP_MODES: { id: WarpMode; label: string }[] = [
  { id: "beats", label: "Beats" }, { id: "repitch", label: "Re-Pitch" }, { id: "complex", label: "Complex" },
];
/**
 * A clip's warp settings, one atomic value `warp` = [on, mode, transpose,
 * formants] (CD-13): transpose in semitones (Complex and Beats), formants
 * kept when transposing (Complex). `wb` is the Seg. BPM: the tempo of the
 * clip's audio, and warp markers are flat keys `wm:<source frame>` → clip
 * beat (./warpmap.ts). A warped clip's span stays in source frames; its
 * length in ticks comes from its warp map, so it stays the same number of
 * beats at any project tempo and its audio is stretched to fit (./warp.ts).
 * Turning Warp off keeps `wb` and the markers, as in Live.
 */
export type Warp = { on: boolean; mode: WarpMode; transpose: number; formants: boolean };
/** Whether a clip plays warped: Warp on and its tempo known. */
export const isWarped = (c: Pick<Clip, "warp" | "wb">): boolean => !!c.warp?.on && !!c.wb;
/** What the warp helpers read from a clip (arrangement or Session). */
export type Warpable = Pick<Clip, "warp" | "wb"> & { wm?: readonly WarpMarker[] };
/**
 * A section marker. `time`: it keeps its time when the tempo changes (Logic's
 * Lock SMPTE Position): the `lock` key when someone chose, else locked in a
 * project with a picture.
 */
export type Marker = { id: string; tick: number; name: string; time: boolean; color?: number };
/** A file in Project Audio, shared by everyone in the project; `folder` null is the top level. */
/** The Notes tab holds up to this many characters. */
export const NOTES_MAX = 20_000;
export type ProjectFile = { hash: string; name: string; frames: number; folder: string | null; by: string; at: number; deleted: boolean; stamp?: number };
export type ProjectFolder = { id: string; name: string; pos: number };

/**
 * An automation lane being written whole (automation.md AUT-10, AUT-11): the
 * lane key `auto:<target>` on the track gets `meta`, each point goes to the
 * root `autoPts` as [laneRef, tick, value, sub].
 */
export type ImportLane = { target: string; meta: Record<string, unknown>; points: [number, number, number][] };
/** What a DAWproject import writes (dawproject/apply.ts). Sends name their return by index into `tracks`. */
export type ImportFx = Pick<FxSlot, "key" | "plugin" | "name" | "vendor" | "format" | "bypass" | "state" | "by"> & { stateHash?: string | null; /** Parameter id -> 0..1, for a plug-in that comes without saved settings. */ params?: Record<string, number> };
export type ImportTrack = {
  kind: "audio" | "return"; name: string; color: number; volumeDb: number; pan: number; mute: boolean;
  fx: ImportFx[];
  sends: { to: number; db: number; pre: boolean }[];
  /** Audio To, by index into `tracks`; null for the master (or the group it's in). */
  out: number | null;
  /** A group: its tracks sit inside it (by `parent`) and play into it. */
  group?: boolean;
  /** The group this track sits in, by index into `tracks` (an earlier one). */
  parent?: number | null;
  clips: { tick: number; blob: string; frames: number; offset: number; name: string; fades: Fades | null;
    warp?: { wb: number; wm: WarpMarker[]; mode: WarpMode };
    /** From an AAF (aaf/apply.ts): clip gain and its line, a crossfade with the clip before, clip mute, the file's channel, spotted to the picture. */
    gainDb?: number; gp?: GainPt[]; xf?: number | null; mute?: boolean; ch?: number | null; spot?: boolean }[];
  auto: ImportLane[];
};
export type ImportSpec = {
  bpm: number | null; sig: [number, number] | null;
  /** Soft-deletes the project's tracks that hold no clips (a new project's starter tracks). */
  clearEmpty: boolean;
  tracks: ImportTrack[];
  /** Main: its volume, lanes, and plug-ins added after its own. */
  master: { volumeDb: number; auto: ImportLane[]; fx: ImportFx[] } | null;
  markers: { tick: number; name: string }[];
  /** An empty project's tempo map from the file: tempo points and signature changes (./tempomap.ts). */
  tempo?: { tick: number; bpm: number; ramp: boolean }[];
  sigs?: { bar: number; n: number; d: number }[];
};
/** Model.copyTracksFrom: which tracks, and where their time goes. */
export type TrackCopyOpts = {
  /** The source's audio tracks to copy, in its order (groups, VCAs and returns are left out). */
  ids: string[];
  /** Ticks added to every clip and point after the tempo mapping (Import Tracks' At the Insert Line). */
  shift?: number;
  /** Only the source's ticks [s, e): clips cut to fit (take lanes and Session clips left out), points inside. */
  range?: [number, number] | null;
  /** Added to a name this song already has, e.g. " (Mix v3)". */
  suffix?: string;
  /** The new tracks go right after this one, else at the end. */
  after?: string | null;
  /** The groups they're in come too, holding them (Save as New Project); otherwise they land at the top. */
  groups?: boolean;
};
/** One sync message is at most 256 KiB (CD-50); an import commits in pieces below this. */
const IMPORT_COMMIT_BYTES = 150_000;
export type Section = { key: string; start: number; end: number; name: string };
/**
 * The picture track (video design, section A). Only what describes the file
 * is shared: everyone links their own copy on their computer, and the video
 * itself never goes into the project. `id` changes when the video is
 * replaced, so cut marks found for the old one are dropped. `tc` is the
 * timecode of its first frame, as a frame count. Meta keys: `video` (this),
 * `videoRate` ([fps, drop frame]), `videoAt` (where its first frame plays,
 * in seconds of the song, so a tempo change doesn't move the picture), and
 * `videoCuts` (where the picture cuts, found by whoever linked it first).
 */
export type Video = { id: string; name: string; size: number; dur: number; w: number; h: number; tc: number; by: string;
  /**
   * A code picture (Leo 2026-11-29, recs 14-17 of the picture pins page): an animated SVG or an HTML page whose
   * text is in the project (`pictureCode`, ./codePicture.ts), so there's no file to link.
   */
  code?: "svg" | "html" | "cut";
  /** A video linked from an address (rec 12): every computer downloads it from there once. */
  src?: string };
/**
 * The 720p copy of the video that collaborators play (video design, section
 * B), uploaded only when someone with the file chose Share Copy. `id` is the
 * video it was made from; `hash` its SHA-256 in the media store. Meta key
 * `videoCopy`.
 */
export type VideoCopy = { id: string; hash: string; size: number; w: number; h: number; by: string };
/**
 * One cut of the picture kept beside the others (v11, v12, v13): its file,
 * its cut marks and its shared copy. The one playing lives in the `video`,
 * `videoCuts` and `videoCopy` keys; `videoVersions` keeps them all in the
 * order they came in, the playing one as it was when it was last left.
 */
export type VideoVersion = { v: Video; cuts: number[] | null; copy: VideoCopy | null };
/** "v12" from "Ep3_v12.mp4" or "Reel 2 V3 final.mov", else "Cut 2" by its place in the list. */
export function versionLabel(v: Video, i: number): string {
  const m = /(?:^|[^a-z0-9])v(?:er(?:sion)?)?[ _.-]?(\d{1,4})(?![0-9])/i.exec(v.name.replace(/\.[^.]+$/, ""));
  return m ? `v${Number(m[1])}` : `Cut ${i + 1}`;
}
export const MAX_CUTS = 5000;
/** Repeats one loop drag makes at most. */
export const MAX_REPEATS = 256;
/** A clip's own color: a track color index, else null. */
export function clipColor(v: unknown): number | null {
  return Number.isInteger(v) && (v as number) >= 0 && (v as number) < 12 ? (v as number) : null;
}

export function newId(): string {
  const b = crypto.getRandomValues(new Uint8Array(12));
  return btoa(String.fromCharCode(...b)).replace(/\+/g, "-").replace(/\//g, "_");
}

/** A track's id: the one kept in its data, else its tree id (see Model.node). */
const nodeKey = (n: LoroTreeNode): string => peer.or(peer.str, n.data.get("id"), n.id);

// ---------- Lanes by time ----------
//
// Things on one lane (a track's clips, a timeline row's clips) found by time:
// sorted by start, with the latest end so far, so the ones that touch a
// stretch of time come from a binary search instead of a walk over all of
// them. The idea is Ardour's sorted playlists (ideas only: Ardour is GPL).
// Results keep the order the things were given in (creation order for clips,
// drawing order for a row), so "the topmost" stays the last one.

export class Sorted<T> {
  /** Positions in `items`, by start (ties keep their order). */
  private by: Int32Array;
  private s: Float64Array;
  private e: Float64Array;
  /** The latest end among the first i+1 by start. */
  private reach: Float64Array;

  constructor(readonly items: readonly T[], start: (x: T) => number, end: (x: T) => number) {
    const n = items.length, s0 = new Float64Array(n);
    for (let i = 0; i < n; i++) s0[i] = start(items[i]);
    const by = Array.from({ length: n }, (_, i) => i).sort((a, b) => s0[a] - s0[b] || a - b);
    this.by = Int32Array.from(by);
    this.s = new Float64Array(n);
    this.e = new Float64Array(n);
    this.reach = new Float64Array(n);
    let r = -Infinity;
    for (let k = 0; k < n; k++) {
      const i = by[k];
      this.s[k] = s0[i];
      this.e[k] = end(items[i]);
      this.reach[k] = r = Math.max(r, this.e[k]);
    }
  }

  get length(): number { return this.items.length; }
  /** The latest end of them all (-Infinity: none). */
  get end(): number { return this.reach.length ? this.reach[this.reach.length - 1] : -Infinity; }

  /** Positions (in `items`, ascending) of those that start at or before b and end at or after a. */
  indexes(a: number, b: number): number[] {
    const { s, e, reach, by } = this, n = s.length;
    let lo = 0, hi = n;
    while (lo < hi) { const m = (lo + hi) >> 1; if (s[m] <= b) lo = m + 1; else hi = m; }
    const end = lo; // s[k] <= b for k < end
    lo = 0; hi = end;
    while (lo < hi) { const m = (lo + hi) >> 1; if (reach[m] < a) lo = m + 1; else hi = m; }
    const out: number[] = [];
    for (let k = lo; k < end; k++) if (e[k] >= a) out.push(by[k]);
    return out.sort((x, y) => x - y);
  }

  /** Those that start at or before b and end at or after a, in their given order. */
  touching(a: number, b: number): T[] { return this.indexes(a, b).map((i) => this.items[i]); }

  /** The earliest start after t (Infinity: none). */
  nextStart(t: number): number {
    const s = this.s;
    let lo = 0, hi = s.length;
    while (lo < hi) { const m = (lo + hi) >> 1; if (s[m] <= t) lo = m + 1; else hi = m; }
    return lo < s.length ? s[lo] : Infinity;
  }

  /** The latest end among those that start before t (-Infinity: none). */
  endBefore(t: number): number {
    const s = this.s;
    let lo = 0, hi = s.length;
    while (lo < hi) { const m = (lo + hi) >> 1; if (s[m] < t) lo = m + 1; else hi = m; }
    return lo ? this.reach[lo - 1] : -Infinity;
  }
}

/**
 * Points on the timeline sorted once (a drag's snap targets, gathered when it
 * starts): the nearest within reach of a tick by binary search.
 */
export class Points {
  private t: Float64Array;
  private ids: Int32Array;
  constructor(ticks: number[]) {
    const by = Array.from({ length: ticks.length }, (_, i) => i).sort((a, b) => ticks[a] - ticks[b] || a - b);
    this.ids = Int32Array.from(by);
    this.t = Float64Array.from(by, (i) => ticks[i]);
  }
  /** Indexes (as given) of the points within [a, b], earliest first. */
  between(a: number, b: number): number[] {
    const t = this.t;
    let lo = 0, hi = t.length;
    while (lo < hi) { const m = (lo + hi) >> 1; if (t[m] < a) lo = m + 1; else hi = m; }
    const out: number[] = [];
    for (let k = lo; k < t.length && t[k] <= b; k++) out.push(this.ids[k]);
    return out;
  }
}

export class Model {
  readonly tree: LoroTree;
  readonly clipMap: LoroMap;
  readonly markerMap: LoroMap;
  readonly meta: LoroMap;
  readonly fileMap: LoroMap;
  readonly folderMap: LoroMap;

  constructor(readonly doc: LoroDoc, readonly user: string) {
    this.tree = doc.getTree("structure");
    this.clipMap = doc.getMap("clips");
    this.markerMap = doc.getMap("markers");
    this.meta = doc.getMap("meta");
    this.fileMap = doc.getMap("files");
    this.folderMap = doc.getMap("folders");
    doc.subscribe((b) => this.heard(b));
  }

  // ---------- Reading ----------

  /** The tempo at the start of the song (the tempo map's first; bpmAt for anywhere else). */
  bpm(): number { return this.held("bpm", () => peer.or(peer.bpm, this.meta.get("bpm"), 120)); }
  rate(): number { return this.held("rate", () => peer.or(peer.rate, this.meta.get("rate"), 48000)); }
  /** The signature of the first bar (sigAt for anywhere else). */
  /** Grooves heard in references (pick 55, `togeda music --groove-to`): Quantize can follow one. */
  grooves(): { name: string; offsets: number[]; accents: number[] }[] {
    const v = this.meta.get("grooves");
    return Array.isArray(v) ? (v as { name?: unknown; offsets?: unknown; accents?: unknown }[]).filter((g) => typeof g?.name === "string" && Array.isArray(g.offsets) && Array.isArray(g.accents)) as never : [];
  }
  /** Keeps a groove under its name (a new one with the same name replaces it). */
  saveGroove(g: { name: string; offsets: number[]; accents: number[] }) {
    this.meta.set("grooves", [...this.grooves().filter((x) => x.name !== g.name), { name: g.name, offsets: g.offsets, accents: g.accents }].slice(-32));
    this.doc.commit();
  }
  /** The project's key and scale (pick 26; null: none): the piano roll's rows, transposing in key, and what agents are told. */
  scale(): { root: number; mode: string } | null {
    const v = this.meta.get("scale") as { root?: unknown; mode?: unknown } | undefined;
    return v && typeof v.root === "number" && v.root >= 0 && v.root < 12 && typeof v.mode === "string" ? { root: v.root, mode: v.mode } : null;
  }
  setScale(s: { root: number; mode: string } | null) {
    if (s) this.meta.set("scale", { root: s.root, mode: s.mode }); else if (this.meta.get("scale") !== undefined) this.meta.delete("scale");
    this.doc.commit();
  }
  sig(): [number, number] { return this.held("sig", () => peer.or(peer.sig, this.meta.get("sig"), [4, 4])); }
  /** Ticks in the first bar (ticksPerBarAt for anywhere else). */
  ticksPerBar(): number { const [n, d] = this.sig(); return (PPQ * 4 * n) / d; }
  /** The tick heard on frame n of the song. */
  framesToTicks(n: number): number { return this.tempoMap().tickAt(n); }
  /** The frame of the song tick t is heard on. */
  ticksToFrames(t: number): number { return Math.round(this.tempoMap().frameAt(t)); }
  /** Frames that `ticks` last from tick s. */
  framesFor(s: number, ticks: number): number { const m = this.tempoMap(); return Math.round(m.frameAt(s + ticks) - m.frameAt(s)); }
  /** Ticks that `frames` last from tick s. */
  ticksFor(s: number, frames: number): number { const m = this.tempoMap(); return m.tickAt(m.frameAt(s) + frames) - s; }
  bpmAt(t: number): number { return this.tempoMap().bpmAt(t); }
  /** A song position as bars.beats.sixteenths (1.1.1 is the start), through the signature changes. */
  barsText(t: number): string {
    const p = this.tempoMap().pos(t), bt = (PPQ * 4) / p.d;
    return `${p.bar + 1}.${p.beat + 1}.${Math.floor(p.ticks / (bt / 4)) + 1}`;
  }
  /** Reads barsText ("9" is bar 9, "9.2" its second beat); null when it isn't a position. */
  parseBarsText(s: string): number | null {
    const parts = s.trim().split(/[.:\s]+/).map(Number);
    if (!parts.length || parts.length > 3 || parts.some((n) => !Number.isFinite(n) || n < 1)) return null;
    const [bar, b = 1, six = 1] = parts, map = this.tempoMap(), at = map.tickOfBar(bar - 1), bt = map.beatTicksAt(at);
    return at + (b - 1) * bt + (six - 1) * (bt / 4);
  }
  sigAt(t: number): [number, number] { return this.tempoMap().sigAt(t); }
  ticksPerBarAt(t: number): number { return this.tempoMap().ticksPerBarAt(t); }
  beatTicksAt(t: number): number { return this.tempoMap().beatTicksAt(t); }

  /** The tempo map: the project's tempo and signature, then the `tempo` and `sigs` points (./tempomap.ts). */
  tempoMap(): TempoMap {
    return this.cached("tempoMap", () => {
      const pts: TempoPoint[] = [], tm = this.doc.getMap("tempo");
      for (const id of tm.keys()) {
        const p = peer.valid(peer.tempoPt, tm.get(id), `tempo point ${id}`);
        if (p) pts.push({ id, tick: p[0], bpm: p[1], ramp: p[2] === 1 });
      }
      const sigs: SigChange[] = [], sm = this.doc.getMap("sigs");
      for (const id of sm.keys()) {
        const v = peer.valid(peer.sigChange, sm.get(id), `signature change ${id}`);
        if (v) sigs.push({ id, bar: v[0], n: v[1], d: v[2] });
      }
      return [new TempoMap(this.bpm(), pts, this.rate(), this.sig(), sigs)];
    })[0];
  }
  /** A short hash of the tempo map, for a Time clip's anchor (Clip.tf) and render keys. */
  mapHash(map = this.tempoMap()): string {
    const s = map.sig();
    let h = 0x811c9dc5;
    for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193);
    return (h >>> 0).toString(36);
  }
  /** The frame a clip starts on: its anchor when it still holds (Clip.tf), else its tick's frame. */
  clipFrame(c: Pick<Clip, "span" | "tf">): number {
    const a = c.tf;
    return a && a[0] === c.span.s && a[2] === this.mapHash() ? a[1] : this.ticksToFrames(c.span.s);
  }

  // Reads are kept until what they read changes: a frame asks for clips()
  // several times (scene, media, engine, bridge), and each read checks every
  // value. A commit's events (local, a collaborator's or a version preview)
  // name the roots, clips and track nodes it changed, so a fader move or a
  // rename re-reads one track, and a clip edit re-reads that clip; every
  // other clip and track keeps its object. Uncommitted writes (a drag writes
  // as it goes, commits on release) have no events yet: a change in their
  // count clears every read, as a change the events don't explain does.
  /** The roots each read reads ("dt" is every Delete Time counter); a read not listed is cleared by any change. */
  private static readonly DEPS: Record<string, readonly string[]> = {
    tempoMap: ["tempo", "sigs", "meta"],
    // "knobs": plug-in parameter values only (Model.knob), which only the tracks' slots read
    tracks: ["structure", "meta", "knobs"], returns: ["structure", "meta", "knobs"], masterTrack: ["structure", "meta", "knobs"],
    routes: ["structure", "meta"],
    clips: ["clips", "dt"], clipIndex: ["clips", "dt"], files: ["files"], folders: ["folders"],
    lanes: ["clips", "dt", "tempo", "sigs", "meta"],
    markers: ["markers", "dt", "meta"],
    autoLanes: ["autoPts", "autoWr", "structure", "meta", "dt"],
  };
  private memo = new Map<string, unknown[]>();
  private memoAt = "";
  /** What changed since the reads were last checked (heard). */
  private news = { all: false, roots: new Set<string>(), clips: new Set<string>(), nodes: new Set<string>() };
  /** opCount when the last events came, and how many batches have come. */
  private heardOps = -1;
  private batches = 0;
  /** Clips and track nodes as last read, by clip id and tree id (null: not an audio clip). */
  private clipObjs = new Map<string, Clip | null>();
  private nodeObjs = new Map<string, Track>();
  private heard(b: LoroEventBatch) {
    const n = this.news;
    let sound = false, tracks = false, session = false, audio = false, shape = false;
    for (const e of b.events) {
      const [root, child] = e.path;
      const knob = Model.knob(e);
      if (!knob) shape = true;
      if (!session && !(typeof root === "string" && Model.NOT_SESSION.has(root))) session = true;
      if (!audio && !(typeof root === "string" && !Model.AUDIO_ROOTS.has(root) && !root.startsWith("dt:"))) audio = true;
      if (!sound && !knob && !Model.quiet(e)) sound = true;
      if (!tracks && !(typeof root === "string" && (Model.CLIP_ROOTS.has(root) || root.startsWith("dt:")))) tracks = true;
      if (typeof root !== "string") { n.all = true; continue; }
      if (root.startsWith("dt:")) {
        n.roots.add("dt");
        n.clips.add(root.slice(3));
        this.shiftMemo?.set(root.slice(3), this.doc.getCounter(root).value);
        continue;
      }
      n.roots.add(knob ? "knobs" : root);
      if (root === "clips") {
        if (child !== undefined) n.clips.add(String(child));
        else if (e.diff.type === "map") for (const k of Object.keys(e.diff.updated)) n.clips.add(k);
        else n.all = true;
      } else if (root === "structure" && child !== undefined) n.nodes.add(String(child));
    }
    this.heardOps = this.doc.opCount();
    this.batches++;
    if (sound) this.sounds++;
    if (shape) this.shapes++;
    if (tracks) this.trackEdits++;
    if (session) this.sessionEdits++;
    if (audio) this.audioEdits++;
  }
  /** Roots the Browser's Project Audio reads (browser.ts projectFiles), with Delete Time's counters. */
  private static readonly AUDIO_ROOTS = new Set(["clips", "files", "folders"]);
  private audioEdits = 0;
  /** Changes whenever clips or Project Audio's list may have, or there are uncommitted writes. */
  audioStamp(): string {
    if (this.doc.opCount() !== this.heardOps) return `?${this.stamp()}`;
    return `${this.audioEdits}+${this.doc.getPendingTxnLength()}`;
  }
  /** Roots Session View's reads (session.ts) don't look at: a track's mute or name keeps its clips as read (panels-bench). */
  private static readonly NOT_SESSION = new Set(["structure", "comments", "notes", "files", "folders", "markers"]);
  private sessionEdits = 0;
  /** Changes whenever something but the track tree, comments, notes, Project Audio or markers changed, or there are uncommitted writes. */
  sessionStamp(): string {
    // Ops not heard yet (a commit's event comes after it): anything may have changed.
    if (this.doc.opCount() !== this.heardOps) return `?${this.stamp()}`;
    return `${this.sessionEdits}+${this.doc.getPendingTxnLength()}`;
  }
  /** Roots the track headers don't read (with Delete Time's counters). */
  private static readonly CLIP_ROOTS = new Set(["clips", "markers", "files", "folders", "comments", "notes"]);
  private trackEdits = 0;
  /** Changes whenever something other than clips, markers or Project Audio changed, or there are uncommitted writes. */
  trackStamp(): string { return `${this.trackEdits}+${this.doc.getPendingTxnLength()}`; }
  // What can't change what the engine plays: comments, Project Audio's list
  // and folders, and names, colors and locks of clips and tracks. Everything
  // else counts, so an unknown change still reaches the engine.
  private static readonly QUIET_ROOTS = new Set(["comments", "files", "folders", "notes"]);
  private static readonly QUIET_KEYS = new Set(["name", "color", "lock"]);
  private static quiet(e: LoroEvent): boolean {
    const [root, child] = e.path;
    if (typeof root === "string" && Model.QUIET_ROOTS.has(root)) return true;
    if ((root !== "clips" && root !== "structure") || child === undefined || e.path.length !== 2 || e.diff.type !== "map") return false;
    return Object.keys(e.diff.updated).every((k) => Model.QUIET_KEYS.has(k));
  }
  /**
   * A plug-in parameter's value and nothing else (a knob in its card or its own window, a collaborator's, their
   * Undo): p:<id> keys of a slot map, with its "by". The plug-ins get them from the bridge's sync; the engine's
   * snapshot, media and the timeline read none of them (a kit's padMute and padSolo are other keys: they count).
   */
  private static knob(e: LoroEvent): boolean {
    const [root, , slot] = e.path;
    if (root !== "structure" || e.path.length !== 3 || typeof slot !== "string" || !slot.startsWith("fx:") || e.diff.type !== "map") return false;
    const keys = Object.keys(e.diff.updated);
    return keys.length > 0 && keys.every((k) => k.startsWith("p:") || k === "by");
  }
  private sounds = 0;
  /**
   * Changes whenever an edit may change what plays (heard: not a rename, a
   * recolor or a plug-in parameter), or there are uncommitted writes: the
   * engine skips the others.
   */
  soundStamp(): string { return `${this.sounds}+${this.doc.getPendingTxnLength()}`; }
  private shapes = 0;
  /** Changes whenever an edit changed more than plug-in parameter values (Model.knob), or there are uncommitted writes. */
  shapeStamp(): string {
    if (this.doc.opCount() !== this.heardOps) return `?${this.stamp()}`;
    return `${this.shapes}+${this.doc.getPendingTxnLength()}`;
  }
  /** Changes whenever what the doc reads as may have: for other readers' caches (session.ts). */
  stamp(): string { return `${this.doc.opCount()}+${this.doc.getPendingTxnLength()}+${this.batches}`; }
  /**
   * Runs fn (which only reads) with the doc as it is now: the reads' cache is
   * checked once instead of on every read. A sync to the engine reads the
   * tempo map for every clip, and each check asks the doc for its op count.
   */
  reading<T>(fn: () => T): T {
    this.settle();
    if (!this.still) this.heldValues.clear();
    this.still++;
    try { return fn(); } finally { this.still--; }
  }
  private still = 0;
  private heldValues = new Map<string, unknown>();
  /** A song setting read once while reading (it is read for every clip). */
  private held<T>(key: string, read: () => T): T {
    if (!this.still) return read();
    if (!this.heldValues.has(key)) this.heldValues.set(key, read());
    return this.heldValues.get(key) as T;
  }
  /** Drops the reads, clips and tracks that changed since they were last checked. */
  private settle() {
    if (this.still) return;
    const at = this.stamp(), n = this.news;
    if (at === this.memoAt) return;
    this.memoAt = at;
    this.news = { all: false, roots: new Set(), clips: new Set(), nodes: new Set() };
    if (n.all || this.doc.getPendingTxnLength() > 0 || this.doc.opCount() !== this.heardOps) {
      this.memo.clear(); this.clipObjs.clear(); this.nodeObjs.clear();
      return;
    }
    for (const name of [...this.memo.keys()]) {
      const deps = Model.DEPS[name];
      if (!deps || deps.some((r) => n.roots.has(r))) this.memo.delete(name);
    }
    for (const id of n.clips) this.clipObjs.delete(id);
    if (n.roots.has("meta")) this.nodeObjs.clear(); // a picture's guide track sets the timebase
    else for (const id of n.nodes) this.nodeObjs.delete(id);
  }
  private cached<T>(name: string, make: () => T[]): T[] {
    this.settle();
    let v = this.memo.get(name) as T[] | undefined;
    if (!v) { v = make(); this.memo.set(name, v); }
    return v.slice();
  }

  tracks(): Track[] { return this.cached("tracks", () => this.nodes("audio")); }
  /** Return tracks in order, at most MAX_RETURNS (the engine's A to D). */
  returns(): Track[] { return this.cached("returns", () => this.nodes("return").slice(0, MAX_RETURNS)); }
  /** Audio tracks, then returns named with their letter ("A Reverb"): for lists such as export. */
  allTracks(): Track[] {
    return [...this.tracks(), ...this.returns().map((r, i) => ({ ...r, name: `${returnLetter(i)} ${r.name}` }))];
  }
  /** An audio or return track by id. */
  track(id: string | null): Track | undefined {
    return id ? this.tracks().find((t) => t.id === id) ?? this.returns().find((t) => t.id === id) : undefined;
  }
  /** The Master as a track for its plug-in chain (only id, name and fx mean anything). */
  masterTrack(): Track | null {
    return this.cached("masterTrack", () => {
      const id = this.masterId();
      const n = id ? this.node(id) : undefined;
      if (!id || !n) return [];
      return [{ id, kind: "return" as const, name: "Main", color: 0, volumeDb: this.master().volumeDb, pan: 0, mute: false,
        lanes: [], comp: {}, comps: [], fx: readFx(n.data), racks: readRacks(n.data), sends: {}, out: null, input: null, timebase: "bars" as const }];
    })[0] ?? null;
  }
  /** Every chain the bridge runs: tracks, returns and the Master. */
  fxTracks(): Track[] {
    const m = this.masterTrack();
    return m ? [...this.allTracks(), m] : this.allTracks();
  }
  private timebaseOf(id: string, tb: unknown): Timebase {
    const v = this.video(), g = peer.or(peer.videoGuide, this.meta.get("videoGuide"), null);
    if (v && g?.id === v.id && g.track === id) return "time";
    return tb === "bars" || tb === "time" ? tb : v ? "time" : "bars";
  }
  /** The deepest level a track can sit at: walk() reads no further, so a deeper one would vanish from track lists and routing. */
  private static readonly MAX_DEPTH = 8;
  /** How many levels a node's own members reach below it (0 for a track with none). */
  private heightBelow(n: LoroTreeNode): number {
    let h = 0;
    for (const c of n.children() ?? []) if (!c.data.get("deleted")) h = Math.max(h, 1 + this.heightBelow(c));
    return h;
  }
  /** The level a node is at: 0 at the top. */
  private levelOf(n: LoroTreeNode): number {
    let d = 0;
    for (let p = n.parent(); p && d < 64; p = p.parent()) d++;
    return d;
  }
  /** Live track nodes in track order: each group, then its members (a deleted group hides its members). */
  private walk(): { n: LoroTreeNode; parent: string | null; depth: number }[] {
    const out: { n: LoroTreeNode; parent: string | null; depth: number }[] = [];
    const visit = (ns: LoroTreeNode[], parent: string | null, depth: number) => {
      for (const n of ns) {
        if (n.data.get("deleted")) continue;
        out.push({ n, parent, depth });
        if (n.data.get("group") === true && depth < Model.MAX_DEPTH) visit(n.children() ?? [], nodeKey(n), depth + 1);
      }
    };
    visit(this.tree.roots(), null, 0);
    return out;
  }
  private nodes(kind: Track["kind"]): Track[] {
    return this.walk()
      .filter(({ n }) => n.data.get("kind") === kind)
      .map(({ n, parent, depth }) => {
        const was = this.nodeObjs.get(n.id);
        if (was && was.parent === parent && was.depth === depth) return was;
        const t = this.readNode(n, kind, parent, depth);
        this.nodeObjs.set(n.id, t);
        return t;
      });
  }
  private readNode(n: LoroTreeNode, kind: Track["kind"], parent: string | null, depth: number): Track {
    const d = n.data;
    const lanes: Lane[] = [];
    const comp: Record<string, string> = {};
    const comps: Comp[] = [];
    const sends: Record<string, Send> = {};
    for (const k of d.keys()) {
      if (k.startsWith("lane:")) {
        const v = d.get(k);
        const l = v === null ? undefined : peer.valid(peer.lane, v, `take lane ${k}`);
        if (l) lanes.push({ id: k.slice(5), ...l });
      } else if (k.startsWith("comp:")) {
        const v = peer.or(peer.str, d.get(k), null);
        if (v !== null) comp[k.slice(5)] = v;
      } else if (k.startsWith("cmp:")) {
        const v = d.get(k);
        const c = v === null ? undefined : peer.valid(peer.comp, v, `take copy ${k}`);
        if (c && c.e > c.s) comps.push({ id: k.slice(4), ...c });
      } else if (k.startsWith("send:") && kind === "audio") {
        const v = peer.or(peer.send, d.get(k), null);
        if (v) sends[k.slice(5)] = [v[0], !!v[1]];
      }
    }
    lanes.sort((a, b) => a.n - b.n || (a.id < b.id ? -1 : 1));
    comps.sort((a, b) => a.at - b.at || (a.id < b.id ? -1 : 1));
    return {
      id: nodeKey(n), kind, name: peer.or(peer.str, d.get("name"), kind === "return" ? "Return" : "Track"),
      color: peer.or(peer.int, d.get("color"), 0),
      volumeDb: peer.or(peer.num, d.get("volumeDb"), 0), pan: peer.or(peer.pan, d.get("pan"), 0),
      mute: !!d.get("mute"), lanes, comp, comps,
      fx: readFx(d),
      racks: readRacks(d),
      sends,
      out: kind === "audio" ? peer.or(peer.str, d.get("out"), null) : null,
      input: kind === "audio" ? peer.or(peer.str, d.get("in"), null) : null,
      timebase: kind === "audio" ? this.timebaseOf(nodeKey(n), d.get("tb")) : "bars",
      group: kind === "audio" && d.get("group") === true, parent, depth,
      ...(kind === "audio" && d.get("group") === true && d.get("closed") === true ? { closed: true } : {}),
      vca: kind === "audio" && d.get("vca") === true,
      vcaOf: kind === "audio" ? peer.or(peer.str, d.get("vcaOf"), null) : null,
      mix: kind === "audio" ? peer.or(peer.str, d.get("mix"), null) : null,
      ...(d.get("safe") === true ? { safe: true } : {}),
      ...(d.get("off") === true ? { off: true } : {}),
      ...(kind === "audio" && d.get("midi") === true ? { midi: true } : {}),
      ...(kind === "audio" && TRACK_ROLES.includes(d.get("role") as TrackRole) ? { role: d.get("role") as TrackRole } : {}),
      ...(peer.protection.safeParse(d.get("protect")).success ? { protect: d.get("protect") as Protection } : {}),
    };
  }
  /**
   * Audio To for every audio track, in track order (the engine's order):
   * a route to a missing track, or one that would close a loop with the
   * routes before it, plays to the master instead.
   */
  routes(tracks?: Track[], returns?: Track[]): Map<string, Route> {
    // Read once per doc version: every strip and header asks.
    if (tracks || returns) return this.resolveRoutes(tracks ?? this.tracks(), returns ?? this.returns());
    return this.cached("routes", () => [this.resolveRoutes(this.tracks(), this.returns())])[0];
  }
  private resolveRoutes(tracks: Track[], returns: Track[]): Map<string, Route> {
    const ids = new Set([...tracks, ...returns].map((t) => t.id));
    const out = new Map<string, Route>();
    const vcas = new Set(tracks.filter((t) => t.vca).map((t) => t.id)); // a VCA carries no audio
    for (const t of tracks) {
      const main = t.out === MAIN_OUT && !t.vca; // Main picked on purpose: not into its group
      const wanted = t.out && t.out !== MAIN_OUT && t.out !== t.id && !t.vca ? t.out : null;
      let problem: Route["problem"] = null;
      let to = main ? null : wanted ?? (t.parent && ids.has(t.parent) ? t.parent : null); // no Audio To: into its group
      if (to && (!ids.has(to) || vcas.has(to))) { problem = "missing"; to = null; }
      for (let x = to, k = 0; x && k <= tracks.length; x = out.get(x)?.to ?? null, k++)
        if (x === t.id) { problem = "loop"; to = null; break; }
      out.set(t.id, { to, wanted, problem });
    }
    return out;
  }
  /** Whether `from` can play into `to` without a loop. */
  canRoute(from: string, to: string, routes = this.routes()): boolean {
    if (from === to || this.track(to)?.vca || this.track(from)?.vca) return false;
    for (let x: string | null = to, k = 0; x && k <= routes.size; x = routes.get(x)?.to ?? null, k++)
      if (x === from) return false;
    return true;
  }
  /** Tracks that play into `id`, directly. */
  sourcesOf(id: string, routes = this.routes()): string[] {
    return [...routes].filter(([, r]) => r.to === id).map(([t]) => t);
  }
  masterId(): string | null { return peer.or(peer.str, this.meta.get("masterId"), null); }
  master(): { volumeDb: number } {
    const id = this.masterId();
    const node = id ? this.node(id) : undefined;
    return { volumeDb: peer.or(peer.num, node?.data.get("volumeDb"), 0) };
  }

  clip(id: string): LoroMap | undefined { const c = this.clipMap.get(id); return c instanceof LoroMap ? c : undefined; }
  clips(): Clip[] { return this.cached("clips", () => this.readClips()); }
  /** A clip as clips() has it, by id: drags ask on every pointer move. */
  clipById(id: string): Clip | undefined {
    return this.cached("clipIndex", () => [new Map(this.clips().map((c) => [c.id, c]))])[0].get(id);
  }
  /** A lane's key in lanes(): the track's id, or track/lane for a take lane. */
  static laneKey(track: string, lane: string | null | undefined): string { return lane ? `${track}/${lane}` : track; }
  /**
   * Each lane's clips (Model.laneKey), sorted by start with the latest end so
   * far (Sorted, Ardour's sorted playlists): which clips are near a time
   * on one lane is a binary search, not a walk over the song. Results keep
   * creation order (the later clip plays on top). After an edit only the
   * lanes whose clips changed are sorted again.
   */
  lanes(): Map<string, Sorted<Clip>> { return this.cached("lanes", () => [this.readLanes()])[0]; }
  /** One lane's clips (empty when it has none). */
  lane(track: string, lane: string | null | undefined): Sorted<Clip> { return this.lanes().get(Model.laneKey(track, lane)) ?? Model.NO_LANE; }
  private static readonly NO_LANE = new Sorted<Clip>([], () => 0, () => 0);
  private laneObjs = new Map<string, Sorted<Clip>>();
  private laneMap: unknown = null;
  private readLanes(): Map<string, Sorted<Clip>> {
    const map = this.tempoMap(), by = new Map<string, Clip[]>();
    for (const c of this.clips()) {
      const k = Model.laneKey(c.span.t, c.lane);
      const l = by.get(k);
      if (l) l.push(c); else by.set(k, [c]);
    }
    const same = this.mapKey(map) === this.laneMap, out = new Map<string, Sorted<Clip>>();
    for (const [k, list] of by) {
      const old = same ? this.laneObjs.get(k) : undefined;
      out.set(k, old && old.items.length === list.length && old.items.every((c, i) => c === list[i]) ? old : new Sorted(list, (c) => c.span.s, (c) => this.clipEnd(c, map)));
    }
    this.laneObjs = out;
    this.laneMap = this.mapKey(map);
    return out;
  }
  /** A text per tempo map that changes when clip lengths in ticks may (tempo, signatures, rate). */
  private mapKeys = new WeakMap<TempoMap, string>();
  private mapKey(map: TempoMap): string {
    let k = this.mapKeys.get(map);
    if (k === undefined) this.mapKeys.set(map, (k = `${map.rate}|${map.sig()}`));
    return k;
  }
  private ends = new WeakMap<Clip, { k: string; end: number }>();
  /** Where a clip ends, in ticks: worked out once per clip object and tempo map. */
  clipEnd(c: Clip, map = this.tempoMap()): number {
    const k = this.mapKey(map), e = this.ends.get(c);
    if (e && e.k === k) return e.end;
    const end = c.span.s + this.lengthTicks(c);
    this.ends.set(c, { k, end });
    return end;
  }
  private readClips(): Clip[] {
    const out: Clip[] = [];
    for (const id of this.clipMap.keys()) {
      let c = this.clipObjs.get(id);
      if (c === undefined) this.clipObjs.set(id, (c = this.readClip(id)));
      if (c) out.push(c);
    }
    // CD-28: creation order, then id.
    out.sort((a, b) => a.ct - b.ct || (a.id < b.id ? -1 : 1));
    // Clip Aliases (pick 69): every clip of a group plays the notes and loop of its first by id, so two people's edits
    // to two aliases at once (each written to every copy, which Loro may settle copy by copy) can never leave them apart.
    let lead: Map<string, Clip> | null = null;
    for (const c of out) if (c.alias && c.notes) { lead ??= new Map(); const l = lead.get(c.alias); if (!l || c.id < l.id) lead.set(c.alias, c); }
    if (lead) for (let i = 0; i < out.length; i++) {
      const c = out[i], l = c.alias && c.notes ? lead.get(c.alias) : undefined;
      if (!l || l === c || (c.notes === l.notes && c.ml === l.ml && c.cc === l.cc)) continue;
      const kept = this.aliasView.get(c);
      out[i] = kept && kept.of === l ? kept.view : (() => { const view = { ...c, notes: l.notes, ml: l.ml, cc: l.cc }; if (!l.ml) delete view.ml; if (!l.cc) delete view.cc; this.aliasView.set(c, { of: l, view }); return view; })();
    }
    return out;
  }
  private aliasView = new WeakMap<Clip, { of: Clip; view: Clip }>();
  /** The clip whose notes an alias group plays (its first by id). */
  aliasLead(clipId: string): string {
    const c = this.clipById(clipId);
    if (!c?.alias) return clipId;
    let id = clipId;
    for (const x of this.clips()) if (x.alias === c.alias && x.id < id) id = x.id;
    return id;
  }
  private readClip(id: string): Clip | null {
    const c = this.clip(id);
    if (!c || c.get("deleted") || c.get("kind") !== "audio") return null;
    let span = peer.valid(peer.span, c.get("span"), `clip ${id}`);
    if (!span) return null;
    const shift = this.shiftOf(id);
    if (shift) span = { ...span, s: span.s + shift };
    return {
      id, span, name: peer.or(peer.str, c.get("name"), ""),
      blob: peer.or(peer.str, c.get("blob"), null), ch: peer.or(peer.int, c.get("ch"), null),
      gainDb: peer.or(peer.num, c.get("gainDb"), 0), fades: peer.or(peer.fades, c.get("fades"), null),
      ct: peer.or(peer.num, c.get("ct"), 0), lane: peer.or(peer.str, c.get("lane"), null),
      warp: readWarp(c.get("warp")), wb: peer.or(peer.bpm, c.get("wb"), null), wm: markersOf(c),
      gp: [...peer.or(peer.gainPts, c.get("gp"), [])].sort((a, b) => a[0] - b[0]),
      xf: peer.or(peer.frames, c.get("xf"), null),
      pv: readProc(c.get("pv")),
      ...(c.get("spot") === true ? { spot: true } : {}),
      ...(peer.or(peer.timeAnchor, c.get("tf"), null) ? { tf: peer.or(peer.timeAnchor, c.get("tf"), null)! } : {}),
      ...(c.get("mute") === true ? { mute: true } : {}),
      ...(c.get("lock") === true ? { lock: true } : {}),
      ...(clipColor(c.get("color")) !== null ? { color: clipColor(c.get("color"))! } : {}),
      ...(typeof c.get("lg") === "string" ? { lg: c.get("lg") as string } : {}),
      ...(c.get("xs") === "eqp" || c.get("xs") === "lin" ? { xs: c.get("xs") as "eqp" | "lin" } : {}),
      ...(c.get("midi") === true ? this.readNotes(c) : {}),
      ...(c.get("offers") !== undefined ? readOffers(c) : {}),
    };
  }
  private readNotes(c: LoroMap): Pick<Clip, "notes" | "ml" | "nl" | "alias" | "cc"> {
    const notes: Note[] = [];
    let cc: CcLanes | null = null;
    for (const k of c.keys()) {
      if (k.startsWith("cc:")) {
        const pts = isCcLane(k.slice(3)) ? readCcPts(c.get(k)) : null;
        if (pts) (cc ??= {})[k.slice(3)] = pts;
        continue;
      }
      if (!k.startsWith("n:")) continue;
      const n = readNote(k.slice(2), c.get(k));
      if (n) notes.push(n);
    }
    notes.sort((a, b) => a.t - b.t || a.p - b.p || (a.id < b.id ? -1 : 1));
    const ml = c.get("ml");
    const loop = Array.isArray(ml) && ml.length === 2 && ml.every(Number.isFinite) && ml[0] >= 0 && ml[1] > 0 ? { ml: [ml[0], ml[1]] as [number, number] } : {};
    return { notes, ...loop, ...(c.get("nl") === true ? { nl: true } : {}), ...(typeof c.get("alias") === "string" ? { alias: c.get("alias") as string } : {}), ...(cc ? { cc } : {}) };
  }

  // ---------- Time shifts (Delete Time, Insert Silence) ----------
  // Delete Time and Insert Silence move what comes after by adding to a
  // counter per clip, marker and automation point (root `dt:<id>`), so two
  // made at once both apply, and a move made at the same time keeps both
  // (stress test A1). Where a thing is: what's stored plus its counter; a
  // write stores the place less the counter.
  // Delete Time counters, read once, then kept by the events of each
  // commit (heard) and by this model's own writes as they're made, so a
  // mass edit doesn't scan every root for each clip it writes (as maxCt
  // does), and a song with thousands of counters doesn't scan them all on
  // every later edit.
  private shiftMemo: Map<string, number> | null = null;
  private shiftMap(): Map<string, number> {
    return this.shiftMemo ??= new Map(Object.keys(this.doc.getShallowValue())
      .filter((k) => k.startsWith("dt:")).map((k) => [k.slice(3), this.doc.getCounter(k).value] as [string, number]));
  }
  private shifts(): Map<string, number> { return new Map(this.shiftMap()); }
  private shiftOf(id: string): number { return this.shiftMap().get(id) ?? 0; }
  private shiftBy(id: string, ticks: number) {
    if (!ticks) return;
    const map = this.shiftMap();
    this.doc.getCounter(`dt:${id}`).increment(ticks);
    map.set(id, (map.get(id) ?? 0) + ticks);
  }
  /**
   * Comments on a time (they live in the comments doc, collab.ts): their ids,
   * stored start and track. Delete Time, Insert Silence and tempo changes move
   * them with the same `dt:<id>` counters, kept in the song so Undo puts them back.
   */
  timeComments: () => { id: string; s: number; track: string | null }[] = () => [];
  /** How far Delete Time, Insert Silence and tempo changes moved a time comment. */
  commentShift(id: string): number { return this.shiftOf(id); }
  /** Puts time comments at these ticks (Conform: the comments on a shot that moved go with it). Doesn't commit. */
  placeComments(moves: { id: string; tick: number }[]) {
    const all = new Map(this.timeComments().map((c) => [c.id, c]));
    for (const m of moves) { const c = all.get(m.id); if (c) this.shiftBy(c.id, Math.max(0, Math.round(m.tick)) - (c.s + this.shiftOf(c.id))); }
  }
  /** Moves time comments on `tracks` (null: every one) the way `at` says, from where each is now. */
  private shiftComments(at: (tick: number) => number, tracks: string[] | null = null) {
    for (const c of this.timeComments()) {
      if (tracks && !(c.track && tracks.includes(c.track))) continue;
      const now = c.s + this.shiftOf(c.id);
      this.shiftBy(c.id, Math.max(0, Math.round(at(now))) - now);
    }
  }
  /** Moves the take-copy ranges (`cmp:`) on `tracks` (null: every track) the way `at` says, so a comp stays over the audio it was made of. Doesn't commit. */
  private shiftComps(at: (tick: number) => number, tracks: string[] | null = null) {
    for (const t of this.tracks()) {
      if (!t.comps.length || (tracks && !tracks.includes(t.id))) continue;
      const d = this.trackNode(t.id)?.data;
      if (!d) continue;
      for (const c of t.comps) {
        const s = Math.max(0, Math.round(at(c.s))), e = Math.max(0, Math.round(at(c.e)));
        if (s === c.s && e === c.e) continue;
        if (e <= s) d.delete(`cmp:${c.id}`); // the time it covered was deleted
        else d.set(`cmp:${c.id}`, { s, e, lane: c.lane, at: c.at });
      }
    }
  }
  /** A clip's span as stored. */
  private stored(id: string, span: Span): Span {
    const d = this.shiftOf(id);
    return d ? { ...span, s: span.s - d } : span;
  }
  /** A clip's span, deleted or not (comments keep a deleted clip's place). */
  spanOf(id: string): Span | undefined {
    const span = peer.or(peer.span, this.clip(id)?.get("span"), undefined);
    return span && { ...span, s: span.s + this.shiftOf(id) };
  }

  /** The Notes tab (Logic's Project Notes, Leo 2026-10-29): one text for the whole project that everyone edits live. */
  notes(): string { return this.doc.getText("notes").toString(); }
  /** Writes `next` as the smallest edit from what's there (tests and scripts set the whole text). */
  setNotes(next: string) {
    const t = this.doc.getText("notes");
    if (t.toString() !== next) t.update(next.slice(0, NOTES_MAX));
  }
  /**
   * One person's typing: `del` characters at `at` become `ins` (JS string positions). Only that part changes,
   * so a collaborator's text that arrived since the field last drew stays (a whole-text write would drop it).
   */
  spliceNotes(at: number, del: number, ins: string) {
    const t = this.doc.getText("notes"), len = t.toString().length;
    const a = Math.min(at, len), b = Math.min(at + del, len);
    const ua = t.convertPos(a, "utf16", "unicode") ?? a, ub = t.convertPos(b, "utf16", "unicode") ?? b;
    if (ub > ua) t.delete(ua, ub - ua);
    const room = NOTES_MAX - (len - (b - a));
    if (ins && room > 0) t.insert(ua, ins.slice(0, room));
  }

  /** Every file listed in Project Audio, deleted ones too (marked). */
  files(): ProjectFile[] {
    return this.cached("files", () => this.fileMap.keys().flatMap((hash) => {
      const f = peer.valid(peer.file, this.fileMap.get(hash), `file ${hash}`);
      return f ? [{ hash, ...f, deleted: !!f.deleted }] : [];
    }));
  }
  folders(): ProjectFolder[] {
    return this.cached("folders", () => this.folderMap.keys()
      .flatMap((id) => { const f = peer.valid(peer.folder, this.folderMap.get(id), `folder ${id}`); return f ? [{ id, ...f }] : []; })
      .sort((a, b) => a.pos - b.pos || a.name.localeCompare(b.name)));
  }
  markers(): Marker[] { return this.cached("markers", () => this.readMarkers()); }

  // ---------- Automation (automation.md AUT-10, AUT-11) ----------

  /** Every lane with a key or points, by laneRef ("<node>/<target>"). */
  autoLanes(): Map<string, AutoLane> { return new Map(this.cached("autoLanes", () => [...this.readAuto()])); }
  autoLane(node: string, target: string): AutoLane | undefined { return this.autoLanes().get(autoRef(node, target)); }
  /** The same object for as long as autoLanes() reads the same: a key for what's made from the lanes (automation.ts fxAutomation). */
  autoLanesKey(): object {
    this.cached("autoLanes", () => [...this.readAuto()]);
    return this.memo.get("autoLanes") as object;
  }
  /** The lane plays: Read, with points. */
  autoPlays(node: string, target: string): AutoLane | undefined {
    const l = this.autoLane(node, target);
    return l?.read && l.pts.length ? l : undefined;
  }
  private readAuto(): [string, AutoLane][] {
    const out = new Map<string, AutoLane>();
    const lane = (node: string, target: string) => {
      const ref = autoRef(node, target);
      let l = out.get(ref);
      if (!l) out.set(ref, (l = { node, target, read: true, pts: [] }));
      return l;
    };
    const nodes = [...this.tracks(), ...this.returns()].map((t) => t.id);
    const main = this.masterId();
    if (main) nodes.push(main);
    const live = new Set(nodes);
    for (const id of nodes) {
      const n = this.node(id);
      if (!n) continue;
      for (const k of n.data.keys()) {
        if (!k.startsWith("auto:")) continue;
        const m: { read?: boolean } = peer.or(peer.autoMeta, n.data.get(k), {});
        lane(id, k.slice(5)).read = m.read !== false;
      }
    }
    // Written ranges (peer.autoWr): of two made at once, the higher id wins where they overlap.
    const wr = this.doc.getMap("autoWr");
    const ranges = new Map<string, { id: string; s: number; e: number; keep: Set<string> }[]>();
    for (const id of wr.keys()) {
      const r = peer.valid(peer.autoWr, wr.get(id), `automation range ${id}`);
      if (r) ranges.set(r[0], [...ranges.get(r[0]) ?? [], { id, s: r[1], e: r[2], keep: new Set(r[3]) }]);
    }
    this.autoStale = new Map([...ranges].map(([ref, rs]) => [ref, { wr: rs.map((r) => r.id), pts: [] }]));
    const pts = this.doc.getMap("autoPts"), shifts = this.shifts();
    for (const id of pts.keys()) {
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      if (!p) continue;
      const cut = p[0].lastIndexOf("/");
      const node = p[0].slice(0, cut), target = p[0].slice(cut + 1);
      if (!live.has(node)) continue; // a deleted track's points stay hidden (AUT-17)
      const rs = ranges.get(p[0]);
      const at = p[1] + (shifts.get(id) ?? 0);
      if (rs?.some((r) => at >= r.s && at <= r.e && !r.keep.has(id) && !rs.some((o) => o.id > r.id && o.keep.has(id)))) {
        this.autoStale.get(p[0])!.pts.push(id);
        continue;
      }
      lane(node, target).pts.push({ id, tick: Math.max(0, p[1] + (shifts.get(id) ?? 0)), v: autoClamp(target, p[2]), sub: p[3] ?? 0 });
    }
    for (const l of out.values()) l.pts.sort((a, b) => a.tick - b.tick || a.sub - b.sub || (a.id < b.id ? -1 : 1));
    return [...out];
  }
  /**
   * One automation edit, one commit (AUT-20): removes points by id, then
   * writes points (an id to move one, or none for a new one). The lane gets
   * its key on the first point. False when it would pass AUTO_PTS_MAX.
   */
  editAuto(node: string, target: string, edit: { remove?: string[]; put?: { id?: string; tick: number; v: number; sub?: number }[]; range?: [number, number] }): boolean {
    if (this.shut(node)) return false;
    const n = this.node(node);
    if (!n) return false;
    const before = this.autoLane(node, target)?.pts.length ?? 0;
    if (before - (edit.remove?.length ?? 0) + (edit.put?.filter((p) => !p.id).length ?? 0) > AUTO_PTS_MAX) return false;
    const pts = this.doc.getMap("autoPts"), ref = autoRef(node, target);
    this.settleAuto(ref);
    for (const id of edit.remove ?? []) pts.delete(id);
    const ids: string[] = [];
    for (const p of edit.put ?? []) {
      const id = p.id ?? newId();
      ids.push(id);
      pts.set(id, [ref, Math.max(0, Math.round(p.tick)) - this.shiftOf(id), autoClamp(target, p.v), Math.max(0, Math.min(3, p.sub ?? 0))]);
    }
    // A range written whole: what someone else writes in it at the same time doesn't show through.
    if (edit.range) this.doc.getMap("autoWr").set(newId(), [ref, edit.range[0], edit.range[1], ids]);
    if (n.data.get(`auto:${target}`) === undefined) n.data.set(`auto:${target}`, { read: true });
    this.doc.commit();
    return true;
  }
  /** Per laneRef, written ranges and the points they hide (readAuto). */
  private autoStale = new Map<string, { wr: string[]; pts: string[] }>();
  /** Points hidden by a written range, by id: left out of exports too. */
  autoHidden(): Set<string> {
    this.autoLanes();
    return new Set([...this.autoStale.values()].flatMap((x) => x.pts));
  }
  /**
   * Deletes written ranges and the points they hide, on one lane or all: the
   * person editing has seen the lane as it shows, so the ranges have done
   * their job. Doesn't commit.
   */
  private settleAuto(ref?: string) {
    this.autoLanes();
    const pts = this.doc.getMap("autoPts"), wr = this.doc.getMap("autoWr");
    for (const [r, x] of this.autoStale) {
      if (ref !== undefined && r !== ref) continue;
      for (const id of x.pts) pts.delete(id);
      for (const id of x.wr) wr.delete(id);
    }
  }
  /** Read or Off (AUT-15): shared, as mute is. */
  setAutoRead(node: string, target: string, read: boolean) {
    if (this.shut(node)) return;
    const n = this.node(node);
    if (!n) return;
    n.data.set(`auto:${target}`, { ...peer.or(peer.autoMeta, n.data.get(`auto:${target}`), {}), read });
    this.doc.commit();
  }
  private readMarkers(): Marker[] {
    const shifts = this.shifts();
    return this.markerMap.keys()
      .flatMap((id) => {
        const v = this.markerMap.get(id);
        const m = peer.valid(peer.marker, v instanceof LoroMap ? v.toJSON() : v, `marker ${id}`);
        return m ? [{ id, tick: Math.max(0, m.tick + (shifts.get(id) ?? 0)), name: m.name, time: m.lock ?? !!this.video(), ...(m.color !== undefined ? { color: m.color } : {}) }] : [];
      })
      .sort((a, b) => a.tick - b.tick || (a.id < b.id ? -1 : 1));
  }
  /** Song sections between markers; the whole song when there are none. */
  sections(): Section[] {
    const ms = this.markers();
    if (!ms.length) return [{ key: "all", start: 0, end: Infinity, name: "Whole Project" }];
    const out: Section[] = [];
    if (ms[0].tick > 0) out.push({ key: "start", start: 0, end: ms[0].tick, name: "Start" });
    ms.forEach((m, i) => out.push({ key: m.id, start: m.tick, end: ms[i + 1]?.tick ?? Infinity, name: m.name }));
    return out;
  }
  /** The lane that plays in a section before any range was copied over it: the chosen one, else the first. */
  compLane(t: Track, sectionKey: string): string | null {
    const id = t.comp[sectionKey];
    if (id && t.lanes.some((l) => l.id === id)) return id;
    return t.lanes[0]?.id ?? null;
  }
  /**
   * Which lane plays where on a track with takes, in time order: the first
   * lane, then sections chosen before range copies, then each copied range,
   * later over earlier (Pro Tools' main playlist).
   */
  compPlan(t: Track): { s: number; e: number; lane: string }[] {
    if (!t.lanes.length) return [];
    const ids = new Set(t.lanes.map((l) => l.id));
    let plan = [{ s: 0, e: Infinity, lane: t.lanes[0].id }];
    const over = (s: number, e: number, lane: string) => {
      if (!(e > s) || (lane !== "" && !ids.has(lane))) return; // "": no take plays there (keepComp)
      const next: typeof plan = [];
      for (const p of plan) {
        if (p.e <= s || p.s >= e) { next.push(p); continue; }
        if (p.s < s) next.push({ ...p, e: s });
        if (p.e > e) next.push({ ...p, s: e });
      }
      next.push({ s: Math.max(0, s), e, lane });
      plan = next.sort((a, b) => a.s - b.s);
    };
    for (const sec of this.sections()) if (t.comp[sec.key]) over(sec.start, sec.end, t.comp[sec.key]);
    for (const c of t.comps) over(c.s, c.e, c.lane);
    // Neighbors from the same lane are one piece, so a clip isn't cut where nothing changes.
    return plan.reduce<typeof plan>((out, p) => {
      const last = out.at(-1);
      if (last && last.lane === p.lane && last.e === p.s) last.e = p.e; else out.push({ ...p });
      return out;
    }, []);
  }
  /**
   * What a track with take lanes plays: the parts of each lane's clips where
   * that lane plays (compPlan), cut at sections so each piece knows its
   * section. `audition` plays one lane throughout.
   */
  compPieces(t: Track, clips: Clip[], audition: string | null = null): { clip: Clip; s: number; e: number; section: Section }[] {
    if (!t.lanes.length) return [];
    const out: { clip: Clip; s: number; e: number; section: Section }[] = [];
    const plan = audition ? [{ s: 0, e: Infinity, lane: audition }] : this.compPlan(t);
    const sections = this.sections();
    for (const p of plan) {
      for (const c of clips) {
        if (c.span.t !== t.id || c.lane !== p.lane) continue;
        const s0 = Math.max(c.span.s, p.s), e0 = Math.min(c.span.s + this.lengthTicks(c), p.e);
        if (!(e0 > s0)) continue;
        for (const sec of sections) {
          const s = Math.max(s0, sec.start), e = Math.min(e0, sec.end);
          if (e > s) out.push({ clip: c, s, e, section: sec });
        }
      }
    }
    return out.sort((a, b) => a.s - b.s);
  }
  /** The tempo a clip's audio runs at on the timeline: its Seg. BPM when warped, else the song's where it starts. */
  clipBpm(c: Warpable & { span?: Span }): number { return isWarped(c) ? c.wb! : this.bpmAt(c.span?.s ?? 0); }
  /** Source frames per tick for a clip outside its warp markers, where it starts (its span is in source frames). */
  srcPerTick(c: Warpable & { span?: Span }): number { return (60 / this.clipBpm(c) / PPQ) * this.rate(); }
  private maps = new WeakMap<object, WarpMap>();
  /** A warped clip's map from source frames to its beats (./warpmap.ts); null unwarped. */
  warpMap(c: Warpable): WarpMap | null {
    if (!isWarped(c)) return null;
    let m = this.maps.get(c);
    if (!m || Math.abs(m.fpb - this.srcPerTick(c) * PPQ) > 1e-6) this.maps.set(c, m = new WarpMap(c.wm ?? [], c.wb!, this.rate()));
    return m;
  }
  /** Ticks that `frames` of a clip's source last, from source frame `from` (default the clip's start). */
  srcToTicks(c: Warpable & { span?: Span }, frames: number, from = c.span?.o ?? 0): number {
    const w = this.warpMap(c);
    if (w) return (w.beat(from + frames) - w.beat(from)) * PPQ;
    const map = this.tempoMap();
    if (map.steady || !c.span) return frames / this.srcPerTick(c);
    // Unwarped audio runs at its own speed: source frame `from` is heard that many frames after the clip's start.
    const f = map.frameAt(c.span.s) + from - c.span.o;
    return map.tickAt(f + frames) - map.tickAt(f);
  }
  /** Source frames that `ticks` of a clip cover, from source frame `from` (default the clip's start). */
  ticksToSrc(c: Warpable & { span?: Span }, ticks: number, from = c.span?.o ?? 0): number {
    const w = this.warpMap(c);
    if (w) return Math.round(w.frame(w.beat(from) + ticks / PPQ) - from);
    const map = this.tempoMap();
    if (map.steady || !c.span) return Math.round(ticks * this.srcPerTick(c));
    const f = map.frameAt(c.span.s) + from - c.span.o;
    return Math.round(map.frameAt(map.tickAt(f) + ticks) - f);
  }
  /** Source frames a warped clip plays per song frame outside its markers, where it starts: tempo / Seg. BPM (1 unwarped). */
  warpSpeed(c: Warpable & { span?: Span }): number { return isWarped(c) ? this.bpmAt(c.span?.s ?? 0) / c.wb! : 1; }
  lengthTicks(c: Clip): number { return this.srcToTicks(c, c.span.n); }
  /**
   * The song's tempo where a warped clip plays its source of `srcFrames`
   * (./warp.ts WarpTempo): one number while the tempo holds over all of it,
   * else the map and the ticks its first and last source frames fall on.
   */
  warpTempo(c: Warpable & { span: Span }, srcFrames: number): number | { map: TempoMap; t0: number; t1: number } {
    const map = this.tempoMap(), w = this.warpMap(c);
    if (!w || map.steady) return map.bpm0;
    const b0 = w.beat(0), t0 = c.span.s - (w.beat(c.span.o) - b0) * PPQ, t1 = t0 + (w.beat(srcFrames) - b0) * PPQ;
    return map.steadyOver(t0, t1) ? map.bpmAt(Math.max(0, t0)) : { map, t0, t1 };
  }
  songEndTick(): number {
    let end = 0;
    for (const l of this.lanes().values()) end = Math.max(end, l.end);
    return end;
  }

  // ---------- Editing ----------

  /**
   * A track's tree node by its id. Redo re-creates an undone node under a new
   * tree id (Loro), so tracks keep the id they were made with in their data
   * ("id"), and clips, sends and automation refer to that one.
   */
  node(id: string): LoroTreeNode | undefined {
    const n = this.tree.has(id as TreeID) ? this.tree.getNodeByID(id as TreeID) : undefined;
    if (n && !this.tree.isNodeDeleted(n.id)) return n;
    return this.tree.nodes().find((r) => !this.tree.isNodeDeleted(r.id) && r.data.get("id") === id);
  }
  /** A new top-level node that keeps its first id (see node()). */
  private newNode(): LoroTreeNode {
    const n = this.tree.createNode();
    n.data.set("id", n.id);
    return n;
  }
  private trackNode(id: string) { return this.node(id); }

  // ---------- Protect Track ----------
  /** Who protected a track ("tempo" for the tempo track), or null. */
  protectedBy(id: string | null | undefined): Protection | null {
    if (!id) return null;
    if (id === "tempo") { const v = this.meta.get("tempoProtect"); return peer.protection.safeParse(v).success ? v as Protection : null; }
    return this.track(id)?.protect ?? null;
  }
  /** Protect or unprotect tracks (anyone who can edit may unprotect, Leo 19a). One commit. */
  setProtected(ids: string[], on: boolean, name: string) {
    const p: Protection = { by: this.user, name: name.slice(0, 64), at: Date.now() };
    for (const id of ids) {
      if (id === "tempo") { if (on) this.meta.set("tempoProtect", p); else this.meta.delete("tempoProtect"); continue; }
      const n = this.trackNode(id);
      if (!n) continue;
      if (on) n.data.set("protect", p); else n.data.delete("protect");
    }
    this.doc.commit();
  }
  /**
   * The last edit a protected track turned away, for the page's toast: an
   * edit there does nothing (nothing is written), so the guards below run
   * before any write. The page reads and clears it.
   */
  refused: { track: string; by: string; id: string } | null = null;
  /** True (and noted) when `id` is protected: the edit must not happen. */
  shut(id: string | null | undefined): boolean {
    const p = this.protectedBy(id);
    if (p) this.refused = { track: id === "tempo" ? "The tempo track" : this.track(id!)?.name ?? "That track", by: p.name, id: id ?? "" };
    return !!p;
  }
  private clipTrack(id: string): string | null {
    const span = this.clip(id)?.get("span") as { t?: unknown } | undefined;
    return typeof span?.t === "string" ? span.t : null;
  }
  /** The clips not on a protected track (the others are noted). */
  private free(ids: string[]): string[] { return ids.filter((id) => !this.shut(this.clipTrack(id))); }
  /** The tracks that aren't protected. */
  private open(ids: string[]): string[] { return ids.filter((id) => !this.shut(id)); }
  /** A song-wide time edit (Delete Time, Insert Time…) would move protected tracks too: refused while any is. */
  private anyShut(): boolean { return this.tracks().some((t) => this.shut(t.id)); }
  // The highest creation stamp, read again only when the doc has no unsaved
  // writes and has changed; this model's own unsaved clips follow lastCt, so
  // a mass edit doesn't walk every clip ever made for each clip it adds
  // (2026-10-29 undo audit).
  private ctMax = { at: "", max: 0 };
  private lastCt = 0;
  private maxCt(): number {
    const at = this.doc.getPendingTxnLength() === 0 || !this.ctMax.at ? this.stamp() : this.ctMax.at;
    if (at !== this.ctMax.at) {
      let m = 0;
      for (const id of this.clipMap.keys()) m = Math.max(m, peer.or(peer.num, this.clip(id)?.get("ct"), 0));
      this.ctMax = { at, max: m };
    }
    return this.ctMax.max;
  }
  private nextCt(): number { return (this.lastCt = Math.max(Date.now(), this.maxCt() + 1, this.lastCt + 1)); } // CD-28

  /** A new audio track, at the end or right after track `after` (Pro Tools: under the selected track). */
  addTrack(name: string, color?: number, after?: string | null): string {
    const node = this.newNode();
    const prev = after ? this.trackNode(after) : undefined;
    if (prev) node.moveAfter(prev);
    const d = node.data;
    d.set("kind", "audio");
    d.set("name", name);
    d.set("color", color ?? this.tracks().length % 12);
    d.set("volumeDb", 0);
    d.set("pan", 0);
    d.set("mute", false);
    this.doc.commit();
    return node.id;
  }
  /** A return track (ENG-24), after the last one; null when there are MAX_RETURNS. */
  addReturn(name = "Return"): string | null {
    const rets = this.returns();
    if (rets.length >= MAX_RETURNS) return null;
    const node = this.newNode();
    if (rets.length) node.moveAfter(this.trackNode(rets[rets.length - 1].id)!);
    const d = node.data;
    d.set("kind", "return");
    d.set("name", name);
    d.set("color", 8 + rets.length);
    d.set("volumeDb", 0);
    d.set("pan", 0);
    d.set("mute", false);
    this.doc.commit();
    return node.id;
  }
  /** A track's send to a return: level in dB (SEND_OFF_DB or below is off) and pre-fader. */
  setSend(trackId: string, returnId: string, db: number, pre: boolean) {
    if (this.shut(trackId)) return;
    const node = this.trackNode(trackId);
    if (!node) return;
    node.data.set(`send:${returnId}`, [db <= -60 ? SEND_OFF_DB : Math.round(db * 10) / 10, pre] satisfies Send);
    this.doc.commit();
  }
  /** Audio To: the track or return `id` plays into; null for Main (kept as such inside a group, whose members play into it unless Main is picked). */
  setAudioTo(id: string, to: string | null) {
    if (this.shut(id)) return;
    const node = this.trackNode(id);
    if (!node || node.data.get("kind") !== "audio" || to === id) return;
    node.data.set("out", to === null && node.parent() ? MAIN_OUT : to);
    this.doc.commit();
  }
  /** Audio From: the track a take on `id` records from; null for the microphone. */
  setAudioFrom(id: string, from: string | null) {
    if (this.shut(id)) return;
    const node = this.trackNode(id);
    if (!node || node.data.get("kind") !== "audio" || from === id) return;
    node.data.set("in", from);
    this.doc.commit();
  }
  setTrack(id: string, fields: Partial<Pick<Track, "name" | "volumeDb" | "pan" | "mute" | "color">>) {
    // A protected track keeps its fader and mute (Leo 19b); its name and color stay free.
    if (("volumeDb" in fields || "pan" in fields || "mute" in fields) && this.shut(id)) {
      const { name, color } = fields;
      fields = { ...(name !== undefined ? { name } : {}), ...(color !== undefined ? { color } : {}) };
      if (!Object.keys(fields).length) return;
    }
    const node = this.trackNode(id);
    if (!node) return;
    for (const [k, v] of Object.entries(fields)) node.data.set(k, v as never);
    this.doc.commit();
  }
  /** Solo Safe on or off for several tracks, one undo step. */
  /** Make Inactive or Make Active (Track.off). */
  setInactive(ids: string[], off: boolean) {
    ids = this.open(ids);
    for (const id of ids) { const d = this.trackNode(id)?.data; if (d) { if (off) d.set("off", true); else d.delete("off"); } }
    this.doc.commit();
  }
  setSoloSafe(ids: string[], on: boolean) {
    for (const id of ids) { const d = this.trackNode(id)?.data; if (d) { if (on) d.set("safe", true); else d.delete("safe"); } }
    this.doc.commit();
  }
  setMasterVolume(db: number) {
    const id = this.masterId();
    const node = id ? this.trackNode(id) : undefined;
    if (!node) return;
    node.data.set("volumeDb", db);
    this.doc.commit();
  }
  // ---------- Plug-in slots (see FxSlot) ----------

  private fxNode(trackId: string): LoroMap | undefined {
    const node = this.trackNode(trackId);
    if (!node) return undefined;
    // Older projects: the whole chain in one value. Move it to slot maps.
    const legacy = node.data.get("fx");
    if (Array.isArray(legacy)) {
      (legacy as Omit<FxSlot, "pos" | "params" | "info">[]).forEach((s, i) => {
        if (node.data.get(`fx:${s.key}`)) return;
        const m = node.data.setContainer(`fx:${s.key}`, new LoroMap());
        for (const [k, v] of Object.entries({ ...s, pos: i })) if (k !== "key") m.set(k, v as never);
      });
      node.data.delete("fx");
    }
    return node.data;
  }
  private fxSlot(trackId: string, key: string): LoroMap | undefined {
    const m = this.fxNode(trackId)?.get(`fx:${key}`);
    return m instanceof LoroMap && !m.get("deleted") ? m : undefined;
  }
  addFx(trackId: string, slot: Pick<FxSlot, "key" | "plugin" | "name" | "vendor" | "format" | "inst">, commit = true) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    // An instrument goes first, ahead of the effects it plays into.
    const pos = slot.inst ? Math.min(1, ...readFx(data).map((s) => s.pos)) - 1 : Math.max(-1, ...readFx(data).map((s) => s.pos)) + 1;
    const m = data.setContainer(`fx:${slot.key}`, new LoroMap());
    for (const [k, v] of Object.entries({ plugin: slot.plugin, name: slot.name, vendor: slot.vendor, format: slot.format,
      bypass: false, pos, by: this.user, ...(slot.inst ? { inst: true } : {}) })) m.set(k, v as never);
    if (commit) this.doc.commit();
  }
  /** A drum kit's state (sampler.ts kitState, base64 XML), written as Togeda's: setFxState leaves it from then on. */
  /**
   * A kit made from tracks (kitTracks.ts, Combine into Kit): where each pad came from, so Update Kit can print the
   * sources again into the same pads. Track key `kitFrom`: [key, track, tick, frames, gain dB, name, file hash] a pad.
   */
  kitSources(trackId: string): KitSource[] {
    const v = this.trackNode(trackId)?.data.get("kitFrom");
    if (!Array.isArray(v)) return [];
    return v.flatMap((x) => Array.isArray(x) && x.length >= 7 && Number.isInteger(x[0]) && typeof x[1] === "string" && typeof x[5] === "string"
      && typeof x[6] === "string" && /^[0-9a-f]{64}$/.test(x[6]) && [x[2], x[3], x[4]].every((n) => typeof n === "number" && Number.isFinite(n))
      ? [{ key: x[0] as number, track: x[1] as string, tick: x[2] as number, frames: x[3] as number, gainDb: x[4] as number, name: (x[5] as string).slice(0, 64), hash: x[6] as string }] : []);
  }
  setKitSources(trackId: string, list: KitSource[], commit = true) {
    const d = this.trackNode(trackId)?.data;
    if (!d || this.shut(trackId)) return;
    d.set("kitFrom", list.map((k) => [k.key, k.track, Math.round(k.tick), Math.round(k.frames), Math.round(k.gainDb * 10) / 10, k.name.slice(0, 64), k.hash]) as never);
    if (commit) this.doc.commit();
  }
  setKit(trackId: string, key: string, state: string, commit = true): boolean {
    if (this.shut(trackId)) return false;
    const m = this.fxSlot(trackId, key);
    if (!m || state.length > MAX_FX_STATE) return false;
    m.set("state", state);
    if (m.get("sh") != null) m.set("sh", null);
    m.set("kit", true);
    m.set("by", this.user);
    if (commit) this.doc.commit();
    return true;
  }
  /** Mutes or solos a kit's pad (`key`, a note), or takes that off. */
  setPadSwitch(trackId: string, slotKey: string, key: number, which: "mute" | "solo", on: boolean): boolean {
    if (this.shut(trackId)) return false;
    const m = this.fxSlot(trackId, slotKey);
    if (!m || m.get("kit") !== true) return false;
    const field = which === "mute" ? "padMute" : "padSolo";
    const now = new Set(peer.or(peer.keys, m.get(field), []));
    if (on === now.has(key)) return false;
    if (on) now.add(key); else now.delete(key);
    m.set(field, [...now].sort((a, b) => a - b) as never);
    this.doc.commit();
    return true;
  }
  /** The notes a track's kit doesn't play now: its muted pads, and with any solo on, every pad not soloed. */
  quietPads(trackId: string): ((p: number) => boolean) | null {
    const slot = this.track(trackId)?.fx.find((s) => s.kit && !s.bypass);
    const pads = slot?.pads;
    if (!pads || (!pads.mute.length && !pads.solo.length)) return null;
    const mute = new Set(pads.mute), solo = new Set(pads.solo);
    return (p) => mute.has(p) || (solo.size > 0 && !solo.has(p));
  }
  removeFx(trackId: string, key: string) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    m.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  /** Folds a device to a strip in Track View, or opens it. */
  setFxFolded(trackId: string, key: string, folded: boolean) {
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    if (folded) m.set("folded", true);
    else m.delete("folded");
    this.doc.commit();
  }
  setFxBypass(trackId: string, key: string, bypass: boolean) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    m.set("bypass", bypass);
    this.doc.commit();
  }
  /** Configure: a device's picture kind and knobs; null puts either back to automatic. */
  setFxLook(trackId: string, key: string, look: { kind?: string | null; knobs?: string[] | null }) {
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    if (look.kind !== undefined) { if (look.kind === null) m.delete("kind"); else m.set("kind", look.kind); }
    if (look.knobs !== undefined) { if (look.knobs === null) m.delete("knobs"); else m.set("knobs", look.knobs.slice(0, 16)); }
    this.doc.commit();
  }
  /** Moves a slot one place up (-1) or down (+1). */
  moveFx(trackId: string, key: string, dir: -1 | 1) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    const m = this.fxSlot(trackId, key);
    if (!data || !m) return;
    const fx = readFx(data);
    const i = fx.findIndex((s) => s.key === key), j = i + dir;
    if (i < 0 || j < 0 || j >= fx.length) return;
    const far = fx[j + dir]?.pos ?? fx[j].pos + dir;
    m.set("pos", (fx[j].pos + far) / 2);
    this.doc.commit();
  }
  /** Puts a slot at `index` in its chain (0 is first), as a drag drops it. */
  placeFx(trackId: string, key: string, index: number, commit = true) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    const m = this.fxSlot(trackId, key);
    if (!data || !m) return;
    const rest = readFx(data).filter((s) => s.key !== key);
    const i = Math.max(0, Math.min(rest.length, index));
    const before = rest[i - 1]?.pos, after = rest[i]?.pos;
    const pos = before === undefined ? (after ?? 0) - 1 : after === undefined ? before + 1 : (before + after) / 2;
    if (m.get("pos") === pos) return;
    m.set("pos", pos);
    if (commit) this.doc.commit();
  }
  /** Puts the chain in this order: slots get positions 0, 1, 2 … (only changed ones are written). */
  private orderFx(data: LoroMap, keys: string[]) {
    keys.forEach((key, i) => {
      const m = data.get(`fx:${key}`);
      if (m instanceof LoroMap && m.get("pos") !== i) m.set("pos", i);
    });
  }
  /** Groups slots into a new rack at the first one's place, in chain order; returns the rack's id. */
  groupFx(trackId: string, keys: string[]): string | null {
    if (this.shut(trackId)) return null;
    const data = this.fxNode(trackId);
    if (!data) return null;
    const fx = readFx(data), pick = new Set(keys);
    const members = fx.filter((s) => pick.has(s.key));
    if (!members.length) return null;
    const id = newId();
    const rack = data.setContainer(`rack:${id}`, new LoroMap());
    rack.set("name", "Rack");
    rack.set("by", this.user);
    for (const s of members) (data.get(`fx:${s.key}`) as LoroMap).set("rack", id);
    const rest = fx.filter((s) => !pick.has(s.key));
    rest.splice(fx.indexOf(members[0]), 0, ...members); // nothing picked comes before the first one
    this.orderFx(data, rest.map((s) => s.key));
    this.doc.commit();
    return id;
  }
  /** Takes a rack's slots out of it, where they are, and drops the rack. */
  ungroupFx(trackId: string, rackId: string) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    for (const s of readFx(data)) if (s.rack === rackId) (data.get(`fx:${s.key}`) as LoroMap).delete("rack");
    const rack = data.get(`rack:${rackId}`);
    if (rack instanceof LoroMap) rack.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  setRack(trackId: string, rackId: string, patch: Partial<Pick<FxRack, "name" | "bypass" | "folded" | "showMacros" | "showDevices" | "macroCount">>) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId);
    if (!rack) return;
    const keys: Record<string, string> = { showMacros: "macros", showDevices: "devices", macroCount: "mc" };
    for (const [k, v] of Object.entries(patch)) rack.set(keys[k] ?? k, v as never);
    this.doc.commit();
  }
  private rackMap(trackId: string, rackId: string): LoroMap | undefined {
    const rack = this.fxNode(trackId)?.get(`rack:${rackId}`);
    return rack instanceof LoroMap && !rack.get("deleted") ? rack : undefined;
  }
  /** A macro's value, 0..1. The caller moves the mapped parameters (macroValue). `commit` false while a drag goes on. */
  setMacro(trackId: string, rackId: string, n: number, v: number, commit = true) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId);
    if (!rack || n < 0 || n >= MACROS) return;
    rack.set(`mv:${n}`, Math.max(0, Math.min(1, v)));
    if (commit) this.doc.commit();
  }
  /** A macro's name; null or empty: named after what it turns. */
  setMacroName(trackId: string, rackId: string, n: number, name: string | null) {
    const rack = this.rackMap(trackId, rackId);
    if (!rack) return;
    if (name?.trim()) rack.set(`mn:${n}`, name.trim().slice(0, 64));
    else rack.delete(`mn:${n}`);
    this.doc.commit();
  }
  /**
   * Maps a parameter to macro `n`, over its whole range; mapped to `n`
   * already, it's unmapped instead. A parameter turns with one macro only: a
   * mapping to another one moves here. A macro's first mapping takes the
   * parameter's value `now` as its own, so nothing jumps. `toggle` false:
   * only maps (a Plug-in Window drag sends many moves).
   */
  mapMacro(trackId: string, rackId: string, n: number, slot: string, param: string, now: number, toggle = true) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId);
    if (!rack || n < 0 || n >= MACROS) return;
    const key = `map:${n}:${slot}:${param}`, had = rack.get(key) !== undefined;
    if (had && !toggle) return;
    for (let i = 0; i < MACROS; i++) if (rack.get(`map:${i}:${slot}:${param}`) !== undefined) rack.delete(`map:${i}:${slot}:${param}`);
    if (!had) {
      const empty = !rack.keys().some((k) => k.startsWith(`map:${n}:`));
      rack.set(key, [0, 1]);
      if (empty) rack.set(`mv:${n}`, Math.max(0, Math.min(1, now)));
    }
    this.doc.commit();
  }
  setMacroRange(trackId: string, rackId: string, n: number, slot: string, param: string, min: number, max: number) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId), key = `map:${n}:${slot}:${param}`;
    if (!rack || rack.get(key) === undefined) return;
    const c = (x: number) => Math.max(0, Math.min(1, x));
    rack.set(key, [c(min), c(max)]);
    this.doc.commit();
  }
  unmapMacro(trackId: string, rackId: string, n: number, slot: string, param: string) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId);
    if (!rack) return;
    rack.delete(`map:${n}:${slot}:${param}`);
    this.doc.commit();
  }
  /**
   * Swaps a plug-in for another, as Live's hot-swap: the new one takes the
   * old one's place, rack and on/off, under a new key (the bridge loads it
   * fresh); its settings and macro mappings start empty.
   */
  swapFx(trackId: string, key: string, slot: Pick<FxSlot, "key" | "plugin" | "name" | "vendor" | "format">) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    const old = this.fxSlot(trackId, key);
    if (!data || !old) return;
    const m = data.setContainer(`fx:${slot.key}`, new LoroMap());
    for (const [k, v] of Object.entries({ plugin: slot.plugin, name: slot.name, vendor: slot.vendor, format: slot.format,
      bypass: !!old.get("bypass"), pos: old.get("pos") ?? 0, by: this.user })) m.set(k, v as never);
    if (typeof old.get("rack") === "string") m.set("rack", old.get("rack") as string);
    old.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  /**
   * Copies a slot, settings and all, to `index` in another chain (or its
   * own), as Option-dragging an insert does in Pro Tools; `move` takes it off
   * the first chain in the same undo step. The copy plays on its own (not in
   * a rack) under a new key, so the bridge loads it fresh.
   */
  copyFx(fromTrack: string, key: string, toTrack: string, index: number, move: boolean, newKey: string) {
    // The chain it goes into, and (for a move) the one it leaves, are checked before anything is written.
    if (this.shut(toTrack) || (move && this.shut(fromTrack))) return;
    const from = this.fxSlot(fromTrack, key), data = this.fxNode(toTrack);
    if (!from || !data) return;
    const m = data.setContainer(`fx:${newKey}`, new LoroMap());
    for (const k of from.keys()) {
      const v = from.get(k);
      if (k === "pos" || k === "rack" || k === "deleted" || v instanceof LoroMap) continue;
      m.set(k, v as never);
    }
    m.set("by", this.user);
    m.set("pos", Math.max(-1, ...readFx(data).map((s) => s.pos)) + 1);
    this.placeFx(toTrack, newKey, index, false);
    if (move) from.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  /** Removes slots and racks (`rack:<id>`, with their plug-ins) as one undo step: Delete in Track View. */
  removeUnits(trackId: string, units: string[]) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const gone = { by: this.user, at: Date.now() };
    for (const s of readFx(data))
      if (units.includes(s.key) || (s.rack && units.includes(`rack:${s.rack}`))) (data.get(`fx:${s.key}`) as LoroMap).set("deleted", gone);
    for (const u of units) {
      const rack = u.startsWith("rack:") ? data.get(u) : null;
      if (rack instanceof LoroMap) rack.set("deleted", gone);
    }
    this.doc.commit();
  }
  /** Removes a rack and its plug-ins. */
  removeRack(trackId: string, rackId: string) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const gone = { by: this.user, at: Date.now() };
    for (const s of readFx(data)) if (s.rack === rackId) (data.get(`fx:${s.key}`) as LoroMap).set("deleted", gone);
    const rack = data.get(`rack:${rackId}`);
    if (rack instanceof LoroMap) rack.set("deleted", gone);
    this.doc.commit();
  }
  /**
   * Moves a slot, or a whole rack (`rack:<id>`), so it starts at `index` in
   * the chain as it is without it. A slot dropped between two slots of one
   * rack joins that rack; dropped anywhere else, it leaves its rack. A rack
   * dropped inside another rack goes after it.
   */
  placeUnit(trackId: string, unit: string, index: number) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const fx = readFx(data);
    const rackId = unit.startsWith("rack:") ? unit.slice(5) : null;
    const moving = fx.filter((s) => (rackId ? s.rack === rackId : s.key === unit));
    if (!moving.length) return;
    const rest = fx.filter((s) => !moving.includes(s));
    let at = Math.max(0, Math.min(rest.length, index));
    const inside = rest[at - 1]?.rack && rest[at - 1].rack === rest[at]?.rack ? rest[at].rack : null;
    if (rackId && inside) while (at < rest.length && rest[at].rack === inside) at++;
    rest.splice(at, 0, ...moving);
    if (!rackId) {
      const m = data.get(`fx:${unit}`) as LoroMap;
      if (inside) m.set("rack", inside);
      else if (m.get("rack") !== undefined) m.delete("rack");
    }
    this.orderFx(data, rest.map((s) => s.key));
    this.doc.commit();
  }
  /** Moves a rack one place left (-1) or right (+1), past the slot or rack next to it. */
  moveRack(trackId: string, rackId: string, dir: -1 | 1) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const fx = readFx(data);
    const first = fx.findIndex((s) => s.rack === rackId);
    if (first < 0) return;
    const rest = fx.filter((s) => s.rack !== rackId);
    let at = first;
    if (dir < 0) {
      if (at === 0) return;
      const r = rest[--at].rack;
      if (r) while (at > 0 && rest[at - 1].rack === r) at--;
    } else {
      if (at >= rest.length) return;
      const r = rest[at++].rack;
      if (r) while (at < rest.length && rest[at].rack === r) at++;
    }
    this.placeUnit(trackId, `rack:${rackId}`, at);
  }
  // ---------- Presets (presets.ts) ----------

  /**
   * Puts a preset into a chain as one undo step, so it starts at `index` in
   * the chain as it is without `replace` (a slot key or `rack:<id>`, taken
   * out). Its plug-ins get new keys, so the bridge loads them fresh with the
   * preset's settings; their hashes must already be the project's
   * (presets.ts). A rack preset brings its own rack (after a rack it lands
   * in, as placeUnit); a plug-in preset replacing a slot in a rack keeps
   * that place and the macro mappings, and one dropped inside a rack joins
   * it. Returns the new unit: a slot key or `rack:<id>`.
   */
  placePreset(trackId: string, body: PresetBody, index: number, replace: string | null, ref: PresetRef | null, inline: (string | null)[] = []): string | null {
    if (this.shut(trackId)) return null;
    const data = this.fxNode(trackId);
    if (!data || !body.slots.length) return null;
    const gone = { by: this.user, at: Date.now() };
    let fx = readFx(data);
    const stored = ref && { ...ref, base: ref.base && { ...ref.base, slots: ref.base.slots.map((x) => ({ ...x, info: null })) } };
    // A preset of the same plug-in goes into the slot that plays (Leo 2026-11-29, live edits: as Live, Logic and
    // Pro Tools): same key, new settings, so the plug-in takes them in place (Bridge setState) with no new copy,
    // no gap and no lost notes. Its place, rack, macros and lanes stay.
    const same = replace && !replace.startsWith("rack:") && !body.rack && body.slots.length === 1 ? fx.find((s) => s.key === replace) : null;
    const m0 = same && data.get(`fx:${same.key}`);
    // A preset with no settings of its own needs the plug-in's defaults: a new copy (below).
    if (same && m0 instanceof LoroMap && same.plugin === body.slots[0].plugin && (body.slots[0].sh || inline[0])) {
      const p = body.slots[0];
      m0.set("bypass", p.bypass);
      if (p.sh) { m0.set("sh", p.sh); m0.delete("state"); }
      else if (inline[0]) { m0.set("state", inline[0]); m0.delete("sh"); }
      if (p.info) m0.set("info", p.info.slice(0, MAX_FX_INFO));
      for (const k of m0.keys()) if (k.startsWith("p:") && !(k.slice(2) in p.params)) m0.delete(k);
      for (const [id, v] of Object.entries(p.params)) m0.set(`p:${id}`, v);
      if (p.look.kind !== null) m0.set("kind", p.look.kind);
      if (p.look.knobs) m0.set("knobs", p.look.knobs.slice(0, 16));
      if (stored) m0.set("preset", stored as never);
      else m0.delete("preset");
      this.doc.commit();
      return same.key;
    }
    const keys = body.slots.map(() => newId());
    let joins: string | null = null;
    const laneMoves = new Map<string, string>();
    if (replace) {
      const rackId = replace.startsWith("rack:") ? replace.slice(5) : null;
      const old = fx.filter((s) => (rackId ? s.rack === rackId : s.key === replace));
      // Automation lanes follow a plug-in to its replacement: the first unused plug-in of the preset that is the same one.
      const taken = new Set<number>();
      for (const o of old) {
        const i = body.slots.findIndex((p, j) => !taken.has(j) && p.plugin === o.plugin);
        if (i >= 0) { taken.add(i); laneMoves.set(o.key, keys[i]); }
      }
      if (!rackId && old[0]?.rack && !body.rack) {
        // the same place in its rack, and the macros that turned it
        joins = old[0].rack;
        const r = data.get(`rack:${joins}`);
        if (r instanceof LoroMap) for (const k of r.keys()) {
          const [, n, slot, ...param] = k.split(":");
          if (k.startsWith("map:") && slot === replace) r.set(`map:${n}:${keys[0]}:${param.join(":")}`, r.get(k) as never);
        }
      }
      for (const s of old) (data.get(`fx:${s.key}`) as LoroMap).set("deleted", gone);
      const r = rackId ? data.get(replace) : null;
      if (r instanceof LoroMap) r.set("deleted", gone);
      fx = fx.filter((s) => !old.includes(s));
    }
    let at = Math.max(0, Math.min(fx.length, index));
    const inside = fx[at - 1]?.rack && fx[at - 1].rack === fx[at]?.rack ? fx[at].rack : null;
    if (body.rack && inside) while (at < fx.length && fx[at].rack === inside) at++;
    else if (!body.rack && !joins) joins = inside;
    const before = fx[at - 1]?.pos, after = fx[at]?.pos, n = keys.length;
    const pos = (i: number) => (before !== undefined && after !== undefined ? before + ((after - before) * (i + 1)) / (n + 1)
      : before !== undefined ? before + 1 + i : after !== undefined ? after - n + i : i);
    const rackId = body.rack ? newId() : joins;
    body.slots.forEach((p, i) => {
      const m = data.setContainer(`fx:${keys[i]}`, new LoroMap());
      for (const [k, v] of Object.entries({ plugin: p.plugin, name: p.name, vendor: p.vendor, format: p.format, bypass: p.bypass, pos: pos(i), by: this.user }))
        m.set(k, v as never);
      if (p.sh) m.set("sh", p.sh);
      else if (inline[i]) m.set("state", inline[i]!); // settings from before hashes, copied as they are
      if (p.info) m.set("info", p.info.slice(0, MAX_FX_INFO));
      for (const [id, v] of Object.entries(p.params)) m.set(`p:${id}`, v);
      if (p.look.kind !== null) m.set("kind", p.look.kind);
      if (p.look.knobs) m.set("knobs", p.look.knobs.slice(0, 16));
      if (rackId) m.set("rack", rackId);
      if (!body.rack && stored) m.set("preset", stored as never);
    });
    if (body.rack) {
      const r = data.setContainer(`rack:${rackId}`, new LoroMap());
      r.set("name", body.rack.name.slice(0, 64) || "Rack");
      r.set("by", this.user);
      if (body.rack.bypass) r.set("bypass", true);
      if (!body.rack.showMacros) r.set("macros", false);
      body.rack.macros.slice(0, MACROS).forEach((m, n) => {
        if (m.v) r.set(`mv:${n}`, m.v);
        if (m.name) r.set(`mn:${n}`, m.name.slice(0, 64));
        for (const x of m.maps) if (keys[x.slot]) r.set(`map:${n}:${keys[x.slot]}:${x.param}`, [x.min, x.max]);
      });
      if (stored) r.set("preset", stored as never);
    }
    this.moveFxLanes(trackId, data, laneMoves);
    this.doc.commit();
    return body.rack ? `rack:${rackId}` : keys[0];
  }
  /** Points automation lanes of plug-in slots at their replacements (`fx:<old>:<param>` → `fx:<new>:<param>`): the lane's key on the track, its points and its written ranges. Part of the caller's commit. */
  private moveFxLanes(trackId: string, data: LoroMap, moves: Map<string, string>) {
    if (!moves.size) return;
    const swap = (target: string) => {
      const m = /^fx:([^:]*):(.*)$/s.exec(target);
      const to = m && moves.get(m[1]);
      return to ? `fx:${to}:${m[2]}` : null;
    };
    for (const k of data.keys()) {
      const nt = k.startsWith("auto:") ? swap(k.slice(5)) : null;
      if (!nt) continue;
      data.set(`auto:${nt}`, data.get(k) as never);
      data.delete(k);
    }
    const prefix = `${trackId}/`;
    for (const root of ["autoPts", "autoWr"]) {
      const map = this.doc.getMap(root);
      for (const id of map.keys()) {
        const v = map.get(id);
        if (!Array.isArray(v) || typeof v[0] !== "string" || !v[0].startsWith(prefix)) continue;
        const nt = swap(v[0].slice(prefix.length));
        if (nt) map.set(id, [`${prefix}${nt}`, ...v.slice(1)] as never);
      }
    }
  }
  /** Which preset a rack (`rack:<id>`) or slot is now (after Save or Save As), or none. */
  setPresetRef(trackId: string, unit: string, ref: PresetRef | null) {
    const m = unit.startsWith("rack:") ? this.rackMap(trackId, unit.slice(5)) : this.fxSlot(trackId, unit);
    if (!m) return;
    if (ref) m.set("preset", { ...ref, base: ref.base && { ...ref.base, slots: ref.base.slots.map((x) => ({ ...x, info: null })) } } as never);
    else m.delete("preset");
    this.doc.commit();
  }
  /**
   * Preset surfing's Keep (Leo 2026-11-30): which sound the slot has now (`ref`: one of the person's presets, or a
   * plug-in's own or library sound with `factory`) and Before surfing (`was`; undefined leaves it). No commit: the
   * settings written next commit with it, as one step.
   */
  setSurfed(trackId: string, key: string, ref: PresetRef | null, was: SurfWas | null | undefined) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    if (ref) m.set("preset", { ...ref, base: ref.base && { ...ref.base, slots: ref.base.slots.map((x) => ({ ...x, info: null })) } } as never);
    else m.delete("preset");
    if (was === null) m.delete("was");
    else if (was) m.set("was", was as never);
  }
  /** The sounds offered for a slot or a kit's pads (./offers.ts); null takes them all off. */
  setSlotOffers(trackId: string, key: string, list: SoundOffer[] | null, commit = true): boolean {
    if (this.shut(trackId)) return false;
    const m = this.fxSlot(trackId, key);
    if (!m) return false;
    if (list?.length) m.set("offers", list as never);
    else { m.delete("offers"); m.delete("padOn"); }
    if (commit) this.doc.commit();
    return true;
  }
  /** Which offered sound a kit's pad plays (its `on`), written with the kit's new state (no commit). */
  setPadOn(trackId: string, key: string, pad: number, id: string | null) {
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    const on = { ...peer.or(peer.padOn, m.get("padOn"), {}) };
    if (id) on[String(pad)] = id; else delete on[String(pad)];
    m.set("padOn", on as never);
  }
  /** The audio offered for a clip, the original first (./offers.ts); null takes them off. */
  setClipOffers(clipId: string, list: SoundOffer[] | null, commit = true): boolean {
    if (!this.free([clipId]).length) return false;
    const m = this.clip(clipId);
    if (!m) return false;
    if (list?.length) m.set("offers", list as never);
    else { m.delete("offers"); m.delete("offerOn"); }
    if (commit) this.doc.commit();
    return true;
  }
  /**
   * A clip plays one of its offered sounds (./offers.ts useOffer works out the fields): its file, where in it, tempo,
   * channel, markers and gain; its place, length on the timeline, fades and name stay. No commit.
   */
  setOfferAudio(clipId: string, f: { id: string; blob: string; o: number; n: number; wb: number | null; ch: number | null; wm: readonly WarpMarker[]; gainDb: number }) {
    if (!this.free([clipId]).length) return;
    const m = this.clip(clipId), c = this.clipById(clipId);
    if (!m || !c || this.shut(c.span.t)) return;
    this.keepTakes([clipId]);
    m.set("blob", f.blob);
    if (f.ch === null) m.delete("ch"); else m.set("ch", f.ch);
    if (f.wb !== null) m.set("wb", f.wb);
    const keep = new Map(f.wm.map((w) => [`wm:${w.f}`, w.b]));
    for (const k of m.keys()) if (k.startsWith("wm:") && !keep.has(k)) m.delete(k);
    for (const [k, b] of keep) m.set(k, b);
    m.set("gainDb", f.gainDb);
    m.set("span", this.stored(clipId, { ...c.span, o: Math.max(0, Math.round(f.o)), n: Math.max(1, Math.round(f.n)) }));
    m.set("offerOn", f.id);
  }
  /** One parameter, as it changes. `commit` false while a drag goes on. */
  setFxParam(trackId: string, key: string, paramId: string, v: number, commit = true) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m || !paramId) return;
    const k = `p:${paramId}`;
    if (Math.abs(((m.get(k) as number) ?? -1) - v) < 1e-6) return;
    m.set(k, v);
    if (m.get("by") !== this.user) m.set("by", this.user);
    if (commit) this.doc.commit();
  }
  /**
   * The plug-in's settings blob and its parameters' names and shown values.
   * A blob over MAX_FX_STATE isn't saved (the last one that fit stays);
   * parameter values still are. Returns false then, so the page can say so.
   */
  /** Parameters of a slot that a lane in Read plays (targets fx:<slot>:<param>, automation.ts parseFxTarget). */
  lanedParams(trackId: string, key: string): Set<string> {
    const out = new Set<string>(), pre = `fx:${key}:`;
    for (const l of this.autoLanes().values())
      if (l.node === trackId && l.read && l.pts.length && l.target.startsWith(pre))
        out.add(l.target.slice(pre.length).replace(/%2F/g, "/").replace(/%25/g, "%"));
    return out;
  }
  setFxState(trackId: string, key: string, plugin: string, state: string, params: (FxParamInfo & { v: number })[], message?: string, kept?: Record<string, number>, lanedThen?: Set<string>): boolean {
    if (this.shut(trackId)) return true;
    const m = this.fxSlot(trackId, key);
    if (!m || m.get("plugin") !== plugin) return true;
    // A drum kit keeps Togeda's state: only its parameters follow the plug-in.
    const kit = m.get("kit") === true;
    const fits = kit || state.length <= MAX_FX_STATE;
    const blob = kit ? ((m.get("state") as string) ?? null) : fits ? state : ((m.get("state") as string) ?? null);
    const info = fxInfo(params);
    const synced = syncParams(m, params, new Set([...this.lanedParams(trackId, key), ...(lanedThen ?? [])]), kept);
    if (!synced && m.get("state") === blob && JSON.stringify(m.get("info") ?? null) === JSON.stringify(info)) return fits;
    const was = m.get("state");
    m.set("state", blob);
    if (fits && m.get("sh") != null) m.set("sh", null);
    m.set("info", info);
    m.set("by", this.user);
    if (message && was !== blob) (this.doc as unknown as { setNextCommitMessage?: (x: string) => void }).setNextCommitMessage?.(message);
    this.doc.commit();
    return fits;
  }
  /**
   * The same, for settings already stored in the bucket under `hash`: only
   * the hash goes into the project, and an older inline blob is dropped.
   */
  setFxStateHash(trackId: string, key: string, plugin: string, hash: string, params: (FxParamInfo & { v: number })[], message?: string, kept?: Record<string, number>, lanedThen?: Set<string>) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m || m.get("plugin") !== plugin) return;
    const info = fxInfo(params);
    const synced = syncParams(m, params, new Set([...this.lanedParams(trackId, key), ...(lanedThen ?? [])]), kept);
    if (m.get("kit") === true) { if (synced || JSON.stringify(m.get("info") ?? null) !== JSON.stringify(info)) { m.set("info", info); this.doc.commit(); } return; }
    if (!synced && m.get("sh") === hash && JSON.stringify(m.get("info") ?? null) === JSON.stringify(info)) return;
    const changed = m.get("sh") !== hash;
    if (changed) m.set("sh", hash);
    if (m.get("state") != null) m.set("state", null);
    m.set("info", info);
    m.set("by", this.user);
    // Settings changed inside a plug-in's window (a patch, a preset) are a named edit: history and diff say so.
    if (message && changed) (this.doc as unknown as { setNextCommitMessage?: (x: string) => void }).setNextCommitMessage?.(message);
    this.doc.commit();
  }
  /** Moves a track before another one, or after the last one when `before` is null. */
  /**
   * Moves a track before another one (into that one's group), or to the end
   * at the top when `before` is null. A group can't go into itself.
   */
  moveTrack(id: string, before: string | null) {
    const node = this.trackNode(id);
    const lastId = this.tracks().filter((t) => !t.parent).at(-1)?.id;
    const target = before ? this.trackNode(before) : lastId && lastId !== id ? this.trackNode(lastId) : undefined;
    if (!node || !target || before === id || this.inside(before ?? "", id)) return;
    if (node.data.get("vca") === true && target.parent()) return; // a VCA stays at the top
    if (before) node.moveBefore(target); else node.moveAfter(target);
    this.doc.commit();
  }
  /** Moves a track into a group, as its last member (`group` null: out to the top, after its group). */
  moveIntoGroup(id: string, group: string | null) {
    const node = this.trackNode(id);
    if (!node || id === group || (group && this.inside(group, id)) || (group && node.data.get("vca") === true)) return;
    if (group) {
      const g = this.trackNode(group);
      if (!g || this.levelOf(g) + 1 + this.heightBelow(node) > Model.MAX_DEPTH) return; // too deep: it would drop out of the track list
      node.move(g, g.children()?.length ?? 0);
    }
    else { const p = node.parent(); if (!p) return; node.moveAfter(p); }
    this.doc.commit();
  }
  /** Whether track `id` is `group` or inside it, at any depth. */
  inside(id: string, group: string): boolean {
    for (let x: string | null | undefined = id, k = 0; x && k < 16; x = this.track(x)?.parent, k++) if (x === group) return true;
    return false;
  }
  /** The group's members, at any depth, in track order. */
  members(group: string): string[] {
    return this.tracks().filter((t) => t.id !== group && this.inside(t.id, group)).map((t) => t.id);
  }
  /**
   * Cmd+G on tracks: a group track where the first of them was, with them in
   * it in track order, in the first one's color. Returns its id. One undo step.
   */
  groupTracks(ids: string[], name = "Group", o: { closed?: boolean } = {}): string | null {
    const order = this.tracks().filter((t) => t.kind === "audio" && !t.vca && ids.includes(t.id));
    // Inside a group only one level: a member of a picked group goes along with it.
    const picked = order.filter((t) => !order.some((o) => o.id !== t.id && this.inside(t.id, o.id)));
    if (!picked.length) return null;
    const first = this.trackNode(picked[0].id)!;
    const parent = first.parent();
    // The new group takes the first one's level and the picked tracks go one below it, so none may end up past the supported depth.
    const at = this.levelOf(first);
    if (picked.some((t) => at + 1 + this.heightBelow(this.trackNode(t.id)!) > Model.MAX_DEPTH)) return null;
    const g = parent ? parent.createNode(first.index() ?? 0) : this.tree.createNode(undefined, first.index() ?? 0);
    g.data.set("id", g.id);
    for (const [k, v] of Object.entries({ kind: "audio", group: true, name, color: picked[0].color, volumeDb: 0, pan: 0, mute: false, ...(o.closed ? { closed: true } : {}) }))
      g.data.set(k, v as never);
    picked.forEach((t, i) => {
      const n = this.trackNode(t.id)!;
      n.move(g, i);
      if (n.data.get("out") === g.id) n.data.set("out", null);
    });
    this.doc.commit();
    return g.id;
  }
  /**
   * A VCA following the picked tracks (groups count, other VCAs don't),
   * after the last one at the top level. Returns its id. One undo step.
   */
  addVca(ids: string[], name = "VCA"): string | null {
    const picked = this.tracks().filter((t) => ids.includes(t.id) && !t.vca && t.kind === "audio");
    if (!picked.length) return null;
    let top = this.trackNode(picked.at(-1)!.id)!;
    for (let p = top.parent(), k = 0; p && k < 16; p = top.parent(), k++) top = p;
    const v = this.tree.createNode(undefined, (top.index() ?? 0) + 1);
    v.data.set("id", v.id);
    for (const [k, x] of Object.entries({ kind: "audio", vca: true, name, color: picked[0].color, volumeDb: 0, pan: 0, mute: false }))
      v.data.set(k, x as never);
    for (const t of picked) this.trackNode(t.id)!.data.set("vcaOf", v.id);
    this.doc.commit();
    return v.id;
  }
  /** Track `id` follows VCA `vca` (null: none). */
  setVca(id: string, vca: string | null) {
    const n = this.trackNode(id);
    if (!n || (vca && !this.track(vca)?.vca) || n.data.get("vca") === true) return;
    n.data.set("vcaOf", vca);
    this.doc.commit();
  }
  /** The tracks that follow VCA `id`. */
  vcaMembers(id: string): string[] { return this.tracks().filter((t) => t.vcaOf === id).map((t) => t.id); }

  // ----- Mix groups (Pro Tools): shared, in the doc's "mixGroups" map -----
  mixGroups(): MixGroup[] {
    const m = this.doc.getMap("mixGroups"), out: MixGroup[] = [];
    for (const [id, v] of m.entries()) {
      const g = v as { name?: unknown; color?: unknown; on?: unknown; deleted?: unknown } | null;
      if (!g || typeof g !== "object" || g.deleted) continue;
      out.push({ id, name: peer.or(peer.str, g.name, "Mix"), color: peer.or(peer.int, g.color, 0), on: g.on !== false });
    }
    return out.sort((a, b) => (a.id < b.id ? -1 : 1));
  }
  mixGroup(id: string | null | undefined): MixGroup | undefined { return id ? this.mixGroups().find((g) => g.id === id) : undefined; }
  /** A new mix group with these tracks in it (out of any other). Returns its id. One undo step. */
  addMixGroup(ids: string[], name: string): string | null {
    const picked = this.tracks().filter((t) => ids.includes(t.id));
    if (!picked.length) return null;
    const id = newId();
    this.doc.getMap("mixGroups").set(id, { name, color: picked[0].color, on: true });
    for (const t of picked) this.trackNode(t.id)!.data.set("mix", id);
    this.doc.commit();
    return id;
  }
  setMixGroup(id: string, fields: Partial<Pick<MixGroup, "name" | "on">>) {
    const m = this.doc.getMap("mixGroups"), g = this.mixGroup(id);
    if (!g) return;
    m.set(id, { name: g.name, color: g.color, on: g.on, ...fields });
    this.doc.commit();
  }
  /** Track `id` into mix group `group` (null: out of its group). */
  setMix(id: string, group: string | null) {
    const n = this.trackNode(id);
    if (!n || (group && !this.mixGroup(group))) return;
    n.data.set("mix", group);
    this.doc.commit();
  }
  /** Deletes a mix group; its tracks stay, in no group. One undo step. */
  deleteMixGroup(id: string) {
    const g = this.mixGroup(id);
    if (!g) return;
    this.doc.getMap("mixGroups").set(id, { name: g.name, color: g.color, on: g.on, deleted: true });
    for (const t of this.tracks()) if (t.mix === id) this.trackNode(t.id)!.data.set("mix", null);
    this.doc.commit();
  }
  /** The tracks in mix group `id`, in track order. */
  mixMembers(id: string): string[] { return this.tracks().filter((t) => t.mix === id).map((t) => t.id); }

  /** Ungroup: the members go where the group was, in order, and the group track is deleted. One undo step. */
  ungroup(id: string) {
    const g = this.trackNode(id);
    if (!g || g.data.get("group") !== true) return;
    let after = g;
    for (const n of [...(g.children() ?? [])]) {
      n.moveAfter(after);
      if (n.data.get("out") === id) n.data.set("out", null);
      after = n;
    }
    g.data.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  /**
   * Pro Tools' Duplicate Track: a copy right below, named "<name>.dup1", with
   * its clips (take lanes and Session clips too), plug-ins with their settings,
   * racks and macros, sends, Audio From and To, automation, volume, pan, mute
   * and color. One undo step. Null for a track that isn't an audio track.
   */
  duplicateTrack(id: string): string | null {
    const src = this.trackNode(id), t = this.tracks().find((x) => x.id === id);
    // A group track's or VCA's copy would have no tracks in it: not offered.
    if (!src || !t || t.group || t.vca) return null;
    const node = this.newNode();
    node.moveAfter(src);
    const nid = nodeKey(node), d = node.data, from = src.data;
    // Take lanes, plug-in slots and racks get new ids; what points at them follows.
    const ids = new Map<string, string>();
    const fresh = (old: string) => ids.get(old) ?? (ids.set(old, newId()), ids.get(old)!);
    const base = t.name.replace(/\.dup\d+$/, ""), names = new Set(this.tracks().map((x) => x.name));
    let n = 1;
    while (names.has(`${base}.dup${n}`)) n++;
    d.set("name", `${base}.dup${n}`);
    const copyMap = (to: LoroMap, m: LoroMap, key: (k: string) => string | null, value = (_k: string, v: unknown) => v) => {
      for (const k of m.keys()) {
        const v = m.get(k), nk = key(k);
        if (nk !== null && !(v instanceof LoroMap)) to.set(nk, value(k, v) as never);
      }
    };
    for (const k of from.keys()) {
      const v = from.get(k);
      if (k === "id" || k === "name" || k === "deleted") continue;
      if (k.startsWith("fx:")) {
        if (!(v instanceof LoroMap) || v.get("deleted")) continue;
        copyMap(d.setContainer(`fx:${fresh(k.slice(3))}`, new LoroMap()), v, (x) => x,
          (x, val) => x === "rack" && typeof val === "string" ? fresh(val) : val);
      } else if (k.startsWith("rack:")) {
        if (!(v instanceof LoroMap)) continue;
        // map:<n>:<slot>:<param>
        copyMap(d.setContainer(`rack:${fresh(k.slice(5))}`, new LoroMap()), v, (x) => {
          if (!x.startsWith("map:")) return x;
          const a = x.indexOf(":", 4), b = x.indexOf(":", a + 1);
          return a > 4 && b > a ? `${x.slice(0, a + 1)}${fresh(x.slice(a + 1, b))}${x.slice(b)}` : null;
        });
      } else if (k.startsWith("lane:")) d.set(`lane:${fresh(k.slice(5))}`, v as never);
      else if (k.startsWith("comp:")) d.set(k, (typeof v === "string" && v ? fresh(v) : v) as never); // "" plays no take there: it stays ""
      else if (k.startsWith("cmp:")) {
        const c = v as { lane?: unknown } | null;
        if (c && typeof c.lane === "string") d.set(`cmp:${newId()}`, { ...c, lane: c.lane ? fresh(c.lane) : "" } as never);
      } else if (!(v instanceof LoroMap)) d.set(k, v as never);
    }
    // Clips: arrangement and Session View alike, in their order (a later one plays over an earlier one).
    let ct = this.nextCt();
    const ctOf = (cid: string) => peer.or(peer.num, this.clip(cid)?.get("ct"), 0);
    for (const cid of [...this.clipMap.keys()].sort((a, b) => ctOf(a) - ctOf(b))) {
      const c = this.clip(cid);
      // Where it plays: a Delete Time counter (dt:<id>) stays with the source clip's id.
      const span = this.spanOf(cid);
      if (!c || c.get("deleted") || span?.t !== id) continue;
      const m = this.clipMap.setContainer(newId(), new LoroMap());
      copyMap(m, c, (x) => x, (x, val) => x === "span" ? { ...span, t: nid }
        : x === "lane" && typeof val === "string" ? fresh(val) : x === "ct" ? ct++ : val);
    }
    // Automation points.
    const pts = this.doc.getMap("autoPts");
    for (const l of this.autoLanes().values()) {
      if (l.node !== id) continue;
      for (const p of l.pts) pts.set(newId(), [autoRef(nid, l.target), p.tick, p.v, p.sub]);
    }
    this.doc.commit();
    return nid;
  }

  /**
   * What copyTracksFrom needs here before it writes: the audio files its
   * clips play (also each processed clip's original and steps) and the
   * plug-in settings it points at by hash, on the tracks and the returns
   * they send to. Read on the source model.
   */
  trackCopyNeeds(ids: string[]): { blobs: string[]; states: string[] } {
    const blobs = new Set<string>(), states = new Set<string>(), want = new Set(ids);
    for (const t of this.tracks()) {
      if (!want.has(t.id)) continue;
      for (const r of Object.keys(t.sends)) want.add(r);
      if (t.out) want.add(t.out);
    }
    for (const t of [...this.tracks(), ...this.returns()]) {
      if (!want.has(t.id)) continue;
      for (const s of t.fx) {
        if (s.stateHash) states.add(s.stateHash);
        if (s.was?.sh) states.add(s.was.sh);
        for (const x of s.offers ?? []) { if (x.sh) states.add(x.sh); if (x.b) blobs.add(x.b); }
        // A drum kit's sounds (sampler.ts): files of the project its state names, not clips (the song folder
        // writes them so the app can play the kit; Import Tracks brings them along).
        // (Read here, not through sampler.ts, so model.ts keeps no imports the tests that strip it can't follow.)
        if (s.kit && s.state) for (const m of new TextDecoder().decode(Uint8Array.from(atob(s.state), (c) => c.charCodeAt(0))).matchAll(/togeda-audio:([0-9a-f]{64})/g)) blobs.add(m[1]);
      }
    }
    for (const id of this.clipMap.keys()) {
      const c = this.clip(id), span = c?.get("span") as { t?: unknown } | undefined;
      if (!c || c.get("deleted") || typeof span?.t !== "string" || !want.has(span.t)) continue;
      const b = c.get("blob"), pv = readProc(c.get("pv"));
      if (typeof b === "string") blobs.add(b);
      for (const x of peer.or(peer.soundOffers, c.get("offers"), [])) if (x.b) blobs.add(x.b);
      if (pv) { blobs.add(pv.ob); for (const s of pv.steps) { blobs.add(s.b); if (s.sh) states.add(s.sh); } }
    }
    return { blobs: [...blobs], states: [...states] };
  }

  /**
   * Copies tracks from another song into this one (Bring Back Tracks from a
   * version, Import Tracks from another project, Save as New Project): each
   * as a new track with its clips (take lanes and Session clips too, or only
   * the pieces inside `range`), plug-ins with their settings, racks, sends,
   * automation, volume, pan, mute and color, as duplicateTrack copies them.
   *
   * Where it plays: Audio To a copied track follows the copy; a return keeps
   * its id when this song has it (a version of this project), else goes to
   * the return with the same name here, else a new return copied from the
   * source while there is room for one (MAX_RETURNS); a group comes too with
   * `groups`. Anything else plays to Main. Bars tracks keep their bar and
   * Time tracks their time when the two tempo maps differ.
   *
   * Commits in pieces below the relay's message cap; the caller makes it one
   * undo step, after the audio and plug-in settings are readable here
   * (trackCopyNeeds). Returns the new tracks, how many sends had no room,
   * and which new track and clip each source one became (for comments).
   */
  copyTracksFrom(src: Model, o: TrackCopyOpts): { tracks: string[]; lostSends: number; trackMap: Map<string, string>; clipMap: Map<string, string> } {
    let pending = 0;
    const grow = (n: number) => { pending += n; if (pending > IMPORT_COMMIT_BYTES) { this.doc.commit(); pending = 0; } };
    const sm = src.tempoMap(), dm = this.tempoMap(), sameMap = src.mapHash(sm) === this.mapHash(dm);
    const range = o.range ?? null, shift = o.shift ?? 0;
    const srcTracks = src.tracks(), byId = new Map(srcTracks.map((t) => [t.id, t]));
    const at = (tick: number, tb: Timebase) => Math.max(0, Math.round((sameMap || tb === "bars" ? tick : dm.tickAt(sm.frameAt(tick))) + shift));
    const fresh = new Map<string, string>(); // source fx, rack and lane ids -> new ones
    const freshId = (old: string) => fresh.get(old) ?? (fresh.set(old, newId()), fresh.get(old)!);
    const names = new Set(this.tracks().map((t) => t.name));
    const nameOf = (name: string) => {
      let n = names.has(name) && o.suffix ? `${name}${o.suffix}`.slice(0, 64) : name;
      for (let i = 2; names.has(n); i++) n = `${name.slice(0, 58)} ${i}`;
      names.add(n);
      return n;
    };
    // The node's own keys (not its clips and points), with fresh plug-in, rack and lane ids.
    const copyData = (to: LoroMap, from: LoroMap, tb: Timebase = "bars") => {
      const plain = (m: LoroMap, into: LoroMap, key: (k: string) => string | null, value = (_k: string, v: unknown) => v) => {
        for (const k of m.keys()) {
          const v = m.get(k), nk = key(k);
          if (nk !== null && !(v instanceof LoroMap)) into.set(nk, value(k, v) as never);
        }
      };
      for (const k of from.keys()) {
        const v = from.get(k);
        if (k === "id" || k === "name" || k === "deleted" || k === "protect" || k === "out" || k === "in" || k === "mix" || k === "vcaOf"
          || k.startsWith("send:")) continue;
        if (k.startsWith("fx:")) {
          if (!(v instanceof LoroMap) || v.get("deleted")) continue;
          plain(v, to.setContainer(`fx:${freshId(k.slice(3))}`, new LoroMap()), (x) => x,
            (x, val) => x === "rack" && typeof val === "string" ? freshId(val) : val);
          grow(400);
        } else if (k.startsWith("rack:")) {
          if (!(v instanceof LoroMap)) continue;
          plain(v, to.setContainer(`rack:${freshId(k.slice(5))}`, new LoroMap()), (x) => {
            if (!x.startsWith("map:")) return x;
            const a = x.indexOf(":", 4), b = x.indexOf(":", a + 1);
            return a > 4 && b > a ? `${x.slice(0, a + 1)}${freshId(x.slice(a + 1, b))}${x.slice(b)}` : null;
          });
          grow(200);
        } else if (k.startsWith("lane:")) to.set(`lane:${freshId(k.slice(5))}`, v as never);
        else if (k.startsWith("comp:")) to.set(k, (typeof v === "string" && v ? freshId(v) : v) as never); // "" plays no take there: it stays ""
        else if (k.startsWith("cmp:")) {
          const c = v as { lane?: unknown; s?: number; e?: number } | null;
          // The take copy's bounds move with the clips: the same timeline and timebase (at), the empty lane kept as it is.
          if (c && typeof c.lane === "string" && typeof c.s === "number" && typeof c.e === "number" && !range)
            to.set(`cmp:${newId()}`, { ...c, s: at(c.s, tb), e: at(c.e, tb), lane: c.lane ? freshId(c.lane) : "" } as never);
        } else if (!(v instanceof LoroMap)) to.set(k, v as never);
      }
    };
    const pointsMap = this.doc.getMap("autoPts"), srcLanes = src.autoLanes();
    const copyPoints = (from: string, to: string, tb: Timebase) => {
      for (const l of srcLanes.values()) {
        if (l.node !== from || !l.pts.length) continue;
        let pts: { tick: number; v: number; sub: number }[] = l.pts.map((p) => ({ tick: p.tick, v: p.v, sub: p.sub }));
        if (range) {
          // Inside the range, with the lane's value at both ends so it plays the same there.
          const inside = pts.filter((p) => p.tick > range[0] && p.tick < range[1]);
          pts = [{ tick: range[0], v: autoValueAt(l.pts, l.target, range[0]), sub: 0 }, ...inside,
            { tick: range[1], v: autoValueAt(l.pts, l.target, range[1]), sub: 0 }];
        }
        for (const p of pts) { pointsMap.set(newId(), [autoRef(to, l.target), at(p.tick, tb), p.v, p.sub]); grow(60); }
      }
    };
    // Returns: this song's by id (a version of it), by name, else a copy while there's room.
    const srcReturns = src.returns(), hereReturns = this.returns();
    const returnFor = new Map<string, string | null>();
    let room = MAX_RETURNS - hereReturns.length;
    const placeReturn = (rid: string): string | null => {
      if (returnFor.has(rid)) return returnFor.get(rid)!;
      const r = srcReturns.find((x) => x.id === rid);
      let to: string | null = null;
      if (r) {
        to = hereReturns.find((x) => x.id === rid)?.id ?? hereReturns.find((x) => x.name === r.name)?.id ?? null;
        const from = src.node(rid);
        if (!to && room > 0 && from) {
          room--;
          const node = this.newNode(), d = node.data;
          copyData(d, from.data);
          d.set("name", r.name);
          to = nodeKey(node);
          copyPoints(rid, to, "bars");
          grow(200);
        }
      }
      returnFor.set(rid, to);
      return to;
    };
    // Groups the copied tracks are in (with `groups`), outermost first.
    const wanted = o.ids.filter((id) => holdsClips(byId.get(id)));
    const groupIds: string[] = [];
    if (o.groups) {
      for (const id of wanted) {
        const chain: string[] = [];
        for (let p = byId.get(id)?.parent ?? null; p; p = byId.get(p)?.parent ?? null) chain.unshift(p);
        for (const g of chain) if (!groupIds.includes(g)) groupIds.push(g);
      }
    }
    const copied = new Map<string, string>(); // source track -> new one
    const made: { from: Track; node: LoroTreeNode }[] = [];
    let prev = o.after ? this.trackNode(o.after) : undefined;
    for (const sid of [...groupIds, ...wanted]) {
      const t = byId.get(sid), from = src.node(sid);
      if (!t || !from) continue;
      const node = this.newNode(), d = node.data;
      copyData(d, from.data, t.timebase);
      d.set("name", nameOf(t.name));
      const parent = t.parent ? copied.get(t.parent) : undefined;
      const pnode = parent ? this.trackNode(parent) : undefined;
      if (pnode) node.move(pnode, pnode.children()?.length ?? 0);
      else { if (prev) node.moveAfter(prev); prev = node; }
      copied.set(sid, nodeKey(node));
      made.push({ from: t, node });
      grow(300);
    }
    // Where each plays, now that every copy has its id.
    let lostSends = 0;
    for (const { from: t, node } of made) {
      const d = node.data;
      for (const [rid, send] of Object.entries(t.sends)) {
        const to = placeReturn(rid);
        if (to) d.set(`send:${to}`, send); else lostSends++;
      }
      const route = (id: string | null) => {
        if (!id) return null;
        if (id === MAIN_OUT) return MAIN_OUT;
        if (copied.has(id)) return copied.get(id)!;
        if (srcReturns.some((r) => r.id === id)) return placeReturn(id);
        return null;
      };
      const out = route(t.out), input = t.input && copied.has(t.input) ? copied.get(t.input)! : t.input === "mic" || t.input?.startsWith("hw:") ? t.input : null; // the mic or an interface pair (inputs.ts; not imported: tests strip model.ts alone)
      if (out) d.set("out", out);
      if (input) d.set("in", input);
      // A mix group or VCA this song has (a version of it) is kept.
      if (t.mix && this.mixGroup(t.mix)) d.set("mix", t.mix);
      if (t.vcaOf && this.tracks().some((x) => x.id === t.vcaOf && x.vca)) d.set("vcaOf", t.vcaOf);
    }
    // Clips, in their order (a later one plays over an earlier one).
    let ct = this.nextCt();
    const ctOf = (cid: string) => peer.or(peer.num, src.clip(cid)?.get("ct"), 0);
    const cut = range ? new Map(src.rangePieces(wanted, range[0], range[1]).map((c) => [c.id, c])) : null;
    const clipsMade = new Map<string, string>();
    for (const cid of [...src.clipMap.keys()].sort((a, b) => ctOf(a) - ctOf(b))) {
      const c = src.clip(cid);
      // Where it plays: Delete Time and Insert Silence counters (dt:<id>) stay with the source's ids.
      const span = src.spanOf(cid);
      const nt = span && copied.get(span.t);
      if (!c || c.get("deleted") || !span || !nt) continue;
      const piece = cut ? cut.get(cid) : null;
      if (cut && !piece) continue; // outside the range, or a take lane's or Session View's
      const tb = byId.get(span.t)?.timebase ?? "bars", nid = newId();
      clipsMade.set(cid, nid);
      const m = this.clipMap.setContainer(nid, new LoroMap());
      for (const k of c.keys()) {
        const v = c.get(k);
        if (v instanceof LoroMap || k === "tf" || k === "lg") continue;
        m.set(k, (k === "span" ? { ...(piece?.span ?? span), t: nt, s: at((piece?.span ?? span).s, tb) }
          : k === "lane" && typeof v === "string" ? freshId(v) : k === "ct" ? ct++ : v) as never);
      }
      if (piece) { m.set("fades", piece.fades as never); m.set("xf", piece.xf as never); }
      grow(400);
    }
    for (const { from: t, node } of made) copyPoints(t.id, nodeKey(node), t.timebase);
    // The files list: the audio comes with its names.
    const blobs = new Set<string>();
    for (const c of src.clips()) if (c.blob && copied.has(c.span.t)) blobs.add(c.blob);
    for (const f of src.files()) if (!f.deleted && blobs.has(f.hash)) { this.addFile(f.hash, f.name, f.frames, null, false); grow(120); }
    this.doc.commit();
    return { tracks: made.filter((x) => holdsClips(x.from)).map((x) => nodeKey(x.node)), lostSends, trackMap: copied, clipMap: clipsMade };
  }
  /**
   * A project made with Save as New Project takes the song's time from the
   * one it came from before its tracks come in: tempo, signature and their
   * changes, sample rate, start timecode, and the markers (those in `range`
   * with one). Its empty starter tracks make way. Doesn't commit.
   */
  startFrom(src: Model, range: [number, number] | null) {
    for (const k of ["bpm", "sig", "rate", "startTc"]) {
      const v = src.meta.get(k);
      if (v !== undefined) this.meta.set(k, v as never);
    }
    for (const name of ["tempo", "sigs"]) {
      const to = this.doc.getMap(name), from = src.doc.getMap(name);
      for (const k of [...to.keys()]) to.delete(k);
      for (const k of from.keys()) { const v = from.get(k); if (!(v instanceof LoroMap)) to.set(k, v as never); }
    }
    for (const m of src.markers()) if (!range || (m.tick >= range[0] && m.tick < range[1])) this.putMarker(newId(), m.tick, m.name);
    const used = new Set(this.clips().map((c) => c.span.t));
    for (const t of this.tracks()) if (!used.has(t.id) && !t.group && !t.vca) this.trackNode(t.id)?.data.set("deleted", { by: this.user, at: Date.now() });
  }
  deleteTrack(id: string) {
    if (this.shut(id)) return;
    const node = this.trackNode(id);
    if (!node) return;
    node.data.set("deleted", { by: this.user, at: Date.now() }); // soft (CD-24)
    this.doc.commit();
  }
  addLane(trackId: string, lane: Omit<Lane, "id" | "n">, commit = true): string {
    if (this.shut(trackId)) return "";
    const node = this.trackNode(trackId);
    const id = newId();
    if (!node) return id;
    const n = Math.max(0, ...this.tracks().find((t) => t.id === trackId)!.lanes.map((l) => l.n + 1));
    node.data.set(`lane:${id}`, { ...lane, n });
    if (commit) this.doc.commit();
    return id;
  }
  /**
   * Pro Tools' Copy Selection to Target Playlist: lane `laneId` plays from
   * `s` to `e` on the main track, over what played there. Copies it now
   * covers whole are dropped, so the track's data doesn't grow with each try.
   */
  copyToMain(trackId: string, s: number, e: number, laneId: string, commit = true) {
    if (this.shut(trackId)) return;
    const node = this.trackNode(trackId), t = this.track(trackId);
    if (!node || !t || !(e > s)) return;
    for (const c of t.comps) if (c.s >= s && c.e <= e) node.data.delete(`cmp:${c.id}`);
    node.data.set(`cmp:${newId()}`, { s: Math.max(0, Math.round(s)), e: Math.round(e), lane: laneId, at: this.compAt(node.data) });
    // The copy replaces what the track played there, its own clips too (copies a take edit kept), as Pro Tools' main playlist.
    if (laneId) { const work = this.workingClips(); this.indexWork(work, new Set()); this.clearSpan(trackId, null, s, e, new Set(), work); }
    if (commit) this.doc.commit();
  }

  /**
   * Before a take changes (moved, trimmed, faded, deleted, or another take put
   * there): where the comp plays `lane` between s and e, that audio becomes
   * the track's own clips, and no take plays there any more, so the comp
   * sounds the same (Pro Tools' main playlist holds copies). No commit.
   */
  keepComp(track: string, lane: string, s: number, e: number): { s: number; e: number }[] {
    const t = this.track(track), node = this.trackNode(track);
    if (!t || !node || !(e > s)) return [];
    const used = this.compPlan(t).filter((p) => p.lane === lane && p.e > s && p.s < e).map((p) => ({ s: Math.max(p.s, s), e: Math.min(p.e, e) }));
    for (const u of this.copyUsed(track, lane, used)) node.data.set(`cmp:${newId()}`, { s: Math.round(u.s), e: Math.round(u.e), lane: "", at: this.compAt(node.data) });
    return used;
  }
  /** The track's own copies of a lane's audio in these ranges (fades off: the comp had none there). */
  private copyUsed(track: string, lane: string, used: { s: number; e: number }[]): { s: number; e: number }[] {
    const kept: { s: number; e: number }[] = [];
    for (const u of used) {
      for (const c of this.lane(track, lane).touching(u.s, u.e)) {
        const c0 = c.span.s, a = Math.max(c0, u.s), b = Math.min(c0 + this.lengthTicks(c), u.e);
        if (!(b > a)) continue;
        const from = this.ticksToSrc(c, a - c0), to = this.ticksToSrc(c, b - c0);
        const id = this.addClip({ track, tick: a, blob: c.blob, frames: to - from, name: c.name, offset: c.span.o + from, lane: null, ch: c.ch }, false);
        this.copySound(id, { ...c, fades: null });
        kept.push({ s: a, e: b });
      }
    }
    return kept;
  }
  /** Before these clips change: the takes among them keep the comp as it sounds (keepComp). No commit. */
  private keepTakes(ids: Iterable<string>) {
    for (const id of ids) {
      const c = this.clipById(id);
      if (c?.lane) this.keepComp(c.span.t, c.lane, c.span.s, this.clipEnd(c));
    }
  }
  /** No take plays between s and e: what the track has there of its own plays alone (a take dropped onto it). No commit. */
  silenceTakes(track: string, s: number, e: number) {
    const node = this.trackNode(track), t = this.track(track);
    if (node && t?.lanes.length && e > s) node.data.set(`cmp:${newId()}`, { s: Math.round(s), e: Math.round(e), lane: "", at: this.compAt(node.data) });
  }
  /** A new copy's time: after every copy the track has, so two in the same millisecond keep their order (ties go by random id). */
  private compAt(data: LoroMap): number {
    let at = Date.now();
    for (const k of data.keys()) if (k.startsWith("cmp:")) { const v = data.get(k) as { at?: unknown } | null; if (typeof v?.at === "number" && v.at >= at) at = v.at + 1; }
    return at;
  }

  addClip(c: { track: string; tick: number; blob: string | null; frames: number; name: string;
    offset?: number; lane?: string | null; ch?: number | null }, commit = true): string {
    const id = newId();
    if (this.shut(c.track)) return id; // no clip: the track is protected
    const m = this.clipMap.setContainer(id, new LoroMap());
    m.set("kind", "audio");
    m.set("span", { t: c.track, s: Math.round(c.tick), o: c.offset ?? 0, n: c.frames } satisfies Span);
    m.set("name", c.name);
    m.set("blob", c.blob);
    if (c.ch != null) m.set("ch", c.ch);
    if (c.lane) m.set("lane", c.lane);
    m.set("gainDb", 0);
    m.set("ct", this.nextCt());
    m.set("deleted", null);
    if (commit) this.doc.commit();
    return id;
  }

  // ---------- MIDI (piano roll stage 1, Leo 2026-11-28) ----------

  /** A new MIDI track: an audio track marked `midi`, at the end or after `after`. */
  addMidiTrack(name: string, color?: number, after?: string | null): string {
    const id = this.addTrack(name, color, after);
    this.trackNode(id)?.data.set("midi", true);
    this.doc.commit();
    return id;
  }
  /** A track's role (pick 60), or none. */
  setTrackRole(id: string, role: TrackRole | null) {
    const d = this.trackNode(id)?.data;
    if (!d) return;
    if (role) d.set("role", role); else if (d.get("role") !== undefined) d.delete("role");
    this.doc.commit();
  }
  /** Source frames per tick of a MIDI clip (its steady MIDI_BPM source). */
  midiFramesPerTick(): number { return (60 / MIDI_BPM / PPQ) * this.rate(); }
  /** An empty MIDI clip on a MIDI track from tick to tick + ticks (or one with notes, for agents and paste). */
  addMidiClip(c: { track: string; tick: number; ticks: number; name?: string; notes?: Omit<Note, "id">[]; lane?: string | null }, commit = true): string | null {
    const t = this.track(c.track);
    if (!t?.midi || !holdsClips(t) || this.shut(c.track) || !(c.ticks > 0)) return null;
    const id = this.addClip({ track: c.track, tick: c.tick, blob: null, frames: Math.round(c.ticks * this.midiFramesPerTick()), name: c.name ?? "MIDI", lane: c.lane }, false);
    const m = this.clip(id);
    if (!m) return null;
    m.set("midi", true);
    m.set("warp", warpValue(MIDI_WARP));
    m.set("wb", MIDI_BPM);
    for (const n of (c.notes ?? []).slice(0, NOTES_PER_CLIP_MAX)) {
      const note = readNote(newId(), [n.p, n.t, n.d, n.v]);
      if (note) m.set(`n:${note.id}`, [note.p, note.t, note.d, note.v]);
    }
    if (commit) this.doc.commit();
    return id;
  }
  /**
   * Note edits on one MIDI clip, written together (one commit; the caller's
   * undo.step makes them one step): `put` adds a note (no id) or changes one,
   * `remove` takes notes out. Ticks are the clip's source ticks. Returns the
   * ids put, in order, or null when the clip can't change.
   */
  editNotes(clipId: string, edit: { put?: (Partial<Note> & Pick<Note, "p" | "t" | "d" | "v">)[]; remove?: string[] }, commit = true, by: "person" | "agent" = "person", mirror = true): string[] | null {
    // An alias group's notes are its lead's (readClips): the edit goes there first, then to every copy.
    if (mirror && this.clipById(clipId)?.alias) {
      if (by === "agent" && this.clipById(clipId)?.nl) { this.lockedOut = this.clipById(clipId)!.notes!.length || 1; return null; }
      clipId = this.aliasLead(clipId);
    }
    const c = this.clipById(clipId), m = this.clip(clipId);
    this.lockedOut = 0;
    // Notes are edited only on a MIDI track (a MIDI clip left on an audio track from before moves to one first).
    if (!c?.notes || !m || !this.free([clipId]).length || !this.track(c.span.t)?.midi) return null;
    // Locked for agents (pick 15): an agent's edit leaves those notes as they are.
    if (by === "agent" && c.nl) { this.lockedOut = c.notes.length || 1; return null; }
    // Read before writing: every unsaved write makes clips() read the changed clips again.
    const peers = mirror && c.alias ? this.aliasesOf(clipId).filter((x) => !this.shut(this.clipById(x)!.span.t)) : [];
    const had = new Map(c.notes.map((n) => [n.id, n]));
    const held = (id: string | undefined) => by === "agent" && !!id && !!had.get(id)?.lk && ++this.lockedOut > 0;
    for (const id of edit.remove ?? []) if (m.get(`n:${id}`) !== undefined && !held(id)) m.delete(`n:${id}`);
    const ids: string[] = [];
    let count = c.notes.length;
    for (const n of edit.put ?? []) {
      if (held(n.id)) continue;
      const id = n.id ?? newId();
      const note = readNote(id, [n.p, Math.max(0, n.t), n.d, n.v]);
      if (!note) continue;
      if (m.get(`n:${id}`) === undefined && ++count > NOTES_PER_CLIP_MAX) break;
      // A lock, chance and velocity range stay with a note through edits that don't give them.
      const was = had.get(id);
      m.set(`n:${id}`, noteValue({ ...note, lk: n.lk ?? was?.lk, c: "c" in n ? n.c : was?.c, r: "r" in n ? n.r : was?.r, off: "off" in n ? n.off : was?.off, op: "op" in n ? n.op : was?.op }));
      ids.push(id);
    }
    // Clip Aliases (pick 69, Bitwig's): the same edit on every linked copy, the notes under the same ids.
    // The values are copied as stored (no read back per copy): an edit through 10 aliases of a full clip stays quick.
    if (peers.length) {
      const written = ids.map((id) => [`n:${id}`, m.get(`n:${id}`)] as const);
      const removed = (edit.remove ?? []).filter((id) => m.get(`n:${id}`) === undefined).map((id) => `n:${id}`);
      for (const peer of peers) {
        const pm = this.clip(peer);
        if (!pm) continue;
        for (const k of removed) if (pm.get(k) !== undefined) pm.delete(k);
        for (const [k, v] of written) pm.set(k, v as never);
      }
    }
    if (commit) this.doc.commit();
    return ids;
  }
  /** The other clips linked to this one as aliases (pick 69). */
  aliasesOf(clipId: string): string[] {
    const c = this.clipById(clipId);
    return c?.alias ? this.clips().filter((x) => x.id !== clipId && x.alias === c.alias).map((x) => x.id) : [];
  }
  /** Links MIDI clips as aliases (no commit): every one plays the first one's notes and loop from now on. */
  linkAliases(ids: string[]) {
    const picked = ids.map((id) => this.clipById(id)).filter((c): c is Clip => !!c?.notes && !this.shut(c.span.t));
    if (picked.length < 2) return;
    // Groups already among them join whole: their other clips follow too (else they'd keep the old notes).
    const groups = new Set(picked.map((c) => c.alias).filter(Boolean));
    const list = [...picked, ...this.clips().filter((c) => c.alias && groups.has(c.alias) && !picked.includes(c) && !this.shut(c.span.t))];
    const group = picked.find((c) => c.alias)?.alias ?? newId(), first = picked[0];
    // Clips already in the group that already play the first one's notes need no rewrite (a big group took a second).
    const lead = first.alias === group ? first : null;
    for (const c of list) {
      const m = this.clip(c.id)!;
      if (c.alias !== group) m.set("alias", group);
      if (c === first || (lead && c.alias === group)) continue;
      for (const n of c.notes!) m.delete(`n:${n.id}`);
      for (const n of first.notes!) m.set(`n:${n.id}`, noteValue(n));
      if (first.ml) m.set("ml", first.ml); else if (m.get("ml") !== undefined) m.delete("ml");
    }
  }
  /** Unlinks clips from their aliases (no commit): each keeps its notes. */
  unlinkAliases(ids: string[]) {
    for (const id of ids) {
      const m = this.clip(id), shown = this.clipById(id);
      if (!m || m.get("alias") === undefined || !shown?.notes) continue;
      // It keeps the notes it played (the lead's), whatever its own stored copy says.
      const want = new Set(shown.notes.map((n) => n.id));
      for (const k of [...m.keys()]) if (k.startsWith("n:") && !want.has(k.slice(2))) m.delete(k);
      for (const n of shown.notes) m.set(`n:${n.id}`, noteValue(n));
      if (shown.ml) m.set("ml", shown.ml); else if (m.get("ml") !== undefined) m.delete("ml");
      m.delete("alias");
    }
  }
  /** Notes an agent's last editNotes left alone because they're locked. */
  lockedOut = 0;
  /** Locks notes for agents, or unlocks them (no commit). */
  lockNotes(clipId: string, ids: string[], on: boolean) {
    const c = this.clipById(clipId);
    if (!c?.notes) return;
    const want = new Set(ids);
    this.editNotes(clipId, { put: c.notes.filter((n) => want.has(n.id) && !!n.lk !== on).map((n) => ({ ...n, lk: on })) }, false);
  }
  /** Lock for Agents on a whole MIDI clip (no commit). */
  lockClipNotes(clipId: string, on: boolean) {
    const m = this.clip(clipId);
    if (!m || m.get("midi") !== true || !this.free([clipId]).length) return;
    if (on) m.set("nl", true); else if (m.get("nl") !== undefined) m.delete("nl");
  }
  /** Keeps take `i` of `t`: the clip's notes that start in [s, e) give way to the take's (no commit). */
  keepTake(t: Takes, i: number): string[] | null {
    const c = this.clipById(t.clip);
    if (!c?.notes || !t.list[i]) return null;
    const was = c.notes.filter((n) => n.t >= t.s && n.t < t.e && !n.lk);
    const out = this.editNotes(c.id, { remove: was.map((n) => n.id), put: takeNotes(t, i).map(({ id: _, ...n }) => n as Note) }, false);
    return out;
  }
  /** A MIDI clip's loop (source ticks), or null for none. */
  setMidiLoop(clipId: string, loop: [number, number] | null, commit = true) {
    const m = this.clip(clipId);
    if (!m || m.get("midi") !== true || !this.free([clipId]).length) return;
    for (const id of [clipId, ...this.aliasesOf(clipId)]) {
      const x = this.clip(id);
      if (!x) continue;
      if (loop && loop[1] > 0) x.set("ml", [Math.max(0, loop[0]), loop[1]]);
      else if (x.get("ml") !== undefined) x.delete("ml");
    }
    if (commit) this.doc.commit();
  }
  /**
   * A controller lane's points on a MIDI clip (pick 2, ccLanes.ts), or null to remove the lane; every alias of
   * the clip too, as the notes. Points in source ticks, values 0..1. No commit when commit is false.
   */
  setClipCC(clipId: string, lane: string, pts: CcPt[] | null, commit = true) {
    if (!isCcLane(lane)) return;
    const lead = this.clipById(clipId)?.alias ? this.aliasLead(clipId) : clipId;
    const c = this.clipById(lead), m = this.clip(lead);
    if (!c?.notes || !m || !this.free([lead]).length || !this.track(c.span.t)?.midi) return;
    const clean = pts ? readCcPts(pts.slice(0, CC_POINTS_MAX)) : null;
    for (const id of [lead, ...this.aliasesOf(lead)]) {
      const x = this.clip(id);
      if (!x) continue;
      if (clean) x.set(`cc:${lane}`, clean);
      else if (x.get(`cc:${lane}`) !== undefined) x.delete(`cc:${lane}`);
    }
    if (commit) this.doc.commit();
  }
  /** Where a MIDI clip's source tick sits on the timeline (ticks), and back. */
  midiTickOnTimeline(c: Clip, srcTick: number): number { return c.span.s + srcTick - c.span.o / this.midiFramesPerTick(); }
  midiSourceTick(c: Clip, tick: number): number { return tick - c.span.s + c.span.o / this.midiFramesPerTick(); }

  /** A copy or a cut piece keeps how the clip sounds: gain, fades, warp and its markers. */
  private copySound(id: string, src: Clip) {
    const m = this.clip(id);
    if (!m) return;
    m.set("gainDb", src.gainDb);
    if (src.gp.length) m.set("gp", src.gp);
    if (src.pv) m.set("pv", src.pv);
    if (src.fades) m.set("fades", src.fades);
    if (src.fades && src.xf !== null) m.set("xf", src.xf);
    if (src.fades && src.xf !== null && src.xs) m.set("xs", src.xs);
    if (src.warp) m.set("warp", warpValue(src.warp));
    if (src.wb) m.set("wb", src.wb);
    for (const w of src.wm) m.set(`wm:${w.f}`, w.b);
    if (src.spot) m.set("spot", true);
    if (src.mute) m.set("mute", true);
    if (src.color !== undefined) m.set("color", src.color);
    if (src.notes) {
      m.set("midi", true);
      for (const n of src.notes) m.set(`n:${n.id}`, noteValue(n));
      if (src.ml) m.set("ml", src.ml);
      if (src.nl) m.set("nl", true);
      if (src.alias) m.set("alias", src.alias); // a copy or a piece of an alias stays linked
      for (const [lane, pts] of Object.entries(src.cc ?? {})) m.set(`cc:${lane}`, pts);
    }
  }

  /**
   * Warp on or off, its settings and the Seg. BPM, as one undo step. A new
   * Seg. BPM scales every marker's beat with it, so the whole clip gets
   * faster or slower (Live's ÷2 and ×2).
   */
  setWarp(id: string, warp: Warp, wb: number | null) {
    if (!this.free([id]).length) return;
    this.keepTakes([id]);
    const m = this.clip(id);
    if (!m) return;
    m.set("warp", warpValue(warp));
    if (wb !== null) {
      const old = peer.or(peer.bpm, m.get("wb"), null), next = Math.min(999, Math.max(20, wb));
      if (old) for (const w of markersOf(m)) m.set(`wm:${w.f}`, (w.b * next) / old);
      m.set("wb", next);
    }
    this.doc.commit();
  }

  /**
   * A warped clip with new markers (add, move, delete, straighten): the
   * clip's start and end keep their beats, so the audio slides under them
   * as in Live; `srcFrames` (the file's length) keeps the end inside the
   * file. For a drag's preview and for setWarpMarkers.
   */
  warpEdit<C extends Warpable & { span: Span }>(c: C, next: readonly WarpMarker[], srcFrames?: number): C {
    const old = this.warpMap(c);
    if (!old) return c;
    const wm = [...next].sort((a, b) => a.f - b.f).slice(0, MAX_MARKERS);
    const map = new WarpMap(wm, c.wb!, this.rate());
    const b0 = old.beat(c.span.o), b1 = old.beat(c.span.o + c.span.n);
    let s = c.span.s, o = Math.round(map.frame(b0));
    if (o < 0) { s += Math.round((map.beat(0) - b0) * PPQ); o = 0; } // no audio before sample 0 (PUX-65)
    let end = Math.round(map.frame(b1));
    if (srcFrames !== undefined) end = Math.min(end, srcFrames);
    return { ...c, wm, span: { ...c.span, s, o, n: Math.max(1, end - o) } };
  }

  /**
   * Replaces a warped clip's markers (see warpEdit), as one undo step. Only
   * the keys that change are written, so two people editing different
   * markers both keep theirs.
   */
  setWarpMarkers(id: string, next: readonly WarpMarker[], srcFrames?: number) {
    if (!this.free([id]).length) return;
    this.keepTakes([id]);
    const c = this.clipById(id), m = this.clip(id);
    if (!c || !m || !isWarped(c)) return;
    const e = this.warpEdit(c, next, srcFrames);
    const keep = new Map(e.wm.map((w) => [`wm:${w.f}`, w.b]));
    for (const k of m.keys()) if (k.startsWith("wm:") && !keep.has(k)) m.delete(k);
    for (const [k, b] of keep) if (m.get(k) !== b) m.set(k, b);
    m.set("span", this.stored(id, e.span));
    this.doc.commit();
  }

  /**
   * Moves (or, with copy, duplicates) clips to new spans, and trims or splits
   * my clips underneath, as Live does (PUX-71). One commit.
   */
  /** `lane` on a move: a take dragged to another lane, or onto the track itself (null). */
  placeClips(moves: { id: string; span: Span; lane?: string | null }[], copy = false): string[] {
    moves = moves.filter((m) => (copy || this.free([m.id]).length) && !this.shut(m.span.t) && this.fitsAt(m.id, m.span.t, copy));
    // Reads the song as it was (the tempo map, clip lengths) while it writes: none of it changes here.
    return this.reading(() => this.placeNow(moves, copy));
  }
  private placeNow(moves: { id: string; span: Span; lane?: string | null }[], copy: boolean): string[] {
    if (!copy) this.keepTakes(moves.map((m) => m.id)); // a take moved: the comp keeps what it played from it
    // Every unsaved write makes clips() read the doc again, so a mass edit
    // reads it once and keeps its own list (`work`) up to date as it writes:
    // 100 clips moved among 2,000 took 13 s (2026-10-29 undo audit).
    const work = this.workingClips();
    const moving = new Set(moves.map((x) => x.id));
    const placed: string[] = [];
    for (const mv of moves) {
      const src = work.get(mv.id);
      if (!src) continue;
      let id = mv.id;
      const lane = mv.lane !== undefined ? mv.lane : src.lane;
      if (copy) {
        id = this.addClip({ track: mv.span.t, tick: mv.span.s, blob: src.blob, frames: mv.span.n, name: src.name,
          offset: mv.span.o, lane, ch: src.ch }, false);
        this.copySound(id, src);
        work.set(id, { ...src, id, lane, span: { ...mv.span }, lg: undefined });
      } else {
        const m = this.clip(id)!;
        m.set("span", this.stored(id, mv.span));
        if (lane !== src.lane) { if (lane) m.set("lane", lane); else m.delete("lane"); }
        m.set("ct", this.nextCt()); // the dropped clip plays on top
        // A repeat moved on its own leaves its loop; moved with the clip it repeats, it stays in it.
        const leaves = !!src.lg && !moving.has(src.lg);
        if (leaves) m.delete("lg");
        work.set(id, { ...src, lane, span: { ...mv.span }, ...(leaves ? { lg: undefined } : {}) });
      }
      placed.push(id);
    }
    const keep = new Set(placed);
    this.indexWork(work, keep);
    for (const id of placed) this.clearUnder(id, keep, work);
    this.doc.commit();
    return placed;
  }

  /** The clips by id, for an edit that writes many of them (see placeClips). */
  private workingClips(): Map<string, Clip> { return new Map(this.clips().map((c) => [c.id, c])); }
  /**
   * The working clips by lane, sorted by start, for an edit that clears under
   * many clips at once (placeClips, pasteClips): each clear asks only its
   * lane's clips near it, not every clip (Select All and nudge was quadratic).
   * Built before the clears write, leaving out `keep` (the placed clips);
   * a clear only shortens or removes the clips it finds, and the pieces it
   * splits off are listed in `extra`. `rank` keeps the clears in creation
   * order, as the walk over all of them went.
   */
  private workLanes = new WeakMap<Map<string, Clip>, { lanes: Map<string, Sorted<Clip>>; extra: Map<string, Clip[]>; rank: Map<string, number> }>();
  private indexWork(work: Map<string, Clip>, keep: Set<string>) {
    const by = new Map<string, Clip[]>(), rank = new Map<string, number>();
    for (const c of work.values()) {
      rank.set(c.id, rank.size);
      if (keep.has(c.id)) continue;
      const k = Model.laneKey(c.span.t, c.lane), l = by.get(k);
      if (l) l.push(c); else by.set(k, [c]);
    }
    const map = this.tempoMap(), lanes = new Map<string, Sorted<Clip>>();
    for (const [k, l] of by) lanes.set(k, new Sorted(l, (c) => c.span.s, (c) => this.clipEnd(c, map)));
    this.workLanes.set(work, { lanes, extra: new Map(), rank });
  }

  /** Trims, splits or removes clips in the same lane under clip `id`. */
  private clearUnder(id: string, keep: Set<string>, work = this.workingClips()) {
    const top = work.get(id);
    if (top) this.clearSpan(top.span.t, top.lane, top.span.s, top.span.s + this.lengthTicks(top), keep, work);
  }

  /**
   * Trims, splits or removes the clips in one lane of a track between ticks
   * s0 and s1, and writes the same into `work` when the caller keeps one.
   */
  private clearSpan(track: string, lane: string | null, s0: number, s1: number, keep: Set<string> = new Set(), work = this.workingClips()) {
    const idx = this.workLanes.get(work), key = Model.laneKey(track, lane);
    let list: Clip[];
    if (idx) { // only this lane's clips that reached here before the edit, as they are now, and the pieces split off
      const at = new Set<Clip>();
      for (const c of [...(idx.lanes.get(key)?.touching(s0, s1) ?? []), ...(idx.extra.get(key) ?? [])]) { const now = work.get(c.id); if (now) at.add(now); }
      list = [...at].sort((a, b) => idx.rank.get(a.id)! - idx.rank.get(b.id)!);
    } else list = [...work.values()];
    for (const c of list) {
      if (keep.has(c.id) || c.span.t !== track || c.lane !== lane) continue;
      const c0 = c.span.s, c1 = c.span.s + this.lengthTicks(c);
      if (c1 <= s0 || c0 >= s1) continue;
      const m = this.clip(c.id)!;
      const span = (to: Span) => { m.set("span", this.stored(c.id, to)); work.set(c.id, { ...c, span: to }); };
      if (c0 >= s0 && c1 <= s1) {
        m.set("deleted", { by: this.user, at: Date.now() });
        work.delete(c.id);
      } else if (c0 < s0 && c1 > s1) { // the new clip lands in the middle: split
        const headFrames = this.ticksToSrc(c, s0 - c0);
        const tailOffset = this.ticksToSrc(c, s1 - c0);
        span({ ...c.span, n: headFrames });
        const tail = this.addClip({ track: c.span.t, tick: s1, blob: c.blob, frames: c.span.n - tailOffset,
          name: c.name, offset: c.span.o + tailOffset, lane: c.lane, ch: c.ch }, false);
        this.copySound(tail, { ...c, fades: null });
        const piece = { ...c, id: tail, span: { t: c.span.t, s: s1, o: c.span.o + tailOffset, n: c.span.n - tailOffset }, fades: null, lg: undefined };
        work.set(tail, piece);
        if (idx) { idx.rank.set(tail, idx.rank.size); idx.extra.set(key, [...(idx.extra.get(key) ?? []), piece]); }
      } else if (c0 < s0) { // overlaps the start: trim the end
        span({ ...c.span, n: this.ticksToSrc(c, s0 - c0) });
      } else { // overlaps the end: trim the start
        const cut = this.ticksToSrc(c, s1 - c0);
        span({ ...c.span, s: s1, o: c.span.o + cut, n: c.span.n - cut });
      }
    }
  }

  setSpan(id: string, span: Span, commit = true) {
    if (!this.free([id]).length || this.shut(span.t)) return;
    const c = this.clipById(id);
    if (c && span.t !== c.span.t && !fitsTrack(c, this.track(span.t))) return; // MIDI and audio stay apart
    this.keepTakes([id]);
    this.clip(id)?.set("span", this.stored(id, span));
    if (commit) this.doc.commit();
  }
  setClip(id: string, fields: { gainDb?: number; name?: string; fades?: Fades; gp?: GainPt[] }) {
    if (!this.free([id]).length) return;
    if (Object.keys(fields).some((k) => k !== "name")) this.keepTakes([id]); // a take's sound changes
    const m = this.clip(id);
    if (!m) return;
    for (const [k, v] of Object.entries(fields)) m.set(k, v as never);
    this.doc.commit();
  }

  /** Clip Mute and clip color on several clips, one undo step. A color of null: the track's again. */
  setClipLook(ids: string[], look: { mute?: boolean; color?: number | null; lock?: boolean }) {
    ids = this.free(ids);
    for (const id of ids) {
      const m = this.clip(id);
      if (!m) continue;
      if (look.mute !== undefined) { if (look.mute) m.set("mute", true); else m.delete("mute"); }
      if (look.lock !== undefined) { if (look.lock) m.set("lock", true); else m.delete("lock"); }
      if (look.color !== undefined) { if (look.color === null) m.delete("color"); else m.set("color", look.color); }
    }
    this.doc.commit();
  }

  /**
   * Reverse: the clip plays `blob`, its audio backwards, from frame `o` for
   * as long as before. Fades swap ends, the gain line and warp markers come
   * mirrored (`gp`, `wm`, in the new file's frames), a crossfade into it is
   * dropped. One undo step.
   */
  reverseClip(id: string, blob: string, o: number, gp: GainPt[], wm: WarpMarker[]) {
    if (!this.free([id]).length) return;
    const m = this.clip(id), c = this.clipById(id);
    if (!m || !c) return;
    m.set("blob", blob);
    m.delete("ch");
    m.delete("pv");
    m.set("span", this.stored(id, { ...c.span, o }));
    if (c.fades) m.set("fades", [c.fades[1], c.fades[0], c.fades[3], c.fades[2]] satisfies Fades);
    m.delete("xf");
    if (gp.length) m.set("gp", gp); else m.delete("gp");
    for (const w of c.wm) m.delete(`wm:${w.f}`);
    for (const w of wm) m.set(`wm:${w.f}`, w.b);
    this.doc.commit();
  }

  /**
   * Logic's loop pointer: clip `id` repeats end to end up to tick `end`, the
   * last repeat cut short. The repeats it had before are replaced; an end at
   * or before the clip's own leaves it alone. Returns the repeats' ids.
   */
  loopClip(id: string, end: number): string[] {
    if (!this.free([id]).length) return [];
    const src = this.clipById(id);
    if (!src) return [];
    for (const c of this.clips()) if (c.lg === id) this.clip(c.id)!.set("deleted", { by: this.user, at: Date.now() });
    const out: string[] = [];
    for (const { s, n } of this.repeatSpans(src, end)) {
      const r = this.addClip({ track: src.span.t, tick: s, blob: src.blob, frames: n, name: src.name, offset: src.span.o, lane: src.lane, ch: src.ch }, false);
      // A repeat cut short has no fade-out; none crossfades into the one before.
      this.copySound(r, { ...src, xf: null, fades: n < src.span.n && src.fades ? [Math.min(src.fades[0], n), 0, src.fades[2], src.fades[3]] : src.fades });
      this.clip(r)!.set("lg", id);
      out.push(r);
    }
    const keep = new Set([id, ...out]);
    for (const r of out) this.clearUnder(r, keep);
    this.doc.commit();
    return out;
  }
  /** Where loopClip puts the repeats of `src` up to tick `end`: start ticks and source frames, the last cut short. */
  repeatSpans(src: Clip, end: number): { s: number; n: number }[] {
    const out: { s: number; n: number }[] = [];
    const len = this.lengthTicks(src);
    for (let s = src.span.s + len; s < end - 1 && len > 0 && out.length < MAX_REPEATS; s += len) {
      const n = s + len <= end ? src.span.n : this.ticksToSrc(src, end - s);
      if (n <= 0) break;
      out.push({ s, n });
    }
    return out;
  }

  /**
   * Process Clip: the clips play another file of the same audio, `shift`
   * frames later in it than in the one before (negative: earlier), so their
   * offsets, gain lines and warp markers move with it; `ch` is the file's
   * channel they play (null: all). One undo step.
   */
  setClipAudio(ids: string[], blob: string, shift: number, pv: ClipProc | null, ch: number | null) {
    ids = this.free(ids);
    const work = this.workingClips();
    for (const id of ids) {
      const m = this.clip(id), c = work.get(id);
      if (!m || !c) continue;
      m.set("blob", blob);
      // a step is the one channel the clip played; the original needs it picked again
      if (ch === null) m.delete("ch"); else m.set("ch", ch);
      if (shift) {
        m.set("span", this.stored(id, { ...c.span, o: Math.max(0, c.span.o + shift) }));
        if (c.gp.length) m.set("gp", c.gp.map(([f, db]) => [Math.max(0, f + shift), db] as GainPt));
        for (const w of c.wm) m.delete(`wm:${w.f}`);
        for (const w of c.wm) m.set(`wm:${w.f + shift}`, w.b);
      }
      if (pv) m.set("pv", pv); else m.delete("pv");
    }
    this.doc.commit();
  }

  /** Cmd+E: splits the clips at `tick` (PUX-66). Returns the new right-hand clips. */
  split(ids: string[], tick: number): string[] {
    ids = this.free(ids);
    const out: string[] = [], pick = new Set(ids);
    for (const c of this.clips()) {
      if (!pick.has(c.id)) continue;
      const at = Math.round(tick);
      if (at <= c.span.s || at >= c.span.s + this.lengthTicks(c)) continue;
      const head = this.ticksToSrc(c, at - c.span.s);
      // A cut a tick from an edge can round to the clip's very end (or start): no half with no length (torture test 2026-11-28).
      if (head <= 0 || head >= c.span.n) continue;
      this.clip(c.id)!.set("span", this.stored(c.id, { ...c.span, n: head }));
      const right = this.addClip({ track: c.span.t, tick: at, blob: c.blob, frames: c.span.n - head, name: c.name,
        offset: c.span.o + head, lane: c.lane, ch: c.ch }, false);
      this.copySound(right, { ...c, fades: null });
      out.push(right);
    }
    if (out.length) this.doc.commit();
    return out;
  }

  /** Cmd+D: places copies right after the selection (PUX-68). */
  duplicate(ids: string[]): string[] {
    ids = this.free(ids);
    const pick = new Set(ids), sel = this.clips().filter((c) => pick.has(c.id));
    if (!sel.length) return [];
    const start = Math.min(...sel.map((c) => c.span.s));
    const end = Math.max(...sel.map((c) => c.span.s + this.lengthTicks(c)));
    // Round the selection length up to whole beats so loops stay on the grid.
    const shift = Math.ceil((end - start) / PPQ - 1e-6) * PPQ;
    return this.placeClips(sel.map((c) => ({ id: c.id, span: { ...c.span, s: c.span.s + shift } })), true);
  }

  /** Cmd+V: new clips from copied ones at the given spans; clears what lies under them (PUX-71). */
  /** Paste's overwrite for clips just added (Paste Audio, Leo 2026-11-02): the audio under them in their lanes goes, as with pasteClips. */
  clearUnderClips(ids: string[], commit = true) {
    this.reading(() => {
      const work = this.workingClips(), keep = new Set(ids);
      this.indexWork(work, keep);
      for (const id of ids) this.clearUnder(id, keep, work);
    });
    if (commit) this.doc.commit();
  }
  pasteClips(items: { clip: Clip; span: Span; lane: string | null }[]): string[] {
    items = items.filter((x) => !this.shut(x.span.t) && fitsTrack(x.clip, this.track(x.span.t)));
    return this.reading(() => this.pasteNow(items));
  }
  /** A clip can go onto this track: its own, or another of its kind (MIDI clips on MIDI tracks, audio on audio). */
  fitsAt(clipId: string, track: string, copy = false): boolean {
    const c = this.clipById(clipId);
    // A copy is a new clip: it must fit even on its own track (a MIDI clip left on an audio track makes none there).
    return !c || (!copy && c.span.t === track) || fitsTrack(c, this.track(track));
  }
  /** A copy of a clip at `span`, with its sound (notes, warp, gain, fades), over whatever is there (no trims): the CLI's copy. */
  copyClip(clipId: string, span: Span): string | null {
    const c = this.clipById(clipId);
    if (!c || this.shut(span.t) || !this.fitsAt(clipId, span.t, true)) return null;
    const id = this.addClip({ track: span.t, tick: span.s, blob: c.blob, frames: span.n, name: c.name, offset: span.o, ch: c.ch }, false);
    this.copySound(id, c);
    this.doc.commit();
    return id;
  }
  private pasteNow(items: { clip: Clip; span: Span; lane: string | null }[]): string[] {
    const work = this.workingClips();
    const placed = items.map(({ clip: c, span, lane }) => {
      const id = this.addClip({ track: span.t, tick: span.s, blob: c.blob, frames: span.n, name: c.name, offset: span.o, lane, ch: c.ch }, false);
      this.copySound(id, c);
      work.set(id, { ...c, id, span: { ...span }, lane, lg: undefined });
      return id;
    });
    const keep = new Set(placed);
    this.indexWork(work, keep);
    for (const id of placed) this.clearUnder(id, keep, work);
    this.doc.commit();
    return placed;
  }

  /**
   * The audio of my clips (not take lanes) on `tracks` between ticks s and e,
   * as clips cut to fit (Pro Tools' range selection): for Copy and Duplicate.
   * A cut side has no fade; gain line, warp and gain stay.
   */
  rangePieces(tracks: string[], s: number, e: number): Clip[] {
    const out: Clip[] = [];
    for (const c of this.clips()) {
      if (c.lane || !tracks.includes(c.span.t)) continue;
      const c0 = c.span.s, c1 = c0 + this.lengthTicks(c), a = Math.max(s, c0), b = Math.min(e, c1);
      if (b <= a) continue;
      const off = a > c0 ? this.ticksToSrc(c, a - c0) : 0, end = b < c1 ? this.ticksToSrc(c, b - c0) : c.span.n;
      const n = end - off;
      if (n <= 0) continue;
      const fades: Fades | null = c.fades && (a === c0 || b === c1)
        ? [a === c0 ? Math.min(c.fades[0], n) : 0, b === c1 ? Math.min(c.fades[1], n) : 0, c.fades[2], c.fades[3]] : null;
      out.push({ ...c, span: { ...c.span, s: a, o: c.span.o + off, n }, fades, xf: a === c0 ? c.xf : null });
    }
    return out;
  }

  /**
   * Quantize Audio by slices (./quantize.ts, Pro Tools' Beat Detective):
   * cuts every clip on `tracks` in ticks [s, e) at each move's `from` and at
   * s and e, the same cuts on every track so a kit stays in phase, and moves
   * each piece by its cut's move (pieces before the first cut stay). A piece
   * that now runs into the next one is trimmed; with `fill`, a gap is filled
   * by starting the next piece earlier in its audio (its hit isn't doubled),
   * and every cut gets a crossfade of `xf` frames that ends at the cut: the
   * piece before never plays on past its end, where the next hit starts (a
   * flam when the next piece moved later). Doesn't commit; returns the new
   * pieces.
   */
  sliceAudio(tracks: string[], s: number, e: number, moves: { from: number; to: number }[], o: { fill: boolean; xf: number }): string[] {
    tracks = this.open(tracks);
    const bounds = [{ at: s, d: 0 }, ...moves.filter((m) => m.from > s && m.from < e).map((m) => ({ at: m.from, d: m.to - m.from })), { at: e, d: 0 }];
    const dOf = (x: number) => { let d = 0; for (const b of bounds) { if (b.at > x) break; d = b.d; } return d; };
    const made: string[] = [];
    type Piece = { id: string; src: Clip; s: number; o: number; n: number; prev: Piece | null };
    const as = (p: Piece): Clip => ({ ...p.src, span: { ...p.src.span, s: p.s, o: p.o, n: p.n } });
    // One read for all tracks: a track's writes don't touch another track's
    // clips, and reading again after each track's writes made 16 tracks of
    // slices take seconds on a 2,000-clip song.
    const all = this.clips();
    for (const t of tracks) {
      const pieces: Piece[] = [];
      for (const c of all) {
        if (c.lane || c.span.t !== t) continue;
        const c0 = c.span.s, c1 = c0 + this.lengthTicks(c);
        if (c1 <= s || c0 >= e) continue;
        const edges = [c0, ...bounds.map((b) => b.at).filter((x) => x > c0 && x < c1), c1];
        if (edges.length === 2 && dOf(c0) === 0) continue;
        let prev: Piece | null = null;
        for (let k = 0; k + 1 < edges.length; k++) {
          const a = edges[k], b = edges[k + 1], last = k + 2 === edges.length;
          const off = k ? this.ticksToSrc(c, a - c0) : 0, end = last ? c.span.n : this.ticksToSrc(c, b - c0), n = end - off;
          if (n <= 0) continue;
          const at = a + dOf(a);
          const fades: Fades | null = c.fades ? [k === 0 ? c.fades[0] : 0, last ? c.fades[1] : 0, c.fades[2], c.fades[3]] : null;
          let id = c.id;
          if (k === 0) {
            this.clip(c.id)!.set("span", this.stored(c.id, { ...c.span, s: at, n }));
            if (fades) this.clip(c.id)!.set("fades", fades);
          } else {
            id = this.addClip({ track: t, tick: at, blob: c.blob, frames: n, name: c.name, offset: c.span.o + off, ch: c.ch }, false);
            this.copySound(id, { ...c, fades, xf: null });
            made.push(id);
          }
          const p: Piece = { id, src: c, s: at, o: c.span.o + off, n, prev };
          pieces.push(p);
          prev = p;
        }
      }
      // Where neighbours from one clip now meet: trim an overlap, fill a gap, crossfade the cut.
      for (const b of pieces) {
        const a = b.prev;
        if (!a) continue;
        const aEnd = a.s + this.srcToTicks(as(a), a.n);
        if (b.s < aEnd - 0.5) {
          a.n = Math.max(1, this.ticksToSrc(as(a), b.s - a.s));
          this.clip(a.id)!.set("span", this.stored(a.id, as(a).span));
        } else if (o.fill && b.s > aEnd + 0.5) {
          const want = this.ticksToSrc(as(b), b.s - aEnd, Math.max(0, b.o - this.ticksToSrc(as(b), b.s - aEnd))), need = Math.min(b.o, Math.max(0, want));
          if (need > 0) {
            const back = this.srcToTicks(as(b), need, b.o - need);
            b.s = Math.round(b.s - back); b.o -= need; b.n += need;
            this.clip(b.id)!.set("span", this.stored(b.id, as(b).span));
          }
        }
        if (o.fill && o.xf > 0) {
          const m = this.clip(b.id)!, f = (m.get("fades") as Fades | undefined) ?? [0, 0, "eqp", "eqp"];
          // Wholly before the cut (the Fades dialog's Before): no fade-in after it, so `a` plays on 0 frames.
          const xf = Math.min(o.xf, b.o, Math.floor(a.n / 2));
          if (xf > 0) { m.set("fades", [0, f[1], "eqp", f[3]]); m.set("xf", xf); }
        }
      }
    }
    return made;
  }

  /** Removes the audio on `tracks` between ticks s and e, splitting clips at the edges (Delete on a range). */
  clearRange(tracks: string[], s: number, e: number, commit = true) {
    tracks = this.open(tracks);
    const work = this.workingClips();
    this.indexWork(work, new Set());
    for (const t of tracks) this.clearSpan(t, null, s, e, new Set(), work);
    if (commit) this.doc.commit();
  }

  /**
   * Delete on a take lane's selection: the audio of that one take between
   * ticks s and e goes, clips cut at its edges. Where the comp plays that take,
   * the main track keeps a copy as its own clip (Pro Tools: deleting an
   * alternate playlist leaves the main one as it was), so the comp sounds the
   * same. Returns the stretches kept that way.
   */
  clearTake(track: string, lane: string, s: number, e: number, commit = true): { s: number; e: number }[] {
    if (this.shut(track)) return [];
    const t = this.track(track);
    const used = t ? this.compPlan(t).filter((p) => p.lane === lane && p.e > s && p.s < e).map((p) => ({ s: Math.max(p.s, s), e: Math.min(p.e, e) })) : [];
    const kept = this.copyUsed(track, lane, used);
    const work = this.workingClips();
    this.indexWork(work, new Set());
    this.clearSpan(track, lane, s, e, new Set(), work);
    if (commit) this.doc.commit();
    return kept;
  }

  /**
   * Live's Delete Time: takes ticks [s, e) out of the whole song. Audio in it
   * goes from every track and take lane, and clips, automation points and
   * sections after it move up. One undo step.
   */
  deleteTime(s: number, e: number) {
    if (this.anyShut()) return;
    const len = Math.round(e - s);
    if (len <= 0) return;
    const lanes = new Map<string, [string, string | null]>();
    const work = this.workingClips();
    this.indexWork(work, new Set());
    for (const c of work.values()) lanes.set(`${c.span.t}/${c.lane}`, [c.span.t, c.lane]);
    for (const [t, lane] of lanes.values()) this.clearSpan(t, lane, s, e, new Set(), work);
    for (const c of work.values()) if (c.span.s >= e) this.shiftBy(c.id, -len);
    this.settleAuto();
    const pts = this.doc.getMap("autoPts"), shifts = this.shifts();
    for (const id of pts.keys()) {
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      const tick = p ? p[1] + (shifts.get(id) ?? 0) : -1;
      if (tick < s) continue;
      if (tick < e) pts.delete(id);
      else this.shiftBy(id, -len);
    }
    // A section that started inside the time now starts where it was cut (one per place).
    let atCut = this.markers().some((m) => m.tick === s);
    for (const m of this.markers()) {
      if (m.tick >= e) this.shiftBy(m.id, -len);
      else if (m.tick > s) { if (atCut) this.markerMap.delete(m.id); else { this.moveMarker(m, s); atCut = true; } }
    }
    this.shiftComments((t) => (t >= e ? t - len : t > s ? s : t));
    this.shiftComps((t) => (t >= e ? t - len : t > s ? s : t));
    this.doc.commit();
  }

  /**
   * Live's Insert Silence: `len` ticks of nothing at tick s in the whole
   * song. Clips across s are split; clips, automation points and sections
   * from s on move later. One undo step.
   */
  insertTime(s: number, len: number) {
    if (this.anyShut()) return;
    len = Math.round(len);
    if (len <= 0) return;
    for (const c of this.clips()) {
      const c0 = c.span.s, c1 = c0 + this.lengthTicks(c);
      if (c0 >= s) { this.shiftBy(c.id, len); continue; }
      if (c1 <= s) continue;
      const head = this.ticksToSrc(c, s - c0);
      this.clip(c.id)!.set("span", this.stored(c.id, { ...c.span, n: head }));
      const right = this.addClip({ track: c.span.t, tick: s + len, blob: c.blob, frames: c.span.n - head, name: c.name,
        offset: c.span.o + head, lane: c.lane, ch: c.ch }, false);
      this.copySound(right, { ...c, fades: null });
    }
    this.settleAuto();
    const pts = this.doc.getMap("autoPts"), shifts = this.shifts();
    for (const id of pts.keys()) {
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      if (p && p[1] + (shifts.get(id) ?? 0) >= s) this.shiftBy(id, len);
    }
    for (const m of this.markers()) if (m.tick >= s) this.shiftBy(m.id, len);
    this.shiftComments((t) => (t >= s ? t + len : t));
    this.shiftComps((t) => (t >= s ? t + len : t));
    this.doc.commit();
  }

  /**
   * Pro Tools' Shuffle delete on a range: the audio between s and e goes from
   * `tracks` (their take lanes too), and their clips after it move up. Other
   * tracks, automation and sections stay. One undo step.
   */
  deleteTimeOn(tracks: string[], s: number, e: number) {
    tracks = this.open(tracks);
    const len = Math.round(e - s);
    if (len <= 0) return;
    const lanes = new Map<string, [string, string | null]>();
    const on = new Set(tracks), work = this.workingClips();
    this.indexWork(work, new Set());
    for (const c of work.values()) if (on.has(c.span.t)) lanes.set(`${c.span.t}/${c.lane}`, [c.span.t, c.lane]);
    for (const [t, lane] of lanes.values()) this.clearSpan(t, lane, s, e, new Set(), work);
    for (const c of work.values()) if (on.has(c.span.t) && c.span.s >= e) this.shiftBy(c.id, -len);
    this.shiftComments((t) => (t >= e ? t - len : t > s ? s : t), tracks);
    this.shiftComps((t) => (t >= e ? t - len : t > s ? s : t), tracks);
    this.doc.commit();
  }
  /** Insert Silence on `tracks` only: their clips from s on move `len` later, a clip across s is split. One undo step. */
  insertTimeOn(tracks: string[], s: number, len: number) {
    tracks = this.open(tracks);
    len = Math.round(len);
    if (len <= 0) return;
    for (const c of this.clips()) {
      if (!tracks.includes(c.span.t)) continue;
      const c0 = c.span.s, c1 = c0 + this.lengthTicks(c);
      if (c0 >= s) { this.shiftBy(c.id, len); continue; }
      if (c1 <= s) continue;
      const head = this.ticksToSrc(c, s - c0);
      this.clip(c.id)!.set("span", this.stored(c.id, { ...c.span, n: head }));
      const right = this.addClip({ track: c.span.t, tick: s + len, blob: c.blob, frames: c.span.n - head, name: c.name,
        offset: c.span.o + head, lane: c.lane, ch: c.ch }, false);
      this.copySound(right, { ...c, fades: null });
    }
    this.shiftComments((t) => (t >= s ? t + len : t), tracks);
    this.shiftComps((t) => (t >= s ? t + len : t), tracks);
    this.doc.commit();
  }

  /** The automation points in [s, e), every lane, as they are now (read before an edit that would move them). */
  private readAutoRange(s: number, e: number): { ref: string; tick: number; v: number; sub: number }[] {
    this.settleAuto();
    const pts = this.doc.getMap("autoPts"), shifts = this.shifts(), hidden = this.autoHidden();
    const out: { ref: string; tick: number; v: number; sub: number }[] = [];
    for (const id of [...pts.keys()]) {
      if (hidden.has(id)) continue;
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      const tick = p ? p[1] + (shifts.get(id) ?? 0) : -1;
      if (!p || tick < s || tick >= e) continue;
      out.push({ ref: p[0], tick, v: p[2], sub: p[3] ?? 0 });
    }
    return out;
  }
  /** Puts points read by readAutoRange from `s` so they start at `to`. Doesn't commit. */
  private putAutoRange(list: { ref: string; tick: number; v: number; sub: number }[], s: number, to: number) {
    const pts = this.doc.getMap("autoPts");
    for (const p of list) {
      const nid = newId();
      pts.set(nid, [p.ref, Math.round(p.tick - s + to) - this.shiftOf(nid), p.v, p.sub]);
    }
  }
  /**
   * Ardour's Copy/Paste Section (Leo 2026-10-29): the song between s and e,
   * every track's clips and automation, put in at `to`; what was from `to` on
   * moves later. The section's marker comes along under the same name. Returns
   * the new marker's id. Commits as it goes: wrap it in one undo group.
   */
  copySongRange(s: number, e: number, to: number, marker?: Marker): string | null {
    if (this.anyShut()) return null;
    const len = Math.round(e - s);
    if (len <= 0) return null;
    // The section is read first: making room at `to` can move or cut its second half.
    const pieces = this.rangePieces(this.tracks().map((t) => t.id), s, s + len);
    const auto = this.readAutoRange(s, s + len);
    this.insertTime(to, len);
    if (pieces.length) this.pasteClips(pieces.map((c) => ({ clip: c, span: { ...c.span, s: c.span.s - s + to }, lane: null })));
    this.putAutoRange(auto, s, to);
    let id: string | null = null;
    if (marker) {
      id = this.addMarker(to, marker.name);
      const v = this.markerMap.get(id);
      if (v instanceof LoroMap) {
        if (marker.color !== undefined) v.set("color", marker.color);
        if (marker.time) v.set("lock", true);
      }
    }
    this.doc.commit();
    return id;
  }
  /** Deletes a section's marker and its time from the whole song (Ardour's Delete Section). One undo step. */
  deleteSongRange(markerId: string | null, s: number, e: number) {
    if (this.anyShut() || Math.round(e - s) <= 0) return;
    // The marker goes in the same commit as the time (one undo step): deleteTime commits both.
    if (markerId) this.markerMap.delete(markerId);
    this.deleteTime(s, e);
  }

  private moveMarker(m: Marker, tick: number) {
    const v = this.markerMap.get(m.id);
    if (v instanceof LoroMap) v.set("tick", Math.round(tick) - this.shiftOf(m.id));
    else this.putMarker(m.id, Math.round(tick), m.name);
  }

  /**
   * Where clips meet with a crossfade (Clip.xf), in ticks from its start to
   * its end, as the engine plays it (engine.ts): each part reaches only as
   * far as the audio does. `after(c)`: source frames of audio after c's end.
   * `lin`: a cut in one recording, crossfaded with equal gain (the same sound
   * on both sides would add up louder with equal power).
   */
  crossfades(clips: Clip[], after: (c: Clip) => number): { a: Clip; b: Clip; s: number; e: number; lin: boolean }[] {
    const ends = new Map<string, Clip>(), map = this.tempoMap();
    for (const c of clips) if (!c.lane) ends.set(`${c.span.t}:${Math.round(this.clipEnd(c, map))}`, c);
    const out: { a: Clip; b: Clip; s: number; e: number; lin: boolean }[] = [];
    for (const b of clips) {
      if (b.lane || b.xf === null || !b.fades) continue;
      const at = Math.round(b.span.s), key = (d: number) => ends.get(`${b.span.t}:${at + d}`);
      const a = key(0) ?? key(-1) ?? key(1);
      if (!a || a === b) continue;
      const xf = Math.min(b.xf, b.span.o), af = after(a);
      const pre = Math.min(this.srcToTicks(b, xf, b.span.o - xf), this.lengthTicks(a));
      const post = Math.min(this.srcToTicks(b, b.fades[0]), this.lengthTicks(b),
        Number.isFinite(af) ? this.srcToTicks(a, Math.max(0, af), a.span.o + a.span.n) : Infinity);
      const lin = b.xs ? b.xs === "lin" : a.blob === b.blob && a.ch === b.ch && Math.abs(a.span.o + a.span.n - b.span.o) <= 2 && !isWarped(a) && !isWarped(b);
      if (pre + post > 0) out.push({ a, b, s: b.span.s - pre, e: b.span.s + post, lin });
    }
    return out;
  }

  /** Fades and crossfades (Clip.xf) on several clips, one undo step. */
  setFades(edits: { id: string; fades: Fades; xf: number | null; xs?: "eqp" | "lin" | null }[]) {
    edits = edits.filter((x) => this.free([x.id]).length);
    this.keepTakes(edits.map((x) => x.id)); // a take's fade changes its sound: the comp keeps what it played
    for (const e of edits) {
      const m = this.clip(e.id);
      if (!m) continue;
      m.set("fades", e.fades);
      if (e.xf === null) m.delete("xf"); else m.set("xf", Math.max(0, Math.round(e.xf)));
      if (e.xf === null || e.xs === null) m.delete("xs"); else if (e.xs) m.set("xs", e.xs);
    }
    if (edits.length) this.doc.commit();
  }

  /**
   * Pro Tools' Heal Separation: joins clips that are pieces of the same
   * recording lying end to end (same file, the second starting where the
   * first stops, same gain and warp). Returns the clips left.
   */
  heal(ids: string[]): string[] {
    ids = this.free(ids);
    const pick = new Set(ids), sel = this.clips().filter((c) => pick.has(c.id)).sort((a, b) => (a.span.t + (a.lane ?? "")).localeCompare(b.span.t + (b.lane ?? "")) || a.span.s - b.span.s);
    const out: string[] = [];
    let joined = 0;
    for (let i = 0; i < sel.length; i++) {
      const a = sel[i];
      out.push(a.id);
      while (i + 1 < sel.length) {
        const b = sel[i + 1];
        const end = a.span.s + this.lengthTicks(a);
        const fits = b.span.t === a.span.t && b.lane === a.lane && b.blob === a.blob && b.ch === a.ch && b.gainDb === a.gainDb
          && JSON.stringify(b.warp) === JSON.stringify(a.warp) && b.wb === a.wb
          && Math.abs(b.span.s - end) <= 1 && Math.abs(b.span.o - (a.span.o + a.span.n)) <= 1;
        if (!fits) break;
        const m = this.clip(a.id)!;
        // Each piece carries the whole clip's line (a split copies it): the joined clip takes the
        // points up to the cut from a and from the cut on from b, so edits on either side hold.
        const cut = a.span.o + a.span.n;
        if (a.gp.length || b.gp.length) {
          a.gp = tidyGainPts([...a.gp.filter(([f]) => f < cut), ...b.gp.filter(([f]) => f >= cut)]);
          m.set("gp", a.gp);
        }
        a.span = { ...a.span, n: b.span.o + b.span.n - a.span.o };
        m.set("span", this.stored(a.id, a.span));
        if (a.fades || b.fades) {
          a.fades = [a.fades?.[0] ?? 0, b.fades?.[1] ?? 0, a.fades?.[2] ?? "lin", b.fades?.[3] ?? "lin"];
          m.set("fades", a.fades);
        }
        for (const w of b.wm) m.set(`wm:${w.f}`, w.b);
        // (the working copy keeps the markers now stored, so a third piece's join measures with them)
        a.wm = readMarkers([...a.wm.filter((w) => !b.wm.some((x) => x.f === w.f)), ...b.wm].map((w): [string, number] => [`wm:${w.f}`, w.b]));
        this.maps.delete(a);
        this.clip(b.id)?.set("deleted", { by: this.user, at: Date.now() });
        joined++;
        i++;
      }
    }
    if (joined) this.doc.commit();
    return joined ? out : [];
  }

  /**
   * Strip Silence and Separate (Pro Tools): each clip becomes the pieces given,
   * in source frames of its file, in order and inside the clip; what lies
   * between them goes. No pieces: the clip goes. The clip's own fades stay on
   * its first and last frame; new edges get the 4 ms declick. One undo step.
   * Returns the clips there are now.
   */
  cutInto(pieces: Map<string, [number, number][]>): string[] {
    for (const id of [...pieces.keys()]) if (!this.free([id]).length) pieces.delete(id);
    const out: string[] = [];
    let changed = false;
    for (const c of this.clips()) {
      const ps = pieces.get(c.id);
      if (!ps) continue;
      const o = c.span.o, end = o + c.span.n;
      const keep = ps.map(([a, e]) => [Math.max(o, Math.round(a)), Math.min(end, Math.round(e))] as [number, number]).filter(([a, e]) => e > a);
      if (keep.length === 1 && keep[0][0] === o && keep[0][1] === end) { out.push(c.id); continue; }
      changed = true;
      if (!keep.length) { this.clip(c.id)?.set("deleted", { by: this.user, at: Date.now() }); continue; }
      const fadesFor = (a: number, e: number): Fades | null => {
        if (!c.fades || (a !== o && e !== end)) return null;
        return [a === o ? c.fades[0] : DEFAULT_FADE_FRAMES, e === end ? c.fades[1] : DEFAULT_FADE_FRAMES, a === o ? c.fades[2] : "lin", e === end ? c.fades[3] : "lin"];
      };
      keep.forEach(([a, e], i) => {
        const tick = c.span.s + this.srcToTicks(c, a - o);
        const span: Span = { ...c.span, s: Math.round(tick), o: a, n: e - a };
        const f = fadesFor(a, e);
        if (i === 0) {
          const m = this.clip(c.id)!;
          m.set("span", this.stored(c.id, span));
          if (f) m.set("fades", f); else m.delete("fades");
          if (a !== o) { m.delete("xf"); m.delete("xs"); }
          out.push(c.id);
          return;
        }
        const id = this.addClip({ track: c.span.t, tick, blob: c.blob, frames: e - a, name: c.name, offset: a, lane: c.lane, ch: c.ch }, false);
        this.copySound(id, { ...c, fades: null });
        if (f) this.clip(id)!.set("fades", f);
        out.push(id);
      });
    }
    if (changed) this.doc.commit();
    return out;
  }

  /** Returns the clips that went: those on a protected track stay (Model.refused says so). */
  softDelete(ids: string[]): string[] {
    ids = this.free(ids);
    this.keepTakes(ids);
    for (const id of ids) this.clip(id)?.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
    return ids;
  }

  /**
   * Takes back clips that couldn't stay, and the tracks made for them (a My
   * Library file the server refused after its clip went in). Soft, and Undo
   * skips it (QUIET.found in ./undo.ts): the step that added them stays.
   */
  takeBack(clipIds: string[], trackIds: string[]) {
    if (!clipIds.length && !trackIds.length) return;
    this.doc.commit(); // what's pending is someone's edit: it stays undoable
    const by = { by: this.user, at: Date.now() };
    for (const id of clipIds) this.clip(id)?.set("deleted", by);
    for (const id of trackIds) this.trackNode(id)?.data.set("deleted", by);
    this.doc.commit({ origin: "found" });
  }

  // ---------- Project Audio files and folders ----------

  /** Lists an imported file for everyone; `commit` false lets the clip that uses it join the same undo step. */
  addFile(hash: string, name: string, frames: number, folder: string | null = null, commit = true) {
    const old = this.files().find((f) => f.hash === hash);
    if (old && !old.deleted && (folder === null || old.folder === folder)) return;
    this.fileMap.set(hash, { name: old && !old.deleted ? old.name : name, frames: Math.max(0, Math.round(frames)), folder: folder ?? (old && !old.deleted ? old.folder : null), by: this.user, at: Date.now() });
    if (commit) this.doc.commit();
  }
  moveFiles(hashes: string[], folder: string | null) {
    const all = this.files();
    for (const h of hashes) { const f = all.find((x) => x.hash === h); if (f && f.folder !== folder) this.fileMap.set(h, { ...this.rawFile(f), folder }); }
    this.doc.commit();
  }
  /** Takes files out of the list for everyone (undo brings them back). */
  deleteFiles(hashes: string[]) {
    const all = this.files();
    for (const h of hashes) { const f = all.find((x) => x.hash === h); if (f) this.fileMap.set(h, { ...this.rawFile(f), deleted: true }); }
    this.doc.commit();
  }
  private rawFile(f: ProjectFile) { return { name: f.name, frames: f.frames, folder: f.folder, by: f.by, at: f.at, ...(f.stamp !== undefined ? { stamp: f.stamp } : {}) }; }
  /** A file's BWF time stamp (seconds since midnight at its first sample), for Spot to Original Time Stamp. */
  setFileStamp(hash: string, stamp: number, commit = true) {
    const f = this.files().find((x) => x.hash === hash);
    if (!f || f.stamp === stamp) return;
    this.fileMap.set(hash, { ...this.rawFile(f), ...(f.deleted ? { deleted: true } : {}), stamp: Math.max(0, stamp) });
    if (commit) this.doc.commit();
  }
  addFolder(name: string): string {
    const id = newId();
    this.folderMap.set(id, { name, pos: Math.max(0, ...this.folders().map((f) => f.pos + 1)) });
    this.doc.commit();
    return id;
  }
  renameFolder(id: string, name: string) {
    const f = this.folders().find((x) => x.id === id);
    if (f) { this.folderMap.set(id, { name, pos: f.pos }); this.doc.commit(); }
  }
  /** Removes a folder; its files go back to the top level. */
  deleteFolder(id: string) {
    for (const f of this.files()) if (f.folder === id) this.fileMap.set(f.hash, { ...this.rawFile(f), ...(f.deleted ? { deleted: true } : {}), folder: null });
    this.folderMap.delete(id);
    this.doc.commit();
  }

  addMarker(tick: number, name: string): string {
    const id = newId();
    tick = Math.round(tick);
    // The new section keeps the take the section it splits was playing (not the first lane).
    const split = this.sections().find((x) => tick >= x.start && tick < x.end);
    const keys = split?.key === "all" ? [id, "start"] : [id];
    this.putMarker(id, tick, name);
    if (split)
      for (const t of this.tracks()) {
        const lane = t.lanes.length ? t.comp[split.key] : undefined;
        if (lane) for (const k of keys) this.trackNode(t.id)?.data.set(`comp:${k}`, lane);
      }
    this.doc.commit();
    return id;
  }

  /** Locks sections to their time, or back to their bars (Marker.time). */
  setMarkerLock(ids: string[], lock: boolean) {
    for (const id of ids) {
      const v = this.markerMap.get(id);
      if (v instanceof LoroMap) v.set("lock", lock);
      else { const m = this.markers().find((x) => x.id === id); if (m) this.putMarker(id, m.tick, m.name).set("lock", lock); }
    }
    this.doc.commit();
  }
  /** A section's place, name or color (a track color's index; null: the standard one). */
  setMarker(id: string, fields: { tick?: number; name?: string; color?: number | null }) {
    const m = this.markers().find((x) => x.id === id);
    if (!m) return;
    const got = this.markerMap.get(id);
    const v = got instanceof LoroMap ? got : this.putMarker(id, Math.round(fields.tick ?? m.tick), fields.name ?? m.name);
    // Only the fields that changed: a rename and a move by two people both stay.
    if (fields.tick !== undefined) v.set("tick", Math.round(fields.tick) - this.shiftOf(id));
    if (fields.name !== undefined) v.set("name", fields.name);
    if (fields.color === null) v.delete("color"); else if (fields.color !== undefined) v.set("color", fields.color);
    this.doc.commit();
  }
  /**
   * A marker is a map of its own (stress Y7: as one value, a rename, a move
   * and a delete at once ended only moved). Projects from before hold plain
   * values, read the same way and turned into maps on their next edit.
   */
  putMarker(id: string, tick: number, name: string): LoroMap {
    const m = this.markerMap.setContainer(id, new LoroMap());
    m.set("tick", tick - this.shiftOf(id));
    m.set("name", name);
    return m;
  }
  deleteMarker(id: string) {
    this.markerMap.delete(id);
    this.doc.commit();
  }

  /**
   * Writes an imported project: tracks (return tracks as kind "return",
   * sends as `send:<returnId>` → [db, pre], CD-9), clips, plug-in chains,
   * automation lanes, markers, and tempo and signature when given. Commits
   * in pieces below the relay's message cap; the caller makes them one undo
   * step. Returns the new track ids in `spec.tracks` order.
   */
  importProject(spec: ImportSpec): string[] {
    let pending = 0;
    const grow = (n: number) => { pending += n; if (pending > IMPORT_COMMIT_BYTES) { this.doc.commit(); pending = 0; } };
    const points = this.doc.getMap("autoPts");
    const lane = (nodeId: string, data: LoroMap, l: ImportLane) => {
      data.set(`auto:${l.target}`, { read: true, ...l.meta });
      grow(64);
      for (const [tick, value, sub] of l.points) {
        points.set(newId(), [`${nodeId}/${l.target}`, Math.max(0, Math.round(tick)), value, sub]);
        grow(48 + nodeId.length + l.target.length);
      }
    };
    const writeFx = (d: LoroMap, fx: ImportFx[], from: number) => {
      fx.forEach((f, i) => {
        const sh = f.stateHash ?? null;
        const state = !sh && f.state && f.state.length <= MAX_FX_STATE ? f.state : null;
        const m = d.setContainer(`fx:${f.key}`, new LoroMap());
        for (const [k, v] of Object.entries({ plugin: f.plugin, name: f.name, vendor: f.vendor, format: f.format,
          bypass: f.bypass, pos: from + i, by: f.by, state })) m.set(k, v as never);
        if (sh) m.set("sh", sh);
        for (const [id, v] of Object.entries(f.params ?? {})) m.set(`p:${id}`, v);
        grow(200 + (state?.length ?? 0) + Object.keys(f.params ?? {}).length * 24);
      });
    };
    if (spec.clearEmpty) {
      const used = new Set(this.clips().map((c) => c.span.t));
      // Session View clips keep their tracks too.
      for (const id of this.clipMap.keys()) {
        const c = this.clip(id), span = c?.get("span") as { t?: unknown } | undefined;
        if (c && !c.get("deleted") && c.get("kind") === "session" && typeof span?.t === "string") used.add(span.t);
      }
      for (const t of this.tracks()) if (!used.has(t.id)) this.trackNode(t.id)?.data.set("deleted", { by: this.user, at: Date.now() });
    }
    if (spec.bpm) this.meta.set("bpm", Math.min(999, Math.max(20, spec.bpm)));
    if (spec.sig) this.meta.set("sig", spec.sig);
    if (spec.tempo?.length || spec.sigs?.length) {
      const tm = this.doc.getMap("tempo"), sm = this.doc.getMap("sigs");
      for (const id of [...tm.keys()]) tm.delete(id);
      for (const id of [...sm.keys()]) sm.delete(id);
      for (const p of spec.tempo ?? []) tm.set(newId(), [p.tick, p.bpm, p.ramp ? 1 : 0]);
      for (const x of spec.sigs ?? []) sm.set(newId(), [x.bar, x.n, x.d]);
    }
    const ids = spec.tracks.map((t) => {
      const node = this.newNode();
      const d = node.data;
      for (const [k, v] of Object.entries({ kind: t.kind, name: t.name.slice(0, 64), color: t.color, volumeDb: t.volumeDb, pan: t.pan, mute: t.mute })) d.set(k, v);
      if (t.group && t.kind === "audio") d.set("group", true);
      writeFx(d, t.fx, 0);
      grow(200);
      return { id: node.id, d, node };
    });
    // Groups: each track into its group, in order (a group always comes before its tracks).
    spec.tracks.forEach((t, i) => {
      const p = t.parent ?? null;
      if (p === null || p >= i || !spec.tracks[p]?.group) return;
      const g = ids[p].node;
      ids[i].node.move(g, g.children()?.length ?? 0);
    });
    spec.tracks.forEach((t, i) => {
      const { id, d } = ids[i];
      for (const s of t.sends) if (ids[s.to]) d.set(`send:${ids[s.to].id}`, [s.db, s.pre]);
      if (t.kind === "audio" && t.out !== null && ids[t.out] && t.out !== i) d.set("out", ids[t.out].id);
      for (const c of t.clips) {
        const cid = this.addClip({ track: id, tick: c.tick, blob: c.blob, frames: c.frames, name: c.name, offset: c.offset, ch: c.ch }, false);
        const cm = this.clip(cid)!;
        if (c.fades) cm.set("fades", c.fades);
        if (c.fades && c.xf != null) cm.set("xf", Math.max(0, Math.round(c.xf)));
        if (c.gainDb) cm.set("gainDb", c.gainDb);
        if (c.gp?.length) cm.set("gp", c.gp.slice(0, GAIN_PTS_MAX));
        if (c.mute) cm.set("mute", true);
        if (c.spot) cm.set("spot", true);
        if (c.warp) {
          cm.set("warp", warpValue({ on: true, mode: c.warp.mode, transpose: 0, formants: false }));
          cm.set("wb", c.warp.wb);
          for (const w of c.warp.wm) cm.set(`wm:${w.f}`, w.b);
        }
        grow(300);
      }
      for (const l of t.auto) lane(id, d, l);
    });
    const masterId = this.masterId();
    const master = masterId ? this.trackNode(masterId) : undefined;
    if (spec.master && master) {
      master.data.set("volumeDb", spec.master.volumeDb);
      writeFx(this.fxNode(master.id) ?? master.data, spec.master.fx, Math.max(-1, ...readFx(master.data).map((s) => s.pos)) + 1);
      for (const l of spec.master.auto) lane(master.id, master.data, l);
    }
    for (const m of spec.markers) { this.putMarker(newId(), Math.max(0, Math.round(m.tick)), m.name); grow(80); }
    this.doc.commit();
    return ids.map((x) => x.id);
  }

  // ---------- Picture track ----------

  video(): Video | null { return peer.or(peer.video, this.meta.get("video"), null); }
  /**
   * The timecode at the song's start (Project Settings), for time stamps
   * (bwf.ts) and Spot to Original Time Stamp: with a picture, the picture's
   * (Spot Video moves it), else the one set here, 00:00:00:00 by default.
   * `frames` count at the rate's nominal frames per second and can have a
   * fraction (a picture placed between frames).
   */
  startTc(): { frames: number; rate: Rate; fromPicture: boolean } {
    const v = this.video();
    if (v) { const rate = this.videoRate(); return { frames: v.tc - this.videoAt() * rate.fps, rate, fromPicture: true }; }
    const s = peer.or(peer.startTc, this.meta.get("startTc"), null);
    return s ? { frames: s[0], rate: nearestRate(s[1], s[2]), fromPicture: false } : { frames: 0, rate: nearestRate(25), fromPicture: false };
  }
  /** Seconds since midnight at the song's start (a BWF time stamp's clock). Timecode at 29.97 and 23.976 runs slow, as Pro Tools counts it. */
  startSeconds(): number {
    const s = this.startTc(), day = nominal(s.rate.fps) * 86400;
    return (((s.frames % day) + day) % day) / s.rate.fps;
  }
  setStartTc(frames: number, rate: Rate) { this.meta.set("startTc", [Math.max(0, Math.round(frames)), rate.fps, rate.df]); this.doc.commit(); }
  videoRate(): Rate {
    const r = peer.or(peer.videoRate, this.meta.get("videoRate"), null);
    return r ? nearestRate(r[0], r[1]) : RATES[0].rate;
  }
  /** Where the picture's first frame plays, in seconds of the song. */
  videoAt(): number { return Math.max(0, peer.or(peer.num, this.meta.get("videoAt"), 0)); }
  /** Cuts in the picture, in seconds of the video, once found for this video. */
  videoCuts(): number[] {
    const v = this.video(), c = peer.or(peer.videoCuts, this.meta.get("videoCuts"), null);
    return v && c && c.id === v.id ? c.at : [];
  }
  /** Adds or replaces the project's video (null removes the picture track). One undo step. */
  setVideo(v: Video | null, rate?: Rate) {
    if (!v) { for (const k of ["video", "videoRate", "videoAt", "videoCuts", "videoCopy", "videoVersions", "videoLock", "videoGuide", "videoPops"]) this.meta.delete(k); }
    else {
      this.meta.set("video", v);
      if (rate) this.meta.set("videoRate", [rate.fps, rate.df]);
      for (const k of ["videoCuts", "videoCopy"]) this.meta.delete(k);
    }
    this.doc.commit();
  }
  /** The same cut with new numbers (a code picture's length or size after an edit): its marks and copy stay. */
  updateVideo(v: Video) {
    if (this.video()?.id !== v.id) return;
    this.meta.set("video", v);
    this.doc.commit();
  }
  /** A code picture's text (./codePicture.ts), one per cut, kept in the project. */
  videoCodeText(id: string): LoroText | null {
    const t = this.doc.getMap("pictureCode").get(id);
    return t instanceof LoroText ? t : null;
  }
  videoCode(id: string): string | null { return this.videoCodeText(id)?.toString() ?? null; }
  /** Writes a code picture's text as the smallest edit from what's there, so the history keeps only what changed. */
  setVideoCode(id: string, text: string, quiet = false) {
    const t = this.doc.getMap("pictureCode").getOrCreateContainer(id, new LoroText());
    if (t.toString() === text) return;
    t.update(text, { timeoutMs: 2000 });
    // A save in an editor reloading it isn't a step to undo (undo.ts skips "found").
    if (quiet) this.doc.setNextCommitOrigin("found");
    this.doc.commit();
  }
  /** The shared copy of the project's video, if someone shared one. */
  videoCopy(): VideoCopy | null {
    const v = this.video(), c = peer.or(peer.videoCopy, this.meta.get("videoCopy"), null);
    return v && c && c.id === v.id ? c : null;
  }
  /** Share Copy (with the copy) or Stop Sharing (null). */
  setVideoCopy(c: VideoCopy | null) {
    if (c && this.video()?.id !== c.id) return;
    if (c) this.meta.set("videoCopy", c); else this.meta.delete("videoCopy");
    this.doc.commit();
  }
  /** Every cut of the picture, oldest first, the playing one as it is now. */
  videoVersions(): VideoVersion[] {
    const v = this.video();
    if (!v) return [];
    const all = peer.or(peer.videoVersions, this.meta.get("videoVersions"), []) as VideoVersion[];
    const now: VideoVersion = { v, cuts: this.videoCuts().length ? this.videoCuts() : null, copy: this.videoCopy() };
    return all.some((x) => x.v.id === v.id) ? all.map((x) => (x.v.id === v.id ? now : x)) : [...all, now];
  }
  /** Replace with New Cut: `v` plays from now on and the cut before it stays in the list. One undo step. */
  addVideoVersion(v: Video, rate?: Rate) {
    const all = this.videoVersions().slice(-49);
    this.meta.set("videoVersions", [...all, { v, cuts: null, copy: null }]);
    this.meta.set("video", v);
    if (rate) this.meta.set("videoRate", [rate.fps, rate.df]);
    for (const k of ["videoCuts", "videoCopy"]) this.meta.delete(k);
    this.doc.commit();
  }
  /** Plays another cut from the list, with its own cut marks and shared copy. One undo step. */
  useVideoVersion(id: string) {
    const all = this.videoVersions(), to = all.find((x) => x.v.id === id);
    if (!to || to.v.id === this.video()?.id) return;
    this.meta.set("videoVersions", all);
    this.meta.set("video", to.v);
    if (to.cuts) this.meta.set("videoCuts", { id: to.v.id, at: to.cuts }); else this.meta.delete("videoCuts");
    if (to.copy) this.meta.set("videoCopy", to.copy); else this.meta.delete("videoCopy");
    this.doc.commit();
  }
  /** Lock: the picture can't be moved or re-timed until it is unlocked (Spot Video, frame rate). Shared. */
  videoLocked(): boolean { return peer.or(peer.bool, this.meta.get("videoLock"), false); }
  setVideoLocked(on: boolean) { if (on) this.meta.set("videoLock", true); else this.meta.delete("videoLock"); this.doc.commit(); }
  /** The track with the playing video's own sound, while it is still in the song. */
  videoGuide(): string | null {
    const v = this.video(), g = peer.or(peer.videoGuide, this.meta.get("videoGuide"), null);
    return v && g && g.id === v.id && this.tracks().some((t) => t.id === g.track) ? g.track : null;
  }
  setVideoGuide(track: string) {
    const v = this.video();
    if (!v) return;
    // An earlier cut's guide audio stays on that picture: its clips count as spotted from now on (setTempo).
    const was = this.pictureGuide();
    if (was && was !== track) for (const c of this.clips()) if (c.span.t === was) this.clip(c.id)?.set("spot", true);
    this.meta.set("videoGuide", { id: v.id, track });
    this.doc.commit();
  }
  /** The track with a video's own sound, of this cut or an earlier one, while it is still in the song. */
  private pictureGuide(): string | null {
    const g = peer.or(peer.videoGuide, this.meta.get("videoGuide"), null);
    return this.video() && g && this.tracks().some((t) => t.id === g.track) ? g.track : null;
  }
  setVideoRate(r: Rate) { this.meta.set("videoRate", [r.fps, r.df]); this.doc.commit(); }
  /** Set Picture Timecode: the picture's first frame is timecode `tc` (a frame count). Nothing moves. */
  setVideoTc(tc: number) {
    const v = this.video();
    if (!v) return;
    this.meta.set("video", { ...v, tc: Math.max(0, Math.round(tc)) });
    this.doc.commit();
  }
  /** The track holding the head and tail pops, while it is in the song. */
  videoPops(): string | null {
    const p = peer.or(peer.videoPops, this.meta.get("videoPops"), null);
    return this.video() && p && this.tracks().some((t) => t.id === p.track) ? p.track : null;
  }
  setVideoPops(track: string) { this.meta.set("videoPops", { track }); this.doc.commit(); }
  setVideoAt(seconds: number) { this.meta.set("videoAt", Math.max(0, seconds)); this.doc.commit(); }
  setVideoCuts(id: string, at: number[]) {
    if (this.video()?.id !== id) return;
    this.doc.commit(); // an edit still pending stays undoable
    // To the microsecond: a frame's start, not 0.1 ms either side of it, which could read as the frame before.
    this.meta.set("videoCuts", { id, at: at.slice(0, MAX_CUTS).map((x) => Math.round(x * 1e6) / 1e6) });
    // Found by the app, not an edit: Undo would otherwise take the cut marks away instead of the step before (QUIET.found in ./undo.ts).
    this.doc.commit({ origin: "found" });
  }

  /** The time signature (n beats of 1/d). Clips keep their times; bars and the grid follow (as in Live). */
  setSig(n: number, d: number) {
    if (this.shut("tempo")) return;
    this.meta.set("sig", [Math.min(32, Math.max(1, Math.round(n))), d]);
    this.doc.commit();
  }
  /** Sets tracks to Bars or Time (Track.timebase). */
  setTimebase(ids: string[], tb: Timebase) {
    ids = this.open(ids);
    for (const id of ids) { const n = this.trackNode(id); if (n && n.data.get("kind") === "audio") n.data.set("tb", tb); }
    this.doc.commit();
  }
  /**
   * The tempo at tick `at` (the song's start by default): the tempo point in
   * force there, or the project's tempo before the first point. Clips, take
   * copies and automation on Bars tracks and sections stay on their bars; on
   * Time tracks (Track.timebase), clips spotted to the picture and locked
   * sections keep their time, as the picture does (it is placed in seconds),
   * so a tempo change can't slide the sound off the picture. One commit, so
   * one undo puts them all back.
   */
  setTempo(bpm: number, at = 0) {
    if (this.shut("tempo")) return;
    const next = Math.min(MAX_BPM, Math.max(MIN_BPM, bpm));
    const p = this.tempoMap().points.filter((x) => x.tick <= at).at(-1);
    if (p) return this.editTempo([{ id: p.id, bpm: next }]);
    if (next === this.bpm()) return;
    this.retempo(() => this.meta.set("bpm", next));
  }
  /**
   * Adds, moves or changes tempo points (an id to change one, none for a new
   * one) and removes others, keeping what keeps its time there. One commit.
   * Returns the new points' ids.
   */
  editTempo(put: { id?: string; tick?: number; bpm?: number; ramp?: boolean }[], remove: string[] = []): string[] {
    if (this.shut("tempo")) return [];
    const tm = this.doc.getMap("tempo"), map = this.tempoMap(), made: string[] = [];
    // The whole batch is checked first: a bad entry mustn't leave the removals done.
    for (const e of put) if (!e.id && !Number.isFinite(e.tick)) throw new Error("A new tempo point needs a tick.");
    return this.retempo(() => {
      for (const id of remove) tm.delete(id);
      for (const e of put) {
        const was = e.id ? map.points.find((p) => p.id === e.id) : undefined;
        if (e.id && !was) continue;
        const tick = Math.max(1, Math.round(e.tick ?? was!.tick)), bpm = Math.min(MAX_BPM, Math.max(MIN_BPM, e.bpm ?? was?.bpm ?? map.bpmAt(tick)));
        const id = e.id ?? newId();
        tm.set(id, [tick, Math.round(bpm * 100) / 100, (e.ramp ?? was?.ramp) ? 1 : 0]);
        if (!e.id) made.push(id);
      }
    }, made);
  }
  /** Time signature changes: put [bar, n, d] (an id to change one), remove ids. Clips keep their ticks; bars follow. */
  editSigs(put: { id?: string; bar: number; n: number; d: number }[], remove: string[] = []) {
    if (this.shut("tempo")) return;
    const sm = this.doc.getMap("sigs");
    for (const id of remove) sm.delete(id);
    for (const e of put) {
      // One change per bar: a new one on a bar that has one replaces it.
      const same = this.tempoMap().sigs.find((x) => x.bar === e.bar && x.id !== e.id);
      if (same) sm.delete(same.id);
      sm.set(e.id ?? newId(), [Math.max(1, Math.round(e.bar)), Math.min(32, Math.max(1, Math.round(e.n))), e.d]);
    }
    this.doc.commit();
  }
  /** Runs a tempo edit, then moves what keeps its time to the same time under the new map. Commits. */
  private retempo<T>(edit: () => void, out?: T): T {
    const old = this.tempoMap();
    edit();
    const next = this.tempoMap();
    if (next.sig() !== old.sig()) this.keepTimes(old, next);
    this.doc.commit();
    return out as T;
  }
  /**
   * After a tempo change from map `old` to `next`: moves what keeps its time
   * (Time tracks' clips, take copies and automation, spotted and guide clips,
   * locked sections) to the tick that is the same time under `next`. Clips
   * also get their exact frame (Clip.tf). Doesn't commit.
   */
  keepTimes(old: TempoMap, next: TempoMap) {
    const to = (t: number) => Math.max(0, Math.round(next.tickAt(old.frameAt(t))));
    const hash = this.mapHash(next), oldHash = this.mapHash(old);
    const guide = this.pictureGuide();
    const timed = new Set(this.tracks().filter((t) => t.timebase === "time" || t.id === guide).map((t) => t.id));
    for (const c of this.clips()) {
      if (!c.spot && !timed.has(c.span.t)) continue;
      const f = c.tf && c.tf[0] === c.span.s && c.tf[2] === oldHash ? c.tf[1] : Math.round(old.frameAt(c.span.s));
      const s = Math.max(0, Math.round(next.tickAt(f)));
      const m = this.clip(c.id);
      m?.set("span", this.stored(c.id, { ...c.span, s }));
      m?.set("tf", [s, Math.max(0, f), hash]);
    }
    for (const t of this.tracks()) {
      if (!timed.has(t.id)) continue;
      const d = this.trackNode(t.id)!.data;
      for (const c of t.comps) d.set(`cmp:${c.id}`, { s: to(c.s), e: to(c.e), lane: c.lane, at: c.at });
    }
    // Written ranges are settled against the old timeline first: moved points must not land inside a range that never covered them.
    if (timed.size) this.settleAuto();
    const pts = this.doc.getMap("autoPts");
    for (const id of pts.keys()) {
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      const d = this.shiftOf(id);
      if (p && timed.has(p[0].slice(0, p[0].lastIndexOf("/")))) pts.set(id, [p[0], to(p[1] + d) - d, p[2], p[3] ?? 0]);
    }
    for (const m of this.markers()) if (m.time) this.moveMarker(m, to(m.tick));
    // Comments keep their time with a picture (as sections do) or on a Time track.
    if (this.video()) this.shiftComments(to);
    else this.shiftComments(to, [...timed]);
  }
  /** Marks clips spotted to the picture (see Clip.spot). */
  setSpotted(ids: string[]) {
    for (const id of ids) this.clip(id)?.set("spot", true);
    this.doc.commit();
  }
}

export const warpValue = (w: Warp) => [w.on, w.mode, w.transpose, w.formants];
export function readWarp(v: unknown): Warp | null {
  const w = peer.or(peer.warp, v, null);
  // A mode from a newer page plays as Complex here.
  return w ? { on: w[0], mode: WARP_MODES.some((x) => x.id === w[1]) ? (w[1] as WarpMode) : "complex", transpose: w[2], formants: w[3] } : null;
}
/** A clip map's warp markers (`wm:<frame>` keys). */
function readProc(v: unknown): ClipProc | null {
  const pv = peer.or(peer.proc, v, null);
  return pv && pv.on <= pv.steps.length ? pv : null;
}
/** A clip's offered sounds and the one it plays (./offers.ts). */
function readOffers(c: LoroMap): Pick<Clip, "offers" | "offerOn"> {
  const offers = peer.or(peer.soundOffers, c.get("offers"), []);
  if (!offers.length) return {};
  const on = c.get("offerOn");
  return { offers, offerOn: typeof on === "string" && offers.some((x) => x.id === on) ? on : offers[0].id };
}
export const markersOf = (m: LoroMap): WarpMarker[] => readMarkers(m.keys().map((k) => [k, m.get(k)] as [string, unknown]));

/** A track's slots in chain order (see FxSlot), from slot maps or the older whole-chain value. */
function readFx(d: LoroMap): FxSlot[] {
  const out: FxSlot[] = [];
  for (const k of d.keys()) {
    if (!k.startsWith("fx:")) continue;
    const m = d.get(k);
    if (!(m instanceof LoroMap) || m.get("deleted")) continue;
    const params: Record<string, number> = {};
    for (const pk of m.keys()) {
      if (!pk.startsWith("p:")) continue;
      const v = peer.or(peer.unit, m.get(pk), null);
      if (v !== null) params[pk.slice(2)] = v;
    }
    out.push({
      key: k.slice(3), plugin: peer.or(peer.str, m.get("plugin"), ""), name: peer.or(peer.str, m.get("name"), ""),
      vendor: peer.or(peer.str, m.get("vendor"), ""), format: peer.or(peer.str, m.get("format"), ""),
      bypass: !!m.get("bypass"), state: peer.or(peer.str, m.get("state"), null), stateHash: peer.or(peer.sha256, m.get("sh"), null),
      by: peer.or(peer.str, m.get("by"), ""),
      pos: peer.or(peer.num, m.get("pos"), 0), params, info: peer.or(peer.paramInfo, m.get("info"), null),
      rack: peer.or(peer.str, m.get("rack"), null),
      look: { kind: peer.or(peer.str, m.get("kind"), null), knobs: peer.or(peer.knobs, m.get("knobs"), null) },
      preset: peer.or(peer.presetRef, m.get("preset"), null),
      folded: !!m.get("folded"),
      ...(m.get("inst") === true ? { inst: true } : {}),
      ...(m.get("kit") === true ? { kit: true, pads: { mute: peer.or(peer.keys, m.get("padMute"), []), solo: peer.or(peer.keys, m.get("padSolo"), []) } } : {}),
      was: peer.or(peer.surfWas, m.get("was"), null),
      ...(m.get("offers") !== undefined ? { offers: peer.or(peer.soundOffers, m.get("offers"), []), padOn: peer.or(peer.padOn, m.get("padOn"), {}) } : {}),
    });
  }
  const legacy = out.length ? null : peer.or(peer.legacyFx, d.get("fx"), null);
  if (legacy) return legacy.map((s, i) => ({ ...s, stateHash: null, pos: i, params: {}, info: null, rack: null, look: { kind: null, knobs: null }, preset: null, folded: false, was: null }));
  // A slot naming a rack that is gone plays on its own.
  for (const s of out) {
    const r = s.rack ? d.get(`rack:${s.rack}`) : null;
    if (s.rack && (!(r instanceof LoroMap) || r.get("deleted"))) s.rack = null;
  }
  out.sort((a, b) => a.pos - b.pos || (a.key < b.key ? -1 : 1));
  // A rack's slots play together, at its first slot's place (see FxRack).
  const chain: FxSlot[] = [];
  for (const s of out) {
    if (chain.includes(s)) continue;
    chain.push(...(s.rack ? out.filter((x) => x.rack === s.rack) : [s]));
  }
  return chain;
}

/** A track's racks that hold at least one slot, in chain order. */
function readRacks(d: LoroMap): FxRack[] {
  const fx = readFx(d);
  const ids = [...new Set(fx.map((s) => s.rack).filter((r): r is string => !!r))];
  return ids.map((id) => {
    const m = d.get(`rack:${id}`) as LoroMap;
    const members = new Set(fx.filter((s) => s.rack === id).map((s) => s.key));
    const macros: Macro[] = Array.from({ length: MACROS }, (_, n) => ({
      v: peer.or(peer.unit, m.get(`mv:${n}`), 0), name: peer.or(peer.str, m.get(`mn:${n}`), null), maps: [] }));
    for (const k of m.keys()) {
      if (!k.startsWith("map:")) continue;
      // map:<n>:<slot>:<param id>; a slot that left the rack or is gone keeps no mapping
      const a = k.indexOf(":", 4), b = k.indexOf(":", a + 1);
      const n = Number(k.slice(4, a)), slot = k.slice(a + 1, b), r = peer.or(peer.range, m.get(k), null);
      if (a <= 4 || b < 0 || !macros[n] || !members.has(slot) || !r) continue;
      macros[n].maps.push({ slot, param: k.slice(b + 1), min: r[0], max: r[1] });
    }
    return { id, name: peer.or(peer.str, m.get("name"), "Rack"), bypass: !!m.get("bypass"), folded: !!m.get("folded"),
      showMacros: m.get("macros") !== false, showDevices: m.get("devices") !== false,
      macroCount: Math.max(0, Math.min(MACROS, Math.round(peer.or(peer.num, m.get("mc"), 0)))), macros, preset: peer.or(peer.presetRef, m.get("preset"), null) };
  });
}

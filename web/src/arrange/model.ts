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

import { LoroDoc, LoroMap, LoroTree, type LoroEvent, type LoroEventBatch, type LoroTreeNode, type TreeID } from "loro-crdt/web";
import * as peer from "./peer";
import { nearestRate, RATES, type Rate } from "./timecode";
import { readMarkers, WarpMap, type WarpMarker } from "./warpmap";
import { PPQ, TempoMap, type SigChange, type TempoPoint } from "./tempomap";

export { PPQ }; // 4 ms at 48 kHz (PUX-69)

export type Span = { t: string; s: number; o: number; n: number }; // ticks, frames, frames
/** "lin", "eqp", or a bend from -1 (slow start) to 1 (fast start), 0 straight: Live's fade diamond. */
export type FadeShape = "lin" | "eqp" | number;
export type Fades = [number, number, FadeShape, FadeShape];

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

/** A saved parameter: `steps` is how many values it has when it steps (2: on/off), absent when smooth. */
export type FxParamInfo = { id: string; name: string; unit: string; text: string; steps?: number };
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
export const TRACK_ROLES = ["drums", "bass", "chords", "lead", "pad"] as const;
export type TrackRole = (typeof TRACK_ROLES)[number];
export type Timebase = "bars" | "time";
export type Send = [db: number, pre: boolean];
export const MAX_RETURNS = 4;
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
/** A MIDI clip's source runs at this tempo: its frames and ticks are one fixed ratio apart. */
export const MIDI_BPM = 120;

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
/**
 * A point on a clip's gain line, one atomic value `gp` per clip: the source
 * frame it sits on (so trimming, splitting and copying keep it on the same
 * sound) and dB on top of the clip's gain, so the Gain field moves the whole
 * line. Straight in dB between points, flat before the first and after the
 * last (engine: daw/player.h GainEnv).
 */
export type GainPt = [f: number, db: number];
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
/** A clip's own color: a track color index, else null. */
export function clipColor(v: unknown): number | null {
  return Number.isInteger(v) && (v as number) >= 0 && (v as number) < 12 ? (v as number) : null;
}

/** A track's id: the one kept in its data, else its tree id (see Model.node). */
const nodeKey = (n: LoroTreeNode): string => peer.or(peer.str, n.data.get("id"), n.id);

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
  sig(): [number, number] { return this.held("sig", () => peer.or(peer.sig, this.meta.get("sig"), [4, 4])); }
  /** The tick heard on frame n of the song. */
  framesToTicks(n: number): number { return this.tempoMap().tickAt(n); }
  /** The frame of the song tick t is heard on. */
  ticksToFrames(t: number): number { return Math.round(this.tempoMap().frameAt(t)); }
  bpmAt(t: number): number { return this.tempoMap().bpmAt(t); }
  /** A song position as bars.beats.sixteenths (1.1.1 is the start), through the signature changes. */
  barsText(t: number): string {
    const p = this.tempoMap().pos(t), bt = (PPQ * 4) / p.d;
    return `${p.bar + 1}.${p.beat + 1}.${Math.floor(p.ticks / (bt / 4)) + 1}`;
  }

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
  /** Roots Session View's reads (session.ts) don't look at: a track's mute or name keeps its clips as read (panels-bench). */
  private static readonly NOT_SESSION = new Set(["structure", "comments", "notes", "files", "folders", "markers"]);
  private sessionEdits = 0;
  /** Roots the track headers don't read (with Delete Time's counters). */
  private static readonly CLIP_ROOTS = new Set(["clips", "markers", "files", "folders", "comments", "notes"]);
  private trackEdits = 0;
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
  private shapes = 0;
  /** Changes whenever what the doc reads as may have: for other readers' caches (session.ts). */
  stamp(): string { return `${this.doc.opCount()}+${this.doc.getPendingTxnLength()}+${this.batches}`; }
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
  private timebaseOf(id: string, tb: unknown): Timebase {
    const v = this.video(), g = peer.or(peer.videoGuide, this.meta.get("videoGuide"), null);
    if (v && g?.id === v.id && g.track === id) return "time";
    return tb === "bars" || tb === "time" ? tb : v ? "time" : "bars";
  }
  /** The deepest level a track can sit at: walk() reads no further, so a deeper one would vanish from track lists and routing. */
  private static readonly MAX_DEPTH = 8;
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
  /**
   * Comments on a time (they live in the comments doc, collab.ts): their ids,
   * stored start and track. Delete Time, Insert Silence and tempo changes move
   * them with the same `dt:<id>` counters, kept in the song so Undo puts them back.
   */
  timeComments: () => { id: string; s: number; track: string | null }[] = () => [];
  /** How far Delete Time, Insert Silence and tempo changes moved a time comment. */
  commentShift(id: string): number { return this.shiftOf(id); }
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
  markers(): Marker[] { return this.cached("markers", () => this.readMarkers()); }
  /** Per laneRef, written ranges and the points they hide (readAuto). */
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
  lengthTicks(c: Clip): number { return this.srcToTicks(c, c.span.n); }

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
  /**
   * The last edit a protected track turned away, for the page's toast: an
   * edit there does nothing (nothing is written), so the guards below run
   * before any write. The page reads and clears it.
   */
  refused: { track: string; by: string; id: string } | null = null;
  // The highest creation stamp, read again only when the doc has no unsaved
  // writes and has changed; this model's own unsaved clips follow lastCt, so
  // a mass edit doesn't walk every clip ever made for each clip it adds
  // (2026-10-29 undo audit).
  /** Source frames per tick of a MIDI clip (its steady MIDI_BPM source). */
  midiFramesPerTick(): number { return (60 / MIDI_BPM / PPQ) * this.rate(); }
  /** Notes an agent's last editNotes left alone because they're locked. */
  lockedOut = 0;
  /** Where a MIDI clip's source tick sits on the timeline (ticks), and back. */
  midiTickOnTimeline(c: Clip, srcTick: number): number { return c.span.s + srcTick - c.span.o / this.midiFramesPerTick(); }
  /**
   * The working clips by lane, sorted by start, for an edit that clears under
   * many clips at once (placeClips, pasteClips): each clear asks only its
   * lane's clips near it, not every clip (Select All and nudge was quadratic).
   * Built before the clears write, leaving out `keep` (the placed clips);
   * a clear only shortens or removes the clips it finds, and the pieces it
   * splits off are listed in `extra`. `rank` keeps the clears in creation
   * order, as the walk over all of them went.
   */

  // ---------- Picture track ----------

  video(): Video | null { return peer.or(peer.video, this.meta.get("video"), null); }
  videoRate(): Rate {
    const r = peer.or(peer.videoRate, this.meta.get("videoRate"), null);
    return r ? nearestRate(r[0], r[1]) : RATES[0].rate;
  }
  /** Where the picture's first frame plays, in seconds of the song. */
  videoAt(): number { return Math.max(0, peer.or(peer.num, this.meta.get("videoAt"), 0)); }
  /** The shared copy of the project's video, if someone shared one. */
  videoCopy(): VideoCopy | null {
    const v = this.video(), c = peer.or(peer.videoCopy, this.meta.get("videoCopy"), null);
    return v && c && c.id === v.id ? c : null;
  }
}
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

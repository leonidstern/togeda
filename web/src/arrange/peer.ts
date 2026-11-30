// The project doc holds whatever collaborators' browsers wrote, and a buggy
// or hostile client can write any value (Leo 2026-10-27: Zod at the trust
// boundaries). The model reads every field through these checks: a clip or
// marker with an unusable value is skipped, and a bad setting falls back to
// its default, so the page and engine never see NaN, strings for numbers or
// broken tuples. Nothing is rewritten: the doc keeps what the peer wrote,
// and a later valid edit wins as usual.

import * as z from "zod/mini";

const finite = z.number();
export const span = z.object({
  t: z.string(), s: finite, o: z.number().check(z.gte(0)), n: z.number().check(z.gt(0)),
});
const shape = z.union([z.enum(["lin", "eqp"]), z.number().check(z.gte(-1), z.lte(1))]);
export const fades = z.tuple([z.number().check(z.gte(0)), z.number().check(z.gte(0)), shape, shape]);
/** A count of frames, as a clip's crossfade `xf`. */
export const frames = z.number().check(z.gte(0));
export const lane = z.object({ name: z.string(), by: z.string(), src: z.string(), n: finite });
/** A range copied from a take to the main track (model.ts Comp): ticks, the lane, when (later wins). */
export const comp = z.object({ s: finite, e: finite, lane: z.string(), at: finite });
/** A send to a return: [dB, pre-fader]. */
export const send = z.tuple([finite, z.optional(z.unknown())]);
/** A clip's warp settings: [on, mode, transpose in semitones, formants] (model.ts Warp). */
export const warp = z.tuple([z.boolean(), z.string(), z.number().check(z.gte(-48), z.lte(48)), z.boolean()]);
/** A clip's gain line points (Pro Tools' clip gain): [source frame, dB on top of the clip's gain], at most 1,000. */
export const gainPts = z.array(z.tuple([z.number().check(z.gte(0)), z.number().check(z.gte(-96), z.lte(48))])).check(z.maxLength(1000));
/** An automation point in the root `autoPts` (automation.md AUT-11): [laneRef, tick, value, sub]. The tick is less its Delete Time shift (model.ts shifts), so it can be below 0. */
export const autoPt = z.tuple([z.string(), z.int(), finite, z.optional(z.int().check(z.gte(0), z.lte(3)))]);
/**
 * A written range in the root `autoWr` (a Touch or Latch pass, Write to
 * Selection): [laneRef, from tick, to tick, its point ids]. Points someone
 * else wrote in it at the same time are hidden; the next edit of the lane
 * deletes them and the range (model.ts settleAuto).
 */
export const autoWr = z.tuple([z.string(), finite, finite, z.array(z.string())]);
export const autoMeta = z.object({ read: z.optional(z.boolean()) });
/** Protect Track's key (model.ts Protection). */
export const protection = z.object({ by: z.string(), name: z.string(), at: finite });
/** A section marker; its tick is less its Delete Time shift (model.ts shifts), so it can be below 0. `lock`: kept at its time (model.ts Marker.time). */
export const marker = z.object({ tick: finite, name: z.string(), lock: z.optional(z.boolean()), color: z.optional(z.number()) });
/** A Project Audio file everyone in the project sees, and the folders they sit in (Leo 2026-10-27). */
export const file = z.object({
  name: z.string(), frames: z.number().check(z.gte(0)), folder: z.nullable(z.string()),
  by: z.string(), at: z.number(), deleted: z.optional(z.boolean()),
  /** Its BWF time stamp, seconds since midnight (bwf.ts). */
  stamp: z.optional(z.number().check(z.gte(0), z.lte(86400 * 2))),
});
export const folder = z.object({ name: z.string(), pos: z.number() });
/** The picture track's video (model.ts Video): the file each person links on their own computer. */
export const video = z.object({
  id: z.string(), name: z.string().check(z.maxLength(255)), size: z.number().check(z.gte(0)),
  dur: z.number().check(z.gte(0), z.lte(86400)), w: z.int().check(z.gte(0)), h: z.int().check(z.gte(0)),
  tc: z.int().check(z.gte(0), z.lt(86400 * 60)), by: z.string(),
  code: z.catch(z.optional(z.enum(["svg", "html"])), undefined),
  src: z.catch(z.optional(z.string().check(z.maxLength(2000), z.regex(/^https:\/\//))), undefined),
});
/** Its frame rate: [frames per second, drop frame]. */
export const videoRate = z.tuple([z.number().check(z.gte(10), z.lte(120)), z.boolean()]);
/** The song's start timecode with no picture (model.ts startTc): frames at its rate, and the rate. */
export const startTc = z.tuple([z.number().check(z.gte(0), z.lte(120 * 86400)), z.number().check(z.gte(10), z.lte(120)), z.boolean()]);
/** Where cuts in the picture are, in seconds of the video, at most 5,000. */
export const videoCuts = z.object({ id: z.string(), at: z.array(z.number().check(z.gte(0))).check(z.maxLength(5000)) });
/** The shared 720p copy of a video (model.ts VideoCopy): stored by its SHA-256 like audio. */
export const videoCopy = z.object({
  id: z.string(), hash: z.string().check(z.regex(/^[0-9a-f]{64}$/)), size: z.number().check(z.gt(0), z.lte(2e9)),
  w: z.int().check(z.gt(0), z.lte(4096)), h: z.int().check(z.gt(0), z.lte(4096)), by: z.string(),
});
/** Who asked for the copy of a video (model.ts videoAsks), at most 100 people. */
export const videoAsk = z.object({ id: z.string(), by: z.array(z.string()).check(z.maxLength(100)) });
/** The picture's cuts kept side by side (model.ts videoVersions), at most 50, each with its marks and copy. */
export const videoVersions = z.array(z.object({
  v: video, cuts: z.nullable(z.array(z.number().check(z.gte(0))).check(z.maxLength(5000))), copy: z.nullable(videoCopy),
})).check(z.maxLength(50));
/** The audio track holding a video's own sound (model.ts videoGuide). */
export const videoGuide = z.object({ id: z.string(), track: z.string() });
/** The track with the head and tail pops (model.ts videoPops). */
export const videoPops = z.object({ track: z.string() });
export const paramInfo = z.array(z.object({ id: z.string(), name: z.string(), unit: z.string(), text: z.string(), steps: z.optional(z.int().check(z.gte(2), z.lte(1 << 20))) }));
/** A macro mapping's range: [min, max], 0..1 each (model.ts MacroMap). */
export const range = z.tuple([z.number().check(z.gte(0), z.lte(1)), z.number().check(z.gte(0), z.lte(1))]);
/** A rack or plug-in preset (model.ts PresetBody): from the account (presets.ts) or kept in the project (PresetRef). */
const presetSlot = z.object({
  plugin: z.string(), name: z.string(), vendor: z.string(), format: z.string(), bypass: z.boolean(),
  sh: z.nullable(z.string().check(z.regex(/^[0-9a-f]{64}$/))),
  params: z.record(z.string(), z.number().check(z.gte(0), z.lte(1))),
  info: z.nullable(paramInfo),
  look: z.object({ kind: z.nullable(z.string()), knobs: z.nullable(z.array(z.string()).check(z.maxLength(16))) }),
});
const presetMacro = z.object({
  v: z.number().check(z.gte(0), z.lte(1)), name: z.nullable(z.string()),
  maps: z.array(z.object({ slot: z.int().check(z.gte(0)), param: z.string(), min: z.number().check(z.gte(0), z.lte(1)), max: z.number().check(z.gte(0), z.lte(1)) })).check(z.maxLength(512)),
});
export const presetBody = z.object({
  v: z.literal(1),
  slots: z.array(presetSlot).check(z.minLength(1), z.maxLength(64)),
  rack: z.nullable(z.object({ name: z.string(), bypass: z.boolean(), showMacros: z.boolean(), macros: z.array(presetMacro).check(z.maxLength(8)) })),
});
export const presetRef = z.object({
  id: z.nullable(z.string()), name: z.string(), by: z.string(), factory: z.optional(z.boolean()), base: z.nullable(presetBody), folder: z.optional(z.string()),
});
/** Before surfing (model.ts SurfWas): a slot's settings from before its last preset surf, by hash or inline. */
export const surfWas = z.object({
  sh: z.nullable(z.string().check(z.regex(/^[0-9a-f]{64}$/))), st: z.nullable(z.string()),
  p: z.record(z.string(), z.number().check(z.gte(0), z.lte(1))), name: z.nullable(z.string()),
});
/**
 * Sound options an agent offered (offers.ts, Leo 2026-11-30 "do recs" on the sound options page): on a plug-in slot
 * (settings inline or by hash, with values), a kit pad (`pad`, a file) or a clip (a file and where in it), at most 9
 * a place (8 and the original). Levels and places are checked; names are short text.
 */
const sha = z.string().check(z.regex(/^[0-9a-f]{64}$/));
export const soundOffer = z.object({
  id: z.string().check(z.maxLength(64)), name: z.string().check(z.maxLength(120)), by: z.string().check(z.maxLength(120)), at: finite,
  why: z.optional(z.string().check(z.maxLength(300))), credit: z.optional(z.string().check(z.maxLength(300))),
  st: z.optional(z.string()), sh: z.optional(sha), p: z.optional(z.record(z.string(), z.number().check(z.gte(0), z.lte(1)))),
  pad: z.optional(z.int().check(z.gte(0), z.lte(127))),
  b: z.optional(sha), o: z.optional(z.number().check(z.gte(0))),
  wb: z.optional(z.nullable(z.number().check(z.gte(20), z.lte(999)))), ch: z.optional(z.nullable(z.int().check(z.gte(0)))),
  wm: z.optional(z.array(z.object({ f: z.number().check(z.gte(0)), b: finite })).check(z.maxLength(1000))),
  db: z.optional(z.number().check(z.gte(-60), z.lte(60))),
  bars: z.optional(z.tuple([finite, finite])),
});
export const soundOffers = z.array(soundOffer).check(z.maxLength(9));
/** A kit's pads and which offered sound each plays (offers.ts): pad key → offer id. */
export const padOn = z.record(z.string(), z.string());
export const legacyFx = z.array(z.object({
  key: z.string(), plugin: z.string(), name: z.string(), vendor: z.string(), format: z.string(),
  bypass: z.boolean(), state: z.nullable(z.string()), by: z.string(),
}));

/** A clip's processing (Process Clip, model.ts ClipProc): the original file, the steps on it, and how many play. */
const procStep = z.object({
  b: z.string(), at: z.number().check(z.gte(0)), n: z.number().check(z.gt(0)),
  p: z.object({ id: z.string(), name: z.string(), vendor: z.string(), format: z.string() }),
  sh: z.nullable(z.string()), st: z.nullable(z.string()), v: z.record(z.string(), z.number()),
  by: z.string(), t: z.number(),
});
export const proc = z.object({ ob: z.string(), ch: z.optional(z.nullable(z.int().check(z.gte(0)))), on: z.int().check(z.gte(0)), steps: z.array(procStep).check(z.maxLength(32)) });

export const str = z.string();
/** A SHA-256 in hex: plug-in settings in the bucket (model.ts FxSlot `sh`). */
export const sha256 = z.string().check(z.regex(/^[0-9a-f]{64}$/));
/** A device's knobs (Configure): parameter ids. */
export const knobs = z.array(z.string()).check(z.maxLength(16));
/** A kit's muted or soloed pads (model.ts FxSlot `pads`): keys. */
export const keys = z.array(z.int().check(z.gte(0), z.lte(127))).check(z.maxLength(128));
export const num = finite;
export const bool = z.boolean();
export const int = z.int();
export const unit = z.number().check(z.gte(0), z.lte(1));
export const pan = z.number().check(z.gte(-1), z.lte(1));
export const bpm = z.number().check(z.gte(20), z.lte(999));
export const rate = z.number().check(z.gte(8000), z.lte(384_000));
export const sig = z.tuple([z.int().check(z.gte(1), z.lte(32)), z.literal([1, 2, 4, 8, 16, 32])]);
/** A tempo point in the root `tempo` map (tempomap.ts TempoPoint): [tick after 0, BPM, 1 = ramp into it]. */
export const tempoPt = z.tuple([z.number().check(z.gt(0), z.lte(2 ** 40)), bpm, z.optional(z.int().check(z.gte(0), z.lte(1)))]);
/** A time signature change in the root `sigs` map (tempomap.ts SigChange): [bar after 0, beats, note value]. */
export const sigChange = z.tuple([z.int().check(z.gt(0), z.lte(1_000_000)), z.int().check(z.gte(1), z.lte(32)), z.literal([1, 2, 4, 8, 16, 32])]);
/** A Time track clip's exact place (model.ts Clip.tf): [its start tick, the frame, the tempo map it was worked out under]. */
export const timeAnchor = z.tuple([z.number(), z.number().check(z.gte(0)), z.string().check(z.maxLength(16))]);

/** The value if it matches, else the fallback. */
export function or<S extends z.ZodMiniType, F>(schema: S, value: unknown, fallback: F): z.output<S> | F {
  if (value === undefined || value === null) return fallback;
  const r = schema.safeParse(value);
  return r.success ? r.data : fallback;
}

/** The value if it matches, else undefined (and one warning per doc key). */
const warned = new Set<string>();
export function valid<S extends z.ZodMiniType>(schema: S, value: unknown, where: string): z.output<S> | undefined {
  const r = schema.safeParse(value);
  if (r.success) return r.data;
  if (!warned.has(where)) { warned.add(where); console.warn(`Project: skipped ${where}, a collaborator wrote a value the page can't use`); }
  return undefined;
}

// Comments live in their own doc (collab.ts), written by anyone who can comment.
// A range is e (time) or dl, its length in ticks (clip); "song" has no time.
// A piece (collab.ts Piece) says what in that place; one the page can't read is dropped, not the comment.
const pieceName = z.string().check(z.maxLength(200));
const piece = z.catch(z.optional(z.discriminatedUnion("k", [
  z.object({ k: z.literal("notes"), ids: z.array(z.string().check(z.maxLength(40))).check(z.minLength(1), z.maxLength(2000)) }),
  z.object({ k: z.literal("track") }),
  z.object({ k: z.literal("fx"), slot: pieceName, name: pieceName }),
  z.object({ k: z.literal("lane"), target: pieceName, name: pieceName }),
  z.object({ k: z.literal("slot"), track: pieceName, scene: pieceName, name: pieceName }),
  z.object({ k: z.literal("scene"), scene: pieceName, name: pieceName }),
  // A spot on the picture (Leo 2026-11-29, pins on the picture): parts of the picture's width and height, w and h 0 for a point.
  z.object({ k: z.literal("spot"), x: unit, y: unit, w: unit, h: unit }),
])), undefined);
const anchor = z.discriminatedUnion("k", [
  z.object({ k: z.literal("clip"), clip: z.string(), dt: finite, dl: z.optional(z.nullable(finite)), piece }),
  z.object({ k: z.literal("time"), s: z.number().check(z.gte(0)), e: z.nullable(finite), track: z.nullable(z.string()), piece }),
  z.object({ k: z.literal("song"), piece }),
]);
/** User ids named with @ (CD-90: only the author changes them). */
const mentions = z.pipe(z.optional(z.array(z.string())), z.transform((v) => v ?? []));
/** A voice note (voice.ts): the blob, seconds, media type and wave digits; a bad one is dropped, not the comment. */
const voice = z.catch(z.nullable(z.optional(z.object({
  h: sha256, s: z.number().check(z.gt(0), z.lte(61)), t: z.string().check(z.regex(/^audio\/(webm|ogg|mp4)$/)), w: z.string().check(z.regex(/^[0-9]{1,64}$/)),
}))), null);
/** Who wrote it, on a clean copy's comment made by someone else (cleanCopy.ts); shown as "Originally by …". */
const orig = z.catch(z.optional(z.object({ id: z.string(), name: z.nullable(z.string()) })), undefined);
/** An agent's question as choices to tap (Ask Agent, labit's --choice): one short line each, its recommendation. */
const choices = z.catch(z.optional(z.array(z.object({ label: z.string().check(z.maxLength(200)), hint: z.optional(z.string().check(z.maxLength(200))) })).check(z.maxLength(6))), undefined);
const reply = z.object({ author: z.string(), at: finite, body: z.string(), mentions, voice, orig, deleted: z.optional(z.unknown()),
  choices, recommend: z.catch(z.optional(z.int()), undefined) });
export const thread = z.object({
  author: z.string(), at: finite, body: z.string(), anchor, mentions, voice, orig,
  /** "<comment or reply id>|<user>": an emoji, or null once taken back. */
  reactions: z.optional(z.record(z.string(), z.nullable(z.string()))),
  resolved: z.nullable(z.optional(z.object({ by: z.string(), at: finite }))),
  editedAt: z.nullable(z.optional(finite)), deleted: z.optional(z.unknown()),
  replies: z.optional(z.record(z.string(), z.unknown())),
  /** What an agent is on now in this thread (labit's --progress line); its next answer clears it. */
  progress: z.catch(z.nullable(z.optional(z.object({ by: z.string(), text: z.string().check(z.maxLength(300)), at: finite }))), null),
  /** An agent's suggestion on a spot: Do It asks it to make the change. */
  suggest: z.catch(z.optional(z.boolean()), undefined),
  /** The project's frontiers when it was written (what the person heard). */
  heard: z.catch(z.optional(z.array(z.object({ peer: z.string().check(z.maxLength(40)), counter: z.int() })).check(z.maxLength(64))), undefined),
});
export { reply };

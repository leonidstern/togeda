import * as z from "zod/mini";
const finite = z.number();
const span = z.object({
  t: z.string(),
  s: finite,
  o: z.number().check(z.gte(0)),
  n: z.number().check(z.gt(0))
});
const shape = z.union([z.enum(["lin", "eqp"]), z.number().check(z.gte(-1), z.lte(1))]);
const fades = z.tuple([z.number().check(z.gte(0)), z.number().check(z.gte(0)), shape, shape]);
const frames = z.number().check(z.gte(0));
const lane = z.object({ name: z.string(), by: z.string(), src: z.string(), n: finite });
const comp = z.object({ s: finite, e: finite, lane: z.string(), at: finite });
const send = z.tuple([finite, z.optional(z.unknown())]);
const warp = z.tuple([z.boolean(), z.string(), z.number().check(z.gte(-48), z.lte(48)), z.boolean()]);
const gainPts = z.array(z.tuple([z.number().check(z.gte(0)), z.number().check(z.gte(-96), z.lte(48))])).check(z.maxLength(1e3));
const autoPt = z.tuple([z.string(), z.int(), finite, z.optional(z.int().check(z.gte(0), z.lte(3)))]);
const autoWr = z.tuple([z.string(), finite, finite, z.array(z.string())]);
const autoMeta = z.object({ read: z.optional(z.boolean()) });
const protection = z.object({ by: z.string(), name: z.string(), at: finite });
const marker = z.object({ tick: finite, name: z.string(), lock: z.optional(z.boolean()), color: z.optional(z.number()) });
const file = z.object({
  name: z.string(),
  frames: z.number().check(z.gte(0)),
  folder: z.nullable(z.string()),
  by: z.string(),
  at: z.number(),
  deleted: z.optional(z.boolean()),
  /** Its BWF time stamp, seconds since midnight (bwf.ts). */
  stamp: z.optional(z.number().check(z.gte(0), z.lte(86400 * 2)))
});
const folder = z.object({ name: z.string(), pos: z.number() });
const video = z.object({
  id: z.string(),
  name: z.string().check(z.maxLength(255)),
  size: z.number().check(z.gte(0)),
  dur: z.number().check(z.gte(0), z.lte(86400)),
  w: z.int().check(z.gte(0)),
  h: z.int().check(z.gte(0)),
  tc: z.int().check(z.gte(0), z.lt(86400 * 60)),
  by: z.string(),
  code: z.catch(z.optional(z.enum(["svg", "html"])), void 0),
  src: z.catch(z.optional(z.string().check(z.maxLength(2e3), z.regex(/^https:\/\//))), void 0)
});
const videoRate = z.tuple([z.number().check(z.gte(10), z.lte(120)), z.boolean()]);
const startTc = z.tuple([z.number().check(z.gte(0), z.lte(120 * 86400)), z.number().check(z.gte(10), z.lte(120)), z.boolean()]);
const videoCuts = z.object({ id: z.string(), at: z.array(z.number().check(z.gte(0))).check(z.maxLength(5e3)) });
const videoCopy = z.object({
  id: z.string(),
  hash: z.string().check(z.regex(/^[0-9a-f]{64}$/)),
  size: z.number().check(z.gt(0), z.lte(2e9)),
  w: z.int().check(z.gt(0), z.lte(4096)),
  h: z.int().check(z.gt(0), z.lte(4096)),
  by: z.string()
});
const videoVersions = z.array(z.object({
  v: video,
  cuts: z.nullable(z.array(z.number().check(z.gte(0))).check(z.maxLength(5e3))),
  copy: z.nullable(videoCopy)
})).check(z.maxLength(50));
const videoGuide = z.object({ id: z.string(), track: z.string() });
const videoPops = z.object({ track: z.string() });
const paramInfo = z.array(z.object({ id: z.string(), name: z.string(), unit: z.string(), text: z.string(), steps: z.optional(z.int().check(z.gte(2), z.lte(1 << 20))) }));
const range = z.tuple([z.number().check(z.gte(0), z.lte(1)), z.number().check(z.gte(0), z.lte(1))]);
const presetSlot = z.object({
  plugin: z.string(),
  name: z.string(),
  vendor: z.string(),
  format: z.string(),
  bypass: z.boolean(),
  sh: z.nullable(z.string().check(z.regex(/^[0-9a-f]{64}$/))),
  params: z.record(z.string(), z.number().check(z.gte(0), z.lte(1))),
  info: z.nullable(paramInfo),
  look: z.object({ kind: z.nullable(z.string()), knobs: z.nullable(z.array(z.string()).check(z.maxLength(16))) })
});
const presetMacro = z.object({
  v: z.number().check(z.gte(0), z.lte(1)),
  name: z.nullable(z.string()),
  maps: z.array(z.object({ slot: z.int().check(z.gte(0)), param: z.string(), min: z.number().check(z.gte(0), z.lte(1)), max: z.number().check(z.gte(0), z.lte(1)) })).check(z.maxLength(512))
});
const presetBody = z.object({
  v: z.literal(1),
  slots: z.array(presetSlot).check(z.minLength(1), z.maxLength(64)),
  rack: z.nullable(z.object({ name: z.string(), bypass: z.boolean(), showMacros: z.boolean(), macros: z.array(presetMacro).check(z.maxLength(8)) }))
});
const presetRef = z.object({
  id: z.nullable(z.string()),
  name: z.string(),
  by: z.string(),
  factory: z.optional(z.boolean()),
  base: z.nullable(presetBody),
  folder: z.optional(z.string())
});
const surfWas = z.object({
  sh: z.nullable(z.string().check(z.regex(/^[0-9a-f]{64}$/))),
  st: z.nullable(z.string()),
  p: z.record(z.string(), z.number().check(z.gte(0), z.lte(1))),
  name: z.nullable(z.string())
});
const sha = z.string().check(z.regex(/^[0-9a-f]{64}$/));
const soundOffer = z.object({
  id: z.string().check(z.maxLength(64)),
  name: z.string().check(z.maxLength(120)),
  by: z.string().check(z.maxLength(120)),
  at: finite,
  why: z.optional(z.string().check(z.maxLength(300))),
  credit: z.optional(z.string().check(z.maxLength(300))),
  st: z.optional(z.string()),
  sh: z.optional(sha),
  p: z.optional(z.record(z.string(), z.number().check(z.gte(0), z.lte(1)))),
  pad: z.optional(z.int().check(z.gte(0), z.lte(127))),
  b: z.optional(sha),
  o: z.optional(z.number().check(z.gte(0))),
  wb: z.optional(z.nullable(z.number().check(z.gte(20), z.lte(999)))),
  ch: z.optional(z.nullable(z.int().check(z.gte(0)))),
  wm: z.optional(z.array(z.object({ f: z.number().check(z.gte(0)), b: finite })).check(z.maxLength(1e3))),
  db: z.optional(z.number().check(z.gte(-60), z.lte(60))),
  bars: z.optional(z.tuple([finite, finite]))
});
const soundOffers = z.array(soundOffer).check(z.maxLength(9));
const padOn = z.record(z.string(), z.string());
const legacyFx = z.array(z.object({
  key: z.string(),
  plugin: z.string(),
  name: z.string(),
  vendor: z.string(),
  format: z.string(),
  bypass: z.boolean(),
  state: z.nullable(z.string()),
  by: z.string()
}));
const procStep = z.object({
  b: z.string(),
  at: z.number().check(z.gte(0)),
  n: z.number().check(z.gt(0)),
  p: z.object({ id: z.string(), name: z.string(), vendor: z.string(), format: z.string() }),
  sh: z.nullable(z.string()),
  st: z.nullable(z.string()),
  v: z.record(z.string(), z.number()),
  by: z.string(),
  t: z.number()
});
const proc = z.object({ ob: z.string(), ch: z.optional(z.nullable(z.int().check(z.gte(0)))), on: z.int().check(z.gte(0)), steps: z.array(procStep).check(z.maxLength(32)) });
const str = z.string();
const sha256 = z.string().check(z.regex(/^[0-9a-f]{64}$/));
const knobs = z.array(z.string()).check(z.maxLength(16));
const keys = z.array(z.int().check(z.gte(0), z.lte(127))).check(z.maxLength(128));
const num = finite;
const bool = z.boolean();
const int = z.int();
const unit = z.number().check(z.gte(0), z.lte(1));
const pan = z.number().check(z.gte(-1), z.lte(1));
const bpm = z.number().check(z.gte(20), z.lte(999));
const rate = z.number().check(z.gte(8e3), z.lte(384e3));
const sig = z.tuple([z.int().check(z.gte(1), z.lte(32)), z.literal([1, 2, 4, 8, 16, 32])]);
const tempoPt = z.tuple([z.number().check(z.gt(0), z.lte(2 ** 40)), bpm, z.optional(z.int().check(z.gte(0), z.lte(1)))]);
const sigChange = z.tuple([z.int().check(z.gt(0), z.lte(1e6)), z.int().check(z.gte(1), z.lte(32)), z.literal([1, 2, 4, 8, 16, 32])]);
const timeAnchor = z.tuple([z.number(), z.number().check(z.gte(0)), z.string().check(z.maxLength(16))]);
function or(schema, value, fallback) {
  if (value === void 0 || value === null) return fallback;
  const r = schema.safeParse(value);
  return r.success ? r.data : fallback;
}
const warned = /* @__PURE__ */ new Set();
function valid(schema, value, where) {
  const r = schema.safeParse(value);
  if (r.success) return r.data;
  if (!warned.has(where)) {
    warned.add(where);
    console.warn(`Project: skipped ${where}, a collaborator wrote a value the page can't use`);
  }
  return void 0;
}
const pieceName = z.string().check(z.maxLength(200));
const piece = z.catch(z.optional(z.discriminatedUnion("k", [
  z.object({ k: z.literal("notes"), ids: z.array(z.string().check(z.maxLength(40))).check(z.minLength(1), z.maxLength(2e3)) }),
  z.object({ k: z.literal("track") }),
  z.object({ k: z.literal("fx"), slot: pieceName, name: pieceName }),
  z.object({ k: z.literal("lane"), target: pieceName, name: pieceName }),
  z.object({ k: z.literal("slot"), track: pieceName, scene: pieceName, name: pieceName }),
  z.object({ k: z.literal("scene"), scene: pieceName, name: pieceName }),
  // A spot on the picture (Leo 2026-11-29, pins on the picture): parts of the picture's width and height, w and h 0 for a point.
  z.object({ k: z.literal("spot"), x: unit, y: unit, w: unit, h: unit })
])), void 0);
const anchor = z.discriminatedUnion("k", [
  z.object({ k: z.literal("clip"), clip: z.string(), dt: finite, dl: z.optional(z.nullable(finite)), piece }),
  z.object({ k: z.literal("time"), s: z.number().check(z.gte(0)), e: z.nullable(finite), track: z.nullable(z.string()), piece }),
  z.object({ k: z.literal("song"), piece })
]);
const mentions = z.pipe(z.optional(z.array(z.string())), z.transform((v) => v ?? []));
const voice = z.catch(z.nullable(z.optional(z.object({
  h: sha256,
  s: z.number().check(z.gt(0), z.lte(61)),
  t: z.string().check(z.regex(/^audio\/(webm|ogg|mp4)$/)),
  w: z.string().check(z.regex(/^[0-9]{1,64}$/))
}))), null);
const orig = z.catch(z.optional(z.object({ id: z.string(), name: z.nullable(z.string()) })), void 0);
const choices = z.catch(z.optional(z.array(z.object({ label: z.string().check(z.maxLength(200)), hint: z.optional(z.string().check(z.maxLength(200))) })).check(z.maxLength(6))), void 0);
const reply = z.object({
  author: z.string(),
  at: finite,
  body: z.string(),
  mentions,
  voice,
  orig,
  deleted: z.optional(z.unknown()),
  choices,
  recommend: z.catch(z.optional(z.int()), void 0)
});
const thread = z.object({
  author: z.string(),
  at: finite,
  body: z.string(),
  anchor,
  mentions,
  voice,
  orig,
  /** "<comment or reply id>|<user>": an emoji, or null once taken back. */
  reactions: z.optional(z.record(z.string(), z.nullable(z.string()))),
  resolved: z.nullable(z.optional(z.object({ by: z.string(), at: finite }))),
  editedAt: z.nullable(z.optional(finite)),
  deleted: z.optional(z.unknown()),
  replies: z.optional(z.record(z.string(), z.unknown())),
  /** What an agent is on now in this thread (labit's --progress line); its next answer clears it. */
  progress: z.catch(z.nullable(z.optional(z.object({ by: z.string(), text: z.string().check(z.maxLength(300)), at: finite }))), null),
  /** An agent's suggestion on a spot: Do It asks it to make the change. */
  suggest: z.catch(z.optional(z.boolean()), void 0),
  /** The project's frontiers when it was written (what the person heard). */
  heard: z.catch(z.optional(z.array(z.object({ peer: z.string().check(z.maxLength(40)), counter: z.int() })).check(z.maxLength(64))), void 0)
});
export {
  autoMeta,
  autoPt,
  autoWr,
  bool,
  bpm,
  comp,
  fades,
  file,
  folder,
  frames,
  gainPts,
  int,
  keys,
  knobs,
  lane,
  legacyFx,
  marker,
  num,
  or,
  padOn,
  pan,
  paramInfo,
  presetBody,
  presetRef,
  proc,
  protection,
  range,
  rate,
  reply,
  send,
  sha256,
  sig,
  sigChange,
  soundOffer,
  soundOffers,
  span,
  startTc,
  str,
  surfWas,
  tempoPt,
  thread,
  timeAnchor,
  unit,
  valid,
  video,
  videoCopy,
  videoCuts,
  videoGuide,
  videoPops,
  videoRate,
  videoVersions,
  warp
};

// Checks an import plan before anything is written to the project: a
// DAWproject file comes from anywhere, so every number that reaches the model
// must be finite and in range, and every list bounded. A bad clip, point or
// marker is left out and listed in the report; a bad tempo, track or master
// value fails the import with a message.

import * as z from "zod/mini";
import type { Plan } from "./read";

const finite = z.number();
const sec = z.number().check(z.gte(0), z.lte(24 * 3600));
const name = z.string().check(z.maxLength(1000));

const clip = z.object({
  file: z.string().check(z.maxLength(4096)), name, start: sec,
  length: z.number().check(z.gt(0), z.lte(24 * 3600)), offset: sec,
  fadeIn: sec, fadeOut: sec,
  warp: z.nullable(z.array(z.tuple([finite, finite])).check(z.maxLength(100_000))),
  mode: z.enum(["complex", "repitch", "beats"]),
});
const slot = z.object({ scene: z.int().check(z.gte(0)), clip, loop: z.boolean(), len: z.number().check(z.gt(0), z.lte(3600)) });
const point = z.object({ sec, value: finite, hold: z.boolean() });
const marker = z.object({ sec, name });
const tempoPoint = z.object({ beat: z.number().check(z.gte(-1e6), z.lte(1e7)), bpm: z.number().check(z.gte(10), z.lte(1000)), linear: z.boolean() });
const sigPoint = z.object({ beat: z.number().check(z.gte(0), z.lte(1e7)), n: z.int().check(z.gte(1), z.lte(32)), d: z.union([z.literal(1), z.literal(2), z.literal(4), z.literal(8), z.literal(16), z.literal(32)]) });
const track = z.object({
  kind: z.enum(["audio", "return"]), name, volumeDb: finite, pan: z.number().check(z.gte(-1), z.lte(1)), mute: z.boolean(),
  sends: z.array(z.object({ to: z.string(), db: finite, pre: z.boolean() })).check(z.maxLength(64)),
  out: z.optional(z.string()),
  group: z.optional(z.boolean()),
  parent: z.optional(z.string()),
});
const head = z.object({
  bpm: z.number().check(z.gte(10), z.lte(1000)),
  sig: z.tuple([z.int().check(z.gte(1), z.lte(64)), z.int().check(z.gte(1), z.lte(64))]),
  tracks: z.array(z.unknown()).check(z.maxLength(1000)),
  tempo: z.array(z.unknown()).check(z.maxLength(100_000)),
  sigs: z.array(z.unknown()).check(z.maxLength(100_000)),
  master: z.object({ volumeDb: finite }),
  scenes: z.array(name).check(z.maxLength(256)),
});

/** Returns the plan with bad pieces left out (and reported); throws if the plan as a whole is unusable. */
export function checkPlan(plan: Plan): Plan {
  const h = head.safeParse(plan);
  if (!h.success) { console.warn(z.prettifyError(h.error)); throw new Error("Some values in this file are out of range."); }
  const skip = (s: string) => plan.report.skipped.push(s);
  const keep = <T>(list: T[], schema: z.ZodMiniType, what: (n: number) => string): T[] => {
    const ok = list.filter((x) => schema.safeParse(x).success);
    if (ok.length < list.length) skip(what(list.length - ok.length));
    return ok;
  };
  plan.tempo = keep(plan.tempo, tempoPoint, (n) => `${n} tempo change${n === 1 ? "" : "s"} with values out of range`);
  plan.sigs = keep(plan.sigs, sigPoint, (n) => `${n} time signature change${n === 1 ? "" : "s"} with values out of range`);
  const points = (auto: Plan["master"]["auto"], where: string) => auto.map((a) => ({
    ...a, points: keep(a.points, point, (n) => `${where}: ${n} automation point${n === 1 ? "" : "s"} with values out of range`),
  }));
  for (const t of plan.tracks) {
    const r = track.safeParse(t);
    if (!r.success) { console.warn(z.prettifyError(r.error)); throw new Error(`Track “${String(t.name).slice(0, 60)}” has values out of range.`); }
    t.clips = keep(t.clips, clip, (n) => `${t.name}: ${n} clip${n === 1 ? "" : "s"} with times out of range`);
    t.slots = keep(t.slots, slot, (n) => `${t.name}: ${n} Session View clip${n === 1 ? "" : "s"} with times out of range`).filter((x) => x.scene < plan.scenes.length);
    t.auto = points(t.auto, t.name);
  }
  plan.master.auto = points(plan.master.auto, "Main");
  plan.markers = keep(plan.markers, marker, (n) => `${n} section${n === 1 ? "" : "s"} with times out of range`);
  return plan;
}

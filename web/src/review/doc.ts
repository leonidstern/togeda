// The project a reviewer's page shows (Leo 2026-10-28, "Review mode, with
// defaults"): only the picture, when the review has one, and one "Mix v6"
// track with the printed mix. The doc is made in this browser from the
// review; reviewers never get the project's own doc, its tracks or names.

import type { LoroDoc } from "loro-crdt/web";
import { Model } from "../arrange/model";
import type { ReviewView } from "./data";

/** Meta keys the review's info may carry, as the project held them when it was sent (../arrange/model.ts). */
const PICTURE_KEYS = ["video", "videoRate", "videoAt", "videoCuts", "videoCopy"] as const;

export const mixName = (r: { n: number }) => `Mix v${r.n}`;

/** Fills `doc`; the mix clip is `frames` long at 48 kHz from the song's start. */
export function buildReviewDoc(doc: LoroDoc, r: ReviewView, frames: number) {
  const m = new Model(doc, "");
  const info = r.info ?? {};
  if (typeof info.bpm === "number") m.meta.set("bpm", info.bpm);
  if (Array.isArray(info.sig)) m.meta.set("sig", info.sig as [number, number]);
  m.meta.set("name", r.project);
  if (r.picture) {
    for (const k of PICTURE_KEYS) if (info[k] !== undefined) m.meta.set(k, info[k] as never);
    m.meta.set("videoLock", true);
  }
  doc.commit();
  const track = m.addTrack(mixName(r), 7);
  m.addClip({ track, tick: m.framesToTicks(r.start * m.rate()), blob: r.mix, frames, name: mixName(r) });
}

/** What the sender's project puts in a review's info: its tempo, its sections (seconds into the mix), and its picture with the playing cut's marks and copy. */
export function reviewInfo(m: Model): Record<string, unknown> {
  const map = m.tempoMap();
  const sections = m.sections().filter((x) => x.key !== "all" && x.key !== "start")
    .map((x) => ({ s: Math.round((map.frameAt(x.start) / map.rate) * 1000) / 1000, name: x.name.slice(0, 60) })).slice(0, 200);
  const info: Record<string, unknown> = { bpm: m.bpm(), sig: m.sig(), ...(sections.length ? { sections } : {}) };
  if (m.videoCopy()) for (const k of PICTURE_KEYS) { const v = m.meta.get(k); if (v !== undefined) info[k] = v; }
  return info;
}

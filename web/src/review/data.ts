// A reviewer's link (/r/<token>, video design v9 section G): the review the
// api sends (services/api/src/reviews.rs) and what the page does with it.
// The page is the project page in review mode (../arrange/main.tsx with
// REVIEW set) on a computer, and ./Phone.tsx below 700 px. Reviewers have no
// account: the token in the address is who they are.

import type * as z from "zod/mini";
import { api } from "../account";
import { reviewViewReply } from "../replies";
import { nearestRate, tcAt } from "../arrange/timecode";

type Reply = z.output<typeof reviewViewReply>;
export type ReviewView = Exclude<Reply, { expired: true }>;
export type ReviewComment = ReviewView["comments"][number];

/** The review this page shows, set by ./main.tsx before the project page loads; null on a project page. */
export let REVIEW: { token: string; data: ReviewView } | null = null;
export function setReview(r: typeof REVIEW) { REVIEW = r; }

export function reviewToken(): string | null {
  return /^\/r\/([0-9a-f]{32})\/?$/.exec(location.pathname)?.[1] ?? null;
}

/** The review; `poll` reads it again without counting an open. */
export function loadReview(token: string, poll = false): Promise<Reply> {
  return api(`/v1/review/${token}${poll ? "?poll=1" : ""}`, { schema: reviewViewReply });
}

export async function postComment(token: string, c: { at: number | null; until?: number | null; body: string; parent?: string | null }) {
  await api(`/v1/review/${token}/comments`, { method: "POST", body: c });
}
export async function like(token: string, comment: string) {
  await api(`/v1/review/${token}/likes/${comment}`, { method: "POST" });
}
export async function decide(token: string, decision: "approved" | "changes") {
  await api(`/v1/review/${token}/decision`, { method: "POST", body: { decision } });
}

/** "Review v6 · Final Mix" */
export const reviewTitle = (r: { n: number; label: string }) => `Review v${r.n}${r.label ? ` · ${r.label}` : ""}`;

/** The media store's address for one of the review's files, with its token: <audio> and <video> can't send headers. */
export function mediaSrc(media: string, hash: string, token: string): string {
  return `${media}/${hash}?t=${encodeURIComponent(token)}`;
}

/** The mix's waveform levels, 0..1. */
export function peaksOf(r: ReviewView): Float32Array {
  const b = atob(r.peaks);
  const out = new Float32Array(b.length);
  for (let i = 0; i < b.length; i++) out[i] = b.charCodeAt(i) / 255;
  return out;
}

const pad = (n: number, w = 2) => String(Math.floor(n)).padStart(w, "0");

/** A time in the mix as the sender chose: bars ("12.1"), minutes ("2:05") or the picture's timecode. */
export function fmtTime(r: ReviewView, s: number): string {
  const info = r.info ?? {};
  const v = info.video as { tc?: number } | undefined, rate = info.videoRate as [number, boolean] | undefined;
  if (r.times === "timecode" && v && rate) {
    return tcAt({ rate: nearestRate(rate[0], rate[1]), tc: typeof v.tc === "number" ? v.tc : 0, at: Number(info.videoAt ?? 0), offset: 0 }, s);
  }
  if (r.times === "bars") {
    const bpm = Number(info.bpm ?? 120), sig = (info.sig as [number, number] | undefined) ?? [4, 4];
    const beats = (s * bpm) / 60 * (sig[1] / 4);
    return `${Math.floor(beats / sig[0]) + 1}.${Math.floor(beats % sig[0]) + 1}`;
  }
  s = Math.max(0, s);
  return s >= 3600 ? `${Math.floor(s / 3600)}:${pad((s / 60) % 60)}:${pad(s % 60)}` : `${Math.floor(s / 60)}:${pad(s % 60)}`;
}

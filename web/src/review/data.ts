// A reviewer's link (/r/<token>, video design v9 section G): the review the
// api sends (services/api/src/reviews.rs) and what the page does with it.
// The page is the project page in review mode (../arrange/main.tsx with
// REVIEW set) on a computer, and ./Phone.tsx below 700 px. Reviewers have no
// account: the token in the address is who they are.

import type * as z from "zod/mini";
import { api, API_URL } from "../account";
import { codeIn, reviewLink } from "../links";
import { albumViewReply, reviewViewReply, reviewVoiceReply, reviewVoiceState } from "../replies";
import { uploadBlob } from "../media/upload";
import { sha256, type Take, type Voice } from "../arrange/voice";
import { nearestRate, tcAt } from "../arrange/timecode";

type Reply = z.output<typeof reviewViewReply>;
export type ReviewView = Exclude<Reply, { expired: true }>;
export type ReviewComment = ReviewView["comments"][number];

/** The review this page shows, set by ./main.tsx before the project page loads; null on a project page. */
export let REVIEW: { token: string; data: ReviewView } | null = null;
export function setReview(r: typeof REVIEW) { REVIEW = r; }

/** The link's code (/r/<song-name>-v<n>/<code>) or its older token (/r/<token>). */
export function reviewToken(): string | null {
  return codeIn(location.pathname, "r") ?? /^\/r\/([0-9a-f]{32})\/?$/.exec(location.pathname)?.[1] ?? null;
}

/** The address of a newer review for the same person: named after the song when it has a code. */
export function newerUrl(r: ReviewView): string | null {
  if (!r.newer) return null;
  return r.newer.coded ? reviewLink(r.project, r.newer.n, r.newer.token) : `/r/${r.newer.token}`;
}

/** The review; `poll` reads it again without counting an open. */
export function loadReview(token: string, poll = false): Promise<Reply> {
  return api(`/v1/review/${token}${poll ? "?poll=1" : ""}`, { schema: reviewViewReply });
}

export async function postComment(token: string, c: { at: number | null; until?: number | null; body: string; parent?: string | null; voice?: Voice | null }) {
  await api(`/v1/review/${token}/comments`, { method: "POST", body: c });
}

const MEDIA = (import.meta.env.VITE_MEDIA_URL as string | undefined) ?? "http://localhost:8787";

/**
 * A reviewer's voice note: claimed through their link (it uploads in the
 * name of who sent the review), uploaded to the media store, and checked
 * there before a comment may name it. Throws with the reason.
 */
export async function sendVoice(token: string, take: Take): Promise<Voice> {
  const hash = await sha256(take.blob);
  const a = await api(`/v1/review/${token}/voice`, { method: "POST", body: { hash, size: take.blob.size }, schema: reviewVoiceReply });
  if (a.action === "refused") throw new Error(a.reason === "too_large" ? "it's too long" : a.reason);
  if (a.action === "upload") {
    await uploadBlob(MEDIA, take.blob, a, () => {});
    await api(`/v1/review/${token}/voice/${hash}/complete`, { method: "POST", body: { upload: a.upload } });
    for (const t0 = Date.now(); ;) {
      const s = await api(`/v1/review/${token}/voice/${hash}`, { schema: reviewVoiceState });
      if (s.state === "ready") break;
      if (s.state === "failed" || s.state === "invalid") throw new Error(s.error ?? "the server couldn't read it");
      if (Date.now() - t0 > 60_000) throw new Error("the server took too long to check it");
      await new Promise((ok) => setTimeout(ok, 700));
    }
  }
  return { h: hash, s: take.secs, t: take.type, w: take.wave };
}
export async function like(token: string, comment: string) {
  await api(`/v1/review/${token}/likes/${comment}`, { method: "POST" });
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

/** The song's sections as the sender's project had them (Intro, Verse 1…), seconds into the mix, in order. */
export function sectionsOf(r: Pick<ReviewView, "info">): { s: number; name: string }[] {
  const list = (r.info ?? {}).sections;
  if (!Array.isArray(list)) return [];
  return list.flatMap((x) => (x && typeof x.s === "number" && typeof x.name === "string" ? [{ s: x.s, name: x.name }] : [])).sort((a, b) => a.s - b.s);
}

/** The section playing at `s` seconds, if the song has sections. */
export function sectionAt(sections: { s: number; name: string }[], s: number): string {
  let name = "";
  for (const x of sections) if (x.s <= s + 0.001) name = x.name; else break;
  return name;
}

/** A comment's place: its time, and the section it's in ("1:42 · Chorus 2"). */
export function whereIn(r: ReviewView, s: number): string {
  const sec = sectionAt(sectionsOf(r), s);
  return sec ? `${fmtTime(r, s)} · ${sec}` : fmtTime(r, s);
}

/** The review's cover picture, read with the reviewer's own link. */
export const coverSrc = (token: string) => `${API_URL}/v1/review/${token}/cover`;

// ---------- An album (Leo 2026-11-08, album reviews: /a/<album-name>/<code>) ----------

type AlbumReply = z.output<typeof albumViewReply>;
export type AlbumView = Exclude<AlbumReply, { expired: true }>;

/** The album's code from the address, on an album link. */
export const albumCodeIn = (path: string) => codeIn(path, "a");

/** The album; `poll` reads it again without counting an open. */
export function loadAlbum(code: string, poll = false): Promise<AlbumReply> {
  return api(`/v1/album/${code}${poll ? "?poll=1" : ""}`, { schema: albumViewReply });
}

/** A comment on the whole album (no time), or a reply to one. */
export async function postAlbumComment(code: string, c: { body: string; parent?: string | null }) {
  await api(`/v1/album/${code}/comments`, { method: "POST", body: c });
}

export const albumCoverSrc = (code: string) => `${API_URL}/v1/album/${code}/cover`;

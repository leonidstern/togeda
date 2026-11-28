// Comments for agents (Leo 2026-11-28, piano roll stage 2, pick 12): you
// comment on a range of a track in the window ("busier in bars 5-8, stay in A
// minor"); an agent reads the open comments here, makes its edit, and answers
// in the thread. Comments live in the .togeda beside the project (the window
// brings them in with the agent's edits, ../../src/arrange/songMerge.ts). An
// agent's words show under its name: the author is "agent:<name>".

import { LoroDoc, LoroMap } from "loro-crdt";
import type { Model } from "../../src/arrange/model";

type Anchor = { k: "clip"; clip: string; dt: number; dl?: number | null } | { k: "time"; s: number; e: number | null; track: string | null } | { k: "song" };
type Raw = { author: string; at: number; body: string; anchor: Anchor; resolved?: { by: string; at: number } | null; deleted?: unknown; replies?: Record<string, { author: string; at: number; body: string; deleted?: unknown }> };

export type CommentHost = { model: Model; parts: { comments: Uint8Array | null }; commentsChanged?: boolean };

function open(o: CommentHost): LoroDoc {
  const doc = new LoroDoc();
  if (o.parts.comments) doc.import(o.parts.comments);
  return doc;
}
function done(o: CommentHost, doc: LoroDoc) {
  o.parts.comments = doc.export({ mode: "snapshot" });
  o.commentsChanged = true;
}

/** Where a comment is, in words an agent acts on: the track, the bars (a range's end bar is the last one it covers). */
function where(m: Model, a: Anchor): { track: string | null; from: string | null; to: string | null; text: string } {
  if (a.k === "song") return { track: null, from: null, to: null, text: "the whole project" };
  if (a.k === "clip") {
    const c = m.clipById(a.clip), t = c ? m.track(c.span.t)?.name ?? null : null;
    const s = c ? c.span.s + a.dt : null, e = c && a.dl ? c.span.s + a.dt + a.dl : null;
    return { track: t, from: s !== null ? m.barsText(s) : null, to: e !== null ? m.barsText(e) : null, text: `${c?.name ?? "a clip"}${t ? ` on ${t}` : ""}${s !== null ? ` at ${m.barsText(s)}` : ""}` };
  }
  const t = a.track ? m.track(a.track)?.name ?? null : null;
  return { track: t, from: m.barsText(a.s), to: a.e !== null ? m.barsText(a.e) : null,
    text: `${t ? `${t}, ` : ""}${a.e !== null ? `${m.barsText(a.s)} to ${m.barsText(a.e)}` : m.barsText(a.s)}` };
}

/** The comments, oldest first; open ones only unless `all`. */
export function listComments(o: CommentHost, all = false) {
  const doc = open(o), map = doc.getMap("comments");
  const out = [];
  for (const id of map.keys()) {
    const v = map.get(id);
    if (!(v instanceof LoroMap)) continue;
    const r = v.toJSON() as Raw;
    if (r.deleted || (!all && r.resolved)) continue;
    const replies = Object.entries(r.replies ?? {}).filter(([, x]) => x && !x.deleted).map(([rid, x]) => ({ id: rid, author: x.author, at: x.at, body: x.body })).sort((a, b) => a.at - b.at);
    out.push({ id, author: r.author, at: r.at, body: r.body, where: where(o.model, r.anchor), resolved: !!r.resolved, replies });
  }
  return out.sort((a, b) => a.at - b.at);
}

/** An answer in a comment's thread, under the agent's name; `resolve` marks it done too. */
export function replyTo(o: CommentHost, id: string, body: string, by: string, resolve = false): string {
  const text = body.trim().slice(0, 4000);
  if (!text) throw new Error("reply: some words to say");
  const doc = open(o), map = doc.getMap("comments"), t = map.get(id);
  if (!(t instanceof LoroMap)) throw new Error(`no comment "${id}" (togeda comments lists them)`);
  let replies = t.get("replies");
  if (!(replies instanceof LoroMap)) replies = t.setContainer("replies", new LoroMap());
  const rid = Math.random().toString(36).slice(2, 10) + Date.now().toString(36);
  (replies as LoroMap).set(rid, { author: `agent:${by}`, at: Date.now(), body: text, mentions: [], deleted: null });
  if (resolve) t.set("resolved", { by: `agent:${by}`, at: Date.now() });
  doc.setNextCommitMessage(`${by}: reply ${id}`);
  doc.commit();
  done(o, doc);
  return `replied to ${id}${resolve ? " and resolved it" : ""}`;
}

/** A new comment from the agent (a note for you): on a track's bars, a moment, or the whole project. */
export function addComment(o: CommentHost, body: string, anchor: Anchor, by: string): string {
  const text = body.trim().slice(0, 4000);
  if (!text) throw new Error("comment: some words to say");
  const doc = open(o), map = doc.getMap("comments");
  const id = Math.random().toString(36).slice(2, 10) + Date.now().toString(36);
  const m = map.setContainer(id, new LoroMap());
  m.set("author", `agent:${by}`); m.set("at", Date.now()); m.set("body", text); m.set("mentions", []);
  m.set("anchor", anchor); m.set("resolved", null); m.set("editedAt", null); m.set("deleted", null);
  m.setContainer("replies", new LoroMap());
  doc.setNextCommitMessage(`${by}: comment`);
  doc.commit();
  done(o, doc);
  return id;
}

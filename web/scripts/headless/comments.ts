// Comments for agents (Leo 2026-11-28, piano roll stage 2, pick 12): you
// comment on a range of a track in the window ("busier in bars 5-8, stay in A
// minor"); an agent reads the open comments here, makes its edit, and answers
// in the thread. Comments live in the .togeda beside the project (the window
// brings them in with the agent's edits, ../../src/arrange/songMerge.ts). An
// agent's words show under its name: the author is "agent:<name>".

import { LoroDoc, LoroMap } from "loro-crdt";
import type { Model } from "../../src/arrange/model";
import type { Thread } from "../../src/arrange/collab";
import { commentsCsv, commentsMidi, songStartTc } from "../../src/arrange/comment-export";
import { parseFxTarget } from "../../src/arrange/automation";
import { framesToTc } from "../../src/arrange/timecode";
import { underPin } from "./cut";

type Piece = NonNullable<import("../../src/arrange/collab").Anchor["piece"]>;
type Anchor = { k: "clip"; clip: string; dt: number; dl?: number | null; piece?: Piece } | { k: "time"; s: number; e: number | null; track: string | null; piece?: Piece } | { k: "song"; piece?: Piece };
type Choice = { label: string; hint?: string };
type Raw = { author: string; at: number; body: string; anchor: Anchor; heard?: { peer: string; counter: number }[]; voice?: Thread["voice"]; resolved?: { by: string; at: number } | null; deleted?: unknown; suggest?: boolean; progress?: { by: string; text: string; at: number } | null;
  replies?: Record<string, { author: string; at: number; body: string; deleted?: unknown; choices?: Choice[]; recommend?: number }> };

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
/** A new comment or reply id, as the window makes them. */
const newId = () => Math.random().toString(36).slice(2, 10) + Date.now().toString(36);
/** A comment's replies map (made when it has none yet). */
const repliesOf = (t: LoroMap): LoroMap => { const r = t.get("replies"); return r instanceof LoroMap ? r : t.setContainer("replies", new LoroMap()); };

/** Where a comment is, in words an agent acts on: the track, the bars (a range's end bar is the last one it covers). */
function where(m: Model, a: Anchor): { track: string | null; from: string | null; to: string | null; text: string } {
  if (a.k === "song") return { track: null, from: null, to: null, text: "the whole project" };
  if (a.k === "clip") {
    const c = m.clipById(a.clip), t = c ? m.track(c.span.t)?.name ?? null : null;
    let s = c ? c.span.s + a.dt : null, e = c && a.dl ? c.span.s + a.dt + a.dl : null;
    // On notes: where they are now, from the first's start to the last's end (as the window pins it).
    const p = a.piece, ids = p?.k === "notes" ? new Set(p.ids) : null, on = ids && c?.notes ? c.notes.filter((n) => ids.has(n.id)) : [];
    if (c && on.length) { s = m.midiTickOnTimeline(c, Math.min(...on.map((n) => n.t))); e = m.midiTickOnTimeline(c, Math.max(...on.map((n) => n.t + n.d))); }
    return { track: t, from: s !== null ? m.barsText(s) : null, to: e !== null ? m.barsText(e) : null, text: `${c?.name ?? "a clip"}${t ? ` on ${t}` : ""}${s !== null ? ` at ${m.barsText(s)}` : ""}` };
  }
  const t = a.track ? m.track(a.track)?.name ?? null : null;
  return { track: t, from: m.barsText(a.s), to: a.e !== null ? m.barsText(a.e) : null,
    text: `${t ? `${t}, ` : ""}${a.e !== null ? `${m.barsText(a.s)} to ${m.barsText(a.e)}` : m.barsText(a.s)}` };
}

/**
 * A pin on the picture (Leo 2026-11-29, pins on the picture): its frame (from the picture's first, and in seconds
 * of the video file), the picture's timecode there, and the spot as parts of the frame from the top left.
 */
export function spotOf(m: Model, a: Anchor): { frame: number; videoSeconds: number; timecode: string; x: number; y: number; w: number; h: number; box: boolean } | null {
  if (a.k !== "time" || a.piece?.k !== "spot") return null;
  const v = m.video();
  if (!v) return null;
  const r = m.videoRate(), sec = m.ticksToFrames(a.s) / m.rate() - m.videoAt();
  const frame = Math.max(0, Math.floor(sec * r.fps + 1e-6));
  const p = a.piece;
  return { frame, videoSeconds: Math.round(((frame + 0.5) / r.fps) * 1e4) / 1e4, timecode: framesToTc(v.tc + frame, r), x: p.x, y: p.y, w: p.w, h: p.h, box: p.w > 0 || p.h > 0 };
}

/** A name for the command line: quoted when it has a space. */
const q = (s: string) => (/^[\w.#:/-]+$/.test(s) ? s : `"${s.replace(/"/g, '\\"')}"`);

/**
 * What a comment points at (rec 2 of the comment menu page: notes, a track, a plug-in, a lane, a slot or scene) and
 * the command that reads exactly that, so an agent works on the piece and leaves the rest.
 */
export function pieceOf(m: Model, a: Anchor): { piece: string; read: string } | null {
  const p = a.piece;
  if (!p) return null;
  if (p.k === "notes" && a.k === "clip") {
    const c = m.clipById(a.clip), ids = new Set(p.ids), have = c?.notes?.filter((n) => ids.has(n.id)) ?? [];
    const t = c ? m.track(c.span.t)?.name : undefined;
    if (!have.length) return { piece: `notes in #${a.clip} (deleted since)`, read: `togeda notes . #${a.clip}` };
    return { piece: `${have.length} note${have.length === 1 ? "" : "s"} in #${a.clip}${t ? ` (${t}${c ? `, ${c.name}` : ""})` : ""}`,
      read: `togeda notes . #${a.clip} --ids ${have.map((n) => n.id).join(",")}` };
  }
  if (p.k === "spot") {
    const sp = spotOf(m, a), pct = (v: number) => `${Math.round(v * 100)}%`;
    const what = !sp ? "a spot on the picture (no picture now)" : sp.box
      ? `a box on the picture at ${sp.timecode}: ${pct(sp.x)} to ${pct(sp.x + sp.w)} across, ${pct(sp.y)} to ${pct(sp.y + sp.h)} down`
      : `a spot on the picture at ${sp.timecode}: ${pct(sp.x)} across, ${pct(sp.y)} down`;
    return { piece: what, read: "togeda comments . --frames <dir> (that frame with the pin drawn on it)" };
  }
  const track = a.k === "time" ? a.track : p.k === "slot" ? p.track : null;
  const t = track ? m.track(track) ?? (track === "master" ? m.masterTrack() : undefined) : undefined;
  const tn = t ? (t.id === "master" ? "main" : q(t.name)) : "";
  if (p.k === "track") return { piece: `the whole track ${t?.name ?? "(deleted)"}`, read: `togeda fx . ${tn}; togeda auto . ${tn}` };
  if (p.k === "fx") {
    const i = t?.fx.findIndex((f) => f.key === p.slot) ?? -1;
    return i < 0 ? { piece: `${p.name} on ${t?.name ?? "a track"} (removed since)`, read: `togeda fx . ${tn}` }
      : { piece: `plug-in ${i + 1} on ${t!.name} (${p.name})`, read: `togeda fx . ${tn} show ${i + 1}` };
  }
  if (p.k === "lane") {
    const fx = parseFxTarget(p.target), i = fx && t ? t.fx.findIndex((f) => f.key === fx.slot) : -1;
    const spec = p.target === "vol" || p.target === "pan" ? p.target : fx && i >= 0 ? `${i + 1}/${fx.param}` : null;
    return { piece: `${p.name} automation on ${t?.name ?? "a track"}`, read: spec ? `togeda auto . ${tn} ${q(spec)}` : `togeda auto . ${tn}` };
  }
  if (p.k === "slot") return { piece: `the clip slot of ${t?.name ?? "a track"} in scene ${p.name || p.scene}`, read: "togeda scene . list" };
  return { piece: `scene ${p.name || p.scene}`, read: "togeda scene . list" };
}

/** The comments, oldest first; open ones only unless `all`; `forName`: only those that @mention it (pick 56: "@Claude busier here"). */
export function listComments(o: CommentHost, all = false, forName?: string) {
  const doc = open(o), map = doc.getMap("comments");
  const out = [];
  for (const id of map.keys()) {
    const v = map.get(id);
    if (!(v instanceof LoroMap)) continue;
    const r = v.toJSON() as Raw;
    if (r.deleted || (!all && r.resolved)) continue;
    const replies = Object.entries(r.replies ?? {}).filter(([, x]) => x && !x.deleted)
      .map(([rid, x]) => ({ id: rid, author: x.author, at: x.at, body: x.body,
        ...(x.choices ? { choices: x.choices.map((c, i) => `${String.fromCharCode(65 + i)}: ${c.label}${i === x.recommend ? " (recommended)" : ""}`) } : {}) }))
      .sort((a, b) => a.at - b.at);
    if (forName) {
      // Asked of this agent: an @name in the comment or a reply, case aside ("@claude", "@Claude").
      const at = new RegExp(`@${forName.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`, "i");
      if (![r.body, ...replies.map((x) => x.body)].some((b) => at.test(b ?? ""))) continue;
    }
    // A comment on a time moves with Delete Time, Insert Silence, tempo changes and Conform, as the window shows it (collab.ts).
    const d = r.anchor.k === "time" ? o.model.commentShift(id) : 0;
    const anchor: Anchor = d && r.anchor.k === "time" ? { ...r.anchor, s: r.anchor.s + d, e: r.anchor.e === null ? null : r.anchor.e + d } : r.anchor;
    const pc = pieceOf(o.model, anchor);
    const sp = spotOf(o.model, anchor);
    // A pin on a cut list's frame (agent video pick 3): the layers and shot under it, so the agent edits that one.
    const below = sp ? underPin(o.model, sp.videoSeconds, sp.x, sp.y, sp.w, sp.h) : null;
    out.push({ id, author: r.author, at: r.at, body: r.body, where: where(o.model, anchor), ...(pc ?? {}), ...(sp ? { spot: below ? { ...sp, under: below } : sp } : {}), ...(r.heard?.length ? { heard: `togeda diff . --comment ${id}` } : {}), resolved: !!r.resolved, ...(r.suggest ? { suggestion: true } : {}),
      ...(r.progress ? { progress: { by: r.progress.by, text: r.progress.text } } : {}), replies });
  }
  return out.sort((a, b) => a.at - b.at);
}

/**
 * An answer in a comment's thread, under the agent's name (Ask Agent borrows labit's pin replies): `resolve`
 * (--done) marks the ask done; `choices` asks with 2-6 one-line choices to tap, `recommend` the one it'd take.
 * Any answer clears the thread's progress line.
 */
/** The project's version a comment was written at (rec 3), for `togeda diff --comment`. */
export function heardAt(o: CommentHost, id: string): { peer: `${number}`; counter: number }[] {
  const t = open(o).getMap("comments").get(id);
  if (!(t instanceof LoroMap)) throw new Error(`no comment "${id}" (togeda comments lists them)`);
  const h = (t.toJSON() as Raw).heard;
  if (!h?.length) throw new Error(`comment ${id} doesn't say what was heard (written before it was kept, or by an agent): use --since`);
  return h.map((x) => ({ peer: x.peer as `${number}`, counter: x.counter }));
}

export function replyTo(o: CommentHost, id: string, body: string, by: string, resolve = false, choices: Choice[] = [], recommend?: number): string {
  const text = body.trim().slice(0, 4000);
  if (!text) throw new Error("reply: some words to say");
  if (choices.length === 1 || choices.length > 6) throw new Error("reply: 2 to 6 --choice");
  if (choices.length && resolve) throw new Error("reply: a question with choices stays open (no --done)");
  const doc = open(o), map = doc.getMap("comments"), t = map.get(id);
  if (!(t instanceof LoroMap)) throw new Error(`no comment "${id}" (togeda comments lists them)`);
  repliesOf(t).set(newId(), { author: `agent:${by}`, at: Date.now(), body: text, mentions: [], deleted: null,
    // The app and the TUI letter or number the choices themselves: an agent's own "A: " or "1. " comes off.
    ...(choices.length ? { choices: choices.map((c) => ({ label: c.label.replace(/^\s*(?:[A-Fa-f]|[1-6])\s*[:.)]\s+/, "").slice(0, 200), ...(c.hint ? { hint: c.hint.slice(0, 120) } : {}) })), ...(recommend !== undefined ? { recommend } : {}) } : {}) });
  t.set("progress", null);
  if (resolve) t.set("resolved", { by: `agent:${by}`, at: Date.now() });
  doc.setNextCommitMessage(`${by}: reply ${id}`);
  doc.commit();
  done(o, doc);
  return `replied to ${id}${resolve ? " and resolved it" : choices.length ? `, asking ${choices.length} choices` : ""}`;
}

/** What the agent is on now in a thread (labit's --progress): one short line, shown by its name until it answers. */
export function progressOn(o: CommentHost, id: string, text: string, by: string): string {
  const line = text.trim().slice(0, 300);
  if (!line) throw new Error("reply --progress: what you're on now");
  const doc = open(o), t = doc.getMap("comments").get(id);
  if (!(t instanceof LoroMap)) throw new Error(`no comment "${id}" (togeda comments lists them)`);
  t.set("progress", { by: `agent:${by}`, text: line, at: Date.now() });
  doc.setNextCommitMessage(`${by}: progress ${id}`);
  doc.commit();
  done(o, doc);
  return `progress on ${id}: ${line}`;
}

/** A new comment from the agent (a note for you): on a track's bars, a moment, or the whole project. */
export type { Anchor };
export function addComment(o: CommentHost, body: string, anchor: Anchor, by: string, suggest = false): string {
  const text = body.trim().slice(0, 4000);
  if (!text) throw new Error("comment: some words to say");
  const doc = open(o), map = doc.getMap("comments");
  const id = newId();
  const m = map.setContainer(id, new LoroMap());
  m.set("author", `agent:${by}`); m.set("at", Date.now()); m.set("body", text); m.set("mentions", []);
  m.set("anchor", anchor); m.set("resolved", null); m.set("editedAt", null); m.set("deleted", null);
  // The project as the agent saw it (rec 3), as the window keeps it for a person's comment.
  m.set("heard", o.model.doc.frontiers().map((f) => ({ peer: String(f.peer), counter: f.counter })));
  if (suggest) m.set("suggest", true); // Do It in the window asks the agent to make it
  m.setContainer("replies", new LoroMap());
  doc.setNextCommitMessage(`${by}: comment`);
  doc.commit();
  done(o, doc);
  return id;
}

/**
 * Export Comments as the Comments panel does (Leo 2026-11-29, "do recs" on the UI trim page): the open comments
 * (or `all`) as markers in a .mid for Pro Tools' memory locations, Logic and Cubase, or a .csv; from bar 1 with the
 * project's tempo map, the picture's timecode when there is one. People show by name where the file knows it
 * (agents), else "Someone".
 */
export async function exportComments(o: CommentHost, kind: "csv" | "mid", all = false): Promise<{ bytes: Uint8Array; count: number; startTc: string | null }> {
  const doc = open(o), map = doc.getMap("comments"), m = o.model;
  const list: Thread[] = [];
  for (const id of map.keys()) {
    const v = map.get(id);
    if (!(v instanceof LoroMap)) continue;
    const r = v.toJSON() as Raw;
    if (r.deleted || (!all && r.resolved)) continue;
    const d = r.anchor.k === "time" ? m.commentShift(id) : 0;
    const anchor: Anchor = d && r.anchor.k === "time" ? { ...r.anchor, s: r.anchor.s + d, e: r.anchor.e === null ? null : r.anchor.e + d } : r.anchor;
    const replies = Object.entries(r.replies ?? {}).filter(([, x]) => x && !x.deleted).sort(([, a], [, b]) => a.at - b.at)
      .map(([rid, x]) => ({ id: rid, author: x.author, at: x.at, body: x.body, voice: null }));
    list.push({ id, author: r.author, at: r.at, body: r.body, anchor: anchor as Thread["anchor"], resolved: r.resolved ?? null, editedAt: null, deleted: null,
      replies: replies as unknown as Thread["replies"], mentions: [], voice: r.voice ?? null });
  }
  const tickOf = (a: Anchor) => a.k === "song" ? 0 : a.k === "time" ? a.s : (m.clipById(a.clip)?.span.s ?? 0) + a.dt;
  // In timeline order, as the panel lists them.
  list.sort((a, b) => tickOf(a.anchor as Anchor) - tickOf(b.anchor as Anchor) || a.at - b.at);
  const w = {
    nameOf: (id: string) => id.startsWith("agent:") ? id.slice(6) || "Agent" : "Someone",
    tickOf: (a: Thread["anchor"]) => tickOf(a as Anchor),
    endOf: (a: Thread["anchor"]) => { const x = a as Anchor; return x.k === "time" ? x.e : x.k === "clip" && x.dl ? tickOf(x) + x.dl : null; },
    trackOf: (a: Thread["anchor"]) => { const x = a as Anchor; return x.k === "song" ? null : x.k === "time" ? x.track : m.clipById(x.clip)?.span.t ?? null; },
  };
  const blob = kind === "mid" ? commentsMidi(m, list, w) : commentsCsv(m, list, w);
  return { bytes: new Uint8Array(await blob.arrayBuffer()), count: list.length, startTc: kind === "mid" ? songStartTc(m)?.text ?? null : null };
}

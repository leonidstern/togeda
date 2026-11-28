// Comments for agents (Leo 2026-11-28, piano roll stage 2, pick 12): you
// comment on a range of a track in the window ("busier in bars 5-8, stay in A
// minor"); an agent reads the open comments here, makes its edit, and answers
// in the thread. Comments live in the .togeda beside the project (the window
// brings them in with the agent's edits, ../../src/arrange/songMerge.ts). An
// agent's words show under its name: the author is "agent:<name>".

import { LoroDoc, LoroMap } from "loro-crdt";
import { PPQ, type Model, type Takes } from "../../src/arrange/model";
import { pitchOf, type NoteIn } from "../../src/arrange/midiOps";
import { readable } from "../../src/arrange/agentEdits";

type Anchor = { k: "clip"; clip: string; dt: number; dl?: number | null } | { k: "time"; s: number; e: number | null; track: string | null } | { k: "song" };
type Choice = { label: string; hint?: string };
type Raw = { author: string; at: number; body: string; anchor: Anchor; resolved?: { by: string; at: number } | null; deleted?: unknown; suggest?: boolean; progress?: { by: string; text: string; at: number } | null;
  replies?: Record<string, { author: string; at: number; body: string; deleted?: unknown; takes?: Takes; choices?: Choice[]; recommend?: number }> };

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
    const s = c ? c.span.s + a.dt : null, e = c && a.dl ? c.span.s + a.dt + a.dl : null;
    return { track: t, from: s !== null ? m.barsText(s) : null, to: e !== null ? m.barsText(e) : null, text: `${c?.name ?? "a clip"}${t ? ` on ${t}` : ""}${s !== null ? ` at ${m.barsText(s)}` : ""}` };
  }
  const t = a.track ? m.track(a.track)?.name ?? null : null;
  return { track: t, from: m.barsText(a.s), to: a.e !== null ? m.barsText(a.e) : null,
    text: `${t ? `${t}, ` : ""}${a.e !== null ? `${m.barsText(a.s)} to ${m.barsText(a.e)}` : m.barsText(a.s)}` };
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
      .map(([rid, x]) => ({ id: rid, author: x.author, at: x.at, body: x.body, ...(x.takes ? { takes: x.takes.list.map((k) => k.label) } : {}),
        ...(x.choices ? { choices: x.choices.map((c, i) => `${String.fromCharCode(65 + i)}: ${c.label}${i === x.recommend ? " (recommended)" : ""}`) } : {}) }))
      .sort((a, b) => a.at - b.at);
    if (forName) {
      // Asked of this agent: an @name in the comment or a reply, case aside ("@claude", "@Claude").
      const at = new RegExp(`@${forName.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`, "i");
      if (![r.body, ...replies.map((x) => x.body)].some((b) => at.test(b ?? ""))) continue;
    }
    out.push({ id, author: r.author, at: r.at, body: r.body, where: where(o.model, r.anchor), resolved: !!r.resolved, ...(r.suggest ? { suggestion: true } : {}),
      ...(r.progress ? { progress: { by: r.progress.by, text: r.progress.text } } : {}), replies });
  }
  return out.sort((a, b) => a.at - b.at);
}

/**
 * An answer in a comment's thread, under the agent's name (Ask Agent borrows labit's pin replies): `resolve`
 * (--done) marks the ask done; `choices` asks with 2-6 one-line choices to tap, `recommend` the one it'd take.
 * Any answer clears the thread's progress line.
 */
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
export function addComment(o: CommentHost, body: string, anchor: Anchor, by: string, suggest = false): string {
  const text = body.trim().slice(0, 4000);
  if (!text) throw new Error("comment: some words to say");
  const doc = open(o), map = doc.getMap("comments");
  const id = newId();
  const m = map.setContainer(id, new LoroMap());
  m.set("author", `agent:${by}`); m.set("at", Date.now()); m.set("body", text); m.set("mentions", []);
  m.set("anchor", anchor); m.set("resolved", null); m.set("editedAt", null); m.set("deleted", null);
  if (suggest) m.set("suggest", true); // Do It in the window asks the agent to make it
  m.setContainer("replies", new LoroMap());
  doc.setNextCommitMessage(`${by}: comment`);
  doc.commit();
  done(o, doc);
  return id;
}

/**
 * A/B/C takes as the answer to a comment (stage 3): each a list of notes for
 * one MIDI clip (beats from the clip's start, as `togeda notes`), over the
 * comment's bars on that clip (else the bars the takes' notes cover). Nothing
 * in the song changes: the person hears each in place and keeps one.
 */
export function replyTakes(o: CommentHost, id: string, clipId: string, takes: NoteIn[][], by: string, words?: string): string {
  if (takes.length < 2 || takes.length > 6) throw new Error("takes: 2 to 6 of them (--a, --b, --c …)");
  const m = o.model, c = m.clipById(clipId);
  if (!c?.notes) throw new Error(`clip ${clipId} isn't a MIDI clip`);
  if (!m.track(c.span.t)?.midi) throw new Error(`${c.name} is on an audio track: takes of notes go on MIDI tracks`);
  if (c.nl) throw new Error(`${c.name} is locked for agents: no takes for it`);
  const doc = open(o), map = doc.getMap("comments"), t = map.get(id);
  if (!(t instanceof LoroMap)) throw new Error(`no comment "${id}" (togeda comments lists them)`);
  const o0 = c.span.o / m.midiFramesPerTick();
  const list = takes.map((notes, i) => ({ label: String.fromCharCode(65 + i), notes: notes.map((n, k) => {
    const p = pitchOf(n.pitch);
    if (p === null || !(n.at >= 0) || !(n.length > 0)) throw new Error(`take ${String.fromCharCode(65 + i)}, note ${k + 1}: pitch, at (beats, 0 or more) and length (beats) please`);
    return [p, Math.round(o0 + n.at * PPQ), Math.max(1, Math.round(n.length * PPQ)), Math.max(1, Math.min(127, Math.round(n.velocity ?? 100)))] as [number, number, number, number];
  }) }));
  // The bars: the comment's range on this clip's track, else what the takes cover (whole bars).
  const a = (t.toJSON() as Raw).anchor;
  let s: number, e: number;
  if (a.k === "time" && a.e !== null && (!a.track || a.track === c.span.t)) { s = m.midiSourceTick(c, a.s); e = m.midiSourceTick(c, a.e); }
  else {
    const all = list.flatMap((x) => x.notes), bar = m.ticksPerBar();
    s = Math.floor((Math.min(...all.map((n) => n[1])) - o0) / bar) * bar + o0;
    e = Math.ceil((Math.max(...all.map((n) => n[1] + n[2])) - o0) / bar) * bar + o0;
  }
  if (!(e > s)) throw new Error("takes: they cover no bars");
  const payload: Takes = { clip: c.id, s, e, list };
  const text = (words ?? `${list.length} takes: ${list.map((x) => x.label).join(", ")}. Tap one to hear it in place, then keep the one you like.`).slice(0, 4000);
  repliesOf(t).set(newId(), { author: `agent:${by}`, at: Date.now(), body: text, mentions: [], deleted: null, takes: payload });
  doc.setNextCommitMessage(`${by}: takes ${id}`);
  doc.commit();
  done(o, doc);
  return `${list.length} takes on ${id} (${m.barsText(m.midiTickOnTimeline(c, s))} to ${m.barsText(m.midiTickOnTimeline(c, e))})`;
}

/**
 * Patch takes (Leo 2026-11-28, item 3 of "2,3,5"): A/B/C sounds for one track, as takes of its busiest MIDI clip
 * (the same notes in each) with each take's plug-in setting (`sound`: the slot and the setting's hash, kept in the
 * project's plug-in settings). The person tries each in place and keeps one: Keep writes that setting into the slot.
 */
export function replySoundTakes(o: CommentHost, id: string, clipId: string, takes: { name: string; sound: NonNullable<Takes["list"][number]["sound"]> }[], by: string, words?: string): string {
  if (takes.length < 2 || takes.length > 6) throw new Error("takes: 2 to 6 of them");
  const m = o.model, c = m.clipById(clipId);
  if (!c?.notes) throw new Error(`clip ${clipId} isn't a MIDI clip`);
  const doc = open(o), map = doc.getMap("comments"), t = map.get(id);
  if (!(t instanceof LoroMap)) throw new Error(`no comment "${id}" (togeda comments lists them)`);
  const o0 = c.span.o / m.midiFramesPerTick(), bar = m.ticksPerBar();
  const notes = c.notes.map((n) => [n.p, n.t, n.d, n.v] as [number, number, number, number]);
  const s = notes.length ? Math.floor((Math.min(...notes.map((n) => n[1])) - o0) / bar) * bar + o0 : o0;
  const e = notes.length ? Math.ceil((Math.max(...notes.map((n) => n[1] + n[2])) - o0) / bar) * bar + o0 : o0 + bar;
  const payload: Takes = { clip: c.id, s, e, list: takes.map((x, i) => ({ label: String.fromCharCode(65 + i), notes, sound: x.sound })) };
  const text = (words ?? `${takes.length} sounds: ${payload.list.map((x, i) => `${x.label} ${takes[i].name}`).join(", ")}. Tap one to hear it in place, then keep the one you like.`).slice(0, 4000);
  repliesOf(t).set(newId(), { author: `agent:${by}`, at: Date.now(), body: text, mentions: [], deleted: null, takes: payload });
  doc.setNextCommitMessage(`${by}: takes ${id}`);
  doc.commit();
  done(o, doc);
  return `${takes.length} sound takes on ${id} (${payload.list.map((x, i) => `${x.label} ${takes[i].name}`).join(", ")})`;
}

// ---------- Agent proposals (pick 62) ----------

/** Every MIDI clip's notes now, to compare after a run. */
export function notesNow(model: Model): Map<string, { id: string; p: number; t: number; d: number; v: number }[]> {
  return new Map(model.clips().filter((c) => c.notes).map((c) => [c.id, c.notes!.map((n) => ({ id: n.id, p: n.p, t: n.t, d: n.d, v: n.v }))]));
}

/**
 * With "Agents propose" on (project meta `agentsPropose`): a run's note changes don't stay in the song.
 * Each MIDI clip it changed goes back to how it was, and a comment on those bars carries the change as
 * take A, so the person hears it in place and keeps it, or not. Returns what it proposed.
 */
export function proposeInstead(o: CommentHost, before: ReturnType<typeof notesNow>, by: string, what: string): string[] {
  const m = o.model, out: string[] = [];
  for (const c of m.clips()) {
    if (!c.notes) continue;
    // A clip the run made stays, empty, so the proposal has a place to land.
    const was = before.get(c.id) ?? [];
    const key = (n: { p: number; t: number; d: number; v: number }) => `${n.p}|${n.t}|${n.d}|${n.v}`;
    const old = new Map(was.map((n) => [n.id, n])), now = new Map(c.notes.map((n) => [n.id, n]));
    const added = c.notes.filter((n) => !old.has(n.id)), removed = was.filter((n) => !now.has(n.id));
    const changed = c.notes.filter((n) => old.has(n.id) && key(old.get(n.id)!) !== key(n));
    if (!added.length && !removed.length && !changed.length) continue;
    const touched = [...added, ...removed, ...changed, ...changed.map((n) => old.get(n.id)!)];
    // The bars it touched (whole bars, in the clip's source ticks).
    const map = m.tempoMap(), t0 = m.midiTickOnTimeline(c, Math.min(...touched.map((n) => n.t))), t1 = m.midiTickOnTimeline(c, Math.max(...touched.map((n) => n.t + n.d)));
    const b0 = Math.floor(map.barAt(t0) + 1e-9), b1 = Math.ceil(map.barAt(t1) - 1e-9);
    const s = m.midiSourceTick(c, map.tickOfBar(b0)), e = m.midiSourceTick(c, map.tickOfBar(Math.max(b1, b0 + 1)));
    const take = c.notes.filter((n) => n.t >= s && n.t < e).map((n) => [n.p, n.t, n.d, n.v] as [number, number, number, number]);
    // Back as it was.
    m.editNotes(c.id, { remove: added.map((n) => n.id), put: [...removed, ...changed.map((n) => old.get(n.id)!)] });
    // The proposal: a comment from the agent on those bars, its change as take A.
    const track = m.track(c.span.t)?.name ?? "a track";
    const id = addComment(o, `${readable(what)}: a proposal. Hear A in place, then keep it or leave it.`, { k: "time", s: map.tickOfBar(b0), e: map.tickOfBar(Math.max(b1, b0 + 1)), track: c.span.t }, by);
    const doc = new LoroDoc();
    doc.import(o.parts.comments!);
    const t = doc.getMap("comments").get(id) as LoroMap;
    (t.get("replies") as LoroMap).set(Math.random().toString(36).slice(2, 10) + Date.now().toString(36),
      { author: `agent:${by}`, at: Date.now(), body: "A: the change. Original: as it is now.", mentions: [], deleted: null, takes: { clip: c.id, s, e, list: [{ label: "A", notes: take }] } satisfies Takes });
    doc.setNextCommitMessage(`${by}: proposal ${id}`);
    doc.commit();
    o.parts.comments = doc.export({ mode: "snapshot" });
    const bars = Math.max(b1, b0 + 1) > b0 + 1 ? `bars ${b0 + 1}-${Math.max(b1, b0 + 1)}` : `bar ${b0 + 1}`;
    out.push(`${track}, ${bars}: proposed as a take (comment ${id})`);
  }
  return out;
}

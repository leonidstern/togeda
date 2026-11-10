// Put Online's clean copy (Leo 2026-11-09, cloud upload picks 3 and 4): the
// song as it is now, with none of its history, as a new song with its own
// id. Everything the song holds comes along (tracks, Main, returns, groups,
// VCAs, mix groups, clips and takes, Session View, automation, tempo map,
// markers, sections, notes, picture, stamps), because the copy is made
// container by container, not feature by feature; only what nothing plays
// stays behind (deleted clips, automation of deleted tracks, and the
// Project Audio files the person didn't tick). Tracks get new ids (a tree
// node can't keep its id in another doc), so every value and key that names
// one is rewritten. The copy shares no history with the song it came from:
// bringing that song's .togeda into it later opens a separate song, so the
// history left on the Mac never goes up by accident.
//
// Comments come along under the sharer's name (the relay takes a comment
// only from its author, room.rs comment_rules_ok); one somebody else wrote
// keeps who wrote it in `orig` ({id, name}), shown as "Originally by …".
// Used by ./shareCopy.ts; scripts/clean-copy-test.mjs.

import { LoroCounter, LoroDoc, LoroList, LoroMap, LoroMovableList, LoroText, LoroTree, isContainer, type Container, type TreeID } from "loro-crdt/web";

/** A tree id inside any string: "<counter>@<peer>". */
const TREE_ID = /\b\d+@\d+\b/g;

type Ids = Map<string, string>;

/** Plain values with every known track id swapped for its copy's. */
function swap(v: unknown, ids: Ids): unknown {
  if (typeof v === "string") return ids.size && v.includes("@") ? v.replace(TREE_ID, (m) => ids.get(m) ?? m) : v;
  if (Array.isArray(v)) return v.map((x) => swap(x, ids));
  if (v && typeof v === "object" && !(v instanceof Uint8Array)) {
    const out: Record<string, unknown> = {};
    for (const [k, x] of Object.entries(v)) out[swap(k, ids) as string] = swap(x, ids);
    return out;
  }
  return v;
}

/** Names a tree id that isn't in the copy (a deleted track's). */
function deadId(s: string, ids: Ids): boolean {
  return [...s.matchAll(TREE_ID)].some((m) => !ids.has(m[0]));
}

function fresh(kind: string): Container {
  switch (kind) {
    case "Map": return new LoroMap();
    case "List": return new LoroList();
    case "MovableList": return new LoroMovableList();
    case "Text": return new LoroText();
    case "Counter": return new LoroCounter();
    default: throw new Error(`can't copy a ${kind}`);
  }
}

/**
 * Deleted here (CD-24 keeps deletes soft, for Undo and collaborators): a
 * map or value whose `deleted` is set. The copy has no Undo, so they stay behind.
 */
function gone(v: unknown): boolean {
  if (v instanceof LoroMap) return !!v.get("deleted");
  return !!v && typeof v === "object" && !isContainer(v) && !!(v as { deleted?: unknown }).deleted;
}

/** Copies `src` into the empty `dst` of the same kind, then any containers in it; `prune` leaves deleted entries out. */
function fill(src: Container, dst: Container, ids: Ids, step: () => void, prune = false): void {
  if (src instanceof LoroMap && dst instanceof LoroMap) {
    for (const k of src.keys()) {
      const v = src.get(k), key = swap(k, ids) as string;
      if (prune && gone(v)) continue;
      if (isContainer(v)) fill(v, dst.setContainer(key, fresh(v.kind())), ids, step, prune);
      else dst.set(key, swap(v, ids) as never);
      step();
    }
  } else if ((src instanceof LoroList && dst instanceof LoroList) || (src instanceof LoroMovableList && dst instanceof LoroMovableList)) {
    for (let i = 0; i < src.length; i++) {
      const v = src.get(i);
      if (isContainer(v)) fill(v, (dst as LoroList).insertContainer(i, fresh(v.kind())), ids, step, prune);
      else (dst as LoroList).insert(i, swap(v, ids) as never);
      step();
    }
  } else if (src instanceof LoroText && dst instanceof LoroText) {
    const delta = src.toDelta();
    try { if (delta.length) dst.applyDelta(delta); } catch { dst.insert(0, src.toString()); } // marks this doc has no style for
    step();
  } else if (src instanceof LoroCounter && dst instanceof LoroCounter) {
    if (src.value) dst.increment(src.value);
    step();
  }
}

/** What a clip in the song's `clips` map plays on, if it plays. */
function liveClip(v: unknown, ids: Ids): boolean {
  if (!(v instanceof LoroMap) || v.get("deleted")) return false;
  const t = (v.get("span") as { t?: unknown } | undefined)?.t;
  return typeof t === "string" && ids.has(t);
}

export type CleanSong = {
  doc: LoroDoc;
  /** Each track's id here -> its id in the copy. */
  ids: Map<string, string>;
};

/**
 * The song as it is now, with no history. `keepFile(hash)`: whether a file
 * of Project Audio comes along (the ones the copy plays always do: the
 * caller says which). Committed in small pieces, under the relay's message
 * cap, with a sys: origin that Undo leaves out.
 */
export function cleanSong(src: LoroDoc, keepFile: (hash: string) => boolean): CleanSong {
  const doc = new LoroDoc();
  let n = 0;
  const step = () => { if (++n % 400 === 0) { doc.setNextCommitOrigin("sys:copy"); doc.commit(); } };
  const ids: Ids = new Map();

  // Tracks first, in their order, so their ids are known before anything names them.
  const from = src.getTree("structure"), to = doc.getTree("structure");
  const nodes: [ReturnType<LoroTree["roots"]>[number], ReturnType<LoroTree["roots"]>[number]][] = [];
  const walk = (list: ReturnType<LoroTree["roots"]>, parent?: TreeID) => {
    for (const node of list) {
      if (node.data.get("deleted")) continue; // a deleted track, and what's in it
      const copy = to.createNode(parent);
      ids.set(node.id, copy.id);
      nodes.push([node, copy]);
      step();
      walk(node.children() ?? [], copy.id);
    }
  };
  walk(from.roots());
  for (const [node, copy] of nodes) fill(node.data, copy.data, ids, step, true);

  const clips = src.getMap("clips");
  const live = new Set(clips.keys().filter((id) => liveClip(clips.get(id), ids)));
  const roots = src.getShallowValue() as Record<string, string>;
  for (const [name, cid] of Object.entries(roots)) {
    const kind = cid.slice(cid.lastIndexOf(":") + 1);
    if (kind === "Tree") continue; // only `structure`, done above
    if (name === "clips") {
      const d = doc.getMap("clips");
      for (const id of live) fill(clips.get(id) as LoroMap, d.setContainer(id, new LoroMap()), ids, step, true);
      continue;
    }
    if (name === "files") {
      const s = src.getMap("files"), d = doc.getMap("files");
      for (const hash of s.keys()) {
        const f = s.get(hash) as { deleted?: unknown } | undefined;
        if (!f || f.deleted || !keepFile(hash)) continue;
        d.set(hash, swap(f, ids) as never);
        step();
      }
      continue;
    }
    if (name === "autoPts" || name === "autoWr") {
      // Points and write ranges of a deleted track's lanes stay behind.
      const s = src.getMap(name), d = doc.getMap(name);
      for (const k of s.keys()) {
        const v = s.get(k);
        const ref = Array.isArray(v) ? v[0] : undefined;
        if (typeof ref === "string" && deadId(ref, ids)) continue;
        if (isContainer(v)) fill(v, d.setContainer(k, fresh(v.kind())), ids, step, true);
        else d.set(k, swap(v, ids) as never);
        step();
      }
      continue;
    }
    // Delete Time's moves (model.ts shiftBy) of the clips that come along.
    if (kind === "Counter" && name.startsWith("dt:") && !live.has(name.slice(3))) continue;
    const s = rootOf(src, name, kind), d = rootOf(doc, swap(name, ids) as string, kind);
    if (s && d) fill(s, d, ids, step, true);
  }
  doc.setNextCommitOrigin("sys:copy");
  doc.commit();
  return { doc, ids };
}

function rootOf(doc: LoroDoc, name: string, kind: string): Container | null {
  switch (kind) {
    case "Map": return doc.getMap(name);
    case "List": return doc.getList(name);
    case "MovableList": return doc.getMovableList(name);
    case "Text": return doc.getText(name);
    case "Counter": return doc.getCounter(name);
    default: return null;
  }
}

/**
 * The song's comments for its clean copy: every comment, reply, like,
 * resolve and delete is the sharer's (`me`), and anything someone else did
 * keeps them in `orig` ({id, name}). Clips and tracks they're on get their
 * copies' ids.
 */
export function cleanComments(src: LoroDoc, ids: Map<string, string>, me: string, nameOf: (id: string) => string | null): LoroDoc {
  const doc = new LoroDoc();
  let n = 0;
  const step = () => { if (++n % 400 === 0) { doc.setNextCommitOrigin("sys:copy"); doc.commit(); } };
  const orig = (who: unknown) => (typeof who === "string" && who && who !== me ? { orig: { id: who, name: nameOf(who) } } : {});
  const byMe = (v: unknown) => (v && typeof v === "object" && "by" in v ? { ...(v as object), by: me } : v);
  const s = src.getMap("comments"), d = doc.getMap("comments");
  for (const id of s.keys()) {
    const c = s.get(id);
    if (!(c instanceof LoroMap) || c.get("deleted")) continue; // a deleted comment stays behind
    // Its author first: the copy goes up in pieces, and the relay takes a
    // new comment only with its sender as author, in every piece.
    const m = d.setContainer(id, new LoroMap());
    m.set("author", me);
    for (const [a, b] of Object.entries(orig(c.get("author")))) m.set(a, b as never);
    for (const k of c.keys()) {
      const v = c.get(k);
      if (k === "author") continue;
      else if (k === "resolved" || k === "deleted") m.set(k, byMe(v) as never);
      else if (k === "replies" && v instanceof LoroMap) {
        const r = m.setContainer("replies", new LoroMap());
        for (const rid of v.keys()) {
          const x = v.get(rid) as Record<string, unknown> | undefined;
          if (!x || typeof x !== "object" || isContainer(x) || x.deleted) continue;
          r.set(rid, swap({ ...x, author: me, ...orig(x.author), deleted: null }, ids) as never);
          step();
        }
      } else if (k === "reactions" && v instanceof LoroMap) {
        // "emoji|user" keys: the sharer's like once per emoji.
        const r = m.setContainer("reactions", new LoroMap());
        for (const key of v.keys()) {
          const x = v.get(key);
          if (x == null) continue;
          r.set(`${key.slice(0, key.lastIndexOf("|") + 1)}${me}`, x as never);
        }
      } else if (isContainer(v)) fill(v, m.setContainer(k, fresh(v.kind())), ids, step);
      else m.set(k, swap(v, ids) as never);
      step();
    }
  }
  // Only `comments`: the relay takes nothing else in a comments doc (room.rs comment_rules_ok).
  doc.setNextCommitOrigin("sys:copy");
  doc.commit();
  return doc;
}

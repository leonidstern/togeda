import { LoroMap, type LoroDoc } from "loro-crdt/web";

/**
 * Comments, replies, likes, resolves and deletes made in a song that's only
 * here before anyone signed in carry no author (""). The relay takes a new
 * comment only from its author (room.rs comment_rules_ok), so before the
 * comments doc first goes up they become the person who shared it, but
 * only what this person's own peers wrote last (`mine`): comments brought
 * in from someone else's .togeda are never made theirs. Runs before every
 * connection (sync/client.ts `prepare`); a second run changes nothing.
 * Committed with a sys: origin, which Undo leaves out. Used by ../localProjects.ts; scripts/claim-comments-test.mjs.
 */
export function claimComments(doc: LoroDoc, me: string, mine: (peer: string) => boolean = () => true): number {
  const byMe = (v: unknown) => (v && typeof v === "object" && (v as { by?: unknown }).by === "" ? { ...(v as object), by: me } : v);
  const by = (m: LoroMap, key: string) => { const p = m.getLastEditor(key); return p !== undefined && mine(String(p)); };
  let n = 0;
  const comments = doc.getMap("comments");
  for (const id of comments.keys()) {
    const m = comments.get(id);
    if (!(m instanceof LoroMap)) continue;
    if (m.get("author") === "" && by(m, "author")) { m.set("author", me); n++; }
    for (const key of ["resolved", "deleted"]) {
      const v = m.get(key), w = byMe(v);
      if (w !== v && by(m, key)) { m.set(key, w as never); n++; }
    }
    const replies = m.get("replies");
    if (replies instanceof LoroMap) {
      for (const rid of replies.keys()) {
        const r = replies.get(rid) as Record<string, unknown> | undefined;
        if (!r || typeof r !== "object" || r instanceof LoroMap || !by(replies, rid)) continue;
        const fixed = { ...r, ...(r.author === "" ? { author: me } : {}), deleted: byMe(r.deleted) };
        if (r.author === "" || fixed.deleted !== r.deleted) { replies.set(rid, fixed); n++; }
      }
    }
    const reactions = m.get("reactions");
    if (reactions instanceof LoroMap) {
      for (const k of reactions.keys()) {
        if (!k.endsWith("|") || !by(reactions, k)) continue;
        const v = reactions.get(k);
        reactions.delete(k);
        if (v != null) reactions.set(`${k}${me}`, v);
        n++;
      }
    }
  }
  if (n) { doc.setNextCommitOrigin("sys:claim"); doc.commit(); }
  return n;
}

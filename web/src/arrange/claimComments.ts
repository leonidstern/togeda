import { LoroMap, type LoroDoc } from "loro-crdt/web";

/**
 * Comments, replies, resolves and deletes made while signed out carry no author (""). The relay takes a new
 * comment only from its author (room.rs comment_rules_ok), so before the comments doc connects they become the
 * signed-in person's. Runs before every connection (sync/client.ts `prepare`); a second run changes nothing.
 * Committed with a sys: origin, which Undo leaves out.
 */
export function claimComments(doc: LoroDoc, me: string): number {
  const byMe = (v: unknown) => (v && typeof v === "object" && (v as { by?: unknown }).by === "" ? { ...(v as object), by: me } : v);
  let n = 0;
  const comments = doc.getMap("comments");
  for (const id of comments.keys()) {
    const m = comments.get(id);
    if (!(m instanceof LoroMap)) continue;
    if (m.get("author") === "") { m.set("author", me); n++; }
    for (const key of ["resolved", "deleted"]) {
      const v = m.get(key), w = byMe(v);
      if (w !== v) { m.set(key, w as never); n++; }
    }
    const replies = m.get("replies");
    if (replies instanceof LoroMap) {
      for (const rid of replies.keys()) {
        const r = replies.get(rid) as Record<string, unknown> | undefined;
        if (!r || typeof r !== "object" || r instanceof LoroMap) continue;
        const fixed = { ...r, ...(r.author === "" ? { author: me } : {}), deleted: byMe(r.deleted) };
        if (r.author === "" || fixed.deleted !== r.deleted) { replies.set(rid, fixed); n++; }
      }
    }
  }
  if (n) { doc.setNextCommitOrigin("sys:claim"); doc.commit(); }
  return n;
}

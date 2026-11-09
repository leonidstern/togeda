// Comments written in a song that's only on this computer before anyone signed
// in have no author; Share makes them the sharer's before the comments doc
// first goes up, or the relay refuses them (room.rs comment_rules_ok:
// a new comment, reply or like must be the sender's own).
// Usage (from web/): node scripts/claim-comments-test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createServer } from "vite";

const loro = await import("loro-crdt/web");
loro.initSync({ module: readFileSync(new URL("../node_modules/loro-crdt/web/loro_wasm_bg.wasm", import.meta.url)) });
const vite = await createServer({
  root: new URL("..", import.meta.url).pathname, configFile: false, appType: "custom", logLevel: "error",
  server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] },
});
const { claimComments } = await vite.ssrLoadModule("/src/arrange/claimComments.ts");
await vite.close();
const { LoroDoc, LoroMap } = loro;

// As collab.ts writes them, with no one signed in (myId() is "").
const doc = new LoroDoc();
const cmap = doc.getMap("comments");
const a = cmap.setContainer("c1", new LoroMap());
a.set("author", ""); a.set("at", 1); a.set("body", "Too loud here"); a.set("mentions", []);
a.set("resolved", { by: "", at: 2 });
a.setContainer("replies", new LoroMap()).set("r1", { author: "", at: 3, body: "Fixed", mentions: [], deleted: null });
const likes = a.ensureMergeableMap("reactions");
likes.set("c1|", "👍");
likes.set("r1|", null);
// One from someone else, brought in from their file: left alone.
const b = cmap.setContainer("c2", new LoroMap());
b.set("author", "ben"); b.set("at", 4); b.set("body", "Kick?"); b.set("mentions", []); b.set("resolved", null);
b.setContainer("replies", new LoroMap());
doc.commit();

const n = claimComments(doc, "anna");
const v = doc.getMap("comments").toJSON();
assert.equal(v.c1.author, "anna");
assert.equal(v.c1.resolved.by, "anna");
assert.equal(v.c1.replies.r1.author, "anna");
const r = doc.getMap("comments").get("c1").ensureMergeableMap("reactions").toJSON();
assert.deepEqual(r, { "c1|anna": "👍" }, "a like moves to the sharer's key; a taken-back one goes");
assert.equal(v.c2.author, "ben");
assert.ok(n >= 4);
assert.equal(claimComments(doc, "anna"), 0, "a second run changes nothing");
console.log("ok   claim comments");

// A comment with no author that someone else wrote (their .togeda): never made the sharer's.
{
  const theirs = new LoroDoc();
  theirs.setPeerId(7n);
  const c = theirs.getMap("comments").setContainer("x1", new LoroMap());
  c.set("author", ""); c.set("at", 1); c.set("body", "Not mine"); c.set("mentions", []); c.set("resolved", null);
  c.setContainer("replies", new LoroMap());
  theirs.commit();
  const here = new LoroDoc();
  here.setPeerId(9n);
  here.import(theirs.export({ mode: "snapshot" }));
  const own = here.getMap("comments").setContainer("x2", new LoroMap());
  own.set("author", ""); own.set("at", 2); own.set("body", "Mine"); own.set("mentions", []); own.set("resolved", null);
  own.setContainer("replies", new LoroMap());
  here.commit();
  claimComments(here, "anna", (p) => p !== "7");
  const v = here.getMap("comments").toJSON();
  assert.equal(v.x1.author, "", "someone else's stays theirs");
  assert.equal(v.x2.author, "anna");
  console.log("ok   someone else's comments aren't claimed");
}

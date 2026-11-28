// Put Online's clean copy (../src/arrange/cleanCopy.ts): the song as it is
// now, with no history and new track ids, plays the same: tracks in order,
// Main, a return with its sends, a group, a mix group, clips where they play
// (after Delete Time too), automation, markers, notes; deleted tracks and
// clips and unticked Project Audio stay behind; comments become the
// sharer's, with who wrote them kept.
// Usage (from web/): node scripts/clean-copy-test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createServer } from "vite";

const loro = await import("loro-crdt/web");
loro.initSync({ module: readFileSync(new URL("../node_modules/loro-crdt/web/loro_wasm_bg.wasm", import.meta.url)) });
const vite = await createServer({
  root: new URL("..", import.meta.url).pathname, configFile: false, appType: "custom", logLevel: "error",
  server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] },
});
const { Model } = await vite.ssrLoadModule("/src/arrange/model.ts");
const { cleanSong, cleanComments } = await vite.ssrLoadModule("/src/arrange/cleanCopy.ts");
const { thread, reply } = await vite.ssrLoadModule("/src/arrange/peer.ts");
await vite.close();
const { LoroDoc, LoroMap } = loro;

const BAR = 4 * 960;
const H = (c) => c.repeat(64);
const doc = new LoroDoc();
const src = new Model(doc, "anna");
const main = src.tree.createNode();
main.data.set("kind", "master");
main.data.set("name", "Master");
src.meta.set("masterId", main.id);
doc.commit();

const drums = src.addTrack("Drums", 1);
const bass = src.addTrack("Bass", 2);
const gone = src.addTrack("Scratch", 3);
const verb = src.addReturn("Verb");
src.setSend(drums, verb, -6, false);
const group = src.groupTracks([drums, bass], "Rhythm");
src.addMixGroup([drums, bass], "Band");
src.addClip({ track: drums, tick: 8 * BAR, blob: H("a"), frames: 48000, name: "Fill" });
src.addClip({ track: bass, tick: 0, blob: H("b"), frames: 48000, name: "Bass Line" });
const dropped = src.addClip({ track: bass, tick: 16 * BAR, blob: H("c"), frames: 48000, name: "Old Take" });
src.addClip({ track: gone, tick: 0, blob: H("d"), frames: 48000, name: "Scratch Vox" });
for (const [h, n] of [["a", "Fill.wav"], ["b", "Bass.wav"], ["c", "Old.wav"], ["d", "Scratch.wav"], ["e", "Unused.wav"], ["f", "Kept.wav"]]) src.addFile(H(h), n, 48000);
src.editAuto(bass, "vol", { put: [{ tick: 0, v: -5 }, { tick: BAR, v: -2 }] });
src.editAuto(gone, "vol", { put: [{ tick: 0, v: -9 }] });
src.addMarker(4 * BAR, "Chorus");
src.setNotes("Bring the bass up in the chorus.");
doc.commit();
src.clipMap.get(dropped).set("deleted", { by: "anna", at: 1 });
src.deleteTrack(gone);
doc.commit();
src.deleteTime(2 * BAR, 4 * BAR); // the fill moves to bar 6
doc.commit();
for (let i = 0; i < 50; i++) { src.setNotes(`Draft ${i}`); doc.commit(); } // history the copy leaves behind
src.setNotes("Bring the bass up in the chorus.");
doc.commit();

const used = new Set([H("a"), H("b")]);
const { doc: copyDoc, ids } = cleanSong(doc, (h) => used.has(h) || h === H("f"));
const copy = new Model(copyDoc, "anna");

const names = (m) => m.tracks().map((t) => t.name);
assert.deepEqual(names(copy), names(src), "the same tracks in the same order");
assert.ok(!names(copy).includes("Scratch"), "a deleted track stays behind");
assert.deepEqual(copy.returns().map((r) => r.name), ["Verb"]);
const t = (m, n) => m.tracks().find((x) => x.name === n);
assert.equal(t(copy, "Drums").id, ids.get(drums), "new ids");
assert.notEqual(t(copy, "Drums").id, drums);
assert.deepEqual(Object.keys(t(copy, "Drums").sends), [ids.get(verb)], "the send goes to the copy's return");
assert.equal(copy.meta.get("masterId"), ids.get(main.id), "Main is the copy's Main");
assert.ok(copy.tree.getNodeByID(ids.get(drums)).parent()?.id === ids.get(group), "still in its group");
assert.equal(copy.mixGroups().length, 1);
const at = (m, track) => m.clips().filter((c) => c.span.t === track).map((c) => [c.name, m.spanOf(c.id).s / BAR]);
assert.deepEqual(at(copy, ids.get(drums)), [["Fill", 6]], "Delete Time's move comes along");
assert.deepEqual(at(copy, ids.get(bass)), [["Bass Line", 0]], "a deleted clip stays behind");
assert.equal(copy.clips().length, 2);
assert.deepEqual(copy.autoLane(ids.get(bass), "vol")?.pts.map((p) => p.v), [-5, -2], "automation follows its track");
assert.equal(copyDoc.getMap("autoPts").size, 2, "a deleted track's automation stays behind");
assert.deepEqual(copy.markers().map((m) => m.name), ["Chorus"]);
assert.equal(copy.notes?.() ?? copyDoc.getText("notes").toString(), "Bring the bass up in the chorus.");
assert.deepEqual(copy.files().map((f) => f.name).sort(), ["Bass.wav", "Fill.wav", "Kept.wav"], "only used and ticked files");
// No history: only the copy's own peer, and far fewer changes than the song's.
assert.deepEqual([...copyDoc.oplogVersion().toJSON().keys()].map(String), [copyDoc.peerIdStr]);
assert.ok(copyDoc.export({ mode: "snapshot" }).length < doc.export({ mode: "snapshot" }).length, "smaller than the song with its history");
assert.ok(!new TextDecoder().decode(copyDoc.export({ mode: "snapshot" })).includes("Draft 3"), "old drafts don't go");

// Comments: the sharer's, with who wrote them kept.
const cdoc = new LoroDoc();
const cm = cdoc.getMap("comments");
const a = cm.setContainer("c1", new LoroMap());
a.set("author", "me-id"); a.set("body", "Louder"); a.set("anchor", { t: drums, s: 0 }); a.set("resolved", null);
const r = a.setContainer("replies", new LoroMap());
r.set("r1", { author: "ben-id", at: 1, body: "Agreed", mentions: [], deleted: null });
const re = a.setContainer("reactions", new LoroMap());
re.set("👍|ben-id", 1);
r.set("r2", { author: "ben-id", at: 2, body: "Never mind", mentions: [], deleted: { by: "ben-id", at: 3 } });
const old = cm.setContainer("c3", new LoroMap());
old.set("author", "ben-id"); old.set("body", "Deleted"); old.set("deleted", { by: "ben-id", at: 4 });
const b = cm.setContainer("c2", new LoroMap());
b.set("author", "ben-id"); b.set("at", 2); b.set("body", "Too long"); b.set("anchor", { k: "song" }); b.set("resolved", { by: "ben-id", at: 2 });
cdoc.commit();
const cc = cleanComments(cdoc, ids, "me-id", (id) => (id === "ben-id" ? "Ben" : null)).getMap("comments");
const c1 = cc.get("c1"), c2 = cc.get("c2");
assert.equal(c1.get("author"), "me-id");
assert.equal(c1.get("orig"), undefined, "the sharer's own comment needs no note");
assert.deepEqual(c1.get("anchor"), { t: ids.get(drums), s: 0 }, "on the copy's track");
assert.deepEqual(c1.get("replies").get("r1").author, "me-id");
assert.deepEqual(c1.get("replies").get("r1").orig, { id: "ben-id", name: "Ben" });
assert.equal(c1.get("reactions"), undefined, "old likes stay behind (likes were removed, 2026-11-28)");
assert.equal(c2.get("author"), "me-id");
assert.deepEqual(c2.get("orig"), { id: "ben-id", name: "Ben" }, "who wrote it is kept");
assert.equal(c2.get("resolved").by, "me-id");
assert.deepEqual(c1.get("replies").keys(), ["r1"], "a deleted reply stays behind");
assert.equal(cc.get("c3"), undefined, "a deleted comment stays behind");
// The page reads who wrote it (peer.ts).
assert.deepEqual(thread.parse(c2.toJSON()).orig, { id: "ben-id", name: "Ben" });
assert.deepEqual(reply.parse(c1.get("replies").get("r1")).orig, { id: "ben-id", name: "Ben" });
console.log("clean copy: all passed");

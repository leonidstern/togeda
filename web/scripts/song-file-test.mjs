// The song folder's .togeda (web/src/arrange/songFile.ts): one file with the
// song and its history, the comments and every plug-in setting the song
// uses; it reads back exactly; a first-version bare snapshot still reads; a
// newer format is refused with a reason. Bringing a file's edits into a song
// this computer has (web/src/arrange/songMerge.ts): what the file has that the
// song doesn't, by author; importing it loses nothing on either side.
// Usage (from web/): node scripts/song-file-test.mjs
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
const { songFileBlob, readSongFile } = await vite.ssrLoadModule("/src/arrange/songFile.ts");
const { Zip } = await vite.ssrLoadModule("/src/arrange/dawproject/zip.ts");
const { zip, crc32 } = await vite.ssrLoadModule("/src/arrange/zipwrite.ts");
const { LoroDoc } = loro;

let failures = 0;
const test = async (name, fn) => {
  try { await fn(); console.log(`ok   ${name}`); } catch (e) { failures++; console.log(`FAIL ${name}: ${e.message}`); }
};

const doc = new LoroDoc();
const m = new Model(doc, "anna");
const main = m.tree.createNode();
main.data.set("kind", "master");
m.meta.set("masterId", main.id);
m.importProject({ bpm: 120, sig: [4, 4], clearEmpty: false, markers: [], master: null, tracks: [
  { kind: "audio", name: "Drums", color: 1, volumeDb: -3, pan: 0, mute: false, fx: [], sends: [], out: null, auto: [],
    clips: [{ tick: 0, blob: "a".repeat(64), frames: 96000, offset: 0, name: "Kick", fades: null }] }] });
doc.commit();
const comments = new LoroDoc();
comments.getMap("comments").set("c1", "Louder kick");
comments.commit();
const PLUG = "b".repeat(64);
const plugins = new Map([[PLUG, Buffer.from("plug-in settings").toString("base64")]]);
const project = "0e9b6c62-1111-4222-8333-444455556666";
const blob = songFileBlob({ project, name: "Night Drive", song: doc.export({ mode: "snapshot" }), comments: comments.export({ mode: "snapshot" }), plugins });
const bytes = new Uint8Array(await blob.arrayBuffer());

await test("one file: the song, its comments and its plug-in settings; no audio", async () => {
  const names = [...(await Zip.open(blob)).entries.keys()].sort();
  assert.deepEqual(names, ["comments.loro", `plugins/${PLUG}`, "song.loro", "togeda.json"]);
});

await test("it reads back exactly", async () => {
  const r = await readSongFile(bytes);
  assert.equal(r.project, project);
  assert.equal(r.name, "Night Drive");
  const d = new LoroDoc(); d.import(r.song);
  assert.deepEqual(d.oplogVersion().toJSON(), doc.oplogVersion().toJSON(), "the same history");
  assert.equal(new Model(d, "x").tracks()[0].name, "Drums");
  const c = new LoroDoc(); c.import(r.comments);
  assert.equal(c.getMap("comments").get("c1"), "Louder kick", "the comments");
  assert.equal(r.plugins.get(PLUG), plugins.get(PLUG), "the plug-in settings");
});

await test("a first-version .togeda (a bare song) still reads", async () => {
  const r = await readSongFile(doc.export({ mode: "snapshot" }));
  assert.equal(r.project, null);
  assert.equal(r.comments, null);
  const d = new LoroDoc(); d.import(r.song);
  assert.equal(new Model(d, "x").tracks()[0].name, "Drums");
});

await test("a newer format says to update Togeda", async () => {
  const info = new TextEncoder().encode(JSON.stringify({ format: 99, project, name: "X" }));
  const song = doc.export({ mode: "snapshot" });
  const newer = zip([{ name: "togeda.json", data: new Blob([info]), crc: crc32(info) }, { name: "song.loro", data: new Blob([song]), crc: crc32(song) }]);
  await assert.rejects(readSongFile(new Uint8Array(await newer.arrayBuffer())), /newer Togeda/);
});

const { newEdits } = await vite.ssrLoadModule("/src/arrange/songMerge.ts");

await test("a file's new edits are counted by author; the same song has none", async () => {
  const here = new LoroDoc(); here.import(doc.export({ mode: "snapshot" }));
  assert.equal(newEdits(here.oplogVersion(), doc.export({ mode: "snapshot" })).total, 0);
  // Elsewhere (another peer), two separate changes; here, one of its own at the same time.
  const there = new LoroDoc(); there.import(doc.export({ mode: "snapshot" })); there.setPeerId(77n);
  there.getMap("meta").set("bpm", 98); there.commit();
  there.getMap("meta").set("notes", "from the other Mac"); there.commit();
  here.setPeerId(55n); here.getMap("meta").set("sig", [3, 4]); here.commit();
  const n = newEdits(here.oplogVersion(), there.export({ mode: "snapshot" }));
  assert.equal(n.total, 2);
  assert.deepEqual([...n.byPeer], [["77", 2]]);
  // Brought in, both sides stay: the other Mac's tempo and notes, and this one's signature.
  here.import(there.export({ mode: "snapshot" }));
  const meta = here.getMap("meta").toJSON();
  assert.equal(meta.bpm, 98); assert.equal(meta.notes, "from the other Mac"); assert.deepEqual(meta.sig, [3, 4]);
  assert.equal(newEdits(here.oplogVersion(), there.export({ mode: "snapshot" })).total, 0);
});

const { versionName } = await vite.ssrLoadModule("/src/arrange/songMerge.ts");
test("an agent's run comes with its name, for the version saved before it", () => {
  const here = new LoroDoc(); here.import(doc.export({ mode: "snapshot" }));
  const there = new LoroDoc(); there.import(doc.export({ mode: "snapshot" })); there.setPeerId(88n);
  there.setNextCommitMessage("Claude: tempo 90"); there.getMap("meta").set("bpm", 90); there.commit();
  there.setNextCommitMessage("Claude: section 9 Bridge"); there.getMap("meta").set("notes", "x"); there.commit();
  const n = newEdits(here.oplogVersion(), there.export({ mode: "snapshot" }));
  assert.deepEqual(n.messages, ["Claude: tempo 90", "Claude: section 9 Bridge"]);
  assert.equal(versionName(n.messages), "Before Claude: tempo 90 and 1 more");
  assert.equal(versionName(["Claude: tempo 90"]), "Before Claude: tempo 90");
  assert.equal(versionName([]), "Before edits to the project file");
});

await vite.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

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
// The song folder's page side (songFolder.ts) without the page: the project list and plug-in settings it reads
// stand in (they reach the account and the page's document).
const stubs = {
  localProjects: "export const localProjects = () => []; export const setLocalProject = () => {};",
  fxstates: "export const loadFxState = async () => null;",
};
const vite = await createServer({
  root: new URL("..", import.meta.url).pathname, configFile: false, appType: "custom", logLevel: "error",
  server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] },
  plugins: [{
    name: "song-folder-stubs", enforce: "pre",
    resolveId(id, importer) { const k = /(localProjects|fxstates)$/.exec(id)?.[1]; return k && importer?.endsWith("songFolder.ts") ? `\0stub:${k}` : null; },
    load(id) { return id.startsWith("\0stub:") ? stubs[id.slice(6)] : null; },
  }],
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

// ---------- The window never writes over history it doesn't have (Leo 2026-11-28, "do recs" 0) ----------
// What happened: a window had a .togeda an agent made open as a new project whose doc was only a fresh start named
// after it (120 BPM, one empty Audio 1). An agent edited the folder's file, which still held the whole song, and the
// window's next write replaced it with its own doc: the song's tracks, plug-ins and tempo were gone from the file.
// Here the page's SongFolder (../src/arrange/songFolder.ts) runs against a stand-in for the app's song folder, with
// the app's rule: a write is refused only while the file changed since the window's last look.
const { SongFolder } = await vite.ssrLoadModule("/src/arrange/songFolder.ts");
const { takeOutside, holds, sameProject, structural, editLabel } = await vite.ssrLoadModule("/src/arrange/songMerge.ts");
/** The empty start every new project has (../src/localProjects.ts startSong): Main and one empty "Audio 1", 120 BPM. */
function startSong(d) {
  const meta = d.getMap("meta");
  meta.set("schema", 1); meta.set("ppq", 960); meta.set("rate", 48000); meta.set("bpm", 120); meta.set("sig", [4, 4]);
  const tree = d.getTree("structure"), master = tree.createNode();
  master.data.set("kind", "master"); master.data.set("name", "Master"); meta.set("masterId", master.id);
  const t = tree.createNode();
  t.data.set("kind", "audio"); t.data.set("name", "Audio 1"); t.data.set("color", 0); t.data.set("volumeDb", 0); t.data.set("pan", 0); t.data.set("mute", false);
  d.commit({ origin: "sys:genesis" });
}
const bytesOf = async (b) => new Uint8Array(await b.arrayBuffer());
// The page sends the file in base64 pieces through a FileReader (the browser's; Node has none).
globalThis.FileReader ??= class {
  readAsDataURL(b) { b.arrayBuffer().then((a) => { this.result = `data:;base64,${Buffer.from(a).toString("base64")}`; this.onload(); }, (e) => { this.error = e; this.onerror(); }); }
};
const fileOf = (d, name = "Song") => songFileBlob({ project: "p1", name, song: d.export({ mode: "snapshot" }), comments: null, plugins: new Map() });
/** The app's song folder for one project: the file, and whether it changed since the window last wrote or read it. */
function folderApp(file) {
  const app = { file, changed: false, writes: 0, state: "ready" };
  Object.assign(app, {
    songOpen: async () => ({ have: [], locked: false }),
    songCheck: async () => { const r = { changed: app.changed, audio: [], token: app.changed ? "t" : undefined }; app.changed = false; return r; },
    openRead: async () => bytesOf(app.file),
    songLock: async () => {},
    songWrite: async (c) => {
      if (c.kind === "song" && c.offset === 0 && app.changed) throw Object.assign(new Error("changed"), { code: "song-changed" });
      app.file = new Blob([Buffer.from(c.data, "base64")]); app.writes++;
      return { done: true };
    },
  });
  return app;
}
const host = (d, said) => ({
  project: "p1", local: true, owners: async () => new Map(), song: { doc: d, ownPeers: () => [], adoptPeers: async () => {} }, comments: null,
  saveVersion: async () => {}, storeSetting: async () => {}, importSounds: async () => 0, openAsNew: async () => {}, ask: async () => true, say: (t) => said.push(t),
});
/** The agent's song: a project made headless, its tempo and a Bass track, then one run on the Bass fader. */
function agentSong() {
  const d = new LoroDoc(); d.setPeerId(7n); startSong(d);
  d.setNextCommitMessage("Claude: arrange"); const am = new Model(d, "agent"); am.setTempo(93); const bass = am.addTrack("Bass"); d.commit();
  return { d, bass };
}
const agentEdit = (d, bass, db) => {
  const e = new LoroDoc(); e.import(d.export({ mode: "snapshot" })); e.setPeerId(8n);
  e.setNextCommitMessage(`Claude: mix Bass --volume ${db}`); new Model(e, "agent").setTrack(bass, { volumeDb: db }); e.commit();
  return e;
};
/** The page's SongFolder on one open song, its edits from outside brought in by takeOutside, as main.tsx does. */
function window_(d, app, said) {
  const sf = new SongFolder(app, () => ({ project: "p1", name: "Song", doc: d, comments: null, model: new Model(d, "me"), media: null }), async (p, token, changed) => {
    const parts = await readSongFile(await app.openRead(token));
    await takeOutside(host(d, said), parts, "Song.togeda");
    const f = new LoroDoc(); f.import(parts.song);
    return holds(d.oplogVersion(), f.oplogVersion());
  });
  sf.openFor = "p1";
  return sf;
}
const songIn = async (app) => { const d = new LoroDoc(); d.import((await readSongFile(await bytesOf(app.file))).song); return new Model(d, "x"); };

await test("the window with a fresh start never replaces a file that holds a whole song", async () => {
  const { d: agent, bass } = agentSong();
  const app = folderApp(fileOf(agent));
  const mine = new LoroDoc(); startSong(mine); // the window's doc: a fresh start, not the file's history
  const said = [];
  const sf = window_(mine, app, said);
  app.file = fileOf(agentEdit(agent, bass, -6)); app.changed = true; // the agent edits the folder's file
  await sf.check("p1");
  await sf.writeSong({ project: "p1", name: "Song", doc: mine, comments: null, model: new Model(mine, "me"), media: null });
  assert.equal(app.writes, 0, "the window wrote over the file");
  const m = await songIn(app);
  assert.equal(m.bpm(), 93);
  assert.equal(m.tracks().find((t) => t.name === "Bass")?.volumeDb, -6);
  assert.equal(new Model(mine, "me").tracks().length, 1, "another project went into the window's");
  assert.ok(said.some((t) => /different project/.test(t)), said.join(" | "));
});

await test("the window's own project takes only the agent's new changes, then writes them back", async () => {
  const { d: agent, bass } = agentSong();
  const app = folderApp(fileOf(agent));
  const mine = new LoroDoc(); mine.import(agent.export({ mode: "snapshot" })); mine.setPeerId(9n);
  const said = [];
  const sf = window_(mine, app, said);
  const edited = agentEdit(agent, bass, -6);
  assert.ok(!holds(mine.oplogVersion(), edited.oplogVersion()) && sameProject(mine, edited));
  app.file = fileOf(edited); app.changed = true;
  await sf.check("p1");
  assert.equal(new Model(mine, "me").track(bass)?.volumeDb, -6);
  await sf.writeSong({ project: "p1", name: "Song", doc: mine, comments: null, model: new Model(mine, "me"), media: null });
  assert.equal(app.writes, 1);
  const m = await songIn(app);
  assert.equal(m.bpm(), 93); assert.equal(m.track(bass)?.volumeDb, -6);
});

await test("a corrupt file in the folder is kept and never written over", async () => {
  const { d: agent } = agentSong();
  const mine = new LoroDoc(); mine.import(agent.export({ mode: "snapshot" }));
  const app = folderApp(new Blob([Buffer.from("PK\u0003\u0004 not a project")]));
  const sf = new SongFolder(app, () => null, async () => { try { await readSongFile(await app.openRead("t")); return true; } catch { return false; } });
  sf.openFor = "p1"; app.changed = true;
  await sf.check("p1");
  await sf.writeSong({ project: "p1", name: "Song", doc: mine, comments: null, model: new Model(mine, "me"), media: null });
  assert.equal(app.writes, 0);
  assert.equal(new Model(mine, "me").bpm(), 93);
});

await test("what an edit moves: a fader waits for a bar, tempo and new tracks for a section", () => {
  const { d: agent, bass } = agentSong();
  const upd = (f) => { const e = new LoroDoc(); e.import(agent.export({ mode: "snapshot" })); e.setPeerId(5n); f(new Model(e, "a")); e.commit(); return e.export({ mode: "update", from: agent.oplogVersion() }); };
  assert.equal(structural(agent, upd((m) => m.setTrack(bass, { volumeDb: -6 }))), false);
  assert.equal(structural(agent, upd((m) => m.setTempo(100))), true);
  assert.equal(structural(agent, upd((m) => m.addTrack("Keys"))), true);
  assert.equal(structural(agent, upd((m) => m.addMarker(960 * 16, "Chorus"))), true);
  assert.equal(editLabel(["Claude: mix Bass --volume -6"]), "Claude: Bass −6 dB");
  assert.equal(editLabel(["Claude: tempo 98", "Claude: section 9 Bridge"]), "Claude: 2 edits");
});

await vite.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

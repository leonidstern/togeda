// Copies of tracks (Duplicate Track, Import Tracks, Save as New Project:
// Model.duplicateTrack and copyTracksFrom) play their clips where the source
// plays them, also after Delete Time or Insert Silence moved them (those
// moves live in dt:<id> counters keyed by the source clip's id).
// Usage (from web/): node scripts/track-copy-test.mjs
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
await vite.close();
const { LoroDoc } = loro;

const song = () => {
  const doc = new LoroDoc();
  const m = new Model(doc, "anna");
  const main = m.tree.createNode();
  main.data.set("kind", "master");
  m.meta.set("masterId", main.id);
  doc.commit();
  return m;
};
const BAR = 4 * 960;
const src = song();
src.importProject({ bpm: 120, sig: [4, 4], clearEmpty: false, markers: [], master: null, tracks: [
  { kind: "audio", name: "Drums", color: 1, volumeDb: 0, pan: 0, mute: false, fx: [], sends: [], out: null, auto: [],
    clips: [{ tick: 8 * BAR, blob: "a".repeat(64), frames: 48000, offset: 0, name: "Fill", fades: null }] }] });
src.doc.commit();
src.deleteTime(2 * BAR, 4 * BAR);
src.doc.commit();
const drums = src.tracks().find((t) => t.name === "Drums").id;
const at = (m, track) => m.clips().filter((c) => c.span.t === track).map((c) => c.span.s / BAR);
assert.deepEqual(at(src, drums), [6], "Delete Time moved the fill to bar 6");

const dup = src.duplicateTrack(drums);
assert.deepEqual(at(src, dup), [6], "Duplicate Track: the copy's fill is at bar 6 too");
console.log("ok   Duplicate Track after Delete Time");

const dst = song();
const { tracks } = dst.copyTracksFrom(src, { ids: [drums] });
dst.doc.commit();
assert.deepEqual(at(dst, tracks[0]), [6], "Import Tracks / Save as New Project: the fill is at bar 6");
console.log("ok   copyTracksFrom after Delete Time");

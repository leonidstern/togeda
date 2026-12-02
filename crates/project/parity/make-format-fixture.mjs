// Writes crates/fixtures/format/full.togeda with the old TypeScript writer (songFileBlob): every part of the
// format (togeda.json, song.loro, comments.loro, two plug-in settings, versions.json with a deleted and an edited
// mark). Frozen on purpose: crates/project/src/file.rs tests read it so the format stays readable after web/src goes.
// Do not regenerate it (the Rust tests assert its exact content). Usage: node make-format-fixture.mjs
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "./lib.mjs";

const out = join(dirname(fileURLToPath(import.meta.url)), "../../fixtures/format");
mkdirSync(out, { recursive: true });
const { Model, loro, songFile, close } = await load();
const doc = new loro.LoroDoc();
const meta = doc.getMap("meta");
meta.set("schema", 1); meta.set("ppq", 960); meta.set("rate", 48000); meta.set("bpm", 96); meta.set("sig", [3, 4]);
const tree = doc.getTree("structure");
const master = tree.createNode();
master.data.set("kind", "master"); master.data.set("name", "Master");
meta.set("masterId", master.id);
const track = tree.createNode();
for (const [k, v] of Object.entries({ kind: "audio", name: "Bass", color: 2, volumeDb: -4, pan: 0, mute: false })) track.data.set(k, v);
doc.commit();
const m = new Model(doc, "anna");
m.addClip({ track: track.id, tick: 3840, blob: "a".repeat(64), frames: 96000, name: "Line" }, false);
doc.commit();
const cd = new loro.LoroDoc();
const t = cd.getMap("comments").setContainer("c1", new loro.LoroMap());
for (const [k, v] of Object.entries({ author: "anna", at: 1000, body: "Louder bass", mentions: [], anchor: { k: "song" }, deleted: null })) t.set(k, v);
const r = t.setContainer("replies", new loro.LoroMap());
const rm = r.setContainer("r1", new loro.LoroMap());
for (const [k, v] of Object.entries({ author: "ben", at: 1500, body: "Done", mentions: [], deleted: null })) rm.set(k, v);
cd.commit();
const P1 = "1".repeat(64), P2 = "2".repeat(64);
const blob = songFile.songFileBlob({
  project: "0e9b6c62-1111-4222-8333-444455556666", name: "Night Drive", song: doc.export({ mode: "snapshot" }), comments: cd.export({ mode: "snapshot" }),
  plugins: new Map([[P1, Buffer.from("settings one").toString("base64")], [P2, Buffer.from("two").toString("base64")]]),
  versions: [
    { id: "v1", kind: "named", name: "First mix", at: 1700000000000, by: "anna", vv: "00ab" },
    { id: "v2", kind: "auto", name: null, at: 1700000100000, by: "anna", vv: "", deleted: true, ed: 5 },
    { id: "v3", kind: "restore", name: "Back to v1", at: 1700000200000, by: "ben", vv: "01" },
  ],
});
writeFileSync(join(out, "full.togeda"), new Uint8Array(await blob.arrayBuffer()));
await close();
console.log("wrote full.togeda");

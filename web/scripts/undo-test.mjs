// Undo and redo of edits that make tracks (src/arrange/model.ts). Loro's redo
// re-creates an undone tree node under a new tree id, so clips, sends and
// track lookups must follow the id the track was made with.
// Usage: node web/scripts/undo-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const strip = async (name, out, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, name, { loader: "ts", format: "esm" });
  const tmp = new URL(out, import.meta.url);
  writeFileSync(tmp, edit(code));
  return tmp;
};
const peerTmp = await strip("peer.ts", "./.undo-test-peer.mjs");
const wmTmp = await strip("warpmap.ts", "./.undo-test-warpmap.mjs");
const valTmp = await strip("values.ts", "./.undo-test-values.mjs");
const tcTmp = await strip("timecode.ts", "./.undo-test-timecode.mjs");
const tempoMapTmp = await strip("tempomap.ts", "./.undo-test-tempomap.mjs");
process.on("exit", () => rmSync(tempoMapTmp, { force: true }));
const tmp = await strip("model.ts", "./.undo-test-model.mjs",
  (c) => c.replace(/"loro-crdt\/web"/g, '"loro-crdt"').replace(/"\.\/peer"/g, '"./.undo-test-peer.mjs"').replace(/"\.\/warpmap"/g, '"./.undo-test-warpmap.mjs"').replace(/"\.\/values"/g, '"./.undo-test-values.mjs"').replace(/"\.\/timecode"/g, '"./.undo-test-timecode.mjs"').replace(/"\.\/tempomap"/g, '"./.undo-test-tempomap.mjs"'));
const { Model } = await import(tmp.href);
rmSync(tmp);
rmSync(peerTmp);
rmSync(wmTmp);
rmSync(valTmp);
rmSync(tcTmp);
const { LoroDoc, UndoManager } = await import("loro-crdt");

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};

const doc = new LoroDoc();
doc.setPeerId(7n);
const undo = new UndoManager(doc, { maxUndoSteps: 200, mergeInterval: 0 });
const m = new Model(doc, "anna");
const ret = m.addReturn("Reverb");

// An import: the track and its clip as one step (main.tsx importAt).
undo.groupStart();
const t = m.addTrack("Vox");
m.addClip({ track: t, tick: 0, blob: "a".repeat(64), frames: 48000, name: "Vox" });
undo.groupEnd();
m.setSend(t, ret, -6, false);

undo.undo(); // send
undo.undo(); // import
ok("undo removes the imported track and clip in one step", m.tracks().length === 0 && m.clips().length === 0,
  `${m.tracks().length} tracks, ${m.clips().length} clips`);
undo.redo();
undo.redo();
const back = m.tracks()[0];
ok("redo brings the track back under its id", back?.id === t, `${back?.id} vs ${t}`);
ok("the redone clip is on that track", m.clips()[0]?.span.t === back?.id);
ok("the redone track's send is there", back?.sends[ret]?.[0] === -6, JSON.stringify(back?.sends));
m.setTrack(t, { volumeDb: -3 });
ok("edits reach the redone track by its id", m.track(t)?.volumeDb === -3);

// Twice more: still one track, same id.
for (let i = 0; i < 2; i++) { undo.undo(); undo.undo(); undo.undo(); undo.redo(); undo.redo(); undo.redo(); }
ok("repeated undo/redo keeps one track with the same id", m.tracks().length === 1 && m.tracks()[0].id === t,
  m.tracks().map((x) => x.id).join(","));

// A collaborator sees the same ids.
const ben = new Model(new LoroDoc(), "ben");
ben.doc.import(doc.export({ mode: "snapshot" }));
ok("a collaborator sees the clip on the track", ben.clips()[0]?.span.t === ben.tracks()[0]?.id && ben.tracks()[0]?.id === t);

// Projects from before kept ids: the tree id is the track id.
const old = new LoroDoc();
const n = old.getTree("structure").createNode();
n.data.set("kind", "audio");
n.data.set("name", "Old");
old.commit();
const om = new Model(old, "anna");
ok("tracks without a kept id use their tree id", om.tracks()[0]?.id === n.id && om.track(n.id)?.name === "Old");

// Section markers edited by three people at once (stress Y7).
{
  const docs = [1n, 2n, 3n].map((p) => { const d = new LoroDoc(); d.setPeerId(p); return d; });
  const sync = () => { for (const a of docs) for (const b of docs) if (a !== b) b.import(a.export({ mode: "update" })); };
  const [ma, mb, mc] = docs.map((d) => new Model(d, "anna"));
  const v = ma.addMarker(1920, "Verse"), ch = ma.addMarker(7680, "Chorus");
  sync();
  ma.setMarker(v, { name: "Verse 1" });
  mb.setMarker(v, { tick: 3840 });
  sync();
  const got = mc.markers().find((x) => x.id === v);
  ok("a rename and a move at once both stay", got?.name === "Verse 1" && got?.tick === 3840, JSON.stringify(got));
  ma.setMarker(ch, { name: "Hook" });
  mb.setMarker(ch, { tick: 9600 });
  mc.deleteMarker(ch);
  sync();
  ok("a delete at the same time wins", docs.every((d) => !new Model(d, "anna").markers().some((x) => x.id === ch)));
  // Projects from before: a marker as one plain value still reads, and edits.
  const old = new LoroDoc();
  old.getMap("markers").set("m1", { tick: 960, name: "Intro" });
  old.commit();
  const om = new Model(old, "anna");
  om.setMarker("m1", { name: "Start" });
  ok("an old plain marker reads and renames", JSON.stringify(om.markers()) === JSON.stringify([{ id: "m1", tick: 960, name: "Start", time: false }]), JSON.stringify(om.markers()));
}

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

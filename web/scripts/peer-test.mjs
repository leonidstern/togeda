// A collaborator's browser can write any value into the project doc
// (src/arrange/peer.ts). The model must skip or default what it can't use,
// keep everything valid, and stay fast enough to read every frame.
// Usage: node web/scripts/peer-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const strip = async (name, out, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, name, { loader: "ts", format: "esm" });
  const tmp = new URL(out, import.meta.url);
  writeFileSync(tmp, edit(code));
  return tmp;
};
const peerTmp = await strip("peer.ts", "./.peer-test-peer.mjs");
const wmTmp = await strip("warpmap.ts", "./.peer-test-warpmap.mjs");
const valTmp = await strip("values.ts", "./.peer-test-values.mjs");
const tcTmp = await strip("timecode.ts", "./.peer-test-timecode.mjs");
const tempoMapTmp = await strip("tempomap.ts", "./.peer-test-tempomap.mjs");
process.on("exit", () => rmSync(tempoMapTmp, { force: true }));
const tmp = await strip("model.ts", "./.peer-test-model.mjs",
  (c) => c.replace(/"loro-crdt\/web"/g, '"loro-crdt"').replace(/"\.\/peer"/g, '"./.peer-test-peer.mjs"').replace(/"\.\/warpmap"/g, '"./.peer-test-warpmap.mjs"').replace(/"\.\/values"/g, '"./.peer-test-values.mjs"').replace(/"\.\/timecode"/g, '"./.peer-test-timecode.mjs"').replace(/"\.\/tempomap"/g, '"./.peer-test-tempomap.mjs"'));
const { Model } = await import(tmp.href);
rmSync(tmp);
rmSync(peerTmp);
rmSync(wmTmp);
rmSync(valTmp);
rmSync(tcTmp);
const { LoroDoc, LoroMap } = await import("loro-crdt");

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
console.warn = () => {};

// Anna's project, then Mallory's edits arrive the way any peer's do: as a doc update.
const anna = new Model(new LoroDoc(), "anna");
const t = anna.addTrack("Bass");
const good = anna.addClip({ track: t, tick: 0, blob: "a".repeat(64), frames: 48000, name: "Good" });
anna.markerMap.set("m1", { tick: 3840, name: "Verse" });
anna.doc.commit();

const mallory = new Model(new LoroDoc(), "mallory");
mallory.doc.import(anna.doc.export({ mode: "snapshot" }));
const bad = (span) => {
  const c = mallory.clipMap.setContainer(`bad${Math.random()}`, new LoroMap());
  c.set("kind", "audio"); c.set("span", span); c.set("ct", 1);
};
bad({ t, s: "soon", o: 0, n: 48000 });
bad({ t, s: 0, o: 0, n: -5 });
bad([1, 2, 3]);
bad(null);
const gc = mallory.clip(good);
gc.set("gainDb", "loud"); gc.set("fades", [10, "x", "lin", "lin"]); gc.set("name", 42);
gc.set("warp", [true, "complex", "up", false]); gc.set("wb", -5);
mallory.markerMap.set("m2", { tick: "soon", name: "Before" }); // a stored tick may be below 0 (its Delete Time shift), but not text
mallory.markerMap.set("m3", "chorus");
const node = mallory.tree.roots().find((n) => n.id === t);
node.data.set("pan", 9); node.data.set("volumeDb", "max"); node.data.set("name", { x: 1 });
node.data.set("lane:x", { name: 1 }); node.data.set("comp:all", 7);
node.data.set("cmp:a", { s: 10, e: 5, lane: "x", at: 1 }); node.data.set("cmp:b", { s: 0, e: "end", lane: "x", at: 1 }); node.data.set("cmp:c", 3);
mallory.meta.set("bpm", 0); mallory.meta.set("sig", [4, 3]);
mallory.doc.commit();
anna.doc.import(mallory.doc.export({ mode: "update", from: anna.doc.oplogVersion() }));

const clips = anna.clips();
ok("clips with unusable spans are skipped", clips.length === 1 && clips[0].id === good, `${clips.length} clips`);
ok("bad clip fields fall back to defaults", clips[0].gainDb === 0 && clips[0].fades === null && clips[0].name === "");
ok("bad warp settings are ignored: the clip plays unwarped", clips[0].warp === null && clips[0].wb === null && anna.lengthTicks(clips[0]) === anna.framesToTicks(48000));
ok("bad markers are skipped", anna.markers().map((m) => m.name).join() === "Verse");
const tr = anna.tracks()[0];
ok("bad track fields fall back", tr.pan === 0 && tr.volumeDb === 0 && tr.name === "Track" && tr.lanes.length === 0 && !("all" in tr.comp) && tr.comps.length === 0);
ok("bad tempo and metre fall back", anna.bpm() === 120 && anna.sig().join("/") === "4/4");
ok("song end stays finite", Number.isFinite(anna.songEndTick()));

// Audio To from two people at once: Anna routes Kick into Bus while Ben
// routes Bus into Kick. Both edits merge; the later track in order loses its
// route on every browser, and a junk route plays to the master.
{
  const a = new Model(new LoroDoc(), "anna");
  const kick = a.addTrack("Kick"), bus = a.addTrack("Bus"), keys = a.addTrack("Keys");
  const b = new Model(new LoroDoc(), "ben");
  b.doc.import(a.doc.export({ mode: "snapshot" }));
  a.setAudioTo(kick, bus);
  b.setAudioTo(bus, kick);
  a.doc.import(b.doc.export({ mode: "update" }));
  b.doc.import(a.doc.export({ mode: "update" }));
  const ra = a.routes(), rb = b.routes();
  ok("concurrent loop: same result for both", JSON.stringify([...ra]) === JSON.stringify([...rb]));
  ok("concurrent loop: the first track keeps its route", ra.get(kick).to === bus && ra.get(bus).to === null && ra.get(bus).problem === "loop");
  ok("a route that would loop is refused in the menu", !a.canRoute(keys, keys) && a.canRoute(keys, bus) && !a.canRoute(bus, kick));
  const node = a.tree.getNodeByID(keys);
  node.data.set("out", 42);
  a.doc.commit();
  ok("a junk route plays to the master", a.routes().get(keys).to === null);
  node.data.set("out", "1@999");
  a.doc.commit();
  ok("a route to a missing track plays to the master", a.routes().get(keys).to === null && a.routes().get(keys).problem === "missing");
  a.deleteTrack(bus);
  ok("deleting the bus sends its sources to the master", a.routes().get(kick).to === null);
}

// Reading cost: 300 clips, as the arranger reads them when the scene changes.
const big = new Model(new LoroDoc(), "anna");
const bt = big.addTrack("Drums");
for (let i = 0; i < 300; i++) big.addClip({ track: bt, tick: i * 960, blob: null, frames: 24000, name: `c${i}` });
for (let i = 0; i < 20; i++) big.readClips(); // uncached (clips() keeps its result until the doc changes)
const t0 = performance.now();
for (let i = 0; i < 100; i++) big.readClips();
const ms = (performance.now() - t0) / 100;
ok("reading 300 clips stays under 10 ms (2.3 ms before the checks, on a dev machine)", ms < 10, `${ms.toFixed(2)} ms`);

// The kept read follows every change: own edits, uncommitted ones and a peer's.
const first = big.clips()[0];
big.clip(first.id).set("name", "renamed");
ok("an uncommitted edit shows at once", big.clips()[0].name === "renamed");
big.doc.commit();
ok("a committed edit shows", big.clips()[0].name === "renamed" && big.clips().length === 300);
const other = new Model(new LoroDoc(), "ben");
other.doc.import(big.doc.export({ mode: "snapshot" }));
other.addClip({ track: bt, tick: 0, blob: null, frames: 100, name: "ben's" });
big.doc.import(other.doc.export({ mode: "update", from: big.doc.oplogVersion() }));
ok("a collaborator's edit shows", big.clips().length === 301);

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

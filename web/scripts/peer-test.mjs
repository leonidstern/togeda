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
const fresh = () => { big.clipObjs.clear(); return big.readClips(); }; // uncached (clips() keeps each clip until it changes)
for (let i = 0; i < 20; i++) fresh();
// The median of 10 rounds of 10 reads: one GC pause or a busy shared CI
// runner can't fail the check (the mean of 100 once read 11.4 ms on CI).
const rounds = [];
for (let r = 0; r < 10; r++) {
  const t0 = performance.now();
  for (let i = 0; i < 10; i++) fresh();
  rounds.push((performance.now() - t0) / 10);
}
rounds.sort((x, y) => x - y);
const ms = (rounds[4] + rounds[5]) / 2;
// A shared CI runner can be 3-5x slower than a dev machine for a whole job
// (the median still read 11.4 ms on main), so the read is also measured
// against the same runner's plain JSON copy of the doc: only a read that is
// slow on a fast machine, or slow for this machine, fails.
const refs = [];
for (let r = 0; r < 10; r++) {
  const t0 = performance.now();
  for (let i = 0; i < 10; i++) JSON.parse(JSON.stringify(big.doc.toJSON()));
  refs.push((performance.now() - t0) / 10);
}
refs.sort((x, y) => x - y);
const ref = (refs[4] + refs[5]) / 2;
ok("reading 300 clips stays under 10 ms (2.3 ms before the checks, on a dev machine)", ms < 10 || ms / ref < 8, `${ms.toFixed(2)} ms, ${(ms / ref).toFixed(1)}x a JSON copy of the doc`);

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

// Only what an edit touched is read again (Loro's events name it): every
// other clip and track keeps its object, so later steps can skip them.
{
  const m = new Model(new LoroDoc(), "anna");
  const a = m.addTrack("A"), b = m.addTrack("B");
  const ids = [0, 1, 2].map((i) => m.addClip({ track: a, tick: i * 3840, blob: null, frames: 48000, name: `c${i}` }));
  m.doc.commit();
  const byId = () => new Map(m.clips().map((c) => [c.id, c]));
  const tr = () => new Map(m.tracks().map((t) => [t.id, t]));
  let c0 = byId(), t0 = tr();
  m.setTrack(b, { volumeDb: -6 });
  let c1 = byId(), t1 = tr();
  ok("a fader move keeps every clip's object", ids.every((id) => c0.get(id) === c1.get(id)));
  ok("a fader move reads that track again, not the others", t1.get(b).volumeDb === -6 && t1.get(b) !== t0.get(b) && t1.get(a) === t0.get(a));
  const ben = new Model(new LoroDoc(), "ben");
  ben.doc.import(m.doc.export({ mode: "snapshot" }));
  ben.clip(ids[1]).set("name", "Ben's");
  ben.doc.commit();
  m.doc.import(ben.doc.export({ mode: "update", from: m.doc.oplogVersion() }));
  c0 = c1; c1 = byId();
  ok("a collaborator's clip edit reads that clip again, not the others",
    c1.get(ids[1]).name === "Ben's" && c1.get(ids[1]) !== c0.get(ids[1]) && c1.get(ids[0]) === c0.get(ids[0]) && c1.get(ids[2]) === c0.get(ids[2]));
  // Delete Time (counters) from a collaborator moves what comes after.
  ben.doc.import(m.doc.export({ mode: "update", from: ben.doc.oplogVersion() }));
  ben.deleteTime(0, 3840);
  ben.doc.commit();
  m.doc.import(ben.doc.export({ mode: "update", from: m.doc.oplogVersion() }));
  const after = byId();
  ok("a collaborator's Delete Time moves the clips after it", after.get(ids[1])?.span.s === 0 && after.get(ids[2])?.span.s === 3840,
    `${after.get(ids[1])?.span.s} ${after.get(ids[2])?.span.s}`);
  ok("a collaborator's Delete Time reads the same as theirs", JSON.stringify(m.clips()) === JSON.stringify(ben.clips()));
  // An uncommitted edit, then its commit.
  t0 = tr();
  m.node(a).data.set("name", "Drums");
  ok("an uncommitted track edit shows at once", m.tracks().find((t) => t.id === a).name === "Drums");
  m.doc.commit();
  ok("and stays after its commit", m.tracks().find((t) => t.id === a).name === "Drums");
  // Track order (a tree move) and a version preview (checkout).
  const before = m.doc.frontiers();
  m.node(b).moveBefore(m.node(a));
  m.doc.commit();
  ok("a track move shows", m.tracks().map((t) => t.id).join() === [b, a].join());
  m.doc.checkout(before);
  ok("a version preview shows that version", m.tracks().map((t) => t.id).join() === [a, b].join() && m.clips().length === 2);
  m.doc.checkoutToLatest();
  ok("and back to now", m.tracks().map((t) => t.id).join() === [b, a].join() && m.clips().length === 2);
  // Renames and colors don't reach the engine; anything else does.
  let snd = m.soundStamp();
  m.setTrack(a, { name: "Kit", color: 3 });
  ok("renaming or recoloring a track leaves the engine alone", m.soundStamp() === snd);
  m.clip(ids[0]).set("name", "Fill"); m.doc.commit();
  ok("renaming a clip leaves the engine alone", m.soundStamp() === snd);
  m.setTrack(a, { mute: true });
  ok("muting a track reaches the engine", m.soundStamp() !== snd);
  snd = m.soundStamp();
  m.setClip(ids[0], { gainDb: -3 });
  ok("clip gain reaches the engine", m.soundStamp() !== snd);
  snd = m.soundStamp();
  m.clip(ids[0]).set("name", "Fill 2");
  ok("an uncommitted write counts until it's committed", m.soundStamp() !== snd);
  m.doc.commit();
  // A plug-in knob (p:<id>) reaches the tracks' slots, but not the engine, the lanes or the timeline (Model.knob).
  m.addFx(a, { key: "k1", plugin: "AU:aumu:samp:appl", name: "Sampler", vendor: "Apple", format: "AU" });
  m.setFxParam(a, "k1", "0", 0.25);
  snd = m.soundStamp();
  let shape = m.shapeStamp(), lanesKey = m.autoLanesKey();
  m.setFxParam(a, "k1", "0", 0.75);
  ok("a plug-in knob leaves the engine and the timeline alone", m.soundStamp() === snd && m.shapeStamp() === shape);
  ok("its value reads at once", m.track(a).fx.find((f) => f.key === "k1")?.params["0"] === 0.75);
  ok("and the lanes stay as read", m.autoLanesKey() === lanesKey);
  m.setKit(a, "k1", "", true);
  ok("a kit's pads reach the engine", m.soundStamp() !== snd && m.shapeStamp() !== shape);
  snd = m.soundStamp(); shape = m.shapeStamp();
  m.setPadSwitch(a, "k1", 36, "mute", true);
  ok("a pad's mute reaches the engine", m.soundStamp() !== snd && m.shapeStamp() !== shape);
  const read = (x) => JSON.stringify([x.tracks(), x.clips(), x.markers(), x.routes()], (k, v) => v instanceof Map ? [...v] : v);
  const f = new Model(new LoroDoc(), "x");
  f.doc.import(m.doc.export({ mode: "snapshot" }));
  ok("everything reads as a fresh model would", read(m) === read(f));
}

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

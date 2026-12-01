// Warp markers (warping step 2): the warp map (src/arrange/warpmap.ts), marker
// edits in the model (start and end keep their beats, only changed keys are
// written, two people's markers merge), Seg. BPM scaling, peers' bad keys,
// and DAWproject warp maps turned into markers (dawproject/apply.ts liveWarp).
// Usage: node web/scripts/warp-markers-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const strip = async (name, out, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, name, { loader: "ts", format: "esm" });
  const tmp = new URL(out, import.meta.url);
  writeFileSync(tmp, edit(code));
  return tmp;
};
const local = (c) => c.replace(/"loro-crdt\/web"/g, '"loro-crdt"').replace(/"\.\/peer"/g, '"./.wm-test-peer.mjs"')
  .replace(/"\.\/warpmap"/g, '"./.wm-test-warpmap.mjs"').replace(/"\.\.\/warpmap"/g, '"./.wm-test-warpmap.mjs"')
  .replace(/"\.\/values"/g, '"./.wm-test-values.mjs"').replace(/"\.\.\/values"/g, '"./.wm-test-values.mjs"').replace(/"\.\/timecode"/g, '"./.wm-test-timecode.mjs"').replace(/"\.\/tempomap"/g, '"./.wm-test-tempomap.mjs"').replace(/"\.\.\/tempomap"/g, '"./.wm-test-tempomap.mjs"');
const tempoMapTmp = await strip("tempomap.ts", "./.wm-test-tempomap.mjs");
process.on("exit", () => rmSync(tempoMapTmp, { force: true }));
const tmps = [
  await strip("peer.ts", "./.wm-test-peer.mjs"),
  await strip("warpmap.ts", "./.wm-test-warpmap.mjs"),
  await strip("model.ts", "./.wm-test-model.mjs", local),
  await strip("values.ts", "./.wm-test-values.mjs"),
  // apply.ts: only liveWarp is used; its other imports are stubbed.
  await strip("dawproject/apply.ts", "./.wm-test-apply.mjs", (c) => local(c)
    .replace(/import \{[^}]*\} from "\.\.\/\.\.\/palette";/, "const TRACK = [];")
    .replace(/import \{[^}]*\} from "\.\.\/model";/, 'import { PPQ } from "./.wm-test-model.mjs";')
    .replace(/import \{[^}]*\} from "\.\.\/session";/, "const Session = null;")
    .replace(/import \{[^}]*\} from "\.\/read";/, "const readDawproject = null;")),
  await strip("timecode.ts", "./.wm-test-timecode.mjs"),
];
const { WarpMap, readMarkers } = await import(tmps[1].href);
const { Model, PPQ } = await import(tmps[2].href);
const { liveWarp } = await import(tmps[4].href);
for (const t of tmps) rmSync(t);
const { LoroDoc } = await import("loro-crdt");

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const near = (a, b, e = 1e-6) => Math.abs(a - b) <= e;
const RATE = 48000;

// ---------- The map ----------
const straight = new WarpMap([], 120, RATE); // 24000 frames per beat
ok("no markers: the Seg. BPM throughout", straight.beat(48000) === 2 && straight.frame(3) === 72000);
const m = new WarpMap([{ f: 48000, b: 2 }, { f: 72000, b: 4 }], 120, RATE);
ok("between markers: their spacing (24000 frames over 2 beats)", near(m.beat(60000), 3) && near(m.frame(3), 60000));
ok("before the first and after the last: the Seg. BPM", near(m.beat(24000), 1) && near(m.beat(96000), 5) && near(m.frame(-1), -24000));
ok("frame and beat are inverses", [0, 30000, 50000, 70000, 100000].every((f) => near(m.frame(m.beat(f)), f, 1e-6)));
const read = readMarkers([["wm:100", 1], ["wm:50", 2], ["wm:200", 3], ["wm:x", 4], ["wm:-5", 1], ["wm:300", "a"], ["gain", 1], ["wm:400", Infinity]]);
ok("markers from keys: frame order, a beat going back and bad keys dropped", JSON.stringify(read) === JSON.stringify([{ f: 50, b: 2 }, { f: 200, b: 3 }]), JSON.stringify(read));

// ---------- In the model ----------
const anna = new Model(new LoroDoc(), "anna");
anna.setTempo(120);
const t = anna.addTrack("Drums");
// A 4-beat loop at 100 BPM (115200 frames), from 1.0 beat into the file, at bar 2.
const id = anna.addClip({ track: t, tick: 4 * PPQ, blob: "a".repeat(64), frames: 4 * 28800, offset: 28800, name: "Loop" });
anna.setWarp(id, { on: true, mode: "complex", transpose: 0, formants: false }, 100);
const clip = () => anna.clips().find((c) => c.id === id);
ok("warped, 4 beats long", near(anna.lengthTicks(clip()), 4 * PPQ));
// A marker on beat 3 of the file (source frame 86400 = beat 3 at 100 BPM): nothing moves.
anna.setWarpMarkers(id, [{ f: 86400, b: 3 }], 400000);
let c = clip();
ok("adding a marker on its own beat changes no timing", c.span.s === 4 * PPQ && c.span.o === 28800 && c.span.n === 115200 && near(anna.lengthTicks(c), 4 * PPQ), JSON.stringify(c.span));
// Drag it half a beat later: the clip's start and end keep their beats; the audio slides.
anna.setWarpMarkers(id, [{ f: 86400, b: 3.5 }], 400000);
c = clip();
const map = anna.warpMap(c);
ok("one marker dragged: start and end keep their ticks", c.span.s === 4 * PPQ && near(anna.lengthTicks(c), 4 * PPQ, 1));
ok("...and the audio under them slid half a beat", c.span.o === 28800 - 14400 && near(map.beat(c.span.o), 1, 1e-4), JSON.stringify(c.span));
// Two markers: dragging the second changes timing only between them.
anna.setWarpMarkers(id, [{ f: 57600, b: 2.5 }, { f: 86400, b: 3.5 }, { f: 115200, b: 4.5 }], 400000);
c = clip();
const before = anna.warpMap(c);
const at = (cc, f) => cc.span.s + (anna.warpMap(cc).beat(f) - anna.warpMap(cc).beat(cc.span.o)) * PPQ;
const t0 = [57600, 115200, 120000].map((f) => at(c, f));
anna.setWarpMarkers(id, [{ f: 57600, b: 2.5 }, { f: 86400, b: 3.75 }, { f: 115200, b: 4.5 }], 400000);
c = clip();
const t1 = [57600, 115200, 120000].map((f) => at(c, f));
ok("dragging a middle marker moves nothing outside its neighbours", t0.every((x, i) => near(x, t1[i], 1e-3)), `${t0} → ${t1}`);
ok("...and moves the audio between them", near(at(c, 86400) - at({ ...c, wm: before.markers }, 86400), 0.25 * PPQ, 1e-3));
// Marker keys: only the moved one was rewritten.
const keys = anna.clip(id).keys().filter((k) => k.startsWith("wm:")).sort();
ok("markers are flat keys wm:<frame>", JSON.stringify(keys) === JSON.stringify(["wm:115200", "wm:57600", "wm:86400"]), keys.join());

// Seg. BPM ×2 scales every marker: the clip gets twice as long, same audio at its start.
const len0 = anna.lengthTicks(clip());
anna.setWarp(id, clip().warp, 200);
c = clip();
ok("Seg. BPM ×2: twice as long, markers' beats doubled, same start", near(anna.lengthTicks(c), 2 * len0, 1e-3) && c.wm[1].b === 7.5 && c.span.o === 14400);
anna.setWarp(id, clip().warp, 100);

// Two people add different markers at once: both stay.
const ben = new Model(new LoroDoc(), "ben");
ben.doc.import(anna.doc.export({ mode: "snapshot" }));
const sync = () => {
  ben.doc.import(anna.doc.export({ mode: "update", from: ben.doc.oplogVersion() }));
  anna.doc.import(ben.doc.export({ mode: "update", from: anna.doc.oplogVersion() }));
};
const cA = clip(), mapA = anna.warpMap(cA);
anna.setWarpMarkers(id, [...cA.wm, { f: 40000, b: mapA.beat(40000) }], 400000);
const cB = ben.clips().find((x) => x.id === id), mapB = ben.warpMap(cB);
ben.setWarpMarkers(id, [...cB.wm, { f: 100000, b: mapB.beat(100000) }], 400000);
sync();
const both = clip().wm.map((w) => w.f);
ok("two people's new markers both stay", both.includes(40000) && both.includes(100000) && both.length === 5, both.join());
ok("and both see the same", JSON.stringify(ben.clips().find((x) => x.id === id).wm) === JSON.stringify(clip().wm));

// A split keeps the markers on both pieces; the right piece starts where the left ends.
const end0 = clip().span.s + anna.lengthTicks(clip());
const [right] = anna.split([id], 5.5 * PPQ);
const L = clip(), R = anna.clips().find((x) => x.id === right);
ok("split: both pieces keep the markers and meet exactly", R && R.wm.length === L.wm.length && near(L.span.s + anna.lengthTicks(L), R.span.s, 1)
  && near(R.span.s + anna.lengthTicks(R), end0, 1) && L.span.o + L.span.n === R.span.o, JSON.stringify([L.span, R?.span]));

// Undo takes back a marker edit in one step.
const um = new Model(new LoroDoc(), "uma");
const { UndoManager } = await import("loro-crdt");
const undo = new UndoManager(um.doc, { mergeInterval: 0 });
const ut = um.addTrack("T"), uc = um.addClip({ track: ut, tick: 0, blob: "b".repeat(64), frames: 96000, name: "U" });
um.setWarp(uc, { on: true, mode: "beats", transpose: 0, formants: false }, 120);
const span0 = JSON.stringify(um.clips()[0].span);
um.setWarpMarkers(uc, [{ f: 24000, b: 1.5 }], 96000);
undo.undo();
ok("one undo takes back a marker edit and its span", um.clips()[0].wm.length === 0 && JSON.stringify(um.clips()[0].span) === span0);
ok("Beats is a warp mode", um.clips()[0].warp.mode === "beats");

// ---------- DAWproject warp maps ----------
const w = liveWarp([[0, 0], [2, 1.6]], 120, RATE);
ok("a straight stretch: two markers, Seg. BPM from the speed", w && w.wb === 150 && w.o === 0 && w.n === 76800 && JSON.stringify(w.wm) === JSON.stringify([{ f: 0, b: 0 }, { f: 76800, b: 4 }]), JSON.stringify(w));
const bent = liveWarp([[0, 1], [1, 2], [2, 2.5], [2, 2.6]], 120, RATE);
ok("a bent map keeps every point (a repeated time is skipped)", bent && bent.wm.length === 3 && bent.o === 48000 && bent.n === 72000, JSON.stringify(bent));
ok("a segment past 8x can't be played live", liveWarp([[0, 0], [0.1, 1]], 120, RATE) === null);
ok("one point is not a map", liveWarp([[0, 0]], 120, RATE) === null);

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("warp-markers-test passed");

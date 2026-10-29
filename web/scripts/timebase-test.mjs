// Track timebase and locked sections (src/arrange/model.ts, Leo 2026-10-28):
// a tempo change keeps clips, take copies and automation on Time tracks, and
// locked sections, at their time; Bars tracks and other sections keep their
// bar. With a picture, audio tracks and sections default to Time.
// Usage: node web/scripts/timebase-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const mods = ["peer", "warpmap", "values", "timecode", "tempomap"];
const tmps = [];
const strip = async (name, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}.ts`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, `${name}.ts`, { loader: "ts", format: "esm" });
  const tmp = new URL(`./.timebase-test-${name}.mjs`, import.meta.url);
  writeFileSync(tmp, edit(code));
  tmps.push(tmp);
  return tmp;
};
const relink = (c) => mods.reduce((c, m) => c.replace(new RegExp(`"\\./${m}"`, "g"), `"./.timebase-test-${m}.mjs"`), c.replace(/"loro-crdt\/web"/g, '"loro-crdt"'));
for (const m of mods) await strip(m, relink);
const { Model, PPQ } = await import((await strip("model", relink)).href);
for (const t of tmps) rmSync(t);
const { LoroDoc, UndoManager } = await import("loro-crdt");

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};

const doc = new LoroDoc();
const undo = new UndoManager(doc, { maxUndoSteps: 100, mergeInterval: 0 });
const m = new Model(doc, "anna");
const bars = m.addTrack("Drums"), time = m.addTrack("Dialog");
const bar = 4 * PPQ;
const a = m.addClip({ track: bars, tick: 8 * bar, blob: "a".repeat(64), frames: 48000, name: "Kick" });
const b = m.addClip({ track: time, tick: 8 * bar, blob: "b".repeat(64), frames: 48000, name: "Line" });
ok("tracks are Bars without a picture", m.track(time).timebase === "bars");
m.setTimebase([time], "time");
ok("a track set to Time is Time", m.track(time).timebase === "time");
m.editAuto(time, "vol", { put: [{ tick: 8 * bar, v: -6 }] });
m.editAuto(bars, "vol", { put: [{ tick: 8 * bar, v: -6 }] });
const s1 = m.addMarker(8 * bar, "Verse"), s2 = m.addMarker(16 * bar, "Hit");
m.setMarkerLock([s2], true);
ok("sections are unlocked by default", !m.markers().find((x) => x.id === s1).time);
ok("a locked section is locked", m.markers().find((x) => x.id === s2).time);

const secs = (tick) => m.ticksToFrames(tick) / 48000;
const before = { b: secs(8 * bar), s2: secs(16 * bar) };
m.setTempo(100);
const clip = (id) => m.clips().find((c) => c.id === id);
ok("a Bars clip keeps its bar", clip(a).span.s === 8 * bar, String(clip(a).span.s));
ok("a Time clip keeps its time, to the frame", m.clipFrame(clip(b)) === before.b * 48000, `${m.clipFrame(clip(b))} vs ${before.b * 48000}`);
ok("its tick is the nearest to that time", Math.abs(secs(clip(b).span.s) - before.b) < 0.0006, `${secs(clip(b).span.s)} vs ${before.b}`);
ok("a Time track's automation keeps its time", Math.abs(secs(m.autoLane(time, "vol").pts[0].tick) - before.b) < 0.001);
ok("a Bars track's automation keeps its bar", m.autoLane(bars, "vol").pts[0].tick === 8 * bar);
ok("an unlocked section keeps its bar", m.markers().find((x) => x.id === s1).tick === 8 * bar);
ok("a locked section keeps its time", Math.abs(secs(m.markers().find((x) => x.id === s2).tick) - before.s2) < 0.001);
undo.undo();
ok("one undo puts the tempo and everything back", m.bpm() === 120 && clip(b).span.s === 8 * bar && m.markers().find((x) => x.id === s2).tick === 16 * bar);

// Many changes back and forth don't creep (each lands on or just after its frame).
for (let i = 0; i < 50; i++) m.setTempo(60 + ((i * 37) % 140) + 0.37);
m.setTempo(97.13);
const exact = before.b * 48000;
ok("50 tempo changes later a Time clip is still on its frame", m.clipFrame(clip(b)) === exact, `${m.clipFrame(clip(b))} vs ${exact}`);
m.setTempo(120);
ok("and back at 120 it is on its tick again", clip(b).span.s === 8 * bar, String(clip(b).span.s));
ok("a locked section stays within a tick of its time", Math.abs(secs(m.markers().find((x) => x.id === s2).tick) - before.s2) < 0.0006);

// With a picture: audio tracks and sections default to Time; a choice still wins.
m.meta.set("video", { id: "v1", name: "Ep1.mp4", size: 1, dur: 60, w: 1280, h: 720, tc: 0, by: "anna" });
m.doc.commit();
ok("with a picture, a track nobody set is Time", m.track(m.addTrack("New")).timebase === "time");
ok("with a picture, a track set to Bars stays Bars", (m.setTimebase([bars], "bars"), m.track(bars).timebase === "bars"));
ok("with a picture, sections are locked by default", m.markers().find((x) => x.id === s1).time);
m.setMarkerLock([s1], false);
ok("a section can be unlocked in a picture project", !m.markers().find((x) => x.id === s1).time);

// A collaborator reads the same.
const ben = new Model(new LoroDoc(), "ben");
ben.doc.import(doc.export({ mode: "snapshot" }));
ok("a collaborator sees the timebases and locks", ben.track(time).timebase === "time" && ben.track(bars).timebase === "bars"
  && ben.markers().find((x) => x.id === s2).time && !ben.markers().find((x) => x.id === s1).time);

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all passed");

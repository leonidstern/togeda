// Session View data (src/arrange/session.ts): scenes and Session clips stay
// out of the arrangement, two people filling one slot both keep their clip
// (CD-35), Scenes from Sections cuts the right audio, and a peer's unusable
// values are skipped.
// Usage: node web/scripts/session-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const strip = async (name, out, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, name, { loader: "ts", format: "esm" });
  const tmp = new URL(out, import.meta.url);
  writeFileSync(tmp, edit(code));
  return tmp;
};
const loro = (c) => c.replace(/"loro-crdt\/web"/g, '"loro-crdt"');
const peerTmp = await strip("peer.ts", "./.session-test-peer.mjs");
const wmTmp = await strip("warpmap.ts", "./.session-test-warpmap.mjs");
const valTmp = await strip("values.ts", "./.session-test-values.mjs");
const tcTmp = await strip("timecode.ts", "./.session-test-timecode.mjs");
const tempoMapTmp = await strip("tempomap.ts", "./.session-test-tempomap.mjs");
process.on("exit", () => rmSync(tempoMapTmp, { force: true }));
const modelTmp = await strip("model.ts", "./.session-test-model.mjs", (c) => loro(c).replace(/"\.\/peer"/g, '"./.session-test-peer.mjs"').replace(/"\.\/warpmap"/g, '"./.session-test-warpmap.mjs"').replace(/"\.\/values"/g, '"./.session-test-values.mjs"').replace(/"\.\/timecode"/g, '"./.session-test-timecode.mjs"').replace(/"\.\/tempomap"/g, '"./.session-test-tempomap.mjs"'));
const sessionTmp = await strip("session.ts", "./.session-test-session.mjs",
  (c) => loro(c).replace(/"\.\/peer"/g, '"./.session-test-peer.mjs"').replace(/"\.\/model"/g, '"./.session-test-model.mjs"'));
const { Model } = await import(modelTmp.href);
const { Session } = await import(sessionTmp.href);
for (const f of [peerTmp, wmTmp, valTmp, tcTmp, modelTmp, sessionTmp]) rmSync(f);
const { LoroDoc, LoroMap } = await import("loro-crdt");

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
console.warn = () => {};
const sync = (a, b) => {
  a.doc.import(b.doc.export({ mode: "update", from: a.doc.oplogVersion() }));
  b.doc.import(a.doc.export({ mode: "update", from: b.doc.oplogVersion() }));
};
const user = (name, peer) => {
  const doc = new LoroDoc();
  doc.setPeerId(peer);
  const model = new Model(doc, name);
  return { model, s: new Session(model, name), doc };
};

// Anna's song: Drums over two sections, Bass only in the second.
const anna = user("anna", 1n);
const { model: m } = anna;
const bar = m.ticksPerBar();
const drums = m.addTrack("Drums"), bass = m.addTrack("Bass");
const dClip = m.addClip({ track: drums, tick: 0, blob: "d".repeat(64), frames: m.ticksToFrames(8 * bar), name: "Beat" });
m.addClip({ track: bass, tick: 4 * bar, blob: "b".repeat(64), frames: m.ticksToFrames(4 * bar), name: "Line" });
m.markerMap.set("v", { tick: 0, name: "Verse" });
m.markerMap.set("c", { tick: 4 * bar, name: "Chorus" });
m.doc.commit();

// Scenes from Sections.
const made = anna.s.fromSections();
const scenes = anna.s.scenes();
ok("a scene per section, named after it", made === 2 && scenes.map((x) => x.name).join() === "Verse,Chorus", scenes.map((x) => x.name).join());
const chorusDrums = anna.s.at(drums, scenes[1].id);
ok("the chorus scene's drums start where the chorus does in the clip",
  chorusDrums && chorusDrums.o === m.ticksToFrames(4 * bar) && chorusDrums.n === m.ticksToFrames(4 * bar) && chorusDrums.len === 4 * bar,
  JSON.stringify(chorusDrums && { o: chorusDrums.o, n: chorusDrums.n, len: chorusDrums.len }));
ok("no bass in the verse scene", !anna.s.at(bass, scenes[0].id));
ok("bass in the chorus scene", anna.s.at(bass, scenes[1].id)?.name === "Line");
ok("Session clips stay out of the arrangement", m.clips().length === 2 && m.clips().every((c) => c.id !== chorusDrums?.id));
ok("the arrangement clip is unchanged", m.clips().find((c) => c.id === dClip).span.s === 0);

// A warped loop (recorded at 60 BPM, the project is at 120): its scene clip keeps the warp and covers the section in source frames.
const wu = user("wanda", 9n), wm = wu.model;
const keys = wm.addTrack("Keys");
const kc = wm.addClip({ track: keys, tick: 0, blob: "k".repeat(64), frames: wm.ticksToFrames(8 * bar), name: "Pad" });
wm.setWarp(kc, { on: true, mode: "complex", transpose: 0, formants: false }, wm.bpm() / 2);
wm.markerMap.set("v", { tick: 0, name: "Verse" });
wm.markerMap.set("c", { tick: 2 * bar, name: "Chorus" });
wm.doc.commit();
wu.s.fromSections();
const wv = wu.s.at(keys, wu.s.scenes()[0].id), wc = wu.s.at(keys, wu.s.scenes()[1].id);
ok("Scenes from Sections keeps a clip's warp", wv?.warp?.on === true && wv.wb === wm.bpm() / 2);
ok("a warped clip is cut in source frames", wv?.o === 0 && wv.n === wm.ticksToFrames(4 * bar) && wc?.o === wm.ticksToFrames(4 * bar) && wv.len === 2 * bar,
  JSON.stringify(wv && { o: wv.o, n: wv.n, len: wv.len, co: wc?.o }));

// Ben joins; both drop a clip into the same empty slot (Bass, Verse) at once.
const ben = user("ben", 2n);
ben.doc.import(anna.doc.export({ mode: "snapshot" }));
const verse = scenes[0].id;
const a1 = anna.s.addClip({ track: bass, scene: verse, blob: "1".repeat(64), frames: 48000, name: "Anna's" });
const b1 = ben.s.addClip({ track: bass, scene: verse, blob: "2".repeat(64), frames: 48000, name: "Ben's" });
sync(anna.model, ben.model);
ok("both see the same clip in the slot", anna.s.at(bass, verse)?.id === ben.s.at(bass, verse)?.id);
const winner = anna.s.at(bass, verse).id, loserBy = winner === a1 ? ben : anna;
const otherBy = loserBy === ben ? anna : ben;
ok("only the loser's author moves it", !otherBy.s.settle());
ok("the loser's author moves it", loserBy.s.settle());
sync(anna.model, ben.model);
const loserId = winner === a1 ? b1 : a1;
const moved = anna.s.clips().find((c) => c.id === loserId);
ok("the other clip is in the next free slot below", moved?.scene === scenes[1].id ? false : !!moved && anna.s.at(bass, moved.scene)?.id === loserId,
  `in ${moved?.scene}, scenes ${anna.s.scenes().map((x) => x.id).join()}`);
ok("a new scene was made for it (the chorus slot was taken)", anna.s.scenes().length === 3);
ok("nothing left to settle", !anna.s.settle() && !ben.s.settle());

// Moving and copying between slots.
const copy = anna.s.place(a1, drums, anna.s.scenes()[2].id, true);
ok("copy makes a second clip", copy && copy !== a1 && anna.s.clips().filter((c) => c.blob === "1".repeat(64)).length === 2);
const before = anna.s.at(drums, verse).id, third = anna.s.scenes()[2].id;
const was = JSON.stringify((({ blob, o, n, len }) => ({ blob, o, n, len }))(anna.s.at(drums, verse)));
const count = anna.s.clips().length;
anna.s.place(copy, drums, verse, false);
ok("a move onto another clip swaps the two", anna.s.at(drums, verse)?.id === copy && anna.s.at(drums, third)?.id === before,
  `${anna.s.at(drums, verse)?.id} ${anna.s.at(drums, third)?.id}`);
ok("the swapped clip keeps its audio and nothing is deleted",
  JSON.stringify((({ blob, o, n, len }) => ({ blob, o, n, len }))(anna.s.at(drums, third))) === was && anna.s.clips().length === count);
const across = anna.s.place(before, bass, verse, false);
ok("a swap works across tracks", across === before && anna.s.at(bass, verse)?.id === before && !!anna.s.at(drums, third),
  `${anna.s.at(bass, verse)?.id} ${anna.s.at(drums, third)?.id}`);
const beforeCopy = anna.s.at(drums, third).id;
anna.s.place(copy, drums, third, true);
ok("a copy onto a clip replaces it", anna.s.at(drums, third)?.id !== beforeCopy && !anna.s.clips().some((c) => c.id === beforeCopy));

// Deleting a scene takes its clips.
const chorus = anna.s.scenes()[1].id;
const inChorus = anna.s.clips().filter((c) => c.scene === chorus).map((c) => c.id);
anna.s.deleteScenes([chorus]);
ok("deleting a scene deletes its clips", inChorus.length > 0 && !anna.s.clips().some((c) => inChorus.includes(c.id)) && anna.s.scenes().length === 2);

// Launch quantise.
ok("launch quantise defaults to 1 bar", anna.s.launchQ() === "1");
anna.s.setLaunchQ("1/4");
ok("launch quantise is shared", (sync(anna.model, ben.model), ben.s.launchQ() === "1/4"));

// A peer's unusable values.
const mallory = user("mallory", 3n);
mallory.doc.import(anna.doc.export({ mode: "snapshot" }));
const bad = (span) => {
  const c = mallory.model.clipMap.setContainer(`bad${Math.random()}`, new LoroMap());
  c.set("kind", "session"); c.set("span", span); c.set("ct", 1);
};
bad({ t: drums, sc: verse, o: 0, n: -1 });
bad({ t: drums, sc: 7, o: 0, n: 100 });
bad("slot");
mallory.doc.getMovableList("scenes").insert(0, 42);
mallory.doc.getMap("sceneData").set(anna.s.scenes()[0].id, "Verse");
mallory.model.meta.set("launchQ", "3 bars");
mallory.doc.commit();
anna.doc.import(mallory.doc.export({ mode: "update", from: anna.doc.oplogVersion() }));
ok("Session clips with unusable spans are skipped", anna.s.clips().every((c) => typeof c.scene === "string" && c.n > 0));
ok("a scene that isn't an id is skipped", anna.s.scenes().every((x) => typeof x.id === "string") && anna.s.scenes().length === 2);
ok("a scene name that isn't a name falls back", anna.s.scenes()[0].name === "");
ok("an unknown launch quantise falls back to 1 bar", anna.s.launchQ() === "1");

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all passed");

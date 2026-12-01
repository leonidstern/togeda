// Undo and redo (src/arrange/undo.ts) as the song page sets it up: named
// steps, gestures, what Undo skips, collaborators' newer values kept, and
// mass edits staying fast. Then edits that make tracks (src/arrange/model.ts):
// Loro's redo re-creates an undone tree node under a new tree id, so clips,
// sends and track lookups must follow the id the track was made with.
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
const { Model, Sorted } = await import(tmp.href);
const bytesTmp = await strip("../bytes.ts", "./.undo-test-bytes.mjs");
const voiceTmp = await strip("voice.ts", "./.undo-test-voice.mjs", (c) => c.replace(/"\.\.\/bytes"/g, '"./.undo-test-bytes.mjs"'));
const exportTmp = await strip("comment-export.ts", "./.undo-test-export.mjs",
  (c) => c.replace(/"\.\/model"/g, `"${tmp.href}"`).replace(/"\.\/timecode"/g, '"./.undo-test-timecode.mjs"').replace(/"\.\/voice"/g, '"./.undo-test-voice.mjs"'));
const { commentsCsv, commentsMidi, songStartTc } = await import(exportTmp.href);
const undoTmp = await strip("undo.ts", "./.undo-test-undo.mjs", (c) => c.replace(/"loro-crdt\/web"/g, '"loro-crdt"'));
const { Undo, QUIET } = await import(undoTmp.href);
rmSync(undoTmp);
rmSync(exportTmp);
rmSync(voiceTmp);
rmSync(bytesTmp);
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
const undo = new Undo(doc, new UndoManager(doc, {}));
const m = new Model(doc, "anna");
const ret = m.addReturn("Reverb");

// An import: the track and its clip as one step (main.tsx importAt).
let t = "";
undo.step("Import Audio", () => {
  t = m.addTrack("Vox");
  m.addClip({ track: t, tick: 0, blob: "a".repeat(64), frames: 48000, name: "Vox" });
});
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

// A tempo change with a picture: the guide audio (also an earlier cut's, after a new cut and Delete Time),
// spotted clips and markers keep their time; other clips stay on their bars. One undo puts it all back.
{
  const d = new LoroDoc();
  const u = new UndoManager(d, { maxUndoSteps: 50, mergeInterval: 0 });
  const pm = new Model(d, "anna");
  const vid = (id) => ({ id, name: `${id}.mp4`, size: 1, dur: 120, w: 1920, h: 1080, tc: 0, by: "anna" });
  pm.addVideoVersion(vid("v1"), { fps: 24000 / 1001, df: false });
  const g = pm.addTrack("Guide"), music = pm.addTrack("Music");
  pm.addClip({ track: g, tick: 0, blob: "g".repeat(64), frames: 48000 * 120, name: "Guide" });
  pm.addClip({ track: music, tick: 7680, blob: "m".repeat(64), frames: 48000 * 4, name: "Cue" });
  pm.setVideoGuide(g);
  pm.setTimebase([music], "bars"); // with a picture audio tracks start as Time tracks; this one is set to follow the bars
  pm.addMarker(30720, "1M1"); // 32 s at 120 BPM
  pm.addVideoVersion(vid("v2"), { fps: 24000 / 1001, df: false }); // the editor's new cut
  pm.deleteTime(3840, 7680); // 2 bars out, as in the conform
  const sec = (tick) => pm.ticksToFrames(tick) / pm.rate();
  const before = { guide: pm.clips().filter((c) => c.span.t === g).map((c) => sec(c.span.s)), marker: sec(pm.markers()[0].tick), cue: pm.clips().find((c) => c.name === "Cue").span.s };
  pm.setTempo(100);
  const after = { guide: pm.clips().filter((c) => c.span.t === g).map((c) => sec(c.span.s)), marker: sec(pm.markers()[0].tick), cue: pm.clips().find((c) => c.name === "Cue").span.s };
  const near = (a, b) => Math.abs(a - b) < 0.001;
  ok("an earlier cut's guide audio keeps its time on a tempo change", before.guide.length === 2 && before.guide.every((t, i) => near(t, after.guide[i])), JSON.stringify({ before, after }));
  ok("markers keep their time on a tempo change with a picture", near(before.marker, after.marker), JSON.stringify({ before, after }));
  ok("clips on a Bars track stay on their bars", before.cue === after.cue, JSON.stringify({ before: before.cue, after: after.cue }));
  u.undo();
  ok("one undo puts the tempo, guide and markers back", pm.bpm() === 120 && near(sec(pm.markers()[0].tick), before.marker));
  // No picture: markers stay on their bars, as before.
  const nm = new Model(new LoroDoc(), "anna");
  nm.addMarker(3840, "Verse");
  nm.setTempo(90);
  ok("without a picture markers stay on their bars", nm.markers()[0].tick === 3840);
}

// Comments exported with a picture: timecode columns in the CSV, and the song's start as an SMPTE offset in the .mid.
{
  const d = new LoroDoc();
  const pm = new Model(d, "anna");
  pm.addVideoVersion({ id: "v1", name: "film.mp4", size: 1, dur: 120, w: 1920, h: 1080, tc: 86424, by: "anna" }, { fps: 24, df: false }); // 01:00:01:00
  pm.setVideoAt(3); // the picture's first frame 3 s into the song: the song starts at 00:59:58:00
  const th = (id, tick, end) => ({ id, author: "ben", body: "Door slam late", voice: null, anchor: { k: "time", tick, end }, resolved: false, likes: {}, replies: [], at: 0 });
  const w = { nameOf: () => "Ben", tickOf: (a) => a.tick ?? 0, endOf: (a) => a.end ?? null, trackOf: () => null };
  const list = [th("a", 0, null), th("b", 1920 * 10, 1920 * 12)]; // 0 s and 10 s (to 12 s) at 120 BPM
  const csv = await commentsCsv(pm, list, w).text();
  const rows = csv.replace(/^\uFEFF/, "").trim().split("\r\n").map((r) => r.split(","));
  const col = (name) => rows[0].indexOf(name);
  ok("the CSV has timecode columns with a picture", col("Start (Timecode)") > 0 && col("End (Timecode)") > 0, rows[0].join(","));
  ok("the CSV's timecodes are the picture's", rows[1][col("Start (Timecode)")] === "00:59:58:00" && rows[2][col("Start (Timecode)")] === "01:00:08:00" && rows[2][col("End (Timecode)")] === "01:00:10:00", JSON.stringify(rows.slice(1).map((r) => [r[col("Start (Timecode)")], r[col("End (Timecode)")]])));
  ok("the song's start timecode", songStartTc(pm)?.text === "00:59:58:00", JSON.stringify(songStartTc(pm)));
  const mid = new Uint8Array(await commentsMidi(pm, list, w).arrayBuffer());
  const at = mid.findIndex((b, i) => b === 0xff && mid[i + 1] === 0x54 && mid[i + 2] === 5);
  ok("the .mid has an SMPTE offset of 00:59:58:00 at 24 fps", at > 0 && [...mid.slice(at + 3, at + 8)].join() === [0, 59, 58, 0, 0].join(), [...mid.slice(at + 3, at + 8)].join());
  const plain = new Model(new LoroDoc(), "anna");
  const pcsv = await commentsCsv(plain, list, w).text(), pmid = new Uint8Array(await commentsMidi(plain, list, w).arrayBuffer());
  ok("without a picture: no timecode columns, no SMPTE offset", !pcsv.includes("Timecode") && !pmid.some((b, i) => b === 0xff && pmid[i + 1] === 0x54));
}

// The song's start timecode (Project Settings) and file time stamps (bwf.ts).
{
  const near = (a, b) => Math.abs(a - b) < 0.001;
  const d = new LoroDoc();
  const sm = new Model(d, "anna");
  ok("a new song starts at 00:00:00:00", sm.startTc().frames === 0 && sm.startSeconds() === 0 && !sm.startTc().fromPicture);
  sm.setStartTc(108000, { fps: 29.97, df: false }); // 01:00:00:00 at 29.97: Pro Tools counts it 3603.6 s from midnight
  ok("01:00:00:00 at 29.97 is 3603.6 s from midnight", near(sm.startSeconds(), 3603.6) && Math.abs(sm.startTc().rate.fps - 30000 / 1001) < 1e-9, String(sm.startSeconds()));
  const ben = new Model(new LoroDoc(), "ben");
  ben.doc.import(d.export({ mode: "snapshot" }));
  ok("the start timecode is shared", ben.startTc().frames === 108000);
  const u = new UndoManager(d, {});
  sm.addFile("h1", "Boom.wav", 48000);
  sm.setFileStamp("h1", 3700.5);
  ok("a file keeps its time stamp", sm.files().find((f) => f.hash === "h1")?.stamp === 3700.5);
  sm.moveFiles(["h1"], null);
  ok("moving a file keeps its time stamp", sm.files().find((f) => f.hash === "h1")?.stamp === 3700.5);
  u.undo(); u.undo();
  ok("undo takes the time stamp off again", sm.files().find((f) => f.hash === "h1")?.stamp === undefined);
  // With a picture, the picture sets it: its first frame (01:00:01:00 at 24) 3 s into the song.
  sm.addVideoVersion({ id: "v1", name: "film.mp4", size: 1, dur: 120, w: 1920, h: 1080, tc: 86424, by: "anna" }, { fps: 24, df: false });
  sm.setVideoAt(3);
  ok("the picture sets the start: 00:59:58:00", sm.startTc().fromPicture && sm.startTc().frames === 86352 && near(sm.startSeconds(), 3598), String(sm.startSeconds()));
}

// ---------- undo.ts ----------
const fresh = (peerId = 1n) => { const d = new LoroDoc(); d.setPeerId(peerId); return { d, u: new Undo(d, new UndoManager(d, {})), m: new Model(d, "anna") }; };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// Steps carry their names, nest, and the outermost names it.
{
  const { u, m } = fresh();
  const a = m.addTrack("Bass");
  u.step("Rename", () => u.step("Inner", () => m.setTrack(a, { name: "Bass 2" })));
  ok("the next undo is named after its step", u.next() === "Rename", String(u.next()));
  const done = u.undo();
  ok("undo says the step's name", done?.name === "Rename" && m.track(a)?.name === "Bass", JSON.stringify(done));
  ok("redo keeps the name", u.next(true) === "Rename" && u.redo()?.name === "Rename" && m.track(a)?.name === "Bass 2");
  // A step without a name says what it wrote.
  m.setTrack(a, { volumeDb: -6 });
  const plain = u.undo();
  ok("an unnamed step lists the parts it wrote", plain?.name === null && plain.roots.includes("structure"), JSON.stringify(plain));
}

// Quiet writes stay out of Undo; an edit pending before one stays undoable.
{
  const { d, u, m } = fresh();
  const a = m.addTrack("Bass");
  d.getMap("meta").set("x", 1); // pending, not committed
  u.quiet(QUIET.found, () => d.getMap("meta").set("found", 1));
  ok("the pending edit is a step of its own", u.undo() !== null && d.getMap("meta").get("x") === undefined);
  ok("the quiet write stays", d.getMap("meta").get("found") === 1);
  ok("the track is the step before", u.canUndo() && (u.undo(), !m.track(a)));
}

// A knob drag: its commits (collaborators hear them) are one step; Esc leaves none.
{
  const { d, u, m } = fresh();
  const a = m.addTrack("Bass");
  const end = u.begin("Plug-in Parameter");
  for (let i = 1; i <= 20; i++) m.setTrack(a, { volumeDb: -i }); // 20 commits, as a 2 s drag
  end();
  ok("a 20-commit drag is one undo step", (u.undo(), m.track(a)?.volumeDb === 0 && !!m.track(a)), String(m.track(a)?.volumeDb));
  u.redo();
  const esc = u.begin("Plug-in Parameter");
  m.setTrack(a, { volumeDb: -30 });
  m.setTrack(a, { volumeDb: -20 }); // Esc: the caller puts the start value back
  esc(false);
  ok("a drag canceled with Esc leaves no step", u.next() === "Plug-in Parameter" && (u.undo(), m.track(a)?.volumeDb === 0), `${u.next()} ${m.track(a)?.volumeDb}`);
  ok("and doesn't clear what Redo had", u.canRedo());
  // A step that ends during a drag (a render finishing): the drag goes on in a step of its own.
  u.redo();
  const drag = u.begin("Plug-in Parameter");
  m.setTrack(a, { pan: 0.5 });
  u.step("Render with Plug-in", () => m.setTrack(a, { name: "Bass Rendered" }));
  m.setTrack(a, { pan: 0.7 });
  drag();
  ok("a step mid-drag is its own; the drag's two parts", u.next() === "Plug-in Parameter" && (u.undo(), m.track(a)?.pan === 0.5) && u.next() === "Render with Plug-in", `${m.track(a)?.pan} ${u.next()}`);
  ok("Undo during a drag ends it first", (() => { const e = u.begin("x"); m.setTrack(a, { pan: -1 }); const r = u.undo(); e(); return r?.name === "x" && m.track(a)?.pan === 0.5; })());
  d.commit();
}

// The Undo History list (the History panel's Undo tab): names in order, Now, and a click goes back or forward.
{
  const { d, u, m } = fresh();
  const names = (l) => l.map((s) => s.name).join(",");
  const a = u.step("Add Track", () => m.addTrack("Bass"));
  u.step("Rename", () => m.setTrack(a, { name: "Bass 2" }));
  const end = u.begin("Plug-in Parameter");
  for (let i = 1; i <= 5; i++) m.setTrack(a, { volumeDb: -i });
  end();
  m.setTrack(a, { pan: 0.5 }); // no step of its own: named by what it wrote
  let l = u.steps();
  ok("the list holds each step once, oldest first", names(l.undo) === "Add Track,Rename,Plug-in Parameter,Change Tracks" && !l.redo.length, names(l.undo));
  ok("each step has a time", l.undo.every((s) => s.at >= u.since && s.at <= Date.now()));
  const rename = l.undo[1].id;
  const done = u.to(rename);
  l = u.steps();
  ok("a click on a step goes back to just after it", done.length === 2 && m.track(a)?.name === "Bass 2" && m.track(a)?.volumeDb === 0 && !m.track(a)?.pan,
    `${done.length} ${JSON.stringify(m.track(a))}`);
  ok("the steps after it wait for Redo, next first", names(l.undo) === "Add Track,Rename" && names(l.redo) === "Plug-in Parameter,Change Tracks", `${names(l.undo)} | ${names(l.redo)}`);
  u.to(l.redo[1].id);
  l = u.steps();
  ok("a click on a grayed step redoes up to it", names(l.undo) === "Add Track,Rename,Plug-in Parameter,Change Tracks" && !l.redo.length && m.track(a)?.pan === 0.5);
  u.to(null);
  ok("Opened in this tab undoes them all", !u.canUndo() && !m.track(a) && u.steps().redo.length === 4);
  u.redo();
  u.step("Mute", () => m.setTrack(a, { mute: true }));
  l = u.steps();
  ok("a new edit drops what Redo had", names(l.undo) === "Add Track,Mute" && !l.redo.length && !u.canRedo(), `${names(l.undo)} | ${names(l.redo)}`);
  const esc = u.begin("Plug-in Parameter");
  m.setTrack(a, { volumeDb: -9 });
  m.setTrack(a, { volumeDb: 0 });
  esc(false);
  ok("a drag canceled with Esc leaves no row", names(u.steps().undo) === "Add Track,Mute", names(u.steps().undo));
  let bumps = 0;
  const off = u.subscribe(() => bumps++);
  u.undo();
  await wait(0);
  off();
  ok("the list says when it changed", bumps === 1 && u.get() > 0, String(bumps));
  d.commit();
}

// Moves in a plug-in's own window (no end event): a run is one step, ended by a pause.
{
  const { u, m } = fresh();
  const a = m.addTrack("Bass");
  for (let i = 1; i <= 10; i++) { u.hold("fx:a", "Plug-in Parameter", 40); m.setTrack(a, { volumeDb: -i }); }
  await wait(60);
  m.setTrack(a, { name: "After" });
  u.undo();
  ok("after the pause, the next edit is its own step", m.track(a)?.name === "Bass" && m.track(a)?.volumeDb === -10);
  u.undo();
  ok("a run of 10 plug-in window moves is one step", m.track(a)?.volumeDb === 0, String(m.track(a)?.volumeDb));
}

// Undo never puts back a value a collaborator changed since (CD-40).
{
  const A = fresh(1n), B = { d: new LoroDoc() };
  B.d.setPeerId(2n);
  A.u = new Undo(A.d, new UndoManager(A.d, {}), (p) => (p === "2" ? "Ben" : null));
  B.m = new Model(B.d, "ben");
  const sync = () => { A.d.commit(); B.d.commit(); B.d.import(A.d.export({ mode: "update", from: B.d.oplogVersion() })); A.d.import(B.d.export({ mode: "update", from: A.d.oplogVersion() })); };
  const tr = A.m.addTrack("Drums");
  const c = A.m.addClip({ track: tr, tick: 0, blob: "c".repeat(64), frames: 48000, name: "Kick" });
  A.u.undo(); A.u.redo(); // the clip stays; the history starts at the move
  sync();
  const at = (mm) => mm.clips().find((x) => x.id === c);
  A.u.step("Move Clip", () => { A.m.setSpan(c, { ...at(A.m).span, s: 1000 }); A.m.setClip(c, { gainDb: -3 }); });
  sync();
  B.m.setSpan(c, { ...at(B.m).span, s: 2000 }); // Ben moves it again
  sync();
  const r = A.u.undo();
  sync();
  ok("Anna's undo keeps Ben's newer move", at(A.m).span.s === 2000 && at(B.m).span.s === 2000, `${at(A.m).span.s} ${at(B.m).span.s}`);
  ok("and still undoes her own gain change", at(B.m).gainDb === 0);
  ok("it says whose change it kept", r?.kept === 1 && r.by.join() === "Ben", JSON.stringify(r));
  A.u.redo(); sync();
  ok("redo doesn't move it over Ben's place either", at(B.m).span.s === 2000 && at(B.m).gainDb === -3, JSON.stringify([at(B.m).span.s, at(B.m).gainDb]));
  // Anna, Ben, Anna on one fader, then two undos: Ben's value is what's left.
  A.u.step("Volume", () => A.m.setTrack(tr, { volumeDb: -6 })); sync();
  B.m.setTrack(tr, { volumeDb: -9 }); sync();
  A.u.step("Volume", () => A.m.setTrack(tr, { volumeDb: -12 })); sync();
  A.u.undo(); sync();
  A.u.undo(); sync();
  ok("two undos over Ben's fader move leave his value", B.m.track(tr)?.volumeDb === -9, String(B.m.track(tr)?.volumeDb));
  // A field nobody else touched still goes back.
  A.u.step("Rename", () => A.m.setTrack(tr, { name: "Kit" })); sync();
  A.u.undo(); sync();
  ok("a value only Anna changed goes back", B.m.track(tr)?.name === "Drums");
}

// Alone, Undo skips the collaborator check; its own writes keep it right for
// the next undo or redo after someone else does write (Ardour comparison 2026-10-29).
{
  const A = fresh(1n), B = { d: new LoroDoc() };
  B.d.setPeerId(2n);
  B.m = new Model(B.d, "ben");
  const sync = () => { A.d.commit(); B.d.commit(); B.d.import(A.d.export({ mode: "update", from: B.d.oplogVersion() })); A.d.import(B.d.export({ mode: "update", from: A.d.oplogVersion() })); };
  const tr = A.m.addTrack("Bass");
  const c = A.m.addClip({ track: tr, tick: 0, blob: "e".repeat(64), frames: 48000, name: "Line" });
  A.u.undo(); A.u.redo();
  sync();
  let reads = 0;
  const read = A.u.read.bind(A.u);
  A.u.read = (meta) => { reads++; return read(meta); };
  const at = (mm) => mm.clips().find((x) => x.id === c);
  A.u.step("Gain", () => A.m.setClip(c, { gainDb: -6 }));
  A.u.undo(); A.u.redo(); A.u.undo();
  ok("alone, undo and redo don't read for the check", reads === 0 && at(A.m).gainDb === 0, `${reads} reads, ${at(A.m).gainDb}`);
  sync();
  B.m.setClip(c, { name: "Line 2" }); // Ben touches the clip, not its gain
  sync();
  const r = A.u.redo();
  sync();
  ok("after Ben edits the clip, Redo checks and still puts the gain back", reads > 0 && at(A.m).gainDb === -6 && at(B.m).gainDb === -6 && r?.kept === 0 && at(B.m).name === "Line 2",
    `${reads} reads, ${at(B.m).gainDb}, kept ${r?.kept}`);
  B.m.setClip(c, { gainDb: -1 }); sync();
  A.u.undo(); sync();
  ok("and keeps his gain once he changes it", at(B.m).gainDb === -1, String(at(B.m).gainDb));
}

// The selection comes back with each step (Ardour): Undo gives the one from
// before the step, Redo the one from when it was undone.
{
  const d = new LoroDoc(); d.setPeerId(1n);
  let sel = { selection: ["a"], range: null };
  const u = new Undo(d, new UndoManager(d, {}), () => null, () => sel);
  const m = new Model(d, "anna");
  const tr = m.addTrack("Keys");
  d.commit();
  u.step("Delete Clip", () => { sel = { selection: [], range: null }; m.setTrack(tr, { name: "Keys 2" }); });
  sel = { selection: ["b"], range: { s: 0, e: 960, tracks: [tr] } };
  const back = u.undo();
  ok("Undo gives the selection from before the step", JSON.stringify(back?.sel) === JSON.stringify({ selection: ["a"], range: null }), JSON.stringify(back?.sel));
  sel = { selection: [], range: null };
  const fwd = u.redo();
  ok("Redo gives the one from when it was undone", fwd?.sel?.selection?.[0] === "b" && fwd.sel.range?.e === 960, JSON.stringify(fwd?.sel));
}

// A long Undo History jump goes one step at a time (main.tsx runs a few per frame).
{
  const { u, m } = fresh();
  const tr = m.addTrack("Pad");
  for (let i = 1; i <= 12; i++) u.step("Volume", () => m.setTrack(tr, { volumeDb: -i }));
  const first = u.steps().undo.find((s) => s.name === "Volume").id;
  ok("it knows how many steps a jump takes", u.distance(first) === 11 && u.distance(null) === u.steps().undo.length, String(u.distance(first)));
  let n = 0;
  while (u.toward(first)) n++;
  ok("step by step it stops just after the step", n === 11 && m.track(tr)?.volumeDb === -1 && u.toward(first) === null, `${n} ${m.track(tr)?.volumeDb}`);
  const last = u.steps().redo.at(-1).id;
  ok("and forward again", u.distance(last) === 11 && u.to(last).length === 11 && m.track(tr)?.volumeDb === -12);
}

// Mass edits read the clip list once (2026-10-29 undo audit: moving 100 of 2,000 clips took 13 s).
{
  const { d, u, m } = fresh();
  const tracks = Array.from({ length: 16 }, (_, i) => m.addTrack(`T${i}`));
  const all = [];
  u.step("Add", () => { for (let i = 0; i < 800; i++) all.push(m.addClip({ track: tracks[i % 16], tick: Math.floor(i / 16) * 1920, blob: "d".repeat(64), frames: 48000, name: `C${i}` }, false)); });
  const sel = m.clips().slice(0, 100);
  let t0 = performance.now();
  u.step("Move Clip", () => m.placeClips(sel.map((c) => ({ id: c.id, span: { ...c.span, s: c.span.s + 480 } }))));
  const moveMs = performance.now() - t0;
  t0 = performance.now();
  u.step("Duplicate", () => m.duplicate(sel.map((c) => c.id)));
  const dupMs = performance.now() - t0;
  ok("moving 100 of 800 clips takes under 1 s", moveMs < 1000, `${moveMs.toFixed(0)} ms`);
  ok("Cmd+D on 100 of 800 clips takes under 1 s", dupMs < 1000, `${dupMs.toFixed(0)} ms`);
  u.undo(); u.undo();
  ok("both undo exactly", m.clips().length === 800 && m.clips().every((c) => c.span.s === Math.floor(all.indexOf(c.id) / 16) * 1920), String(m.clips().length));
  d.commit();
  // Slices, Delete Time and Insert Silence read the list once too, and the
  // Delete Time counters are kept as they're written (Ardour comparison 2026-10-29).
  const time = (label, f) => { const t = performance.now(); u.step(label, f); return performance.now() - t; };
  const sliceMs = time("Quantize Audio", () => m.sliceAudio(tracks, 0, 1920 * 8, Array.from({ length: 16 }, (_, k) => ({ from: k * 960 + 30, to: k * 960 })), { fill: true, xf: 96 }));
  ok("slices on 16 tracks of 800 clips take under 1 s", sliceMs < 1000, `${sliceMs.toFixed(0)} ms`);
  u.undo();
  ok("slices undo exactly", m.clips().length === 800, String(m.clips().length));
  const delMs = time("Delete Time", () => m.deleteTime(1920 * 10, 1920 * 12));
  ok("Delete Time on 800 clips takes under 1 s", delMs < 1000, `${delMs.toFixed(0)} ms`);
  ok("Delete Time removes the clips in it and moves the rest up",
    m.clips().length === 768 && m.clips().every((c) => c.span.s < 1920 * 10 || (c.span.s >= 1920 * 10 && c.span.s % 1920 === 0 && c.span.s <= 1920 * 47)),
    String(m.clips().length));
  const onMs = time("Delete Time", () => m.deleteTimeOn(tracks.slice(0, 8), 0, 1920));
  ok("Delete Time on 8 tracks takes under 1 s", onMs < 1000, `${onMs.toFixed(0)} ms`);
  ok("only those tracks move up", m.clips().filter((c) => c.span.t === tracks[0]).every((c) => c.span.s % 1920 === 0)
    && m.clips().filter((c) => c.span.t === tracks[15])[0]?.span.s === 0, String(m.clips().length));
  const insMs = time("Insert Silence", () => m.insertTime(1920 * 2 + 960, 1920));
  ok("Insert Silence on 800 clips takes under 1 s", insMs < 1000, `${insMs.toFixed(0)} ms`);
  u.undo(); u.undo(); u.undo();
  ok("Delete Time and Insert Silence undo exactly", m.clips().length === 800 && m.clips().every((c) => c.span.s === Math.floor(all.indexOf(c.id) / 16) * 1920), String(m.clips().length));
  d.commit();
}
// Two moved clips landing on one long clip: the second trims the pieces the first left.
{
  const { m } = fresh();
  const tr = m.addTrack("T");
  const long = m.addClip({ track: tr, tick: 0, blob: "l".repeat(64), frames: 48000 * 8, name: "Long" }); // 8 s: 15360 ticks at 120 BPM; 1 s clips are 1920
  const a = m.addClip({ track: tr, tick: 20000, blob: "a".repeat(64), frames: 48000, name: "A" });
  const b = m.addClip({ track: tr, tick: 30000, blob: "b".repeat(64), frames: 48000, name: "B" });
  const span = (id) => m.clips().find((c) => c.id === id).span;
  m.placeClips([{ id: a, span: { ...span(a), s: 960 } }, { id: b, span: { ...span(b), s: 3840 } }]);
  const pieces = m.clips().filter((c) => c.name === "Long").map((c) => [c.span.s, c.span.s + m.lengthTicks(c)]).sort((x, y) => x[0] - y[0]);
  ok("the long clip is cut around both", JSON.stringify(pieces) === JSON.stringify([[0, 960], [2880, 3840], [5760, 15360]]), JSON.stringify(pieces));
  ok("the long clip's first piece keeps its id", m.clips().some((c) => c.id === long && c.span.s === 0));
}

// Clips found by lane and time (model.ts Sorted): the same ones, in the same order, as a walk over all of them.
{
  let seed = 11;
  const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const items = Array.from({ length: 300 }, (_, i) => { const s = Math.floor(rnd() * 10000); return { i, s, e: s + 1 + Math.floor(rnd() * 800) }; });
  const by = new Sorted(items, (x) => x.s, (x) => x.e);
  let same = true;
  for (let k = 0; k < 500; k++) {
    const a = Math.floor(rnd() * 11000), b = a + Math.floor(rnd() * 600), t = Math.floor(rnd() * 11000);
    const want = items.filter((x) => x.s <= b && x.e >= a), got = by.touching(a, b);
    if (want.length !== got.length || want.some((x, j) => x !== got[j])) same = false;
    if (by.nextStart(t) !== Math.min(Infinity, ...items.filter((x) => x.s > t).map((x) => x.s))) same = false;
    if (by.endBefore(t) !== Math.max(-Infinity, ...items.filter((x) => x.s < t).map((x) => x.e))) same = false;
  }
  ok("clips by time: binary search finds what a walk over all finds", same);
}
// Moves onto busy lanes: the clears that ask only their lane cut, trim and remove what a walk over every clip did.
{
  const { m } = fresh();
  const trs = [m.addTrack("A"), m.addTrack("B")];
  let seed = 5;
  const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const ref = []; // the reference: [name, track, start, end] in ticks, in the order they were made
  for (let i = 0; i < 120; i++) { // 25 frames a tick at 120 BPM and 48 kHz: whole ticks stay whole
    const t = trs[i % 2], s = Math.floor(rnd() * 40000), len = 200 + Math.floor(rnd() * 3000);
    m.addClip({ track: t, tick: s, blob: "c".repeat(64), frames: len * 25, name: `C${i}` }, false);
    ref.push({ name: `C${i}`, t, s, e: s + len });
  }
  m.doc.commit();
  const moves = [];
  for (let k = 0; k < 12; k++) {
    const c = m.clips().find((x) => x.name === `C${k * 9}`), t = trs[Math.floor(rnd() * 2)], s = Math.floor(rnd() * 40000);
    moves.push({ id: c.id, span: { ...c.span, t, s } });
    const r = ref.find((x) => x.name === c.name);
    r.e = s + (r.e - r.s); r.s = s; r.t = t; r.placed = true;
  }
  m.placeClips(moves);
  for (const p of ref.filter((x) => x.placed)) for (const c of [...ref]) {
    if (c.placed || c.gone || c.t !== p.t || c.e <= p.s || c.s >= p.e) continue;
    if (c.s >= p.s && c.e <= p.e) c.gone = true;
    else if (c.s < p.s && c.e > p.e) { ref.push({ name: c.name, t: c.t, s: p.e, e: c.e }); c.e = p.s; }
    else if (c.s < p.s) c.e = p.s;
    else c.s = p.e;
  }
  const key = (list) => list.map((x) => `${x.name}:${x.t}:${x.s}:${x.e}`).sort().join("|");
  const got = key(m.clips().map((c) => ({ name: c.name, t: c.span.t, s: c.span.s, e: c.span.s + m.lengthTicks(c) })));
  ok("moves onto busy lanes clear what a walk over every clip cleared", got === key(ref.filter((x) => !x.gone)), `${m.clips().length} clips`);
  ok("each lane's clips by time match the song's", [...m.lanes().values()].reduce((n, l) => n + l.length, 0) === m.clips().length
    && m.clips().every((c) => m.lane(c.span.t, c.lane).items.includes(c)) && m.songEndTick() === Math.max(...m.clips().map((c) => c.span.s + m.lengthTicks(c))));
}

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

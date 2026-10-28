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
const voiceTmp = await strip("voice.ts", "./.undo-test-voice.mjs");
const exportTmp = await strip("comment-export.ts", "./.undo-test-export.mjs",
  (c) => c.replace(/"\.\/model"/g, `"${tmp.href}"`).replace(/"\.\/timecode"/g, '"./.undo-test-timecode.mjs"').replace(/"\.\/voice"/g, '"./.undo-test-voice.mjs"'));
const { commentsCsv, commentsMidi, songStartTc } = await import(exportTmp.href);
rmSync(exportTmp);
rmSync(voiceTmp);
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

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

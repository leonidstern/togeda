// Builds .togeda projects that exercise most of what the reader reads, with the page's own Model and
// Session (the same calls the page makes), so the Rust reader is checked against projects the page wrote.
// Usage: node make-projects.mjs [outDir=../fixtures/parity]
// Writes: demo, midi, mix, tempo, automation, takes-session, comments (see each section below).
import { mkdirSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "./lib.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const out = process.argv[2] ?? join(HERE, "../../fixtures/parity");
mkdirSync(out, { recursive: true });
const lib = await load();
const { Model, Session, loro, songFile } = lib;
const sha = (s) => createHash("sha256").update(s).digest("hex");
const BAR = 3840;
const UUID = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;

/** The empty song, as localProjects.ts startSong makes one. */
function newSong(bpm = 120, sig = [4, 4]) {
  const doc = new loro.LoroDoc();
  const meta = doc.getMap("meta");
  meta.set("schema", 1); meta.set("ppq", 960); meta.set("rate", 48000); meta.set("bpm", bpm); meta.set("sig", sig);
  const tree = doc.getTree("structure");
  const master = tree.createNode();
  master.data.set("kind", "master"); master.data.set("name", "Master");
  meta.set("masterId", master.id);
  const track = tree.createNode();
  track.data.set("kind", "audio"); track.data.set("name", "Audio 1"); track.data.set("color", 0);
  track.data.set("volumeDb", 0); track.data.set("pan", 0); track.data.set("mute", false);
  doc.commit();
  const model = new Model(doc, "anna");
  return { doc, model, session: new Session(model, "anna"), first: track.id, master: master.id };
}

async function write(name, n, s, extra = {}) {
  s.doc.commit();
  const blob = songFile.songFileBlob({
    project: UUID(n), name: extra.name ?? name, song: s.doc.export({ mode: "snapshot" }), comments: extra.comments ?? null,
    plugins: extra.plugins ?? new Map(), versions: extra.versions,
  });
  writeFileSync(join(out, `${name}.togeda`), new Uint8Array(await blob.arrayBuffer()));
  console.log(`wrote ${name}.togeda: ${s.model.tracks().length} tracks, ${s.model.clips().length} clips, ${s.doc.opCount()} ops`);
}

// ---------- 1. demo: web/src/arrange/main.tsx writeDemo (the Load Demo Song button) ----------
{
  const s = newSong(), m = s.model, bpm = m.bpm(), bar = m.ticksPerBar();
  m.setTrack(s.first, { name: "Drums", color: 0 });
  const ensure = (name, color) => m.tracks().find((t) => t.name === name)?.id ?? m.addTrack(name, color);
  const drums = ensure("Drums", 0), bass = ensure("Bass", 1), keys = ensure("Keys", 2), vocals = ensure("Vocals", 3), guitar = ensure("Guitar", 4);
  const ids = {};
  for (const [name, at] of [["Intro", 0], ["Verse", 4], ["Chorus", 12], ["Verse 2", 20], ["Outro", 28]]) {
    const id = Math.random().toString(36).slice(2, 10);
    m.putMarker(id, at * bar, name);
    ids[name] = id;
  }
  const frames = (bars) => m.ticksToFrames(bars * bar);
  const clip = (track, at, bars, kind, seed, name, lane) => m.addClip({ track, tick: at * bar, blob: `gen:${kind}:${bpm}:${bars}:${seed}`, frames: frames(bars), name, lane }, false);
  clip(drums, 0, 32, "drums", 1, "Drums"); clip(bass, 4, 24, "bass", 2, "Bass"); clip(keys, 0, 32, "keys", 3, "Keys"); clip(guitar, 12, 16, "gtr", 7, "Guitar");
  const lanes = [1, 2, 3].map((n) => m.addLane(vocals, { name: `Take ${n}`, by: "anna", src: "Demo take" }, false));
  lanes.forEach((l, i) => clip(vocals, 4, 24, "vox", 10 + i, `Vocals take ${i + 1}`, l));
  const node = m.node(vocals);
  node.data.set(`comp:${ids["Verse"]}`, lanes[1]); node.data.set(`comp:${ids["Chorus"]}`, lanes[0]); node.data.set(`comp:${ids["Verse 2"]}`, lanes[2]);
  await write("demo", 1, s);
}

// ---------- 2. midi: notes with every field, ops, chance, loops, aliases, controller lanes, key and groove ----------
{
  const s = newSong(128), m = s.model;
  const lead = m.addMidiTrack("Lead", 2), bass = m.addMidiTrack("Bass", 5), pads = m.addMidiTrack("Pads", 7), audio = m.addTrack("Guitar", 3);
  m.setTrackRole(lead, "lead"); m.setTrackRole(bass, "bass");
  m.addFx(lead, { key: "inst1", plugin: "Test:Bridge:Synth:1", name: "Test Synth", vendor: "Togeda", format: "Test", inst: true });
  const riff = m.addMidiClip({ track: lead, tick: 0, ticks: 2 * BAR, name: "Riff", notes: [
    { p: 60, t: 0, d: 480, v: 100 }, { p: 62, t: 480, d: 480, v: 90 }, { p: 64, t: 960, d: 960, v: 80 }, { p: 67, t: 1920, d: 480, v: 127 },
  ] });
  m.editNotes(riff, { put: [
    { p: 72, t: 2400, d: 240, v: 70, c: 0.5, r: 20 },
    { p: 71, t: 2640, d: 240, v: 60, lk: true, off: true },
    { p: 69, t: 3000, d: 960, v: 100, op: { rp: 4, rc: 0.3, oc: "first", rec: [4, 5] } },
    { p: 55, t: 4000, d: 480, v: 95, op: { rp: 2, oc: "later" } },
  ] });
  m.setMidiLoop(riff, [0, BAR]);
  m.setClipCC(riff, "pb", [[0, 0.5], [480, 0.75], [960, 0.5]]);
  m.setClipCC(riff, "1", [[0, 0], [1920, 1]]);
  m.setClipCC(riff, "at", [[240, 0.25]]);
  const riff2 = m.addMidiClip({ track: lead, tick: 4 * BAR, ticks: 2 * BAR, name: "Riff copy", notes: [{ p: 40, t: 0, d: 480, v: 50 }] });
  m.linkAliases([riff, riff2]);
  m.lockClipNotes(riff2, true);
  const b = m.addMidiClip({ track: bass, tick: 0, ticks: 4 * BAR, name: "Bass line", notes: Array.from({ length: 16 }, (_, i) => ({ p: 36 + (i % 5), t: i * 960, d: 480, v: 90 + (i % 7) })) });
  m.addMidiClip({ track: pads, tick: 2 * BAR, ticks: BAR, name: "Pad", lane: null, notes: [{ p: 48, t: 0, d: 3840, v: 64 }, { p: 55, t: 0, d: 3840, v: 64 }, { p: 60, t: 0, d: 3840, v: 64 }] });
  m.setScale({ root: 9, mode: "minor" });
  m.saveGroove({ name: "mpc 62%", offsets: Array.from({ length: 16 }, (_, i) => (i % 2 ? 12 : 0)), accents: Array.from({ length: 16 }, (_, i) => (i % 4 ? 0.6 : 1)) });
  m.editNotes(b, { remove: [m.clipById(b).notes[0].id] });
  // An audio clip with warp markers and a gain line, a locked and muted clip, a color, a crossfade pair.
  const g1 = m.addClip({ track: audio, tick: 0, blob: sha("gtr"), frames: 96000, name: "Gtr A" }, false);
  const g2 = m.addClip({ track: audio, tick: 96000 / 24, blob: sha("gtr2"), frames: 96000, name: "Gtr B" }, false);
  m.doc.commit();
  m.setWarp(g1, { on: true, mode: "complex", transpose: 2, formants: true }, 120);
  m.setWarpMarkers(g1, [{ f: 0, b: 0 }, { f: 48000, b: 1.5 }, { f: 90000, b: 4 }]);
  m.setClip(g1, { gainDb: -3, name: "Gtr A (gain)", gp: [[0, 0], [24000, 3], [60000, -6]], fades: [480, 960, "eqp", 0.5] });
  m.setClipLook([g2], { mute: true, color: 4, lock: true });
  await write("midi", 2, s);
}

// ---------- 3. mix: groups, VCA, mix groups, returns, sends, routing, protect, inactive, racks and macros ----------
{
  const s = newSong(), m = s.model;
  m.setTrack(s.first, { name: "Kick", color: 0, volumeDb: -2.5, pan: -0.25 });
  const snare = m.addTrack("Snare", 1), hat = m.addTrack("Hat", 2), bass = m.addTrack("Bass", 3), gtr = m.addTrack("Guitar", 4), vox = m.addTrack("Vox", 5), fxt = m.addTrack("FX", 6);
  const plate = m.addReturn("Plate"), delay = m.addReturn("Delay"), room = m.addReturn("Room");
  const drums = m.groupTracks([s.first, snare, hat], "Drums");
  const band = m.groupTracks([bass, gtr], "Band", { closed: true });
  const nested = m.groupTracks([drums, band], "All");
  m.addVca([vox, fxt], "Vocal VCA");
  const mg = m.addMixGroup([vox, fxt], "Vox group");
  m.setMixGroup(mg, { on: false });
  m.addMixGroup([bass], "Gone");
  m.deleteMixGroup(m.mixGroups().find((g) => g.name === "Gone").id);
  m.setSend(vox, plate, -6.5, false); m.setSend(vox, delay, -12, true); m.setSend(gtr, room, -200, false); m.setSend(bass, plate, 0, true);
  m.setAudioTo(vox, snare); m.setAudioTo(fxt, plate); m.setAudioTo(hat, null); m.setAudioFrom(vox, s.first);
  m.setAudioTo(snare, vox); // a loop: routes() drops it
  m.setTrack(vox, { mute: true, volumeDb: 3.5, pan: 0.5 });
  m.setInactive([gtr], true); m.setSoloSafe([snare], true); m.setTimebase([hat], "time");
  m.setProtected([bass], true, "Anna");
  m.setProtected(["tempo"], true, "Anna");
  // Plug-ins: slots with parameter values, a bypass, a look, a rack with macros mapped, a preset ref, saved settings by hash.
  const slot = (key, name, extra = {}) => ({ key, plugin: `Test:Vendor:${name}:1`, name, vendor: "Vendor", format: "AU", ...extra });
  for (const t of [s.first, vox]) {
    m.addFx(t, slot(`${t.slice(0, 2)}eq`, "EQ")); m.addFx(t, slot(`${t.slice(0, 2)}comp`, "Comp")); m.addFx(t, slot(`${t.slice(0, 2)}lim`, "Limiter"));
  }
  const keyOf = (t, suffix) => `${t.slice(0, 2)}${suffix}`;
  m.setFxParam(s.first, keyOf(s.first, "eq"), "gain", 0.75); m.setFxParam(s.first, keyOf(s.first, "eq"), "freq", 0.125);
  m.setFxParam(s.first, keyOf(s.first, "comp"), "ratio/x", 0.5);
  m.setFxBypass(s.first, keyOf(s.first, "lim"), true);
  m.setFxLook(s.first, keyOf(s.first, "eq"), { kind: "eq", knobs: ["gain", "freq"] });
  m.setFxFolded(s.first, keyOf(s.first, "comp"), true);
  const rack = m.groupFx(s.first, [keyOf(s.first, "eq"), keyOf(s.first, "comp")]);
  m.setRack(s.first, rack, { name: "Drum bus", showMacros: false, macroCount: 3, folded: true });
  m.mapMacro(s.first, rack, 0, keyOf(s.first, "eq"), "gain", 0.75);
  m.mapMacro(s.first, rack, 0, keyOf(s.first, "comp"), "ratio/x", 0.5);
  m.setMacroRange(s.first, rack, 0, keyOf(s.first, "comp"), "ratio/x", 0.8, 0.2);
  m.setMacro(s.first, rack, 0, 0.6); m.setMacroName(s.first, rack, 0, "Punch");
  m.mapMacro(s.first, rack, 2, keyOf(s.first, "eq"), "freq", 0.125);
  m.setPresetRef(s.first, `rack:${rack}`, { id: "p1", name: "Tight", by: "anna", base: null, folder: "Drums" });
  m.setPresetRef(vox, keyOf(vox, "lim"), { id: null, name: "Factory", by: "", factory: true, base: null });
  m.setFxStateHash(vox, keyOf(vox, "eq"), "Test:Vendor:EQ:1", sha("state-eq"), [{ id: "gain", name: "Gain", unit: "dB", text: "0", v: 0.5 }, { id: "q", name: "Q", unit: "", text: "1", v: 0.25, steps: 2 }]);
  m.setFxState(vox, keyOf(vox, "comp"), "Test:Vendor:Comp:1", "aW5saW5lLXN0YXRl", []);
  m.addFx(m.masterId(), slot("mainlim", "Main limiter"));
  m.setFxParam(m.masterId(), "mainlim", "ceiling", 0.9);
  m.setMasterVolume(-1.5);
  const plugins = new Map([[sha("state-eq"), Buffer.from("eq settings").toString("base64")]]);
  await write("mix", 3, s, { plugins });
}

// ---------- 4. tempo: tempo map with ramp, signatures, warped and unwarped clips, Delete Time, markers, picture ----------
{
  const s = newSong(110), m = s.model;
  const a = m.addTrack("Loop A", 1), b = m.addTrack("Time track", 2);
  m.setTimebase([b], "time");
  const c1 = m.addClip({ track: a, tick: 0, blob: sha("a"), frames: 48000 * 8, name: "Unwarped" }, false);
  const c2 = m.addClip({ track: a, tick: 8 * BAR, blob: sha("b"), frames: 48000 * 4, name: "Warped" }, false);
  const c3 = m.addClip({ track: b, tick: 2 * BAR, blob: sha("c"), frames: 48000 * 6, name: "Time clip" }, false);
  m.doc.commit();
  m.setWarp(c2, { on: true, mode: "beats", transpose: 0, formants: false }, 96);
  m.setWarpMarkers(c2, [{ f: 12000, b: 1 }, { f: 100000, b: 6 }]);
  m.editSigs([{ bar: 5, n: 3, d: 4 }, { bar: 9, n: 7, d: 8 }]);
  m.editTempo([{ tick: 4 * BAR, bpm: 140, ramp: false }, { tick: 8 * BAR, bpm: 90, ramp: true }, { tick: 16 * BAR, bpm: 100, ramp: false }]);
  m.addMarker(0, "Intro"); m.addMarker(6 * BAR, "Verse"); const mk = m.addMarker(12 * BAR, "Chorus");
  m.setMarker(mk, { color: 3 }); m.setMarkerLock([mk], true);
  m.setFades([{ id: c1, fades: [960, 480, 0.25, "lin"], xf: null }]);
  m.split([c1], 3 * BAR);
  m.loopClip(c3, 6 * BAR);
  m.setSpotted([c3]);
  m.deleteTime(1 * BAR + 240, 1 * BAR + 960); // leaves Delete Time counters on later clips, markers
  m.insertTime(10 * BAR, 480);
  m.setStartTc?.(90000, { fps: 25, df: false });
  const video = { id: "vid1", name: "Reel 1 v2.mp4", size: 123456, dur: 600.5, w: 1920, h: 1080, tc: 90000, by: "anna" };
  m.setVideo(video, { fps: 25, df: false });
  m.setVideoCuts("vid1", [0, 12.5, 40.25]);
  m.setVideoAt(2.5);
  m.setVideoGuide(a);
  await write("tempo", 4, s);
}

// ---------- 5. automation: volume and pan lanes, a plug-in lane, Read off, a written range, a deleted track's points ----------
{
  const s = newSong(), m = s.model;
  const a = m.addTrack("Auto A", 1), r = m.addReturn("Verb"), gone = m.addTrack("Gone", 2);
  m.addFx(a, { key: "fxa", plugin: "Test:Vendor:Filter:1", name: "Filter", vendor: "Vendor", format: "AU" });
  m.setFxParam(a, "fxa", "cutoff", 0.4);
  m.editAuto(a, "vol", { put: [{ tick: 0, v: 0 }, { tick: BAR, v: -12 }, { tick: 2 * BAR, v: -80 }, { tick: 3 * BAR, v: 9 }, { tick: 3 * BAR, v: 0, sub: 2 }] });
  m.editAuto(a, "pan", { put: [{ tick: 0, v: -1 }, { tick: BAR, v: 2 }] });
  m.editAuto(a, "fx:fxa:cutoff", { put: [{ tick: 0, v: 0.2 }, { tick: 2 * BAR, v: 0.9 }, { tick: 4 * BAR, v: -3 }] });
  m.editAuto(r, "vol", { put: [{ tick: 480, v: -3 }] });
  m.editAuto(m.masterId(), "vol", { put: [{ tick: 0, v: -1 }, { tick: 8 * BAR, v: -6 }] });
  m.setAutoRead(a, "pan", false);
  m.editAuto(a, "vol", { put: [{ tick: 5 * BAR, v: -4 }, { tick: 6 * BAR, v: -5 }], range: [5 * BAR, 6 * BAR] });
  m.editAuto(gone, "vol", { put: [{ tick: 0, v: 0 }] });
  m.deleteTrack(gone);
  m.deleteTime(BAR / 2, BAR);
  await write("automation", 5, s);
}

// ---------- 6. takes and Session View: lanes, comp copies, scenes, audio and MIDI slots ----------
{
  const s = newSong(), m = s.model, ss = s.session;
  const v = m.addTrack("Vocals", 3), mt = m.addMidiTrack("Keys", 4), d = m.addTrack("Drums", 0);
  const l = [1, 2, 3].map((n) => m.addLane(v, { name: `Take ${n}`, by: "anna", src: "mic" }, false));
  l.forEach((id, i) => m.addClip({ track: v, tick: 0, blob: sha(`vox${i}`), frames: 48000 * 16, name: `Take ${i + 1}`, lane: id }, false));
  m.addMarker(0, "A"); const mk = m.addMarker(4 * BAR, "B");
  m.copyToMain(v, 0, 2 * BAR, l[1], false); m.copyToMain(v, BAR, 3 * BAR, l[2], false); m.copyToMain(v, 3 * BAR, 3 * BAR + 960, "", false);
  m.node(v).data.set(`comp:${mk}`, l[0]);
  m.doc.commit();
  const sc = [ss.addScene("Intro"), ss.addScene("Drop"), ss.addScene("Break")];
  ss.addClip({ track: d, scene: sc[0], blob: sha("loop1"), frames: 96000, name: "Beat 1", lq: "1/4" });
  ss.addClip({ track: d, scene: sc[1], blob: sha("loop2"), frames: 96000, name: "Beat 2", loop: false, gainDb: -2, warp: { on: true, mode: "repitch", transpose: 0, formants: false }, wb: 100, wm: [{ f: 1000, b: 0.5 }] });
  ss.addMidiClip({ track: mt, scene: sc[0], ticks: BAR, name: "Chords", notes: [{ p: 60, t: 0, d: 960, v: 100 }, { p: 64, t: 960, d: 960, v: 90, c: 0.5 }], ml: [0, 1920], lq: "none" });
  ss.addMidiClip({ track: mt, scene: sc[2], ticks: 2 * BAR, name: "Long", notes: [{ p: 72, t: 480, d: 480, v: 100 }], len: 2 * BAR, loop: false });
  ss.setLaunchQ("2");
  ss.renameScene(sc[1], "Drop!");
  ss.moveScene(sc[2], 0);
  m.setText?.("notes", "x");
  m.setNotes("Remember to re-record the second verse.\nTempo: 120.");
  m.doc.getMap("pictureCode").getOrCreateContainer("pic1", new loro.LoroText()).insert(0, "<svg/>");
  m.doc.getList("agentDecisions").push({ run: "r1", keep: true });
  m.doc.getMap("files").set(sha("vox0"), { name: "vox0.wav", frames: 768000, folder: "f1", by: "anna", at: 1700000000000, stamp: 3600 });
  m.doc.getMap("files").set(sha("vox1"), { name: "vox1.wav", frames: 768000, folder: null, by: "ben", at: 1700000000100, deleted: true });
  m.doc.getMap("folders").set("f1", { name: "Vocals", pos: 1 }); m.doc.getMap("folders").set("f2", { name: "Drums", pos: 0 });
  m.doc.getMap("meta").set("unknownKey", { a: [1, 2, { b: null }] });
  m.doc.getMap("meta").set("scorePlan", { sections: [{ vibe: "calm" }], line: "tension" });
  m.doc.getMap("futureRoot").set("x", 1);
  await write("takes-session", 6, s);
}

// ---------- 7. comments: threads with pins and pieces, replies, resolved, voice, reactions; versions; plug-in settings ----------
{
  const s = newSong(), m = s.model;
  const a = m.addTrack("Guitar", 1);
  const c1 = m.addClip({ track: a, tick: BAR, blob: sha("g"), frames: 48000 * 8, name: "Riff" }, false);
  m.doc.commit();
  const cd = new loro.LoroDoc();
  const cm = cd.getMap("comments");
  const VOICE = { h: sha("voice"), s: 4.5, t: "audio/webm", w: "0123456789" };
  const thread = (id, f, replies = {}) => {
    const t = cm.setContainer(id, new loro.LoroMap());
    for (const [k, v] of Object.entries(f)) t.set(k, v);
    const r = t.setContainer("replies", new loro.LoroMap());
    for (const [rid, body] of Object.entries(replies)) {
      if (body.__container) { const rm = r.setContainer(rid, new loro.LoroMap()); for (const [k, v] of Object.entries(body)) if (k !== "__container") rm.set(k, v); } else r.set(rid, body);
    }
  };
  thread("t1", { author: "anna", at: 1000, body: "Too loud here @ben", mentions: ["ben"], anchor: { k: "time", s: BAR, e: 2 * BAR, track: a, piece: { k: "track" } }, resolved: null, deleted: null },
    { r1: { author: "ben", at: 1500, body: "Fixed", mentions: [], deleted: null }, r0: { author: "anna", at: 1200, body: "Can you lower it?", mentions: ["ben"], voice: VOICE, deleted: null }, r2: { author: "x", at: 1600, body: "gone", deleted: { by: "x", at: 1 } } });
  thread("t2", { author: "ben", at: 2000, body: "This note", anchor: { k: "clip", clip: c1, dt: 480, dl: 960, piece: { k: "notes", ids: ["n1", "n2"] } }, resolved: { by: "anna", at: 3000 }, editedAt: 2500, reactions: { "t2|anna": "👍", "t2|carl": null }, progress: { by: "claude", text: "working", at: 2600 }, suggest: true, heard: [{ peer: "1", counter: 5 }], deleted: null, extraKey: { z: 1 } },
    { r1: { __container: true, author: "claude", at: 2700, body: "Which one?", mentions: [], deleted: null, choices: [{ label: "A", hint: "first" }, { label: "B" }], recommend: 0, orig: { id: "u9", name: null } } });
  thread("t3", { author: "anna", at: 500, body: "Whole project note", anchor: { k: "song" }, deleted: null });
  thread("t4", { author: "anna", at: 600, body: "On an fx", anchor: { k: "time", s: 0, e: null, track: null, piece: { k: "fx", slot: "slot1", name: "EQ" } }, voice: VOICE, orig: { id: "u2", name: "Zed" } });
  thread("t5", { author: "anna", at: 700, body: "Spot", anchor: { k: "time", s: 960, e: null, track: a, piece: { k: "spot", x: 0.25, y: 0.5, w: 0, h: 0 } } });
  thread("t6", { author: "anna", at: 800, body: "Bad piece", anchor: { k: "song", piece: { k: "weird" } } });
  thread("t7", { author: "anna", at: 900, body: "deleted", anchor: { k: "song" }, deleted: { by: "anna", at: 1 } });
  thread("t8", { author: 5, at: 900, body: "invalid author", anchor: { k: "song" } });
  cd.commit();
  const versions = [
    { id: "v1", kind: "named", name: "First mix", at: 1700000000000, by: "anna", vv: "00ab" },
    { id: "v2", kind: "auto", name: null, at: 1700000100000, by: "agent:claude", vv: "", deleted: true, ed: 5, extra: 1 },
    { id: "v3", kind: "bogus", name: "x", at: 1, by: "", vv: "00" },
  ];
  const plugins = new Map([[sha("p1"), Buffer.from("one").toString("base64")], [sha("p2"), Buffer.from("twotwo").toString("base64")]]);
  await write("comments", 7, s, { comments: cd.export({ mode: "snapshot" }), versions, plugins, name: "Comments & Versions" });
}

// ---------- 8. hostile: values a buggy or hostile client could write, and older shapes (the page's checks, peer.ts) ----------
{
  const s = newSong(), m = s.model, doc = s.doc;
  const meta = doc.getMap("meta"), tree = doc.getTree("structure"), clips = doc.getMap("clips");
  meta.set("bpm", 5); meta.set("rate", "fast"); meta.set("sig", [4, 3]); meta.set("name", "Hostile");
  meta.set("scale", { root: 12, mode: "x" }); meta.set("grooves", [{ name: "ok", offsets: [], accents: [] }, { name: 3 }, "nope"]);
  meta.set("video", { id: "v", name: "x" }); meta.set("videoAt", -4); meta.set("launchQ", "7"); meta.set("tempoProtect", { by: "a" });
  const node = (parent, data) => { const n = parent ? parent.createNode() : tree.createNode(); for (const [k, v] of Object.entries(data)) n.data.set(k, v); return n; };
  const t = (name, extra = {}) => node(null, { kind: "audio", name, color: 1, volumeDb: 0, pan: 0, mute: false, ...extra });
  // Depth: a chain of ten groups, each with a track, then deleted groups and flags of every truthiness.
  let g = null;
  for (let i = 0; i < 10; i++) { g = node(g, { kind: "audio", group: true, name: `G${i}`, id: undefined }); node(g, { kind: "audio", name: `T${i}`, color: i }); }
  node(null, { kind: "audio", name: "gone-1", deleted: 1 });
  node(null, { kind: "audio", name: "kept-empty-string", deleted: "" });
  node(null, { kind: "audio", name: "kept-false", deleted: false });
  node(null, { kind: "audio", name: "kept-null", deleted: null });
  const dg = node(null, { kind: "audio", group: true, name: "deleted group", deleted: true }); node(dg, { kind: "audio", name: "hidden child" });
  node(null, { kind: "mystery", name: "unknown kind" });
  const bad = t("Bad values", { color: "red", volumeDb: "loud", pan: 2, mute: 1, out: 5, in: false, tb: "sideways", role: "tuba", vcaOf: 3, mix: "", safe: "yes", off: true, protect: { by: "a", name: "A", at: 1, extra: 1 } });
  bad.data.set("send:zzz", [1]); bad.data.set("send:yyy", ["x", true]); bad.data.set("send:xxx", [-3, "pre"]);
  bad.data.set("lane:a", { name: "A", by: "x", src: "y", n: 1 }); bad.data.set("lane:b", { name: 5 }); bad.data.set("lane:c", null);
  bad.data.set("cmp:1", { s: 5, e: 5, lane: "a", at: 1 }); bad.data.set("cmp:2", { s: 1, e: 5, lane: "a", at: 2 }); bad.data.set("comp:sec", "a");
  bad.data.set("kitFrom", [[36, "t", 0, 100, -3, "Kick", sha("k")], [1, "t"], [2, 3, 4, 5, 6, "x", "nothex"]]);
  bad.data.set("auto:vol", { read: "no" }); bad.data.set("auto:pan", 5); bad.data.set("custom", { keep: true });
  // Plug-ins: bad values, a legacy chain on another track, a rack that is gone, ties in position.
  const fxTrack = t("Fx hostile");
  const slot = (key, f) => { const x = fxTrack.data.setContainer(`fx:${key}`, new loro.LoroMap()); for (const [k, v] of Object.entries(f)) x.set(k, v); return x; };
  slot("a", { plugin: "P:a", name: "A", pos: 1, "p:ok": 0.5, "p:big": 2, "p:str": "x", "p:neg": -1, sh: "short", info: [{ id: "i", name: "I", unit: "", text: "", steps: 1 }], kind: 3, knobs: ["a", 5], rack: "gone", preset: { id: null, name: "x" } });
  slot("b", { plugin: "P:b", name: "B", pos: 1, bypass: 1, inst: true, kit: true, padMute: [1, 200, 3], padSolo: [4], was: { sh: null, st: null, p: { a: 0.5 }, name: null }, offers: [{ id: "o1", name: "Offer", by: "x", at: 1, db: 100 }], padOn: { "36": "o1" }, extra: 5 });
  slot("c", { plugin: "P:c", pos: 0, deleted: 1 });
  slot("d", { plugin: "P:d", name: "D", pos: "x", rack: "r1" }); slot("e", { plugin: "P:e", name: "E", pos: 0, rack: "r1" });
  const r1 = fxTrack.data.setContainer("rack:r1", new loro.LoroMap()); r1.set("name", 7); r1.set("macros", false); r1.set("mc", 99.5);
  r1.set("mv:0", 5); r1.set("mv:9", 0.5); r1.set("map:0:d:p1", [0.1, 0.9]); r1.set("map:0:zz:p1", [0, 1]); r1.set("map:x:d:p", [0, 1]); r1.set("map:1:e:p", [2, 3]); r1.set("map:20:e:p", [0, 1]); r1.set("map::d:p", [0, 1]);
  const legacy = t("Legacy fx", { fx: [{ key: "l1", plugin: "P:l", name: "L", vendor: "v", format: "f", bypass: false, state: "abc", by: "x" }, { key: "bad" }] });
  void legacy;
  for (let i = 0; i < 6; i++) node(null, { kind: "return", name: `Ret ${i}` });
  // Clips.
  const clip = (id, f) => { const c = clips.setContainer(id, new loro.LoroMap()); for (const [k, v] of Object.entries(f)) c.set(k, v); return c; };
  const tid = (n) => n.id;
  const base = { kind: "audio", name: "c", blob: sha("x"), gainDb: 0, ct: 1, deleted: null };
  clip("ok1", { ...base, span: { t: tid(bad), s: 100.5, o: 0, n: 1000 }, fades: [10, 20, 2, "lin"], warp: [true, "future", 99, false] });
  clip("ok2", { ...base, ct: 2, span: { t: tid(bad), s: 0, o: 5, n: 48000 }, fades: [10, 20, 0.5, "eqp"], warp: [true, "beats", 1, true], wb: 5, gp: [[0, 0], [10, 99]], xf: -1, color: 12, xs: "bad", spot: 1, tf: [1, 2, "hash"], ch: 1.5 });
  clip("ok3", { ...base, ct: 3, span: { t: tid(bad), s: 0, o: 0, n: 48000 }, warp: [true, "repitch", 0, false], wb: 100, gp: [[50, 3], [10, -2]], "wm:100": 1, "wm:50": 2, "wm:abc": 1, "wm:-5": 1, "wm:1.5": 1, "wm:200": 3, "wm:0": 0.5, color: 5, xs: "lin", lg: "ok1", mute: true,
    pv: { ob: "o", on: 2, steps: [] }, offers: [{ id: "x", name: "X", by: "b", at: 1 }], offerOn: "nope", extra: [1] });
  clip("bad1", { ...base, span: { t: tid(bad), s: 0, o: 0, n: 0 } });
  clip("bad2", { ...base, span: { t: tid(bad), s: 0, o: -1, n: 5 } });
  clip("bad3", { ...base, span: "nope" });
  clip("del", { ...base, span: { t: tid(bad), s: 0, o: 0, n: 5 }, deleted: { by: "a", at: 1 } });
  clip("midi1", { ...base, ct: 4, span: { t: tid(bad), s: 0, o: 0, n: 48000 }, midi: true, warp: [true, "repitch", 0, false], wb: 120, ml: [0, 0],
    "n:a": [60, 0, 480, 100], "n:b": [128, 0, 480, 100], "n:c": [60, -1, 480, 100], "n:d": [60, 0, 0, 100], "n:e": [60, 0, 5e9, 0], "n:f": [60.4, 1, 480, 200, 1, 1.5, 3.7, 1, { rp: 30, rc: 9, oc: "x", rec: [20, 70000] }],
    "n:g": ["60", 0, 480, 100], "n:h": [60, 0, 480], "n:i": [61, 0, 480, 100, 0, 0.456, -2, 0, { rp: 1 }], "cc:pb": [[5, 2], [1, -1], [-3, 0], "x"], "cc:200": [[0, 0]], "cc:7": [], alias: "grp", nl: 1 });
  clip("midi2", { ...base, ct: 5, span: { t: tid(bad), s: 0, o: 0, n: 48000 }, midi: true, "n:z": [10, 0, 100, 50], alias: "grp", ml: [100, 200] });
  clip("midi3", { ...base, ct: 5, span: { t: tid(bad), s: 0, o: 0, n: 48000 }, midi: true, alias: "grp" });
  clip("sess1", { kind: "session", span: { t: tid(bad), sc: "s1", o: 0, n: 48000 }, name: "s", blob: null, ct: 1, by: "a", loop: "x", lq: "weird", len: -5, midi: true, "n:q": [60, 0, 100, 100], ml: [1, 1] });
  clip("sess2", { kind: "session", span: { t: tid(bad), sc: "s1", o: 0, n: 48000 }, name: "s2", blob: "b", ct: 2, by: "b", deleted: null });
  clip("sess3", { kind: "session", span: { t: tid(bad), sc: "s9", o: 0, n: 48000 }, name: "orphan", ct: 3 });
  doc.getMovableList("scenes").push("s1"); doc.getMovableList("scenes").push("s1"); doc.getMovableList("scenes").push(5); doc.getMovableList("scenes").push("s2");
  doc.getMap("sceneData").set("s1", { name: "One" }); doc.getMap("sceneData").set("s2", 7);
  // Automation, tempo, markers, mix groups and the rest.
  const auto = doc.getMap("autoPts"), nid = tid(bad);
  auto.set("p1", [`${nid}/vol`, 100, 3, 1]); auto.set("p2", [`${nid}/vol`, 50, -99]); auto.set("p3", [`${nid}/pan`, 5.5, 2]); auto.set("p4", [`nope/vol`, 0, 0]); auto.set("p5", ["no-slash", 0, 0]);
  auto.set("p6", [`${nid}/vol`, 70, 0, 9]); auto.set("p7", [`${nid}/fx:a:p/x`, 1, 7]); auto.set("p8", [`${nid}/vol`, 60, 0, 0]); auto.set("p9", [`${nid}/vol`, 60, 0, 0]);
  doc.getMap("autoWr").set("w1", [`${nid}/vol`, 55, 65, ["p9"]]); doc.getMap("autoWr").set("w2", [`${nid}/vol`, 58, 62, []]); doc.getMap("autoWr").set("w3", "bad");
  const tempo = doc.getMap("tempo"); tempo.set("a", [1000, 130]); tempo.set("b", [1000, 150, 1]); tempo.set("c", [0, 100]); tempo.set("d", [2000, 5]); tempo.set("e", [3000, 90, 7]); tempo.set("f", [4000, 80, 1]);
  const sigs = doc.getMap("sigs"); sigs.set("a", [2, 3, 4]); sigs.set("b", [2, 5, 8]); sigs.set("c", [0, 3, 4]); sigs.set("d", [4, 3, 3]); sigs.set("e", [6, 33, 4]);
  const mk = doc.getMap("markers"); mk.set("m1", { tick: 960, name: "ok", lock: true, color: 2, other: 1 }); mk.set("m2", { tick: "x" }); mk.set("m3", { tick: -50, name: "neg" });
  const mx = doc.getMap("mixGroups"); mx.set("g1", { name: "ok", color: 2, on: false }); mx.set("g2", { deleted: true }); mx.set("g3", 5); mx.set("g4", { name: 5, color: "x" });
  doc.getMap("files").set("h1", { name: "x", frames: -1, folder: null, by: "a", at: 1 }); doc.getMap("files").set("h2", { name: "y", frames: 1, folder: null, by: "a", at: 1, stamp: 999999 });
  await write("hostile", 8, s);
}

// ---------- 9. the first .togeda files (2026-11-08): a bare song snapshot with no zip ----------
{
  const s = newSong(90), m = s.model;
  const a = m.addTrack("Old", 1);
  m.addClip({ track: a, tick: 0, blob: sha("old"), frames: 96000, name: "Old clip" });
  writeFileSync(join(out, "bare.togeda"), s.doc.export({ mode: "snapshot" }));
  console.log("wrote bare.togeda");
}

await lib.close();
process.exit(0);

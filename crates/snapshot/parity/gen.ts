// Parity generator (crates/snapshot): builds small projects with the page's own Model, writes the ESN1 bytes
// Engine.fill makes for each (the way the headless `togeda` does: an Engine with no audio, only its writer), and the
// same project's `SnapshotInput` as JSON for the Rust port. `node run.mjs` bundles and runs this.
//
// The extractor below is the thin part: it reads values off the Model (tracks, clips, tempo map, lanes) and does no
// engine work of its own. All of fill's arithmetic (frames, fades, crossfades, gain lines, notes, solo) is the
// code under test on each side.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { LoroDoc } from "loro-crdt";
import { Model, isWarped, instrumentOf, playedIn, type Clip, type Track } from "../../../web/src/arrange/model";
import { dbToGain, Engine } from "../../../web/src/arrange/engine";
import { SnapshotWriter } from "../../../web/src/arrange/snapshot";
import { ccEvents } from "../../../web/src/arrange/ccLanes";
import { Warps } from "../../../web/src/arrange/warp";

const RATE = 48000;
const OUT = process.argv[2];
mkdirSync(OUT, { recursive: true });

/** The empty project as the relay and the window make one (localProjects.ts startSong; headless genesis). */
function project(): { doc: LoroDoc; m: Model } {
  const doc = new LoroDoc();
  const meta = doc.getMap("meta");
  meta.set("schema", 1); meta.set("ppq", 960); meta.set("rate", RATE); meta.set("bpm", 120); meta.set("sig", [4, 4]);
  const tree = doc.getTree("structure");
  const master = tree.createNode();
  master.data.set("kind", "master"); master.data.set("name", "Master");
  meta.set("masterId", master.id);
  const track = tree.createNode();
  track.data.set("kind", "audio"); track.data.set("name", "Audio 1"); track.data.set("color", 0);
  track.data.set("volumeDb", 0); track.data.set("pan", 0); track.data.set("mute", false);
  doc.setNextCommitOrigin("sys:genesis");
  doc.commit();
  meta.set("name", "parity");
  doc.commit();
  return { doc, m: new Model(doc as never, "agent") };
}

type Gap = string;
type Scenario = { name: string; doc?: boolean; build: (m: Model) => { files: Record<string, number>; solo?: string[]; gaps?: Gap[] } };

const sec = (s: number) => Math.round(s * RATE);
const T = (beats: number) => Math.round(beats * 960);

// ---------- the bytes, as togeda.ts's snapshot() makes them ----------
function tsBytes(m: Model, frames: Map<string, number>, solo: string[]): { bytes: Uint8Array; renders: unknown[] } {
  const warps = new Warps();
  const ids = new Map<string, number>();
  const eng = Object.create(Engine.prototype) as Record<string, unknown>;
  Object.assign(eng, {
    writer: new SnapshotWriter(), warps, trackIndex: new Map(), returnIndex: new Map(), pagedIds: new Set(), exportSpans: [], diskSpans: [], noteSeed: 1,
    source: (_media: unknown, key: string | null) => {
      if (!key || (!key.startsWith("warp:") && !frames.get(key))) return -1;
      if (!ids.has(key)) ids.set(key, ids.size);
      return ids.get(key)!;
    },
    release: () => {},
  });
  const media = { get: (h: string) => (frames.has(h) ? { frames: frames.get(h)!, version: 1 } : undefined), keep: () => {}, dropRender: () => {} };
  const fill = (Engine.prototype as unknown as { fill: (...a: unknown[]) => SnapshotWriter }).fill;
  const w = m.reading(() => fill.call(eng, m, media, { solo: new Set(solo), audition: null }, (t: Track) => dbToGain(t.volumeDb), new Map()));
  w.master(dbToGain(m.master().volumeDb));
  // The renders the snapshot names, in source order (engine.ts sendSong).
  const renders = [...ids.keys()].filter((k) => k.startsWith("warp:")).map((k) => warps.renderSpec(media as never, k));
  return { bytes: w.bytes().slice(), renders };
}

// ---------- the Model's values as the Rust crate's SnapshotInput ----------
function extract(m: Model, frames: Map<string, number>, solo: string[]) {
  const tracks = m.tracks(), returns = m.returns();
  const trackIn = (t: Track, ret: boolean) => ({
    id: t.id, ret, vca: !!t.vca, off: !!t.off, mute: !!t.mute, safe: !!t.safe, vca_of: t.vcaOf ?? null, pan: t.pan, volume_db: t.volumeDb,
    sends: Object.entries(t.sends).map(([r, s]) => [r, s[0], !!s[1]]),
    instrument: !!instrumentOf(t),
    quiet_pitches: (() => { const q = m.quietPads(t.id); return q ? Array.from({ length: 128 }, (_, p) => p).filter((p) => q(p)) : []; })(),
  });
  const fpt = m.midiFramesPerTick(), rate = m.rate();
  const autos: { node: string; target: string; pts: [number, number][] }[] = [];
  const mainId = m.masterId();
  for (const id of [...tracks, ...returns].map((t) => t.id).concat(mainId ? [mainId] : []))
    for (const target of ["vol", "pan"]) {
      const l = m.autoPlays(id, target as never);
      if (l?.pts.length) autos.push({ node: id, target, pts: l.pts.map((p) => [p.tick, p.v]) });
    }
  const map = m.tempoMap();
  const clips = m.clips().map((c: Clip) => {
    const midi = !!c.notes;
    const out: Record<string, unknown> = {
      id: c.id, span: c.span, lane: c.lane ?? null, mute: !!c.mute, midi, blob: c.blob, ch: c.ch, gain_db: c.gainDb, fades: c.fades,
      ct: c.ct, gp: c.gp, xf: c.xf, xs: c.xs ?? null, frame: m.clipFrame(c),
      warp: c.warp ?? null, wb: c.wb ?? null, wm: (c.wm ?? []).map((w) => [w.f, w.b]),
    };
    if (midi) {
      const o = c.span.o / fpt, len = m.lengthTicks(c), a = o, b = Math.min(o + c.span.n / fpt, o + len);
      out.length_ticks = len;
      out.notes = playedIn(c, a, b).map((n) => ({ id: n.id, p: n.p, t: n.t, d: n.d, v: n.v, c: n.c ?? null, r: n.r ?? null, off: !!n.off }));
      out.cc = c.cc ? ccEvents(c, a, b, (0.002 * rate) / fpt).map((x) => ({ t: x.t, st: x.st, d1: x.d1, d2: x.d2 })) : [];
    }
    return out;
  });
  return {
    rate, bpm: m.bpm(), tempo: map.points.map((p) => ({ id: p.id, tick: p.tick, bpm: p.bpm, ramp: p.ramp })),
    tracks: tracks.map((t) => trackIn(t, false)), returns: returns.map((t) => trackIn(t, true)), main_id: mainId,
    routes: [...m.routes(tracks, returns)].map(([id, r]) => [id, r.to]), autos, clips,
    files: Object.fromEntries(frames), solo, master_db: m.master().volumeDb, until: null, note_seed: 1,
    comps: tracks.filter((t) => t.lanes.length).flatMap((t) => m.compPieces(t, m.clips()).map((p) => ({ track: t.id, clip: p.clip.id, s: p.s, e: p.e }))),
  };
}

// ---------- the projects ----------
const scenarios: Scenario[] = [
  {
    // Audio clips: fades (equal power, bent, none), clip gain, a gain line shared by two clips of one file, a crossfade
    // between two cuts of one recording, an offset into the file, a clip past the file's end.
    name: "audio-fades-gain",
    doc: true,
    build: (m) => {
      const t = m.tracks()[0].id, b = m.addTrack("Bass"), c = m.addTrack("Keys");
      m.addFile("aaa", "drums.wav", sec(10)); m.addFile("bbb", "bass.wav", sec(12)); m.addFile("ccc", "keys.wav", sec(8));
      const k1 = m.addClip({ track: t, tick: 0, blob: "aaa", frames: sec(4), name: "k1" });
      const k2 = m.addClip({ track: t, tick: T(8), blob: "aaa", frames: sec(2), name: "k2", offset: sec(3) });
      m.setClip(k1, { gainDb: -3.5, fades: [2400, 4800, "eqp", "lin"] });
      m.setClip(k2, { gainDb: 2, fades: [100, 0, 0.5, -0.25], gp: [[sec(3), -6], [sec(4), 0]] });
      const b1 = m.addClip({ track: b, tick: T(0), blob: "bbb", frames: sec(4), name: "b1" });
      const b2 = m.addClip({ track: b, tick: T(8), blob: "bbb", frames: sec(4), name: "b2", offset: sec(4) }); // 4 s at 120 BPM = 8 beats: touching
      m.setFades([{ id: b2, fades: [960, 0, "eqp", "lin"], xf: 480 }]);
      m.setClip(b1, { gp: [[0, -12], [sec(2), 0], [sec(4), -3]] });
      const b3 = m.addClip({ track: b, tick: T(32), blob: "bbb", frames: sec(4), name: "b3" });
      m.setClip(b3, { gp: [[0, -12], [sec(2), 0], [sec(4), -3]] }); // same gain line, other place: its own record
      const b4 = m.addClip({ track: c, tick: T(0), blob: "bbb", frames: sec(4), name: "b4" });
      m.setClip(b4, { gp: [[0, -12], [sec(2), 0], [sec(4), -3]] }); // the same file, place and line as b1: one shared gain line
      m.addClip({ track: c, tick: T(2), blob: "ccc", frames: sec(20), name: "long" }); // longer than the file
      m.addClip({ track: c, tick: T(40), blob: "zzz", frames: sec(1), name: "missing" }); // a file not in the project
      m.setTrack(b, { volumeDb: -6, pan: -0.5 }); m.setTrack(c, { pan: 0.75, mute: true });
      return { files: { aaa: sec(10), bbb: sec(12), ccc: sec(8) } };
    },
  },
  {
    // Sends, returns, Audio To, Main's volume.
    name: "sends-returns",
    doc: true,
    build: (m) => {
      const a = m.tracks()[0].id, b = m.addTrack("B"), c = m.addTrack("C");
      const r1 = m.addReturn("Reverb")!, r2 = m.addReturn("Delay")!;
      m.setSend(a, r1, -6, false); m.setSend(a, r2, -12.3, true); m.setSend(b, r2, 0, false); m.setSend(c, r1, -80, false);
      m.setAudioTo(b, r1); m.setAudioTo(c, a);
      m.setTrack(r1, { volumeDb: -2, pan: 0.1 }); m.setTrack(r2, { mute: true });
      m.setMasterVolume(-1.5);
      m.addFile("aaa", "a.wav", sec(5));
      m.addClip({ track: a, tick: 0, blob: "aaa", frames: sec(5), name: "a" });
      m.addClip({ track: b, tick: T(4), blob: "aaa", frames: sec(2), name: "b" });
      return { files: { aaa: sec(5) } };
    },
  },
  {
    // MIDI: test-tone notes, chance and velocity range rolls, an offset into the clip, a loop.
    name: "midi-notes",
    doc: true,
    build: (m) => {
      const t = m.addMidiTrack("Lead");
      const id = m.addMidiClip({ track: t, tick: T(4), ticks: T(8), name: "riff", notes: [
        { p: 60, t: 0, d: 480, v: 100 }, { p: 64, t: 480, d: 480, v: 90 }, { p: 67, t: 960, d: 960, v: 127 },
        { p: 72, t: 2000, d: 100, v: 64 }, { p: 48, t: 3000, d: 480, v: 80 },
      ] })!;
      m.editNotes(id, { put: [{ p: 55, t: 1920, d: 240, v: 70, c: 0.5 }, { p: 57, t: 2400, d: 240, v: 70, r: 30 }, { p: 59, t: 2880, d: 240, v: 70, c: 0.9, r: 20 }, { p: 62, t: 3500, d: 100, v: 70 }] });
      const ids = m.addMidiClip({ track: t, tick: T(20), ticks: T(2), name: "short", notes: [{ p: 70, t: 0, d: 4000, v: 100 }] })!;
      return { files: {}, gaps: [] };
    },
  },
  {
    // Tempo map: a step, a ramp and a later step; clips, notes and automation placed across them.
    name: "tempo-map",
    doc: true,
    build: (m) => {
      const a = m.tracks()[0].id, t = m.addMidiTrack("Notes");
      m.addFile("aaa", "a.wav", sec(30));
      m.editTempo([{ tick: T(16), bpm: 90 }, { tick: T(32), bpm: 140, ramp: true }, { tick: T(48), bpm: 100 }]);
      m.addClip({ track: a, tick: 0, blob: "aaa", frames: sec(6), name: "a" });
      m.addClip({ track: a, tick: T(20), blob: "aaa", frames: sec(6), name: "b", offset: sec(1) });
      m.addClip({ track: a, tick: T(36), blob: "aaa", frames: sec(6), name: "c" });
      m.addClip({ track: a, tick: T(50), blob: "aaa", frames: sec(6), name: "d" });
      m.addMidiClip({ track: t, tick: T(30), ticks: T(8), notes: [{ p: 60, t: 0, d: 960, v: 100 }, { p: 62, t: 1920, d: 960, v: 100 }, { p: 64, t: 3840, d: 960, v: 100 }, { p: 65, t: 6000, d: 960, v: 100 }] });
      m.editAuto(a, "vol", { put: [{ tick: 0, v: 0 }, { tick: T(20), v: -12 }, { tick: T(40), v: 3 }] });
      return { files: { aaa: sec(30) } };
    },
  },
  {
    // Automation: volume and pan lanes on a track, a return and Main; a VCA's lane.
    name: "automation",
    doc: true,
    build: (m) => {
      const a = m.tracks()[0].id, b = m.addTrack("B"), r = m.addReturn("R")!;
      const v = m.addVca([a], "VCA")!;
      m.editAuto(a, "vol", { put: [{ tick: 0, v: -60 }, { tick: 1000, v: -20 }, { tick: 5000, v: 0 }, { tick: 9000, v: 6 }] });
      m.editAuto(a, "pan", { put: [{ tick: 0, v: -1 }, { tick: 4000, v: 1 }] });
      m.editAuto(b, "pan", { put: [{ tick: 500, v: 0.25 }] });
      m.editAuto(r, "vol", { put: [{ tick: 100, v: -3 }, { tick: 900, v: -9 }] });
      m.editAuto(v, "vol", { put: [{ tick: 0, v: 0 }, { tick: 2000, v: -10 }] });
      m.editAuto(m.masterId()!, "vol", { put: [{ tick: 0, v: -1 }, { tick: 20000, v: -4 }] });
      m.setAutoRead(b, "pan", false);
      m.setSend(a, r, -6, false);
      m.addFile("aaa", "a.wav", sec(5)); m.addClip({ track: a, tick: 0, blob: "aaa", frames: sec(5), name: "a" });
      return { files: { aaa: sec(5) } };
    },
  },
  {
    // Groups, VCA, mute/solo, Solo Safe, an inactive track.
    name: "groups-vca-solo",
    doc: true,
    build: (m) => {
      const a = m.tracks()[0].id, b = m.addTrack("B"), c = m.addTrack("C"), d = m.addTrack("D"), e = m.addTrack("E");
      const r = m.addReturn("R")!, r2 = m.addReturn("R2")!;
      const g = m.groupTracks([b, c], "Grp")!;
      const v = m.addVca([a, d], "VCA")!;
      m.setTrack(v, { volumeDb: -4, mute: false }); m.setTrack(g, { volumeDb: -2 });
      m.setSoloSafe([e, r2], true); m.setInactive([d], true);
      m.setAudioTo(e, r);
      m.addFile("aaa", "a.wav", sec(4));
      for (const t of [a, b, c, d, e]) m.addClip({ track: t, tick: 0, blob: "aaa", frames: sec(4), name: "x" });
      return { files: { aaa: sec(4) }, solo: [a, r] };
    },
  },
  {
    // An export-style project: Main at -6 dB with a lane on it, a track routed to a return, clips with gain and fades.
    name: "main-minus-6",
    doc: true,
    build: (m) => {
      const a = m.tracks()[0].id, b = m.addTrack("B"), r = m.addReturn("R")!;
      m.addFile("aaa", "a.wav", sec(6)); m.addFile("bbb", "b.wav", sec(3));
      const c1 = m.addClip({ track: a, tick: 0, blob: "aaa", frames: sec(6), name: "a" });
      m.setClip(c1, { gainDb: -3, fades: [1200, 2400, "eqp", "lin"] });
      m.addClip({ track: b, tick: T(2), blob: "bbb", frames: sec(3), name: "b" });
      m.setSend(b, r, -9, true); m.setTrack(b, { volumeDb: -2 });
      m.setMasterVolume(-6);
      m.editAuto(m.masterId()!, "vol", { put: [{ tick: 0, v: -6 }, { tick: T(8), v: -9 }] });
      return { files: { aaa: sec(6), bbb: sec(3) } };
    },
  },
  {
    // Takes: three lanes, ranges copied to the track over the first lane, a fade on a take, a track clip a copy kept
    // (Copy to Main replaced it), a muted take, a section marker cutting the pieces, takes across a tempo step.
    name: "takes-comp",
    doc: true, // the song too (<name>.loro), so the Rust reader's own comp is checked against this one
    build: (m) => {
      const a = m.tracks()[0].id, b = m.addTrack("Vox");
      m.addFile("aaa", "t1.wav", sec(20)); m.addFile("bbb", "t2.wav", sec(20)); m.addFile("ccc", "t3.wav", sec(20));
      const l1 = m.addLane(a, { name: "Take 1", by: "", src: "" }), l2 = m.addLane(a, { name: "Take 2", by: "", src: "" }), l3 = m.addLane(a, { name: "Take 3", by: "", src: "" });
      const t1 = m.addClip({ track: a, tick: T(4), blob: "aaa", frames: sec(16), name: "Take 1", lane: l1 });
      m.addClip({ track: a, tick: T(4), blob: "bbb", frames: sec(16), name: "Take 2", lane: l2, offset: sec(1) });
      const t3 = m.addClip({ track: a, tick: T(6), blob: "ccc", frames: sec(8), name: "Take 3", lane: l3 });
      m.setClip(t1, { fades: [2400, 4800, "eqp", "lin"], gainDb: -2 });
      m.setClip(t3, { gp: [[0, -6], [sec(4), 0]] });
      m.addMarker(T(12), "Chorus");
      m.copyToMain(a, T(8), T(14), l2);
      m.copyToMain(a, T(10), T(11), l3);
      m.copyToMain(a, T(20), T(22), "");
      const k1 = m.addLane(b, { name: "Take 1", by: "", src: "" }), k2 = m.addLane(b, { name: "Take 2", by: "", src: "" });
      m.addClip({ track: b, tick: T(0), blob: "aaa", frames: sec(6), name: "v1", lane: k1 });
      const v2 = m.addClip({ track: b, tick: T(2), blob: "bbb", frames: sec(6), name: "v2", lane: k2 });
      m.setClip(v2, { mute: true });
      m.copyToMain(b, T(3), T(5), k2);
      m.editTempo([{ tick: T(16), bpm: 90 }]);
      return { files: { aaa: sec(20), bbb: sec(20), ccc: sec(20) } };
    },
  },
  {
    // Warped clips play their renders: Beats at another Seg. BPM, Complex with markers and a transpose, Re-Pitch, one
    // at the song's tempo (its source as it is), fades and a gain line measured in the render, a comp piece of a
    // warped take, and one under a ramp (a render through the tempo map).
    name: "warp",
    doc: true,
    build: (m) => {
      const a = m.tracks()[0].id, b = m.addTrack("B"), c = m.addTrack("C");
      m.addFile("aaa", "loop.wav", sec(4)); m.addFile("bbb", "song.wav", sec(30)); m.addFile("ccc", "plain.wav", sec(4));
      const w1 = m.addClip({ track: a, tick: 0, blob: "aaa", frames: sec(4), name: "beats" });
      m.setWarp(w1, { on: true, mode: "beats", transpose: 0, formants: false } as never, 100);
      m.setClip(w1, { fades: [2400, 4800, "eqp", "lin"], gp: [[0, -6], [sec(2), 0]] });
      const w2 = m.addClip({ track: a, tick: T(16), blob: "bbb", frames: sec(12), name: "complex", offset: sec(2) });
      m.setWarp(w2, { on: true, mode: "complex", transpose: 3, formants: true } as never, 96);
      m.setWarpMarkers(w2, [{ f: sec(4), b: 3 }, { f: sec(9), b: 11.5 }]);
      const w3 = m.addClip({ track: b, tick: T(4), blob: "aaa", frames: sec(4), name: "repitch" });
      m.setWarp(w3, { on: true, mode: "repitch", transpose: 5, formants: true } as never, 110);
      const w4 = m.addClip({ track: b, tick: T(24), blob: "ccc", frames: sec(4), name: "same tempo" });
      m.setWarp(w4, { on: true, mode: "complex", transpose: 0, formants: false } as never, 120);
      const l1 = m.addLane(c, { name: "Take 1", by: "", src: "" }), l2 = m.addLane(c, { name: "Take 2", by: "", src: "" });
      const t1 = m.addClip({ track: c, tick: 0, blob: "bbb", frames: sec(8), name: "Take 1", lane: l1 });
      m.setWarp(t1, { on: true, mode: "complex", transpose: 0, formants: false } as never, 90);
      m.addClip({ track: c, tick: 0, blob: "ccc", frames: sec(4), name: "Take 2", lane: l2 });
      m.copyToMain(c, T(2), T(6), l2);
      m.editTempo([{ tick: T(40), bpm: 140, ramp: true }, { tick: T(56), bpm: 100 }]);
      const w5 = m.addClip({ track: b, tick: T(36), blob: "bbb", frames: sec(10), name: "ramp" });
      m.setWarp(w5, { on: true, mode: "complex", transpose: 0, formants: false } as never, 120);
      return { files: { aaa: sec(4), bbb: sec(30), ccc: sec(4) } };
    },
  },
];

const summary: Record<string, unknown> = {};
for (const s of scenarios) {
  const { doc, m } = project();
  const made = s.build(m);
  if (s.doc) writeFileSync(join(OUT, `${s.name}.loro`), doc.export({ mode: "snapshot" }));
  const frames = new Map(Object.entries(made.files));
  const { bytes, renders } = tsBytes(m, frames, made.solo ?? []);
  writeFileSync(join(OUT, `${s.name}.bin`), bytes);
  if (renders.length) writeFileSync(join(OUT, `${s.name}.renders.json`), JSON.stringify(renders, null, 1));
  writeFileSync(join(OUT, `${s.name}.json`), JSON.stringify(extract(m, frames, made.solo ?? []), null, 1));
  summary[s.name] = { bytes: bytes.length, gaps: made.gaps ?? [] };
}
writeFileSync(join(OUT, "index.json"), JSON.stringify(summary, null, 1));
console.log(JSON.stringify(summary));

// MIDI clips in Session View slots and scenes onto the timeline (Leo
// 2026-11-28, scenes in the arrangement): a MIDI track's slots hold MIDI
// clips (notes in the clip, as on the timeline), audio and MIDI stay apart,
// copies keep their notes, Make Scenes from Sections takes MIDI tracks, a
// launch carries the notes to the engine, and a clip or a scene dragged onto
// the timeline becomes arrangement clips that sound the same.
// Usage: node web/scripts/session-midi-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const mods = ["peer", "warpmap", "values", "timecode", "tempomap", "ccLanes", "model", "session", "launcher"];
const tmps = [];
const relink = (c) => mods.reduce((c, m) => c.replace(new RegExp(`"\\./${m}"`, "g"), `"./.session-midi-${m}.mjs"`), c.replace(/"loro-crdt\/web"/g, '"loro-crdt"'));
for (const name of mods) {
  const src = readFileSync(new URL(`../src/arrange/${name}.ts`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, `${name}.ts`, { loader: "ts", format: "esm" });
  const tmp = new URL(`./.session-midi-${name}.mjs`, import.meta.url);
  writeFileSync(tmp, relink(code));
  tmps.push(tmp);
}
const imp = (m) => import(tmps[mods.indexOf(m)].href);
const { Model, PPQ } = await imp("model");
const { Session, SESSION_DRAG } = await imp("session");
const { Launcher } = await imp("launcher");
const { LoroDoc } = await import("loro-crdt");
const cleanup = () => { for (const t of tmps) rmSync(t, { force: true }); };

let failed = 0;
const ok = (name, cond, detail = "") => { if (!cond) failed++; console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`); };

try {
  const doc = new LoroDoc();
  const meta = doc.getMap("meta");
  meta.set("schema", 1); meta.set("ppq", 960); meta.set("rate", 48000); meta.set("bpm", 120); meta.set("sig", [4, 4]);
  const master = doc.getTree("structure").createNode();
  master.data.set("kind", "master"); master.data.set("name", "Master");
  meta.set("masterId", master.id);
  doc.commit();
  const m = new Model(doc, "a"), s = new Session(m, "a");
  const bar = 4 * PPQ;
  const keys = m.addMidiTrack("Keys"), bass = m.addMidiTrack("Bass"), audio = m.addTrack("Audio 1");
  const sc1 = s.addScene("Verse A"), sc2 = s.addScene("Verse B");
  const notes = [{ p: 60, t: 0, d: PPQ, v: 100 }, { p: 64, t: PPQ, d: PPQ, v: 90 }, { p: 67, t: 2 * PPQ, d: 2 * PPQ, v: 80, c: 0.5 }];

  const id = s.addMidiClip({ track: keys, scene: sc1, ticks: 2 * bar, name: "Chords A", notes });
  ok("a MIDI clip goes in a MIDI track's slot", !!id && s.at(keys, sc1)?.id === id);
  const c = s.at(keys, sc1);
  ok("its notes read back, chance kept", c.notes?.length === 3 && c.notes[2].c === 0.5 && c.notes[1].p === 64, JSON.stringify(c.notes));
  ok("its loop is its length in whole bars", c.len === 2 * bar, String(c.len));
  ok("its source is the steady MIDI source (warp on, 120)", c.warp?.on === true && c.wb === 120 && Math.round(m.srcToTicks(c, c.n)) === 2 * bar);
  ok("no MIDI clip on an audio track", s.addMidiClip({ track: audio, scene: sc1, ticks: bar, notes }) === null && !s.at(audio, sc1));
  s.addClip({ track: keys, scene: sc2, blob: "f".repeat(64), frames: 48000, name: "Audio" });
  ok("no audio clip on a MIDI track", !s.at(keys, sc2));

  ok("a MIDI clip doesn't move to an audio track", s.place(id, audio, sc2, false) === null && s.at(keys, sc1)?.id === id);
  const copy = s.place(id, bass, sc2, true);
  const cc = s.at(bass, sc2);
  ok("a copy to another MIDI track keeps the notes", !!copy && cc?.notes?.length === 3 && cc.len === c.len && cc.id !== id);
  const moved = s.place(copy, keys, sc2, false);
  ok("a move to another MIDI slot", moved === copy && s.at(keys, sc2)?.id === copy && !s.at(bass, sc2));

  // A launch carries the notes to the engine's pieces.
  const L = new Launcher(), lc = s.clips().find((x) => x.id === id);
  L.launch(keys, { id, blob: null, o: lc.o, n: lc.n, ch: null, gainDb: 0, len: m.ticksToFrames(lc.len), loop: true, out: m.ticksToFrames(lc.len),
    srcAt: (into) => lc.o + m.ticksToSrc(lc, m.framesToTicks(into), lc.o), warp: lc.warp, wb: lc.wb, wm: lc.wm, notes: lc.notes }, 0);
  const ps = L.pieces(0);
  ok("launched MIDI pieces carry the notes, one per loop pass", ps.length > 3 && ps.every((p) => p.notes?.length === 3) && ps[1].start === m.ticksToFrames(2 * bar), `${ps.length} ${ps[1]?.start}`);
  ok("and the MIDI track goes off the arrangement", L.overridden(keys));

  // Onto the timeline.
  const made = s.toArrangement([{ id }], 8 * bar);
  const a = m.clipById(made[0]);
  ok("a cell dragged to the timeline: a MIDI clip at the drop's bar, one loop long", made.length === 1 && a?.span.t === keys && a.span.s === 8 * bar && Math.round(m.lengthTicks(a)) === 2 * bar, JSON.stringify(a?.span));
  ok("with the same notes", a?.notes?.length === 3 && a.notes.map((n) => `${n.p}@${n.t}`).join() === "60@0,64@960,67@1920" && a.notes[2].c === 0.5);
  const onAudio = s.toArrangement([{ id, track: audio }], 0);
  ok("a MIDI cell dropped on an audio track lands on its own track", onAudio.length === 1 && m.clipById(onAudio[0]).span.t === keys);
  s.addMidiClip({ track: bass, scene: sc1, ticks: bar, name: "Bass A", notes: [{ p: 36, t: 0, d: PPQ / 2, v: 110 }], len: bar });
  const scene = s.toArrangement(s.sceneClips(sc1).map((x) => ({ id: x.id })), 16 * bar);
  ok("a scene dragged to the timeline: each clip on its own track", scene.length === 2 && scene.map((x) => m.clipById(x).span.t).sort().join() === [keys, bass].sort().join());
  ok("each one loop long", Math.round(m.lengthTicks(m.clipById(scene.find((x) => m.clipById(x).span.t === bass)))) === bar);
  // Over what was there: the drop replaces it, as Paste does.
  const before = m.clips().filter((x) => x.span.t === keys && x.span.s < 18 * bar && x.span.s + m.lengthTicks(x) > 16 * bar).length;
  s.toArrangement([{ id }], 16 * bar);
  const after = m.clips().filter((x) => x.span.t === keys && x.span.s < 18 * bar && x.span.s + m.lengthTicks(x) > 16 * bar).length;
  ok("a drop clears what lay under it", before === 1 && after === 1, `${before} ${after}`);

  // A looped clip in the arrangement becomes a scene with the notes heard.
  const loopClip = m.addMidiClip({ track: bass, tick: 32 * bar, ticks: 4 * bar, name: "Loop", notes: [{ p: 40, t: 0, d: PPQ, v: 100 }] });
  m.setMidiLoop?.(loopClip, [0, bar]);
  const n0 = s.scenes().length;
  const madeScenes = s.fromSections();
  const whole = s.scenes()[n0];
  const fromKeys = whole && s.at(keys, whole.id), fromBass = whole && s.at(bass, whole.id);
  ok("Make Scenes from Sections takes MIDI tracks", madeScenes >= 1 && !!fromKeys?.notes && !!fromBass?.notes, `${madeScenes}`);
  ok("its notes sit where they play in the section", fromKeys?.notes?.some((n) => n.t === 8 * bar && n.p === 60), JSON.stringify(fromKeys?.notes?.slice(0, 3)));

  // Read back from a snapshot (another person opening it).
  const again = new LoroDoc(); again.import(doc.export({ mode: "snapshot" }));
  const s2 = new Session(new Model(again, "b"), "b");
  ok("a snapshot reads the MIDI slots back", s2.at(keys, sc1)?.notes?.length === 3 && s2.at(keys, sc2)?.notes?.length === 3);
  ok("drag types", SESSION_DRAG.clip.startsWith("application/") && SESSION_DRAG.scene.startsWith("application/"));
} finally { cleanup(); }
console.log(failed ? `\n${failed} failed` : "\nall passed");
process.exit(failed ? 1 : 0);

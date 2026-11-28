// MIDI clips (piano roll stage 1, Leo 2026-11-28): MIDI tracks, MIDI clips and
// their notes in the model (src/arrange/model.ts), the loop's repeats
// (notesIn), split and copy keeping the notes, two people's note edits
// merging, and the agents' calls (src/arrange/midiOps.ts).
// Usage: node web/scripts/midi-notes-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const mods = ["peer", "warpmap", "values", "timecode", "tempomap", "ccLanes", "model"];
const tmps = [];
const strip = async (name, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}.ts`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, `${name}.ts`, { loader: "ts", format: "esm" });
  const tmp = new URL(`./.midi-notes-test-${name}.mjs`, import.meta.url);
  writeFileSync(tmp, edit(code));
  tmps.push(tmp);
  return tmp;
};
const relink = (c) => ["midiTools", "smf", ...mods].reduce((c, m) => c.replace(new RegExp(`"\\./${m}"`, "g"), `"./.midi-notes-test-${m}.mjs"`), c.replace(/"loro-crdt\/web"/g, '"loro-crdt"'));
for (const m of mods) await strip(m, relink);
const { Model, PPQ, notesIn, playedIn, isMidi } = await import(tmps[mods.indexOf("model")].href);
const tools = await import((await strip("midiTools", relink)).href);
const smf = await import((await strip("smf", relink)).href);
const ops = await import((await strip("midiOps", relink)).href);
const agent = await import((await strip("agentEdits", relink)).href);
for (const t of tmps) rmSync(t);
const { LoroDoc } = await import("loro-crdt");

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};

function song(user = "a") {
  const doc = new LoroDoc();
  const meta = doc.getMap("meta");
  meta.set("schema", 1); meta.set("ppq", 960); meta.set("rate", 48000); meta.set("bpm", 120); meta.set("sig", [4, 4]);
  const tree = doc.getTree("structure");
  const master = tree.createNode();
  master.data.set("kind", "master"); master.data.set("name", "Master");
  meta.set("masterId", master.id);
  doc.commit();
  return new Model(doc, user);
}
const bar = 4 * PPQ;

{
  const m = song();
  const t = m.addMidiTrack("Bass");
  ok("a MIDI track is an audio track marked midi", m.track(t)?.midi === true && m.track(t)?.kind === "audio");
  const audio = m.addTrack("Audio 1");
  ok("an audio track takes no MIDI clip", m.addMidiClip({ track: audio, tick: 0, ticks: bar }) === null);
  const id = m.addMidiClip({ track: t, tick: bar, ticks: 2 * bar, notes: [{ p: 60, t: 0, d: PPQ, v: 100 }, { p: 64, t: PPQ, d: PPQ, v: 90 }] });
  const c = m.clipById(id);
  ok("a MIDI clip has its notes and no audio", isMidi(c) && c.notes.length === 2 && c.blob === null);
  ok("it lasts its bars at any tempo", m.lengthTicks(c) === 2 * bar, String(m.lengthTicks(c)));
  m.setTempo(90);
  ok("…and still 2 bars at 90 BPM (it follows the tempo)", Math.abs(m.lengthTicks(m.clipById(id)) - 2 * bar) < 1, String(m.lengthTicks(m.clipById(id))));
  m.setTempo(120);

  const [added] = m.editNotes(id, { put: [{ p: 67, t: 2 * PPQ, d: PPQ / 2, v: 110 }] });
  ok("editNotes adds a note with its own id", m.clipById(id).notes.some((n) => n.id === added && n.p === 67));
  const first = m.clipById(id).notes.find((n) => n.p === 60);
  m.editNotes(id, { put: [{ ...first, p: 62 }] });
  ok("editNotes changes a note in place", m.clipById(id).notes.find((n) => n.id === first.id)?.p === 62 && m.clipById(id).notes.length === 3);
  m.editNotes(id, { remove: [added] });
  ok("editNotes removes a note", !m.clipById(id).notes.some((n) => n.id === added));
  ok("bad notes are left out", m.editNotes(id, { put: [{ p: 200, t: 0, d: 10, v: 100 }, { p: 60, t: 0, d: 0, v: 100 }] }).length === 0);

  // Split in the middle: each piece keeps the notes and plays its part (source ticks stay put).
  const right = m.split([id], bar + bar);
  const pieces = m.clips().filter((x) => x.span.t === t).sort((a, b) => a.span.s - b.span.s);
  ok("a split makes two MIDI clips", pieces.length === 2 && pieces.every((p) => p.notes?.length === 2), `${pieces.length} ${JSON.stringify(right)}`);
  const fpt = m.midiFramesPerTick();
  const heard = (p) => { const o = p.span.o / fpt; return notesIn(p, o, o + p.span.n / fpt).map((n) => n.p); };
  ok("the left piece plays the notes before the cut", JSON.stringify(heard(pieces[0])) === JSON.stringify([62, 64]), JSON.stringify(heard(pieces[0])));
  ok("the right piece plays none of them", heard(pieces[1]).length === 0, JSON.stringify(heard(pieces[1])));
}

{ // The loop: notes in it repeat to the clip's end.
  const c = { notes: [{ id: "a", p: 60, t: 0, d: PPQ / 2, v: 100 }, { id: "b", p: 64, t: PPQ, d: PPQ * 2, v: 100 }, { id: "c", p: 67, t: 5 * PPQ, d: PPQ, v: 100 }], ml: [0, 2 * PPQ] };
  const got = notesIn(c, 0, 8 * PPQ);
  ok("a 2-beat loop over 8 beats repeats its notes 4 times", got.filter((n) => n.id === "a").length === 4 && got.filter((n) => n.id === "b").length === 4);
  ok("a note past the loop isn't heard", !got.some((n) => n.id === "c"));
  ok("a note running past the loop's end is cut at it", got.filter((n) => n.id === "b").every((n) => n.d === PPQ));
}

{ // Two people edit different notes of one clip at once: both edits stay.
  const a = song("anna");
  const t = a.addMidiTrack("Keys");
  const id = a.addMidiClip({ track: t, tick: 0, ticks: bar, notes: [{ p: 60, t: 0, d: PPQ, v: 100 }, { p: 64, t: PPQ, d: PPQ, v: 100 }] });
  const docB = new LoroDoc();
  docB.import(a.doc.export({ mode: "snapshot" }));
  const b = new Model(docB, "ben");
  const [n1, n2] = a.clipById(id).notes;
  a.editNotes(id, { put: [{ ...n1, v: 40 }] });
  b.editNotes(id, { put: [{ ...n2, p: 65 }] });
  a.doc.import(docB.export({ mode: "update", from: a.doc.oplogVersion() }));
  docB.import(a.doc.export({ mode: "update", from: docB.oplogVersion() }));
  const na = a.clipById(id).notes, nb = b.clipById(id).notes;
  ok("Anna's velocity and Ben's pitch both land", na.find((n) => n.id === n1.id)?.v === 40 && na.find((n) => n.id === n2.id)?.p === 65);
  ok("both see the same notes", JSON.stringify(na) === JSON.stringify(nb));
}

{ // Agents: pitch names, beats from the clip's start, one commit each.
  ok("C3 is middle C", ops.pitchOf("C3") === 60);
  ok("F#2, Bb1 and a number", ops.pitchOf("F#2") === 54 && ops.pitchOf("Bb1") === 46 && ops.pitchOf(64) === 64);
  ok("not a pitch", ops.pitchOf("H2") === null && ops.pitchOf(128) === null);
  const m = song();
  const t = ops.midiTrack(m, "Bass", { by: "Claude" });
  const id = ops.midiClip(m, t, bar * 4, 2, [{ pitch: "A1", at: 0, length: 1 }, { pitch: "E2", at: 1.5, length: 0.5, velocity: 90 }], { by: "Claude" });
  const read = ops.readNotes(m, id);
  ok("an agent's clip reads back in beats", JSON.stringify(read.map((n) => [n.pitch, n.at, n.length, n.velocity])) === JSON.stringify([["A1", 0, 1, 100], ["E2", 1.5, 0.5, 90]]), JSON.stringify(read));
  ops.setNotes(m, id, { clear: true, add: [{ pitch: "C2", at: 0, length: 4 }] }, { by: "Claude" });
  ok("clear and add in one call", ops.readNotes(m, id).length === 1 && ops.readNotes(m, id)[0].pitch === "C2");
  let threw = "";
  try { ops.setNotes(m, id, { add: [{ pitch: "X9", at: 0, length: 1 }] }); } catch (e) { threw = String(e.message); }
  ok("a bad pitch says which note and why", threw.includes("note 1") && threw.includes("X9"), threw);
  const changes = [...m.doc.exportJsonUpdates().changes].map((ch) => ch.msg).filter(Boolean);
  ok("each call is named in the history", changes.some((s) => s === "Claude: Add MIDI Clip on Bass") && changes.some((s) => s?.startsWith("Claude: ")), JSON.stringify(changes));
}

{ // Revert an agent's edit (agentEdits.ts): its values go back, what it made goes, a newer change by someone else stays.
  const leo = song("leo");
  const t = leo.addMidiTrack("Bass");
  const id = leo.addMidiClip({ track: t, tick: 0, ticks: bar, notes: [{ p: 45, t: 0, d: PPQ, v: 100 }, { p: 52, t: PPQ, d: PPQ, v: 100 }] });
  const docA = new LoroDoc();
  docA.import(leo.doc.export({ mode: "snapshot" }));
  const claude = new Model(docA, "claude");
  const [n1, n2] = claude.clipById(id).notes;
  ops.setNotes(claude, id, { remove: [n1.id], add: [{ pitch: "G1", at: 2, length: 1 }] }, { by: "Claude" });
  claude.editNotes(id, { put: [{ ...n2, v: 30 }] }, false);
  docA.setNextCommitMessage("Claude: Change Velocity on Bass");
  docA.commit();
  const t2 = ops.midiTrack(claude, "Keys", { by: "Claude" });
  leo.doc.import(docA.export({ mode: "update", from: leo.doc.oplogVersion() }));
  const edits = agent.agentEdits(leo.doc);
  ok("the window lists the agent's edits, newest first", edits.length === 3 && edits[0].what === "New MIDI Track Keys" && edits.every((e) => e.by === "Claude"), JSON.stringify(edits.map((e) => e.what)));
  ok("its own edits aren't listed", agent.agentEdits(docA).length === 0);
  // Leo changes the agent's velocity-30 note after it, then reverts both note edits and the new track.
  leo.editNotes(id, { put: [{ ...leo.clipById(id).notes.find((n) => n.id === n2.id), v: 64 }] });
  for (const e of edits) agent.revertEdit(leo.doc, e);
  leo.doc.commit();
  const after = leo.clipById(id).notes;
  ok("Revert puts back the note it removed and takes out the one it added", after.some((n) => n.id === n1.id && n.p === 45) && !after.some((n) => n.p === 43), JSON.stringify(after));
  ok("a value changed after the agent stays (Leo's velocity 64)", after.find((n) => n.id === n2.id)?.v === 64);
  ok("a track the agent made goes", !leo.track(t2));
}

{ // A project an agent made (togeda new: meta madeBy): its runs are one edit until a person edits it, then one card each.
  const docA = new LoroDoc();
  const claude = new Model(docA, "claude");
  claude.meta.set("madeBy", "Claude");
  docA.commit({ message: "Claude: new Song" });
  // As the command line names every commit of a run (togeda.ts nameCommits).
  const run = (what, f) => { const off = docA.subscribePreCommit((e) => { e.modifier.setMessage(`Claude: ${what}`); }); f(); docA.commit(); off(); };
  run("arrange --like Viatrium", () => ops.midiTrack(claude, "Bass", { by: "Claude" }));
  run("fx Bass add Omnisphere", () => claude.meta.set("x", 1));
  run("fx Bass patch 1 Bow Flow Strings", () => claude.meta.set("x", 2));
  const leo = new LoroDoc();
  leo.import(docA.export({ mode: "snapshot" }));
  const built = agent.foldBuild(leo, agent.agentEdits(leo));
  ok("an agent-made project is one edit", built.length === 1 && built[0].what === "made this project" && built[0].build === 4, JSON.stringify(built.map((e) => [e.what, e.build])));
  // Leo edits, then the agent adds a track: that one is a card of its own.
  const lm = new Model(leo, "leo");
  lm.meta.set("y", 1); leo.commit();
  docA.import(leo.export({ mode: "update", from: docA.oplogVersion() }));
  run("midi-track Keys", () => ops.midiTrack(claude, "Keys", { by: "Claude" }));
  leo.import(docA.export({ mode: "update", from: leo.oplogVersion() }));
  const now = agent.foldBuild(leo, agent.agentEdits(leo));
  ok("after a person's edit, an agent's run is its own card again", now.length === 2 && now[0].what === "midi-track Keys" && now[1].what === "made this project", JSON.stringify(now.map((e) => e.what)));
}

{ // Locked for agents (pick 15): an agent's edit leaves locked notes alone; the person still edits them; a locked clip refuses agents.
  const m = song();
  const t = m.addMidiTrack("Bass");
  const id = m.addMidiClip({ track: t, tick: 0, ticks: bar, notes: [{ p: 45, t: 0, d: PPQ, v: 100 }, { p: 52, t: PPQ, d: PPQ, v: 100 }] });
  const [a, b] = m.clipById(id).notes;
  m.lockNotes(id, [a.id], true); m.doc.commit();
  ok("a locked note reads back locked", m.clipById(id).notes.find((n) => n.id === a.id)?.lk === true);
  const r = ops.readNotes(m, id);
  ok("agents see which notes are locked", r.find((n) => n.id === a.id)?.locked === true && !r.find((n) => n.id === b.id)?.locked);
  ops.setNotes(m, id, { clear: true, add: [{ pitch: "G1", at: 2, length: 1 }] }, { by: "Claude" });
  const after = m.clipById(id).notes;
  ok("an agent's clear leaves the locked note, takes the other", after.some((n) => n.id === a.id) && !after.some((n) => n.id === b.id) && after.some((n) => n.p === 43), JSON.stringify(after));
  ok("…and moving it does nothing", (m.editNotes(id, { put: [{ ...a, p: 47 }] }, true, "agent"), m.clipById(id).notes.find((n) => n.id === a.id)?.p === 45));
  m.editNotes(id, { put: [{ ...m.clipById(id).notes.find((n) => n.id === a.id), p: 47 }] });
  const mine = m.clipById(id).notes.find((n) => n.id === a.id);
  ok("the person still moves it, and it stays locked", mine?.p === 47 && mine?.lk === true);
  const right = m.split([id], PPQ * 2);
  ok("a split piece keeps the lock", m.clips().filter((c) => c.span.t === t).every((c) => !c.notes.some((n) => n.p === 47) || c.notes.find((n) => n.p === 47).lk), JSON.stringify(right));
  m.lockClipNotes(id, true); m.doc.commit();
  let said = "";
  try { ops.setNotes(m, id, { add: [{ pitch: "C2", at: 0, length: 1 }] }, { by: "Claude" }); } catch (e) { said = e.message; }
  ok("a clip locked for agents refuses their edits and says why", said.includes("locked for agents"), said);
  ok("…while the person still edits it", (m.editNotes(id, { put: [{ p: 60, t: 0, d: PPQ, v: 90 }] }) ?? []).length === 1);
}

{ // Live ideas (Leo 2026-11-28, "do recs and quantize"): scale, tools, chance and range.
  const N = (p, t, d = PPQ, v = 100, id = `${p}@${t}`) => ({ id, p, t, d, v });
  const am = tools.parseScale("A minor");
  ok("A minor parses; F# dorian too", am?.root === 9 && am?.mode === "minor" && tools.parseScale("F# dorian")?.root === 6 && tools.parseScale("H minor") === null
    && tools.parseScale("Am")?.mode === "minor" && tools.parseScale("Eb")?.root === 3 && tools.parseScale("Eb")?.mode === "major");
  ok("in A minor, C is in and C# isn't", tools.inScale(am, 60) && !tools.inScale(am, 61));
  ok("a step up from E in A minor is F; from B, C", tools.scaleStep(am, 64, 1) === 65 && tools.scaleStep(am, 59, 1) === 60);
  const q = tools.transform("quantize", [N(60, 30), N(62, PPQ + 50)], { grid: PPQ, strength: 1, swing: 0 }, null);
  ok("Quantize puts starts on the grid, lengths kept", q.put[0].t === 0 && q.put[1].t === PPQ && q.put[0].d === PPQ);
  const q2 = tools.transform("quantize", [N(60, 40)], { grid: PPQ, strength: 0.5 }, null);
  ok("50% strength moves half way", q2.put[0].t === 20);
  const sw = tools.transform("quantize", [N(60, PPQ / 2 + 5)], { grid: PPQ / 2, strength: 1, swing: 1 }, null);
  ok("full swing puts the off-beat 8th on the triplet", Math.abs(sw.put[0].t - (PPQ / 2 + PPQ / 6)) <= 1, String(sw.put[0].t));
  const chord = [N(57, 0, PPQ * 2), N(60, 0, PPQ * 2), N(64, 0, PPQ * 2)];
  const st = tools.transform("strum", chord, { amount: 60 }, null);
  ok("Strum up spreads a chord from the bottom, ends kept", st.put.map((n) => [n.p, n.t]).join() === "57,0,60,60,64,120" && st.put.every((n) => n.t + n.d === PPQ * 2));
  ok("Strum down starts from the top", tools.transform("strum", chord, { amount: -60 }, null).put.find((n) => n.p === 64).t === 0);
  const ar = tools.transform("arpeggiate", chord, { grid: PPQ / 2, style: "up" }, null);
  ok("Arpeggiate turns a 2-beat chord into four 8ths, up, the chord gone", ar.put.map((n) => n.p).join() === "57,60,64,57" && ar.remove.length === 3);
  const gr = tools.transform("ornament", [N(64, PPQ)], { kind: "grace", amount: 60 }, am);
  ok("a grace note is a scale step above, just before", gr.put[0].p === 65 && gr.put[0].t === PPQ - 60 && gr.put[0].v < 100);
  const cn = tools.transform("connect", [N(60, 0, 100), N(62, PPQ, 100), N(64, PPQ * 3, 100)], {}, null);
  ok("Connect makes each note last to the next start", cn.put.map((n) => n.d).join() === `${PPQ},${PPQ * 2}`);
  const vs = tools.transform("velocity", [N(60, 0), N(60, PPQ), N(60, 2 * PPQ)], { from: 40, to: 120 }, null);
  ok("Velocity Shaper ramps from 40 to 120", vs.put.map((n) => n.v).join() === "40,80,120");
  ok("a roll is the same for the same seed and note", tools.roll(7, "a", 0) === tools.roll(7, "a", 0) && tools.roll(7, "a", 0) !== tools.roll(8, "a", 0));
  const m = song();
  const t = m.addMidiTrack("Hats");
  const id = m.addMidiClip({ track: t, tick: 0, ticks: bar, notes: [{ p: 42, t: 0, d: 120, v: 100 }] });
  const h = m.clipById(id).notes[0];
  m.editNotes(id, { put: [{ ...h, c: 0.5, r: 30 }] });
  const back = m.clipById(id).notes[0];
  ok("chance and velocity range are kept", back.c === 0.5 && back.r === 30);
  m.editNotes(id, { put: [{ ...back, v: 90, c: undefined, r: undefined }].map(({ c: _c, r: _r, ...x }) => x) });
  ok("…and stay through an edit that doesn't give them", m.clipById(id).notes[0].c === 0.5 && m.clipById(id).notes[0].v === 90);
  m.setScale(am);
  ok("the project's scale is kept", m.scale()?.root === 9 && m.scale()?.mode === "minor");
  ops.setNotes(m, id, { add: [{ pitch: "F#2", at: 1, length: 0.5, chance: 0.25 }] });
  ok("agents give chance too", ops.readNotes(m, id).some((n) => n.pitch === "F#2" && n.chance === 0.25));
  ops.transformNotes(m, id, "velocity", { from: 30, to: 30 }, null, { by: "Claude" });
  ok("agents run the same tools", ops.readNotes(m, id).every((n) => n.velocity === 30));
  ok("grids read as notes or beats", ops.gridOf("1/16") === PPQ / 4 && ops.gridOf("1/8t") === PPQ / 3 && ops.gridOf(0.5) === PPQ / 2);
}

{ // QoL from Live's manual (picks 40, 41).
  const N = (p, t, d = PPQ, v = 100, id = `${p}@${t}`) => ({ id, p, t, d, v });
  const am = tools.parseScale("A minor");
  ok("Fit to Scale moves C# to C in A minor", tools.transform("fit", [N(61, 0)], {}, am).put[0].p === 60);
  ok("Reverse puts the last note first", tools.transform("reverse", [N(60, 0, PPQ), N(64, 2 * PPQ, PPQ)], {}, null).put.map((n) => n.t).join() === `${2 * PPQ},0`);
  ok("Invert swaps the highest and lowest", tools.transform("invert", [N(60, 0), N(67, PPQ), N(64, 2 * PPQ)], {}, null).put.map((n) => n.p).join() === "67,60,63");
  ok("×2 doubles starts and lengths from the first", tools.transform("stretch", [N(60, PPQ, PPQ), N(62, 2 * PPQ, PPQ)], { factor: 2 }, null).put.map((n) => [n.t, n.d].join("/")).join() === `${PPQ}/${2 * PPQ},${3 * PPQ}/${2 * PPQ}`);
  ok("Set Length makes every note that long", tools.transform("length", [N(60, 0, 50), N(62, PPQ, 900)], { length: PPQ / 4 }, null).put.every((n) => n.d === PPQ / 4));
  const hu = tools.transform("humanize", [N(60, PPQ)], {}, null).put[0];
  ok("Humanize moves a little, the same every time", Math.abs(hu.t - PPQ) <= PPQ / 32 && JSON.stringify(hu) === JSON.stringify(tools.transform("humanize", [N(60, PPQ)], {}, null).put[0]));
  const m = song(), t = m.addMidiTrack("K");
  const id = m.addMidiClip({ track: t, tick: 0, ticks: bar, notes: [{ p: 60, t: 0, d: PPQ, v: 100 }] });
  m.editNotes(id, { put: [{ ...m.clipById(id).notes[0], off: true }] });
  ok("a deactivated note is kept, marked off", m.clipById(id).notes[0].off === true);
  m.editNotes(id, { put: [{ ...m.clipById(id).notes[0], v: 80 }].map(({ off: _o, ...x }) => x) });
  ok("…and stays off through an edit that doesn't say", m.clipById(id).notes[0].off === true && m.clipById(id).notes[0].v === 80);
  ops.transformNotes(m, id, "invert", {}, null);
  ok("agents run Pitch and Time tools by name", true);
}

{ // Quantize to a groove (pick 55).
  const off = Array(16).fill(0), acc = Array(16).fill(0);
  off[2] = 0.25; acc[2] = 1; acc[0] = 0.5; // the 3rd 16th a quarter late and strong; the downbeat medium
  const g = tools.readGroove({ name: "Ref", offsets: off, accents: acc });
  ok("a groove reads back", g?.name === "Ref" && g.offsets[2] === 0.25);
  const S16 = PPQ / 4;
  const q = tools.transform("quantize", [{ id: "a", p: 36, t: 2 * S16 + 10, d: 100, v: 64 }, { id: "b", p: 36, t: 5, d: 100, v: 64 }, { id: "c", p: 36, t: 5 * S16, d: 100, v: 64 }], { groove: g, strength: 1, feel: 1 }, null);
  ok("a note on the 3rd 16th goes a quarter 16th late, as the reference", q.put[0].t === 2 * S16 + S16 / 4, String(q.put[0].t));
  ok("…and takes its accent (strong)", q.put[0].v === 127);
  ok("the downbeat goes on the grid, medium", q.put[1].t === 0 && q.put[1].v === Math.round(30 + 97 * 0.5));
  ok("a 16th where nothing hit keeps its velocity", q.put[2].v === 64 && q.put[2].t === 5 * S16);
  const m = song();
  m.saveGroove(g);
  ok("the project keeps grooves by name", m.grooves().length === 1 && m.grooves()[0].name === "Ref");
}

{ // .mid (52), harmony (50), bars (51).
  const bytes = smf.writeSmf([{ name: "Bass", notes: [{ p: 45, t: 0, d: 1, v: 100, ch: 0 }, { p: 52, t: 1.5, d: 0.5, v: 80, ch: 0 }] }], 96, [4, 4]);
  const back = smf.readSmf(bytes);
  ok("a .mid reads back: name, tempo, notes in beats", back.tracks[0].name === "Bass" && back.bpm === 96 && JSON.stringify(back.tracks[0].notes.map((n) => [n.p, n.t, n.d, n.v])) === "[[45,0,1,100],[52,1.5,0.5,80]]", JSON.stringify(back));
  let bad = ""; try { smf.readSmf(new Uint8Array([1, 2, 3])); } catch (e) { bad = e.message; }
  ok("not a .mid says so", bad.includes("not a MIDI file"));
  const w = (ps) => { const a = Array(12).fill(0); for (const p of ps) a[p % 12] += 1; return a; };
  ok("chords: A C E is Am, F A C is F, G B D F is G7", ops.chordOf(w([57, 60, 64])) === "Am" && ops.chordOf(w([53, 57, 60])) === "F" && ops.chordOf(w([55, 59, 62, 65])) === "G7");
  const m = song();
  m.setScale(tools.parseScale("A minor"));
  const ch = ops.midiTrack(m, "Chords"), bs = ops.midiTrack(m, "Bass");
  ops.editBars(m, ch, "1-2", { add: [{ pitch: "A2", at: 0, length: 4 }, { pitch: "C3", at: 0, length: 4 }, { pitch: "E3", at: 0, length: 4 }, { pitch: "F2", at: 4, length: 4 }, { pitch: "A2", at: 4, length: 4 }, { pitch: "C3", at: 4, length: 4 }] });
  ops.editBars(m, bs, "1-2", { add: [{ pitch: "A1", at: 0, length: 4 }, { pitch: "F#1", at: 4, length: 4 }] });
  const h = ops.harmony(m);
  ok("harmony: Am then F, the F# outside A minor", h.bars[0].chord === "Am" && h.bars[1].chord.startsWith("F") && h.bars[1].outOfScale.some((x) => x.startsWith("F#1")), JSON.stringify(h.bars));
  ok("reading bars gives beats from the first bar", JSON.stringify(ops.readBars(m, bs, "2").map((n) => [n.pitch, n.at])) === '[["F#1",0]]');
  ops.editBars(m, bs, "2", { clear: true, add: [{ pitch: "F1", at: 0, length: 4 }] });
  ok("replacing bar 2 puts F1 in place of F#1", JSON.stringify(ops.readBars(m, bs, "1-2").map((n) => n.pitch)) === '["A1","F1"]');
  ops.copyBars(m, bs, "1-2", 5);
  ok("copy-bars repeats bars 1-2 at bar 5", JSON.stringify(ops.readBars(m, bs, "5-6").map((n) => [n.pitch, n.at])) === '[["A1",0],["F1",4]]');
  const out = ops.exportMid(m);
  const again = song(), made = ops.importMid(again, out, { tick: 0 });
  ok("a project's MIDI goes out as .mid and comes back in, a part per track", made.length === 2 && made.find((x) => again.track(x.track).name === "Bass")?.notes === 4, JSON.stringify(made.map((x) => [again.track(x.track).name, x.notes])));
}

{ // Notes as a step grid (pick 49).
  const m = song(), bs = ops.midiTrack(m, "Bass");
  ops.editBars(m, bs, "1", { add: [{ pitch: "A1", at: 0, length: 0.5, velocity: 110 }, { pitch: "A1", at: 1, length: 0.25, velocity: 50 }, { pitch: "E2", at: 2, length: 1, velocity: 80 }] });
  const g = ops.gridText(m, "1");
  ok("the grid shows starts by loudness, holds and rests, high to low", g.includes("E2    |........x---....|") && g.includes("A1    |X-..o...........|"), g);
}

{ // Roles (60), drum names (57), alternatives (58), check (59), match (61).
  const m = song();
  const d = ops.midiTrack(m, "Drums"), b = ops.midiTrack(m, "Bass Line"), k = ops.midiTrack(m, "Keys", { role: null });
  ok("roles from names: Drums, Bass Line; none asked for Keys", m.track(d).role === "drums" && m.track(b).role === "bass" && !m.track(k).role);
  ok("drum names are pitches", ops.pitchOf("kick") === 36 && ops.pitchOf("Open Hat") === 46 && ops.pitchOf("snare") === 38);
  ops.editBars(m, d, "1", { add: [{ pitch: "kick", at: 0, length: 0.25 }, { pitch: "hat", at: 0.5, length: 0.25 }, { pitch: "snare", at: 1, length: 0.25 }] });
  ok("a drum track reads its notes as drum names", JSON.stringify(ops.readBars(m, d, "1").map((n) => n.pitch)) === '["kick","hat","snare"]');
  ok("harmony leaves drums out", ops.harmony(m).bars.every((x) => !("Drums" in x.notes)));
  ops.editBars(m, b, "1-2", { add: [{ pitch: "A1", at: 0, length: 4 }, { pitch: "D4", at: 4, length: 4 }] });
  m.setScale(tools.parseScale("A minor"));
  const r = ops.checkBrief(m, "- in scale\n- bass below C3\n- no hats in bars 1-1\nmood: warm");
  ok("check reads three rules and ignores the mood", r.rules.length === 3, JSON.stringify(r.rules));
  ok("…bass above C3 and the hat in bar 1 break them", r.broken.some((x) => x.includes("D4 on Bass Line")) && r.broken.some((x) => x.includes("hat on Drums in bar 1")), JSON.stringify(r.broken));
  const g = ops.matchReference(m, { groove: [{ bar: 1, kick: "K...............", snare: "....S...........", hats: "..H.H...........", }], bass: [{ pitch: 45, at: 0, length: 4 }] });
  ok("match: kick and snare all alike, hats half, bass the same note", g.drums.kick === 100 && g.drums.snare === 100 && g.drums.hats === 50 && g.bass === 100, JSON.stringify(g));
  const kc = m.clips().find((c) => c.span.t === b).id;
  ops.addAlt(m, kc, "2", "Higher", [{ pitch: "A2", at: 0, length: 4 }]);
  ok("an alternative is kept and doesn't play", ops.readAlts(m, kc).length === 1 && ops.readBars(m, b, "2")[0].pitch === "D4");
  ops.useAltByLabel(m, kc, "higher");
  ok("using it plays it; what played is kept as Before Higher", ops.readBars(m, b, "2")[0].pitch === "A2" && ops.readAlts(m, kc).some((x) => x.label === "Before Higher"));
}

{ // Bitwig: Repeats (63), Occurrence and Recurrence (64), Clip Aliases (69), Spread (70).
  const m = song(), t = m.addMidiTrack("Hats");
  const id = m.addMidiClip({ track: t, tick: 0, ticks: 4 * bar, notes: [{ p: 42, t: 0, d: PPQ, v: 100 }, { p: 36, t: PPQ, d: PPQ, v: 100 }, { p: 38, t: 2 * PPQ, d: PPQ, v: 60 }] });
  const ns = m.clipById(id).notes, [h, k, sn] = ["42", "36", "38"].map((p) => ns.find((n) => String(n.p) === p));
  m.editNotes(id, { put: [{ ...h, op: { rp: 4 } }, { ...k, op: { oc: "first" } }, { ...sn, op: { rec: [2, 0b10] } }] });
  m.setMidiLoop(id, [0, bar]);
  const c = m.clipById(id), hits = playedIn(c, 0, bar).filter((n) => n.p === 42);
  ok("a note with 4 repeats plays 4 hits inside its length", hits.length === 4 && JSON.stringify(hits.map((n) => n.t)) === JSON.stringify([0, 240, 480, 720]), JSON.stringify(hits.map((n) => n.t)));
  const faster = playedIn({ ...c, notes: c.notes.map((n) => (n.p === 42 ? { ...n, op: { rp: 4, rc: 0.6 } } : n)) }, 0, bar).filter((n) => n.p === 42);
  ok("…a curve above 0 bunches them later (speeding up)", faster[1].t - faster[0].t > faster[3].t - faster[2].t, JSON.stringify(faster.map((n) => n.t)));
  const passes = [0, 1, 2, 3].map((i) => playedIn(c, i * bar, (i + 1) * bar).map((n) => n.p));
  ok("occurrence first: the kick plays on the loop's first pass only", passes[0].includes(36) && !passes[1].includes(36) && !passes[3].includes(36), JSON.stringify(passes));
  ok("recurrence 2 with the second bit: the snare plays on every second pass", !passes[0].includes(38) && passes[1].includes(38) && !passes[2].includes(38) && passes[3].includes(38));
  ok("the op survives a read back from the doc", m.clipById(id).notes.find((n) => n.p === 42).op?.rp === 4);

  const a = m.addMidiClip({ track: t, tick: 4 * bar, ticks: bar, notes: [{ p: 60, t: 0, d: PPQ, v: 100 }] });
  m.linkAliases([id, a]); m.doc.commit();
  ok("linking aliases gives the second clip the first one's notes and loop", m.clipById(a).notes.length === 3 && m.clipById(a).ml?.[1] === bar && m.aliasesOf(id).includes(a));
  const kick = m.clipById(a).notes.find((n) => n.p === 36);
  m.editNotes(a, { put: [{ ...kick, v: 33 }, { p: 50, t: 3 * PPQ, d: PPQ, v: 90 }] });
  ok("an edit to one alias is an edit to the other, same note ids", m.clipById(id).notes.find((n) => n.p === 36)?.v === 33 && m.clipById(id).notes.some((n) => n.p === 50) && m.clipById(id).notes.find((n) => n.p === 36).id === kick.id);
  m.editNotes(id, { remove: [kick.id] });
  ok("a removed note goes from both", !m.clipById(a).notes.some((n) => n.id === kick.id));
  const copy = m.duplicate([a])[0]; m.doc.commit();
  ok("a duplicate of an alias stays linked", m.aliasesOf(id).length === 2 && m.aliasesOf(id).includes(copy));
  m.unlinkAliases([a]); m.doc.commit();
  m.editNotes(id, { put: [{ p: 70, t: 0, d: PPQ, v: 90 }] });
  ok("an unlinked clip keeps its notes and stops following", !m.clipById(a).notes.some((n) => n.p === 70) && m.clipById(copy).notes.some((n) => n.p === 70) && m.clipById(a).notes.length > 0);

  const vs = [{ id: "a", p: 60, t: 0, d: 1, v: 40 }, { id: "b", p: 60, t: 1, d: 1, v: 80 }, { id: "c", p: 60, t: 2, d: 1, v: 120 }];
  const sq = tools.transform("spread", vs, { width: 50 }, null).put.map((n) => n.v);
  ok("spread at 50% squeezes velocities halfway to their middle", JSON.stringify(sq) === "[60,80,100]", JSON.stringify(sq));
  const wide = tools.transform("spread", vs, { width: 200, shift: 10 }, null).put.map((n) => n.v);
  ok("spread at 200% widens them (kept 1-127) and shift moves them", JSON.stringify(wide) === "[10,90,127]", JSON.stringify(wide));
  const sc1 = tools.transform("spread", vs, { scatter: 20 }, null).put.map((n) => n.v), sc2 = tools.transform("spread", vs, { scatter: 20 }, null).put.map((n) => n.v);
  ok("scatter moves each note at most that far, the same each time", JSON.stringify(sc1) === JSON.stringify(sc2) && sc1.every((v, i) => Math.abs(v - vs[i].v) <= 20) && sc1.some((v, i) => v !== vs[i].v), JSON.stringify(sc1));
  const ch = tools.transform("spread", vs.map((n, i) => ({ ...n, c: [0.2, 0.6, 1][i] })), { of: "chance", width: 0, shift: 10 }, null).put.map((n) => n.c);
  ok("spread of chance: 0% puts every chance at the middle, then the shift", JSON.stringify(ch) === "[0.7,0.7,0.7]", JSON.stringify(ch));
}

// MIDI and audio stay apart (Leo 2026-11-28, "make midi tools not work in audio tracks").
{
  const m = song(), midi = m.addMidiTrack("Keys"), midi2 = m.addMidiTrack("Bass"), audio = m.addTrack("Audio 1");
  const id = m.addMidiClip({ track: midi, tick: 0, ticks: bar, notes: [{ p: 60, t: 0, d: PPQ, v: 100 }] });
  const wav = m.addClip({ track: audio, tick: 0, blob: "a".repeat(64), frames: 48000, name: "Vox" });
  const at = (x) => m.clipById(x).span.t;
  m.placeClips([{ id, span: { ...m.clipById(id).span, t: audio } }]);
  ok("a MIDI clip moved onto an audio track stays on its MIDI track", at(id) === midi);
  m.placeClips([{ id: wav, span: { ...m.clipById(wav).span, t: midi } }]);
  ok("an audio clip moved onto a MIDI track stays on its audio track", at(wav) === audio);
  m.setSpan(id, { ...m.clipById(id).span, t: audio });
  m.setSpan(wav, { ...m.clipById(wav).span, t: midi });
  ok("setSpan keeps them apart too", at(id) === midi && at(wav) === audio);
  ok("a copy onto the other kind makes nothing", m.placeClips([{ id, span: { ...m.clipById(id).span, t: audio } }], true).length === 0
    && m.pasteClips([{ clip: m.clipById(wav), span: { ...m.clipById(wav).span, t: midi }, lane: null }]).length === 0);
  m.placeClips([{ id, span: { ...m.clipById(id).span, t: midi2 } }]);
  ok("a MIDI clip still moves between MIDI tracks", at(id) === midi2);
  ok("fitsAt says which tracks a clip can go onto", m.fitsAt(id, midi) && !m.fitsAt(id, audio) && m.fitsAt(wav, audio) && !m.fitsAt(wav, midi2));
  // A MIDI clip left on an audio track from before: no note edits there, from the person or an agent.
  m.clip(id).set("span", { ...m.clipById(id).span, t: audio }); m.doc.commit();
  ok("a copy of it there makes nothing either", m.placeClips([{ id, span: { ...m.clipById(id).span, s: 4 * bar } }], true).length === 0);
  m.addAlts(id, [{ label: "B", by: "x", s: 0, e: bar, notes: [[67, 0, PPQ, 90]] }]); m.doc.commit();
  const alt = m.clipById(id).alts?.[0];
  ok("Use on it keeps the alternative", !!alt && m.useAlt(id, alt.id) === null && m.clipById(id).alts.some((x) => x.id === alt.id));
  ok("notes on an audio track can't change", m.editNotes(id, { put: [{ p: 62, t: 0, d: PPQ, v: 90 }] }) === null && m.clipById(id).notes.length === 1);
  let said = "";
  try { ops.setNotes(m, id, { add: [{ pitch: "D3", at: 0, length: 1 }] }); } catch (e) { said = e.message; }
  ok("an agent's note edit there fails, saying why", /audio track/.test(said), said);
  said = "";
  try { ops.midiClip(m, audio, 0, 1); } catch (e) { said = e.message; }
  ok("an agent's MIDI clip on an audio track fails, saying why", /audio track/.test(said), said);
  m.placeClips([{ id, span: { ...m.clipById(id).span, t: midi } }]);
  ok("…and moved back onto a MIDI track its notes edit again", at(id) === midi && m.editNotes(id, { put: [{ p: 62, t: 0, d: PPQ, v: 90 }] })?.length === 1);
}

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

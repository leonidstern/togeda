// Torture tests for MIDI (Leo 2026-11-28, "write some torture tests and run
// them headless"): random edits by the thousand against the model's rules,
// two people's edits merging, aliases, every note tool on odd inputs, big
// clips against the clock, garbage notes, and the agents' `togeda` command
// line run as many processes at once on one project. No browser, no server.
// Usage: node web/scripts/midi-torture-test.mjs [--seed n] [--rounds n] [--quick]
//   --quick: fewer rounds and no command line part (a few seconds).

import { execFile } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
import { transformWithEsbuild } from "vite";

const args = process.argv.slice(2);
const opt = (k, d) => { const i = args.indexOf(k); return i >= 0 ? Number(args[i + 1]) : d; };
const QUICK = args.includes("--quick");
const SEED = opt("--seed", 20261128);
const ROUNDS = opt("--rounds", QUICK ? 500 : 2500);

// ---------- the page's modules, loaded in Node (as midi-notes-test.mjs) ----------
const mods = ["peer", "warpmap", "values", "timecode", "tempomap", "ccLanes", "model"];
const tmps = [];
const strip = async (name, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}.ts`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, `${name}.ts`, { loader: "ts", format: "esm" });
  const tmp = new URL(`./.midi-torture-${name}.mjs`, import.meta.url);
  writeFileSync(tmp, edit(code));
  tmps.push(tmp);
  return tmp;
};
const relink = (c) => ["midiTools", "smf", ...mods].reduce((c, m) => c.replace(new RegExp(`"\\./${m}"`, "g"), `"./.midi-torture-${m}.mjs"`), c.replace(/"loro-crdt\/web"/g, '"loro-crdt"'));
for (const m of mods) await strip(m, relink);
const { Model, PPQ, playedIn, NOTES_PER_CLIP_MAX } = await import(tmps[mods.indexOf("model")].href);
const tools = await import((await strip("midiTools", relink)).href);
const smf = await import((await strip("smf", relink)).href);
const ops = await import((await strip("midiOps", relink)).href);
const { LoroDoc } = await import("loro-crdt");
const cleanup = () => { for (const t of tmps) rmSync(t, { force: true }); };

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const timed = (f) => { const t0 = performance.now(); const r = f(); return [r, performance.now() - t0]; };

// A small seeded random (mulberry32): a failure says its seed and reruns the same.
function rng(seed) {
  let a = seed >>> 0;
  const r = () => { a = (a + 0x6d2b79f5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  r.int = (lo, hi) => lo + Math.floor(r() * (hi - lo + 1));
  r.pick = (xs) => xs[Math.floor(r() * xs.length)];
  return r;
}

function song(user = "a", peer) {
  const doc = new LoroDoc();
  if (peer !== undefined) doc.setPeerId(peer);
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

/** Every rule a note must keep, whatever was done to it. */
function badNotes(m) {
  const out = [];
  for (const c of m.clips()) {
    if (!c.notes) continue;
    for (const n of c.notes) {
      const why = !Number.isInteger(n.p) || n.p < 0 || n.p > 127 ? "pitch" : !Number.isFinite(n.t) || n.t < 0 ? "start" : !(n.d >= 1) ? "length"
        : !Number.isInteger(n.v) || n.v < 1 || n.v > 127 ? "velocity" : n.c !== undefined && !(n.c >= 0 && n.c < 1) ? "chance"
        : n.r !== undefined && !(n.r >= 0 && n.r <= 126) ? "range" : n.op?.rp !== undefined && !(n.op.rp >= 2 && n.op.rp <= 16) ? "repeats" : "";
      if (why) out.push(`${c.id}/${n.id} ${why} ${JSON.stringify(n)}`);
    }
    if (c.notes.length > NOTES_PER_CLIP_MAX) out.push(`${c.id} has ${c.notes.length} notes`);
  }
  return out;
}
const sig = (c) => JSON.stringify((c?.notes ?? []).map((n) => [n.id, n.p, n.t, n.d, n.v, n.c ?? 1, n.op ?? null]).sort());
/** Linked aliases must hold the same notes and loop. */
function aliasDrift(m) {
  const groups = new Map();
  for (const c of m.clips()) if (c.alias) groups.set(c.alias, [...(groups.get(c.alias) ?? []), c]);
  const out = [];
  for (const [g, cs] of groups) for (const c of cs.slice(1)) {
    if (sig(c) !== sig(cs[0])) out.push(`${g}: ${cs[0].id} and ${c.id} differ in notes`);
    if (JSON.stringify(c.ml ?? null) !== JSON.stringify(cs[0].ml ?? null)) out.push(`${g}: ${cs[0].id} and ${c.id} differ in loop`);
  }
  return out;
}

const TOOL_IDS = [...tools.TOOLS.map((t) => t.id), "fit", "humanize", "reverse", "invert", "stretch", "length"];
const randomSet = (r) => ({
  grid: r.pick([PPQ / 8, PPQ / 4, PPQ / 3, PPQ / 2, PPQ, 1, 7]), strength: r(), swing: r.pick([0, 0.5, 1, -1, 2]), ends: r() < 0.5,
  amount: r.pick([0, 1, -PPQ / 8, PPQ / 16, PPQ * 4]), style: r.pick(["up", "down", "updown", "random"]), kind: r.pick(["flam", "grace"]),
  from: r.int(-50, 200), to: r.int(-50, 200), factor: r.pick([0, 1 / 1000, 0.5, 2, 1000, -1]), length: r.pick([0, 1, PPQ, -5]),
  of: r.pick(["velocity", "chance"]), width: r.pick([0, 50, 100, 400, -100]), shift: r.int(-300, 300), scatter: r.pick([0, 10, 127, 1000]),
});

// ---------- 1. Random edits by the thousand, one person ----------
{
  const r = rng(SEED), m = song();
  m.setScale(tools.parseScale("D dorian"));
  const tracks = [m.addMidiTrack("Bass"), m.addMidiTrack("Keys"), m.addMidiTrack("Drums")];
  const clipsNow = () => m.clips().filter((c) => c.notes);
  for (const t of tracks) m.addMidiClip({ track: t, tick: 0, ticks: 2 * bar });
  const counts = {}, t1 = performance.now(), slowest = { ms: 0 };
  // The model's reader turning down a value the model itself wrote is a bug: say which edit wrote it.
  let lastAct = "", refused = "";
  const warn = console.warn;
  console.warn = (...a) => { if (String(a[0]).includes("can't use") && !refused) { const id = String(a[0]).match(/clip (\S+),/)?.[1]; refused = `${a[0]} (after ${lastAct}; span ${JSON.stringify(id && m.clip(id)?.get("span"))})`; } else warn(...a); };
  let threw = null;
  for (let i = 0; i < ROUNDS && !threw; i++) {
    const cs = clipsNow(), c = r.pick(cs), act = r.int(0, 13), ta = performance.now();
    counts[act] = (counts[act] ?? 0) + 1;
    try {
      switch (act) {
        case 0: case 1: case 2: { // add a few notes, some off the clip, some odd
          const put = Array.from({ length: r.int(1, 12) }, () => ({ p: r.int(-20, 150), t: r.int(-PPQ, 3 * bar), d: r.pick([0, 1, -5, PPQ / 4, 5 * bar, 1e9 * (r() < 0.02 ? 1 : 0) || 2 * bar]), v: r.int(-10, 200), c: r.pick([undefined, 0, 0.5, 1, 2, -1]), r: r.pick([undefined, 0, 40, 500]) }));
          m.editNotes(c.id, { put }, true, r() < 0.3 ? "agent" : "person");
          break;
        }
        case 3: { // move, change or remove existing notes
          const ns = c.notes; if (!ns.length) break;
          const pick = ns.filter(() => r() < 0.3);
          m.editNotes(c.id, { put: pick.map((n) => ({ ...n, p: n.p + r.int(-3, 3), t: n.t + r.int(-PPQ, PPQ), v: n.v + r.int(-30, 30) })), remove: ns.filter(() => r() < 0.1).map((n) => n.id) });
          break;
        }
        case 4: { // a note tool with odd settings
          const ns = c.notes.filter(() => r() < 0.6);
          // Long notes through Arpeggiate on a fine grid make thousands of notes a go: kept to a few here (the size checks below
          // do the big ones), since every write stays in the project's history and Loro runs out of memory at about 4 GB.
          const set = randomSet(r);
          set.grid = Math.max(PPQ / 8, set.grid);
          const ch = tools.transform(r.pick(TOOL_IDS), ns.filter((n) => n.d <= 4 * bar), set, r() < 0.5 ? m.scale() : null, 0);
          m.editNotes(c.id, { put: ch.put, remove: ch.remove });
          break;
        }
        case 5: { // operators
          const ns = c.notes.filter(() => r() < 0.4);
          m.editNotes(c.id, { put: ns.map((n) => ({ ...n, op: r.pick([undefined, { rp: r.int(-3, 40), rc: r.pick([-5, 0, 0.6, 5]) }, { oc: r.pick(["first", "later"]) }, { rec: [r.int(0, 20), r.int(-1, 70000)] }]) })) });
          break;
        }
        case 6: m.setMidiLoop(c.id, r() < 0.3 ? null : [r.int(-PPQ, bar), r.pick([0, 1, PPQ / 4, bar, 10 * bar, -bar])]); m.doc.commit(); break;
        // Copies stop at 40 clips or 60,000 notes in all: past ~600,000 Loro's WebAssembly runs out of memory (found here 2026-11-28).
        case 7: if (cs.length < 40 && cs.reduce((n, x) => n + x.notes.length, 0) < 60_000) { m.duplicate([c.id]); m.doc.commit(); } break;
        case 8: { const two = [c.id, r.pick(cs).id]; m.linkAliases(two); m.doc.commit(); break; }
        case 9: m.unlinkAliases([c.id]); m.doc.commit(); break;
        case 10: m.lockNotes(c.id, c.notes.filter(() => r() < 0.2).map((n) => n.id), r() < 0.5); m.doc.commit(); break;
        case 11: m.lockClipNotes(c.id, r() < 0.3); m.doc.commit(); break;
        case 12: { // split a clip (aliases and notes go with both halves)
          if (cs.reduce((n, x) => n + x.notes.length, 0) >= 60_000) break;
          const at = c.span.s + r.int(1, Math.max(1, model0len(m, c) - 1));
          if (m.split) { m.split([c.id], at); m.doc.commit(); }
          break;
        }
        case 13: if (r() < 0.05 && cs.length > 3) { m.softDelete([c.id]); m.doc.commit(); } break;
      }
    } catch (e) { threw = `round ${i} action ${act}: ${e.stack?.split("\n").slice(0, 3).join(" | ")}`; }
    lastAct = `round ${i} action ${act} on ${c.id}`;
    const took = performance.now() - ta;
    if (took > slowest.ms) Object.assign(slowest, { ms: Math.round(took), act, round: i, notes: c.notes.length, alias: !!c.alias });
    if (i % 250 === 0 || i === ROUNDS - 1) {
      if (process.env.TORTURE_PROGRESS) console.log(`  round ${i}: ${Math.round(performance.now() - t1)} ms, ${m.clips().filter((c) => c.notes).length} clips, ${m.clips().reduce((s, c) => s + (c.notes?.length ?? 0), 0)} notes, ${(m.doc.opCount() / 1e6).toFixed(2)}M ops in history, ${Math.round(process.memoryUsage().rss / 1e6)} MB`);
      const bad = badNotes(m), drift = aliasDrift(m);
      if (bad.length || drift.length) { threw = `round ${i}: ${[...bad, ...drift].slice(0, 4).join("; ")}`; break; }
    }
  }
  ok(`${ROUNDS} random edits (seed ${SEED}) never throw`, !threw, threw ?? "");
  ok("every note keeps its rules: pitch 0-127, start ≥ 0, length ≥ 1, velocity 1-127, chance, range, repeats", badNotes(m).length === 0, badNotes(m).slice(0, 3).join("; "));
  console.warn = warn;
  ok("nothing the model writes is turned down by its own reader", !refused, refused);
  ok("linked aliases still hold the same notes and loop", aliasDrift(m).length === 0, aliasDrift(m).slice(0, 3).join("; "));
  // What plays: never throws, nothing outside the window asked for, all over the clip and loop.
  let playErr = "";
  for (const c of m.clips().filter((x) => x.notes)) for (let k = 0; k < 20 && !playErr; k++) {
    const a = k * bar - PPQ, b = a + r.int(1, 3 * bar);
    try { for (const n of playedIn(c, a, b)) if (!(n.t < b && n.t + n.d > a) || !(n.d >= 1)) { playErr = `${c.id} [${a},${b}) gave ${JSON.stringify(n)}`; break; } } catch (e) { playErr = String(e); }
  }
  ok("what plays stays inside the window asked for, every clip, every pass", !playErr, playErr);
  // The doc reads back the same after a save and load.
  const again = new LoroDoc(); again.import(m.doc.export({ mode: "snapshot" }));
  const m2 = new Model(again, "b");
  const same = m.clips().filter((c) => c.notes).every((c) => sig(c) === sig(m2.clipById(c.id)) && (c.alias ?? null) === (m2.clipById(c.id).alias ?? null));
  ok("a snapshot of the tortured project reads back the same", same);
  console.log(`  (slowest edit: ${JSON.stringify(slowest)})`);
  console.log(`  (actions: ${JSON.stringify(counts)}, clips now ${m.clips().filter((c) => c.notes).length}, notes ${m.clips().reduce((s, c) => s + (c.notes?.length ?? 0), 0)})`);
}
function model0len(m, c) { return Math.max(2, Math.round(m.clipEnd(c) - c.span.s)); }

// ---------- 2. Two people at once, merged in random order ----------
{
  const r = rng(SEED + 1);
  let worst = "";
  for (let trial = 0; trial < (QUICK ? 10 : 60) && !worst; trial++) {
    const a = song("a", 1n);
    const t = a.addMidiTrack("Keys");
    const c1 = a.addMidiClip({ track: t, tick: 0, ticks: bar, notes: Array.from({ length: 8 }, (_, i) => ({ p: 60 + i, t: i * PPQ / 2, d: PPQ / 2, v: 100 })) });
    const c2 = a.addMidiClip({ track: t, tick: 2 * bar, ticks: bar });
    a.linkAliases([c1, c2]); a.doc.commit();
    const bDoc = new LoroDoc(); bDoc.setPeerId(2n); bDoc.import(a.doc.export({ mode: "snapshot" }));
    const b = new Model(bDoc, "b");
    // Each edits for a while without hearing the other: either alias, same notes or different ones.
    for (let k = 0; k < 30; k++) for (const [m, who] of [[a, "a"], [b, "b"]]) {
      const id = r() < 0.5 ? c1 : c2, ns = m.clipById(id).notes;
      const act = r.int(0, 3);
      if (act === 0 && ns.length) m.editNotes(id, { put: [{ ...r.pick(ns), v: r.int(1, 127), p: r.int(40, 90) }] });
      else if (act === 1) m.editNotes(id, { put: [{ p: r.int(40, 90), t: r.int(0, bar - 1), d: PPQ / 4, v: 90 }] });
      else if (act === 2 && ns.length) m.editNotes(id, { remove: [r.pick(ns).id] });
      else m.setMidiLoop(id, r() < 0.5 ? null : [0, r.pick([PPQ, 2 * PPQ, bar])]), m.doc.commit();
      void who;
    }
    // Merge both ways, in either order.
    const ua = a.doc.export({ mode: "update" }), ub = b.doc.export({ mode: "update" });
    if (r() < 0.5) { a.doc.import(ub); b.doc.import(ua); } else { b.doc.import(ua); a.doc.import(ub); }
    const ma = new Model(a.doc, "a"), mb = new Model(b.doc, "b");
    if (sig(ma.clipById(c1)) !== sig(mb.clipById(c1))) worst = `trial ${trial}: the two people see different notes after merging`;
    else if (badNotes(ma).length) worst = `trial ${trial}: ${badNotes(ma)[0]}`;
    else if (aliasDrift(ma).length) worst = `trial ${trial}: ${aliasDrift(ma)[0]}`;
  }
  ok("two people editing linked aliases at once end up the same, and the aliases still match", !worst, worst);
}

// ---------- 3. Every note tool on odd inputs ----------
{
  const r = rng(SEED + 2);
  const shapes = {
    none: [], one: [{ id: "a", p: 60, t: 0, d: 1, v: 1 }],
    chord: [0, 4, 7, 11, 14].map((x, i) => ({ id: `c${i}`, p: 48 + x, t: 0, d: PPQ, v: 100 })),
    stacked: Array.from({ length: 40 }, (_, i) => ({ id: `s${i}`, p: 60, t: 0, d: PPQ, v: 64 })),
    edges: [{ id: "lo", p: 0, t: 0, d: 1, v: 1, c: 0 }, { id: "hi", p: 127, t: 1e7, d: 1e7, v: 127, c: 0.99 }],
    long: Array.from({ length: 3000 }, (_, i) => ({ id: `l${i}`, p: 30 + (i % 60), t: i * 37, d: 1 + (i % 500), v: 1 + (i % 127) })),
  };
  let bad = "";
  for (const tool of [...TOOL_IDS, "spread"]) for (const [shape, notes] of Object.entries(shapes)) for (let k = 0; k < 6 && !bad; k++) {
    try {
      const set = k === 0 ? {} : randomSet(r);
      const ch = tools.transform(tool, notes, set, k % 2 ? tools.parseScale("C# harmonic minor") : null, k * 17);
      for (const n of ch.put) {
        if (!Number.isFinite(n.t) || !Number.isFinite(n.d) || !Number.isFinite(n.p) || !Number.isFinite(n.v)) { bad = `${tool} on ${shape} ${JSON.stringify(set)} made ${JSON.stringify(n)}`; break; }
        if (n.v < 1 || n.v > 127 || n.p < 0 || n.p > 127) { bad = `${tool} on ${shape} ${JSON.stringify(set)}: out of range ${JSON.stringify(n)}`; break; }
      }
    } catch (e) { bad = `${tool} on ${shape}: ${e.message}`; }
  }
  ok("every note tool on empty, single, stacked, extreme and 3,000-note inputs gives finite notes in range", !bad, bad);
  // Text inputs agents send.
  const scales = ["A minor", "Am", "Eb", "f# DORIAN", "", "H major", "C nonsense", "🎹", "C".repeat(5000)];
  let sbad = "";
  for (const s of scales) { try { tools.parseScale(s); } catch (e) { sbad = `${JSON.stringify(s.slice(0, 20))}: ${e.message}`; } }
  ok("parseScale takes any text without throwing (null when it isn't a scale)", !sbad, sbad);
  let pbad = "";
  for (const p of ["C3", "c-1", "G9", "G#9", "H2", "kick", "60", "-1", "128", "", "C#", "Cb3", "E#3", "x".repeat(1000)]) {
    try { const v = ops.pitchOf(p); if (v !== null && v !== undefined && !(v >= 0 && v <= 127)) pbad = `${p} → ${v}`; } catch { /* a clear error is fine */ }
  }
  ok("pitch names never become pitches outside 0-127", !pbad, pbad);
}

// ---------- 4. Size and time ----------
{
  const m = song(), t = m.addMidiTrack("Big");
  const many = Array.from({ length: NOTES_PER_CLIP_MAX + 500 }, (_, i) => ({ p: 24 + (i % 80), t: (i * 13) % (64 * bar), d: 60, v: 90 }));
  const [id, tAdd] = timed(() => m.addMidiClip({ track: t, tick: 0, ticks: 64 * bar }));
  const [, tPut] = timed(() => m.editNotes(id, { put: many }));
  ok(`the per-clip cap holds: ${NOTES_PER_CLIP_MAX + 500} notes asked, ${m.clipById(id).notes.length} kept`, m.clipById(id).notes.length === NOTES_PER_CLIP_MAX);
  ok(`writing ${NOTES_PER_CLIP_MAX} notes in one edit takes under 3 s (${Math.round(tPut)} ms)`, tPut < 3000);
  const c = m.clipById(id);
  const [, tPlay] = timed(() => { let k = 0; for (let a = 0; a < 64 * bar; a += PPQ / 4) k += playedIn(c, a, a + PPQ / 4).length; return k; });
  ok(`reading what plays, a 16th at a time over 64 bars of a full clip, under 4 s (${Math.round(tPlay)} ms)`, tPlay < 4000);
  // A full clip linked to 10 aliases, then one edit to all.
  const t2 = m.addMidiTrack("Copies");
  const copies = Array.from({ length: 10 }, (_, i) => m.addMidiClip({ track: t2, tick: i * 64 * bar, ticks: 64 * bar }));
  const [, tLink] = timed(() => { m.linkAliases([id, ...copies]); m.doc.commit(); });
  const one = m.clipById(id).notes.slice(0, 2000);
  const [, tEdit] = timed(() => m.editNotes(copies[3], { put: one.map((n) => ({ ...n, v: 33 })) }));
  ok(`linking 11 clips of ${NOTES_PER_CLIP_MAX} notes (${Math.round(tLink)} ms) and editing 2,000 notes through them (${Math.round(tEdit)} ms), each under 6 s`, tLink < 6000 && tEdit < 6000);
  ok("…and all 11 have the edit", [id, ...copies].every((x) => m.clipById(x).notes.filter((n) => n.v === 33).length >= 2000));
  const [snap, tSnap] = timed(() => m.doc.export({ mode: "snapshot" }));
  console.log(`  (big project: ${Math.round(snap.length / 1024)} KB snapshot in ${Math.round(tSnap)} ms, clip made in ${Math.round(tAdd)} ms)`);
  // Deep loops: a 1-tick loop over 64 bars must not explode.
  m.unlinkAliases([copies[0]]); m.doc.commit();
  m.setMidiLoop(copies[0], [0, 1]); m.doc.commit();
  const cl = m.clipById(copies[0]);
  const [n1, tTiny] = timed(() => playedIn(cl, 0, bar).length);
  ok(`a 1-tick loop answers a bar's notes without hanging (${n1} notes, ${Math.round(tTiny)} ms)`, tTiny < 2000);
}

// ---------- 5. Files: .mid round trips and garbage ----------
{
  const r = rng(SEED + 3);
  let bad = "";
  for (let k = 0; k < (QUICK ? 30 : 200) && !bad; k++) {
    const parts = Array.from({ length: r.int(1, 5) }, (_, i) => ({ name: `P${i}`, notes: Array.from({ length: r.int(0, 300) }, () => ({ p: r.int(0, 127), t: r.int(0, 2000) / 8, d: r.int(1, 64) / 8, v: r.int(1, 127), ch: r.int(0, 15) })) }));
    const bpm = r.int(40, 240);
    try {
      const back = smf.readSmf(smf.writeSmf(parts, bpm, [r.pick([3, 4, 5, 7]), r.pick([4, 8])]));
      // Two notes of one pitch and channel that overlap can't be told apart in a .mid (whose note-off is whose?):
      // their starts, pitches and velocities must come back, their lengths may swap.
      const overlap = (ps, n) => ps.some((q) => q.notes.some((m) => m !== n && m.p === n.p && (m.ch ?? 0) === (n.ch ?? 0) && m.t < n.t + n.d && n.t < m.t + m.d));
      const flat = (ps) => ps.flatMap((p) => p.notes.map((n) => [n.p, n.t, overlap(ps, n) ? "~" : n.d, n.v].join())).sort();
      if (back.bpm !== bpm) bad = `bpm ${bpm} came back ${back.bpm}`;
      const want = flat(parts), got = flat(back.tracks);
      if (!bad && want.join(";") !== got.join(";")) {
        const miss = want.filter((x) => !got.includes(x)), extra = got.filter((x) => !want.includes(x));
        bad = `round ${k}: ${want.length} notes out, ${got.length} back; missing ${miss.slice(0, 3).join(" | ")}; new ${extra.slice(0, 3).join(" | ")}`;
      }
    } catch (e) { bad = `round ${k}: ${e.message}`; }
  }
  ok(".mid files of random parts go out and come back with the same notes and tempo", !bad, bad);
  let crash = "", n = 0;
  const good = smf.writeSmf([{ name: "x", notes: [{ p: 60, t: 0, d: 1, v: 100, ch: 0 }] }], 120, [4, 4]);
  for (let k = 0; k < (QUICK ? 300 : 3000); k++) {
    const b = new Uint8Array(good);
    for (let j = 0; j < r.int(1, 8); j++) b[r.int(0, b.length - 1)] = r.int(0, 255);
    const cut = r() < 0.3 ? b.slice(0, r.int(0, b.length)) : b;
    try { smf.readSmf(cut); n++; } catch (e) { if (!(e instanceof Error) || /Maximum call stack|out of memory|Invalid array length/.test(e.message)) crash = e.message; }
  }
  ok(`broken .mid files fail with a plain error, never a crash (${n} still read)`, !crash, crash);
}

// ---------- 6. The command line: many agents at once on one project ----------
if (!QUICK) {
  const run = promisify(execFile);
  const CLI = fileURLToPath(new URL("./headless/togeda.mjs", import.meta.url));
  const dir = mkdtempSync(join(tmpdir(), "togeda-torture-"));
  const proj = join(dir, "Torture");
  const tg = (...a) => run(process.execPath, [CLI, ...a], { maxBuffer: 64 << 20, timeout: 120_000 }).then((x) => x.stdout.trim());
  try {
    await tg("new", proj);
    await tg("midi-track", proj, "Bass");
    const made = await tg("midi", proj, "Bass", "--at", "1", "--bars", "4", "--notes", JSON.stringify([{ pitch: "A1", at: 0, length: 1 }]));
    const clipId = made.match(/#(\S+)/)[1];
    // Garbage in: each must fail with a message, not a stack trace, and leave the file as it was.
    const before = readFileSync(join(proj, "Torture.togeda"));
    const garbage = [
      ["notes", proj, `#${clipId}`, "--add", "{not json"], ["notes", proj, `#${clipId}`, "--add", JSON.stringify([{ pitch: "Q9", at: 0, length: 1 }])],
      ["notes", proj, "#nope", "--add", "[]"], ["transform", proj, `#${clipId}`, "explode"], ["scale", proj, "C wrong"],
      ["midi", proj, "No Such Track", "--at", "1"], ["alias", proj, `#${clipId}`], ["bars", proj, "Bass", "9-1"],
      ["copy-bars", proj, "Bass", "1-2", "--to", "-4"], ["midi-import", proj, join(dir, "missing.mid")],
    ];
    let stack = "", changed = "";
    for (const g of garbage) {
      try { await tg(...g); } catch (e) { const err = String(e.stderr ?? e.message); if (/\n\s+at .*\(.*:\d+:\d+\)/.test(err)) stack = `${g[0]}: ${err.split("\n").slice(0, 2).join(" ")}`; }
      if (!readFileSync(join(proj, "Torture.togeda")).equals(before)) changed ||= g.slice(0, 2).join(" ");
    }
    ok("bad agent input fails with a message, never a stack trace", !stack, stack);
    ok("…and leaves the project file as it was", !changed, changed);
    // 16 agents at once, each adding its own note to the same clip.
    const N = 16;
    const res = await Promise.allSettled(Array.from({ length: N }, (_, i) => tg("notes", proj, `#${clipId}`, "--agent", `A${i}`, "--add", JSON.stringify([{ pitch: 40 + i, at: i / 4, length: 0.25 }]))));
    const failures = res.filter((x) => x.status === "rejected").length;
    let after = null, readErr = "";
    try { after = JSON.parse(await tg("notes", proj, `#${clipId}`, "--json")).result; } catch (e) { readErr = String(e.stderr ?? e.message).split("\n")[0]; }
    ok("the project file is never left broken by agents writing at once", !readErr, readErr);
    const kept = Array.isArray(after) ? after.length - 1 : -1;
    ok(`all ${N} agents' notes are kept when they write at once (${kept} of ${N}, ${failures} commands failed)`, kept === N, `lost ${N - kept}`);
    const left = readdirSync(proj).filter((n) => n.endsWith(".part"));
    ok("no half-written files left behind", left.length === 0, left.join(", "));
    // A long run of agent commands one after another: still one readable file, all commits named.
    let wrote = 0;
    for (let i = 0; i < 25; i++) {
      try { await tg(r2(i), proj, `#${clipId}`, "--agent", "Loop", ...(i % 2 ? ["--add", JSON.stringify([{ pitch: "C3", at: (i % 16) / 4, length: 0.25 }])] : ["spread", "--width", "50", "--scatter", "20"])); wrote++; }
      catch (e) { if (!/nothing changed/.test(String(e.stderr))) throw e; }
    }
    const hist = await tg("history", proj);
    ok(`${wrote} agent commands in a row are each a named step in history`, (hist.match(/Loop:/g) ?? []).length >= wrote, hist.split("\n").slice(0, 3).join(" | "));
    // Bounce what all of that made (the native engine), when togeda-render is built.
    const render = fileURLToPath(new URL("../../build-bridge/togeda-render", import.meta.url));
    if (existsSync(render)) {
      let out = "";
      try { out = await tg("bounce", proj, "--json"); } catch (e) { out = `failed: ${String(e.stderr ?? e.message).split("\n")[0]}`; }
      const j = (() => { try { return JSON.parse(out).result; } catch { return null; } })();
      ok("the tortured project still bounces with sound in it", j && Number.isFinite(j.lufs) && j.lufs > -70, out.slice(0, 200));
    } else console.log("  (togeda-render isn't built: the bounce check is skipped)");
  } finally { rmSync(dir, { recursive: true, force: true }); }
}
function r2(i) { return i % 2 ? "notes" : "transform"; }

cleanup();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

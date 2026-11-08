// Takes edit like Live's and Pro Tools' (src/arrange/model.ts keepComp, Leo
// 2026-11-08): a take moved, trimmed, given gain, deleted, dragged to another
// lane or onto the track, and the comp sounds the same. What it plays is
// checked as "which file, which frame" at points along the track.
// Usage: node web/scripts/takes-edit-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const mods = ["peer", "warpmap", "values", "timecode", "tempomap"];
const tmps = [];
const strip = async (name, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}.ts`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, `${name}.ts`, { loader: "ts", format: "esm" });
  const tmp = new URL(`./.takes-edit-test-${name}.mjs`, import.meta.url);
  writeFileSync(tmp, edit(code));
  tmps.push(tmp);
  return tmp;
};
const relink = (c) => mods.reduce((c, m) => c.replace(new RegExp(`"\\./${m}"`, "g"), `"./.takes-edit-test-${m}.mjs"`), c.replace(/"loro-crdt\/web"/g, '"loro-crdt"'));
for (const m of mods) await strip(m, relink);
const { Model, PPQ } = await import((await strip("model", relink)).href);
for (const t of tmps) rmSync(t);
const { LoroDoc } = await import("loro-crdt");

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};

const bar = 4 * PPQ;
/** What the track plays at each beat over 16 bars: the take pieces of the comp and its own clips, as "file@frame" (gain too). */
function heard(m, track) {
  const t = m.track(track), clips = m.clips();
  const pieces = m.compPieces(t, clips);
  const own = clips.filter((c) => c.span.t === track && !c.lane);
  const out = [];
  for (let tick = PPQ / 2; tick < 16 * bar; tick += PPQ) {
    const at = [...pieces.filter((p) => tick >= p.s && tick < p.e).map((p) => p.clip), ...own.filter((c) => tick >= c.span.s && tick < m.clipEnd(c))];
    out.push(at.map((c) => `${c.blob[0]}@${c.span.o + m.ticksToSrc(c, tick - c.span.s)}:${c.gainDb}`).sort().join("+") || "-");
  }
  return out;
}
const same = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);
const diff = (a, b) => a.map((x, i) => (x === b[i] ? null : `${i}: ${b[i]} → ${x}`)).filter(Boolean).slice(0, 4).join(", ");

function setup() {
  const doc = new LoroDoc(), m = new Model(doc, "anna");
  const tr = m.addTrack("Vocals");
  const l1 = m.addLane(tr, { name: "Take 1", by: "anna", src: "" }), l2 = m.addLane(tr, { name: "Take 2", by: "anna", src: "" }), l3 = m.addLane(tr, { name: "Take 3", by: "anna", src: "" });
  const fr = 48000 * 32; // 16 bars at 120 BPM
  const t1 = m.addClip({ track: tr, tick: 0, blob: "a".repeat(64), frames: fr, name: "Take 1", lane: l1 });
  const t2 = m.addClip({ track: tr, tick: 0, blob: "b".repeat(64), frames: fr, name: "Take 2", lane: l2 });
  const t3 = m.addClip({ track: tr, tick: 2 * bar, blob: "c".repeat(64), frames: fr / 4, name: "Take 3", lane: l3 });
  // The comp: Take 1, bars 3 to 5 from Take 2, bar 4 from Take 3.
  m.copyToMain(tr, 2 * bar, 5 * bar, l2);
  m.copyToMain(tr, 3 * bar, 4 * bar, l3);
  return { m, tr, l1, l2, l3, t1, t2, t3 };
}

{
  const { m, tr, t2 } = setup();
  const before = heard(m, tr);
  ok("the comp plays three takes", new Set(before.map((x) => x[0])).size === 3, before.join(" "));
  const c = m.clipById(t2);
  m.placeClips([{ id: t2, span: { ...c.span, s: c.span.s + 2 * bar } }]);
  ok("moving a used take keeps the comp", same(heard(m, tr), before), diff(heard(m, tr), before));
  ok("and the take moved", m.clipById(t2).span.s === 2 * bar);
}
{
  const { m, tr, t2 } = setup();
  const before = heard(m, tr), c = m.clipById(t2);
  m.setSpan(t2, { ...c.span, s: c.span.s + 3 * bar, o: c.span.o + m.ticksToSrc(c, 3 * bar), n: c.span.n - m.ticksToSrc(c, 3 * bar) });
  ok("trimming a used take keeps the comp", same(heard(m, tr), before), diff(heard(m, tr), before));
}
{
  const { m, tr, t2 } = setup();
  const before = heard(m, tr);
  m.setClip(t2, { gainDb: -6 });
  ok("gain on a used take keeps the comp", same(heard(m, tr), before), diff(heard(m, tr), before));
  const own = m.clips().filter((c) => !c.lane).length;
  m.setClip(t2, { name: "Lead" });
  ok("a rename doesn't copy anything", m.clips().filter((c) => !c.lane).length === own);
}
{
  const { m, tr, t2 } = setup();
  const before = heard(m, tr);
  m.softDelete([t2]);
  ok("deleting a used take keeps the comp", same(heard(m, tr), before), diff(heard(m, tr), before));
}
{
  const { m, tr, l2, t1 } = setup();
  const before = heard(m, tr), c = m.clipById(t1);
  // Take 1 (the first lane: it plays wherever nothing was copied) onto Take 2's lane, two bars later.
  m.placeClips([{ id: t1, span: { ...c.span, s: 6 * bar }, lane: l2 }]);
  ok("a take dragged to another lane keeps the comp", same(heard(m, tr), before), diff(heard(m, tr), before));
  ok("and is on that lane", m.clipById(t1).lane === l2);
}
{
  const { m, tr, t3 } = setup();
  const c = m.clipById(t3), s = 10 * bar, e = s + m.clipEnd(c) - c.span.s;
  const before = heard(m, tr);
  // Onto the track: it plays there alone, the rest as before (main.tsx silences the takes under it first).
  m.silenceTakes(tr, s, e);
  m.keepComp(tr, c.lane, c.span.s, m.clipEnd(c));
  m.placeClips([{ id: t3, span: { ...c.span, s }, lane: null }]);
  const now = heard(m, tr), at = (tick) => Math.floor((tick - PPQ / 2) / PPQ) + 1;
  ok("a take dropped onto the track plays there alone", now.slice(at(s), at(e)).every((x) => x.startsWith("c@") && !x.includes("+")), now.slice(at(s), at(e)).join(" "));
  ok("and the rest sounds as before", same(now.slice(0, at(s)), before.slice(0, at(s))), diff(now.slice(0, at(s)), before.slice(0, at(s))));
}
{
  const { m, tr, l2 } = setup();
  m.copyToMain(tr, 0, 16 * bar, l2);
  ok("Copy to Main over the track's own clips replaces them", heard(m, tr).every((x) => x.startsWith("b@") && !x.includes("+")));
}

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

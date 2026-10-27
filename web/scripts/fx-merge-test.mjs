// Plug-in slots under concurrent edits (model.ts, FxSlot): two people edit
// the same track's chain offline, then merge both ways. Every edit must
// survive except where both changed the same field.
// Usage: node web/scripts/fx-merge-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

// model.ts (and the checks it reads through, peer.ts) in Node: strip the
// types and use loro-crdt's Node build.
const strip = async (name, out, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, name, { loader: "ts", format: "esm" });
  const tmp = new URL(out, import.meta.url);
  writeFileSync(tmp, edit(code));
  return tmp;
};
const peerTmp = await strip("peer.ts", "./.fx-merge-peer.mjs");
const tmp = await strip("model.ts", "./.fx-merge-model.mjs",
  (c) => c.replace(/"loro-crdt\/web"/g, '"loro-crdt"').replace(/"\.\/peer"/g, '"./.fx-merge-peer.mjs"'));
const { Model, fxOff } = await import(tmp.href);
rmSync(tmp);
rmSync(peerTmp);
const { LoroDoc } = await import("loro-crdt");

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const slot = (key, name) => ({ key, plugin: `Test:${name}`, name, vendor: "Test", format: "Test" });
const merge = (a, b) => {
  a.doc.import(b.doc.export({ mode: "update", from: a.doc.oplogVersion() }));
  b.doc.import(a.doc.export({ mode: "update", from: b.doc.oplogVersion() }));
};
const pair = () => {
  const a = new Model(new LoroDoc(), "anna");
  const t = a.addTrack("Vocals");
  const b = new Model(new LoroDoc(), "ben");
  b.doc.import(a.doc.export({ mode: "snapshot" }));
  return { a, b, t };
};
const chain = (m, t) => m.tracks().find((x) => x.id === t).fx;
const names = (m, t) => chain(m, t).map((s) => s.name).join(", ");

{
  const { a, b, t } = pair();
  a.addFx(t, slot("x", "Delay"));
  b.addFx(t, slot("y", "Reverb"));
  merge(a, b);
  ok("both inserts survive", chain(a, t).length === 2 && names(a, t) === names(b, t), names(a, t));
}
{
  const { a, b, t } = pair();
  a.addFx(t, slot("x", "Delay"));
  a.addFx(t, slot("y", "Reverb"));
  a.addFx(t, slot("z", "Limiter"));
  merge(a, b);
  a.setFxBypass(t, "x", true);
  b.moveFx(t, "x", 1);
  merge(a, b);
  const s = chain(a, t).find((x) => x.key === "x");
  ok("a bypass and a move of the same slot both survive", s.bypass && names(a, t) === "Reverb, Delay, Limiter", names(a, t));
  ok("both sides agree", names(b, t) === names(a, t) && chain(b, t).find((x) => x.key === "x").bypass);
  a.moveFx(t, "z", -1);
  a.moveFx(t, "z", -1);
  ok("moves up to the top", names(a, t) === "Limiter, Reverb, Delay", names(a, t));
  a.moveFx(t, "z", -1);
  ok("the top slot can't move further up", names(a, t) === "Limiter, Reverb, Delay");
}
{
  const { a, b, t } = pair();
  a.addFx(t, slot("x", "EQ"));
  merge(a, b);
  a.setFxParam(t, "x", "gain", 0.7);
  a.setFxState(t, "x", "Test:EQ", "QUFBQQ==", [{ id: "gain", name: "Gain", unit: "dB", text: "+3 dB", v: 0.7 }]);
  b.setFxParam(t, "x", "freq", 0.2);
  b.setFxState(t, "x", "Test:EQ", "QkJCQg==", [{ id: "freq", name: "Freq", unit: "Hz", text: "200 Hz", v: 0.2 }]);
  merge(a, b);
  const s = chain(a, t)[0];
  ok("two people tweaking different knobs: both values kept", s.params.gain === 0.7 && s.params.freq === 0.2, JSON.stringify(s.params));
  ok("one state blob wins, the same on both sides", s.state === chain(b, t)[0].state && ["QUFBQQ==", "QkJCQg=="].includes(s.state));
  ok("parameter names are kept for people without the plug-in", s.info?.length === 1 && s.info[0].name.length > 0, JSON.stringify(s.info));
  a.setFxState(t, "x", "Test:Other", "Q0NDQw==", []);
  ok("a state for another plug-in is ignored", chain(a, t)[0].state === s.state);
  const fits = a.setFxState(t, "x", "Test:EQ", "A".repeat(300_000), []);
  ok("settings too big for one relay message aren't saved, the last ones stay", !fits && chain(a, t)[0].state === s.state);
}
{
  const { a, b, t } = pair();
  a.addFx(t, slot("x", "Delay"));
  a.addFx(t, slot("y", "Reverb"));
  merge(a, b);
  a.removeFx(t, "x");
  b.setFxBypass(t, "x", true);
  b.setFxParam(t, "x", "time", 0.5);
  merge(a, b);
  ok("a removed slot stays removed when someone else edits it meanwhile", names(a, t) === "Reverb" && names(b, t) === "Reverb", names(b, t));
}
{
  // A project saved before slot maps: the whole chain in one value.
  const a = new Model(new LoroDoc(), "anna");
  const t = a.addTrack("Bass");
  const node = a.tree.getNodeByID(t);
  node.data.set("fx", [
    { key: "x", plugin: "Test:Delay", name: "Delay", vendor: "Test", format: "Test", bypass: true, state: "QUFBQQ==", by: "cara" },
    { key: "y", plugin: "Test:Reverb", name: "Reverb", vendor: "Test", format: "Test", bypass: false, state: null, by: "cara" },
  ]);
  a.doc.commit();
  ok("an older project's chain reads", names(a, t) === "Delay, Reverb" && chain(a, t)[0].bypass);
  a.addFx(t, slot("z", "Limiter"));
  const c = chain(a, t);
  ok("the first edit moves it to slot maps and keeps it", names(a, t) === "Delay, Reverb, Limiter" && c[0].bypass && c[0].state === "QUFBQQ==" && node.data.get("fx") === undefined, names(a, t));
}
{
  // A DAWproject import writes slot maps directly.
  const a = new Model(new LoroDoc(), "anna");
  const fx = [
    { key: "x", plugin: "Test:Delay", name: "Delay", vendor: "Test", format: "Test", bypass: true, state: "QUFBQQ==", by: "anna" },
    { key: "y", plugin: "Test:Reverb", name: "Reverb", vendor: "Test", format: "Test", bypass: false, state: null, by: "anna" },
  ];
  a.importProject({ bpm: null, sig: null, clearEmpty: false, master: null, markers: [],
    tracks: [{ kind: "audio", name: "Gtr", color: 0, volumeDb: 0, pan: 0, mute: false, fx, sends: [], clips: [], auto: [] }] });
  const t = a.tracks().find((x) => x.name === "Gtr").id;
  const c = chain(a, t);
  ok("an imported chain is stored as slot maps", names(a, t) === "Delay, Reverb" && c[0].bypass && c[0].state === "QUFBQQ=="
    && a.tree.getNodeByID(t).data.get("fx") === undefined, names(a, t));
}

{
  // Racks (FxRack): grouping, its switch, and moving slots in and out while someone else edits.
  const { a, b, t } = pair();
  for (const [k, n] of [["v", "EQ"], ["w", "Comp"], ["x", "Delay"], ["y", "Reverb"], ["z", "Limiter"]]) a.addFx(t, slot(k, n));
  merge(a, b);
  const rack = a.groupFx(t, ["w", "y"]);
  ok("grouping pulls the slots together at the first one's place", names(a, t) === "EQ, Comp, Reverb, Delay, Limiter"
    && chain(a, t).filter((s) => s.rack === rack).length === 2, names(a, t));
  b.placeUnit(t, "v", 5); // meanwhile: EQ to the end
  merge(a, b);
  ok("a rack and a concurrent move both stay", names(a, t) === names(b, t) && names(b, t) === "Comp, Reverb, Delay, Limiter, EQ", names(b, t));
  a.setRack(t, rack, { bypass: true });
  merge(a, b);
  const track = b.tracks().find((x) => x.id === t);
  ok("the rack's switch turns its slots off for everyone", track.racks[0].bypass
    && track.fx.filter((s) => s.rack === rack).every((s) => fxOff(track, s)) && !fxOff(track, track.fx.find((s) => s.key === "x")));
  b.placeUnit(t, "x", 1); // Delay dropped between Comp and Reverb: joins the rack
  ok("a slot dropped inside a rack joins it", chain(b, t).find((s) => s.key === "x").rack === rack && names(b, t) === "Comp, Delay, Reverb, Limiter, EQ", names(b, t));
  b.placeUnit(t, `rack:${rack}`, 2); // to the end: the index counts the chain without the rack
  ok("a rack moves as one", names(b, t) === "Limiter, EQ, Comp, Delay, Reverb", names(b, t));
  a.ungroupFx(t, rack);
  merge(a, b);
  ok("ungrouping keeps the slots where they are", names(a, t) === names(b, t) && chain(b, t).every((s) => !s.rack) && b.tracks()[0].racks.length === 0, names(b, t));
}

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

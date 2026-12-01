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
const wmTmp = await strip("warpmap.ts", "./.fx-merge-warpmap.mjs");
const valTmp = await strip("values.ts", "./.fx-merge-values.mjs");
const tcTmp = await strip("timecode.ts", "./.fx-merge-timecode.mjs");
const tempoMapTmp = await strip("tempomap.ts", "./.fx-merge-tempomap.mjs");
process.on("exit", () => rmSync(tempoMapTmp, { force: true }));
const tmp = await strip("model.ts", "./.fx-merge-model.mjs",
  (c) => c.replace(/"loro-crdt\/web"/g, '"loro-crdt"').replace(/"\.\/peer"/g, '"./.fx-merge-peer.mjs"').replace(/"\.\/warpmap"/g, '"./.fx-merge-warpmap.mjs"').replace(/"\.\/values"/g, '"./.fx-merge-values.mjs"').replace(/"\.\/timecode"/g, '"./.fx-merge-timecode.mjs"').replace(/"\.\/tempomap"/g, '"./.fx-merge-tempomap.mjs"'));
const { Model, fxOff, macroValue, presetOf } = await import(tmp.href);
rmSync(tmp);
rmSync(peerTmp);
rmSync(wmTmp);
rmSync(valTmp);
rmSync(tcTmp);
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
  // Settings in the bucket: only the hash goes into the project.
  const [h1, h2] = ["11".repeat(32), "22".repeat(32)];
  a.setFxStateHash(t, "x", "Test:EQ", h1, []);
  b.setFxStateHash(t, "x", "Test:EQ", h2, []);
  merge(a, b);
  const [ha, hb] = [chain(a, t)[0], chain(b, t)[0]];
  ok("settings by hash: one hash wins, the same on both sides, no inline blob", ha.stateHash === hb.stateHash && [h1, h2].includes(ha.stateHash) && ha.state === null);
  a.setFxStateHash(t, "x", "Test:EQ", "not a hash", []);
  ok("a slot ignores a hash that isn't one", chain(a, t)[0].stateHash === null);
  a.setFxState(t, "x", "Test:EQ", "RERERA==", []);
  ok("an inline save (offline) replaces the hash", chain(a, t)[0].state === "RERERA==" && chain(a, t)[0].stateHash === null);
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

{
  // Macros (Macro): mapping from two places at once, ranges, slots leaving, and swapping a plug-in.
  const { a, b, t } = pair();
  for (const [k, n] of [["v", "EQ"], ["w", "Comp"], ["x", "Delay"]]) a.addFx(t, slot(k, n));
  const rack = a.groupFx(t, ["v", "w", "x"]);
  merge(a, b);
  const macros = (m) => m.tracks().find((x) => x.id === t).racks[0].macros;
  ok("a new rack has 8 macros at 0, shown", macros(a).length === 8 && macros(a).every((m) => m.v === 0 && !m.maps.length)
    && a.tracks()[0].racks[0].showMacros);
  a.mapMacro(t, rack, 0, "v", "freq", 0.3);
  b.mapMacro(t, rack, 0, "w", "thresh", 0.9); // meanwhile, on the same macro
  merge(a, b);
  ok("two people mapping one macro both keep theirs", macros(a)[0].maps.length === 2 && macros(b)[0].maps.length === 2,
    JSON.stringify(macros(b)[0]));
  ok("a macro's first mapping takes the parameter's value", [0.3, 0.9].includes(macros(a)[0].v) && macros(a)[0].v === macros(b)[0].v);
  a.mapMacro(t, rack, 1, "v", "freq", 0.3);
  ok("a parameter turns with one macro: mapping it to another moves it", macros(a)[0].maps.length === 1 && macros(a)[1].maps[0]?.param === "freq");
  a.mapMacro(t, rack, 1, "v", "freq", 0.3, false);
  ok("mapping from a Plug-in Window doesn't unmap", macros(a)[1].maps.length === 1);
  a.mapMacro(t, rack, 1, "v", "freq", 0.3);
  ok("mapping it again unmaps it", macros(a)[1].maps.length === 0);
  a.setMacroRange(t, rack, 0, "w", "thresh", 0.8, 0.2);
  const m = macros(a)[0].maps[0];
  ok("a range can run backwards", m.min === 0.8 && m.max === 0.2 && Math.abs(macroValue(m, 0.25) - 0.65) < 1e-9);
  a.setMacro(t, rack, 0, 0.5);
  a.setMacroName(t, rack, 0, "Squash");
  merge(a, b);
  ok("macro values and names sync", macros(b)[0].v === 0.5 && macros(b)[0].name === "Squash");
  b.placeUnit(t, "w", 3); // Comp leaves the rack
  ok("a slot that leaves the rack loses its mappings", macros(b)[0].maps.length === 0);
  b.placeUnit(t, "w", 1); // and comes back: they're still there
  ok("…and gets them back when it returns", macros(b)[0].maps.length === 1);
  b.setFxBypass(t, "x", true);
  b.swapFx(t, "x", slot("x2", "Echo"));
  merge(a, b);
  const s2 = chain(a, t).find((s) => s.key === "x2");
  ok("swapping keeps the place, rack and switch", names(a, t) === "EQ, Comp, Echo" && s2.rack === rack && s2.bypass
    && !chain(a, t).some((s) => s.key === "x"), names(a, t));
  b.mapMacro(t, rack, 2, "x2", "time", 0.1);
  b.swapFx(t, "x2", slot("x3", "Tape"));
  ok("a swapped-out plug-in's mappings go with it", macros(b)[2].maps.length === 0);
}

{
  // A rack preset loaded over a rack keeps the lanes of the plug-ins it brings again.
  const { a, t } = pair();
  for (const [k, n] of [["v", "EQ"], ["w", "Comp"]]) a.addFx(t, slot(k, n));
  const rack = a.groupFx(t, ["v", "w"]);
  const body = presetOf(a.tracks().find((x) => x.id === t), `rack:${rack}`).body;
  a.addFx(t, slot("z", "Limiter"));
  a.editAuto(t, "fx:w:thresh", { put: [{ tick: 0, v: 0.2 }, { tick: 480, v: 0.8 }] });
  a.setAutoRead(t, "fx:w:thresh", false);
  a.editAuto(t, "fx:z:gain", { put: [{ tick: 0, v: 0.5 }] });
  const unit = a.placePreset(t, body, 0, `rack:${rack}`, null);
  const now = a.tracks().find((x) => x.id === t);
  const comp = now.fx.find((s) => s.rack === unit.slice(5) && s.name === "Comp");
  const lane = a.autoLane(t, `fx:${comp.key}:thresh`);
  ok("a rack preset load keeps a plug-in's lane", lane?.pts.map((p) => p.v).join() === "0.2,0.8" && lane.read === false,
    JSON.stringify(lane));
  ok("…the old slot's lane is gone and others stay", !a.autoLane(t, "fx:w:thresh") && a.autoLane(t, "fx:z:gain")?.pts.length === 1);
}

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

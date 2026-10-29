// Project Audio files and folders (src/arrange/model.ts): two people import,
// make folders and move files offline, merge, and see the same list. Undo
// brings a deleted file back; deleting a folder keeps its files.
// Usage: node web/scripts/folders-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const strip = async (name, out, edit = (c) => c) => {
  const src = readFileSync(new URL(`../src/arrange/${name}`, import.meta.url), "utf8");
  const { code } = await transformWithEsbuild(src, name, { loader: "ts", format: "esm" });
  const tmp = new URL(out, import.meta.url);
  writeFileSync(tmp, edit(code));
  return tmp;
};
const peerTmp = await strip("peer.ts", "./.folders-test-peer.mjs");
const wmTmp = await strip("warpmap.ts", "./.folders-test-warpmap.mjs");
const valTmp = await strip("values.ts", "./.folders-test-values.mjs");
const tcTmp = await strip("timecode.ts", "./.folders-test-timecode.mjs");
const tempoMapTmp = await strip("tempomap.ts", "./.folders-test-tempomap.mjs");
process.on("exit", () => rmSync(tempoMapTmp, { force: true }));
const tmp = await strip("model.ts", "./.folders-test-model.mjs",
  (c) => c.replace(/"loro-crdt\/web"/g, '"loro-crdt"').replace(/"\.\/peer"/g, '"./.folders-test-peer.mjs"').replace(/"\.\/warpmap"/g, '"./.folders-test-warpmap.mjs"').replace(/"\.\/values"/g, '"./.folders-test-values.mjs"').replace(/"\.\/timecode"/g, '"./.folders-test-timecode.mjs"').replace(/"\.\/tempomap"/g, '"./.folders-test-tempomap.mjs"'));
const { Model } = await import(tmp.href);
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
const h = (c) => c.repeat(64);
const view = (m) => JSON.stringify({
  files: m.files().filter((f) => !f.deleted).map((f) => [f.hash.slice(0, 2), f.name, m.folders().find((d) => d.id === f.folder)?.name ?? null]).sort(),
  folders: m.folders().map((d) => d.name),
});

const a = new LoroDoc(); a.setPeerId(1n);
const b = new LoroDoc(); b.setPeerId(2n);
const undoA = new UndoManager(a, { maxUndoSteps: 200, mergeInterval: 0 });
const anna = new Model(a, "anna"), ben = new Model(b, "ben");

anna.addFile(h("a"), "Kick", 48000);
anna.addFile(h("b"), "Snare", 48000);
b.import(a.export({ mode: "snapshot" }));
ok("an unused import is listed for the other person", ben.files().some((f) => f.hash === h("b") && f.name === "Snare"));

// Offline: Anna makes Drums and moves Kick in; Ben imports Vox and makes Vocals.
const drums = anna.addFolder("Drums");
anna.moveFiles([h("a")], drums);
ben.addFile(h("c"), "Vox", 96000);
const vocals = ben.addFolder("Vocals");
ben.moveFiles([h("c")], vocals);
a.import(b.export({ mode: "update", from: a.oplogVersion() }));
b.import(a.export({ mode: "update", from: b.oplogVersion() }));
ok("both see the same list after merging", view(anna) === view(ben), view(anna));
ok("Kick is in Drums, Vox in Vocals",
  anna.files().find((f) => f.hash === h("a"))?.folder === drums && anna.files().find((f) => f.hash === h("c"))?.folder === vocals);

// Import straight into a folder; listing again doesn't move it back.
anna.addFile(h("d"), "Hat", 48000, drums);
anna.addFile(h("d"), "Hat", 48000);
ok("a file imported into a folder stays there", anna.files().find((f) => f.hash === h("d"))?.folder === drums);

anna.deleteFiles([h("b")]);
ok("delete takes a file out of the list", !anna.files().some((f) => f.hash === h("b") && !f.deleted));
undoA.undo();
ok("undo brings it back", anna.files().some((f) => f.hash === h("b") && !f.deleted));
anna.addFile(h("b"), "Snare", 48000);
anna.deleteFiles([h("b")]);
anna.addFile(h("b"), "Snare again", 48000);
ok("importing a deleted file again lists it", anna.files().some((f) => f.hash === h("b") && !f.deleted && f.name === "Snare again"));

anna.renameFolder(drums, "Drum Kit");
ok("rename", anna.folders().some((d) => d.name === "Drum Kit"));
anna.deleteFolder(drums);
ok("deleting a folder keeps its files at the top", ["a", "d"].every((c) => anna.files().find((f) => f.hash === h(c))?.folder === null) && !anna.folders().some((d) => d.id === drums));

// A bad value from a peer is skipped, not shown.
b.getMap("files").set(h("e"), { name: 3 });
b.getMap("folders").set("x", { name: "Bad" });
b.commit();
ok("bad file and folder values are skipped", !ben.files().some((f) => f.hash === h("e")) && !ben.folders().some((d) => d.id === "x"));

if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all passed");

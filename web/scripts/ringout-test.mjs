// An export's Tail "Until Silent" (src/arrange/ringout.ts): the tail ends
// where the last printed plug-in falls silent, in either channel.
// Usage: node web/scripts/ringout-test.mjs

import { rmSync, readFileSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/ringout.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "ringout.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.ringout-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { ringOut, SILENT } = await import(tmp.href);
rmSync(tmp);

let failed = 0;
const ok = (name, cond, info = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${name}${info ? ` (${info})` : ""}`); if (!cond) failed++; };

// A print of `frames` from timeline frame `at`, planar: left then right.
const print = (frames, ring) => { const p = new Float32Array(frames * 2); for (const [i, ch, v] of ring) p[ch * frames + i] = v; return p; };
const set = (at, frames, ...prints) => ({ at, frames, prints: new Map(prints.map((p, i) => [i, p])) });

// end at timeline frame 1000, prints from 200 (preroll), 1000 frames of tail.
const at = 200, end = 1000, frames = end - at + 1000;
ok("nothing after the end: no tail", ringOut(set(at, frames, print(frames, [[100, 0, 0.5]])), end) === 0);
ok("a sound right at the end counts", ringOut(set(at, frames, print(frames, [[end - at, 0, 0.5]])), end) === 1);
ok("the last loud sample ends the tail", ringOut(set(at, frames, print(frames, [[end - at + 300, 0, 0.2], [end - at + 50, 0, 0.9]])), end) === 301);
ok("the right channel counts too", ringOut(set(at, frames, print(frames, [[end - at + 420, 1, 0.01]])), end) === 421);
ok("below -80 dBFS is silence", ringOut(set(at, frames, print(frames, [[end - at + 600, 0, SILENT / 2]])), end) === 0);
ok("the longest print sets the tail for every file",
  ringOut(set(at, frames, print(frames, [[end - at + 10, 0, 0.5]]), print(frames, [[end - at + 900, 1, 0.5]])), end) === 901);
ok("still ringing at the end of the print: the whole tail", ringOut(set(at, frames, print(frames, [[frames - 1, 0, 0.5]])), end) === 1000);

if (failed) { console.error(`${failed} failed`); process.exit(1); }

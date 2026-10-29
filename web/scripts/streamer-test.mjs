// Streaming from disk (src/arrange/streamer.ts): which pages are read first.
// What plays soonest comes first, a page at a time across files, so no
// track waits behind another's whole window; a clip that starts later in
// the window or past a file's end asks for nothing it won't play.
// Usage: node web/scripts/streamer-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/streamer.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "streamer.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.streamer-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { windowRuns, PAGE_FRAMES: P } = await import(tmp.href);
rmSync(tmp);

let fails = 0;
const check = (ok, what) => { console.log(`${ok ? "ok  " : "FAIL"} ${what}`); if (!ok) fails++; };
const runs = (spans, a, b) => { const r = windowRuns(spans, a, b), out = []; for (let i = 0; i < r.length; i += 3) out.push(r.slice(i, i + 3).join(":")); return out.join(" "); };

// One clip from the timeline's start, file from its start: pages 0..2 for 2.5 pages.
check(runs([[7, 0, 100 * P, 0]], 0, 2.5 * P) === "7:0:0 7:1:1 7:2:2", "a window reads its pages in order");
// The clip starts 10 pages into the file and 1 page into the timeline.
check(runs([[7, P, 100 * P, 10 * P]], 0, 3 * P) === "7:10:10 7:11:11", "offsets and a later start: only what plays");
// Two files: interleaved, the one heard first leading.
check(runs([[2, P, 10 * P, 0], [1, 0, 10 * P, 0]], 0, 2 * P) === "1:0:0 2:0:0 1:1:1", "two files take turns, the one heard first first");
// Nothing outside the window, nothing past the clip's end.
check(runs([[3, 5 * P, P, 0]], 0, 2 * P) === "", "a clip after the window asks for nothing");
check(runs([[3, 0, P / 2, 0]], 0, 4 * P) === "3:0:0", "a short clip asks for its one page");
// A clip whose file starts before the timeline (negative offset into it never reads below page 0).
check(runs([[4, 0, 2 * P, -P / 2]], 0, P) === "4:0:0", "audio that starts late in the clip reads from page 0");

console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails ? 1 : 0);

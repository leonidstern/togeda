// The dropout log (src/arrange/dropouts.ts): dropouts close together of one
// cause and track make one line, the Bridge counts per link start again at
// each Play, and the list stays the same array for the timeline.
// Usage: node web/scripts/dropouts-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/dropouts.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "dropouts.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.dropouts-test.mjs", import.meta.url);
writeFileSync(tmp, code);
const { DropoutLog, LinkDropWatch, dropText } = await import(tmp.href);
rmSync(tmp);

let fails = 0;
const check = (ok, what) => { console.log(`${ok ? "ok  " : "FAIL"} ${what}`); if (!ok) fails++; };

const log = new DropoutLog();
let changes = 0;
log.onChange(() => changes++);
const list = log.list;
log.add({ tick: 100, cause: "output" }, 1000);
log.add({ tick: 200, cause: "output", n: 2 }, 2500);
log.add({ tick: 300, cause: "plugins", track: "bass", plugin: "Pro-Q" }, 2600);
log.add({ tick: 400, cause: "plugins", track: "keys" }, 2700);
log.add({ tick: 900, cause: "output" }, 9000);
log.add({ tick: 5, cause: "output", n: 0 }, 9100);
check(log.list.length === 4, `close dropouts of one cause and track share a line: ${log.list.length} lines`);
check(log.list[0].n === 3 && log.list[0].tick === 100, "a merged line keeps where it started and counts all");
check(log.total() === 6, `total ${log.total()}`);
check(changes === 5, `listeners hear each real add (${changes})`);
const name = (id) => ({ bass: "Bass", keys: "Keys" })[id];
check(dropText(log.list[1], name) === "Bass: plug-ins came back late (heaviest: Pro-Q)", dropText(log.list[1], name));
check(dropText(log.list[2], name) === "Keys: plug-ins came back late", dropText(log.list[2], name));
check(dropText({ cause: "disk" }, name) === "A long file wasn't read from disk in time", "disk text");
for (let i = 0; i < 300; i++) log.add({ tick: i, cause: "memory" }, 20_000 + i * 5000);
check(log.list.length === 200 && log.list === list, "at most 200 lines, in the same array");
log.clear();
check(log.list.length === 0 && log.list === list, "Clear empties the same array");

const w = new LinkDropWatch();
check(JSON.stringify(w.take([{ track: "a", dropouts: 2 }, { track: "b", dropouts: 0 }])) === '[{"track":"a","n":2}]', "first counts");
check(JSON.stringify(w.take([{ track: "a", dropouts: 5 }])) === '[{"track":"a","n":3}]', "only what's new");
check(JSON.stringify(w.take([{ track: "a", dropouts: 1 }])) === '[{"track":"a","n":1}]', "a new Play counts from zero");
check(w.take([{ track: "a", dropouts: 1 }]).length === 0, "nothing new, nothing reported");

console.log(fails ? `${fails} failed` : "all passed");
process.exit(fails ? 1 : 0);

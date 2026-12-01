// Reads a saved .togeda with the page's own TypeScript reader and compares it with the Rust reader's dump.
// Usage: TOGEDA_DUMP=/path/to/dump node parity.mjs file.togeda
// Prints PASS (or the first differences, exit 1) and, on the last line, JSON of the TS clips: [id, track, s, o, n].
// Needs `pnpm install` at the repo root (see crates/project/README.md); the Rust test skips when it isn't there.
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
const HERE = dirname(fileURLToPath(import.meta.url));
const P = join(HERE, "../../project/parity");
const { load } = await import(join(P, "lib.mjs"));
const { dumpTs } = await import(join(P, "dump-ts.mjs"));
const { diff } = await import(join(P, "compare.mjs"));
const file = process.argv[2];
const lib = await load();
const ts = JSON.parse(JSON.stringify(await dumpTs(file, lib)));
const rs = JSON.parse(execFileSync(process.env.TOGEDA_DUMP, [file], { maxBuffer: 1 << 30 }).toString());
const d = diff(ts, rs);
await lib.close();
if (d.length) { console.log(`FAIL ${d.length} differences`); for (const [p, a, b] of d.slice(0, 12)) console.log(` ${p} ts=${JSON.stringify(a)} rust=${JSON.stringify(b)}`); process.exit(1); }
console.log("PASS");
console.log(JSON.stringify(ts.clips.map((c) => [c.id, c.span.t, c.span.s, c.span.o, c.span.n])));
process.exit(0);

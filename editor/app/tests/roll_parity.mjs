// Reads a saved .togeda with the page's own TypeScript reader, checks it against the Rust reader's dump (as parity.mjs),
// and prints on the last line the TS notes of the clip named by argv[3]: [[id, p, t, d, v, c], ...] sorted by id.
// Usage: TOGEDA_DUMP=/path/to/dump node roll_parity.mjs file.togeda "Riff 1"
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
const HERE = dirname(fileURLToPath(import.meta.url));
const P = join(HERE, "../../project/parity");
const { load } = await import(join(P, "lib.mjs"));
const { dumpTs } = await import(join(P, "dump-ts.mjs"));
const { diff } = await import(join(P, "compare.mjs"));
const [file, clip] = [process.argv[2], process.argv[3]];
const lib = await load();
const ts = JSON.parse(JSON.stringify(await dumpTs(file, lib)));
const rs = JSON.parse(execFileSync(process.env.TOGEDA_DUMP, [file], { maxBuffer: 1 << 30 }).toString());
const d = diff(ts, rs);
await lib.close();
if (d.length) { console.log(`FAIL ${d.length} differences`); for (const [p, a, b] of d.slice(0, 12)) console.log(` ${p} ts=${JSON.stringify(a)} rust=${JSON.stringify(b)}`); process.exit(1); }
console.log("PASS");
const c = ts.clips.find((x) => x.name === clip);
console.log(JSON.stringify((c?.notes ?? []).map((n) => [n.id, n.p, n.t, n.d, n.v, n.c]).sort((a, b) => (a[0] < b[0] ? -1 : 1))));
process.exit(0);

// Freezes the TypeScript model's answers as files next to the fixtures, so the Rust tests (crates/project/tests/golden.rs)
// need no Node. Run `node make-projects.mjs` first (it writes the start projects; their bytes change on every run, so run
// this after it, every time). Writes into crates/fixtures/parity:
//   <name>.dump.json        the TS model's canonical dump of <name>.togeda (what compare.mjs checks the Rust reader against)
//   edit/<name>.json        edit-parity.mjs's script run by the TS model on <name>.togeda: {peer, script, dump of the result}
//   scenario/*              edit-merge.mjs's merge, undo and 200-step cases: TS-written files and the TS answers
// Usage: node golden.mjs [dir=../../fixtures/parity]
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "./lib.mjs";
import { dumpTs } from "./dump-ts.mjs";
import { applyFile } from "./apply-ts.mjs";
import { script } from "./edit-parity.mjs";
import { collaboratorScript, manyScript, mergeScripts, undoScript } from "./scenarios.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const dir = process.argv[2] ?? join(HERE, "../../fixtures/parity");
const plain = (x) => JSON.parse(JSON.stringify(x));
const put = (rel, v) => { const p = join(dir, rel); mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, `${JSON.stringify(v)}\n`); };
const keep = (from, rel) => { const p = join(dir, rel); mkdirSync(dirname(p), { recursive: true }); copyFileSync(from, p); };
const tmp = mkdtempSync(join(tmpdir(), "golden-"));
const lib = await load();
try {
  const names = readdirSync(dir).filter((f) => f.endsWith(".togeda")).map((f) => f.replace(/\.togeda$/, "")).sort();
  const dumps = {};
  for (const n of names) { dumps[n] = plain(await dumpTs(join(dir, `${n}.togeda`), lib)); put(`${n}.dump.json`, dumps[n]); console.log(`dump ${n}`); }

  let k = 0;
  const run = async (file, steps, peer) => {
    const out = join(tmp, `${++k}.togeda`);
    const r = await applyFile(lib, file, steps, out, peer);
    return { out, vars: plain(r.vars), dump: plain(await dumpTs(out, lib)) };
  };

  // Edit parity: the script the page's Model runs, and what it makes.
  for (const n of ["demo", "midi", "mix", "tempo", "takes-session", "bare", "comments"]) {
    const steps = script(dumps[n]);
    const r = await run(join(dir, `${n}.togeda`), steps, 1000);
    put(`edit/${n}.json`, { peer: 1000, script: steps, dump: r.dump });
    console.log(`edit ${n}: ${steps.length} steps`);
  }

  // Scenarios, all on demo.togeda.
  const base = join(dir, "demo.togeda"), d0 = dumps.demo;
  // Merge: A (peer 1001) and B (peer 1002) edit concurrently; the TS replica that took B's file in is the answer.
  const { A, B } = mergeScripts(d0);
  const ta = await run(base, A, 1001), tb = await run(base, B, 1002);
  const merged = await run(ta.out, [{ op: "import", file: tb.out }], 1001);
  keep(ta.out, "scenario/merge-a.togeda"); keep(tb.out, "scenario/merge-b.togeda");
  put("scenario/merge.json", { a: { peer: 1001, script: A, file: "merge-a.togeda" }, b: { peer: 1002, script: B, file: "merge-b.togeda" }, dump: merged.dump });
  // Undo: Y (peer 1003) changes the same keys; X's steps run with Y's file coming in half way.
  const y = await run(base, collaboratorScript(d0), 1003);
  keep(y.out, "scenario/undo-y.togeda");
  const ux = undoScript(d0, "undo-y.togeda");
  const u = await run(base, undoScript(d0, y.out), 1001);
  put("scenario/undo.json", { peer: 1001, script: ux, vars: u.vars, dump: u.dump });
  // 200 steps.
  const many = manyScript(d0), m = await run(base, many, 1001);
  put("scenario/many.json", { peer: 1001, script: many, vars: m.vars, dump: m.dump });
  console.log("scenarios: merge, undo, many");
} finally { await lib.close(); rmSync(tmp, { recursive: true, force: true }); }
process.exit(0);

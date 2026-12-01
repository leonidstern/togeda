// Merge and undo tests across the two implementations.
//  1. Merge: from one snapshot a TypeScript replica and a Rust replica edit concurrently (same tracks, clips, sections, tempo),
//     then each imports the other's file. Both must converge: the four dumps (two readers x two replicas) are equal.
//  2. Undo: a replica makes steps, a collaborator's later change to the same keys comes in, and Undo must not put the old
//     value back ("kept"); TS and Rust must give the same files and the same undo results.
// Usage: node edit-merge.mjs [fixture.togeda]   (cargo build --release first)
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { load } from "./lib.mjs";
import { dumpTs } from "./dump-ts.mjs";
import { diff, dumpRust } from "./compare.mjs";
import { applyFile } from "./apply-ts.mjs";
import { APPLY, FIX, short } from "./edit-parity.mjs";
import { collaboratorScript, manyScript, mergeScripts, undoScript } from "./scenarios.mjs";

const plain = (x) => JSON.parse(JSON.stringify(x));
const lib = await load();
const dir = mkdtempSync(join(tmpdir(), "edit-merge-"));
let bad = 0, n = 0;
const say = (ok, what, d = []) => { n++; if (!ok) bad++; console.log(`${ok ? "PASS" : "FAIL"} ${what}`); for (const [p, a, b] of d.slice(0, 12)) console.log(`  ${p}\n    a: ${short(a)}\n    b: ${short(b)}`); };

let k = 0;
const tsRun = async (file, steps, peer) => { const out = join(dir, `${++k}-ts.togeda`); const r = await applyFile(lib, file, steps, out, peer); return { out, vars: plain(r.vars) }; };
const rsRun = (file, steps, peer) => {
  const out = join(dir, `${++k}-rs.togeda`), sc = `${out}.script.json`;
  writeFileSync(sc, JSON.stringify(steps));
  execFileSync(APPLY, [file, sc, out, String(peer)], { stdio: ["ignore", "inherit", "inherit"] });
  return { out, vars: JSON.parse(readFileSync(`${out}.vars.json`, "utf8")) };
};
/** All four reads of one file, to compare. */
const reads = async (f) => ({ ts: plain(await dumpTs(f, lib)), rs: dumpRust(f) });
const same = (what, a, b) => { const d = diff(a, b); say(!d.length, what, d); return !d.length; };

const base = process.argv[2] ?? join(FIX, "demo.togeda");
const d0 = dumpRust(base);
const t0 = d0.tracks[0].id, c0 = d0.clips[0];

// ---------- 1. merge ----------
const { A, B } = mergeScripts(d0);
for (const [what, ta, ra] of [["TS does A, Rust does B", A, B], ["TS does B, Rust does A", B, A]]) {
  const T = await tsRun(base, ta, 1001), R = rsRun(base, ra, 1002);
  const T2 = await tsRun(T.out, [{ op: "import", file: R.out }], 1001), R2 = rsRun(R.out, [{ op: "import", file: T.out }], 1002);
  const a = await reads(T2.out), b = await reads(R2.out);
  const ok = [same(`merge (${what}): TS replica, TS reader vs Rust reader`, a.ts, a.rs), same(`merge (${what}): Rust replica, TS reader vs Rust reader`, b.ts, b.rs), same(`merge (${what}): both replicas converge`, a.rs, b.rs)];
  if (ok.every(Boolean)) {
    const x = a.rs;
    say(x.tracks.some((t) => t.name === "A track") && x.tracks.some((t) => t.name === "B track") && x.markers.length >= d0.markers.length + 2 && x.comments.length >= 2, `merge (${what}): both sides' tracks, sections and comments are in`);
  }
}

// ---------- 2. undo ----------
// Y is a collaborator (TS, peer 1003) who changes the same keys from the same snapshot.
const Y = await tsRun(base, collaboratorScript(d0), 1003);
const ux = undoScript(d0, Y.out);
const Tu = await tsRun(base, ux, 1001), Ru = rsRun(base, ux, 1001);
same("undo: same results from TS and Rust (names, kept counts)", Tu.vars, Ru.vars);
const ur = { ts: await reads(Tu.out), rs: await reads(Ru.out) };
same("undo: TS-written and Rust-written files read the same (TS reader)", ur.ts.ts, ur.rs.ts);
same("undo: TS-written and Rust-written files read the same (Rust reader)", ur.ts.rs, ur.rs.rs);
const v = Ru.vars, after = ur.rs.rs;
say(v.n1 === "Add Marker" && v.u1?.name === "Add Marker" && v.u1.kept === 0, "undo: names the step it takes back, nothing to keep for the marker");
say(v.u2?.name === "Move Clip" && v.u2.kept > 0, `undo: the clip move keeps the collaborator's newer span (kept ${v.u2?.kept})`);
say(v.u3?.name === "Rename Track" && v.u3.kept > 0, `undo: the rename keeps the collaborator's newer name (kept ${v.u3?.kept})`);
say(after.tracks.find((t) => t.id === t0)?.name === "Y name" || v.r1 !== null, "undo: the collaborator's name is still there after Undo");
say(!after.markers.some((m) => m.name === "X mark") || v.r1?.name === "Add Marker", "undo: the marker went with its step (and Redo brings it back)");

// 200 steps and Undo's own limits
const many = manyScript(d0);
const Tm = await tsRun(base, many, 1001), Rm = rsRun(base, many, 1001);
same("undo: 230 steps keep 200 (TS and Rust agree)", Tm.vars, Rm.vars);
say(Rm.vars.n?.[0] === 200, `undo: history is capped at 200 steps (Rust: ${Rm.vars.n?.[0]})`);

await lib.close();
console.log(`${n - bad}/${n} checks passed`);
process.exit(bad ? 1 : 0);

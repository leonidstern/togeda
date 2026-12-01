// Write time and file size on the big fixture (editor/fixtures/big.togeda: 100 tracks, 5,000 clips), TypeScript model vs the Rust
// Editor, with the same script; also checks that both write the same project. Usage: node edit-bench.mjs [big.togeda] [runs=3]
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { performance } from "node:perf_hooks";
import { load } from "./lib.mjs";
import { dumpTs } from "./dump-ts.mjs";
import { diff, dumpRust } from "./compare.mjs";
import { Runner, fix } from "./apply-ts.mjs";
import { readFileSync } from "node:fs";
import { APPLY, short } from "./edit-parity.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const big = process.argv[2] ?? join(HERE, "../../fixtures/big.togeda");
const runs = +(process.argv[3] ?? 2);
const d = dumpRust(big);
const clips = d.clips.filter((c) => !c.midi);
const pickN = (n) => clips.slice(0, n);
const steps = [
  { op: "tx", name: "Move 1000 clips", ops: [{ op: "placeClips", moves: pickN(1000).map((c) => ({ id: c.id, span: { ...c.span, s: c.span.s + 960 } })) }] },
  { op: "tx", name: "Gain 500 clips", ops: pickN(500).map((c) => ({ op: "setClip", id: c.id, gainDb: -3 })) },
  { op: "tx", name: "Split 500 clips", ops: [{ op: "split", ids: clips.slice(1000, 1500).map((c) => c.id), tick: 0 }] },
  { op: "tx", name: "Delete 300 clips", ops: [{ op: "softDelete", ids: clips.slice(2000, 2300).map((c) => c.id) }] },
  { op: "tx", name: "Mix 100 tracks", ops: d.tracks.map((t, i) => ({ op: "setTrack", id: t.id, volumeDb: -(i % 12), pan: ((i % 9) - 4) / 8 })) },
  { op: "tx", name: "Add 20 tracks", ops: Array.from({ length: 20 }, (_, i) => ({ op: "addTrack", name: `New ${i}` })) },
];
// One call for many clips (a call per clip would re-read the song each time): split at a shared tick.
steps[2].ops = [{ op: "split", ids: clips.slice(1000, 1500).map((c) => c.id), tick: 3840 * 40 }];
steps[2].name = "Split 500 clips at one tick";

const dir = mkdtempSync(join(tmpdir(), "edit-bench-"));
mkdirSync(join(dir, "ts")); mkdirSync(join(dir, "rs"));
const sc = join(dir, "s.json");
writeFileSync(sc, JSON.stringify(steps));
const med = (a) => [...a].sort((x, y) => x - y)[a.length >> 1];

const lib = await load();
const { loro, songFile } = lib;
const tsT = { open: [], run: [], save: [] }, rsT = { open: [], run: [], save: [] };
let tsOut = join(dir, "ts", "big.togeda"), rsOut = join(dir, "rs", "big.togeda");
for (let i = 0; i < runs; i++) {
  // TypeScript: read the file, apply the script through Model + Undo, write the file.
  let t = performance.now();
  const parts = await songFile.readSongFile(new Uint8Array(readFileSync(big)));
  const doc = new loro.LoroDoc();
  doc.import(parts.song); doc.setPeerId(1000);
  const restore = fix(1_700_000_000_000, 1_000_000);
  const r = new Runner(lib, doc);
  tsT.open.push(performance.now() - t);
  t = performance.now();
  await r.run(steps);
  doc.commit();
  tsT.run.push(performance.now() - t);
  t = performance.now();
  const blob = songFile.songFileBlob({ project: parts.project ?? "00000000-0000-0000-0000-000000000000", name: parts.name ?? "big", song: doc.export({ mode: "snapshot" }), comments: null, plugins: parts.plugins, versions: parts.versions });
  writeFileSync(tsOut, new Uint8Array(await blob.arrayBuffer()));
  tsT.save.push(performance.now() - t);
  restore();
  // Rust: the same, timed inside the process.
  const out = execFileSync(APPLY, [big, sc, rsOut, "1000"], { env: { ...process.env, APPLY_TIMES: "1" }, stdio: ["ignore", "pipe", "pipe"] });
  void out;
}
// Rust prints its times on stderr: run once more capturing it for each run.
for (let i = 0; i < runs; i++) {
  const { spawnSync } = await import("node:child_process");
  const p = spawnSync(APPLY, [big, sc, rsOut, "1000"], { env: { ...process.env, APPLY_TIMES: "1" }, encoding: "utf8" });
  if (i === 0) console.log(p.stderr.trim());
  const j = JSON.parse(p.stderr.trim().split("\n").pop());
  rsT.open.push(j.open); rsT.run.push(j.run); rsT.save.push(j.save);
}
const row = (n, o) => `${n.padEnd(6)} open ${med(o.open).toFixed(0).padStart(6)} ms   edits ${med(o.run).toFixed(0).padStart(6)} ms   save ${med(o.save).toFixed(0).padStart(6)} ms`;
console.log(`${clips.length} clips, ${d.tracks.length} tracks; script: ${steps.map((s) => s.name).join(", ")}`);
console.log(row("TS", tsT));
console.log(row("Rust", rsT));
console.log(`file size: start ${statSync(big).size} B, TS ${statSync(tsOut).size} B, Rust ${statSync(rsOut).size} B`);
const a = JSON.parse(JSON.stringify(await dumpTs(tsOut, lib))), b = dumpRust(rsOut);
const df = diff(a, b);
console.log(df.length ? `DIFFERENT: ${df.length} differences` : "same project written by both (empty diff)");
for (const [p, x, y] of df.slice(0, 10)) console.log(`  ${p}\n    ts:   ${short(x)}\n    rust: ${short(y)}`);
await lib.close();
process.exit(df.length ? 1 : 0);

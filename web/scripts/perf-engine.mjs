// How fast the C++ engine is: local-tests' performance stage (perf-stage.sh) and the nightly record it in perf.json
// beside the other numbers, so perf-compare flags a slowdown night to night. player_bench (a 100 x 50 song through
// the player, a bounce, loudness meters, encoders and the resampler; best of 7 runs by best.sh) and round2_bench's
// snap, swap, stems, warp, stream, decode, lanes and longpeaks (a 2-hour file's peaks; best of 3 runs a row), and in a
// full native build native-edit-bench (the engine while editing). Times are microseconds and milliseconds,
// lower is better. Each row's output hash goes to the detail: a changed hash means the samples changed, not the speed.
// About 2 min once built; no screen or plug-in needed.
//
//   PERF_JSON=<file> node web/scripts/perf-engine.mjs
//   ENGINE_BUILD=<dir>      engine build tree (default <repo>/build-perf-engine, made here, Release, engine only)
//   ENGINE_BUILD_READY=1    the tree already has both benches: don't run cmake
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { metric, record } from "./perf-lib.mjs";

const ROOT = fileURLToPath(new URL("../..", import.meta.url));
const BUILD = process.env.ENGINE_BUILD ? resolve(ROOT, process.env.ENGINE_BUILD) : join(ROOT, "build-perf-engine");
const env = { LC_ALL: "C.UTF-8", ...process.env }; // cmake's tar extraction needs a UTF-8 locale
const run = (cmd, args, opt = {}) => execFileSync(cmd, args, { cwd: ROOT, env, encoding: "utf8", maxBuffer: 1 << 26, stdio: ["ignore", "pipe", "inherit"], ...opt });

if (process.env.ENGINE_BUILD_READY !== "1") {
  console.log("building the engine benches (release)…");
  if (!existsSync(join(BUILD, "build.ninja"))) run("cmake", ["-S", "native", "-B", BUILD, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release", "-DTOGEDA_ENGINE_ONLY=ON"]);
  run("cmake", ["--build", BUILD, "--target", "player_bench", "round2_bench"]);
  // engine_bench (the engine spec's budgets, docs/specs/engine-behavior.md) once it's in the tree.
  try { run("cmake", ["--build", BUILD, "--target", "engine_bench"], { stdio: ["ignore", "pipe", "ignore"] }); } catch { /* not in this tree yet */ }
}
const bin = (n) => join(BUILD, n);

const metrics = {}, hashes = {};
const add = (name, v, unit, noise, hash) => {
  metrics[name] = metric(v, unit, "lower", noise);
  if (hash) hashes[name] = hash;
};
const need = {}; // metrics each bench must give, or the run fails

// player_bench: 7 runs, the lowest median and total per row.
{
  const out = run(join(ROOT, "native/tests/engine/bench/best.sh"), [bin("player_bench")]);
  for (const m of out.matchAll(/^(\w+)\s+best median\s+([\d.]+) us\s+best total\s+([\d.]+) ms\s+hash (\w+)/gm)) {
    add(`player ${m[1]} median`, Number(m[2]), "us", 3, m[4]);
    add(`player ${m[1]} total`, Number(m[3]), "ms", 20);
  }
  need.player = ["player play median", "player bounce median"];
}

// round2_bench: three runs each, the lowest time per row. Rows are "name  12.3 ms  hash ..", swap's "name 12.3 us",
// lanes' "prepare median 12.3 us ... total 12.3 ms".
const ROUNDS = 3;
const parse = (sub, out) => {
  const rows = [];
  for (const l of out.split("\n")) {
    let m;
    if ((m = l.match(/^\s*(\S.*?)\s+([\d.]+) ms\s+hash ([0-9a-f]{16})/))) rows.push([`${sub} ${m[1]}`, Number(m[2]), "ms", 5, m[3]]);
    else if ((m = l.match(/^(block|swapped same|swapped changed|block after)\s+([\d.]+) us/))) rows.push([`${sub} ${m[1]}`, Number(m[2]), "us", 3]);
    else if ((m = l.match(/^(prepare|process) median\s+([\d.]+) us.*total\s+([\d.]+) ms/))) {
      rows.push([`${sub} ${m[1]} median`, Number(m[2]), "us", 3], [`${sub} ${m[1]} total`, Number(m[3]), "ms", 20]);
    } else if ((m = l.match(/^hash ([0-9a-f]{16})/))) rows.push([`${sub} hash`, null, null, 0, m[1]]);
  }
  return rows;
};
const subs = { snap: ["snap parse"], swap: ["swap block"], stems: ["stems stems"], warp: ["warp complex"], stream: ["stream stream work"], decode: ["decode flacenc 48000"], lanes: ["lanes process median"], longpeaks: ["longpeaks peaks 2 h"] };
for (const [sub, expect] of Object.entries(subs)) {
  const best = new Map();
  for (let i = 0; i < ROUNDS; i++) {
    for (const [name, v, unit, noise, hash] of parse(sub, run(bin("round2_bench"), [sub]))) {
      const b = best.get(name);
      if (!b) best.set(name, { v, unit, noise, hash });
      else if (v !== null && v < b.v) b.v = v;
    }
  }
  for (const [name, b] of best) {
    if (b.v === null) hashes[name] = b.hash; else add(name, b.v, b.unit, b.noise, b.hash);
  }
  need[sub] = expect;
}

// engine_bench prints one JSON line per measure ({"bench":"EB-B1","mean_us","p99_us","budget_us","ok"}); a missed
// budget is a flag in the summary, like any slowdown, not a failure.
const budgets = [];
if (existsSync(bin("engine_bench"))) {
  for (const line of run(bin("engine_bench"), []).split("\n")) {
    let r; try { r = JSON.parse(line); } catch { continue; }
    if (!r?.bench) continue;
    if (Number.isFinite(r.mean_us)) metrics[`${r.bench} mean`] = metric(r.mean_us, "us", "lower", 3);
    if (Number.isFinite(r.p99_us)) metrics[`${r.bench} p99`] = metric(r.p99_us, "us", "lower", 10);
    if (r.ok === false) budgets.push(`${r.bench} over its budget: mean ${r.mean_us} us, budget ${r.budget_us} us`);
  }
  for (const b of budgets) console.log(process.env.GITHUB_ACTIONS ? `::warning title=Engine budget::${b}` : `BUDGET ${b}`);
}

// native-edit-bench (bench gaps 6, Leo 2026-12-07): the engine while the person edits, a new snapshot every 30 ms on a
// 100-track, 5,000-clip project played from disk. Only in full native builds (it needs the Bridge core: the nightly's
// build-nightly), so an engine-only tree skips it. native-load-bench stays by hand: it takes every core.
// Two runs of the same build on the busy Mac Studio (2026-12-07) moved setSong's median 0.9 ms and a cycle's 70 us.
if (existsSync(bin("native-edit-bench"))) {
  const out = run(bin("native-edit-bench"), ["100", "50", "8", "16"]);
  const line = (head, re) => { const l = out.split("\n").find((x) => x.startsWith(head) && re.test(x)); return l ? l.match(re) : null; };
  const set = line("setSong", /median\s+([\d.]+) ms\s+p99\s+([\d.]+) ms/);
  const edit = line("render editing", /median\s+([\d.]+) us\s+p99\s+([\d.]+) us/);
  const msg = line("message", /^message\s+([\d.]+) ms/);
  const cpu = line("editing", /([\d.]+)% of a core, playing and editing/);
  if (set) { metrics["edit setSong median"] = metric(Number(set[1]), "ms", "lower", 1); metrics["edit setSong p99"] = metric(Number(set[2]), "ms", "lower", 3); }
  if (edit) { metrics["edit render cycle median"] = metric(Number(edit[1]), "us", "lower", 80); metrics["edit render cycle p99"] = metric(Number(edit[2]), "us", "lower", 200); }
  if (msg) metrics["edit message"] = metric(Number(msg[1]), "ms", "lower", 0.5);
  if (cpu) metrics["edit CPU while editing"] = metric(Number(cpu[1]), "%", "lower", 5);
  // Waste (Leo 2026-12-07): what the engine burns doing nothing new, stopped and playing with no edits (the pager,
  // publisher, link and warp threads).
  const idle = line("idle", /([\d.]+)% of a core, stopped/), playing = line("playing", /([\d.]+)% of a core, playing$/m);
  if (idle) metrics["engine CPU stopped"] = metric(Number(idle[1]), "%", "lower", 0.5);
  if (playing) metrics["engine CPU playing, no edits"] = metric(Number(playing[1]), "%", "lower", 2);
  need.edit = ["edit setSong median", "edit render cycle median"];
}

for (const [k, m] of Object.entries(metrics)) console.log(`${k}: ${m.v} ${m.unit}`);
const missing = Object.values(need).flat().filter((k) => metrics[k]?.v == null);
if (missing.length || !Object.keys(metrics).length) { console.error(`FAIL: an engine bench gave no number: ${missing.join(", ")}`); process.exitCode = 1; }
record("engine", metrics, { hashes, budgets });

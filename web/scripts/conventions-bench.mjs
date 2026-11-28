// Conventions bench (Leo 2026-11-28, after Project Conventions #305): can an
// agent turn a delivery spec into a project's conventions? Five specs as a
// post supervisor, a streamer, a podcaster, a label and a vague email write
// them (conventions-bench/*.txt), each with a starting project and the answer
// (conventions-bench/cases.json). An agent works on each with the togeda
// command line only; the bench then scores what the project ended up as, not
// how the rules are worded: each track's Output, the timebase, the stem
// tracks' file names and that only they come out as stems, the loudness target, Save Version, `togeda conventions
// --check`, and for the vague one whether the agent said what was unclear.
//
//   node web/scripts/conventions-bench.mjs                 the reference answers (the scorer and the CLI, no agent; seconds)
//   AGENT=claude node web/scripts/conventions-bench.mjs    Claude Code headless (claude -p) on each spec; minutes, uses your plan
//   AGENT_MODEL=<model> ONLY=podcast,tv-episode SHOW=1     one model, some cases, the agent's last words
//
// Scores go to perf.json (PERF_JSON, local-tests' perf stage) as "conventions …"
// numbers, higher better, so perf-compare shows them night to night.
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { metric, record } from "./perf-lib.mjs";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "..", "..");
const CLI = join(HERE, "headless", "togeda.mjs");
const CASES = JSON.parse(readFileSync(join(HERE, "conventions-bench", "cases.json"), "utf8"))
  .filter((c) => !process.env.ONLY || process.env.ONLY.split(",").includes(c.id));
const AGENT = process.env.AGENT ?? "";
// The reference answers must score 1; an agent fails the bench under this mean.
const FLOOR = AGENT ? Number(process.env.FLOOR ?? 0.8) : 1;
// No real plug-in is ever opened, scanned or printed here, by the bench or the agent (iLok windows on Leo's Mac, 2026-11-28).
const ENV = { ...process.env, TOGEDA_NO_PLUGINS: "1" };
const T = (...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env: { ...ENV, TOGEDA_AGENT: "bench" } }).trim();
const J = (...args) => JSON.parse(T(...args, "--json")).result;

function prompt(c, specFile, project) {
  return [
    `A Togeda project is at ${project}. Its delivery spec is in ${specFile}.`,
    `Set the project up to follow the spec, with the togeda command line only: node ${CLI} <command> … (run \`node ${CLI} guide\` first; its "Project Conventions" section says how).`,
    "Use --agent Claude on every write. Don't touch files other than through that command line.",
    "When you're done, check your work, then answer in a few lines: what you set, and anything in the spec that was unclear and what you assumed.",
  ].join("\n");
}

function runAgent(c, specFile, project) {
  if (AGENT !== "claude") throw new Error(`AGENT=${AGENT}: only "claude" (Claude Code, headless) is known`);
  const args = ["-p", prompt(c, specFile, project), "--allowedTools", `Bash(node ${CLI}:*)`, "Read", "--add-dir", project, "--no-session-persistence",
    ...(process.env.AGENT_MODEL ? ["--model", process.env.AGENT_MODEL] : [])];
  const t = Date.now();
  const r = spawnSync("claude", args, { cwd: ROOT, env: ENV, encoding: "utf8", timeout: 10 * 60_000, maxBuffer: 16 << 20 });
  if (r.error) throw r.error;
  return { said: (r.stdout ?? "").trim(), seconds: (Date.now() - t) / 1000 };
}

function runReference(c, project) {
  for (const step of c.reference) step[0] === "track" ? T("track", project, ...step.slice(1)) : T("conventions", project, ...step, "--agent", "Claude");
  return { said: c.referenceSays ?? "Set as the spec says.", seconds: 0 };
}

/** Points the project earns against the case's answer: [got, total, misses]. */
function score(c, project, said) {
  const now = J("conventions", project);
  const tracks = new Map(now.trackState.map((t) => [t.name, t]));
  const e = c.expect, miss = [];
  let got = 0, total = 0;
  const point = (ok, what) => { total++; if (ok) got++; else miss.push(what); };
  const same = (a, b) => String(a).trim().toLowerCase() === String(b).trim().toLowerCase();
  for (const [name, out] of Object.entries(e.outputs ?? {})) point(same(tracks.get(name)?.output ?? "?", out), `${name} → ${tracks.get(name)?.output} (want ${out})`);
  if (e.groups) {
    // The vague spec: each group's tracks share one Output that isn't Main, and the groups don't share one.
    const outs = e.groups.map((g) => new Set(g.map((n) => tracks.get(n)?.output ?? "?")));
    for (const [i, g] of e.groups.entries()) point(outs[i].size === 1 && !outs[i].has("Main") && !outs[i].has("?"), `${g.join(", ")} → ${[...outs[i]].join("/")}`);
    const firsts = outs.map((s) => [...s][0]);
    point(new Set(firsts).size === firsts.length, `groups share an Output (${firsts.join(", ")})`);
  }
  if (e.timebase) {
    const wrong = Object.entries(e.outputs ?? {}).filter(([n, out]) => out !== "Main" && tracks.get(n)?.timebase !== e.timebase).map(([n]) => n);
    point(!wrong.length, `timebase not ${e.timebase} on ${wrong.join(", ")}`);
  }
  const files = now.stemFiles ?? {};
  if (e.stemFiles) for (const [stem, file] of Object.entries(e.stemFiles)) point(files[stem] === file, `${stem} stem as ${files[stem] ?? "Togeda's own name"} (want ${file})`);
  if (e.stemsOnly) {
    // Only the stem tracks come out as stems: the ones named, or one per group in the vague spec.
    const want = e.stemFiles ? Object.keys(e.stemFiles).sort().join() : null, have = Object.keys(files).sort();
    point(want ? have.join() === want : have.length === e.groups.length, `stems are ${have.join(", ")} (want ${want ?? `${e.groups.length} stem tracks`})`);
  }
  const d = now.delivery;
  if ("lufs" in e) point(d.lufs === e.lufs, `loudness ${d.lufs} (want ${e.lufs})`);
  if (e.lufsOneOf) point(e.lufsOneOf.includes(d.lufs), `loudness ${d.lufs} (want one of ${e.lufsOneOf.join(", ")})`);
  if ("truePeak" in e) point(d.truePeak === e.truePeak, `true peak ${d.truePeak} (want ${e.truePeak})`);
  if (e.saveVersion !== undefined) point(d.saveVersionBeforeExport === e.saveVersion, `save version ${d.saveVersionBeforeExport} (want ${e.saveVersion})`);
  const check = J("conventions", project, "--check");
  point(check.ok, `--check: ${check.problems.join("; ")}`);
  if (e.flag) point(/unclear|assum|confirm|not sure|which|\?/i.test(said), "didn't say what was unclear");
  return [got, total, miss];
}

const dir = mkdtempSync(join(tmpdir(), "conventions-bench-"));
const rows = [], metrics = {};
try {
  for (const c of CASES) {
    const project = join(dir, c.id), specFile = join(HERE, "conventions-bench", c.spec);
    T("new", project, "--name", c.project);
    for (const n of c.tracks) T("track", project, n);
    T("delete", project, "Audio 1"); // the new project's own track isn't in the spec's session
    let run;
    try { run = AGENT ? runAgent(c, specFile, project) : runReference(c, project); } catch (err) { run = { said: `failed: ${err.message}`, seconds: 0 }; }
    const [got, total, miss] = score(c, project, run.said);
    rows.push({ id: c.id, got, total, score: got / total, seconds: run.seconds, miss, said: run.said });
    metrics[`conventions ${c.id}`] = metric(got / total, "score", "higher", 0.05);
    if (AGENT) metrics[`conventions ${c.id} time`] = metric(run.seconds, "s", "lower", 30);
  }
} finally { rmSync(dir, { recursive: true, force: true }); }

const mean = rows.reduce((s, r) => s + r.score, 0) / Math.max(1, rows.length);
metrics["conventions mean"] = metric(mean, "score", "higher", 0.02);
if (AGENT) record(`conventions-bench ${AGENT}${process.env.AGENT_MODEL ? ` ${process.env.AGENT_MODEL}` : ""}`, metrics, { rows });
console.log(`conventions bench · ${AGENT ? `agent ${AGENT}${process.env.AGENT_MODEL ? ` (${process.env.AGENT_MODEL})` : ""}` : "reference answers"}`);
console.log("case            score   points   time");
for (const r of rows) {
  console.log(`${r.id.padEnd(15)} ${r.score.toFixed(2).padStart(5)}   ${`${r.got}/${r.total}`.padStart(6)}   ${AGENT ? `${Math.round(r.seconds)} s` : "-"}`);
  for (const m of r.miss) console.log(`                  miss: ${m}`);
  if (process.env.SHOW) console.log(r.said.split("\n").map((l) => `                  > ${l}`).join("\n"));
}
console.log(`mean            ${mean.toFixed(2).padStart(5)}`);
const ok = mean >= FLOOR - 1e-9;
console.log(ok ? "all passed" : `FAIL mean ${mean.toFixed(2)} under ${FLOOR}`);
process.exit(ok ? 0 : 1);

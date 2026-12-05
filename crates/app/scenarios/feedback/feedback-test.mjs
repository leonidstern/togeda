// Feedback becomes a failing test (option 9 of the agentic UI testing page): Send Feedback's trace (commands, keys,
// presses and what each changed; editor_core::trace) turned into a `shots --test` script that does the same in the
// offscreen editor on a fresh Demo Song. An agent finishes the draft (the steps the trace can't hold, and the check of
// what should have happened) until the script fails on main for the reason the person wrote; the fix's PR moves it to
// crates/app/scenarios/, where run.sh keeps it passing.
//
//   node feedback-test.mjs draft <feedback> [--id N] [--out file.test]   the draft script (stdout without --out)
//   node feedback-test.mjs check <file.test> [--runs N]                  exit 0 only when it fails at an expect: line
//                                                                        (in any of N runs: a bug that comes and goes)
//   node feedback-test.mjs --verify                                      sample.test's trace, drafted, does the same
//
// <feedback> is one item of `GET /v1/feedback` (body + context), that whole list with --id, the context alone, or
// the trace's lines as text (`shots … trace:<name>` writes them). Build first:
//   cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject
import { readFileSync, writeFileSync, mkdtempSync, rmSync, copyFileSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join, dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../../../..");
const BIN = join(ROOT, "target/release");
const RUN = join(ROOT, "crates/app/scenarios/run.sh");

/// The feedback's words and trace lines, from whichever shape was given.
export function feedbackOf(text, id) {
  let v;
  try { v = JSON.parse(text); } catch { return { body: "", lines: text.split("\n").filter((l) => l.trim()) }; }
  if (Array.isArray(v?.feedback)) {
    const it = v.feedback.find((f) => String(f.id) === String(id));
    if (!it) throw new Error(id == null ? "a list of feedback: say which with --id N" : `no feedback ${id} in the list`);
    v = it;
  }
  const ctx = v.context ?? v;
  const earlier = ctx.session?.lines ?? [];
  const lines = [...earlier, ...(ctx.events ?? [])];
  if (!lines.length) throw new Error("no trace lines in it (Send Feedback without \"Where you are\"?)");
  return { body: v.body ?? "", lines, names: ctx.names };
}

const LINE = /^(\d\d:\d\d:\d\d) (\S+) (.*?)((?: ![a-z-]+)*)( ×(\d+) to \d\d:\d\d:\d\d)?$/;
/// A trace line: its kind, what, what it changed ("→ …"), its flags, and how many times it came in a row (compact
/// folds repeats into " ×3 to 13:02:50", after the flags).
export function parse(l) {
  const m = l.match(LINE);
  if (!m) return { kind: "", what: l, saw: "", flags: [], times: 1 };
  const [, , kind, rest, fl, , n] = m;
  const [what, saw = ""] = rest.split(" → ");
  return { kind, what, times: +(n ?? 1), saw, flags: fl.trim().split(/\s+/).filter(Boolean).map((f) => f.slice(1)) };
}

/// The steps a trace line was made by, or none (what the window said or did on its own goes in as a comment).
export function stepsOf(e) {
  switch (e.kind) {
    case "cmd": case "cmd-off": return [`do:${e.what}`];
    case "key": return [`key:${e.what}`];
    case "press": {
      // "#timeline at 924,459 to 1028,459 right twice with shift": a drag when it says where it let go.
      const m = e.what.match(/ at (-?\d+),(-?\d+)(?: to (-?\d+),(-?\d+))?( right)?( twice)?(?: with (\S+))?$/);
      if (!m) return [];
      const [, x, y, x2, y2, right, twice, keys] = m;
      if (x2 != null) return [`drag:${x},${y},${x2},${y2}`].concat(right || twice || keys ? [`# (it began${right ?? ""}${twice ?? ""}${keys ? ` with ${keys}` : ""}: a drag step presses plainly)`] : []);
      if (right) return [`right:${x},${y}`];
      if (twice) return [`dbl:${x},${y}`];
      const k = keys?.split("-") ?? [];
      if (k.length === 1 && ["shift", "cmd", "alt"].includes(k[0])) return [`${k[0]}:${x},${y}`];
      return [`click:${x},${y}`].concat(k.length ? [`# (with ${keys} held: no step presses with those together)`] : []);
    }
    case "scroll": {
      const m = e.what.match(/(-?\d+)px-wheel/);
      return m ? [`# scroll ${e.what}: write it as scroll:x,y,0,${-m[1]} over the part it names`] : [];
    }
    default: return [];
  }
}

/// The draft: a header, each line's steps with what the trace saw it do, then the bug to check.
export function draft({ body, lines }) {
  const out = [
    `# From feedback: ${body.replace(/\s+/g, " ").trim() || "(no words)"}`,
    "# A draft from its trace (feedback-test.mjs draft). To finish it: make the steps reach the same state on the Demo Song",
    "# (names over numbers: `targets` lists them; ids in the trace are the person's project's, not these), then end with",
    "# the expect: of what should have happened, so the script fails on main the way the person saw.",
    "open: Demo Song", "size: 1440x900", "",
  ];
  let flagged = null;
  for (const l of lines) {
    const e = parse(l);
    if (!e.kind) { out.push(`# ${l}`); continue; }
    const steps = stepsOf(e);
    const note = `${e.kind} ${e.what}${e.saw ? ` → ${e.saw}` : ""}${e.flags.length ? ` !${e.flags.join(" !")}` : ""}`;
    if (steps.length) {
      out.push(`# trace: ${note}`);
      for (let i = 0; i < (steps[0].startsWith("#") ? 1 : e.times); i++) out.push(...steps);
    } else if (e.kind === "edit" || e.kind === "sheet" || e.kind === "status" || e.kind === "error" || e.kind === "play" || e.kind === "view") {
      out.push(`#   ${note}`);
    } else {
      out.push(`#   (${note})`);
    }
    if (e.flags.length && !flagged) flagged = note;
  }
  out.push("", flagged ? `# The trace flags: ${flagged}` : "# The trace flags nothing: the words say what went wrong.",
    "# expect:<readout><op><value>   ← what should have been true here (state lists the readouts)");
  return out.join("\n") + "\n";
}

/// Runs a script on a fresh Demo Song (run.sh); the line it printed.
function runScript(file) {
  const r = spawnSync(RUN, [resolve(file)], { env: { ...process.env, NO_BUILD: "1" }, encoding: "utf8" });
  return (r.stdout || "").trim().split("\n").pop() ?? "";
}

/// Kinds of trace lines a person's input makes, in order (what a replay must make again).
const inputs = (lines) => lines.map(parse).filter((e) => ["cmd", "cmd-off", "key", "press"].includes(e.kind)).flatMap((e) => Array(e.times).fill(`${e.kind} ${e.what}`));

const [cmd, ...args] = process.argv.slice(2);
if (cmd === "draft") {
  const file = args.find((a, i) => !a.startsWith("--") && !["--id", "--out"].includes(args[i - 1]));
  const opt = (k) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
  if (!file) { console.error("usage: feedback-test.mjs draft <feedback> [--id N] [--out file.test]"); process.exit(2); }
  const text = draft(feedbackOf(readFileSync(file, "utf8"), opt("--id")));
  if (opt("--out")) { writeFileSync(opt("--out"), text); console.log(`wrote ${opt("--out")}`); } else process.stdout.write(text);
} else if (cmd === "check") {
  const file = args.find((a, i) => !a.startsWith("--") && args[i - 1] !== "--runs");
  const runs = Math.max(1, +(args[args.indexOf("--runs") + 1] ?? 1) || 1);
  if (!file) { console.error("usage: feedback-test.mjs check <file.test> [--runs N]"); process.exit(2); }
  if (!/^expect:/m.test(readFileSync(file, "utf8"))) { console.log(`not yet: ${file} has no expect: line, so nothing can fail`); process.exit(1); }
  // Each run on its own fresh Demo Song: a bug that comes and goes shows in some of them.
  const seen = { failed: [], passed: 0, broken: [] };
  for (let i = 0; i < runs; i++) {
    const line = runScript(file);
    if (/^ok/.test(line)) seen.passed++;
    else if (/line \d+: expect:/.test(line)) seen.failed.push(line);
    else seen.broken.push(line);
  }
  const of = runs > 1 ? ` (${seen.failed.length} of ${runs} runs failed at their check, ${seen.passed} passed${seen.broken.length ? `, ${seen.broken.length} stopped early` : ""})` : "";
  if (seen.failed.length) { console.log(`reproduced: it fails at its check, as a feedback test should until the fix${of}\n${seen.failed[0]}`); process.exit(0); }
  if (seen.broken.length) { console.log(`broken: it stops before its check (a step the Demo Song can't do)${of}\n${seen.broken[0]}`); process.exit(1); }
  console.log(`not reproduced: it passes on this build${of}`); process.exit(1);
} else if (cmd === "--verify") {
  // sample.test's steps leave a trace; its draft, run again, must leave the same input lines and pass where it should.
  const tmp = mkdtempSync(join(tmpdir(), "feedback-test-"));
  try {
    const one = (src, name) => {
      execFileSync(join(BIN, "mkproject"), [join(tmp, name), "--demo"], { stdio: "ignore" });
      const t = join(tmp, name, `${name}.test`);
      writeFileSync(t, readFileSync(src, "utf8").replace(/^open: .*$/m, "open: Demo Song") + "trace:trace\n");
      const r = spawnSync(join(BIN, "shots"), ["--test", t], { env: { ...process.env, HOME: join(tmp, name) }, encoding: "utf8" });
      if (!/^ok/.test(r.stdout)) throw new Error(`${name}: ${r.stdout.trim() || r.stderr.trim()}`);
      return readFileSync(join(tmp, name, `${name}.shots`, "trace.txt"), "utf8").split("\n").filter(Boolean);
    };
    const first = one(join(HERE, "sample.test"), "sample");
    const d = join(tmp, "draft.test");
    writeFileSync(d, draft({ body: "verify", lines: first }));
    const again = one(d, "draft");
    const [a, b] = [inputs(first), inputs(again)];
    const same = a.length === b.length && a.every((x, i) => x === b[i]);
    console.log(`${same ? "ok  " : "FAIL"} sample: ${a.length} inputs in its trace, the draft's replay makes ${b.length}${same ? ", the same" : `\n  was: ${a.join(" | ")}\n  now: ${b.join(" | ")}`}`);
    // check: a draft with a check that holds isn't a repro; one that can't hold is.
    copyFileSync(d, join(tmp, "holds.test"));
    writeFileSync(join(tmp, "holds.test"), readFileSync(d, "utf8") + "expect:view=arrangement\n");
    writeFileSync(join(tmp, "fails.test"), readFileSync(d, "utf8") + "expect:view=session\n");
    const holds = runScript(join(tmp, "holds.test")), fails = runScript(join(tmp, "fails.test"));
    const okCheck = /^ok/.test(holds) && /line \d+: expect:/.test(fails);
    console.log(`${okCheck ? "ok  " : "FAIL"} check: a holding check passes (${holds.split("  ")[0]}), a wrong one fails at its line`);
    process.exit(same && okCheck ? 0 : 1);
  } finally { rmSync(tmp, { recursive: true, force: true }); }
} else {
  console.error("usage: feedback-test.mjs draft <feedback> [--id N] [--out file.test] | check <file.test> | --verify");
  process.exit(2);
}

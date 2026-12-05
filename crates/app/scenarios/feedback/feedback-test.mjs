// Feedback becomes a failing test (option 9 of the agentic UI testing page): Send Feedback's trace (commands, keys,
// presses and what each changed; editor_core::trace) turned into a `shots --test` script that does the same in the
// offscreen editor on a fresh Demo Song. An agent finishes the draft (the steps the trace can't hold, and the check of
// what should have happened) until the script fails on main for the reason the person wrote; the fix's PR moves it to
// crates/app/scenarios/, where run.sh keeps it passing.
//
//   node feedback-test.mjs draft <feedback> [--id N] [--summary "…"] [--names names.json | --anonymized] [--out file.test]
//                                                                        the draft (stdout without --out): the item's id
//                                                                        and your one-line summary, never its words
//                                                                        or names (the file gets committed)
//   node feedback-test.mjs check <file.test> [--runs N]                  exit 0 only when a check's comparison doesn't
//                                                                        hold (in any of N runs: a bug that comes and
//                                                                        goes); 1 when it passes; 2 when it's broken
//   node feedback-test.mjs --verify                                      sample.test's trace, drafted, does the same
//
// <feedback> is one item of `GET /v1/feedback` (body + context), that whole list with --id, the context alone, or
// the trace's lines as text (`shots … trace:<name>` writes them): text only with its names table (--names, {id: name})
// or --anonymized when it was taken without names, since nothing else says which words in it are people's. Build first:
//   cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject
import { readFileSync, writeFileSync, mkdtempSync, rmSync, copyFileSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join, dirname, resolve, basename } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../../../..");
const BIN = join(ROOT, "target/release");
const RUN = join(ROOT, "crates/app/scenarios/run.sh");

/// One line of a comment, whatever it held: a line break inside a trace entry would start a live step.
const flat = (s) => String(s).replace(/[\r\n\u2028\u2029]+/g, " ⏎ ");

/// The person's names out of comment text: each whole name in the table (with "Include names" ticked) back to its id.
/// Only ever comments: steps come from the line as logged, so a name like "e" never touches "key escape".
export function unname(text, names) {
  // Flattened as the trace lines are, so a name holding a line break still matches its flattened text.
  const pairs = Object.entries(names ?? {}).filter(([, n]) => n).map(([id, n]) => [id, flat(n)]).sort((a, b) => b[1].length - a[1].length);
  const esc = (n) => n.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return pairs.reduce((s, [id, n]) => s.replace(new RegExp(`(?<![\\p{L}\\p{N}_])${esc(n)}(?![\\p{L}\\p{N}_])`, "gu"), id), text);
}

/// The feedback's id, trace lines and names table, from whichever shape was given (its words stay out: they're the
/// person's). Raw text needs `names` or `anonymized`.
export function feedbackOf(text, opts = {}) {
  const fb = readFeedback(text, opts);
  // An id is what a name becomes in the draft: plain (letters, digits, _ and -), so it can never add a line or a step.
  const odd = Object.keys(fb.names).filter((k) => !/^[\p{L}\p{N}_-]+$/u.test(k));
  if (odd.length) throw new Error(`names table: ids must be letters, digits, _ and - only, not ${odd.map((k) => JSON.stringify(k)).join(", ")}`);
  return fb;
}

function readFeedback(text, { id, names, anonymized } = {}) {
  let v;
  try { v = JSON.parse(text); } catch {
    if (!names && !anonymized) throw new Error("raw trace text: pass --names names.json ({id: name}) or --anonymized (taken without names)");
    return { id: null, lines: text.split("\n").filter((l) => l.trim()).map(flat), names: names ?? {} };
  }
  if (Array.isArray(v?.feedback)) {
    const it = v.feedback.find((f) => String(f.id) === String(id));
    if (!it) throw new Error(id == null ? "a list of feedback: say which with --id N" : `no feedback ${id} in the list`);
    v = it;
  }
  const ctx = v.context ?? v;
  const earlier = ctx.session?.lines ?? [];
  const lines = [...earlier, ...(ctx.events ?? [])];
  if (!lines.length) throw new Error("no trace lines in it (Send Feedback without \"Where you are\"?)");
  return { id: v.id ?? null, lines: lines.map(flat), names: { ...(ctx.names ?? {}), ...(names ?? {}) } };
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
      if (x2 != null) {
        // Keys held go on the drag as shots takes them (drag.alt.shift:…); a right or double press it can't make.
        const held = (keys?.split("-") ?? []).filter((k) => ["alt", "cmd", "shift", "ctrl"].includes(k));
        return [`drag${held.map((k) => `.${k}`).join("")}:${x},${y},${x2},${y2}`].concat(right || twice ? [`# (it began${right ?? ""}${twice ?? ""}: a drag step presses once, with the left button)`] : []);
      }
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
export function draft({ id, lines, names }, summary) {
  // Every comment the draft writes goes through here, whatever made it (a status line, a scroll's hint, a flag), so
  // no path leaves a name in; a step never does (it's the line as logged, and a name like "e" mustn't touch key:escape).
  const put = (...ls) => out.push(...ls.map((x) => (x.startsWith("#") ? unname(x, names) : x)));
  const out = [];
  put(
    ...(id != null ? [`# feedback ${flat(id)}`] : []),
    `# summary: ${summary ? flat(summary) : "(one line in your words: what went wrong; not the report's text, no names)"}`,
    "# A draft from its trace (feedback-test.mjs draft). To finish it: make the steps reach the same state on the Demo Song",
    "# (names over numbers: `targets` lists them; ids in the trace are the person's project's, not these), then end with",
    "# the expect: of what should have happened, so the script fails on main the way the person saw.",
    "open: Demo Song", "size: 1440x900", "",
  );
  let flagged = null;
  for (const l of lines) {
    const e = parse(l);
    if (!e.kind) { put(`# ${flat(l)}`); continue; }
    // A line that held a line break is never a step: it can't be what the window logged for an input.
    const steps = l.includes("⏎") ? [] : stepsOf(e);
    const note = `${e.kind} ${e.what}${e.saw ? ` → ${e.saw}` : ""}${e.flags.length ? ` !${e.flags.join(" !")}` : ""}`;
    if (steps.length) {
      put(`# trace: ${note}`);
      for (let i = 0; i < (steps[0].startsWith("#") ? 1 : e.times); i++) put(...steps);
    } else if (e.kind === "edit" || e.kind === "sheet" || e.kind === "status" || e.kind === "error" || e.kind === "play" || e.kind === "view") {
      put(`#   ${note}`);
    } else {
      put(`#   (${note})`);
    }
    if (e.flags.length && !flagged) flagged = note;
  }
  put("", flagged ? `# The trace flags: ${flagged}` : "# The trace flags nothing: the words say what went wrong.",
    "# expect:<readout><op><value>   ← what should have been true here (state lists the readouts)");
  return out.join("\n") + "\n";
}

/// Runs a script on a fresh Demo Song (run.sh); the line it printed.
/// Only a comparison that didn't hold: shots begins it "line N: check failed: expect:…", which no step's own error
/// can (they begin with the step's text). An unknown readout or a check written wrong, even one whose words say
/// "failed: ", is a broken script, not the bug. The marker counts only right after run.sh's "FAIL <script>  " and the
/// message's "line N: ", never elsewhere on the line (the script's name, the check's own words).
export const failedCheck = (line, file) => {
  const pre = `FAIL ${basename(file)}  `;
  return line.startsWith(pre) && /^line \d+: check failed: expect:/.test(line.slice(pre.length));
};

function runScript(file) {
  const r = spawnSync(RUN, [resolve(file)], { env: { ...process.env, NO_BUILD: "1" }, encoding: "utf8" });
  return (r.stdout || "").trim().split("\n").pop() ?? "";
}

/// Kinds of trace lines a person's input makes, in order (what a replay must make again).
const inputs = (lines) => lines.map(parse).filter((e) => ["cmd", "cmd-off", "key", "press"].includes(e.kind)).flatMap((e) => Array(e.times).fill(`${e.kind} ${e.what}`));

const [cmd, ...args] = process.argv.slice(2);
if (cmd === "draft") {
  const file = args.find((a, i) => !a.startsWith("--") && !["--id", "--out", "--summary", "--names"].includes(args[i - 1]));
  const opt = (k) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : undefined; };
  if (!file) { console.error("usage: feedback-test.mjs draft <feedback> [--id N] [--summary \"…\"] [--names names.json | --anonymized] [--out file.test]"); process.exit(2); }
  let fb;
  try {
    fb = feedbackOf(readFileSync(file, "utf8"), { id: opt("--id"), names: opt("--names") && JSON.parse(readFileSync(opt("--names"), "utf8")), anonymized: args.includes("--anonymized") });
  } catch (e) { console.error(e.message); process.exit(2); }
  const text = draft(fb, opt("--summary"));
  if (opt("--out")) { writeFileSync(opt("--out"), text); console.log(`wrote ${opt("--out")}`); } else process.stdout.write(text);
} else if (cmd === "check") {
  const file = args.find((a, i) => !a.startsWith("--") && args[i - 1] !== "--runs");
  const runs = Math.max(1, +(args[args.indexOf("--runs") + 1] ?? 1) || 1);
  if (!file) { console.error("usage: feedback-test.mjs check <file.test> [--runs N]"); process.exit(2); }
  const script = readFileSync(file, "utf8");
  if (!/^\s*expect:/m.test(script)) { console.log(`not yet: ${file} has no expect: line, so nothing can fail`); process.exit(2); }
  // A replay only ever opens the fresh Demo Song run.sh puts beside it, never a real project.
  const opens = [...script.matchAll(/^\s*open:\s*(.*?)\s*$/gm)].map((m) => m[1]);
  if (opens.length !== 1 || opens[0] !== "Demo Song") { console.log(`refused: ${file} must open the fresh Demo Song (one line "open: Demo Song"), not ${opens.join(", ") || "nothing"}`); process.exit(2); }
  // Each run on its own fresh Demo Song: a bug that comes and goes shows in some of them.
  const seen = { failed: [], passed: 0, broken: [] };
  for (let i = 0; i < runs; i++) {
    const line = runScript(file);
    if (/^ok/.test(line)) seen.passed++;
    else if (failedCheck(line, file)) seen.failed.push(line);
    else seen.broken.push(line);
  }
  const of = runs > 1 ? ` (${seen.failed.length} of ${runs} runs failed at their check, ${seen.passed} passed${seen.broken.length ? `, ${seen.broken.length} broken` : ""})` : "";
  if (seen.broken.length) { console.log(`broken: a step or check the Demo Song can't do (an unknown readout, a line written wrong)${of}\n${seen.broken[0]}`); process.exit(2); }
  if (seen.failed.length) { console.log(`reproduced: it fails at its check, as a feedback test should until the fix${of}\n${seen.failed[0]}`); process.exit(0); }
  console.log(`not reproduced: it passes on this build${of}`); process.exit(1);
} else if (cmd === "--verify") {
  verify();
} else {
  console.error("usage: feedback-test.mjs draft <feedback> [--id N] [--out file.test] | check <file.test> | --verify");
  process.exit(2);
}

/// --verify (a function, so its temp folder is removed whatever the result: exitCode, not exit).
function verify() {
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
    writeFileSync(d, draft({ id: null, lines: first }, "verify"));
    const again = one(d, "draft");
    const [a, b] = [inputs(first), inputs(again)];
    const same = a.length === b.length && a.every((x, i) => x === b[i]);
    console.log(`${same ? "ok  " : "FAIL"} sample: ${a.length} inputs in its trace, the draft's replay makes ${b.length}${same ? ", the same" : `\n  was: ${a.join(" | ")}\n  now: ${b.join(" | ")}`}`);
    // check: a draft with a check that holds isn't a repro; one that can't hold is.
    copyFileSync(d, join(tmp, "holds.test"));
    writeFileSync(join(tmp, "holds.test"), readFileSync(d, "utf8") + "expect:view=arrangement\n");
    writeFileSync(join(tmp, "fails.test"), readFileSync(d, "utf8") + "expect:view=session\n");
    const holds = runScript(join(tmp, "holds.test")), fails = runScript(join(tmp, "fails.test"));
    const okCheck = /^ok/.test(holds) && failedCheck(fails, join(tmp, "fails.test"));
    // The marker in the script's own name isn't a failed check.
    const trick = "x  line 1: check failed: expect:q.test";
    const anchored = !failedCheck(`FAIL ${trick}  line 4: expect:view failed: update: write key=value`, trick)
      && failedCheck("FAIL a.test  line 4: check failed: expect:view=session — view is \"arrangement\"", "a.test");
    console.log(`${anchored ? "ok  " : "FAIL"} check: the marker counts only right after "FAIL <script>  line N: "`);
    // An expect written wrong whose own words say "failed: " is broken (exit 2), never "reproduced".
    // So is one that holds the marker itself: only the error right after "FAIL <script>  " counts.
    const wrong = (name, expect) => {
      writeFileSync(join(tmp, name), readFileSync(d, "utf8") + `${expect}\n`);
      const r = spawnSync(process.execPath, [fileURLToPath(import.meta.url), "check", join(tmp, name)], { encoding: "utf8" });
      const ok = r.status === 2 && /^broken/.test(r.stdout);
      console.log(`${ok ? "ok  " : "FAIL"} check: "${expect}" is broken (exit ${r.status}), not reproduced`);
      return ok;
    };
    // An indented expect: is still a check, so check runs it rather than saying nothing can fail.
    writeFileSync(join(tmp, "indent.test"), readFileSync(d, "utf8") + "  expect:view=session\n");
    const ind = spawnSync(process.execPath, [fileURLToPath(import.meta.url), "check", join(tmp, "indent.test")], { encoding: "utf8" });
    const indented = ind.status === 0 && /^reproduced/.test(ind.stdout);
    console.log(`${indented ? "ok  " : "FAIL"} check: a script whose only expect: is indented runs (${ind.stdout.split("\n")[0].split(":")[0]}, exit ${ind.status})`);
    const broken = [wrong("odd.test", "expect:view failed: update"), wrong("marker.test", "expect:view  line 7: check failed: expect:")].every(Boolean);
    // Names go back to ids only in comments: a name "e" leaves "key escape" a key:escape step.
    const nd = draft(feedbackOf("05:00:00 key escape\n05:00:01 status Muted e", { names: { t1: "e" } }), "verify");
    // A name holding a line break (U+2028 here) matches the flattened trace too.
    const ld = draft(feedbackOf(JSON.stringify({ context: { events: ["05:00:01 status Muted Alice\u2028Smith"], names: { t1: "Alice\u2028Smith" } } })), "verify");
    const named = /^key:escape$/m.test(nd) && /^#   status Muted t1$/m.test(nd) && /^#   status Muted t1$/m.test(ld) && !/Alice/.test(ld);
    // Every comment is redacted, whatever kind of line made it: a scroll's hint too.
    const sd = draft(feedbackOf("12:00:00 scroll Alice 240px-wheel !lag", { names: { t1: "Alice" } }), "verify");
    const scrolled = /^# scroll t1 240px-wheel/m.test(sd) && !/Alice/.test(sd);
    console.log(`${named ? "ok  " : "FAIL"} names: {"t1":"e"} keeps key:escape, the status line says t1; "Alice⏎Smith" becomes t1`);
    // The header too: a name in --summary is redacted like any comment.
    const hd = draft(feedbackOf("12:00:00 key escape", { names: { t1: "Alice" } }), "Alice's comp is wrong");
    const header = /^# summary: t1's comp is wrong$/m.test(hd) && !/Alice/.test(hd);
    console.log(`${header ? "ok  " : "FAIL"} names: --summary "Alice's comp is wrong" drafts "t1's comp is wrong", no "Alice"`);
    // A names table whose ids aren't plain is refused (exit 2): the id is the text a name becomes.
    writeFileSync(join(tmp, "lines.txt"), "12:00:00 status Muted Alice\n");
    const refusedIds = [{ "t1\nkey:cmd-q": "Alice" }, { "t 1": "Alice" }].every((n) => {
      writeFileSync(join(tmp, "names.json"), JSON.stringify(n));
      const r = spawnSync(process.execPath, [fileURLToPath(import.meta.url), "draft", join(tmp, "lines.txt"), "--names", join(tmp, "names.json")], { encoding: "utf8" });
      return r.status === 2 && /ids must be letters/.test(r.stderr) && !r.stdout;
    });
    console.log(`${refusedIds ? "ok  " : "FAIL"} names: ids with a line break or a space are refused (exit 2)`);
    console.log(`${scrolled ? "ok  " : "FAIL"} names: "scroll Alice 240px-wheel" drafts its comments with t1, no "Alice" anywhere`);
    // A drag with keys held keeps them.
    const md = draft(feedbackOf("05:00:00 press #timeline at 10,20 to 30,40 with alt-shift", { anonymized: true }), "verify");
    const held = /^drag\.alt\.shift:10,20,30,40$/m.test(md);
    console.log(`${held ? "ok  " : "FAIL"} keys on a drag: "press at 10,20 to 30,40 with alt-shift" drafts drag.alt.shift:10,20,30,40`);
    console.log(`${okCheck ? "ok  " : "FAIL"} check: a holding check passes (${holds.split("  ")[0]}), a wrong one fails at its line`);
    process.exitCode = same && okCheck && anchored && indented && broken && named && scrolled && header && refusedIds && held ? 0 : 1;
  } finally { rmSync(tmp, { recursive: true, force: true }); }
}

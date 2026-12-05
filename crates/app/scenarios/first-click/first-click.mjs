// First-click test (option 15 of the agentic UI testing page): for each task in tasks.md, the starting picture and the
// ask; an agent says where it would click first, in percent of the picture's width and height; that point is compared
// with where the task's right control was drawn (the window's targets, the same names scripts press).
//
//   node first-click.mjs --verify              every task's right control is on screen after its setup
//   node first-click.mjs prepare <dir>          pictures (<dir>/<id>.png), the targets and asks.md (what the agent reads)
//   node first-click.mjs score <dir> <answers>  answers: a line per task, "<id> <x%> <y%>" (e.g. "solo 34.5 23.1")
//
// Build first: cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject
import { readFileSync, writeFileSync, mkdirSync, mkdtempSync, cpSync, rmSync, existsSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join, dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../../../..");
const BIN = join(ROOT, "target/release");
const W = 1440, H = 900;
// Within this many points of the right control counts as near (the kit's smallest hit size, `hit`).
const NEAR = 16;

export function tasks(text = readFileSync(join(HERE, "tasks.md"), "utf8")) {
  const out = [];
  for (const block of text.split(/^## /m).slice(1)) {
    const [head, ...lines] = block.split("\n");
    const get = (k) => lines.find((l) => l.startsWith(`${k}: `))?.slice(k.length + 2).trim() ?? "";
    out.push({ id: head.trim(), ask: get("ask"), setup: get("setup").split(" ; ").filter(Boolean), right: get("right").split(" | ").filter(Boolean), daw: get("daw") });
  }
  return out;
}

const TARGET = /^(.+) \[(\w+)\] (-?\d+),(-?\d+) (\d+)x(\d+)$/;
/// Opens the editor on a fresh Demo Song, runs the setup, saves the picture when `pic` is given, and returns the targets.
function look(t, pic) {
  const tmp = mkdtempSync(join(tmpdir(), "first-click-"));
  try {
    execFileSync(join(BIN, "mkproject"), [join(tmp, "made"), "--demo"], { stdio: "ignore" });
    mkdirSync(join(tmp, "home"));
    const steps = [...t.setup, ...(pic ? [`shot:${t.id}`] : []), "targets", "quit"].join("\n") + "\n";
    const out = execFileSync(join(BIN, "shots"), ["--serve", join(tmp, "made", "Demo Song"), "--size", `${W}x${H}`, "--out", pic ?? tmp], {
      input: steps, env: { ...process.env, HOME: join(tmp, "home") }, encoding: "utf8", stdio: ["pipe", "pipe", "ignore"], timeout: 60_000,
    });
    const errors = out.split("\n").filter((l) => l.startsWith("error: "));
    if (errors.length) throw new Error(`${t.id}: ${errors[0]}`);
    return out.split("\n").map((l) => l.match(TARGET)).filter(Boolean).map((m) => ({ name: m[1], kind: m[2], x: +m[3], y: +m[4], w: +m[5], h: +m[6] }));
  } finally { rmSync(tmp, { recursive: true, force: true }); }
}

const matches = (name, right) => name === right || name.startsWith(`${right}|`) || name.startsWith(`${right}#`);
/// Some of it inside the window: a control scrolled or drawn off screen can't be clicked first (CodeRabbit on #740).
const onScreen = (g) => g.w > 0 && g.h > 0 && g.x < W && g.y < H && g.x + g.w > 0 && g.y + g.h > 0;
const boxesOf = (targets, t) => targets.filter((g) => onScreen(g) && t.right.some((r) => matches(g.name, r)));
const dist = (b, x, y) => Math.hypot(Math.max(b.x - x, 0, x - (b.x + b.w)), Math.max(b.y - y, 0, y - (b.y + b.h)));
/// The smallest named thing under a point (what a click there would press).
const under = (targets, x, y) => targets.filter((g) => dist(g, x, y) === 0 && g.kind !== "words").sort((a, b) => a.w * a.h - b.w * b.h)[0];

const [cmd, ...args] = process.argv.slice(2);
const all = tasks();
if (cmd === "--verify") {
  let bad = 0;
  for (const t of all) {
    try {
      const found = boxesOf(look(t), t);
      console.log(`${found.length ? "ok  " : "FAIL"} ${t.id}: ${found.length ? found.map((g) => g.name).join(", ") : `none of ${t.right.join(" | ")} on screen`}`);
      if (!found.length) bad++;
    } catch (e) { bad++; console.log(`FAIL ${e.message}`); }
  }
  process.exit(bad ? 1 : 0);
} else if (cmd === "prepare") {
  const dir = resolve(args[0] ?? "first-click-run");
  mkdirSync(dir, { recursive: true });
  // One id for this run, in asks.md and every targets file: score refuses a mix of two runs.
  const run = `${new Date().toISOString().replace(/[-:.]/g, "").slice(0, 15)}-${process.pid}`;
  const asks = [`# First-click round\n`, `run: ${run}\n`, `Each picture is the whole window (${W} x ${H} points). For each task, look only at its picture and answer where you`,
    `would click first: one line "<id> <x%> <y%>", percent of the picture's width and height from its top-left corner.\n`];
  for (const t of all) {
    writeFileSync(join(dir, `${t.id}.targets.json`), JSON.stringify({ run, targets: look(t, dir) }));
    asks.push(`- **${t.id}**: ${t.ask} (picture: ${join(dir, `${t.id}.png`)})`);
  }
  writeFileSync(join(dir, "asks.md"), asks.join("\n") + "\n");
  console.log(`${all.length} tasks: ${join(dir, "asks.md")}`);
} else if (cmd === "score") {
  const [dirArg, answers] = args;
  const dir = resolve(dirArg);
  // Every task's targets, all from the run asks.md came from: a missing or older file stops the score, never shrinks it.
  const run = existsSync(join(dir, "asks.md")) ? readFileSync(join(dir, "asks.md"), "utf8").match(/^run: (\S+)/m)?.[1] : undefined;
  if (!run) { console.error(`no asks.md with a run id in ${dir}: run prepare first`); process.exit(2); }
  const read = (t) => { const f = join(dir, `${t.id}.targets.json`); if (!existsSync(f)) return null; try { return JSON.parse(readFileSync(f, "utf8")); } catch { return null; } };
  const missing = all.filter((t) => read(t)?.run !== run).map((t) => t.id);
  if (missing.length) { console.error(`targets missing or from another prepare run (not ${run}): ${missing.join(", ")}`); process.exit(2); }
  if (!answers || !existsSync(answers)) { console.error(`no answers file: ${answers ?? "(none given)"}`); process.exit(2); }
  const said = new Map(readFileSync(answers, "utf8").split("\n").map((l) => l.trim().split(/\s+/)).filter((p) => p.length >= 3).map(([id, x, y]) => [id, [parseFloat(x), parseFloat(y)]]));
  let hit = 0, near = 0, n = 0;
  for (const t of all) {
    n++;
    const targets = read(t).targets;
    const a = said.get(t.id);
    if (!a || a.some(Number.isNaN)) { console.log(`skip ${t.id}: no answer`); continue; }
    const [x, y] = [a[0] / 100 * W, a[1] / 100 * H];
    const boxes = boxesOf(targets, t);
    const d = boxes.length ? Math.min(...boxes.map((b) => dist(b, x, y))) : Infinity;
    const got = under(targets, x, y);
    const verdict = d === 0 ? "hit " : d <= NEAR ? "near" : "miss";
    if (d === 0) hit++; else if (d <= NEAR) near++;
    console.log(`${verdict} ${t.id}: ${Math.round(x)},${Math.round(y)}${got ? ` on ${got.name}` : " on nothing named"}${d ? ` · ${Math.round(d)} pt from ${t.right.join(" | ")}` : ""}`);
  }
  console.log(`first clicks: ${hit} of ${n} on the right control, ${near} near (within ${NEAR} pt)`);
} else {
  console.error("usage: first-click.mjs --verify | prepare <dir> | score <dir> <answers>");
  process.exit(2);
}

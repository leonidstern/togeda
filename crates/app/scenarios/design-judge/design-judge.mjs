// Design judge (option 7 of the agentic UI testing page): pictures of the editor's main screens, with close-ups, for
// Claude to judge against docs/dev/design-system.md's rules. Not a pixel diff: a reader of pictures and rules. The
// window's own words about what looks wrong (`looks`, option 6) go beside each picture, so the judge reports what
// they can't see (corners, weights, spacing, greys, lines, words).
//
//   node design-judge.mjs --verify               every view opens and every close-up names something on screen
//   node design-judge.mjs prepare <dir>          <dir>/<view>.png, <view>-<n>.png close-ups, judge.md (the brief)
//   node design-judge.mjs report <dir>           <dir>/findings.txt by rule: its first line the round's id from judge.md,
//                                                then a line each "<view> | <rule> | <where> | <what>"
//
// Build first: cargo build --release -p gpui-timeline --features shots --bin shots --bin mkproject
import { readFileSync, writeFileSync, mkdirSync, mkdtempSync, rmSync, existsSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join, dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../../../..");
const BIN = join(ROOT, "target/release");
const W = 1440, H = 900, SCALE = 2, PAD = 12;
const RULES = join(ROOT, "docs/dev/design-system.md");

export function views(text = readFileSync(join(HERE, "views.md"), "utf8")) {
  return text.split(/^## /m).slice(1).map((block) => {
    const [head, ...lines] = block.split("\n");
    const get = (k) => lines.find((l) => l.startsWith(`${k}: `))?.slice(k.length + 2).trim() ?? "";
    return { id: head.trim(), setup: get("setup").split(" ; ").filter(Boolean), look: get("look"), crop: get("crop").split(" | ").filter(Boolean) };
  });
}

/// The design system's numbered rules: "1. **Tokens only.**" → [1, "Tokens only."].
export function rules(text = readFileSync(RULES, "utf8")) {
  return [...text.matchAll(/^(\d+)\. \*\*([^*]+)\*\*/gm)].map((m) => [+m[1], m[2].trim()]);
}

const TARGET = /^(.+) \[(\w+)\] (-?\d+),(-?\d+) (\d+)x(\d+)$/;
/// A fresh Demo Song, the setup, then (with `dir`) the picture; the targets and the `looks` line.
function open(v, dir) {
  const tmp = mkdtempSync(join(tmpdir(), "design-judge-"));
  try {
    execFileSync(join(BIN, "mkproject"), [join(tmp, "made"), "--demo"], { stdio: "ignore" });
    mkdirSync(join(tmp, "home"));
    const steps = [...v.setup, ...(dir ? [`shot:${v.id}`] : []), "targets", "state", "quit"].join("\n") + "\n";
    const out = execFileSync(join(BIN, "shots"), ["--serve", join(tmp, "made", "Demo Song"), "--size", `${W}x${H}`, "--out", dir ?? tmp], {
      input: steps, env: { ...process.env, HOME: join(tmp, "home") }, encoding: "utf8", stdio: ["pipe", "pipe", "ignore"], timeout: 60_000,
    });
    const err = out.split("\n").find((l) => l.startsWith("error: "));
    if (err) throw new Error(`${v.id}: ${err}`);
    const targets = out.split("\n").map((l) => l.match(TARGET)).filter(Boolean).map((m) => ({ name: m[1], x: +m[3], y: +m[4], w: +m[5], h: +m[6] }));
    const looks = out.split("\n").find((l) => l.startsWith("looks: "))?.slice(7) ?? "";
    return { targets, looks };
  } finally { rmSync(tmp, { recursive: true, force: true }); }
}

/// A close-up's box in points: numbers, a target, or the box round two targets; padded and kept in the window. None
/// when nothing of it is left in the window (a box past an edge, or numbers that aren't).
function box(spec, targets) {
  const nums = spec.split(",").map(Number);
  let b;
  if (nums.length === 4 && nums.every((n) => !Number.isNaN(n))) b = { x: nums[0], y: nums[1], w: nums[2], h: nums[3] };
  else {
    const found = spec.split(" + ").map((n) => targets.find((t) => t.name === n) ?? targets.find((t) => t.name.startsWith(n)));
    if (found.some((t) => !t)) return null;
    const x0 = Math.min(...found.map((t) => t.x)), y0 = Math.min(...found.map((t) => t.y));
    const x1 = Math.max(...found.map((t) => t.x + t.w)), y1 = Math.max(...found.map((t) => t.y + t.h));
    b = { x: x0 - PAD, y: y0 - PAD, w: x1 - x0 + 2 * PAD, h: y1 - y0 + 2 * PAD };
  }
  const x = Math.max(0, b.x), y = Math.max(0, b.y);
  const c = { x, y, w: Math.min(W, b.x + b.w) - x, h: Math.min(H, b.y + b.h) - y };
  return Object.values(c).every(Number.isFinite) && c.w > 0 && c.h > 0 ? c : null;
}

const [cmd, ...args] = process.argv.slice(2);
const all = views();
if (cmd === "--verify") {
  let bad = 0;
  for (const v of all) {
    try {
      const { targets, looks } = open(v);
      const missing = v.crop.filter((c) => !box(c, targets));
      if (missing.length) bad++;
      console.log(`${missing.length ? "FAIL" : "ok  "} ${v.id}: ${v.crop.length} close-ups${missing.length ? `, not on screen: ${missing.join(", ")}` : ""}${looks ? ` · looks: ${looks}` : ""}`);
    } catch (e) { bad++; console.log(`FAIL ${e.message}`); }
  }
  process.exit(bad ? 1 : 0);
} else if (cmd === "prepare") {
  const dir = resolve(args[0] ?? "design-judge-run");
  mkdirSync(dir, { recursive: true });
  // A rerun that fails must not leave the last round's brief and findings matching each other.
  for (const f of ["judge.md", "findings.txt"]) rmSync(join(dir, f), { force: true });
  // The round's id: findings.txt starts with it, so report reads findings of this round's pictures only.
  const round = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
  const brief = [
    "# Design judge round", "", `round: ${round}`, "",
    `Judge each picture against the numbered rules in ${RULES} ("The rules"; read the whole section first). The pictures`,
    `are the real window at 2x (${W} x ${H} points, ${W * SCALE} x ${H * SCALE} pixels); close-ups are parts of it at the same scale.`,
    "Report only what a picture shows breaking a rule: a corner rounder than its size allows, a bold or medium word, spacing",
    "off the 2 px grid or uneven between like parts, a third grey, blue on something neither on nor selected, a line thicker",
    "than 1 pt or in the wrong place, words cut where they could wrap, \"Master\" or \"song\", a control that isn't the kit's.",
    "`looks` is what the window already reports about itself (past an edge, squeezed, overlapping, too small): don't repeat it.",
    `Write ${join(dir, "findings.txt")}: its first line \`round: ${round}\`, then one line a finding:`,
    "`<view> | <rule number> | <where in the picture> | <what breaks the rule>`.",
    "Leave a view out when it breaks nothing. No guesses from code or files: pictures and the rules only.", "",
  ];
  for (const v of all) {
    const { targets, looks } = open(v, dir);
    const pics = [`${v.id}.png`];
    v.crop.forEach((c, i) => {
      const b = box(c, targets);
      if (!b) { console.error(`${v.id}: close-up ${c} isn't on screen (views.md); no judge.md written`); process.exit(1); }
      const name = `${v.id}-${i + 1}.png`;
      execFileSync("sips", ["-c", String(Math.round(b.h * SCALE)), String(Math.round(b.w * SCALE)), "--cropOffset", String(Math.round(b.y * SCALE)), String(Math.round(b.x * SCALE)),
        join(dir, `${v.id}.png`), "--out", join(dir, name)], { stdio: "ignore" });
      pics.push(`${name} (${b.x},${b.y} ${b.w}x${b.h} pt)`);
    });
    brief.push(`## ${v.id}`, `look at: ${v.look}`, `looks: ${looks || "nothing"}`, ...pics.map((p) => `- ${join(dir, p.split(" ")[0])}${p.includes(" ") ? ` ${p.slice(p.indexOf(" ") + 1)}` : ""}`), "");
  }
  writeFileSync(join(dir, "judge.md"), brief.join("\n"));
  console.log(`${all.length} views: ${join(dir, "judge.md")}`);
} else if (cmd === "report") {
  if (args.length !== 1) { console.error("usage: design-judge.mjs report <dir> (it reads <dir>/judge.md and <dir>/findings.txt)"); process.exit(2); }
  const dir = resolve(args[0]);
  const idOf = (f) => (existsSync(join(dir, f)) ? readFileSync(join(dir, f), "utf8").match(/^round: (\S+)$/m)?.[1] : undefined);
  const round = idOf("judge.md");
  if (!round) { console.error(`${dir}: no judge.md with a round id (design-judge.mjs prepare ${dir})`); process.exit(2); }
  const said = idOf("findings.txt");
  if (said !== round) { console.error(`${join(dir, "findings.txt")}: ${said ? `round ${said}, not this round's ${round}` : `missing, or no "round: ${round}" line`}`); process.exit(2); }
  const file = join(dir, "findings.txt");
  const names = new Map(rules());
  const ids = new Set(all.map((v) => v.id));
  const rows = readFileSync(file, "utf8").split("\n").filter((l) => !l.startsWith("round: ")).map((l) => l.split("|").map((s) => s.trim())).filter((p) => p.length >= 4 && p[0]);
  const byRule = new Map();
  const odd = [];
  for (const [view, rule, where, ...what] of rows) {
    const n = parseInt(rule, 10);
    if (!ids.has(view) || !names.has(n)) { odd.push(`${view} | ${rule}`); continue; }
    if (!byRule.has(n)) byRule.set(n, []);
    byRule.get(n).push(`${view}: ${where}: ${what.join(" | ")}`);
  }
  let k = 0;
  for (const n of [...byRule.keys()].sort((a, b) => a - b)) {
    console.log(`\nRule ${n}. ${names.get(n)} (${byRule.get(n).length})`);
    for (const f of byRule.get(n)) console.log(`  ${++k}. ${f}`);
  }
  if (odd.length) console.log(`\nNot read (unknown view or rule): ${odd.join("; ")}`);
  console.log(`\n${k} findings over ${byRule.size} rules`);
} else {
  console.error("usage: design-judge.mjs --verify | prepare <dir> | report <dir>");
  process.exit(2);
}

// Usability numbers for every use case (option 13 of the agentic UI testing page, Leo 2026-12-04 "ok do all"): what
// each script cost a person, measured with no AI as it ran (`shots --test --usability`, run.sh's USABILITY_OUT):
// steps, pointer travel in points, dead clicks (presses that changed nothing), small targets (under 14 points) it had
// to hit, paths only a right-click reaches, words only a hover shows. Compared with the last run's file, a use case
// that takes more steps, more travel (over 20 %), or gained a dead click, small target, hidden path or hover-only word
// is a warning, as a slower benchmark is in perf.txt.
//
//   node crates/app/scenarios/usability.mjs <usability.jsonl> [<earlier usability.jsonl>]
// With no earlier file: the newest other results folder beside it that has one (normally last night's).
// FULL=1 prints every use case's row, not only the warnings and the totals.

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const file = process.argv[2];
if (!file) throw new Error("usage: usability.mjs <usability.jsonl> [<earlier usability.jsonl>]");
const read = (f) => new Map(readFileSync(f, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)).map((r) => [r.script, r]));
const now = read(file);
let prevFile = process.argv[3];
if (!prevFile) {
  const root = dirname(dirname(file)), self = basename(dirname(file)), name = basename(file);
  if (existsSync(root))
    prevFile = readdirSync(root).filter((d) => /^20\d\d-/.test(d) && d < self && existsSync(join(root, d, name))).sort().map((d) => join(root, d, name)).at(-1);
}
const prev = prevFile ? read(prevFile) : new Map();

// A list's entries without their counts ("track:Bass 10x10 ×8" is "track:Bass 10x10").
const names = (l) => new Set((l ?? []).map((x) => x.replace(/ ×\d+$/, "")));
const gained = (a, b) => [...names(a)].filter((x) => !names(b).has(x));

const warn = [], rows = [];
let steps = 0, travel = 0, dead = 0, small = 0, hidden = 0, hover = 0;
for (const [s, r] of [...now].sort((a, b) => a[0].localeCompare(b[0]))) {
  steps += r.steps; travel += r.travel; dead += r.dead.length; small += r.small.length; hidden += r.hidden.length; hover += r.hover.length;
  rows.push(`  ${s}: ${r.steps} steps, ${r.travel} pt${r.dead.length ? `, dead: ${r.dead.join(", ")}` : ""}${r.small.length ? `, small: ${r.small.join(", ")}` : ""}${r.hidden.length ? `, right-click only: ${r.hidden.join(", ")}` : ""}${r.hover.length ? `, hover only: ${r.hover.join(", ")}` : ""}`);
  const p = prev.get(s);
  if (!p) continue;
  const w = [];
  if (r.steps > p.steps) w.push(`${p.steps} → ${r.steps} steps`);
  if (r.travel > p.travel * 1.2 && r.travel - p.travel > 100) w.push(`travel ${p.travel} → ${r.travel} pt`);
  for (const [k, what] of [["dead", "dead click"], ["small", "small target"], ["hidden", "right-click only"], ["hover", "hover only"]]) {
    const g = gained(r[k], p[k]);
    if (g.length) w.push(`new ${what}: ${g.join(", ")}`);
  }
  if (w.length) warn.push(`  ${s}: ${w.join("; ")}`);
}
console.log(`Usability: ${now.size} use cases, ${steps} steps, ${Math.round(travel / 1000)}k pt of travel, ${dead} dead clicks, ${small} small targets, ${hidden} right-click only, ${hover} hover only${prevFile ? ` (against ${basename(dirname(prevFile))})` : " (nothing earlier to compare)"}`);
if (warn.length) { console.log(`Harder to do than last time (${warn.length}):`); for (const l of warn) console.log(l); }
if (process.env.FULL) for (const l of rows) console.log(l);

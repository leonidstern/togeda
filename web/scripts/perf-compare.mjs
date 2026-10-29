// Compares a perf.json (local-tests.sh --perf) with an earlier one: by
// default the newest other run beside it that has a perf.json, normally last
// night's. Flags each number more than 20% worse (and by more than its noise
// floor), lists the ones more than 20% better, and prints the computer's
// load then and now, since a busy Mac (Ableton Live open) moves them.
// Prints a short summary for summary.txt; FULL=1 lists every number.
// Usage: node web/scripts/perf-compare.mjs <perf.json> [<earlier perf.json>]

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const file = process.argv[2];
if (!file) throw new Error("usage: perf-compare.mjs <perf.json> [<earlier perf.json>]");
const LIMIT = Number(process.env.LIMIT ?? 20);
const now = JSON.parse(readFileSync(file, "utf8"));
let prevFile = process.argv[3];
if (!prevFile) {
  // The results folders are named by date and time, so the newest earlier one sorts last.
  const root = dirname(dirname(file)), self = basename(dirname(file));
  prevFile = readdirSync(root).filter((d) => /^20\d\d-/.test(d) && d < self && existsSync(join(root, d, "perf.json")))
    .sort().map((d) => join(root, d, "perf.json")).at(-1);
}
const prev = prevFile ? JSON.parse(readFileSync(prevFile, "utf8")) : null;

const flat = (doc) => Object.assign({}, ...Object.values(doc?.sections ?? {}).map((s) => s.metrics ?? {}));
const cur = flat(now), old = flat(prev);
const fmt = (x) => (x === null || x === undefined ? "–" : Math.abs(x) >= 100 ? String(Math.round(x)) : String(Math.round(x * 10) / 10));
const load = (doc) => {
  const ms = Object.values(doc?.sections ?? {}).map((s) => s.machine).filter(Boolean);
  if (!ms.length) return "?";
  const l1 = ms.map((m) => m.load?.[0]).filter(Number.isFinite);
  const top = new Map();
  // Not the tests' own browsers and scripts; Ableton Live always when it's there.
  for (const m of ms) for (const p of m.top ?? []) if (!/^(node|ps|relay|chrome-headless-shell|headless_shell|Chromium.*|Google Chrome.*)$/i.test(p.name)) top.set(p.name, Math.max(top.get(p.name) ?? 0, p.cpu));
  const busy = [...top].sort((a, b) => b[1] - a[1]).filter(([n], i) => i < 5 || /^Live$|Ableton/.test(n)).map(([n, c]) => `${n} ${Math.round(c)}%`).join(", ");
  return `load ${l1.length ? `${Math.min(...l1).toFixed(1)}-${Math.max(...l1).toFixed(1)}` : "?"}${busy ? `; busiest others: ${busy}` : ""}`;
};

const worse = [], better = [], same = [], fresh = [];
for (const [k, m] of Object.entries(cur)) {
  const o = old[k];
  if (!o || o.v === null || m.v === null) { fresh.push(`  ${k}: ${fmt(m.v)} ${m.unit}`.trimEnd()); continue; }
  const d = m.v - o.v, up = m.better === "higher" ? -d : d; // up > 0: worse
  const pct = o.v === 0 ? (d === 0 ? 0 : Infinity) : (100 * Math.abs(d)) / Math.abs(o.v);
  const line = `${k}: ${fmt(o.v)} -> ${fmt(m.v)}${m.unit ? ` ${m.unit}` : ""} (${d >= 0 ? "+" : "-"}${pct === Infinity ? "was 0" : `${Math.round(pct)}%`})`;
  if (pct > LIMIT && Math.abs(d) > (m.noise ?? 0)) (up > 0 ? worse : better).push(line);
  else same.push(`  ${line}`);
}
const gone = Object.keys(old).filter((k) => !(k in cur));

const out = [];
const sha = (doc) => `${doc.commit ?? "?"}${doc.branch && doc.branch !== "HEAD" ? ` ${doc.branch}` : ""}`;
out.push(`Performance · ${sha(now)} · ${Object.keys(cur).length} numbers` + (prev ? ` vs ${basename(dirname(prevFile))} (${sha(prev)})` : " · no earlier perf.json to compare with"));
if (prev) {
  out.push(worse.length ? `${worse.length} more than ${LIMIT}% worse:` : `Nothing more than ${LIMIT}% worse.`);
  for (const l of worse) out.push(`  WORSE  ${l}`);
  if (better.length) out.push(`${better.length} more than ${LIMIT}% better:`);
  for (const l of better.slice(0, 6)) out.push(`  better ${l}`);
  if (better.length > 6) out.push(`  and ${better.length - 6} more (FULL=1 lists them)`);
  out.push(`${same.length} within ${LIMIT}% (or within their noise)${fresh.length ? `, ${fresh.length} new` : ""}${gone.length ? `, ${gone.length} no longer measured (${gone.slice(0, 3).join("; ")})` : ""}`);
  if (process.env.FULL === "1") out.push(...better.slice(6).map((l) => `  better ${l}`), ...same);
  out.push(`Computer then: ${load(prev)}`);
}
if (!prev || process.env.FULL === "1") out.push(...fresh);
out.push(`Computer now:  ${load(now)}`);
console.log(out.join("\n"));

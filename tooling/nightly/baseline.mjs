// The nightly's baseline: each number's median over the last 7 nights, so one noisy night neither raises a false
// flag nor hides a slow one. Writes baseline.json beside perf.json (same format, one section "baseline"), runs
// web/scripts/perf-compare.mjs against it into perf.txt, and with GITHUB_ACTIONS set turns every WORSE line into a
// warning annotation. Regressions are flags, never a failing exit; only unreadable input exits 1.
//
//   node tooling/nightly/baseline.mjs <perf.json> <history dir> [--keep]
//
// History files are named <UTC date>-<short sha>.json. --keep adds this night's perf.json to the history and
// deletes all but the newest 30. LIMIT (percent, default 20) passes through to perf-compare.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const keep = args.includes("--keep");
const [file, history] = args.filter((a) => !a.startsWith("--"));
if (!file || !history) { console.error("usage: baseline.mjs <perf.json> <history dir> [--keep]"); process.exit(1); }

const read = (f) => JSON.parse(readFileSync(f, "utf8"));
const flat = (doc) => Object.assign({}, ...Object.values(doc?.sections ?? {}).map((s) => s.metrics ?? {}));
const median = (a) => { const d = [...a].sort((x, y) => x - y), n = d.length; return n % 2 ? d[(n - 1) >> 1] : (d[n / 2 - 1] + d[n / 2]) / 2; };

let now;
try { now = read(file); } catch (e) { console.error(`cannot read ${file}: ${e.message}`); process.exit(1); }

const dir = dirname(file);
// One night a date (the newest name wins); a file that doesn't read is skipped with a note, so one damaged night
// never stops the baseline and ages out by itself.
const byDate = new Map();
if (existsSync(history)) for (const n of readdirSync(history).filter((n) => /^\d{4}-\d\d-\d\d-.+\.json$/.test(n)).sort()) byDate.set(n.slice(0, 10), n);
const out = [];
const names = [], docs = [];
for (const n of [...byDate.values()].reverse()) {
  if (docs.length === 7) break;
  try { docs.unshift(read(join(history, n))); names.unshift(n); } catch (e) { out.push(`Skipped unreadable history file ${n}: ${e.message}`); }
}

if (!docs.length) {
  out.push("No history yet: no baseline to compare with.");
} else {
  const all = docs.map(flat), newest = all.at(-1), metrics = {};
  for (const k of Object.keys(newest)) {
    const vs = all.map((m) => m[k]?.v).filter((v) => Number.isFinite(v));
    if (!vs.length) continue;
    const { unit, better, noise } = newest[k];
    metrics[k] = { v: Math.round(median(vs) * 100) / 100, unit, better, noise };
  }
  const last = docs.at(-1);
  writeFileSync(join(dir, "baseline.json"), JSON.stringify({ date: last.date, commit: `median of ${docs.length} nights`, branch: "", sections: { baseline: { metrics, detail: { nights: names } } } }, null, 1));
  const compare = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "web", "scripts", "perf-compare.mjs");
  const r = spawnSync(process.execPath, [compare, file, join(dir, "baseline.json")], { encoding: "utf8", env: process.env });
  out.push((r.stdout ?? "").trimEnd());
  if (r.status !== 0) out.push(`perf-compare failed: ${(r.stderr ?? "").trim()}`);
}
const text = out.join("\n") + "\n";
writeFileSync(join(dir, "perf.txt"), text);
process.stdout.write(text);
if (process.env.GITHUB_ACTIONS) for (const l of text.split("\n")) if (l.includes("WORSE")) console.log(`::warning title=Slower than baseline::${l.trim()}`);

if (keep) {
  mkdirSync(history, { recursive: true });
  const date = (now.date ?? new Date().toISOString()).slice(0, 10), sha = now.commit || "unknown";
  // One file a date (the newest run wins), so a second run the same day never counts as another night. The new
  // night is written under a temporary name and renamed into place before the day's older file goes, so an
  // interruption never loses both, and an input that is itself in the history is read before anything is deleted.
  const name = `${date}-${sha}.json`, tmp = join(history, `.${name}.tmp`);
  writeFileSync(tmp, readFileSync(file));
  renameSync(tmp, join(history, name));
  for (const n of readdirSync(history)) if (n.startsWith(`${date}-`) && n !== name) unlinkSync(join(history, n));
  const kept = readdirSync(history).filter((n) => /^\d{4}-\d\d-\d\d-.+\.json$/.test(n)).sort();
  for (const n of kept.slice(0, -30)) unlinkSync(join(history, n));
}

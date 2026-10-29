// Shared by the performance scripts (local-tests.sh --perf): record() adds a
// script's numbers to perf.json (PERF_JSON), each with the computer's load
// and busiest processes at that moment, since Ableton Live or a browser left
// open moves them. perf-compare.mjs reads the file. Without PERF_JSON a
// script only prints, as before.
//   metric(value, unit, better = "lower", noise = 0): one number to compare;
//   noise is a change too small to flag however big in percent (0 -> 0.2 ms).

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

export const metric = (v, unit, better = "lower", noise = 0) =>
  ({ v: Number.isFinite(v) ? Math.round(v * 100) / 100 : null, unit, better, noise });

const sh = (cmd, args) => { try { return execFileSync(cmd, args, { encoding: "utf8", timeout: 10000 }).trim(); } catch { return ""; } };

/** Uptime, load average and the six busiest processes (any user's). */
export function machine() {
  const up = sh("uptime", []);
  const load = (up.match(/load averages?:\s*(.*)$/)?.[1] ?? "").split(/[\s,]+/).filter(Boolean).map(Number);
  // macOS: -r sorts by CPU; Linux ps takes --sort.
  let ps = sh("ps", ["-Ao", "pcpu=,rss=,comm=", "-r"]);
  if (!ps) ps = sh("ps", ["-Ao", "pcpu=,rss=,comm=", "--sort=-pcpu"]);
  const top = ps.split("\n").map((l) => l.trim().match(/^([\d.]+)\s+(\d+)\s+(.*)$/)).filter(Boolean).slice(0, 6)
    .map((m) => ({ cpu: Number(m[1]), mb: Math.round(Number(m[2]) / 1024), name: m[3].split("/").pop().slice(0, 32) }));
  return { at: new Date().toISOString(), uptime: up.match(/up\s+(.*?),\s+\d+ users?/)?.[1] ?? up, load, top };
}

/** Adds one section ({ metrics, detail }) to PERF_JSON, made on first use. */
export function record(section, metrics, detail = {}) {
  const file = process.env.PERF_JSON;
  if (!file) return;
  let doc;
  try { doc = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : null; } catch { doc = null; }
  if (!doc) {
    const repo = dirname(fileURLToPath(import.meta.url));
    doc = { date: new Date().toISOString(), commit: sh("git", ["-C", repo, "rev-parse", "--short", "HEAD"]),
      branch: sh("git", ["-C", repo, "rev-parse", "--abbrev-ref", "HEAD"]), sections: {} };
  }
  doc.sections[section] = { machine: machine(), metrics, detail };
  writeFileSync(file, JSON.stringify(doc, null, 1));
}

/** Median and other quantiles of the finite numbers in a. */
export function q(a, f) {
  const d = a.filter((x) => Number.isFinite(x)).sort((x, y) => x - y);
  return d.length ? d[Math.min(d.length - 1, Math.floor(d.length * f))] : null;
}

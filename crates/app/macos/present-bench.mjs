#!/usr/bin/env node
// The real window's frames as the screen showed them (visual fluency rec 3, Leo 2026-12-07): a by-hand check on a
// logged-in Mac with a screen (the nightly runs have none, and shots' `run:` motions are offscreen, timed as the app
// pays for them, not as the screen shows them). Open Togeda with a project, start this, then within a few seconds do
// the motion to judge (scroll, zoom, play, drag a clip, resize the Detail View) for the whole recording, the rest of the
// screen still. It records Instruments' Animation Hitches attached to Togeda and prints what the display put up: the
// refresh rate, the time between the frames it showed at p50/p95/p99, frames that came late (later than 1.5 refreshes)
// and the hitches macOS counted for Togeda.
//
//   node crates/app/macos/present-bench.mjs [--seconds 10] [--app "/Users/Shared/Togeda Edge/Togeda Edge.app"] [--out dir]
//
// The display's swaps are every surface on that screen, so anything else moving on it (a video, another app's
// animation) counts too: keep the rest still. Keeps the trace (open it in Instruments for the frame-by-frame view).
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (name, dflt) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : dflt; };
const seconds = Number(arg("seconds", "10"));
const app = arg("app", "/Users/Shared/Togeda Edge/Togeda Edge.app");
const out = arg("out", mkdtempSync(join(tmpdir(), "togeda-present-")));
const trace = join(out, "frames.trace");

const pid = (() => {
  try { return execFileSync("pgrep", ["-n", "-f", `${app}/Contents/MacOS/`], { encoding: "utf8" }).trim().split("\n")[0]; } catch { return ""; }
})();
if (!pid) { console.error(`Togeda isn't running (${app}): open it with a project first, then run this again.`); process.exit(1); }

console.log(`Recording ${seconds} s of Togeda (pid ${pid}): start the motion now and keep it going.`);
execFileSync("xcrun", ["xctrace", "record", "--template", "Animation Hitches", "--attach", pid, "--time-limit", `${seconds}s`, "--output", trace, "--no-prompt"], { stdio: ["ignore", "ignore", "inherit"] });

// One table of the trace as rows of raw cells (xctrace writes a value once with an id, then refers to it by ref).
function table(schema) {
  const xml = execFileSync("xcrun", ["xctrace", "export", "--input", trace, "--xpath", `/trace-toc/run[@number="1"]/data/table[@schema="${schema}"]`], { encoding: "utf8", maxBuffer: 1 << 30 });
  const byId = new Map();
  const rows = [];
  for (const row of xml.split("<row>").slice(1)) {
    const body = row.slice(0, row.indexOf("</row>"));
    const cells = [];
    let i = 0;
    while (i < body.length) {
      const lt = body.indexOf("<", i);
      if (lt < 0) break;
      const end = body.indexOf(">", lt);
      const head = body.slice(lt + 1, end);
      const tag = head.split(/[\s/]/)[0];
      const id = head.match(/\bid="(\d+)"/)?.[1];
      const ref = head.match(/\bref="(\d+)"/)?.[1];
      if (head.endsWith("/")) { cells.push(ref ? byId.get(ref) ?? "" : ""); i = end + 1; continue; }
      // The element's whole inside, nested tags and all (the same tag nested inside is not expected).
      const close = body.indexOf(`</${tag}>`, end);
      const inner = body.slice(end + 1, close);
      if (id) byId.set(id, inner);
      cells.push(inner);
      i = close + tag.length + 3;
    }
    rows.push(cells);
  }
  return rows;
}
const ns = (s) => Number(String(s).match(/^\s*(\d+)/)?.[1] ?? NaN);
const pct = (v, p) => { const s = [...v].sort((a, b) => a - b); return s.length ? s[Math.round((s.length - 1) * p)] : NaN; };
const ms = (v) => (v / 1e6).toFixed(2);

// Refresh: the display's vsyncs (timestamp, duration, display name, …).
const vs = table("display-vsyncs-interval").map((r) => ({ at: ns(r[0]), display: r[2] }));
// What the display put up: each swap (swap time, duration, latency, display name, …).
const swaps = table("displayed-surfaces-interval").map((r) => ({ at: ns(r[0]), display: r[3] }));
if (!swaps.length) { console.error(`No frames recorded: is the screen on and the Mac logged in? The trace: ${trace}`); process.exit(1); }
const counts = new Map();
for (const s of swaps) counts.set(s.display, (counts.get(s.display) ?? 0) + 1);
const display = [...counts].sort((a, b) => b[1] - a[1])[0][0];
const times = [...new Set(swaps.filter((s) => s.display === display).map((s) => s.at))].sort((a, b) => a - b);
const gaps = times.slice(1).map((t, i) => t - times[i]);
const vt = vs.filter((v) => v.display === display).map((v) => v.at).sort((a, b) => a - b);
const refresh = pct(vt.slice(1).map((t, i) => t - vt[i]), 0.5);
const late = gaps.filter((g) => g > refresh * 1.5).length;
// Hitches macOS counted (start, duration, process, …), Togeda's only.
const hitches = table("hitches").filter((r) => new RegExp(`\\b${pid}\\b`).test(r[2] ?? "")).map((r) => ns(r[1]));

const span = (times.at(-1) - times[0]) / 1e9;
console.log(`display: ${display.replace(/<[^>]*>/g, "").trim() || "main"}, refresh ${(1e9 / refresh).toFixed(0)} Hz (${ms(refresh)} ms)`);
console.log(`frames shown: ${times.length} in ${span.toFixed(1)} s (${(times.length / span).toFixed(0)} a second)`);
console.log(`between frames: p50=${ms(pct(gaps, 0.5))} p95=${ms(pct(gaps, 0.95))} p99=${ms(pct(gaps, 0.99))} max=${ms(Math.max(...gaps))} ms`);
console.log(`late (over 1.5 refreshes): ${late} of ${gaps.length}; over 16.7 ms: ${gaps.filter((g) => g > 16.7e6).length}`);
console.log(`hitches (Togeda): ${hitches.length}${hitches.length ? `, longest ${ms(Math.max(...hitches))} ms, ${ms(hitches.reduce((a, b) => a + b, 0))} ms in all` : ""}`);
console.log(`trace: ${trace}`);

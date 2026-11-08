// The workflow scenarios as tests (perf-test scenarios.md: 36 Pro Tools and
// Logic tasks by seven personas, and 7 more for later features: SI-03, MX-11,
// MX-12, PO-07, LP-09, LP-10, DE-05). Each scenario opens a fresh project as its
// persona, with the persona's key set, presses the keys that persona would
// press from habit (logged, never failed), does the task the Togeda way and
// checks the scenario's result with numbers: positions in ticks and frames,
// levels and loudness of the exports, time stamps, file names.
// Local only, on Leo's Mac (scripts/local-tests.sh), like the other UI tests.
// Writes results.json, summary.txt (one line per scenario) and report.html
// with a picture of each result into the output folder.
//
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        [BRIDGE_BIN=build-bridge/daw-bridge-headless] [MEDIA_URL=http://localhost:8787] [OUT=folder] [FIXTURES=folder] \
//        node web/scripts/scenarios-e2e.mjs http://localhost:4173/ [LP-04 MX-08 ...]
// Without BRIDGE_BIN the scenarios that need Togeda Bridge are skipped.
//
// In the Mac app: APP_DRIVER=1 TOGEDA_APP=…/Togeda.app (a local build; ./app/)
// runs each scenario's person in the Togeda window, with real AppKit input,
// and its collaborators in headless Chromium. The window's own Bridge (its
// test plug-ins) stands in for BRIDGE_BIN for the person.

import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, inApp } from "./app/playwright.mjs";
import { Result, sleep } from "./scenarios/lib.mjs";
import { fixtures } from "./scenarios/fixtures.mjs";
import { report } from "./scenarios/report.mjs";

const APP = process.argv[2];
const ONLY = process.argv.slice(3).map((s) => s.toUpperCase());
const { RELAY_BIN, DATABASE_URL, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !DATABASE_URL) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... scenarios-e2e.mjs <app url> [ids]");
const HERE = fileURLToPath(new URL(".", import.meta.url));
const OUT = process.env.OUT ?? join(HERE, "..", "scenario-results", new Date().toISOString().slice(0, 16).replace(/[:T]/g, "-"));
mkdirSync(OUT, { recursive: true });
const FIX = fixtures(process.env.FIXTURES ?? join(HERE, "..", "scenario-fixtures"));
const PORT = process.env.RELAY_PORT ?? "8120";
const BRIDGE_PORT = process.env.BRIDGE_PORT ?? "47800";
const CODE = "135790";

const procs = [];
const start = (cmd, env) => { const p = spawn(cmd, [], { env: { ...process.env, ...env }, stdio: "ignore" }); procs.push(p); return p; };
process.on("exit", () => procs.forEach((p) => p.kill()));
start(RELAY_BIN, { PORT, SUPABASE_URL: "" });
if (BRIDGE_BIN) start(BRIDGE_BIN, { DAW_BRIDGE_DATA: mkdtempSync(join(tmpdir(), "bridge-")), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_PORT: BRIDGE_PORT,
  DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_ORIGINS: new URL(APP).origin });
await sleep(1200);

const groups = await Promise.all(["lp", "mx", "po", "cp", "cr", "de", "si"].map((g) => import(`./scenarios/${g}.mjs`)));
const all = groups.flatMap((g) => g.scenarios);
const picked = ONLY.length ? all.filter((s) => ONLY.includes(s.id)) : all;
// BROWSER_CHANNEL=chrome: Google Chrome instead of Playwright's Chromium (AAC and M4A work there).
const browser = await chromium.launch({ ...(process.env.BROWSER_CHANNEL ? { channel: process.env.BROWSER_CHANNEL } : {}), args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors", "--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream"] });
// Audio between two people goes through the media service (the local edge); without it those checks are skipped.
const MEDIA = process.env.MEDIA_URL ?? "http://localhost:8787";
const media = await fetch(MEDIA).then(() => true, () => false);
// Comments and reviews need the api (with the dev sign-in).
const API = process.env.API_URL ?? "http://localhost:8081";
const apiUp = await fetch(`${API}/healthz`).then((x) => x.ok, () => false);
const env = { app: APP, media, api: apiUp ? API : null, relay: `ws://localhost:${PORT}/v1`, browser, fix: FIX, out: OUT, bridge: BRIDGE_BIN || inApp() ? { code: CODE } : null, contexts: [], inApp: inApp() };
if (env.inApp) console.log("In the Togeda window (Mac app): the person in the app, collaborators in headless Chromium.");

const results = [];
const t0 = Date.now();
for (const s of picked) {
  const r = new Result(s.id, s.title, OUT);
  console.log(`${s.id} ${s.title}`);
  const began = Date.now();
  if (s.needs?.includes("bridge") && !env.bridge) { r.skip("the scenario", "skipped: no BRIDGE_BIN (Togeda Bridge)"); r.skipped = true; }
  else if (s.needs?.includes("api") && !env.api) { r.skip("the scenario", `skipped: no api at ${API}`); r.skipped = true; }
  else if (s.needs?.includes("media") && !env.media) { r.skip("the scenario", `skipped: no media service at ${MEDIA}`); r.skipped = true; }
  else if (s.needs?.includes("picture") && FIX.F6?.error) { r.skip("the scenario", `skipped: no picture fixture (${FIX.F6.error})`); r.skipped = true; }
  else {
    env.contexts = [];
    try {
      await Promise.race([s.run(env, r), sleep((s.minutes ?? 4) * 60000).then(() => { throw new Error(`timed out after ${s.minutes ?? 4} min`); })]);
    } catch (e) {
      r.error = String(e.message ?? e).split("\n")[0];
      console.log(`  ERROR ${r.error}`);
      const page = env.contexts.at(-1)?.pages()[0];
      if (page) await r.shot(page, "error");
    }
    for (const c of env.contexts) await c.close().catch(() => {});
  }
  r.ms = Date.now() - began;
  results.push(r);
  console.log(`  -> ${r.verdict} (${(r.ms / 1000).toFixed(0)} s)`);
}
await browser.close();

const sha = await new Promise((ok) => { const p = spawn("git", ["rev-parse", "--short", "HEAD"], { cwd: HERE }); let s = ""; p.stdout.on("data", (d) => (s += d)); p.on("close", () => ok(s.trim() || "?")); });
const meta = { at: new Date().toISOString(), sha, seconds: Math.round((Date.now() - t0) / 1000) };
writeFileSync(join(OUT, "results.json"), JSON.stringify({ ...meta, results }, null, 1));
const { summary, html } = report(meta, results.map((r) => r.toJSON()));
writeFileSync(join(OUT, "summary.txt"), summary);
writeFileSync(join(OUT, "report.html"), html);
console.log(`\n${summary}\nReport: ${join(OUT, "report.html")}`);
process.exit(results.some((r) => r.verdict === "Fail") ? 1 : 0);

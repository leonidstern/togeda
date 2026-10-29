// How long publishing the song to the engine takes (Engine.sync) with many
// clips: once per edit, and when nothing changed. Local only.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/snapshot-bench.mjs http://localhost:4173/ [clips]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "playwright";

const APP = process.argv[2];
const CLIPS = Number(process.argv[3] ?? 2000);
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... snapshot-bench.mjs <app url> [clips]");
const PORT = process.env.RELAY_PORT ?? "8122";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 } })).newPage();
page.on("pageerror", (e) => console.log("error", e.message));
page.on("console", (m) => { if (m.type() === "error" && m.text().includes("snapshot")) console.log("engine:", m.text()); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 }).catch(async (e) => { console.log(await page.evaluate(() => window.__arrange?.status())); throw e; });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });

const prof = process.env.PROFILE ? await page.context().newCDPSession(page) : null;
if (prof) { await prof.send("Profiler.enable"); await prof.send("Profiler.setSamplingInterval", { interval: 100 }); }
await page.evaluate(async ([want, profile]) => {
  const { model, media, engine } = __arrange;
  const base = model.clips().filter((c) => c.blob && !c.lane);
  const tracks = model.tracks();
  // Short copies of the demo's clips over the tracks, every third with a gain line.
  for (let i = model.clips().length; i < want; i++) {
    const b = base[i % base.length], t = tracks[i % tracks.length];
    const id = model.addClip({ track: t.id, tick: (i / tracks.length | 0) * 480, blob: b.blob, frames: 12000, name: "C" });
    if (i % 3 === 0) { model.clip(id).set("gp", [[0, 0], [6000, -6], [11999, 0]]); model.doc.commit(); }
  }
  model.doc.commit();
  const local = { solo: new Set(), audition: null };
  const time = (n, f) => {
    const ts = [];
    for (let i = 0; i < n; i++) { f(i); model.clips(); model.tracks(); const a = performance.now(); engine.sync(model, media, local); ts.push(performance.now() - a); }
    ts.sort((x, y) => x - y);
    return { median: +ts[n >> 1].toFixed(2), p90: +ts[Math.floor(n * 0.9)].toFixed(2) };
  };
  window.__bench = { local, time, profile };
}, [CLIPS, !!process.env.PROFILE]);
if (prof) await prof.send("Profiler.start");
const r = await page.evaluate(() => {
  const { model, media, engine } = __arrange, { local, time } = __bench;
  engine.sync(model, media, local);
  const clip = model.clips()[0];
  return {
    clips: model.clips().length,
    edit: __bench.profile ? null : time(60, (i) => { model.clip(clip.id).set("gainDb", -(i % 12) - 1); model.doc.commit(); }),
    same: time(60, () => {}),
  };
});
console.log(JSON.stringify(r));
if (prof) { // functions by time spent in them (self), top 15
  const { profile } = await prof.send("Profiler.stop");
  const self = new Map(), dt = profile.timeDeltas, byId = new Map(profile.nodes.map((n) => [n.id, n]));
  profile.samples.forEach((id, k) => { const f = byId.get(id).callFrame, key = `${f.functionName || "(anon)"} ${f.url.split("/").pop()}:${f.lineNumber}`; self.set(key, (self.get(key) ?? 0) + (dt[k] ?? 0) / 1000); });
  for (const [k, ms] of [...self].sort((a, b) => b[1] - a[1]).slice(0, 15)) console.log(ms.toFixed(1).padStart(8), k);
  // Time in each function and what it calls, under Engine.sync.
  const total = new Map(), parent = new Map();
  for (const n of profile.nodes) for (const c of n.children ?? []) parent.set(c, n.id);
  const hits = new Map();
  profile.samples.forEach((id, k) => hits.set(id, (hits.get(id) ?? 0) + (dt[k] ?? 0) / 1000));
  for (const [id, ms] of hits) {
    const seen = new Set();
    for (let n = id; n !== undefined; n = parent.get(n)) {
      const f = byId.get(n).callFrame, key = `${f.functionName || "(anon)"} ${f.url.split("/").pop()}:${f.lineNumber}`;
      if (!seen.has(key)) { seen.add(key); total.set(key, (total.get(key) ?? 0) + ms); }
    }
  }
  console.log("-- inclusive");
  for (const [k, ms] of [...total].sort((a, b) => b[1] - a[1]).slice(0, 30)) console.log(ms.toFixed(1).padStart(8), k);
}
process.exit(0); // closing the browser can hang with the engine running

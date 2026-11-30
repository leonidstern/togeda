// The React panels on a big project: 100 tracks (TRACKS) and 12 scenes
// (SCENES) with Session View clips in most slots. Main-thread time per
// press, click, drag step or scroll frame in the track headers and the
// Session View, the page's element count in each view, and the slowest
// task. The timeline itself is timeline-bench's.
// Local only: RELAY_BIN=... DATABASE_URL=... node scripts/panels-bench.mjs <app url>
// PERF_JSON=<file> adds each case's numbers to that file (local-tests.sh --perf).
// PROFILE=1 lists the hottest functions per case (best on a build with --minify false).
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "playwright";
import { metric, record } from "./perf-lib.mjs";

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... panels-bench.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8098";
const TRACKS = Number(process.env.TRACKS ?? 100), SCENES = Number(process.env.SCENES ?? 12);
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await new Promise((r) => setTimeout(r, 1000));

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--enable-gpu-rasterization", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: Number(process.env.DPR ?? 1) });
page.on("pageerror", (e) => console.log("pageerror", e.message));
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 30000 });
// The tracks, the scenes and a clip in about two slots of three, as one commit.
await page.evaluate(([n, scenes]) => {
  const a = __arrange, m = a.model, s = a.session.data;
  for (let i = m.tracks().length; i < n; i++) m.addTrack(`Track ${i + 1}`);
  const ids = m.tracks().map((t) => t.id);
  const sc = Array.from({ length: scenes }, (_, i) => s.addScene(`Scene ${i + 1}`, i, false));
  ids.forEach((t, i) => sc.forEach((id, j) => { if ((i + j) % 3) s.addClip({ track: t, scene: id, blob: null, frames: 96000, name: `Clip ${i + 1}.${j + 1}` }, false); }));
  m.doc.commit();
}, [TRACKS, SCENES]);
await page.waitForFunction((n) => document.querySelectorAll("#header-rows .th[data-track]").length >= Math.min(n, 8), TRACKS, { timeout: 30000 });
// Session View builds itself hidden once the page is idle (Session.tsx): out of the cases' way.
await page.waitForFunction(() => !!document.querySelector("#session[hidden]"), null, { timeout: 30000 }).catch(() => console.log("Session View wasn't built ahead"));
await page.waitForTimeout(1500);

const cdp = await page.context().newCDPSession(page);
await cdp.send("Profiler.enable");
await cdp.send("Profiler.setSamplingInterval", { interval: 100 });
await page.evaluate(() => {
  window.__lt = [];
  new PerformanceObserver((l) => { for (const x of l.getEntries()) window.__lt.push(x.duration); }).observe({ type: "longtask" });
});
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const nodes = () => page.evaluate(() => document.getElementsByTagName("*").length);
const results = {};
const measure = async (label, per, fn) => {
  await sleep(400);
  await page.evaluate(() => { window.__lt = []; });
  await cdp.send("Profiler.start");
  const t0 = Date.now();
  const n = await fn();
  await sleep(300);
  const { profile } = await cdp.send("Profiler.stop");
  const idle = new Set(profile.nodes.filter((x) => ["(idle)", "(program)", "(garbage collector)"].includes(x.callFrame.functionName)).map((x) => x.id));
  let busy = 0;
  profile.samples.forEach((id, i) => { if (!idle.has(id)) busy += (profile.timeDeltas[i] ?? 0) / 1000; });
  const lt = await page.evaluate(() => window.__lt);
  const longest = Math.round(Math.max(0, ...lt));
  results[label] = { per, n, busy: busy / n, longest, secs: (Date.now() - t0) / 1000 };
  console.log(`${label}: ${(busy / n).toFixed(1)} ms of main thread per ${per} (${n}); longest task ${longest} ms`);
  if (!process.env.PROFILE) return;
  const parent = new Map(), dt = new Map(), total = new Map();
  for (const x of profile.nodes) for (const c of x.children ?? []) parent.set(c, x);
  profile.samples.forEach((id, i) => dt.set(id, (dt.get(id) ?? 0) + (profile.timeDeltas[i] ?? 0) / 1000));
  const byId = new Map(profile.nodes.map((x) => [x.id, x]));
  for (const [id, t] of dt) {
    if (idle.has(id)) continue;
    const seen = new Set();
    for (let x = byId.get(id); x; x = parent.get(x.id)) {
      const k = `${x.callFrame.functionName || "(anon)"}:${x.callFrame.lineNumber}`;
      if (!seen.has(k)) { seen.add(k); total.set(k, (total.get(k) ?? 0) + t); }
    }
  }
  console.log("  " + [...total].filter(([k]) => !/^\(anon\)|^(\(root\)|frame:|run|.*Task|dispatch)/.test(k)).sort((a, b) => b[1] - a[1]).slice(0, 22).map(([k, v]) => `${k} ${(v / n).toFixed(1)}`).join(" | "));
};
const path = async (pts) => {
  await page.mouse.move(pts[0][0], pts[0][1]);
  await page.mouse.down();
  for (const [x, y] of pts.slice(1)) { await page.mouse.move(x, y); await sleep(16); }
  await page.mouse.up();
  return pts.length - 1;
};
/** One wheel event per animation frame over `sel`, in the page. */
const wheel = (sel, dx, dy, frames = 120) => page.evaluate(async ([sel, dx, dy, frames]) => {
  const el = document.querySelector(sel), r = el.getBoundingClientRect();
  for (let i = 0; i < frames; i++) {
    const s = i < frames / 2 ? 1 : -1;
    el.dispatchEvent(new WheelEvent("wheel", { clientX: r.x + r.width / 2, clientY: r.y + r.height / 2, deltaX: dx * s, deltaY: dy * s, bubbles: true, cancelable: true }));
    await new Promise((res) => requestAnimationFrame(() => res()));
  }
  return frames;
}, [sel, dx, dy, frames]);

// ---------- Arrangement View: the track headers ----------
const arrangeNodes = await nodes();
console.log(`Arrangement View: ${arrangeNodes} elements, ${await page.evaluate(() => document.querySelectorAll("#header-rows .th").length)} header rows in the page`);
const visible = () => page.evaluate(() => {
  const v = document.getElementById("header-viewport").getBoundingClientRect();
  return [...document.querySelectorAll("#header-rows .th[data-track]")].map((e) => ({ id: e.dataset.track, r: e.getBoundingClientRect() }))
    .filter((x) => x.id !== "master" && x.r.top >= v.top && x.r.bottom <= v.bottom - 60).map((x) => ({ id: x.id, x: x.r.left + 150, y: x.r.top + 10 }));
});
let vis = await visible();
await measure("select a track (header click)", "click", async () => {
  for (let i = 0; i < 12; i++) { const v = vis[i % vis.length]; await page.mouse.click(v.x, v.y); await sleep(120); }
  return 12;
});
await measure("mute a track", "edit", async () => {
  const id = vis[1].id;
  for (let i = 0; i < 10; i++) { await page.evaluate(([id, on]) => __arrange.model.setTrack(id, { mute: on }), [id, i % 2 === 0]); await sleep(120); }
  return 10;
});
await measure("rename a track (a collaborator's kind of edit)", "edit", async () => {
  const id = vis[2].id;
  for (let i = 0; i < 10; i++) { await page.evaluate(([id, i]) => __arrange.model.setTrack(id, { name: `Renamed ${i}` }), [id, i]); await sleep(120); }
  return 10;
});
await measure("track height drag", "move", async () => {
  const box = await page.locator(`[data-height-grip="${vis[2].id}"]`).boundingBox();
  const x = box.x + box.width / 2, y = box.y + box.height / 2;
  return path(Array.from({ length: 121 }, (_, i) => [x, y + (i <= 60 ? i : 120 - i)]));
});
await page.evaluate(() => { __arrange.st.heights.clear(); __arrange.act.invalidate(); });
await measure("scroll the tracks (wheel)", "frame", () => wheel("#canvas", 0, 30));
await measure("scroll the tracks (wheel) over the headers", "frame", () => wheel("#header-viewport", 0, 30));

// ---------- Session View ----------
await page.mouse.click(5, 5);
await page.evaluate(() => document.activeElement?.blur?.());
// Also the time you wait: from the press to the frame that shows it.
let shownIn = 0;
await measure("open Session View (first time)", "press", async () => {
  shownIn = await page.evaluate(async () => {
    const t0 = performance.now();
    __arrange.act.setView("session");
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    return performance.now() - t0;
  });
  await sleep(800);
  return 1;
});
console.log(`  shown after ${shownIn.toFixed(0)} ms`);
results["open Session View (first time), shown after"] = { per: "press", n: 1, busy: shownIn, longest: 0 };
await page.waitForSelector("#session [data-slot]");
const sessionNodes = await nodes();
console.log(`Session View: ${sessionNodes} elements, ${await page.evaluate(() => document.querySelectorAll("#session [data-slot]").length)} slots in the page`);
await measure("back to Arrangement and to Session View again", "press", async () => {
  for (let i = 0; i < 4; i++) { await page.evaluate((v) => __arrange.act.setView(v), i % 2 ? "session" : "arrange"); await sleep(400); }
  return 4;
});
const slots = await page.evaluate(() => {
  const box = document.querySelector("#session-grid").getBoundingClientRect();
  return [...document.querySelectorAll("#session [data-lclip]")].map((e) => e.getBoundingClientRect()).filter((r) => r.top > box.top + 40 && r.bottom < box.top + 300 && r.right < 1300 && r.left > 0)
    .slice(0, 12).map((r) => ({ x: r.left + 60, y: r.top + 26 }));
});
await measure("select a Session clip (click)", "click", async () => {
  for (let i = 0; i < 12; i++) { const s = slots[i % slots.length]; await page.mouse.click(s.x, s.y); await sleep(120); }
  return 12;
});
await measure("arrow keys between slots", "press", async () => {
  for (let i = 0; i < 12; i++) { await page.keyboard.press(i < 6 ? "ArrowRight" : "ArrowDown"); await sleep(120); }
  return 12;
});
// The browser scrolls a box itself (a synthetic wheel event doesn't): 30 px a frame, as a trackpad.
const scrollBox = (dx, dy, frames = 120) => page.evaluate(async ([dx, dy, frames]) => {
  const el = document.querySelector("#session > div");
  for (let i = 0; i < frames; i++) {
    const s = i < frames / 2 ? 1 : -1;
    el.scrollLeft += dx * s; el.scrollTop += dy * s;
    await new Promise((res) => requestAnimationFrame(() => res()));
  }
  return frames;
}, [dx, dy, frames]);
await measure("scroll the Session View sideways", "frame", () => scrollBox(30, 0));
await measure("scroll the Session View down", "frame", () => scrollBox(0, 20));
await page.evaluate(() => { const el = document.querySelector("#session > div"); el.scrollLeft = 0; el.scrollTop = 0; });
await sleep(300);
const fader = await page.evaluate(() => {
  const el = [...document.querySelectorAll("#session [data-strip] [role=slider], #session [data-strip] [data-fader]")][1];
  if (!el) return null;
  const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
});
if (fader) await measure("fader drag in the Session View mixer", "move", () => path(Array.from({ length: 61 }, (_, i) => [fader.x, fader.y + (i <= 30 ? -i : i - 60)])));
await measure("a collaborator's kind of edit with Session View open", "edit", async () => {
  const id = vis[2].id;
  for (let i = 0; i < 10; i++) { await page.evaluate(([id, i]) => __arrange.model.setTrack(id, { name: `Again ${i}` }), [id, i]); await sleep(120); }
  return 10;
});

const metrics = {
  "panels: elements in Arrangement View": metric(arrangeNodes, "", "lower", 50),
  "panels: elements in Session View": metric(sessionNodes, "", "lower", 50),
};
for (const [label, r] of Object.entries(results)) {
  metrics[`panels ${label}: main thread per ${r.per}`] = metric(r.busy, "ms", "lower", 0.5);
  metrics[`panels ${label}: longest task`] = metric(r.longest, "ms", "lower", 10);
}
record("panels-bench", metrics, { tracks: TRACKS, scenes: SCENES, cases: results });
await browser.close();
process.exit(0);

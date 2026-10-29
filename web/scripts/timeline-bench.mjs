// Timeline redraw at 30 tracks (stress X5): scroll and zoom with the wheel
// over 30 tracks of clips, and report the time spent drawing per frame.
// Local only: RELAY_BIN=... DATABASE_URL=... node scripts/timeline-bench.mjs <app url>
// PERF_JSON=<file> adds each case's draw median and p95 to that file
// (local-tests.sh --perf).
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";
import { metric, record } from "./perf-lib.mjs";

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... timeline-bench.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8097";
// FILM=1: film-size material (a dialog conform): 100 tracks of 50 short clips each,
// 5,000 clips that each show their own part of their file (no shared shapes).
const FILM = process.env.FILM === "1";
const TRACKS = Number(process.env.TRACKS ?? (FILM ? 100 : 30));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await new Promise((r) => setTimeout(r, 1000));

// A 20 s file per track, each a little different (noise bursts over a tone).
const RATE = 48000, SECS = FILM ? 10 : 20, dir = mkdtempSync(join(tmpdir(), "bench-"));
const files = [];
for (let t = 0; t < TRACKS; t++) {
  const n = RATE * SECS, data = Buffer.alloc(n * 2);
  let seed = t + 1;
  for (let i = 0; i < n; i++) {
    seed = (seed * 16807) % 2147483647;
    const env = Math.exp(-((i % 12000) / 3000));
    const v = 0.4 * Math.sin((2 * Math.PI * (110 + t * 20) * i) / RATE) + 0.4 * env * (seed / 2147483647 - 0.5);
    data.writeInt16LE(Math.round(v * 32767), i * 2);
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + data.length, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22); h.writeUInt32LE(RATE, 24); h.writeUInt32LE(RATE * 2, 28);
  h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(data.length, 40);
  const f = join(dir, `Track ${String(t + 1).padStart(2, "0")}.wav`);
  writeFileSync(f, Buffer.concat([h, data]));
  files.push(f);
}

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--enable-gpu-rasterization", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: Number(process.env.DPR ?? 2) });
page.on("pageerror", (e) => console.log("pageerror", e.message));
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.setInputFiles("#file", files);
await page.waitForFunction((n) => __arrange.model.clips().length >= n, TRACKS, { timeout: 180000 });
// Six more copies along each track: about 70 bars of song. FILM: 50 clips of 1.6 s on each
// track, 2.4 s apart, each from its own place in the file.
await page.evaluate((film) => {
  const m = __arrange.model, R = 48000;
  if (film) {
    const len = Math.round(1.6 * R);
    for (const c of m.clips()) {
      const at = (j) => Math.round(((j * 0.163) % 8) * R);
      m.setSpan(c.id, { ...c.span, s: 0, o: at(0), n: len }, false);
      for (let j = 1; j < 50; j++) m.addClip({ track: c.span.t, tick: m.framesToTicks(j * 2.4 * R), blob: c.blob, frames: len, offset: at(j), name: `${c.name} ${j + 1}` }, false);
    }
    m.doc.commit();
  } else for (const c of m.clips()) for (let k = 1; k <= 6; k++) m.addClip({ track: c.span.t, tick: c.span.s + k * m.lengthTicks(c), blob: c.blob, frames: c.span.n, name: c.name });
  __arrange.st.pxPerTick = 1600 / (m.ticksPerBar() * 32);
  __arrange.st.scrollTick = 0;
}, FILM);
await page.waitForFunction(() => [...new Set(__arrange.model.clips().map((c) => c.blob))].every((h) => __arrange.media.wave(h)), null, { timeout: 120000 });
await page.waitForTimeout(1500);

// Time in canvas.draw and in the whole frame callback.
await page.evaluate(() => {
  const cv = __arrange.canvas(), draw = cv.draw.bind(cv);
  window.__draws = [];
  cv.draw = (s, v) => { const t = performance.now(); draw(s, v); window.__draws.push(performance.now() - t); };
});
// In-page: one wheel event per animation frame, as a trackpad sends them;
// the gap between frames is what the eye sees.
const stats = {};
const go = async (label, ev, play) => {
  const r = await page.evaluate(([label, src, play]) => window.__bench(label, eval(src), play), [label, ev.toString(), play]);
  console.log(r.line);
  stats[label] = r.stats;
};
await page.evaluate(() => {
  window.__bench = async (label, ev, play) => {
    const el = document.querySelector("#canvas"), r = el.getBoundingClientRect();
    if (play) __arrange.play();
    await new Promise((res) => setTimeout(res, 300));
    window.__draws = [];
    const gaps = [];
    let last = performance.now();
    for (let i = 0; i < 120; i++) {
      const e = ev(i);
      el.dispatchEvent(new WheelEvent("wheel", { clientX: r.x + r.width / 2, clientY: r.y + r.height / 2, deltaX: e.dx ?? 0, deltaY: e.dy ?? 0, ctrlKey: !!e.zoom, bubbles: true, cancelable: true }));
      await new Promise((res) => requestAnimationFrame(() => res()));
      const now = performance.now(); gaps.push(now - last); last = now;
    }
    if (play) __arrange.stop();
    const q = (a, f) => { const d = a.slice().sort((x, y) => x - y); return d[Math.min(d.length - 1, Math.floor(d.length * f))] ?? 0; };
    const d = window.__draws;
    return { line: `${label}: frame median ${q(gaps, 0.5).toFixed(1)} ms, p90 ${q(gaps, 0.9).toFixed(1)} ms; draw median ${q(d, 0.5).toFixed(1)} ms, p90 ${q(d, 0.9).toFixed(1)} ms, ${d.length} draws`,
      stats: { draws: d.length, drawMed: q(d, 0.5), drawP95: q(d, 0.95), frameMed: q(gaps, 0.5), frameP90: q(gaps, 0.9) } };
  };
});
await go("scroll sideways", (i) => ({ dx: 20 }));
await go("scroll down/up", (i) => ({ dy: i < 60 ? 15 : -15 }));
await go("zoom", (i) => ({ dy: i < 60 ? -8 : 8, zoom: true }));
await go("playing, still", () => ({}), true);
await go("playing, scroll down/up", (i) => ({ dy: i < 60 ? 15 : -15 }), true);
const metrics = {};
for (const [label, s] of Object.entries(stats)) {
  metrics[`timeline ${label}: draw median`] = metric(s.drawMed, "ms", "lower", 0.5);
  metrics[`timeline ${label}: draw p95`] = metric(s.drawP95, "ms", "lower", 1);
}
record("timeline-bench", metrics, { tracks: TRACKS, cases: stats });
if (FILM || process.env.EDITS) await edits();
await browser.close();
process.exit(0);

// FILM (or EDITS=1): the pointer and edits on the big song. Main-thread time
// (a CPU profile's busy samples) per pointer move or per edit, the longest
// task, and how often the engine took the song.
async function edits() {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Profiler.enable");
  await cdp.send("Profiler.setSamplingInterval", { interval: 100 });
  await page.evaluate(() => {
    const e = __arrange.engine, sync = e.sync.bind(e);
    window.__syncs = 0; e.sync = (...a) => { window.__syncs++; return sync(...a); };
    window.__lt = [];
    new PerformanceObserver((l) => { for (const x of l.getEntries()) window.__lt.push(x.duration); }).observe({ type: "longtask" });
  });
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const measure = async (label, per, fn) => {
    await sleep(400);
    await page.evaluate(() => { window.__syncs = 0; window.__lt = []; });
    await cdp.send("Profiler.start");
    const n = await fn();
    await sleep(300);
    const { profile } = await cdp.send("Profiler.stop");
    const idle = new Set(profile.nodes.filter((x) => ["(idle)", "(program)"].includes(x.callFrame.functionName)).map((x) => x.id));
    let busy = 0;
    profile.samples.forEach((id, i) => { if (!idle.has(id)) busy += (profile.timeDeltas[i] ?? 0) / 1000; });
    const { syncs, lt } = await page.evaluate(() => ({ syncs: window.__syncs, lt: window.__lt }));
    console.log(`${label}: ${(busy / n).toFixed(1)} ms of main thread per ${per} (${n}); longest task ${Math.round(Math.max(0, ...lt))} ms; engine took the song ${syncs}x`);
    if (!process.env.PROFILE) return;
    // PROFILE=1 (best on a build with --minify false): time inside each function, per move or edit.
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
  const geo = () => page.evaluate(() => {
    const a = __arrange, st = a.st, sc = a.scene(), r = document.getElementById("canvas").getBoundingClientRect();
    const y = (i) => r.top + a.rulerH + sc.rows[i].y - st.scrollY;
    const rows = sc.rows.map((x, i) => ({ i, y: y(i), h: x.h, kind: x.kind, trackId: x.trackId })).filter((x) => x.kind === "track" && x.y > r.top + a.rulerH && x.y + x.h < r.bottom);
    const x = (t) => r.left + (t - st.scrollTick) * st.pxPerTick;
    return { r: { left: r.left, top: r.top, w: r.width, h: r.height }, rows, clips: sc.clips.filter((c) => c.editable && rows.some((w) => w.i === c.row)).map((c) => ({ id: c.clipId, row: c.row, x0: x(c.s), x1: x(c.e) })) };
  });
  const home = async () => {
    await page.keyboard.press("Escape");
    await page.evaluate(() => { const a = __arrange; a.st.range = null; a.st.selection = []; a.st.scrollY = 0; a.st.scrollTick = 0; a.st.pxPerTick = 1600 / (a.model.ticksPerBar() * 12); a.locate(0); a.act.selectRange?.(null); });
    await sleep(300);
  };
  const path = async (pts) => {
    await page.mouse.move(pts[0][0], pts[0][1]);
    await page.mouse.down();
    for (const [x, y] of pts.slice(1)) { await page.mouse.move(x, y); await sleep(16); }
    await page.mouse.up();
    return pts.length - 1;
  };
  await home();
  let g = await geo();
  const rowAt = (k) => g.rows[k];
  await measure("hover across clips", "move", async () => {
    const row = rowAt(2), y = row.y + row.h * 0.6;
    for (let i = 0; i < 120; i++) { await page.mouse.move(g.r.left + 20 + i * 12, y); await sleep(16); }
    return 120;
  });
  await home(); g = await geo();
  await measure("range drag over 5 tracks", "move", async () => {
    const row = rowAt(1), c = g.clips.find((x) => x.row === row.i && x.x0 > g.r.left + 60);
    const x0 = c.x0 + 8, y0 = row.y + row.h * 0.75;
    return path(Array.from({ length: 121 }, (_, i) => [x0 + i * 6, y0 + Math.min(i, 60) * (row.h * 4 / 60)]));
  });
  await home(); g = await geo();
  await measure("track height drag", "move", async () => {
    const box = await page.locator(`[data-height-grip="${rowAt(2).trackId}"]`).boundingBox();
    const x = box.x + box.width / 2, y = box.y + box.height / 2;
    return path(Array.from({ length: 121 }, (_, i) => [x, y + (i <= 60 ? i : 120 - i)]));
  });
  await page.evaluate(() => { __arrange.st.heights.clear(); });
  await home(); g = await geo();
  await measure("clip move drag, Snap on", "move", async () => {
    const row = rowAt(3), c = g.clips.find((x) => x.row === row.i && x.x0 > g.r.left + 100);
    return path(Array.from({ length: 61 }, (_, i) => [c.x0 + 12 + i * 4, row.y + 7]));
  });
  await page.keyboard.press("Meta+z"); await home(); g = await geo();
  await measure("trim the right edge of 20 selected clips, Snap on", "move", async () => {
    const c0 = g.clips.find((x) => x.row === rowAt(0).i && x.x0 > g.r.left + 100);
    const keys = await page.evaluate((id) => {
      const m = __arrange.model, s = m.clipById(id).span.s, tracks = new Set(m.tracks().slice(0, 20).map((t) => t.id));
      const ids = m.clips().filter((c) => tracks.has(c.span.t) && Math.abs(c.span.s - s) < 2).map((c) => c.id);
      __arrange.st.selection = ids; return ids;
    }, c0.id);
    const row = rowAt(0);
    return keys.length && path(Array.from({ length: 61 }, (_, i) => [c0.x1 - 2 - i * 0.8, row.y + row.h * 0.6]));
  });
  await page.keyboard.press("Meta+z"); await home();
  await page.mouse.click(5, 5);
  await page.evaluate(() => document.activeElement?.blur?.());
  await measure("Select All", "press", async () => { await page.keyboard.press("Meta+a"); await sleep(500); return 1; });
  const tid = await page.evaluate(() => __arrange.model.tracks()[0].id);
  await measure(`a mute click with all ${await page.evaluate(() => __arrange.st.selection.length)} clips selected`, "click", async () => {
    for (let i = 0; i < 10; i++) { await page.evaluate(([id, on]) => __arrange.model.setTrack(id, { mute: on }), [tid, i % 2 === 0]); await sleep(150); }
    return 10;
  });
  await measure("nudge all selected clips (Right arrow)", "press", async () => { await page.keyboard.press("ArrowRight"); await sleep(800); return 1; });
  await measure("Undo the nudge", "press", async () => { await page.keyboard.press("Meta+z"); await sleep(800); return 1; });
}

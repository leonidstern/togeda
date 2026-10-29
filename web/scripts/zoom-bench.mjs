// Zoom and scroll smoothness at 30 tracks: wheel scroll, trackpad pinch,
// mouse wheel zoom and deep zooms over 30 tracks of clips, with the time the
// timeline draw takes per frame, how much of it builds waveforms, and the
// slowest frames. Headless GPU time isn't counted (its fps mean nothing).
// Local only: RELAY_BIN=... DATABASE_URL=... node scripts/zoom-bench.mjs <app url>
// ONLY=ADE runs those cases; PROFILE=1 adds a CPU profile (INCL=frame,draw:
// time inside those functions; CALLERS=name: who calls it); SHOTS=<dir>
// takes pictures at five zooms instead (before/after looks); FIXTURE=fades
// gives the files straight fades and decaying hits. PERF_JSON=<file> adds
// each case's draw median and p95 to that file (local-tests.sh --perf).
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
    // FIXTURE=fades: tone bursts with straight fades in and out, then hits that decay (edges to judge antialiasing by).
    const b = i % RATE, fade = Math.min(1, b / 9600, Math.max(0, (36000 - b) / 9600));
    const v = process.env.FIXTURE === "fades"
      ? (t % 2 ? 0.9 * Math.exp(-((i % 24000) / 4000)) * (seed / 2147483647 - 0.5) * 2 : 0.8 * fade * Math.sin((2 * Math.PI * 220 * i) / RATE))
      : 0.4 * Math.sin((2 * Math.PI * (110 + t * 20) * i) / RATE) + 0.4 * env * (seed / 2147483647 - 0.5);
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

// ---- zoom-bench additions: where a frame's time goes, and the spikes ----
await page.evaluate(() => {
  const cv = __arrange.canvas();
  const draw = cv.draw.bind(cv), wp = cv.wavePath.bind(cv), bw = cv.buildWave?.bind(cv);
  if (bw) cv.buildWave = (...a) => { const r = bw(...a); if (window.__f) { window.__f.builds++; if (r.line) window.__f.lineBuilds++; } return r; };
  window.__f = null; // the current frame's numbers
  cv.wavePath = (...a) => {
    const t = performance.now(), before = cv.waves.get(a[0].key);
    const r = wp(...a);
    const after = cv.waves.get(a[0].key);
    if (window.__f) { window.__f.wave += performance.now() - t; if (!bw && after !== before) { window.__f.builds++; if (after?.line) window.__f.lineBuilds++; } if (r?.line || r?.e?.line) window.__f.lineDraws++; }
    return r;
  };
  // CanvasKit calls per frame (each is a JS-to-Wasm crossing).
  const cnv = cv.surface.getCanvas(), proto = Object.getPrototypeOf(cnv);
  for (const k of ["drawRect", "drawPath", "drawVertices", "drawText", "drawTextBlob", "drawLine", "drawRRect", "drawImage", "drawImageRect", "save", "restore", "clipRect", "translate", "scale"]) {
    const f = proto[k]; if (!f) continue;
    proto[k] = function (...a) { if (!window.__f) return f.apply(this, a); window.__f.calls++; const t = performance.now(); const r = f.apply(this, a); window.__f["t_" + k] = (window.__f["t_" + k] ?? 0) + performance.now() - t; return r; };
  }
  const flush = Object.getPrototypeOf(cv.surface).flush;
  window.__frames = [];
  cv.draw = (s, v) => {
    window.__f = { total: 0, wave: 0, builds: 0, calls: 0, flush: 0, lineBuilds: 0, lineDraws: 0, t0: performance.now() - (window.__runStart ?? 0) };
    const sf = cv.surface, of = sf.flush.bind(sf);
    sf.flush = () => { const t = performance.now(); of(); window.__f.flush += performance.now() - t; };
    const t = performance.now(); draw(s, v); window.__f.total = performance.now() - t;
    delete sf.flush;
    window.__frames.push(window.__f); window.__f = null;
  };
  const q = (a, f) => { const d = a.slice().sort((x, y) => x - y); return d[Math.min(d.length - 1, Math.floor(d.length * f))] ?? 0; };
  window.__report = (label, gaps) => {
    const fr = window.__frames, tot = fr.map((f) => f.total);
    const sum = (k) => fr.reduce((a, f) => a + f[k], 0);
    const slow = tot.filter((t) => t > 8).length, vslow = tot.filter((t) => t > 16.7).length;
    return `${label}: draw med ${q(tot, 0.5).toFixed(1)} p90 ${q(tot, 0.9).toFixed(1)} max ${Math.max(0, ...tot).toFixed(1)} ms; >8ms ${slow}, >16.7ms ${vslow} of ${fr.length}; ` +
      `in wave ${(100 * sum("wave") / Math.max(1e-9, sum("total"))).toFixed(0)}%, builds ${sum("builds")} (${fr.filter((f) => f.builds).length} frames), flush ${(sum("flush") / Math.max(1, fr.length)).toFixed(2)} ms/fr, calls/fr ${Math.round(sum("calls") / Math.max(1, fr.length))}, path/fr ${(fr.reduce((a, f) => a + (f.t_drawPath ?? 0), 0) / Math.max(1, fr.length)).toFixed(1)} ms` +
      `; worst: ${fr.slice().sort((a, b) => b.total - a.total).slice(0, 4).map((f) => `${f.total.toFixed(0)}ms(wave ${f.wave.toFixed(0)}, ${f.builds} builds ${f.lineBuilds} line, ${f.lineDraws} line draws, at ${(f.t0/1000).toFixed(1)}s, flush ${f.flush.toFixed(0)}, path ${(f.t_drawPath ?? 0).toFixed(0)}, verts ${(f.t_drawVertices ?? 0).toFixed(0)}, rect ${(f.t_drawRect ?? 0).toFixed(0)}, text ${((f.t_drawText ?? 0) + (f.t_drawTextBlob ?? 0)).toFixed(0)})`).join(" ")}` + (gaps ? `; frame gap med ${q(gaps, 0.5).toFixed(1)} p90 ${q(gaps, 0.9).toFixed(1)} max ${Math.max(...gaps).toFixed(1)}` : "");
  };
  window.__stats = () => {
    const tot = window.__frames.map((f) => f.total);
    return { frames: tot.length, drawMed: q(tot, 0.5), drawP95: q(tot, 0.95), drawMax: Math.max(0, ...tot), over16: tot.filter((t) => t > 16.7).length };
  };
  window.__run = async (label, n, ev, tail = 0) => {
    const el = document.querySelector("#canvas"), r = el.getBoundingClientRect();
    await new Promise((res) => setTimeout(res, 400));
    window.__frames = []; window.__runStart = performance.now();
    const gaps = []; let last = performance.now();
    for (let i = 0; i < n; i++) {
      const e = ev(i);
      if (e) el.dispatchEvent(new WheelEvent("wheel", { clientX: r.x + (e.x ?? r.width / 2), clientY: r.y + r.height / 2, deltaX: e.dx ?? 0, deltaY: e.dy ?? 0, ctrlKey: !!e.zoom, bubbles: true, cancelable: true }));
      await new Promise((res) => requestAnimationFrame(() => res()));
      const now = performance.now(); gaps.push(now - last); last = now;
    }
    if (tail) await new Promise((res) => setTimeout(res, tail)); // the settle redraw after a zoom
    return { line: window.__report(label, gaps), stats: window.__stats() };
  };
});
const ONLY = process.env.ONLY;
const cdp = process.env.PROFILE ? await page.context().newCDPSession(page) : null;
if (cdp) { await cdp.send("Profiler.enable"); await cdp.send("Profiler.setSamplingInterval", { interval: 200 }); }
const stats = {};
const run = async (label, n, ev, tail) => {
  if (ONLY && !ONLY.includes(label[0])) return;
  if (cdp) await cdp.send("Profiler.start");
  const res = await page.evaluate(([l, n, s, t]) => window.__run(l, n, eval(s), t), [label, n, ev.toString(), tail ?? 0]);
  console.log(res.line);
  stats[label] = res.stats;
  if (!cdp) return;
  const { profile } = await cdp.send("Profiler.stop");
  const self = new Map(), dt = new Map();
  profile.samples.forEach((id, i) => dt.set(id, (dt.get(id) ?? 0) + (profile.timeDeltas[i] ?? 0)));
  let total = 0;
  for (const nd of profile.nodes) {
    const t = (dt.get(nd.id) ?? 0) / 1000; total += t;
    const f = nd.callFrame, k = `${f.functionName || "(anon)"} ${f.url.split("/").pop()}:${f.lineNumber}`;
    self.set(k, (self.get(k) ?? 0) + t);
  }
  if (process.env.INCL) {
    const kids = new Map(profile.nodes.map((nd) => [nd.id, nd.children ?? []])), byId = new Map(profile.nodes.map((nd) => [nd.id, nd]));
    const incl = (id) => (dt.get(id) ?? 0) / 1000 + kids.get(id).reduce((a, c) => a + incl(c), 0);
    for (const name of process.env.INCL.split(",")) {
      let t = 0;
      const walk = (id, inside) => { const nd = byId.get(id); const hit = !inside && nd.callFrame.functionName === name; if (hit) t += incl(id); for (const c of kids.get(id)) walk(c, inside || hit); };
      walk(profile.nodes[0].id, false);
      console.log(`  ${name}: ${(t / n).toFixed(2)} ms/frame inclusive`);
    }
  }
  const busy = [...self].filter(([k]) => !k.startsWith("(idle)")).reduce((a, [, v]) => a + v, 0);
  console.log(`  main thread busy ${busy.toFixed(0)} ms over ${n} frames = ${(busy / n).toFixed(1)} ms/frame`);
  const parent = new Map(); for (const nd of profile.nodes) for (const ch of nd.children ?? []) parent.set(ch, nd);
  const byId = new Map(profile.nodes.map((nd) => [nd.id, nd]));
  for (const target of (process.env.CALLERS ?? "").split(",").filter(Boolean)) {
    const agg = new Map();
    for (const nd of profile.nodes) {
      if (nd.callFrame.functionName !== target) continue;
      const t = (dt.get(nd.id) ?? 0) / 1000; if (!t) continue;
      const chain = []; let q = parent.get(nd.id);
      while (q && chain.length < 6) { if (q.callFrame.functionName && !/^(\(anon\)|wasm-.*|js-to-wasm.*|imports.*|getStringFromWasm0|)$/.test(q.callFrame.functionName)) chain.push(q.callFrame.functionName + ":" + q.callFrame.lineNumber); q = parent.get(q.id); }
      const k = chain.join(" < "); agg.set(k, (agg.get(k) ?? 0) + t);
    }
    console.log(`  callers of ${target}: ` + [...agg].sort((a, b) => b[1] - a[1]).slice(0, 6).map(([k, v]) => `${v.toFixed(0)}ms ${k}`).join("\n    "));
  }
  const top = [...self].filter(([k]) => !k.startsWith("(idle)") && !k.startsWith("(program)")).sort((a, b) => b[1] - a[1]).slice(0, 18);
  console.log("  self ms (of " + total.toFixed(0) + "): " + top.map(([k, v]) => `${k}=${v.toFixed(0)}`).join(" | "));
};
const setZoom = (bars) => page.evaluate((b) => { __arrange.st.pxPerTick = 1600 / (__arrange.model.ticksPerBar() * b); __arrange.st.scrollTick = 0; __arrange.st.scrollY = 0; }, bars);

if (process.env.NOGRID) await page.evaluate(() => { const cv = __arrange.canvas(), mg = cv.makeGrid.bind(cv); cv.makeGrid = (s, v) => { mg(s, v); cv.grid = []; }; });
if (process.env.SHOTS) {
  // Pictures of the waveforms at a few zooms (before/after looks).
  for (const [name, bars] of [["song", 80], ["8bars", 8], ["1bar", 1], ["eighth", 1 / 8], ["super", 1 / 150]]) {
    await page.evaluate((b) => { __arrange.st.pxPerTick = 1600 / (__arrange.model.ticksPerBar() * b); __arrange.st.scrollTick = b < 1 ? __arrange.model.ticksPerBar() * 0.3 : 0; __arrange.st.scrollY = 0; __arrange.canvas().onSettled(); }, bars);
    await page.waitForTimeout(1500);
    await page.evaluate(() => __arrange.canvas().onSettled());
    await page.waitForTimeout(500);
    const box = await page.locator("#canvas").boundingBox();
    await page.screenshot({ path: `${process.env.SHOTS}/${name}.png`, clip: { x: box.x, y: box.y, width: box.width, height: Math.min(box.height, 420) } });
  }
  await browser.close();
  process.exit(0);
}
console.log(`tracks ${TRACKS}, dpr ${process.env.DPR ?? 2}`);
await setZoom(32);
await run("A scroll sideways (32 bars in view)", 120, () => ({ dx: 20 }));
await run("B scroll down/up", 120, (i) => ({ dy: i < 60 ? 15 : -15 }));
await run("C still redraw, nothing changes", 60, () => null);
await setZoom(32);
await run("D pinch 60 steps in, 60 out (as the old bench)", 120, (i) => ({ dy: i < 60 ? -8 : 8, zoom: true }), 400);
await setZoom(80);
await run("E long pinch: whole song to 1/4 bar and back (240 steps)", 240, (i) => ({ dy: i < 120 ? -5 : 5, zoom: true, x: 400 }), 400);
await setZoom(80);
await run("F whole song in view, scroll down/up", 120, (i) => ({ dy: i < 60 ? 15 : -15 }));
await setZoom(1);
await run("G deep zoom (1 bar in view), scroll sideways", 120, () => ({ dx: 20 }));
await setZoom(32);
await run("H mouse wheel zoom notches (one per 6 frames)", 120, (i) => (i % 6 === 0 ? { dy: i < 60 ? -100 : 100, zoom: true } : null), 400);
await setZoom(1 / 150);
await run("I super zoom (samples as a curve), scroll sideways", 120, () => ({ dx: 20 }));
await setZoom(1 / 8);
await run("J zoomed in (a few samples a pixel), still then scroll", 120, (i) => (i < 30 ? null : { dx: 20 }));
const metrics = {};
for (const [label, s] of Object.entries(stats)) {
  if (!s.frames) continue; // C draws nothing
  metrics[`zoom ${label[0]} draw median`] = metric(s.drawMed, "ms", "lower", 0.5);
  metrics[`zoom ${label[0]} draw p95`] = metric(s.drawP95, "ms", "lower", 1);
}
record("zoom-bench", metrics, { tracks: TRACKS, cases: stats });
await browser.close();
process.exit(0);

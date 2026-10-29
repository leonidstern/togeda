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
const TRACKS = Number(process.env.TRACKS ?? 30);
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await new Promise((r) => setTimeout(r, 1000));

// A 20 s file per track, each a little different (noise bursts over a tone).
const RATE = 48000, SECS = 20, dir = mkdtempSync(join(tmpdir(), "bench-"));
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
// Six more copies along each track: about 70 bars of song.
await page.evaluate(() => {
  const m = __arrange.model;
  for (const c of m.clips()) for (let k = 1; k <= 6; k++) m.addClip({ track: c.span.t, tick: c.span.s + k * m.lengthTicks(c), blob: c.blob, frames: c.span.n, name: c.name });
  __arrange.st.pxPerTick = 1600 / (m.ticksPerBar() * 32);
  __arrange.st.scrollTick = 0;
});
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
await browser.close();
process.exit(0);

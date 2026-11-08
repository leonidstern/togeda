// Engine memory end-to-end (perf rerun N4, N6): a long file replaced by a
// better copy while it plays keeps sounding (the old copy plays until the new
// one is in the engine), and audio no clip uses any more is freed, from the
// engine and from the page, then comes back with undo.
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/engine-memory-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN || !process.env.DATABASE_URL) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... engine-memory-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8098";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await new Promise((r) => setTimeout(r, 1000));

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 860 } });
page.on("pageerror", (e) => { failed++; console.log("pageerror", e.message); });
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });

// A 40 s clip on the first track, its audio put straight into the media store
// as an import would (longer than one copy slice, so it goes in slices).
const SECS = 40;
const setup = await page.evaluate((secs) => {
  const { model, media } = __arrange;
  const t = model.tracks().find((x) => x.kind === "audio");
  const hash = "e2e-long";
  const tone = (amp) => { const a = new Float32Array(secs * 48000); for (let i = 0; i < a.length; i++) a[i] = amp * Math.sin(i * 0.05); return a; };
  window.__tone = tone;
  media.putPcm(hash, [tone(0.3), tone(0.3)]);
  model.addClip({ track: t.id, tick: 0, blob: hash, frames: secs * 48000, name: "Long" });
  return { track: t.id, hash };
}, SECS);
const held = (v) => page.waitForFunction(([h, v]) => __arrange.engine.sources.get(h)?.version === v, [setup.hash, v], { timeout: 20000 }).then(() => true, () => false);
ok("the long file goes into the engine", await held(1));

// N4: play, then a better copy of the same file arrives (proxy -> original).
await page.evaluate(() => __arrange.play());
await page.waitForFunction(() => __arrange.engine.position() > 48000 * 2, null, { timeout: 10000 });
const gap = await page.evaluate(async ([track, h]) => {
  const { engine, media } = __arrange;
  const louder = [__tone(0.5), __tone(0.5)];
  engine.peak(track);
  media.putPcm(h, louder);
  // While the new copy goes in, a slice at a time: what the engine is given
  // for the clip, and whether the track sounds.
  // The peak is read over 25 ms or more: the audio thread can render in bursts
  // (headless Chromium on a busy runner), so a 10 ms window may hold no block.
  const seen = [];
  const t0 = performance.now();
  let read = t0;
  while (engine.sources.get(h)?.version !== 2 && performance.now() - t0 < 10000) {
    await new Promise((r) => setTimeout(r, 10));
    if (!engine.copying.size) continue;
    const now = performance.now();
    seen.push({ id: engine.source(media, h), peak: now - read >= 25 ? engine.peak(track) : 1 });
    if (now - read >= 25) read = now;
  }
  return { copying: seen.length, unplayable: seen.filter((x) => x.id < 0).length, silent: seen.filter((x) => x.peak < 0.01).length,
    ms: Math.round(performance.now() - t0), version: engine.sources.get(h)?.version };
}, [setup.track, setup.hash]);
ok("a better copy arriving while it plays leaves no gap (old copy plays until the new one is in)",
  gap.version === 2 && gap.copying > 0 && gap.unplayable === 0 && gap.silent === 0, JSON.stringify(gap));
await page.evaluate(() => __arrange.stop());

// N6: a demo stem's clip deleted: its audio is freed (at once here, as if
// 30 s had passed), the waveform stays, and undo loads the audio again.
const demo = await page.evaluate(async (track) => {
  const { model } = __arrange;
  const blob = `gen:bass:${model.bpm()}:4:2`;
  model.addClip({ track, tick: 0, blob, frames: model.ticksToFrames(4 * model.ticksPerBar()), name: "Demo bass" });
  return blob;
}, setup.track);
const inEngine = await page.waitForFunction((h) => __arrange.engine.sources.has(h), demo, { timeout: 20000 }).then(() => true, () => false);
ok("a demo stem goes into the engine", inEngine);
const freed = await page.evaluate(async (h) => {
  const { model, engine, media } = __arrange;
  model.softDelete(model.clips().filter((x) => x.blob === h).map((x) => x.id));
  await new Promise((r) => setTimeout(r, 300));
  const kept = { engine: engine.sources.has(h), media: !!media.get(h) };
  engine.prune(media, new Set(model.clips().map((x) => x.blob).filter(Boolean)), performance.now() + 31_000);
  return { kept, engine: engine.sources.has(h), media: !!media.get(h), wave: !!media.wave(h) };
}, demo);
ok("right after the delete the audio is kept (undo needs no reload)", freed.kept.engine && freed.kept.media, JSON.stringify(freed.kept));
ok("30 s later it is freed from the engine and the page, the waveform stays", !freed.engine && !freed.media && freed.wave, JSON.stringify(freed));
await page.evaluate(() => __arrange.sync.undo.undo());
const back = await page.waitForFunction((h) => __arrange.engine.sources.has(h) && !!__arrange.media.get(h), demo, { timeout: 20000 }).then(() => true, () => false);
ok("undo brings the clip back and its audio loads again", back);

// Out of memory: unused audio goes at once, without the 30 s wait.
const urgent = await page.evaluate(async (h) => {
  const { model, engine, media } = __arrange;
  model.softDelete(model.clips().filter((x) => x.blob === h).map((x) => x.id));
  await new Promise((r) => setTimeout(r, 300));
  engine.refused.add("pretend#1");
  engine.prune(media, new Set(model.clips().map((x) => x.blob).filter(Boolean)));
  return { engine: engine.sources.has(h), refused: engine.refused.size };
}, demo);
ok("when memory is full, unused audio is freed at once and refused files are tried again", !urgent.engine && urgent.refused === 0, JSON.stringify(urgent));

console.log(failed ? `${failed} failed` : "all passed");
await browser.close();
process.exit(failed ? 1 : 0);

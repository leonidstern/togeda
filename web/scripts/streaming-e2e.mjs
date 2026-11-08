// Streaming from disk end to end (native engine spec, step 5): a long file
// plays from its decoded copy in the browser's storage, not from memory.
// Strip Silence reads it from there, its mix exports the same samples as
// with everything in memory (?stream=0), Play from the middle starts with no
// gap, a jump while playing waits for the new place and misses nothing, and the Audio menu
// says it (the guide's audio-menu-disk.png). BIG=1 also loads 90 minutes of
// stereo audio (more than the engine's 2 GB holds) in a profile on disk,
// checks the engine stays small and plays from 12 minutes in.
// Local only (UI tests stay out of CI).
// Usage: RELAY_BIN=services/target/debug/relay \
//        [BIG=1] node web/scripts/streaming-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... streaming-e2e.mjs <app url> [shots dir]");
const BIG = process.env.BIG === "1";
const PORT = process.env.RELAY_PORT ?? "8109";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
const dir = mkdtempSync(join(tmpdir(), "togeda-stream-"));
process.on("exit", () => { relay.kill(); rmSync(dir, { recursive: true, force: true }); });
await sleep(1000);

const RATE = 48000;
// 16-bit stereo; left and right differ, so a swapped or mixed channel shows.
const wav = (path, secs, seed) => {
  const n = secs * RATE, b = Buffer.alloc(44 + n * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
  for (let i = 0, o = 44; i < n; i++, o += 4) {
    b.writeInt16LE(Math.round(Math.sin(i * (0.01 + seed * 0.003)) * (6000 + 4000 * Math.sin(i / RATE))), o);
    b.writeInt16LE(Math.round(((((i + seed * 977) * 7919) % 2000) / 1000 - 1) * 3000), o + 2);
  }
  writeFileSync(path, b);
  return path;
};

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
await ctx.addInitScript(() => { delete window.showOpenFilePicker; delete window.showSaveFilePicker; });
await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
let page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
const project = randomUUID();
const open = async (extra = "", id = project) => {
  await page.goto(`${APP}arrange.html?project=${id}&dev_user=anna&relay=${RELAY_URL}${extra}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
};
await open();

// 1. A 75 s file: longer than 30 s, so it plays from disk.
const SECS = 75;
await page.setInputFiles("#file", [wav(join(dir, "Long Take.wav"), SECS, 1)]);
const onDisk = (n, timeout = 120000) => page.waitForFunction((n) => {
  const { model, media } = __arrange, cs = model.clips().filter((c) => c.blob);
  return cs.length === n && cs.every((c) => media.get(c.blob)?.disk);
}, n, { timeout }).then(() => true, () => false);
const where = () => page.evaluate(() => JSON.stringify(__arrange.model.clips().filter((c) => c.blob).map((c) => { const a = __arrange.media.get(c.blob); return !a ? "none" : a.disk ? "disk" : "memory"; })));
ok("a long file plays from disk, not from memory", await onDisk(1),
  await page.evaluate(() => JSON.stringify(__arrange.model.clips().map((c) => { const a = __arrange.media.get(c.blob); return a && { disk: a.disk, mem: !!a.channels }; }))));

// Tools that read the whole file read it from disk: Strip Silence's preview finds the audio.
await page.evaluate(() => __arrange.command("select-all"));
await page.keyboard.press("Meta+u");
const strip = await page.waitForFunction(() => (__arrange.scene().strip ?? []).some((b) => b.keep), null, { timeout: 30000 }).then(() => true, () => false);
ok("Strip Silence reads a file that plays from disk", strip);
await page.keyboard.press("Escape");

// 2. Its mix, exported while streaming, against the same with everything in memory.
const exportMix = () => page.evaluate(async () => {
  const { files } = await __arrange.exportRender({ kind: "mix", mode: "heard", format: "float32", range: "song", plugins: "none",
    tracks: [], notes: "", gainDb: new Map() });
  const b = await files.find((x) => x.key === "mix").data.arrayBuffer(), v = new DataView(b);
  let o = 12;
  while (String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3)) !== "data") o += 8 + v.getUint32(o + 4, true);
  return Array.from(new Float32Array(b.slice(o + 8, o + 8 + v.getUint32(o + 4, true))));
});
const streamed = await exportMix();
const reads = await page.evaluate(() => __arrange.engine.audioStatus().disk);
ok("the export read the file from disk", !!reads, JSON.stringify(reads));

// 3. Play from the middle: the start is read before it rolls, so nothing plays silent.
const misses = () => page.evaluate(() => __arrange.engine.module()._daw_disk_misses());
// Main's peak over a moment.
const sounds = () => page.evaluate(async () => { __arrange.engine.peak(null); await new Promise((r) => setTimeout(r, 120)); return __arrange.engine.peak(null); });
await page.evaluate(() => { const a = __arrange; a.locate(a.model.framesToTicks(50 * 48000)); });
await sleep(300);
await misses();
await page.evaluate(() => __arrange.play());
await page.waitForFunction(() => __arrange.engine.playing(), null, { timeout: 5000 });
await sleep(1500);
const m1 = await misses(), p1 = await sounds();
ok("Play from 50 s starts at once: no frames silent for want of the disk", m1 === 0, `${m1} frames missed`);
ok("and it sounds", p1 > 0.05, `peak ${p1.toFixed(3)}`);
// A jump while playing waits for the new place to be read (the old one plays on meanwhile), as Play does.
await page.evaluate(() => { const a = __arrange; a.locate(a.model.framesToTicks(10 * 48000)); });
const landed = await page.waitForFunction(() => Math.abs(__arrange.engine.position() / 48000 - 10) < 0.5, null, { timeout: 2000, polling: 5 }).then(() => true, () => false);
await sleep(1000);
const m2 = await misses(), p2 = await sounds();
ok("a jump while playing lands within a moment, with nothing silent for want of the disk", landed && p2 > 0.05 && m2 === 0, `${m2} frames missed, peak ${p2.toFixed(3)}`);
await sleep(1500);
const m3 = await misses();
ok("then plays on from disk with nothing missed", m3 === 0, `${m3} frames missed`);
// A better copy arriving while it plays (a collaborator's proxy, then the original): the old one plays until the new one's pages are in.
await misses();
const swapped = await page.evaluate(async () => {
  const { media, engine, model } = __arrange, h = model.clips()[0].blob, a = media.get(h);
  media.audio.set(h, { ...a, version: a.version + 1 });
  media.refresh(h);
  for (let i = 0; i < 40 && engine.sources.get(h)?.version !== a.version + 1; i++) await new Promise((r) => setTimeout(r, 50));
  await new Promise((r) => setTimeout(r, 500));
  return engine.sources.get(h)?.version === a.version + 1;
});
const m4 = await misses();
ok("a new copy arriving while it plays takes over with no gap", swapped && m4 === 0, `${swapped ? "swapped" : "not swapped"}, ${m4} frames missed`);
const menu = await page.evaluate(() => JSON.stringify(__arrange.engine.audioStatus().disk));
ok("the Audio menu has what it reads", /"files":1/.test(menu), menu);
ok("no disk dropouts in the list", !(await page.evaluate(() => __arrange.drops.list.some((d) => d.cause === "disk"))), await page.evaluate(() => JSON.stringify(__arrange.drops.list)));
if (SHOTS) {
  // The guide's picture: no dropouts from this busy runner, and the device at 48 kHz, as on a set-up Mac.
  await page.evaluate(() => { __arrange.drops.clear(); __arrange.engine.deviceRate = 48000; });
  await page.click("#audio-toggle");
  await page.waitForSelector("#audio-menu [data-field=disk]");
  await sleep(1200);
  const box = await page.locator("#audio-menu").boundingBox();
  await page.screenshot({ path: join(SHOTS, "audio-menu-disk.png"), clip: { x: box.x - 4, y: box.y - 4, width: box.width + 8, height: box.height + 8 } });
  await page.keyboard.press("Escape");
}
await page.evaluate(() => __arrange.stop());

// 4. The same project with everything in memory exports the same samples.
await open("&stream=0");
const inMemory = await page.waitForFunction(() => {
  const { model, media, engine } = __arrange, c = model.clips().find((x) => x.blob);
  return c && media.get(c.blob)?.channels && !media.get(c.blob).disk && engine.sources.get(c.blob)?.version === media.get(c.blob).version;
}, null, { timeout: 60000 }).then(() => true, () => false);
ok("?stream=0 keeps it in memory", inMemory);
const held = await exportMix();
let most = 0;
for (let i = 0; i < Math.max(held.length, streamed.length); i++) most = Math.max(most, Math.abs((held[i] ?? 9) - (streamed[i] ?? 9)));
ok("the mix exported from disk is the same as from memory", held.length === streamed.length && held.length >= SECS * RATE * 2 && most < 1e-6,
  `${streamed.length} vs ${held.length} samples, most apart ${most}`);

// 5. BIG=1: six 15-minute stereo files, 90 minutes (2 GB decoded, more than the engine holds).
if (BIG) {
  // A profile on disk: a fresh context's storage quota is too small for 3 GB of audio and its decoded copies.
  await browser.close();
  const big = await chromium.launchPersistentContext(join(dir, "profile"), { args: ["--autoplay-policy=no-user-gesture-required"], viewport: { width: 1440, height: 860 } });
  page = big.pages()[0] ?? await big.newPage();
  page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
  page.on("console", (m) => { if (/import failed/.test(m.text())) console.log("console", m.text()); });
  await open("", randomUUID());
  const files = Array.from({ length: 6 }, (_, i) => wav(join(dir, `Reel ${i + 1}.wav`), 15 * 60, i + 2));
  const t0 = Date.now();
  await page.setInputFiles("#file", files);
  const watch = setInterval(async () => console.log(`  ${Math.round((Date.now() - t0) / 1000)} s: ${await where().catch(() => "?")}`), 15000);
  ok("90 minutes of stereo audio import and play from disk", await onDisk(6, 600000), `${Math.round((Date.now() - t0) / 1000)} s, ${await where()}`);
  clearInterval(watch);
  const heap = await page.evaluate(() => __arrange.engine.module().HEAPU8.length / 1048576);
  ok("the engine stays small (the page cache, not the files)", heap < 800, `${heap.toFixed(0)} MB`);
  await page.evaluate(() => { const a = __arrange; a.locate(a.model.framesToTicks(12 * 60 * 48000)); });
  await sleep(300);
  await misses();
  await page.evaluate(() => __arrange.play());
  await sleep(3000);
  const mb = await misses();
  const loud = await sounds();
  ok("Play at 12 minutes: it sounds and nothing is missed", mb === 0 && loud > 0.05, `${mb} frames missed, peak ${loud.toFixed(3)}`);
  ok("no Audio memory full", !(await page.evaluate(() => __arrange.drops.list.some((d) => d.cause === "memory"))));
  await page.evaluate(() => __arrange.stop());
}

console.log(failed ? `${failed} failed` : "all passed");
await page.context().close();
await browser.close();
process.exit(failed ? 1 : 0);

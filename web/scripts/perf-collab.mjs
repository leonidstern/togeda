// What one person's edits cost the other person's page: Anna and Ben in one
// project (64 tracks x 30 clips, 8 volume lanes of 200 points, both pages
// holding the audio). Ben's main thread is profiled while
//  - Anna toggles a track's mute 10 times, 500 ms apart: Ben's busy time
//    per remote edit (less his idle time), his long frames;
//  - Anna's plug-in window turns a knob: 100 Bridge 'param' messages, 50 ms
//    apart, fed to her page's Bridge client as its worker would: her commits
//    a second, the update_log rows they make (with DATABASE_URL), and Ben's
//    busy % and long frames meanwhile.
// PERF_JSON=<file> adds the numbers to that file.
// Usage: RELAY_BIN=... [DATABASE_URL=...] [RELAY_PORT=8107] \
//        node web/scripts/perf-collab.mjs http://localhost:4173/

import { execFileSync, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";
import { metric, q, record } from "./perf-lib.mjs";

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... perf-collab.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8107";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

// 12 different 4 s stereo files (a tone and a decaying noise), the clips' audio.
const RATE = 48000, dir = mkdtempSync(join(tmpdir(), "perf-collab-")), files = [];
for (let f = 0; f < 12; f++) {
  const n = RATE * 4, data = Buffer.alloc(n * 4);
  let seed = f + 7;
  for (let i = 0; i < n; i++) {
    seed = (seed * 16807) % 2147483647;
    const v = 0.3 * Math.sin((2 * Math.PI * (150 + f * 37) * i) / RATE) + 0.3 * Math.exp(-((i % 24000) / 5000)) * (seed / 2147483647 - 0.5);
    data.writeInt16LE(Math.round(v * 32767), i * 4); data.writeInt16LE(Math.round(v * 0.8 * 32767), i * 4 + 2);
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + data.length, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20); h.writeUInt16LE(2, 22); h.writeUInt32LE(RATE, 24); h.writeUInt32LE(RATE * 4, 28);
  h.writeUInt16LE(4, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(data.length, 40);
  files.push(join(dir, `Hit ${f + 1}.wav`));
  writeFileSync(files.at(-1), Buffer.concat([h, data]));
}

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
process.on("exit", () => browser.close().catch(() => {}));
const project = randomUUID();
const LOAF = `window.__loaf = []; try { new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__loaf.push(e.duration); }).observe({ type: "long-animation-frame", buffered: true }); } catch {}`;
async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log(`${user} pageerror`, e.message));
  await page.addInitScript(LOAF);
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=ws://localhost:${PORT}/v1`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 60000 });
  return page;
}
/** Project Audio only (no clips): the files' hashes, the same on both computers. */
async function importPool(page) {
  await page.evaluate(() => { const i = Object.assign(document.createElement("input"), { type: "file", multiple: true, hidden: true, id: "perf-files" }); document.body.append(i); });
  await page.setInputFiles("#perf-files", files);
  return page.evaluate(async () => (await __arrange.media.importFiles([...document.getElementById("perf-files").files])).map((i) => ({ hash: i.hash, name: i.name })));
}

const A = await open("anna");
const pool = await importPool(A);
const built = await A.evaluate((pool) => {
  const m = __arrange.model, R = 48000, tick = (s) => Math.round(m.framesToTicks(s * R));
  const ids = [m.tracks().find((t) => t.kind === "audio").id];
  for (let i = 1; i < 64; i++) ids.push(m.addTrack(`Track ${i + 1}`));
  for (let i = 0; i < 64; i++) for (let j = 0; j < 30; j++) {
    const f = pool[(i + j) % pool.length];
    m.addClip({ track: ids[i], tick: tick(j * 6), blob: f.hash, frames: 4 * R, name: `${f.name} ${j + 1}` }, i === 63 && j === 29);
  }
  for (let i = 0; i < 8; i++) m.editAuto(ids[i], "vol", { put: Array.from({ length: 200 }, (_, k) => ({ tick: tick(k * 0.9), v: -6 + (k % 7) })) });
  // A plug-in slot for the knob: only its model entry, no Bridge needed for the page to save turns.
  m.addFx(ids[0], { key: "k1", plugin: "Test:Bridge:Gain:1", name: "Test Gain", vendor: "DAW Bridge", format: "Test" });
  return { tracks: m.tracks().length, clips: m.clips().length };
}, pool);
await A.waitForFunction(() => __arrange.status().text === "Saved" && __arrange.status().unacked === 0, null, { timeout: 120000, polling: 250 });
const B = await open("ben");
await importPool(B);
await B.waitForFunction(() => __arrange.model.clips().length >= 1920 && __arrange.model.clips().every((c) => __arrange.engine.sources.get(c.blob)), null, { timeout: 180000, polling: 500 });
console.log(`song ${built.tracks} tracks, ${built.clips} clips; Ben's page has all of it`);
await sleep(2000);

const cdp = await B.context().newCDPSession(B);
await cdp.send("Profiler.enable");
await cdp.send("Profiler.setSamplingInterval", { interval: 200 });
/** Ben's main thread while act() runs: busy ms (not idle, not "program"), wall ms, long frames. */
async function onB(act) {
  const l0 = await B.evaluate(() => window.__loaf.length);
  await cdp.send("Profiler.start");
  const t0 = Date.now();
  const extra = (await act()) ?? {};
  const ms = Date.now() - t0;
  const { profile } = await cdp.send("Profiler.stop");
  const fn = new Map(profile.nodes.map((n) => [n.id, n.callFrame.functionName]));
  let busy = 0;
  profile.samples.forEach((id, i) => { if (fn.get(id) !== "(idle)" && fn.get(id) !== "(program)") busy += (profile.timeDeltas[i] ?? 0) / 1000; });
  const loaf = await B.evaluate((n) => window.__loaf.slice(n), l0);
  return { busyMs: busy, ms, busyPct: (100 * busy) / ms, longFrames: loaf.length, longFrameMax: Math.max(0, ...loaf), ...extra };
}

const idle = await onB(() => sleep(4000));
const tid = await A.evaluate(() => __arrange.model.tracks()[20].id);
const mute = await onB(async () => {
  for (let i = 0; i < 10; i++) { await A.evaluate(([id, on]) => __arrange.model.setTrack(id, { mute: on }), [tid, i % 2 === 0]); await sleep(500); }
  await sleep(500);
});
const perEdit = (mute.busyMs - (idle.busyMs / idle.ms) * mute.ms) / 10;
console.log(`remote mute: Ben busy ${perEdit.toFixed(1)} ms per edit (idle ${idle.busyPct.toFixed(1)}% subtracted), long frames ${mute.longFrames} (max ${Math.round(mute.longFrameMax)} ms)`);

const rows = () => {
  if (!process.env.DATABASE_URL) return null;
  try { return Number(execFileSync("psql", [process.env.DATABASE_URL, "-Atc", `select count(*) from daw.update_log where project = '${project}'`], { encoding: "utf8" }).trim()); } catch { return null; }
};
const fx = await A.evaluate(() => ({ track: __arrange.model.tracks()[0].id, key: "k1" }));
await A.evaluate(() => { window.__commits = 0; __arrange.model.doc.subscribeLocalUpdates(() => window.__commits++); });
const rows0 = rows();
const knob = await onB(async () => {
  const t0 = Date.now();
  await A.evaluate(async (fx) => {
    for (let i = 0; i < 100; i++) {
      await __arrange.bridge.fromWorker({ type: "json", msg: { t: "param", track: fx.track, key: fx.key, i: 0, id: "gain", v: (i % 50) / 50, text: `${i}` } });
      await new Promise((r) => setTimeout(r, 50));
    }
  }, fx);
  const s = (Date.now() - t0) / 1000;
  await sleep(1500);
  return { seconds: s };
});
const commits = await A.evaluate(() => window.__commits);
const rows1 = rows();
const saved = await A.evaluate((fx) => __arrange.model.tracks().find((t) => t.id === fx.track)?.fx[0]?.params?.gain ?? null, fx);
const knobRes = { commits, commitsPerS: commits / knob.seconds, updateLogRows: rows0 === null || rows1 === null ? null : rows1 - rows0,
  bBusyPct: knob.busyPct, bLongFrames: knob.longFrames, bLongFrameMax: knob.longFrameMax, saved };
console.log(`plug-in window, 100 param messages in ${knob.seconds.toFixed(1)} s: Anna ${commits} commits (${knobRes.commitsPerS.toFixed(1)}/s), ` +
  `${knobRes.updateLogRows ?? "?"} update_log rows; Ben busy ${knob.busyPct.toFixed(1)}%, long frames ${knob.longFrames} (max ${Math.round(knob.longFrameMax)} ms); value saved ${saved}`);
if (saved === null) console.log("warning: the knob's value didn't reach the project (the Bridge client's message path changed?)");

record("collab", {
  "collab: one remote edit, receiver busy": metric(perEdit, "ms", "lower", 3),
  "collab: one remote edit, receiver long frames": metric(mute.longFrames, "", "lower", 2),
  "collab: knob, sender commits a second": metric(knobRes.commitsPerS, "/s", "lower", 1),
  "collab: knob, sender time for 100 messages": metric(knob.seconds, "s", "lower", 1),
  "collab: knob, receiver busy": metric(knob.busyPct, "%", "lower", 3),
  "collab: knob, receiver long frames": metric(knob.longFrames, "", "lower", 5),
}, { built, idle, mute: { ...mute, perEdit }, knob: knobRes });
await browser.close();
process.exit(0);

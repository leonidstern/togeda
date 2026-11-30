// The Togeda window on a Mac with no WebAssembly engine (Leo 2026-11-30, "so can all be native instead and remove
// webassembly?"; `appOnly` in arrange/main.tsx, core/MediaStore.h in the app). daw-bridge-headless stands in for the
// app (a window origin, a songs folder), headless Chromium for its window (a stub message handler and a Mac's
// navigator.platform make the page think it's in the Mac window). A 3 s sine is imported through the page's own file
// input, and: (1) the page never asks for the engine's Wasm or workers, (2) the clip has its waveform, from the
// app's peaks, (3) Play starts Native and Stop stops it, (4) Commit Track makes its file in the project's Audio
// Files through the app. Silent (muted Chromium).
//
// Usage (web built with `npx vite build`, daw-bridge-headless in build-bridge/; local-tests.sh runs it):
// node web/scripts/window-nowasm-e2e.mjs   (BRIDGE_BIN another headless bridge; DEBUG=1 prints the page's console)
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { connect as wsConnect } from "../../bridge/tests/ws.mjs";

const ROOT = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const BIN = resolve(process.env.BRIDGE_BIN ?? join(ROOT, "build-bridge", "daw-bridge-headless"));
if (!existsSync(BIN)) throw new Error("needs daw-bridge-headless (BRIDGE_BIN or build-bridge/)");
const PAGE_PORT = 47971, BRIDGE_PORT = 47972, CODE = "484848";
const WINDOW = `http://127.0.0.1:${PAGE_PORT}`;
const API = "http://localhost:8081";
const RATE = 48000;

let failures = 0;
const ok = (cond, what, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(f, ms = 30_000) {
  const t0 = Date.now();
  let v;
  while (Date.now() - t0 < ms && !(v = await f())) await sleep(200);
  return v;
}

const dir = mkdtempSync(join(tmpdir(), "window-nowasm-"));
const data = join(dir, "data"), songs = join(dir, "Music", "Togeda");
mkdirSync(data, { recursive: true });
mkdirSync(songs, { recursive: true });
// Three seconds of a 440 Hz tone at half scale, 16-bit stereo.
const tone = join(dir, "Sine.wav");
{
  const frames = 3 * RATE, b = Buffer.alloc(44 + frames * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 4, 4); b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 4, 28);
  b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(frames * 4, 40);
  for (let i = 0; i < frames; i++) { const v = Math.round(16384 * Math.sin((2 * Math.PI * 440 * i) / RATE)); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(tone, b);
}

const kids = [];
const run = (cmd, args, env = {}, cwd = ROOT) => {
  const p = spawn(cmd, args, { cwd, env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "pipe"] });
  let log = "";
  p.stdout.on("data", (d) => { log += d; });
  p.stderr.on("data", (d) => { log += d; });
  kids.push(p);
  return { p, log: () => log };
};
const bridge = run(BIN, [], {
  DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(BRIDGE_PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_APP_ORIGIN: WINDOW,
  DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test",
});
run(join(ROOT, "web", "node_modules", ".bin", "vite"), ["preview", "--host", "127.0.0.1", "--port", String(PAGE_PORT), "--strictPort"], {}, join(ROOT, "web"));

let browser;
try {
  let pairing = null;
  for (let i = 0; i < 100 && !pairing; i++) {
    try {
      const ws = await wsConnect({ port: BRIDGE_PORT, origin: WINDOW });
      await ws.msg("hello");
      ws.send({ t: "pair", code: CODE, name: "Togeda" });
      const m = await ws.msg("paired");
      pairing = { id: m.id, token: m.token };
      ws.close();
    } catch { await sleep(150); }
  }
  if (!pairing) throw new Error(`the bridge didn't start:\n${bridge.log().slice(-1500)}`);
  await until(async () => (await fetch(WINDOW).catch(() => null))?.ok, 20_000);

  const project = randomUUID(), name = "No Wasm";
  browser = await chromium.launch({ args: ["--mute-audio"] });
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await ctx.addInitScript(([pid, song, port, pair]) => {
    window.webkit = { messageHandlers: { togeda: { postMessage() {} } } }; // in the Togeda window ...
    Object.defineProperty(navigator, "platform", { get: () => "MacIntel" }); // ... on a Mac
    delete window.showOpenFilePicker; delete window.showSaveFilePicker;
    window.__togedaBridgePort = port;
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: song, at: Date.now() }]));
    localStorage.setItem("daw.bridge", JSON.stringify(pair));
  }, [project, name, BRIDGE_PORT, pairing]);
  await ctx.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await ctx.routeWebSocket((u) => /\/v1/.test(u.href) && u.port !== String(BRIDGE_PORT), (ws) => ws.close());
  const A = await ctx.newPage();
  const requests = [];
  A.on("request", (r) => requests.push(r.url()));
  ctx.on("worker", (w) => requests.push(`worker ${w.url()}`));
  A.on("pageerror", (e) => { failures++; console.log("page error:", e.stack); });
  if (process.env.DEBUG) A.on("console", (m) => console.log("page:", m.text()));
  await A.goto(`${WINDOW}/p/${project}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
  const folder = join(songs, name);
  ok(await until(() => existsSync(join(folder, `${name}.togeda`)), 30_000), "the window keeps the project in its folder");
  ok(await until(() => A.evaluate(() => __arrange.bridge?.state === "ready"), 30_000), "the page reaches the app");

  // ---------- The tone, through the page's own file input ----------
  await A.setInputFiles("#file", [tone]);
  await A.waitForFunction(() => __arrange.model.clips().length === 1, null, { timeout: 30_000 });
  ok(await until(() => existsSync(join(folder, "Audio Files")) && readdirSync(join(folder, "Audio Files")).some((f) => f.endsWith(".wav")), 30_000),
    "the tone is in the folder's Audio Files");

  // (1) no engine
  const engineAsked = () => requests.filter((u) => /daw[-_.]|engine|\.wasm/i.test(u) && !/canvaskit|loro/i.test(u));
  ok(engineAsked().length === 0, "no request for the engine's Wasm or workers", engineAsked().join(", "));
  ok(await A.evaluate(() => !__arrange.engine.module()), "the page holds no engine module");

  // (2) the waveform, from the app's peaks
  const wave = await until(() => A.evaluate(() => {
    const c = __arrange.model.clips()[0], w = __arrange.media.waves?.get?.(c.blob);
    if (!w) return null;
    let peak = 0;
    for (const p of w.peaks) peak = Math.max(peak, p);
    return { n: w.peaks.length, peak };
  }), 30_000);
  ok(!!wave && wave.n > 10 && Math.abs(wave.peak - 0.5) < 0.1, "the clip has its waveform from the app's peaks", JSON.stringify(wave));

  // (3) Play starts Native, Stop stops it
  ok(await until(() => A.evaluate(() => __arrange.engine.nativeOn), 30_000), "Native is on (the app plays)");
  await A.evaluate(() => document.activeElement?.blur?.());
  await A.keyboard.press("Space");
  ok(await until(() => A.evaluate(() => __arrange.engine.playing() === true), 10_000), "Space starts playing");
  const at0 = await A.evaluate(() => __arrange.engine.position?.() ?? null);
  await sleep(1200);
  const at1 = await A.evaluate(() => __arrange.engine.position?.() ?? null);
  ok(at0 !== null && at1 !== null && at1 > at0, "the playhead moves while Native plays", `${at0} -> ${at1}`);
  await A.keyboard.press("Space");
  ok(await until(() => A.evaluate(() => __arrange.engine.playing() === false), 10_000), "Space stops it");

  // (4) Commit Track in the app (a track needs a plug-in on it to commit: Test Gain at x0.5)
  await A.evaluate(() => {
    const t = __arrange.model.clips()[0].span.t;
    __arrange.model.addFx(t, { key: "g", plugin: "Test:Bridge:Gain:1", name: "Test Gain", vendor: "Togeda", format: "test" });
    __arrange.model.setFxParam(t, "g", "gain", 0.25);
  });
  const commit = await A.evaluate(async () => {
    const a = __arrange, m = a.model, b = a.bridge, calls = [];
    const run0 = b.exportRun.bind(b);
    b.exportRun = (body, ...rest) => { calls.push(body.t ?? `exportRun ${body.to ?? ""}`.trim()); return run0(body, ...rest); };
    const t = m.clips().find((c) => !c.lane).span.t;
    const id = await a.tools.commit(t);
    b.exportRun = run0;
    const c = m.clips().find((x) => x.span.t === id);
    return { calls, frames: a.media.get(c.blob)?.frames ?? null };
  });
  ok(commit.calls.length === 1, "Commit Track is made in the app", commit.calls.join(","));
  const files = readdirSync(join(folder, "Audio Files"));
  ok(files.some((f) => /Committed\.wav$/.test(f)), "its file is in Audio Files", files.join(", "));
  ok(Math.abs((commit.frames ?? 0) - 3 * RATE) < 2000, "of the tone's length", String(commit.frames));
  ok(engineAsked().length === 0, "still no engine requests after play and commit", engineAsked().join(", "));
} catch (e) {
  failures++;
  console.log("FAIL", e.stack ?? e);
  console.log(bridge.log().slice(-1500));
} finally {
  await browser?.close().catch(() => {});
  for (const k of kids) k.kill();
  rmSync(dir, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

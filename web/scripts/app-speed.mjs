// How much faster the Togeda app makes what the page used to make (Leo 2026-11-30, "how changes speed up us",
// then "sup on speed"): the same project rendered both ways in one run, the app's path (bridge core/NativeExport.h,
// ../src/arrange/nativeExport.ts) and the page's own (forced with __pageExport), on this computer. TRACKS tracks
// (8) of SECONDS (180) of 24-bit stereo, each through Test Gain: the mix with plug-ins printed (twice: the second
// finds the prints kept), stems, Measure Loudness, Commit Track and Render with Plug-in. Medians of RUNS (2).
// Like app-export-e2e.mjs: daw-bridge-headless stands in for the app, Chromium for its window.
//
// Usage (web built with `npx vite build`, daw-bridge-headless in build-bridge/):
// node web/scripts/app-speed.mjs   (BRIDGE_BIN, TRACKS, SECONDS, RUNS)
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
const PAGE_PORT = 47987, BRIDGE_PORT = 47988, CODE = "585858";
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
// A WAV's data chunk and whether it has bext.
function chunks(b) {
  let at = 12, data = null, bext = false;
  while (at + 8 <= b.length) {
    const id = b.toString("latin1", at, at + 4), n = b.readUInt32LE(at + 4);
    if (id === "bext") bext = true;
    if (id === "data") data = b.subarray(at + 8, at + 8 + n);
    at += 8 + n + (n & 1);
  }
  return { data, bext };
}
const peak24 = (d) => { let p = 0; for (let i = 0; i + 3 <= d.length; i += 3) p = Math.max(p, Math.abs(d.readIntLE(i, 3) / 8388608)); return p; };

const dir = mkdtempSync(join(tmpdir(), "app-speed-"));
const data = join(dir, "data"), songs = join(dir, "Music", "Togeda");
mkdirSync(data, { recursive: true });
mkdirSync(songs, { recursive: true });
// TRACKS files of SECONDS each, 24-bit stereo: a tone of its own and a little noise, so no two are alike.
const TRACKS = Number(process.env.TRACKS ?? 8), SECONDS = Number(process.env.SECONDS ?? 180);
const files = [];
for (let n = 0; n < TRACKS; n++) {
  const f = join(dir, `Track ${n + 1}.wav`), frames = SECONDS * RATE, b = Buffer.alloc(44 + frames * 6);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 6, 4); b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 6, 28);
  b.writeUInt16LE(6, 32); b.writeUInt16LE(24, 34); b.write("data", 36); b.writeUInt32LE(frames * 6, 40);
  const hz = 110 * (n + 2);
  let seed = n + 1;
  for (let i = 0; i < frames; i++) {
    seed = (seed * 1103515245 + 12345) & 0x7fffffff;
    const v = Math.round(8388607 * (0.2 * Math.sin((2 * Math.PI * hz * i) / RATE) + 0.02 * (seed / 0x7fffffff - 0.5)));
    b.writeIntLE(v, 44 + i * 6, 3); b.writeIntLE(v, 47 + i * 6, 3);
  }
  writeFileSync(f, b);
  files.push(f);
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
  DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_TEST_VIDEO: "1", // To Share's stand-in: the job as text
});
run(join(ROOT, "web", "node_modules", ".bin", "vite"), ["preview", "--host", "127.0.0.1", "--port", String(PAGE_PORT), "--strictPort"], {}, join(ROOT, "web"));

let browser;
try {
  let pairing = null;
  for (let i = 0; i < 100 && !pairing; i++) {
    try {
      const ws = await wsConnect({ port: BRIDGE_PORT, data, origin: WINDOW });
      await ws.msg("hello");
      ws.send({ t: "pair", code: CODE, name: "Togeda" });
      const m = await ws.msg("paired");
      pairing = { id: m.id, token: m.token };
      ws.close();
    } catch { await sleep(150); }
  }
  if (!pairing) throw new Error(`the bridge didn't start:\n${bridge.log().slice(-1500)}`);
  await until(async () => (await fetch(WINDOW).catch(() => null))?.ok, 20_000);

  const project = randomUUID(), name = "Speed Test";
  browser = await chromium.launch({ args: ["--mute-audio"] });
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
  await ctx.addInitScript(([pid, song, port, pair]) => {
    window.webkit = { messageHandlers: { togeda: { postMessage() {} } } }; // in the Togeda window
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
  A.on("pageerror", (e) => console.log("page error:", e.message));
  if (process.env.DEBUG) A.on("console", (m) => console.log("page:", m.text()));
  await A.goto(`${WINDOW}/p/${project}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
  if (process.env.DEBUG) await A.evaluate(() => {
    const b = __arrange.bridge, r0 = b.request.bind(b);
    b.request = (m, t) => { const t0 = Date.now(); return r0(m, t).then((x) => { console.log("req", m.t, Date.now() - t0); return x; }, (e) => { console.log("req fail", m.t, Date.now() - t0); throw e; }); };
  });
  const folder = join(songs, name);
  ok(await until(() => existsSync(join(folder, `${name}.togeda`)), 30_000), "the window keeps the project in its folder");

  await A.setInputFiles("#file", files);
  await A.waitForFunction((n) => __arrange.model.clips().length === n, TRACKS, { timeout: 900_000 });
  const audio = join(folder, "Audio Files");
  if (!(await until(() => existsSync(audio) && readdirSync(audio).filter((f) => f.endsWith(".wav")).length >= TRACKS, 600_000)))
    throw new Error(`the files didn't reach Audio Files: ${existsSync(folder) ? readdirSync(folder).join(", ") : "no folder"}; ${existsSync(audio) ? readdirSync(audio).join(", ") : ""}`);
  await A.evaluate(() => {
    for (const t of new Set(__arrange.model.clips().map((c) => c.span.t))) {
      __arrange.model.addFx(t, { key: "g", plugin: "Test:Bridge:Gain:1", name: "Test Gain", vendor: "Togeda", format: "test" });
      __arrange.model.setFxParam(t, "g", "gain", 0.5);
    }
  });
  if (!(await until(() => A.evaluate(() => __arrange.bridge?.state === "ready" && __arrange.bridge.can.has("exportRun")), 30_000)))
    throw new Error("the app doesn't make exports");
  await sleep(2000); // the chains loaded

  const RUNS = Number(process.env.RUNS ?? 2);
  const results = await A.evaluate(async (runs) => {
    const a = __arrange, m = a.model;
    const tracks = [...new Set(m.clips().map((c) => c.span.t))];
    const opts = (o) => ({ mode: "mixing", format: "int24", tracks, range: "song", plugins: "printed", tail: "none", notes: "", gainDb: new Map(), ...o });
    const time = async (page, f) => {
      if (page) window.__pageExport = true; else delete window.__pageExport;
      const t0 = performance.now();
      await f();
      const ms = performance.now() - t0;
      delete window.__pageExport;
      return ms;
    };
    const median = (xs) => [...xs].sort((x, y) => x - y)[Math.floor(xs.length / 2)];
    const both = async (f, undo = false) => {
      const app = [], page = [];
      for (let i = 0; i < runs; i++) {
        app.push(await time(false, f)); if (undo) a.undo.undo();
        page.push(await time(true, f)); if (undo) a.undo.undo();
      }
      return { app: median(app), page: median(page) };
    };
    const out = {};
    // The first app mix prints every chain; the next finds the prints kept on disk (Print Cache).
    out.mixFirst = { app: await time(false, () => a.exportRender(opts({ kind: "mix" }))), page: await time(true, () => a.exportRender(opts({ kind: "mix" }))) };
    out.mix = await both(() => a.exportRender(opts({ kind: "mix" })));
    out.stems = await both(() => a.exportRender(opts({ kind: "stems" })));
    out.measure = await both(() => a.exportRender(opts({ kind: "mix", format: "float32", measure: true })));
    out.mixDry = await both(() => a.exportRender(opts({ kind: "mix", plugins: "off" })));
    const one = m.clips()[0];
    out.commit = await both(() => a.tools.commit(one.span.t), true);
    out.commitAll = await both(() => a.tools.commitMany(tracks), true);
    // The committed file is the page's own soon after (rec 1: its copy comes in behind the commit).
    const nid = await a.tools.commit(one.span.t), hash = m.clips().find((c) => c.span.t === nid)?.blob;
    const t0 = performance.now();
    while (a.media.get(hash)?.app && performance.now() - t0 < 60_000) await new Promise((r) => setTimeout(r, 100));
    out.copied = { app: performance.now() - t0, page: !!a.media.get(hash) && !a.media.get(hash).app };
    a.undo.undo();
    out.process = await both(() => a.tools.process([one.id], { id: "Test:Bridge:Gain:1", name: "Test Gain" }, { gain: 0.5 }), true);
    return out;
  }, RUNS);

  const rows = [
    ["Mix, plug-ins printed (first)", results.mixFirst], ["Mix, plug-ins printed (again)", results.mix], ["Mix, no plug-ins", results.mixDry],
    [`Stems (${TRACKS})`, results.stems], ["Measure Loudness", results.measure], ["Commit Track (one)", results.commit], [`Commit Track (all ${TRACKS})`, results.commitAll], ["Render with Plug-in (one clip)", results.process],
  ];
  ok(results.copied.page, "a committed file is the window's own soon after", `${Math.round(results.copied.app)} ms after the commit`);
  const s = (ms) => `${(ms / 1000).toFixed(2)} s`;
  console.log(`\n${TRACKS} tracks of ${SECONDS} s, each through a plug-in; medians of ${RUNS}\n`);
  console.log("what                              page      app       faster");
  for (const [what, r] of rows) console.log(`${what.padEnd(32)}  ${s(r.page).padStart(8)}  ${s(r.app).padStart(8)}  ${(r.page / r.app).toFixed(1)}x`);
  if (process.env.SPEED_JSON) writeFileSync(process.env.SPEED_JSON, JSON.stringify({ tracks: TRACKS, seconds: SECONDS, runs: RUNS, results }, null, 2));
} catch (e) {
  failures++;
  console.log("FAIL", e?.stack ?? String(e));
  if (process.env.DEBUG) console.log(bridge.log().slice(-3000));
} finally {
  await browser?.close().catch(() => {});
  for (const p of kids) p.kill();
  rmSync(dir, { recursive: true, force: true });
}
process.exit(failures ? 1 : 0);

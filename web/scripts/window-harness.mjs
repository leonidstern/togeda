// The Togeda window for the local browser tests (Leo 2026-11-30: no WebAssembly engine anywhere, so the editor runs only
// in the Mac window; the old path, plain Chromium + `?dev_user=` + the Wasm engine, is gone).
//
// What it does: starts daw-bridge-headless as the app (a window origin, a songs folder, the test plug-ins, a silent
// real-time output), serves the built web app (web/dist, `vite preview`) from that origin, and launches Playwright
// Chromium with an init script that makes the page believe it is in the Mac window (`window.webkit` message handler stub,
// `navigator.platform` MacIntel, no File System Access pickers) and already paired with the app. The page then runs the
// `appOnly` path: Native plays, the app makes peaks, Commit, exports, ... (docs/dev/bridge.md "The window's media").
//
//   import { startWindow, wav, until, sleep } from "./window-harness.mjs";
//   const w = await startWindow();                    // { origin, bridge, songs, browser, open, importFiles, ... }
//   const { page } = await w.open({ user: "anna" });   // a new context + page on a new local project, model ready
//   await w.demo(page);                                // the demo project's stems (or w.importFiles(page, [w.tone()]))
//   ... assertions with page.evaluate(() => __arrange...) ...
//   await w.cleanup();
//
// API (all async unless noted)
//   startWindow({ bridgeBin, pagePort, bridgePort, stack, headed })
//       bridgeBin  default $BRIDGE_BIN or build-bridge/daw-bridge-headless (build: `ninja daw-bridge-headless` in build-bridge/)
//       pagePort / bridgePort  default $WINDOW_PORT 47971 / $WINDOW_BRIDGE_PORT 47972 (not the app's 47800/47801)
//       stack      false (default): no server. The api is refused and the relay closed, projects are local and offline,
//                  as in a fresh window. true: the local stack of docs/dev/setup.md (api :8081, relay) is reachable;
//                  the web build must have been made with VITE_API_URL / VITE_RELAY_URL for it (local-tests.sh does).
//   w.open({ user, project, name, local, query, viewport, deviceScaleFactor, args, wait })
//       -> { page, ctx, project, name, folder }   user: dev_user name (default "anna"); project: id (default a new one);
//       local: true (default; false = an online project, for the relay tests: needs stack); query: more `&k=v`;
//       wait: "model" (default, the model exists and the page reached the app), "none".
//       Two pages on one bridge: call open() twice (each context has its own storage, one pairing); for the same online
//       project pass the same `project` and local: false.
//   w.tone(seconds = 3, hz = 440) -> path of a 16-bit stereo 48 kHz WAV (cached in w.dir)
//   w.importFiles(page, paths, clips)   the page's own `#file` input; waits until the model has `clips` clips (default: no wait)
//   w.demo(page)        loads the demo (`__arrange.act.loadDemo()`) and waits for its waveforms
//   w.idle(page)        waits until nothing is loading (media, warps) and the project is saved
//   w.folder(name)      the app's folder for a project name (the songs dir / name)
//   w.cleanup()         closes the browser, stops bridge + preview, removes the temp dir
//   exports: sleep, until(fn, ms), wav(frames, rate), makeOk() -> { ok, finish } (the tests' PASS/FAIL printer)
//
// To port a test (a mechanical swap of the setup; the assertions stay)
//   1. Drop `const APP = process.argv[2]`, RELAY_BIN / RELAY_PORT / the relay spawn, `chromium.launch`, `newContext`,
//      `page.goto(`${APP}arrange.html?project=...&dev_user=...&relay=...`)` and the "Saved" wait. Keep the SHOTS arg
//      (now process.argv[2]; local-tests.sh passes `$APP` first: read `process.argv.at(-1)` only if it is not a URL, see
//      picture-e2e.mjs). Add `const w = await startWindow(); const { page } = await w.open({ user, viewport })`.
//   2. `page.click("#demo")` -> `await w.demo(page)`. Audio the test imports through `#file` -> w.importFiles.
//   3. Replace reads of the Wasm engine: `engine.module()`, `engine.prepareExport`, `_daw_*`, `HEAPF32`, `engine.warps`,
//      `engine.quanta()`, `engine.ready`, `status().engine` are gone. For audio: `__arrange.exportRender({...})` (the
//      app renders it), or `__arrange.tools.commit`. `engine.playing()/position()` still work (Native). Play/Stop with Space.
//      Sample data lives in the app: `__arrange.media.get(blob).channels` is null, read it with `await __arrange.media.pcm(blob)`.
//      An export/Commit writes into the project's folder (Bounced Files / Audio Files); `exportRender(...)` returns
//      `{ inApp: { dir }, files: [{ key, name }] }` with empty `data`: read `join(dir, name)` in Node (piano-roll-e2e.mjs,
//      clip-gain-e2e.mjs). No `download` events. Keys: the page thinks it is on a Mac, so Undo is "Meta+z", not Control.
//      Gone with the engine: Low/Safe latency, the browser microphone/ScratchRecorder, `engine.audioStatus`, `status().quanta`.
//   4. A test of the relay/api (two users, comments, versions, reviews) needs `startWindow({ stack: true })`, a local
//      project is not enough: `open({ local: false, project })`; start the relay and api as before (RELAY_BIN, DATABASE_URL).
//   5. At the end: `await w.cleanup()` before `process.exit`. Keep `process.on("exit")` kills out; cleanup does them.
//   6. `node --check` it, run it on the built web app (`cd web && npx vite build`), add it to local-tests.sh's list with
//      the env it needs (no RELAY_BIN when it doesn't use the stack).
// Tests that read Wasm only (engine-memory, streaming, warp, streamer-test, dropouts) are deleted, not ported.

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { connect as wsConnect } from "../../bridge/tests/ws.mjs";

const ROOT = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const WEB = join(ROOT, "web");
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export async function until(f, ms = 30_000) {
  const t0 = Date.now();
  let v;
  while (Date.now() - t0 < ms && !(v = await f())) await sleep(200);
  return v;
}

/** A 16-bit stereo WAV of `frames` frames of a sine at half scale. */
export function wav(frames, rate = 48000, hz = 440) {
  const b = Buffer.alloc(44 + frames * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 4, 4); b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(rate, 24); b.writeUInt32LE(rate * 4, 28);
  b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(frames * 4, 40);
  for (let i = 0; i < frames; i++) { const v = Math.round(16384 * Math.sin((2 * Math.PI * hz * i) / rate)); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  return b;
}

/** The tests' PASS/FAIL printer: `ok(name, cond, detail)`, `finish()` exits with the number failed. */
export function makeOk() {
  let failed = 0;
  return {
    ok(name, cond, detail = "") { if (!cond) failed++; console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`); },
    fail() { failed++; },
    get failed() { return failed; },
    finish(code) { console.log(failed ? `${failed} failed` : "all passed"); process.exit(code ?? (failed ? 1 : 0)); },
  };
}

export async function startWindow(opts = {}) {
  const bin = resolve(opts.bridgeBin ?? process.env.BRIDGE_BIN ?? join(ROOT, "build-bridge", "daw-bridge-headless"));
  if (!existsSync(bin)) throw new Error(`needs daw-bridge-headless (BRIDGE_BIN, or ninja daw-bridge-headless in build-bridge/): ${bin}`);
  if (!existsSync(join(WEB, "dist", "index.html"))) throw new Error("needs the built web app: cd web && npx vite build");
  const pagePort = Number(opts.pagePort ?? process.env.WINDOW_PORT ?? 47971);
  const bridgePort = Number(opts.bridgePort ?? process.env.WINDOW_BRIDGE_PORT ?? 47972);
  const code = "484848";
  const origin = `http://127.0.0.1:${pagePort}`;
  const stack = !!opts.stack;
  const API = process.env.API_URL ?? "http://localhost:8081";

  const dir = mkdtempSync(join(tmpdir(), "window-e2e-"));
  const data = join(dir, "data"), songs = join(dir, "Music", "Togeda");
  mkdirSync(data, { recursive: true });
  mkdirSync(songs, { recursive: true });

  const kids = [];
  const run = (cmd, args, env = {}, cwd = ROOT) => {
    const p = spawn(cmd, args, { cwd, env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "pipe"] });
    let log = "";
    p.stdout.on("data", (d) => { log += d; });
    p.stderr.on("data", (d) => { log += d; });
    kids.push(p);
    return { p, log: () => log };
  };
  const bridge = run(bin, [], {
    DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(bridgePort), DAW_BRIDGE_CODE: code, DAW_BRIDGE_APP_ORIGIN: origin,
    DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test", ...(opts.bridgeEnv ?? {}),
  });
  run(join(WEB, "node_modules", ".bin", "vite"), ["preview", "--host", "127.0.0.1", "--port", String(pagePort), "--strictPort"], {}, WEB);

  let browser, pairing = null;
  const cleanup = async () => {
    await browser?.close().catch(() => {});
    for (const k of kids) k.kill();
    rmSync(dir, { recursive: true, force: true });
  };
  process.on("exit", () => { for (const k of kids) k.kill(); });
  try {
    for (let i = 0; i < 100 && !pairing; i++) {
      try {
        const ws = await wsConnect({ port: bridgePort, origin });
        await ws.msg("hello");
        ws.send({ t: "pair", code, name: "Togeda" });
        const m = await ws.msg("paired");
        pairing = { id: m.id, token: m.token };
        ws.close();
      } catch { await sleep(150); }
    }
    if (!pairing) throw new Error(`the bridge didn't start:\n${bridge.log().slice(-1500)}`);
    await until(async () => (await fetch(origin).catch(() => null))?.ok, 20_000);
    browser = await chromium.launch({ headless: !opts.headed, args: ["--mute-audio", "--autoplay-policy=no-user-gesture-required", ...(opts.args ?? [])] });
  } catch (e) { await cleanup(); throw e; }

  const w = {
    origin, dir, data, songs, bridge, browser, pairing, cleanup,
    folder: (name) => join(songs, name),
    tone(seconds = 3, hz = 440) {
      const p = join(dir, `Sine-${hz}-${seconds}.wav`);
      if (!existsSync(p)) writeFileSync(p, wav(Math.round(seconds * 48000), 48000, hz));
      return p;
    },

    async open({ user = "anna", project = randomUUID(), name = "Window test", local = true, query = "", path, viewport = { width: 1440, height: 860 },
      deviceScaleFactor = 1, args, wait = "model", contextOptions = {} } = {}) {
      const ctx = await browser.newContext({ viewport, deviceScaleFactor, acceptDownloads: true, ...contextOptions });
      await ctx.addInitScript(([pid, song, port, pair, isLocal]) => {
        window.webkit = { messageHandlers: { togeda: { postMessage() {} } } }; // in the Togeda window ...
        Object.defineProperty(navigator, "platform", { get: () => "MacIntel" }); // ... on a Mac
        delete window.showOpenFilePicker; delete window.showSaveFilePicker;
        window.__togedaBridgePort = port;
        if (sessionStorage.getItem("seeded")) return;
        sessionStorage.setItem("seeded", "1");
        if (isLocal) localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: song, at: Date.now() }]));
        localStorage.setItem("daw.bridge", JSON.stringify(pair));
      }, [project, name, bridgePort, pairing, local]);
      if (!stack) {
        await ctx.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
        await ctx.routeWebSocket((u) => /\/v1/.test(u.href) && u.port !== String(bridgePort), (ws) => ws.close());
      }
      const page = await ctx.newPage();
      if (process.env.DEBUG) page.on("console", (m) => console.log(`[${user}] page:`, m.text()));
      const q = new URLSearchParams({ dev_user: user });
      const extra = query.replace(/^[?&]/, "");
      await page.goto(`${origin}${path ?? `/p/${project}`}?${q}${extra ? `&${extra}` : ""}`);
      if (wait === "model") {
        await page.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
        if (!(await until(() => page.evaluate(() => __arrange.bridge?.state === "ready"), 30_000))) throw new Error(`[${user}] the page didn't reach the app`);
      }
      return { page, ctx, project, name, user, folder: join(songs, name) };
    },

    async importFiles(page, paths, clips) {
      await page.setInputFiles("#file", paths);
      if (clips != null) await page.waitForFunction((n) => __arrange.model.clips().length >= n, clips, { timeout: 60_000 });
    },

    /** The demo project: its stems are made by the page, handed to the app, and drawn from the app's peaks. */
    async demo(page, clips = 6) {
      await page.evaluate(() => __arrange.act.loadDemo());
      await page.waitForFunction((n) => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= n, clips, { timeout: 60_000 });
    },

    /** Nothing loading and (online) every edit acknowledged. */
    async idle(page, ms = 20_000) {
      await page.waitForFunction(() => { const s = __arrange.status(); return (!s.joined || s.unacked === 0) && !__arrange.scene().clips.some((c) => c.pending); }, null, { timeout: ms });
    },
  };
  return w;
}

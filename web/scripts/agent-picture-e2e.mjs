// An agent attaches a picture and the Togeda window shows it, no Link Video
// click (Leo 2026-11-28, "build it"). daw-bridge-headless stands in for the
// app (a window origin and a songs folder), Chromium for its window (a stub
// message handler makes the page think it's in the app), offline as a song
// only on this Mac. `togeda picture <video> --to <song folder> --attach`
// puts the video in the folder's Picture/ and names it in the song; the
// window takes the edit in, reads Picture/<name> from the app and links it;
// after a reload it is still linked. Silent (muted Chromium).
//
// Usage (web built with `npx vite build`, daw-bridge-headless and togeda-picture built in build-bridge/;
// local-tests.sh runs it): node web/scripts/agent-picture-e2e.mjs
// VIDEO=<.mp4 or .mov> tries another video (default: fixtures/picture-h264-pcm.mov, H.264 as a Mac decodes),
// BRIDGE_BIN another headless bridge.
import { execFileSync, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { connect as wsConnect } from "../../bridge/tests/ws.mjs";

const ROOT = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const VIDEO = resolve(process.env.VIDEO ?? join(ROOT, "web/scripts/fixtures/picture-h264-pcm.mov"));
const BIN = resolve(process.env.BRIDGE_BIN ?? join(ROOT, "build-bridge", "daw-bridge-headless"));
if (!existsSync(VIDEO) || !existsSync(BIN)) throw new Error("needs the video (VIDEO) and daw-bridge-headless (BRIDGE_BIN or build-bridge/)");
const PAGE_PORT = 47975, BRIDGE_PORT = 47976, CODE = "585858";
const WINDOW = `http://127.0.0.1:${PAGE_PORT}`;
const API = "http://localhost:8081";

let failures = 0;
const ok = (cond, what, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(f, ms = 30_000) {
  const t0 = Date.now();
  let v;
  while (Date.now() - t0 < ms && !(v = await f())) await sleep(200);
  return v;
}

const dir = mkdtempSync(join(tmpdir(), "agent-picture-"));
const data = join(dir, "data"), songs = join(dir, "Music", "Togeda");
mkdirSync(data, { recursive: true });
mkdirSync(songs, { recursive: true });
// The agent's video, a copy (never the person's own file).
const video = join(dir, basename(VIDEO));
copyFileSync(VIDEO, video);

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
const page = run(join(ROOT, "web", "node_modules", ".bin", "vite"), ["preview", "--host", "127.0.0.1", "--port", String(PAGE_PORT), "--strictPort"], {}, join(ROOT, "web"));

let browser;
try {
  // The window's pairing, as the app hands it to its page.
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

  const project = randomUUID(), name = "Picture Test";
  browser = await chromium.launch({ args: ["--mute-audio"] });
  const ctx = await browser.newContext();
  await ctx.addInitScript(([pid, song, port, pair]) => {
    window.webkit = { messageHandlers: { togeda: { postMessage() {} } } }; // in the Togeda window
    delete window.showOpenFilePicker; // Apple's web view has none: a linked file is kept in the window's storage
    window.__togedaBridgePort = port;
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: song, at: Date.now() }]));
    localStorage.setItem("daw.bridge", JSON.stringify(pair));
  }, [project, name, BRIDGE_PORT, pairing]);
  await ctx.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await ctx.routeWebSocket((u) => /\/v1/.test(u.href) && u.port !== String(BRIDGE_PORT), (ws) => ws.close()); // the relay is out of reach, the app isn't
  const A = await ctx.newPage();
  A.on("pageerror", (e) => console.log("page error:", e.message));
  await A.goto(`${WINDOW}/p/${project}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });

  // The window writes the song into its folder: the agent works on that file.
  const song = join(songs, name, `${name}.togeda`);
  ok(await until(() => existsSync(song), 30_000), "the window keeps the song in its folder", song);

  const out = execFileSync(process.execPath, [join(ROOT, "web/scripts/headless/togeda.mjs"), "picture", video, "--to", join(songs, name), "--attach", "--agent", "Claude"],
    { cwd: ROOT, encoding: "utf8" });
  const inFolder = join(songs, name, "Picture", basename(video));
  ok(existsSync(inFolder) && statSync(inFolder).size === statSync(video).size, "attach puts the video in the folder's Picture", out.trim().split("\n").at(-1));

  const linked = () => A.evaluate(() => { const p = window.__arrange.pic, v = window.__arrange.model.video(); return v && p.state === "linked" && p.source === "original" ? v.name : null; });
  ok(await until(linked, 30_000) === basename(video), "the window links it from there, no Link Video click",
    JSON.stringify(await A.evaluate(() => ({ video: window.__arrange.model.video()?.name ?? null, state: window.__arrange.pic.state }))));

  // Kept in the window's storage as a linked file is (./video.ts keepForReload), and the song saved, before the reload.
  ok(await until(() => A.evaluate(async () => {
    try { const d = await (await navigator.storage.getDirectory()).getDirectoryHandle("picture-originals"); for await (const p of d.values()) for await (const f of p.values()) if (f.kind === "file") return true; } catch { /* not yet */ }
    return false;
  }), 30_000), "the window keeps its own copy, as for a file you link");
  await sleep(1000);
  await A.reload();
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
  // The agent's edit is kept in the window's storage too (sync take), so the picture is still there.
  ok(await until(linked, 30_000) === basename(video), "after a reload it's still linked",
    JSON.stringify(await A.evaluate(() => ({ video: window.__arrange.model.video()?.name ?? null, state: window.__arrange.pic.state }))));

  // A project whose picture an agent attached before (as "labit demo score (take 5)"): no copy in the window,
  // so it's linked from Picture/ once the project's folder opens, after the page.
  await A.evaluate(async () => { await (await navigator.storage.getDirectory()).removeEntry("picture-originals", { recursive: true }); });
  await A.reload();
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
  ok(await until(linked, 30_000) === basename(video), "with no copy in the window, it's linked from the folder again",
    JSON.stringify(await A.evaluate(() => ({ video: window.__arrange.model.video()?.name ?? null, state: window.__arrange.pic.state }))));
} catch (e) {
  ok(false, `threw: ${e.message}`);
} finally {
  await browser?.close();
  for (const k of kids) k.kill();
  rmSync(dir, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

// The app uploads a shared project's audio from its folder (cloud upload pick
// 6, bridge core/Uploads.h): the window claims each file and hands the claim
// to Togeda, which sends it from Audio Files with the upload token alone,
// also in parts, after hashing it again. Runs daw-bridge-headless as the app
// (plain HTTP to the local edge and api), the media edge, media-jobs and the
// media test page as the window (?app=1). Checks: a file goes and is checked;
// a big one goes in parts; a file changed in the folder doesn't go; the queue
// survives a restart and goes once the network is back; the api's complete
// takes only the upload's own token; the window sends nothing itself.
// Usage: MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        BRIDGE_BIN=build-bridge/daw-bridge-headless DATABASE_URL=... MEDIA_TOKEN_SECRET=... \
//        API_URL=http://localhost:8081 node web/scripts/app-upload-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import http from "node:http";
import net from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "./app/playwright.mjs";
import { connect as wsConnect } from "../../bridge/tests/ws.mjs";

const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787";
const JOBS_PORT = process.env.MEDIA_JOBS_PORT ?? "8092";
const BRIDGE_PORT = 47931;
const APP = process.argv[2];
const { MEDIA_JOBS_BIN, DAW_MEDIA, DATABASE_URL, MEDIA_TOKEN_SECRET, BRIDGE_BIN } = process.env;
const API = process.env.API_URL ?? "http://localhost:8081";
const EDGE = `http://localhost:${MEDIA_PORT}`;
if (!APP || !MEDIA_JOBS_BIN || !DAW_MEDIA || !DATABASE_URL || !MEDIA_TOKEN_SECRET || !BRIDGE_BIN) {
  throw new Error("usage: MEDIA_JOBS_BIN=... DAW_MEDIA=... BRIDGE_BIN=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... app-upload-e2e.mjs <app url>");
}
const WINDOW = new URL(APP).origin; // the test page stands in for the Togeda window
const results = [];
const ok = (name, cond, detail = "") => {
  results.push({ name, pass: !!cond });
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha = (b) => createHash("sha256").update(b).digest("hex");
const jitter = () => Math.round(Math.random() * 1000) / 100;

function wav16(seconds, freq, rate = 48000, channels = 2) {
  const frames = Math.round(seconds * rate);
  const data = Buffer.alloc(frames * channels * 2);
  for (let i = 0; i < frames; i++) {
    const v = Math.round(Math.sin((2 * Math.PI * freq * i) / rate) * 0.5 * 32767);
    for (let c = 0; c < channels; c++) data.writeInt16LE(v, (i * channels + c) * 2);
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + data.length, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20); h.writeUInt16LE(channels, 22); h.writeUInt32LE(rate, 24); h.writeUInt32LE(rate * channels * 2, 28);
  h.writeUInt16LE(channels * 2, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
}

const dir = mkdtempSync(join(tmpdir(), "app-upload-e2e-"));
const procs = [];
function start(cmd, args, env, cwd, quiet = false) {
  const p = spawn(cmd, args, { env: { ...process.env, ...env }, cwd, stdio: ["ignore", quiet ? "ignore" : "inherit", quiet ? "ignore" : "inherit"] });
  procs.push(p);
  return p;
}
async function waitFor(url, ms = 60000) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    try { if ((await fetch(url)).ok) return; } catch {}
    await sleep(500);
  }
  throw new Error(`${url} did not come up`);
}
// Everything from here on is inside the cleanup scope: a health check that times out or a browser that
// doesn't launch still stops the services this run started.
let browser, gate;
try {
const edgeDir = resolve(new URL("../../edge/media", import.meta.url).pathname);
start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(dir, "r2"),
  "--var", `APP_ORIGIN:${WINDOW}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, edgeDir, true);
start(MEDIA_JOBS_BIN, [], { PORT: JOBS_PORT, MEDIA_EDGE_URL: EDGE, DAW_MEDIA: resolve(DAW_MEDIA), RUST_LOG: "warn" });
await waitFor(`${EDGE}/healthz`);
await waitFor(`http://localhost:${JOBS_PORT}/healthz`);

// A way to the edge that can be cut: the network going away and coming back.
let netUp = true;
gate = net.createServer((c) => {
  if (!netUp) return c.destroy();
  const up = net.connect(Number(MEDIA_PORT), "127.0.0.1");
  c.pipe(up).pipe(c);
  up.on("error", () => c.destroy());
  c.on("error", () => up.destroy());
});
await new Promise((r) => gate.listen(0, "127.0.0.1", r));
const GATED = `http://127.0.0.1:${gate.address().port}`;

// The app: the headless bridge with a window origin and a songs folder.
const data = join(dir, "data"), songs = join(dir, "Music", "Togeda");
mkdirSync(data, { recursive: true });
let bridge;
async function startBridge() {
  bridge = start(resolve(BRIDGE_BIN), [], {
    DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(BRIDGE_PORT), DAW_BRIDGE_CODE: "737373",
    DAW_BRIDGE_APP_ORIGIN: WINDOW, DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test",
    DAW_BRIDGE_UPLOAD_HOSTS: [EDGE, GATED, API].join(","),
  }, undefined, true);
  for (let i = 0; i < 100; i++) {
    try {
      const ws = await wsConnect({ port: BRIDGE_PORT, data, origin: WINDOW });
      if (ws.status === "closed") throw new Error("closed");
      await ws.msg("hello");
      ws.send({ t: "pair", code: "737373", name: "Togeda" });
      await ws.msg("paired");
      await ws.msg("ready");
      return ws;
    } catch { await sleep(150); }
  }
  throw new Error("the bridge didn't start");
}
let req = 1;
const ask = (ws, m, ms = 10000) => { const r = req++; ws.send({ ...m, req: r }); return ws.next((x) => x.req === r, false, ms); };
async function write(ws, project, name, bytes) {
  let last;
  for (let o = 0; o === 0 || o < bytes.length; o += 4 << 20) {
    last = await ask(ws, { t: "songWrite", project, kind: "audio", hash: sha(bytes), name, offset: o, size: bytes.length, data: bytes.subarray(o, o + (4 << 20)).toString("base64") });
    if (last.t !== "songWritten" || last.skipped) break;
  }
  return last;
}
const api = async (path, body, user = "anna", headers = {}) => {
  const r = await fetch(`${API}${path}`, { method: "POST", headers: { "Content-Type": "application/json", ...(user ? { "X-Dev-User": user } : {}), ...headers }, body: JSON.stringify(body) });
  return { status: r.status, json: await r.json().catch(() => null) };
};
const claim = async (project, bytes) => (await api("/v1/blobs/check", { project, files: [{ hash: sha(bytes), size: bytes.length }] })).json.files[sha(bytes)];
const job = (project, bytes, a, edge = EDGE) => ({ t: "songUpload", project, hash: sha(bytes), upload: a.upload, token: a.token, size: a.size, multipart: a.multipart, partSize: a.partSize, edge, api: API });
async function until(f, ms = 90000) {
  const t0 = Date.now();
  let v;
  while (Date.now() - t0 < ms && !(v = await f())) await sleep(300);
  return v;
}
const appState = async (ws, upload) => (await ask(ws, { t: "songUploads" })).items?.find((i) => i.upload === upload);
const serverState = async (project, hash) => (await api("/v1/blobs/status", { project, hashes: [hash] })).json?.blobs?.[hash]?.state;

browser = await chromium.launch();
  let app = await startBridge();
  const project = randomUUID();
  ok("the window opens the project's folder", (await ask(app, { t: "songOpen", project, name: "Night Drive" })).t === "song");

  // ---------- A file goes from the folder ----------
  const small = wav16(3, 220 + jitter());
  await write(app, project, "Bass.wav", small);
  let a = await claim(project, small);
  let r = await ask(app, job(project, small, a));
  ok("the app takes the claim", r.t === "songUploading", JSON.stringify(r).slice(0, 120));
  let st = await until(async () => { const s = await appState(app, a.upload); return s?.state === "done" || s?.state === "failed" ? s : null; });
  ok("…sends it from Audio Files and completes it with the upload token", st?.state === "done", JSON.stringify(st));
  ok("…and media-jobs checks it", await until(async () => (await serverState(project, sha(small))) === "ready"));

  // ---------- A big one, in parts ----------
  const big = wav16(100, 110 + jitter()); // 19 MB: three parts of 8 MiB
  await write(app, project, "Pads.wav", big);
  a = await claim(project, big);
  ok("a file over 16 MB is claimed in parts", a.multipart === true);
  await ask(app, job(project, big, a));
  st = await until(async () => { const s = await appState(app, a.upload); return s?.state === "done" || s?.state === "failed" ? s : null; });
  ok("…and the app sends it in parts", st?.state === "done" && st.sent === big.length, JSON.stringify(st));
  ok("…checked too", await until(async () => (await serverState(project, sha(big))) === "ready"));

  // ---------- Refusals ----------
  const changed = wav16(2, 330 + jitter());
  await write(app, project, "Keys.wav", changed);
  a = await claim(project, changed);
  const file = join(songs, "Night Drive", "Audio Files", "Keys.wav");
  const other = Buffer.from(changed);
  other[other.length - 1] ^= 0xff;
  writeFileSync(file, other); // the same size, other bytes
  await ask(app, job(project, changed, a));
  st = await until(async () => { const s = await appState(app, a.upload); return s?.state === "done" || s?.state === "failed" ? s : null; });
  ok("a file changed in the folder since the claim doesn't go", st?.state === "failed" && /changed/.test(st.error), JSON.stringify(st));
  const notThere = await ask(app, job(project, wav16(1, 99 + jitter()), { upload: randomUUID(), token: "1.1.aa", size: 96044, multipart: false, partSize: 0 }));
  ok("a file not in the folder is the window's to send", notThere.t === "error" && notThere.code === "missing");
  const elsewhere = await ask(app, { ...job(project, small, a), edge: "https://example.com" });
  ok("only to Togeda's own servers", elsewhere.t === "error" && elsewhere.code === "bad-request");
  const wrong = await api(`/v1/blobs/${sha(changed)}/complete`, { upload: a.upload }, null, { "X-Upload-Token": `${Math.floor(Date.now() / 1000) + 600}.${changed.length}.${"0".repeat(64)}` });
  ok("the api's complete takes only the upload's own token", wrong.status === 403, String(wrong.status));

  // ---------- Network down, the app restarts, the network comes back ----------
  netUp = false;
  const later = wav16(2, 440 + jitter());
  await write(app, project, "Vox.wav", later);
  a = await claim(project, later);
  await ask(app, job(project, later, a, GATED));
  st = await until(async () => { const s = await appState(app, a.upload); return s?.state === "waiting" && s.error ? s : null; }, 20000);
  ok("with no network it waits and tries again", !!st, JSON.stringify(st));
  app.close();
  bridge.kill();
  await sleep(500);
  app = await startBridge();
  st = await appState(app, a.upload);
  ok("after a restart the queue is still there", st && st.state !== "done", JSON.stringify(st));
  netUp = true;
  st = await until(async () => { const s = await appState(app, a.upload); return s?.state === "done" ? s : null; }, 60000);
  ok("…and it goes once the network is back", st?.state === "done");
  ok("…checked", await until(async () => (await serverState(project, sha(later))) === "ready"));

  // ---------- The window hands its originals to the app ----------
  const song = randomUUID();
  await ask(app, { t: "songOpen", project: song, name: "Morning" });
  const take = wav16(4, 550 + jitter());
  writeFileSync(join(dir, "Take.wav"), take);
  await write(app, song, "Take.wav", take);
  const ctx = await browser.newContext();
  await ctx.exposeFunction("__appSend", async (j) => (await ask(app, { t: "songUpload", ...j })).t === "songUploading");
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log("[window] page error", e.message));
  const sentByPage = [];
  page.on("request", (q) => { if (/\/upload\//.test(q.url())) sentByPage.push(q.url()); });
  await page.goto(`${APP}media.html?project=${song}&dev_user=anna&app=1`);
  // The app's news goes to the page, as the Bridge client passes it on.
  const relay = setInterval(async () => {
    const m = await ask(app, { t: "songUploads" }).catch(() => null);
    if (m?.items) await page.evaluate((items) => window.__appUploads?.(items), m.items).catch(() => {});
  }, 300);
  await page.setInputFiles("#files", [join(dir, "Take.wav")]);
  const ready = await until(() => page.evaluate((h) => document.querySelector(`tr[data-hash="${h}"]`)?.dataset.state === "ready", sha(take)), 90000);
  clearInterval(relay);
  ok("the window's original goes through the app and is checked", ready);
  ok("…the window itself sends no bytes", sentByPage.length === 0, sentByPage.join(" "));
  const pending = await page.evaluate(() => new Promise((res) => {
    const o = indexedDB.open("daw-media");
    o.onsuccess = () => { try { const q = o.result.transaction("pending").objectStore("pending").getAllKeys(); q.onsuccess = () => res(q.result.length); } catch { res(-1); } };
    o.onerror = () => res(-1);
  }));
  ok("…and it's no longer pending in the window", pending === 0, String(pending));
  app.close();
} catch (e) {
  ok("ran to the end", false, e.stack);
} finally {
  await browser?.close().catch(() => {});
  gate?.close();
  for (const p of procs) p.kill();
}
const failed = results.filter((x) => !x.pass).length;
console.log(`${results.length - failed}/${results.length} passed`);
process.exit(failed ? 1 : 0);

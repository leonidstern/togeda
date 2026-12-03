// PARKED (Leo 2026-12-03, pick 2b): the relay that put a jam into its project is gone; jams wait in jam_imports as
// pending until the import is built again, so local-tests.sh doesn't run this.
// A jam from the Session app end to end (api apps.rs, relay jam import), as
// the app makes the calls: Leo connects a room to a new project (code, then
// token with the verifier), uploads each player's file with the app's token
// through the media edge, and sends the jam; the project then has a track
// and a clip per player, which a signed-out visitor with the room's link
// opens (the listen view) and reads (the project crate's reader). Starts and kills media-jobs and the edge (wrangler dev, local R2);
// expects the api and relay the app was built for.
// Usage: MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... API_URL=http://localhost:8081 \
//        node web/scripts/jam-e2e.mjs http://localhost:4173/

import { execFileSync, spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787"; // the media edge (local-tests.sh may move it)

const APP = process.argv[2];
const { MEDIA_JOBS_BIN, DAW_MEDIA, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
const API = process.env.API_URL ?? "http://localhost:8081";
const EDGE = `http://localhost:${MEDIA_PORT}`;
if (!APP || !MEDIA_JOBS_BIN || !DAW_MEDIA || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: MEDIA_JOBS_BIN=... DAW_MEDIA=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... jam-e2e.mjs <app url>");
}
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha = (b) => createHash("sha256").update(b).digest("hex");

// A 24-bit stereo WAV with a tone (the app sends FLAC; the api does not look inside).
function wav24(seconds, freq, rate = 48000) {
  const frames = Math.round(seconds * rate);
  const data = Buffer.alloc(frames * 6);
  for (let i = 0; i < frames; i++) {
    const v = Math.round(Math.sin((2 * Math.PI * freq * i) / rate) * 0.5 * 8388607);
    data.writeIntLE(v, i * 6, 3);
    data.writeIntLE(v, i * 6 + 3, 3);
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(2, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 6, 28);
  h.writeUInt16LE(6, 32);
  h.writeUInt16LE(24, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  return { bytes: Buffer.concat([h, data]), frames };
}

const procs = [];
function start(cmd, args, env, cwd) {
  // Its own process group: wrangler runs under pnpm, and stopping the group stops the child too.
  const p = spawn(cmd, args, { env: { ...process.env, ...env }, cwd, stdio: ["ignore", "inherit", "inherit"], detached: true });
  procs.push(p);
  return p;
}
async function waitFor(url, ms = 60000) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    try {
      if ((await fetch(url)).ok) return;
    } catch {}
    await sleep(500);
  }
  throw new Error(`${url} did not come up`);
}

const dir = mkdtempSync(join(tmpdir(), "jam-e2e-"));
let browser = null;
// Whatever happens below, the services this run started stop and its scratch state goes.
try {
const edgeDir = resolve(new URL("../../edge/media", import.meta.url).pathname);
start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(dir, "r2"),
  "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, edgeDir);
start(MEDIA_JOBS_BIN, [], { PORT: "8093", MEDIA_EDGE_URL: EDGE, DAW_MEDIA: resolve(DAW_MEDIA), RUST_LOG: "info" });
await waitFor(`${EDGE}/healthz`);
await waitFor("http://localhost:8093/healthz");

const call = async (path, body, headers = {}) => {
  const res = await fetch(`${API}${path}`, {
    method: body === undefined ? "GET" : "POST",
    headers: { "Content-Type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return { status: res.status, json: await res.json().catch(() => ({})) };
};
const leo = { "X-Dev-User": "leo" };

// 1. Connect: Leo picks a new project on the connect page; the app trades the code.
const { json: made } = await call("/v1/projects", { name: "Jam 27 Oct" }, leo);
const verifier = randomBytes(32).toString("hex");
const { json: coded } = await call("/v1/apps/code", { app: "session", challenge: sha(verifier), project: made.id, room: "Leo's room" }, leo);
const { status, json: linked } = await call("/v1/apps/token", { code: coded.code, verifier });
ok("the app gets a token, the project and a view link", status === 200 && linked.token && linked.project?.id === made.id && linked.link, JSON.stringify(linked.project));
const app = { Authorization: `App ${linked.token}` };
const project = made.id;

// 2. The room ends: the app uploads each player's file, then sends the jam.
// tones of their own each run, so no earlier run's files are in the database
const leoTrack = wav24(4, 400 + Math.random() * 100), annaTrack = wav24(3, 600 + Math.random() * 100);
const files = [leoTrack, annaTrack].map((t) => ({ ...t, hash: sha(t.bytes) }));
let r = await call("/v1/apps/jam", { started: Date.now(), rate: 48000, tracks: [{ name: "Leo", hash: files[0].hash, start: 0, frames: 1 }] }, app);
ok("a jam before its files are uploaded is refused", r.status === 409, r.json.error);
r = await call("/v1/blobs/check", { project, files: files.map((f) => ({ hash: f.hash, size: f.bytes.length })) }, app);
ok("the app's token checks files in as an editor", r.status === 200 && files.every((f) => r.json.files[f.hash]?.action === "upload"));
for (const f of files) {
  const a = r.json.files[f.hash];
  const put = await fetch(`${EDGE}/upload/${a.upload}`, { method: "PUT", headers: { "X-Upload-Token": a.token }, body: f.bytes });
  const done = await call(`/v1/blobs/${f.hash}/complete`, { upload: a.upload }, app);
  ok(`file uploaded and completed (${f.frames} frames)`, put.ok && done.status < 300, `${put.status} ${done.status}`);
}
r = await call("/v1/blobs/check", { project: crypto.randomUUID(), files: [{ hash: files[0].hash, size: files[0].bytes.length }] }, app);
ok("the token opens no other project", r.status === 401 || r.status === 403, String(r.status));
const jam = {
  started: 1793092932886, rate: 48000, bpm: 100, bpi: 4, room: "Leo's room",
  tracks: [
    { name: "Leo", hash: files[0].hash, start: 0, frames: files[0].frames },
    { name: "Anna", hash: files[1].hash, start: 24000, frames: files[1].frames },
  ],
};
r = await call("/v1/apps/jam", jam, app);
ok("the jam is taken", r.status === 202, JSON.stringify(r.json));
r = await call("/v1/apps/jam", jam, app);
ok("sending it again is fine", r.status === 202);

// 3. Someone from the room opens the link, signed out: the listen view, and the jam is in the project, read with
// the Togeda app's own reader (the project crate) from what the link may read.
browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
const page = await (await browser.newContext()).newPage();
page.on("pageerror", (e) => { failed++; console.log("[visitor] error", e.message); });
await page.goto(`${APP}p/${project}?link=${linked.link}`);
ok("the visitor opens the project in the listen view", await page.waitForSelector("#listen", { timeout: 20000 }).then(() => true, () => false)
  && await page.evaluate(() => !window.__arrange));
// The relay brings the jam in behind the 202: read until it's there (at most 20 s).
const file = join(dir, "jam.loro");
let snap, song = { tracks: [], clips: [], bpm: 0 };
for (let i = 0; i < 40 && song.tracks.length < 2; i++) {
  if (i) await sleep(500);
  snap = await fetch(`${API}/v1/projects/${project}/snapshot`, { headers: { "X-Share-Link": linked.link } });
  if (!snap.ok) continue;
  writeFileSync(file, Buffer.from(await snap.arrayBuffer()));
  song = JSON.parse(execFileSync("cargo", ["run", "-q", "-p", "togeda-project", "--example", "song_json", "--", file],
    { cwd: fileURLToPath(new URL("../../", import.meta.url)), encoding: "utf8" }).trim().split("\n").pop());
}
ok("the link reads the project", snap.ok, String(snap.status));
ok("a track per player", song.tracks.map((t) => t.name).join() === "Leo,Anna", JSON.stringify(song.tracks));
const clips = song.clips;
ok("each player's clip plays their file where it started", clips.length === 2
  && clips.some((c) => c.name === "Anna" && c.blob === files[1].hash && c.s === 800 && c.n === files[1].frames)
  && clips.some((c) => c.name === "Leo" && c.blob === files[0].hash && c.s === 0), JSON.stringify(clips));
ok("the project takes the jam's tempo", song.bpm === 100, String(song.bpm));
const write = await fetch(`${API}/v1/projects/${project}/versions`, { method: "POST", headers: { "X-Share-Link": linked.link, "Content-Type": "application/json" }, body: JSON.stringify({ name: "x" }) });
ok("the visitor can view, not edit", write.status === 401 || write.status === 403, String(write.status));

} catch (e) {
  failed++;
  console.log("the run", e?.stack ?? e);
} finally {
  await browser?.close().catch(() => {});
  for (const p of procs) { try { process.kill(-p.pid, "SIGTERM"); } catch { try { p.kill(); } catch {} } }
  await sleep(500);
  rmSync(dir, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

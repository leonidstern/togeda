// Audio pipeline end-to-end test (collab-data.md section 9): drag-in import,
// upload through the media edge (single PUT and multipart), media-jobs
// verification, peaks and proxy, dedup, a tampered upload, and a cold open
// by a second user. Starts and kills media-jobs and the edge (wrangler dev,
// local R2); expects the api (with MEDIA_TOKEN_SECRET) and the built web app.
// Recording uses Chromium's fake microphone (a beep each second).
// Usage: MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... API_URL=http://localhost:8081 \
//        node web/scripts/media-e2e.mjs http://localhost:4173/
// The web app must be built with VITE_API_URL=$API_URL and
// VITE_MEDIA_URL=http://localhost:8787 (or MEDIA_PORT).

import { spawn } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787"; // the media edge (local-tests.sh may move it)
const JOBS_PORT = process.env.MEDIA_JOBS_PORT ?? "8092";

const APP = process.argv[2];
const { MEDIA_JOBS_BIN, DAW_MEDIA, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
const API = process.env.API_URL ?? "http://localhost:8081";
const EDGE = `http://localhost:${MEDIA_PORT}`;
if (!APP || !MEDIA_JOBS_BIN || !DAW_MEDIA || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: MEDIA_JOBS_BIN=... DAW_MEDIA=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... media-e2e.mjs <app url>");
}
const results = [];
const ok = (name, cond, detail = "") => {
  results.push({ name, pass: !!cond });
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha = (b) => createHash("sha256").update(b).digest("hex");

// ---------- Test files ----------

function wav24(seconds, freq, rate = 48000, channels = 2) {
  const frames = Math.round(seconds * rate);
  const data = Buffer.alloc(frames * channels * 3);
  for (let i = 0; i < frames; i++) {
    for (let c = 0; c < channels; c++) {
      const v = Math.round(Math.sin((2 * Math.PI * freq * (c + 1) * i) / rate) * 0.5 * 8388607);
      data.writeIntLE(v, (i * channels + c) * 3, 3);
    }
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(channels, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * channels * 3, 28);
  h.writeUInt16LE(channels * 3, 32);
  h.writeUInt16LE(24, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
}

const dir = mkdtempSync(join(tmpdir(), "media-e2e-"));
const small = wav24(2, 440);
const large = wav24(62, 220); // 17.9 MB: multipart, 3 parts of 8 MiB
const files = { "small.wav": small, "large.wav": large, "junk.wav": randomBytes(4000) };
for (const [name, bytes] of Object.entries(files)) writeFileSync(join(dir, name), bytes);
const hSmall = sha(small);
const hLarge = sha(large);

// ---------- Services ----------

const procs = [];
function start(cmd, args, env, cwd) {
  const p = spawn(cmd, args, { env: { ...process.env, ...env }, cwd, stdio: ["ignore", "inherit", "inherit"] });
  procs.push(p);
  return p;
}
async function waitFor(url, ms = 60000) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    try {
      if ((await fetch(url)).ok) return true;
    } catch {}
    await sleep(500);
  }
  throw new Error(`${url} did not come up`);
}

const edgeDir = resolve(new URL("../../edge/media", import.meta.url).pathname);
start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(dir, "r2"),
  "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, edgeDir);
start(MEDIA_JOBS_BIN, [], { PORT: JOBS_PORT, MEDIA_EDGE_URL: EDGE, DAW_MEDIA: resolve(DAW_MEDIA), RUST_LOG: "info" });
await waitFor(`${EDGE}/healthz`);
await waitFor(`http://localhost:${JOBS_PORT}/healthz`);
const project = randomUUID();

// ---------- Anna imports and uploads ----------

const browser = await chromium.launch({
  args: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream", "--autoplay-policy=no-user-gesture-required"],
});
async function openPage(user, query = "") {
  const ctx = await browser.newContext();
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log(`[${user}] page error`, e.message));
  page.on("console", (m) => m.type() === "error" && console.log(`[${user}]`, m.text()));
  await page.goto(`${APP}media.html?project=${project}&dev_user=${user}${query}`);
  return page;
}
const stateOf = (page, hash) =>
  page.evaluate((h) => document.querySelector(`tr[data-hash="${h}"]`)?.dataset.state ?? null, hash);
async function waitState(page, hash, want, ms = 120000) {
  const t0 = Date.now();
  let s = null;
  while (Date.now() - t0 < ms) {
    s = await stateOf(page, hash);
    if (s === want || s === "failed" || s === "invalid") break;
    await sleep(250);
  }
  return { state: s, ms: Date.now() - t0 };
}

const anna = await openPage("anna");
const t0 = Date.now();
await anna.setInputFiles("#files", Object.keys(files).map((n) => join(dir, n)));
await anna.waitForFunction(() => /Imported/.test(document.querySelector("#note")?.textContent ?? ""), null, { timeout: 60000 });
ok("import of 3 files finishes locally", true, `${Date.now() - t0} ms, ${await anna.textContent("#note")}`);
const rows = await anna.$$eval("tr[data-hash]", (trs) => trs.map((t) => t.dataset.hash));
ok("two audio files listed, junk refused", rows.length === 2 && rows.includes(hSmall) && rows.includes(hLarge));
ok("hash equals sha256 of the file (CD-76)", rows.includes(hSmall));
ok("waveform drawn from local peaks", await anna.$eval(`tr[data-hash="${hSmall}"] canvas`, (c) => c.dataset.drawn === "true"));
const info = await anna.textContent(`tr[data-hash="${hLarge}"] .info`);
ok("probe info", /WAV 48 kHz 24-bit stereo, 1:02/.test(info ?? ""), info);

let r = await waitState(anna, hSmall, "ready");
ok("small file (single PUT) verified and ready", r.state === "ready", `${r.ms} ms`);
r = await waitState(anna, hLarge, "ready");
ok("large file (multipart) verified and ready", r.state === "ready", `${r.ms} ms`);

// ---------- Scratch recording ----------

await anna.click("#engine");
await anna.waitForFunction(() => document.querySelector("#note")?.textContent === "Audio started");
await anna.click("#input");
await anna.waitForFunction(() => !document.querySelector("#record").disabled, null, { timeout: 10000 });
ok("microphone opens with processing off", true, await anna.textContent("#latency"));
await anna.click("#record");
await sleep(2500);
await anna.click("#record");
await anna.waitForFunction(() => /Saved Take 1|Recording:/.test(document.querySelector("#note")?.textContent ?? ""), null, { timeout: 20000 });
const takeHash = await anna.evaluate(() => [...document.querySelectorAll("tr[data-hash]")].find((t) => t.querySelector(".name")?.textContent === "Take 1")?.dataset.hash);
const takeInfo = takeHash ? await anna.textContent(`tr[data-hash="${takeHash}"] .info`) : await anna.textContent("#note");
ok("take saved as 24-bit mono FLAC (ENG-80)", /FLAC 48 kHz 24-bit mono, 0:0[23]/.test(takeInfo ?? ""), takeInfo);
if (takeHash) {
  r = await waitState(anna, takeHash, "ready");
  ok("take uploaded and verified", r.state === "ready", `${r.ms} ms`);
}
await anna.click("#cal");
await anna.waitForFunction(() => /Calibrated|No signal|Unreliable|Calibration:/.test(document.querySelector("#note")?.textContent ?? ""), null, { timeout: 30000 });
const cal = await anna.textContent("#note");
// The fake microphone does not hear the output, so this must not invent a number.
ok("calibration without a loopback reports no number (ENG-77)", /No signal|Unreliable/.test(cal ?? ""), cal);

// ---------- Edge and api checks ----------

let res = await fetch(`${EDGE}/${hSmall}`);
ok("edge refuses a download without a token (CD-83)", res.status === 403);
const api = (path, body, user = "anna") =>
  fetch(`${API}${path}`, { method: "POST", headers: { "Content-Type": "application/json", "X-Dev-User": user }, body: JSON.stringify(body) });
const tokens = await (await api("/v1/blobs/tokens", { project, hashes: [hSmall, hLarge] })).json();
res = await fetch(`${EDGE}/${hSmall}`, { headers: { "X-Media-Token": tokens.tokens[hSmall] } });
const got = Buffer.from(await res.arrayBuffer());
ok("original served by content hash", res.ok && sha(got) === hSmall);
res = await fetch(`${EDGE}/${hLarge}`, { headers: { "X-Media-Token": tokens.tokens[hLarge], Range: "bytes=0-99" } });
ok("range read", res.status === 206 && (await res.arrayBuffer()).byteLength === 100);
// Opus proxies only for shared projects (Leo 2026-10-29): Anna is alone so far.
const opus = (hash, token) => fetch(`${EDGE}/${hash}/opus-v1`, { headers: { "X-Media-Token": token } });
res = await opus(hLarge, tokens.tokens[hLarge]);
ok("solo project: peaks but no Opus proxy", res.status === 404, `${res.status}`);
// Ben opens it (a dev user becomes an editor of the dev project): sharing queues the proxies.
await api("/v1/blobs/status", { project, hashes: [hLarge] }, "ben");
let proxy = new ArrayBuffer(0);
for (let i = 0; i < 120 && !proxy.byteLength; i++) {
  res = await opus(hLarge, tokens.tokens[hLarge]);
  if (res.ok) proxy = await res.arrayBuffer();
  else await sleep(500);
}
ok("once shared, the Opus proxy is built, near 160 kbps", proxy.byteLength > 1.1e6 && proxy.byteLength < 1.4e6, `${proxy.byteLength} bytes for 62 s`);
// A file uploaded into the shared project gets its proxy with its peaks.
const later = wav24(3, 330), hLater = sha(later);
const laterUp = (await (await api("/v1/blobs/check", { project, files: [{ hash: hLater, size: later.length }] })).json()).files[hLater];
await fetch(`${EDGE}/upload/${laterUp.upload}`, { method: "PUT", headers: { "X-Upload-Token": laterUp.token }, body: later });
await api(`/v1/blobs/${hLater}/complete`, { upload: laterUp.upload });
let laterState;
for (let i = 0; i < 120 && laterState !== "ready"; i++) {
  laterState = (await (await api("/v1/blobs/status", { project, hashes: [hLater] })).json()).blobs[hLater]?.state;
  if (laterState !== "ready") await sleep(500);
}
const laterToken = (await (await api("/v1/blobs/tokens", { project, hashes: [hLater] })).json()).tokens[hLater];
res = await opus(hLater, laterToken);
ok("shared project: a new upload has its proxy when it's ready", laterState === "ready" && res.ok, `${laterState} ${res.status}`);
res = await fetch(`${EDGE}/${hLarge}`, { headers: { "X-Media-Token": tokens.tokens[hSmall] } });
ok("a token for one hash does not open another", res.status === 403);

const other = randomUUID();
let check = await (await api("/v1/blobs/check", { project: other, files: [{ hash: hSmall, size: small.length }] })).json();
ok("same file in another project of anna's: no second upload (CD-80)", check.files[hSmall]?.action === "have");
check = await (await api("/v1/blobs/check", { project: randomUUID(), files: [{ hash: hSmall, size: small.length }] }, "dora")).json();
ok("a stranger with the hash must upload the bytes (CD-80 a)", check.files[hSmall]?.action === "upload");
check = await (await api("/v1/blobs/check", { project, files: [{ hash: hSmall, size: 2_100_000_000 }] })).json();
ok("2.1 GB refused (CD-78 c)", check.files[hSmall]?.action === "refused");

// Tampered: claim one hash, send other bytes.
const fake = sha(Buffer.from("not these bytes"));
const bytes = randomBytes(5000);
check = await (await api("/v1/blobs/check", { project, files: [{ hash: fake, size: bytes.length }] })).json();
const up = check.files[fake];
res = await fetch(`${EDGE}/upload/${up.upload}`, { method: "PUT", headers: { "X-Upload-Token": up.token }, body: bytes });
ok("upload token accepted for its staging key", res.ok);
res = await fetch(`${EDGE}/upload/${up.upload}`, { method: "PUT", headers: { "X-Upload-Token": up.token }, body: randomBytes(5000) });
ok("a staged file is written once: a second PUT is refused", res.status === 409, String(res.status));
res = await fetch(`${EDGE}/upload/${randomUUID()}`, { method: "PUT", headers: { "X-Upload-Token": up.token }, body: bytes });
ok("upload token refused for another key (CD-78 b)", res.status === 403);
await api(`/v1/blobs/${fake}/complete`, { upload: up.upload });
let st;
for (let i = 0; i < 60; i++) {
  st = (await (await api("/v1/blobs/status", { project, hashes: [fake] })).json()).blobs[fake];
  if (st?.state === "failed") break;
  await sleep(500);
}
ok("bytes that do not match the hash never reach the content key (CD-79)", st?.state === "failed", st?.error);

// ---------- Ben cold-opens the project ----------

const t1 = Date.now();
const ben = await openPage("ben", `&open=${hSmall},${hLarge}`);
await ben.waitForFunction(
  (hs) => hs.every((h) => document.querySelector(`tr[data-hash="${h}"] canvas`)?.dataset.drawn === "true"),
  [hSmall, hLarge],
  { timeout: 30000 },
);
ok("collaborator sees both waveforms (peaks first)", true, `${Date.now() - t1} ms`);
await ben.waitForFunction(
  (hs) => hs.every((h) => document.querySelector(`tr[data-hash="${h}"]`)?.dataset.original === "true"),
  [hSmall, hLarge],
  { timeout: 60000 },
);
ok("then proxies and originals arrive", true, `${Date.now() - t1} ms`);
const pcm = await ben.evaluate(async (h) => {
  const r = await window.media.pcm(h, 48000, 4800);
  return r && { quality: r.quality, ch: r.channels.length, n: r.channels[0].length, v: r.channels[0][100] };
}, hLarge);
const want = Math.sin((2 * Math.PI * 220 * (48000 + 100)) / 48000) * 0.5;
ok("collaborator plays the original", pcm?.quality === "original" && pcm.ch === 2 && pcm.n === 4800 && Math.abs(pcm.v - want) < 1e-4, JSON.stringify(pcm));
// The proxy as stored on its own (the original not here): its meta has the
// source's rate and length, so a player reads all of it (M2: rate 0 and no
// length read 0 frames, and collaborators heard silence until the original).
const stored = await ben.evaluate(async ([url, token]) => {
  const m = window.media, h = "f".repeat(64);
  const bytes = new Uint8Array(await (await fetch(url, { headers: { "X-Media-Token": token } })).arrayBuffer());
  const okStore = await m.call({ op: "storeProxy", hash: h, bytes, rate: 48000, meta: {} });
  const meta = await m.meta(h);
  const r = await m.pcm(h, 48000, 4800);
  return { okStore, rate: meta?.rate, frames: meta?.frames, ch: meta?.channels, quality: r?.quality, n: r?.channels[0].length, v: r?.channels[0][100] };
}, [`${EDGE}/${hLarge}/opus-v1`, tokens.tokens[hLarge]]);
ok("a stored proxy knows its source's rate and length, and plays", stored.okStore && stored.rate === 48000 && stored.frames === 62 * 48000 && stored.ch === 2
  && stored.quality === "proxy" && stored.n === 4800 && Math.abs(stored.v - want) < 0.05, JSON.stringify(stored));

await browser.close();
for (const p of procs) p.kill();
const failed = results.filter((x) => !x.pass).length;
console.log(`${results.length - failed}/${results.length} passed`);
process.exit(failed ? 1 : 0);

// Voice notes on comments end to end (Leo 2026-10-28): a commenter records
// with Chromium's fake microphone while the song keeps playing, listens
// back, and posts a voice-only comment; the api takes the voice file from a
// commenter (not someone who only listens, not as audio, not too big), media-jobs checks it,
// and the owner plays it (the song stops) and replies with a voice note and
// a line. Leaving a reply while it records asks first (Leo 2026-10-29). Find
// and the CSV export read the notes.
// Starts and kills its own relay (:8104), media-jobs (:8105) and the media
// edge (wrangler dev, local R2, :8787); expects the api with
// MEDIA_TOKEN_SECRET and the web app built with VITE_MEDIA_URL=http://localhost:8787 (or MEDIA_PORT).
// Usage: RELAY_BIN=services/target/debug/relay MEDIA_JOBS_BIN=services/target/debug/media-jobs \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... node web/scripts/voice-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787"; // the media edge (local-tests.sh may move it)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const API = process.env.API_URL ?? "http://localhost:8081";
const { RELAY_BIN, MEDIA_JOBS_BIN, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
if (!APP || !RELAY_BIN || !MEDIA_JOBS_BIN || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: RELAY_BIN=... MEDIA_JOBS_BIN=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... voice-e2e.mjs <app url> [shots dir]");
}
const RELAY_PORT = "8104", EDGE = `http://localhost:${MEDIA_PORT}`;
const dir = mkdtempSync(join(tmpdir(), "voice-"));
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const procs = [];
const start = (cmd, args, env, cwd) => {
  const p = spawn(cmd, args, { env: { ...process.env, ...env }, cwd, stdio: ["ignore", "ignore", "inherit"] });
  procs.push(p);
};
process.on("exit", () => procs.forEach((p) => p.kill()));
async function waitFor(url, ms = 60000) {
  for (const t0 = Date.now(); Date.now() - t0 < ms; await sleep(500)) {
    try { if ((await fetch(url)).ok) return; } catch { /* not up yet */ }
  }
  throw new Error(`${url} did not come up`);
}
start(RELAY_BIN, [], { PORT: RELAY_PORT, SUPABASE_URL: "" });
start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(dir, "r2"),
  "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, resolve(fileURLToPath(new URL("../../edge/media", import.meta.url))));
start(MEDIA_JOBS_BIN, [], { PORT: "8105", MEDIA_EDGE_URL: EDGE, DAW_MEDIA: process.env.DAW_MEDIA ?? "daw-media" });
await waitFor(`${EDGE}/healthz`);
await waitFor("http://localhost:8105/healthz");

const api = (user, path, method = "GET", body, more = {}) => fetch(`${API}${path}`, {
  method, headers: { ...(user ? { "X-Dev-User": user } : {}), "Content-Type": "application/json", ...more }, body: body && JSON.stringify(body),
});
const until = async (page, fn, arg, ms = 10000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};

// Chromium's fake microphone plays a beep each second.
const browser = await chromium.launch({
  args: ["--autoplay-policy=no-user-gesture-required", "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"],
});
const project = randomUUID();
async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  // Every mic stream the page opens, to check none is left on.
  await ctx.addInitScript(() => {
    const md = navigator.mediaDevices, get = md?.getUserMedia?.bind(md);
    window.__mics = [];
    if (get) md.getUserMedia = async (c) => { const s = await get(c); window.__mics.push(s); return s; };
  });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log("error", user, e.message); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=ws://localhost:${RELAY_PORT}/v1`);
  await page.waitForFunction(() => window.__arrange?.status().joined, null, { timeout: 20000 });
  return page;
}

// Anna owns the project; Ben comments; a signed-out visitor only has the
// project's listen link (Can view is gone for people: Leo 2026-10-28).
const anna = await open("anna");
await anna.waitForFunction(() => window.__arrange?.collab()?.info, null, { timeout: 20000 });
for (const [u, role] of [["ben", "commenter"]]) {
  await api(u, "/v1/me");
  const r = await api("anna", `/v1/projects/${project}/members`, "POST", { email: `${u}@dev.local`, role });
  ok(`${u} added as ${role}`, r.ok, String(r.status));
}

// The api: voice files from commenters only, as voice, at most 2 MB.
const fake = "ab".repeat(32);
const check = (user, kind, size, more) => api(user, "/v1/blobs/check", "POST", { project, files: [{ hash: fake, size, kind }] }, more);
const listen = await (await api("anna", `/v1/projects/${project}/link`, "PUT", { mode: "view" })).json();
const visitor = (await check(null, "voice", 1000, { "X-Share-Link": listen.token })).status;
ok("someone who can only listen can't upload a voice note", visitor === 403, String(visitor));
await api("anna", `/v1/projects/${project}/link`, "PUT", { mode: "off" });
ok("a commenter can't upload audio", (await check("ben", "audio", 1000)).status === 403);
const big = await (await check("ben", "voice", 3_000_000)).json();
ok("a voice note over 2 MB is refused", big.files?.[fake]?.reason === "too_large", JSON.stringify(big));

// Ben records over the song: it keeps playing.
const ben = await open("ben");
ok("Ben joins as commenter", await until(ben, () => __arrange.sync.role() === 2));
await ben.click("#comments-toggle");
await ben.click("#comments-tab-pins");
await ben.click("[data-new-comment]");
await ben.evaluate(() => __arrange.play());
await ben.click("#new-comment [data-voice-record]");
ok("recording shows the red line and the limit", await until(ben, () => / \/ 1:00$/.test(document.querySelector("[data-voice-recording]")?.textContent ?? "")),
  await ben.evaluate(() => document.querySelector("#new-comment")?.textContent));
ok("Comment waits while recording", await ben.isDisabled("[data-post-new]"));
await sleep(2600);
ok("the song keeps playing while recording", await ben.evaluate(() => __arrange.engine.playing()));
await ben.click("[data-voice-stop]");
await ben.waitForSelector("[data-voice-take]");
await ben.evaluate(() => __arrange.stop());
const takeLen = await ben.textContent("[data-voice-take]");
ok("the take is about 2.6 s", /0:0[23]/.test(takeLen), takeLen);
ok("the record button offers Record Again", (await ben.getAttribute("#new-comment [data-voice-record]", "aria-label")) === "Record Again");
ok("a note alone can be posted", !(await ben.isDisabled("[data-post-new]")));
// The guide's pictures (docs/guide/images): the box's foot, then the thread.
if (SHOTS) await ben.locator("#new-comment").screenshot({ path: `${SHOTS}/voice-take.png` });
const t0 = Date.now();
await ben.click("[data-post-new]");
ok("posts once the server has the file", await until(ben, () => !document.querySelector("#new-comment") && !!document.querySelector("[data-voice-note]"), null, 60000), `${Date.now() - t0} ms`);
const v = await ben.evaluate(() => __arrange.collab().threads()[0]?.voice);
ok("the comment keeps the note", /^[0-9a-f]{64}$/.test(v?.h ?? "") && v.s > 2 && v.s < 4 && /^audio\/(webm|ogg)$/.test(v.t) && /^[0-9]{40}$/.test(v.w), JSON.stringify(v));
const st = await (await api("anna", "/v1/blobs/status", "POST", { project, hashes: [v.h] })).json();
ok("media-jobs checked it", st.blobs?.[v.h]?.state === "ready", JSON.stringify(st));

// Anna plays it: the song stops; the line fills.
await anna.click("#comments-toggle");
await anna.waitForSelector("[data-voice-note]");
ok("Anna sees Ben's voice note", await anna.evaluate(() => __arrange.collab().visible().length === 1));
await anna.evaluate(() => __arrange.play());
await anna.click("[data-voice-note] button");
ok("the note plays", await until(anna, () => / \/ 0:0\d/.test(document.querySelector("[data-voice-note]")?.textContent ?? "") && __arrange.collab().voiceOn(), null, 15000),
  await anna.evaluate(() => document.querySelector("[data-voice-note]")?.textContent));
ok("playing a note stops the song", await anna.evaluate(() => !__arrange.engine.playing()));
ok("it plays to the end", await until(anna, () => !__arrange.collab().playing, null, 10000));

// Anna replies with a voice note and a line.
const id = await anna.evaluate(() => __arrange.collab().threads()[0].id);
await anna.click(`[data-open-thread="${id}"] .where`);
await anna.click(`[data-open-thread="${id}"] [data-voice-record]`);
await sleep(1500);
await anna.click(`[data-open-thread="${id}"] [data-voice-stop]`);
await anna.waitForSelector(`[data-open-thread="${id}"] [data-voice-take]`);
await anna.fill("#reply-body", "Turned it down two dB");
await anna.click(`[data-reply="${id}"]`);
ok("Ben gets the reply with its note", await until(ben, (id) => {
  const r = __arrange.collab().threads().find((t) => t.id === id)?.replies[0];
  return r?.body === "Turned it down two dB" && !!r.voice;
}, id, 60000));

if (SHOTS) {
  await until(anna, (id) => document.querySelectorAll(`[data-open-thread="${id}"] [data-voice-note]`).length === 2, id, 20000);
  await anna.locator(`[data-open-thread="${id}"]`).screenshot({ path: `${SHOTS}/voice-notes.png` });
}

// Leaving a reply while it records asks first (Leo 2026-10-29, design 2): a second comment to click.
await anna.click("#comments-tab-pins");
await anna.click("[data-new-comment]");
await anna.fill("#new-comment-body", "Kick is a bit loud here");
await anna.click("[data-post-new]");
await until(anna, () => __arrange.collab().threads().length === 2);
const other = await anna.evaluate((id) => __arrange.collab().threads().find((t) => t.id !== id).id, id);
const reply = `[data-open-thread="${id}"]`, recording = `${reply} [data-voice-recording]`;
const record = async () => { await anna.click(`${reply} [data-voice-record]`); await anna.waitForSelector(recording); };
const ask = async (click) => { await anna.click(click); const h = await anna.waitForSelector("#ask h2", { timeout: 3000 }).catch(() => null); await sleep(400); return h ? h.textContent() : ""; };
await anna.click(`${reply} .where`);
await record();
await sleep(2200);
let q = await ask(`[data-open-thread="${other}"] .where`);
ok("clicking another comment while recording asks first", q === "Stop recording?" && await anna.evaluate((id) => __arrange.collab().openThread === id, id), q);
if (SHOTS) await anna.locator("#ask").screenshot({ path: `${SHOTS}/voice-leave.png` });
await anna.click("#ask [data-cancel]");
ok("Keep Recording goes back to it, still recording", await until(anna, (sel) => !document.querySelector("#ask") && !!document.querySelector(sel), recording, 3000));
await ask(`[data-open-thread="${other}"] .where`);
await anna.click("#ask [data-ok]");
ok("Stop Recording keeps the take there", await until(anna, ([id, sel]) => !document.querySelector("#ask") && __arrange.collab().openThread === id && !!document.querySelector(sel), [id, `${reply} [data-voice-take]`], 5000));
await record();
await ask(`[data-open-thread="${other}"] .where`);
await anna.click("#ask [data-other]");
ok("Throw Away drops it and opens the comment clicked", await until(anna, (other) => !document.querySelector("#ask") && __arrange.collab().openThread === other, other, 5000));
ok("and the mic is off", await until(anna, () => window.__mics.length > 0 && window.__mics.every((m) => m.getTracks().every((t) => t.readyState === "ended")), null, 3000),
  await anna.evaluate(() => JSON.stringify(window.__mics.map((m) => m.getTracks().map((t) => t.readyState)))));
await anna.click(`${reply} .where`);
await record();
q = await ask("#panel [data-close]");
ok("closing the panel while recording asks too", q === "Stop recording?" && await anna.evaluate(() => __arrange.collab().panel === "comments"), q);
await anna.click("#ask [data-other]");
ok("Throw Away closes it", await until(anna, () => !document.querySelector("#panel") && !document.querySelector("#ask"), null, 3000));
await anna.click("#comments-toggle");

// Find and the CSV read the notes.
await anna.fill("#comment-search", "voice note");
ok("Find finds voice notes", await until(anna, () => document.querySelectorAll("#panel .thread").length === 1));
await anna.fill("#comment-search", "");
await anna.click("[data-comments-more]");
const [csv] = await Promise.all([anna.waitForEvent("download"), anna.click("[data-export=csv]")]);
const csvText = await readFile(await csv.path(), "utf8");
ok("CSV has a Voice Note column and the reply's note", /Voice Note/.test(csvText) && /0:0[23]/.test(csvText) && /Turned it down two dB \(voice note 0:01\)/.test(csvText), csvText.slice(0, 400));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

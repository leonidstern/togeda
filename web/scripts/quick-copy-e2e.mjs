// Quick copies (cloud upload pick 5): on a Mac the app makes an opus-v1 of
// each file in the song's folder, and the window sends those before any
// original, so collaborators play the song sooner. The test page stands in
// for the app (?quick=1 takes copies made here by daw-media). Checks the
// order of uploads, media-jobs' check of a quick copy (the real daw-media),
// the status that names it, and a collaborator playing it while the
// original isn't up yet. Then in the arrangement (quick-copy marker picks
// 1-3): the clip and the info bar say "Quick copy", Commit Track asks, and
// Export When Ready waits for the original and then exports.
// Usage: MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... API_URL=http://localhost:8081 \
//        node web/scripts/quick-copy-e2e.mjs http://localhost:4173/ [screenshot dir]
// The web app must be built with VITE_API_URL=$API_URL and
// VITE_MEDIA_URL=http://localhost:8787 (or MEDIA_PORT).

import { execFileSync, spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "./app/playwright.mjs";
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787";
const JOBS_PORT = process.env.MEDIA_JOBS_PORT ?? "8092";

const APP = process.argv[2], SHOTS = process.argv[3];
const { MEDIA_JOBS_BIN, DAW_MEDIA, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
const API = process.env.API_URL ?? "http://localhost:8081";
const EDGE = `http://localhost:${MEDIA_PORT}`;
if (!APP || !MEDIA_JOBS_BIN || !DAW_MEDIA || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: MEDIA_JOBS_BIN=... DAW_MEDIA=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... quick-copy-e2e.mjs <app url>");
}
const results = [];
const ok = (name, cond, detail = "") => {
  results.push({ name, pass: !!cond });
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha = (b) => createHash("sha256").update(b).digest("hex");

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

const dir = mkdtempSync(join(tmpdir(), "quick-e2e-"));
// Fresh audio each run: a file anna already has elsewhere wouldn't upload again (CD-80).
const jitter = () => Math.round(Math.random() * 1000) / 100;
const files = { "First.wav": wav16(20, 220 + jitter()), "Second.wav": wav16(12, 330 + jitter()), "NoCopy.wav": wav16(3, 440 + jitter()) };
const byHash = new Map();
for (const [name, bytes] of Object.entries(files)) { writeFileSync(join(dir, name), bytes); byHash.set(sha(bytes), name); }
const [hFirst, hSecond, hNoCopy] = Object.values(files).map(sha);

/** What the Mac app does: daw-media's opus-v1 of the file. */
function quickOf(name) {
  const out = join(dir, `${name}.opx`);
  execFileSync(resolve(DAW_MEDIA), ["derive", join(dir, name), join(dir, `${name}.peaks`), out]);
  return readFileSync(out);
}

const procs = [];
function start(cmd, args, env, cwd) {
  const p = spawn(cmd, args, { env: { ...process.env, ...env }, cwd, stdio: ["ignore", "inherit", "inherit"] });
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
const edgeDir = resolve(new URL("../../edge/media", import.meta.url).pathname);
start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(dir, "r2"),
  "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, edgeDir);
start(MEDIA_JOBS_BIN, [], { PORT: JOBS_PORT, MEDIA_EDGE_URL: EDGE, DAW_MEDIA: resolve(DAW_MEDIA), RUST_LOG: "warn" });
await waitFor(`${EDGE}/healthz`);
await waitFor(`http://localhost:${JOBS_PORT}/healthz`);

const api = async (path, body, user = "anna") =>
  (await fetch(`${API}${path}`, { method: "POST", headers: { "Content-Type": "application/json", "X-Dev-User": user }, body: JSON.stringify(body) })).json();
async function until(f, ms = 60000) {
  const t0 = Date.now();
  let v;
  while (Date.now() - t0 < ms && !(v = await f())) await sleep(400);
  return v;
}

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
try {
  // ---------- Anna's Mac: quick copies go first ----------
  const project = randomUUID();
  const ctx = await browser.newContext();
  const asked = [];
  await ctx.exposeFunction("__quick", (hash) => {
    asked.push(hash);
    const name = byHash.get(hash);
    return name && name !== "NoCopy.wav" ? quickOf(name).toString("base64") : null;
  });
  const anna = await ctx.newPage();
  anna.on("pageerror", (e) => console.log("[anna] page error", e.message));
  // What goes up, in order: each claim (with its kind) and each finished upload.
  const sent = [];
  anna.on("request", (r) => {
    const u = r.url();
    if (u.endsWith("/v1/blobs/check")) {
      for (const f of JSON.parse(r.postData() ?? "{}").files ?? []) sent.push({ t: "check", hash: f.hash, kind: f.kind ?? "audio", of: f.of });
    }
    const m = /\/v1\/blobs\/([0-9a-f]{64})\/complete$/.exec(u);
    if (m) sent.push({ t: "complete", hash: m[1] });
  });
  await anna.goto(`${APP}media.html?project=${project}&dev_user=anna&quick=1`);
  await anna.setInputFiles("#files", Object.keys(files).map((n) => join(dir, n)));
  await anna.waitForFunction(() => /Imported/.test(document.querySelector("#note")?.textContent ?? ""), null, { timeout: 60000 });
  const ready = await until(async () => {
    const st = await api("/v1/blobs/status", { project, hashes: [hFirst, hSecond, hNoCopy] });
    return [hFirst, hSecond, hNoCopy].every((h) => st.blobs[h]?.state === "ready") && st;
  }, 120000);
  ok("all three originals go up and are checked", !!ready);

  const quicks = sent.filter((s) => s.t === "check" && s.kind === "proxy");
  ok("a quick copy is claimed for each file the app could make one of, as a copy of it",
    quicks.length === 2 && quicks.some((q) => q.of === hFirst) && quicks.some((q) => q.of === hSecond), JSON.stringify(quicks.map((q) => q.of?.slice(0, 8))));
  ok("the app was asked for all three", [hFirst, hSecond, hNoCopy].every((h) => asked.includes(h)));
  const quickHashes = new Set(quicks.map((q) => q.hash));
  const done = sent.filter((s) => s.t === "complete").map((s) => s.hash);
  const lastQuick = Math.max(...done.map((h, i) => (quickHashes.has(h) ? i : -1)));
  const firstOriginal = done.findIndex((h) => !quickHashes.has(h));
  ok("every quick copy is up before any original", quickHashes.size === 2 && lastQuick >= 0 && lastQuick < firstOriginal, done.map((h) => (quickHashes.has(h) ? "quick" : byHash.get(h))).join(", "));
  const qFirst = quicks.find((q) => q.of === hFirst)?.hash;
  ok("the status names a file's quick copy", ready && ready.blobs[hFirst]?.quick === qFirst && !ready.blobs[hNoCopy]?.quick, `${ready?.blobs[hFirst]?.quick?.slice(0, 8)}`);
  ok("a quick copy is its own blob, made of the same audio", qFirst === sha(quickOf("First.wav")));

  // ---------- Ben plays a quick copy before its original is up ----------
  const song = randomUUID();
  const lateHz = 550 + jitter(), late = wav16(6, lateHz), hLate = sha(late);
  const claim = await api("/v1/blobs/check", { project: song, files: [{ hash: hLate, size: late.length, name: "Late.wav" }] });
  ok("the original is claimed (its bytes come later)", claim.files[hLate]?.action === "upload");
  writeFileSync(join(dir, "Late.wav"), late);
  const q = quickOf("Late.wav"), hQ = sha(q);
  const up = (await api("/v1/blobs/check", { project: song, files: [{ hash: hQ, size: q.length, kind: "proxy", of: hLate }] })).files[hQ];
  await fetch(`${EDGE}/upload/${up.upload}`, { method: "PUT", headers: { "X-Upload-Token": up.token }, body: q });
  await api(`/v1/blobs/${hQ}/complete`, { upload: up.upload });
  const named = await until(async () => (await api("/v1/blobs/status", { project: song, hashes: [hLate] })).blobs[hLate]?.quick === hQ);
  ok("media-jobs checks the quick copy with daw-media and names it", named);

  const ben = await (await browser.newContext()).newPage();
  ben.on("pageerror", (e) => console.log("[ben] page error", e.message));
  await ben.goto(`${APP}media.html?project=${song}&dev_user=ben&open=${hLate}`);
  const pcm = await until(() => ben.evaluate(async (h) => {
    const r = await window.media.pcm(h, 48000, 4800);
    return r && { quality: r.quality, n: r.channels[0].length, v: r.channels[0][100] };
  }, hLate), 60000);
  const want = Math.sin((2 * Math.PI * lateHz * (48000 + 100)) / 48000) * 0.5;
  ok("a collaborator plays the quick copy while the original isn't up", pcm?.quality === "proxy" && pcm.n === 4800 && Math.abs(pcm.v - want) < 0.05, JSON.stringify(pcm));

  // ---------- What a quick copy can't be ----------
  const wav = wav16(1, 100 + jitter()), hWav = sha(wav);
  const bad = (await api("/v1/blobs/check", { project: song, files: [{ hash: hWav, size: wav.length, kind: "proxy", of: hLate }] })).files[hWav];
  await fetch(`${EDGE}/upload/${bad.upload}`, { method: "PUT", headers: { "X-Upload-Token": bad.token }, body: wav });
  await api(`/v1/blobs/${hWav}/complete`, { upload: bad.upload });
  const failed = await until(async () => {
    const r = (await api("/v1/blobs/status", { project: song, hashes: [hWav] })).blobs[hWav];
    return r?.state === "failed" && r;
  });
  ok("a WAV sent as a quick copy is refused by the check", failed?.error === "not a quick copy", failed?.error);
  const stranger = (await api("/v1/blobs/check", { project: randomUUID(), files: [{ hash: hQ, size: q.length, kind: "proxy", of: hLate }] }, "dora")).files[hQ];
  ok("a quick copy only of a file the song has", stranger?.action === "refused" && stranger.reason === "of", JSON.stringify(stranger));
  const elsewhere = (await api("/v1/blobs/status", { project, hashes: [hLate] })).blobs[hLate];
  ok("another song doesn't see it", !elsewhere?.quick);

  // ---------- The clip and the info bar say so; prints wait (quick-copy marker picks 1-3) ----------
  const json = async (user, path, method = "GET", body) =>
    (await fetch(`${API}${path}`, { method, headers: { "Content-Type": "application/json", "X-Dev-User": user }, body: body && JSON.stringify(body) })).json().catch(() => null);
  const { id: show } = await json("anna", "/v1/projects", "POST", { name: "Quick Show" });
  await json("anna", `/v1/projects/${show}/members`, "POST", { email: "ben@dev.local", role: "editor" });
  const bassHz = 165 + jitter(), bass = wav16(16, bassHz), hBass = sha(bass);
  writeFileSync(join(dir, "Bass DI.wav"), bass);
  const later = (await api("/v1/blobs/check", { project: show, files: [{ hash: hBass, size: bass.length, name: "Bass DI.wav" }] })).files[hBass];
  const qb = quickOf("Bass DI.wav"), hQb = sha(qb);
  const upq = (await api("/v1/blobs/check", { project: show, files: [{ hash: hQb, size: qb.length, kind: "proxy", of: hBass }] })).files[hQb];
  await fetch(`${EDGE}/upload/${upq.upload}`, { method: "PUT", headers: { "X-Upload-Token": upq.token }, body: qb });
  await api(`/v1/blobs/${hQb}/complete`, { upload: upq.upload });
  ok("the show's bass has its quick copy, not its original", await until(async () => (await api("/v1/blobs/status", { project: show, hashes: [hBass] })).blobs[hBass]?.quick === hQb));

  const A = await (await browser.newContext()).newPage();
  A.on("pageerror", (e) => console.log("[anna] page error", e.message));
  await A.goto(`${APP}p/${show}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.() && window.__arrange.status().joined, null, { timeout: 30000 });
  await A.evaluate((h) => {
    const m = window.__arrange.model;
    m.addClip({ track: m.tracks()[0].id, tick: 0, blob: h, frames: 16 * 48000, name: "Bass DI" });
    m.addFile(h, "Bass DI.wav", 16 * 48000);
    m.doc.commit();
  }, hBass);
  await until(() => A.evaluate(() => window.__arrange.status().unacked === 0), 20000);

  const B = await (await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: SHOTS ? 2 : 1 })).newPage();
  B.on("pageerror", (e) => console.log("[ben] page error", e.message));
  await B.goto(`${APP}p/${show}?dev_user=ben`);
  await B.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30000 });
  const heard = await until(() => B.evaluate((h) => window.__arrange.media.quick(h), hBass), 60000);
  ok("Ben plays the bass from its quick copy", heard);
  ok("…the clip's name bar says Quick copy", await until(() => B.evaluate(() => window.__arrange.scene().clips.some((c) => c.name === "Bass DI" && c.quick)), 10000));
  const line = await until(() => B.locator("#info-quick").textContent().catch(() => ""), 10000);
  ok("…and the info bar counts it", /Quick copies: 1 file/.test(line ?? ""), line);
  if (SHOTS) await B.screenshot({ path: join(SHOTS, "quick-copy.png") });

  // Consolidate asks first (as Commit Track, Render and Save to Computer do); Cancel leaves the project as it was.
  const clipsBefore = await B.evaluate(() => window.__arrange.model.clips().map((c) => c.id).join());
  await B.evaluate((h) => {
    const a = window.__arrange, c = a.model.clips().find((x) => x.blob === h);
    a.st.range = { s: c.span.s, e: a.model.clipEnd(c), tracks: [c.span.t] };
    a.command("consolidate");
  }, hBass);
  const askedC = await until(() => B.isVisible("#quick-wait [data-act=ready]"), 10000);
  ok("Consolidate asks before printing a quick copy", askedC);
  const asks = await B.textContent("#quick-wait");
  ok("…offering Consolidate When Ready and Consolidate with Quick Copies", /Consolidate When Ready/.test(asks) && /Consolidate with Quick Copies/.test(asks), asks);
  if (SHOTS) await B.locator("#quick-wait").screenshot({ path: join(SHOTS, "quick-wait.png") });
  await B.click("#quick-wait [data-cancel]");
  await sleep(500);
  ok("…and Cancel changes nothing", (await B.evaluate(() => window.__arrange.model.clips().map((c) => c.id).join())) === clipsBefore);
  await B.evaluate(() => { window.__arrange.st.range = null; });

  // The Export window waits for the original, then exports by itself.
  if (!(await B.locator("#export-dialog").count())) {
    if (await B.locator("#export").count()) await B.click("#export");
    else { await B.click("#toolbar-more"); await B.click('[data-menu="more-export"]'); }
  }
  await B.click('#export-dialog [data-group="kind"] [data-v="mix"]');
  const warned = await until(() => B.locator("#export-dialog [data-quick-copies]").textContent().catch(() => ""), 10000);
  ok("Export says the file is still a quick copy", /1 file is still a quick copy/.test(warned ?? ""), warned);
  ok("…with Export When Ready and Export with Quick Copies", (await B.textContent('#export-dialog [data-act="go"]')).trim() === "Export When Ready"
    && (await B.textContent('#export-dialog [data-act="go-quick"]')).trim() === "Export with Quick Copies");
  if (SHOTS) await B.locator("#export-dialog").screenshot({ path: join(SHOTS, "export-quick-copies.png") });
  await B.click('#export-dialog [data-act="go"]');
  ok("Export When Ready waits", /Waiting for Originals/.test(await B.textContent('#export-dialog [data-act="go"]')) && !(await B.evaluate(() => window.__lastExport)));
  // The original goes up now; Ben's page brings it in, and the export runs.
  await fetch(`${EDGE}/upload/${later.upload}`, { method: "PUT", headers: { "X-Upload-Token": later.token }, body: bass });
  await api(`/v1/blobs/${hBass}/complete`, { upload: later.upload });
  const original = await until(() => B.evaluate((h) => !window.__arrange.media.quick(h) && !!window.__arrange.media.get(h), hBass), 120000);
  ok("the original replaces the quick copy", original);
  ok("…the clip and the info bar stop saying Quick copy", await until(async () => !(await B.locator("#info-quick").count())
    && (await B.evaluate(() => !window.__arrange.scene().clips.some((c) => c.quick))), 10000));
  const exported = await until(() => B.evaluate(() => window.__lastExport?.name), 60000);
  ok("…and the export runs by itself", !!exported, exported);
} catch (e) {
  ok("ran to the end", false, e.stack);
} finally {
  await browser.close();
  for (const p of procs) p.kill();
}
const failedCount = results.filter((x) => !x.pass).length;
console.log(`${results.length - failedCount}/${results.length} passed`);
process.exit(failedCount ? 1 : 0);

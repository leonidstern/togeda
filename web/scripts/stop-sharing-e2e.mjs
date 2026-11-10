// Stop Sharing, Lock to This Mac and Download Originals (Leo 2026-11-09,
// cloud upload picks 7, 8 and 9).
//
// - Download Originals (media.html ?above=): a collaborator's originals over
//   the limit wait for a yes while the proxies play; a yes brings them down.
// - Stop Sharing (the Togeda window, faked here: WebKit's message handler and
//   a Mac): the owner's Share sheet says who loses access, a file that never
//   went up is asked about, then a project only on this Mac opens with the
//   history, comments, named versions and audio; the server keeps nobody
//   else in, turns the link off and puts the online copy in Trash. Delete
//   Now skips Trash, and such a project can't be restored.
// - Lock to This Mac: a locked project's Share sheet doesn't offer Put
//   Online, and Put Online refuses it.
//
// Usage: MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... API_URL=http://localhost:8081 \
//        node web/scripts/stop-sharing-e2e.mjs http://localhost:4173/ [screenshot folder]
// The web app must be built with VITE_API_URL=$API_URL and
// VITE_MEDIA_URL=http://localhost:8787 (or MEDIA_PORT); the relay runs as for
// the other e2e tests.

import { spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "playwright";
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787";
const JOBS_PORT = process.env.MEDIA_JOBS_PORT ?? "8093";

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { MEDIA_JOBS_BIN, DAW_MEDIA, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
const API = process.env.API_URL ?? "http://localhost:8081";
const EDGE = `http://localhost:${MEDIA_PORT}`;
if (!APP || !MEDIA_JOBS_BIN || !DAW_MEDIA || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: MEDIA_JOBS_BIN=... DAW_MEDIA=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... stop-sharing-e2e.mjs <app url> [shots]");
}
const PROTOCOL = readFileSync(new URL("../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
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

const dir = mkdtempSync(join(tmpdir(), "stop-sharing-e2e-"));
// Fresh audio each run: a file anna already has elsewhere wouldn't upload again (CD-80).
const jitter = () => Math.round(Math.random() * 1000) / 100;
const files = { "Bass.wav": wav16(4, 110 + jitter()), "Keys.wav": wav16(3, 330 + jitter()) };
for (const [name, bytes] of Object.entries(files)) writeFileSync(join(dir, name), bytes);
const [hBass, hKeys] = Object.values(files).map(sha);
const hNever = "e".repeat(64);

const procs = [];
function start(cmd, args, env, cwd) {
  const p = spawn(cmd, args, { env: { ...process.env, ...env }, cwd, stdio: ["ignore", "inherit", "inherit"] });
  procs.push(p);
}
async function waitFor(url, ms = 60000) {
  for (const t0 = Date.now(); Date.now() - t0 < ms; await sleep(500)) {
    try { if ((await fetch(url)).ok) return; } catch { /* not up yet */ }
  }
  throw new Error(`${url} did not come up`);
}
start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(dir, "r2"),
  "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, resolve(new URL("../../edge/media", import.meta.url).pathname));
start(MEDIA_JOBS_BIN, [], { PORT: JOBS_PORT, MEDIA_EDGE_URL: EDGE, DAW_MEDIA: resolve(DAW_MEDIA), RUST_LOG: "warn" });
await waitFor(`${EDGE}/healthz`);
await waitFor(`http://localhost:${JOBS_PORT}/healthz`);

const call = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL, ...(user ? { "X-Dev-User": user } : {}) }, body: body ? JSON.stringify(body) : undefined,
});
const json = async (user, path, method, body) => (await call(user, path, method, body)).json();
async function until(f, ms = 60000) {
  const t0 = Date.now();
  let v;
  while (Date.now() - t0 < ms && !(v = await f())) await sleep(400);
  return v;
}

/** The Togeda window, as far as the page can tell: WebKit's handler (each call answered) on a Mac. */
const asWindow = () => {
  Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" });
  window.webkit = { messageHandlers: { togeda: { postMessage(m) { if (m && m.id) setTimeout(() => window.togedaApp?.reply({ id: m.id }), 0); } } } };
};

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
try {
  // ---------- A shared project: Anna's audio, Ben in it, the link on ----------
  const { id: project } = await json("anna", "/v1/projects", "POST", { name: "Late Show" });
  ok("Anna makes a project online", !!project);
  const up = await (await browser.newContext()).newPage();
  await up.goto(`${APP}media.html?project=${project}&dev_user=anna`);
  await up.setInputFiles("#files", Object.keys(files).map((n) => join(dir, n)));
  await up.waitForFunction(() => /Imported/.test(document.querySelector("#note")?.textContent ?? ""), null, { timeout: 60000 });
  const ready = await until(async () => {
    const st = await json("anna", "/v1/blobs/status", "POST", { project, hashes: [hBass, hKeys] });
    return [hBass, hKeys].every((h) => st.blobs[h]?.state === "ready") && st;
  }, 120000);
  ok("its audio goes up and is checked", !!ready);
  ok("the status says each original's size", ready && ready.blobs[hBass]?.size === files["Bass.wav"].length, `${ready?.blobs[hBass]?.size}`);
  await up.close();
  await call("anna", `/v1/projects/${project}/members`, "POST", { email: "ben@dev.local", role: "editor" });
  await call("anna", `/v1/projects/${project}/link`, "PUT", { mode: "comment" });
  ok("Ben is in it", (await call("ben", `/v1/projects/${project}`)).ok);

  // ---------- Download Originals: over the limit, they wait for a yes ----------
  const ben = await (await browser.newContext()).newPage();
  await ben.goto(`${APP}media.html?project=${project}&dev_user=ben&open=${hBass},${hKeys}&above=1000`);
  const held = await until(() => ben.evaluate(() => window.media.originalsHeld()), 30000);
  ok("a collaborator's Mac asks before more than the limit of originals come down", held?.files === 2 && held.bytes === files["Bass.wav"].length + files["Keys.wav"].length, JSON.stringify(held));
  const proxy = await until(() => ben.evaluate(async (h) => (await window.media.pcm(h, 0, 480))?.quality === "proxy", hBass), 60000);
  ok("…while the proxies play", proxy);
  await sleep(1500);
  const meantime = await ben.evaluate(async (h) => (await window.media.meta(h))?.decoded ?? [], hBass);
  ok("…and the originals don't come", !meantime.includes(48000), JSON.stringify(meantime));
  await ben.evaluate(() => window.media.releaseOriginals());
  const got = await until(() => ben.evaluate(async (h) => (await window.media.pcm(h, 0, 480))?.quality === "original", hBass), 60000);
  ok("Download Originals brings them down", got && !(await ben.evaluate(() => window.media.originalsHeld())));
  await ben.goto(`${APP}media.html?project=${project}&dev_user=ben&open=${hKeys}&above=${10e9}`);
  await sleep(2000);
  ok("under the limit nothing waits", !(await ben.evaluate(() => window.media.originalsHeld())));
  await ben.close();

  // ---------- Stop Sharing in the Togeda window ----------
  const win = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: SHOTS ? 2 : 1 });
  await win.addInitScript(asWindow);
  const A = await win.newPage();
  A.on("pageerror", (e) => console.log("[anna] page error", e.message));
  await A.goto(`${APP}p/${project}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.() && window.__arrange.status().joined, null, { timeout: 30000 });
  await A.evaluate(([bass, keys, never]) => {
    const m = window.__arrange.model;
    const t = m.tracks()[0].id;
    m.addClip({ track: t, tick: 0, blob: bass, frames: 4 * 48000, name: "Bass" });
    m.addClip({ track: m.addTrack("Keys"), tick: 0, blob: keys, frames: 3 * 48000, name: "Keys" });
    m.addClip({ track: m.addTrack("Scratch"), tick: 0, blob: never, frames: 48000, name: "Scratch" });
    m.addFile(bass, "Bass.wav", 4 * 48000); m.addFile(keys, "Keys.wav", 3 * 48000); m.addFile(never, "Scratch.wav", 48000);
    m.setNotes("Mix notes");
    m.doc.commit();
  }, [hBass, hKeys, hNever]);
  await A.waitForFunction(() => !!window.__arrange.collab?.()?.commentsClient?.(), null, { timeout: 20000 });
  await A.evaluate(async () => { const c = window.__arrange.collab(); c.draft = { k: "song" }; return c.post("Louder bass"); });
  await A.evaluate(() => window.__arrange.collab().saveNamedVersion("Rough Mix"));
  await until(() => A.evaluate(() => window.__arrange.status().unacked === 0), 20000);
  const peers = await A.evaluate(() => [...window.__arrange.model.doc.oplogVersion().toJSON().keys()].length);

  await A.evaluate(() => window.__arrange.collab().setShareOpen(true));
  await A.waitForSelector("[data-stop-sharing]", { timeout: 15000 });
  await A.click("[data-stop-sharing]");
  const text = (await A.textContent("[data-stop-sharing-text]")) ?? "";
  ok("the sheet names who loses access, the link's guests too", /ben/i.test(text) && /anyone with the project link/.test(text), text.slice(0, 120));
  ok("…says the files come here first and the online copy goes to Trash", /comes to this Mac first/.test(text) && /Trash/.test(text));
  if (SHOTS) await A.locator("[data-stop-sharing-sheet]").screenshot({ path: `${SHOTS}/share-stop-sharing.png` });
  await A.click("[data-stop-sharing-ok]");
  await A.waitForSelector("[data-stop-missing]", { timeout: 60000 });
  ok("a file that never went up is asked about, by name", /Scratch\.wav/.test((await A.textContent("[data-stop-missing]")) ?? ""));
  await A.getByRole("button", { name: "Keep Sharing" }).click();
  ok("Keep Sharing changes nothing", (await call("ben", `/v1/projects/${project}`)).ok && (await A.isVisible("[data-stop-sharing-ok]")));
  await A.click("[data-stop-sharing-ok]");
  await A.waitForSelector("[data-stop-without]", { timeout: 60000 });
  await A.click("[data-stop-without]");
  await A.waitForURL((u) => !u.pathname.includes(project), { timeout: 60000 });
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30000 });
  const local = await A.evaluate(() => ({
    id: window.__arrange.project(),
    list: JSON.parse(localStorage.getItem("togeda.localProjects") ?? "[]"),
    clips: window.__arrange.model.clips().map((c) => c.name).sort(),
    notes: window.__arrange.model.notes?.() ?? null,
    peers: [...window.__arrange.model.doc.oplogVersion().toJSON().keys()].length,
  }));
  ok("a project only on this Mac opens, with the same name", local.id !== project && local.list.some((p) => p.id === local.id && p.name === "Late Show"), JSON.stringify(local.list));
  ok("…with its clips and its whole history", local.clips.join() === "Bass,Keys,Scratch" && local.peers >= peers, `${local.clips} ${local.peers}/${peers}`);
  const comments = await until(() => A.evaluate(() => window.__arrange.collab?.()?.threads?.().map((t) => t.body).join("|")), 20000);
  ok("…its comments", /Louder bass/.test(comments ?? ""), comments);
  const versions = await A.evaluate(() => window.__arrange.outbox.waiting("version", window.__arrange.project()).map((i) => i.body.name).join());
  ok("…and its named versions, kept here until it's shared again", versions === "Rough Mix", versions);
  // The audio is on this Mac: it reads with the network gone.
  await win.route((u) => u.href.startsWith(API) || u.href.startsWith(EDGE), (r) => r.abort("internetdisconnected"));
  const kept = await A.evaluate(async ([a, b]) => {
    const m = window.__arrange.media;
    return [!!(await m.original(a).catch(() => null)), !!(await m.original(b).catch(() => null))];
  }, [hBass, hKeys]);
  ok("…and its audio, on this Mac with no network", kept.every(Boolean), JSON.stringify(kept));
  await win.unrouteAll();

  const info = await json("anna", `/v1/projects/${project}`);
  ok("online, nobody else keeps access", (await call("ben", `/v1/projects/${project}`)).status >= 400);
  ok("…the link is off", info.link?.mode === undefined || info.link?.mode === "off" || (await call(null, `/v1/projects/${project}`)).status >= 400, JSON.stringify(info.link));
  const trash = await json("anna", "/v1/projects?filter=trash");
  ok("…and the online copy is in Trash", trash.projects?.some((p) => p.id === project));
  await win.close();

  // ---------- Delete Now: past its 30 days at once, no Restore ----------
  const { id: other } = await json("anna", "/v1/projects", "POST", { name: "Throwaway" });
  ok("only the owner may stop sharing", (await call("ben", `/v1/projects/${other}/stop-sharing`, "POST", { delete: true })).status >= 400);
  ok("Stop Sharing with Delete Now", (await call("anna", `/v1/projects/${other}/stop-sharing`, "POST", { delete: true })).status === 204);
  const trash2 = await json("anna", "/v1/projects?filter=trash");
  ok("…isn't in Trash", !trash2.projects?.some((p) => p.id === other));
  ok("…and can't be restored", (await call("anna", `/v1/projects/${other}`, "PATCH", { trashed: false })).status === 410);

  // ---------- Lock to This Mac ----------
  const lockedId = randomUUID();
  const lw = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  await lw.addInitScript(asWindow);
  await lw.addInitScript(([pid]) => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Secret Demo", at: Date.now(), locked: true }]));
  }, [lockedId]);
  const L = await lw.newPage();
  L.on("pageerror", (e) => console.log("[lock] page error", e.message));
  const told = [];
  L.on("request", (r) => { if (r.url().startsWith(API) && (r.url().includes(lockedId) || (r.postData() ?? "").includes(lockedId))) told.push(`${r.method()} ${r.url()}`); });
  await L.goto(`${APP}p/${lockedId}?dev_user=anna`);
  await L.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30000 });
  if (!(await until(() => L.evaluate(() => !!window.__arrange.collab?.()), 20000))) console.log("lock page:", L.url());
  await L.evaluate(() => window.__arrange.collab().setShareOpen(true));
  await L.waitForSelector("[data-put-online-text]", { timeout: 15000 });
  ok("a locked project's Share says so", /locked to this Mac/.test((await L.textContent("[data-put-online-text]")) ?? ""));
  ok("…and offers no Put Online", !(await L.isVisible("[data-put-online]")));
  const refused = await L.evaluate(() => window.__arrange.putOnline().then(() => "went", (e) => String(e)));
  ok("Put Online refuses it", /locked/.test(refused), refused);
  ok("the server never heard of it", told.length === 0, told.join(", "));
  await lw.close();
} catch (e) {
  ok("ran to the end", false, e.stack);
} finally {
  await browser.close();
  for (const p of procs) p.kill();
}
const failedCount = results.filter((x) => !x.pass).length;
console.log(`${results.length - failedCount}/${results.length} passed`);
process.exit(failedCount ? 1 : 0);

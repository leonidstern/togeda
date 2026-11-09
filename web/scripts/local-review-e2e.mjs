// Send for Review from a song that's only on this computer (Leo 2026-11-09,
// cloud upload pick 2; ../src/localProjects.ts reviewOnly): the song stays
// here, and only the mix (with its cover and section names) goes up, under a
// review-only project with the song's id. Projects doesn't list it and the
// relay never opens it; the song's own audio never goes up; its version is
// kept here. The reviewer's link works; their comment comes back into the
// song's Comments. An album can hold the song. Putting the song online later
// with Include history keeps its reviews.
// Starts and kills its own media edge (wrangler dev, :8787 or MEDIA_PORT) and
// media-jobs (:8105); expects the api with MEDIA_TOKEN_SECRET and the relay
// on the local stack, and the web app built with the media edge's URL.
// Usage: MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media MEDIA_TOKEN_SECRET=dev \
//        node web/scripts/local-review-e2e.mjs http://localhost:4173/ [screenshot dir]
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { MEDIA_JOBS_BIN, MEDIA_TOKEN_SECRET } = process.env;
if (!APP || !MEDIA_JOBS_BIN || !MEDIA_TOKEN_SECRET) throw new Error("usage: MEDIA_JOBS_BIN=... MEDIA_TOKEN_SECRET=... local-review-e2e.mjs <app url> [shots dir]");
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787";
const EDGE = `http://localhost:${MEDIA_PORT}`, API = process.env.API_URL ?? "http://localhost:8081";
const PROTOCOL = readFileSync(new URL("../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
const dir = mkdtempSync(join(tmpdir(), "local-review-"));

let failures = 0;
const ok = (cond, what, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL, "X-Dev-User": user }, body: body ? JSON.stringify(body) : undefined,
}).then(async (r) => ({ status: r.status, body: await r.json().catch(() => null) }));

const procs = [];
const start = (cmd, args, env, cwd) => procs.push(spawn(cmd, args, { env: { ...process.env, ...env }, cwd, stdio: ["ignore", "ignore", "inherit"] }));
process.on("exit", () => procs.forEach((p) => p.kill()));
async function waitFor(url, ms = 60000) {
  for (const t0 = Date.now(); Date.now() - t0 < ms; await sleep(500)) {
    try { if ((await fetch(url)).ok) return; } catch { /* not up yet */ }
  }
  throw new Error(`${url} did not come up`);
}
start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(dir, "r2"),
  "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, resolve(fileURLToPath(new URL("../../edge/media", import.meta.url))));
start(MEDIA_JOBS_BIN, [], { PORT: "8105", MEDIA_EDGE_URL: EDGE, DAW_MEDIA: process.env.DAW_MEDIA ?? "daw-media" });
await waitFor(`${EDGE}/healthz`);
await waitFor("http://localhost:8105/healthz");

/** A 24-bit stereo WAV: a sine. */
function wav24(seconds, freq, rate = 48000) {
  const frames = Math.round(seconds * rate), data = Buffer.alloc(frames * 6);
  for (let i = 0; i < frames; i++) for (let c = 0; c < 2; c++) data.writeIntLE(Math.round(Math.sin((2 * Math.PI * freq * i) / rate) * 0.4 * 8388607), (i * 2 + c) * 3, 3);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + data.length, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(2, 22);
  h.writeUInt32LE(rate, 24); h.writeUInt32LE(rate * 6, 28); h.writeUInt16LE(6, 32); h.writeUInt16LE(24, 34); h.write("data", 36); h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
}

const id = randomUUID();
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
try {
  const a = await browser.newContext({ viewport: { width: 1280, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
  await a.addInitScript(([pid]) => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Night Drive", at: Date.now() }]));
  }, [id]);
  const A = await a.newPage();
  A.on("pageerror", (e) => { failures++; console.log("page error", e.message); });
  const checks = [];
  A.on("request", (r) => { if (r.url().includes("/v1/blobs/check")) checks.push(JSON.parse(r.postData() ?? "{}")); });
  await A.goto(`${APP}p/${id}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });

  // The song: a clip of real audio, imported here, and a section.
  const b64 = wav24(4, 220).toString("base64");
  await A.evaluate((b) => {
    const bytes = Uint8Array.from(atob(b), (c) => c.charCodeAt(0));
    window.__arrange.act.importFiles([new File([bytes], "Pad.wav", { type: "audio/wav" })]);
  }, b64);
  await A.waitForFunction(() => window.__arrange.model.clips().length === 1 && window.__arrange.media.get(window.__arrange.model.clips()[0].blob), null, { timeout: 60_000 });
  const pad = await A.evaluate(() => window.__arrange.model.clips()[0].blob);

  // Share › Review: the song stays here.
  await A.waitForFunction(() => !!window.__arrange.collab?.(), null, { timeout: 20_000 });
  await A.evaluate(() => window.__arrange.collab().setShareOpen(true));
  await A.waitForSelector("[role=dialog] [data-put-online]");
  await A.click("[role=dialog] [data-group=share-tab] [data-pick=review]");
  await A.waitForSelector("[role=dialog] [data-local-review]");
  ok(/stays on this computer/.test((await A.textContent("[role=dialog] [data-local-review]")) ?? ""), "the Review tab says the song stays here and only the mix goes");
  await A.fill("[role=dialog] [name=reviewer-name-0]", "Priya");
  await A.fill("[role=dialog] [name=review-label]", "Rough");
  if (SHOTS) await A.locator("[role=dialog]").screenshot({ path: `${SHOTS}/share-review-local.png` });
  await A.click("[role=dialog] [data-send]");
  const sent = await A.waitForSelector("[role=dialog] [data-review-sent]", { timeout: 180_000 }).then(() => true, () => false);
  ok(sent, "the mix is made and sent", sent ? "" : (await A.textContent("[role=dialog] .msg").catch(() => "")) ?? "");

  const reviews = (await api("anna", `/v1/projects/${id}/reviews`)).body?.reviews ?? [];
  const rv = reviews[0];
  ok(reviews.length === 1 && rv.n === 1 && rv.label === "Rough" && !rv.picture && !rv.version && rv.reviewers[0]?.name === "Priya", "the review is on the server, with no picture and no server version", JSON.stringify(rv && { n: rv.n, picture: rv.picture, version: rv.version }));
  const asked = checks.flatMap((c) => c.files ?? []);
  ok(asked.length === 1 && asked[0].hash === rv?.mix && asked[0].kind === "video", "only the mix went up, not the song's audio", asked.map((f) => `${f.kind}:${f.hash.slice(0, 6)}`).join());
  ok(!asked.some((f) => f.hash === pad), "…the clip's file stays here");
  const list = (await api("anna", "/v1/projects")).body?.projects ?? [];
  ok(!list.some((p) => p.id === id), "Projects doesn't list the review-only song", String(list.length));
  const here = await A.evaluate((pid) => ({ local: JSON.parse(localStorage.getItem("togeda.localProjects") ?? "[]").find((p) => p.id === pid), status: window.__arrange.status().text }), id);
  ok(here.local?.reviews === true && !here.local.online && here.status === "Only on this computer", "the song is still only on this computer", JSON.stringify(here));
  ok(await A.waitForFunction(() => window.__arrange.collab().versions.some((v) => v.name === "Review v1 · Rough" && v.waiting === "local"), null, { timeout: 10_000 }).then(() => true, () => false),
    "its version is kept here");
  if (SHOTS) await A.locator("[role=dialog]").screenshot({ path: `${SHOTS}/share-review-local-sent.png` });
  await A.keyboard.press("Escape");

  // The reviewer's link works (the Mac could be off), and their comment comes back here.
  const tok = rv?.reviewers[0]?.token, code = rv?.reviewers[0]?.code;
  const b = await browser.newContext();
  const B = await b.newPage();
  await B.goto(`${APP}r/night-drive-v1/${code}`);
  const page = await B.waitForSelector("#review-song", { timeout: 30_000 }).then(() => true, () => false);
  await B.keyboard.press(" ");
  ok(page && await B.waitForFunction(() => { const au = document.querySelector("audio"); return au && au.currentTime > 0.3 && !au.paused; }, null, { timeout: 20_000 }).then(() => true, () => false),
    "the reviewer's link opens the music page and plays the mix");
  const posted = await fetch(`${API}/v1/review/${tok}/comments`, { method: "POST", headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL }, body: JSON.stringify({ at: 1, body: "Love the pad" }) });
  ok(posted.ok, "Priya comments", String(posted.status));
  await A.evaluate(() => window.__arrange.collab().reloadReviews());
  ok(await A.waitForFunction(() => window.__arrange.collab().threads().some((t) => t.body === "Love the pad" && t.review), null, { timeout: 15_000 }).then(() => true, () => false),
    "her comment is in the song's Comments");

  // An album can hold it; nobody can open the song itself on the server.
  const album = await api("anna", "/v1/albums", "POST", { name: "Night Album", songs: [id] });
  ok(album.status === 200, "an album can hold the song", String(album.status));
  const snap = await fetch(`${API}/v1/projects/${id}/snapshot`, { headers: { "X-Daw": PROTOCOL, "X-Dev-User": "anna" } });
  const bytes = snap.ok ? (await snap.arrayBuffer()).byteLength : 0;
  ok(!snap.ok || bytes < 200, "the server has no song for it", `${snap.status}, ${bytes} bytes`);

  // Put Online with history later: the song goes online in place and keeps its reviews.
  await A.evaluate(() => window.__arrange.collab().setShareOpen(true));
  await A.waitForSelector("[role=dialog] [data-group=share-tab]");
  await A.click("[role=dialog] [data-group=share-tab] [data-pick=people]");
  await A.click("[role=dialog] [data-put-online-history]");
  await A.click("[role=dialog] [data-put-online]");
  await A.waitForFunction(() => { const s = window.__arrange.status(); return s.joined && s.unacked === 0; }, null, { timeout: 60_000 });
  const after = (await api("anna", "/v1/projects")).body?.projects ?? [];
  ok(after.some((p) => p.id === id), "with history, the song itself goes online");
  const kept = (await api("anna", `/v1/projects/${id}/reviews`)).body?.reviews ?? [];
  ok(kept.length === 1 && kept[0].id === rv?.id, "…and keeps its review and links");
} finally {
  await browser.close();
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

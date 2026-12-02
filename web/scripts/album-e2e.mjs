// Albums end to end (Leo 2026-11-08, song and album reviews, options 7, 8, 10, 11, 12). Two songs are sent for
// review the way the Togeda app sends them (stack-review.mjs), and the album is made and sent through the api (the
// web editor's Projects panel and album window went with it). Priya's one link plays the songs in order with the gap
// between, a comment on a song lands in that song's project (named with the album), and an album comment reaches the
// team, whose reply reaches Priya. A phone gets the list; a link turned off ends.
// Starts and kills its own media-jobs (:8107) and the media edge (wrangler dev, local R2); expects the api with
// MEDIA_TOKEN_SECRET and MEDIA_EDGE_URL, and the web app built with VITE_MEDIA_URL=http://localhost:8787 (or MEDIA_PORT).
// Usage: MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... node web/scripts/album-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { COVER, sendReview } from "./stack-review.mjs";

const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787";
const APP = process.argv[2];
const SHOTS = process.argv[3];
const { MEDIA_JOBS_BIN, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
if (!APP || !MEDIA_JOBS_BIN || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: MEDIA_JOBS_BIN=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... album-e2e.mjs <app url> [shots dir]");
}
const PROTOCOL = readFileSync(new URL("../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
const EDGE = `http://localhost:${MEDIA_PORT}`, API = process.env.API_URL ?? "http://localhost:8081";
const dir = mkdtempSync(join(tmpdir(), "album-"));
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (page, fn, arg, ms = 10000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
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
start(MEDIA_JOBS_BIN, [], { PORT: "8107", MEDIA_EDGE_URL: EDGE, DAW_MEDIA: process.env.DAW_MEDIA ?? "daw-media" });
await waitFor(`${EDGE}/healthz`);
await waitFor("http://localhost:8107/healthz");

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL, "X-Dev-User": user }, body: body ? JSON.stringify(body) : undefined,
}).then((r) => (r.status === 204 ? null : r.json()));
async function page(url, size = { width: 1440, height: 860 }, who = "") {
  const ctx = await browser.newContext({ viewport: size, deviceScaleFactor: 2 });
  const p = await ctx.newPage();
  p.on("pageerror", (e) => { failed++; console.log("error", who, e.message); });
  await p.goto(url);
  return p;
}

// Two songs sent for review the app's way: Static Hearts to Tom first, Night Drive with no reviewers of its own (a
// mix for the album).
const net = { api: API, edge: EDGE, app: APP };
const one = sendReview("anna", net, ["--name", "Static Hearts", "--label", "Mix 2", "--people", "Tom <tom@example.com>"]);
const two = sendReview("anna", net, ["--name", "Night Drive", "--label", "Final Mix"]);
const songs = [one.project, two.project];
ok("each song is sent for review", one.n === 1 && two.n === 1 && two.links.length === 0, JSON.stringify(two));

// The album: made with Night Drive, Static Hearts added, then moved up.
const made = await api("anna", "/v1/albums", "POST", { name: "Night Drive EP", songs: [songs[1]] });
await api("anna", `/v1/albums/${made.id}`, "PATCH", { songs: [songs[1], songs[0]] });
await api("anna", `/v1/albums/${made.id}`, "PATCH", { songs: [songs[0], songs[1]] });
const album = (await api("anna", "/v1/albums")).albums.find((a) => a.id === made.id);
ok("the album keeps its songs in order", album?.songs.map((s) => s.name).join() === "Static Hearts,Night Drive", JSON.stringify(album));

// Sent to Priya: each song's mix, a 1 s gap after the first, a cover.
const ar = await api("anna", `/v1/albums/${album.id}/reviews`, "POST", { name: "Night Drive EP",
  songs: [{ review: one.review, gap: 1 }, { review: two.review, gap: 2 }], reviewers: [{ name: "Priya", email: "" }] });
const cover = await fetch(`${API}/v1/albums/${album.id}/reviews/${ar.id}/cover`, { method: "PUT", headers: { "X-Daw": PROTOCOL, "X-Dev-User": "anna" }, body: readFileSync(COVER) });
ok("the album's cover is kept", cover.ok, String(cover.status));
const sent = (await api("anna", `/v1/albums/${album.id}/reviews`)).reviews[0];
ok("one link, two songs in order, the 1 s gap, a cover", sent.songs.map((s) => `${s.name}:${s.gap}`).join() === "Static Hearts:1,Night Drive:2" && sent.cover && sent.reviewers.length === 1, JSON.stringify(sent.songs));
const code = sent.reviewers[0].code;

// Priya on a computer: the songs on the left, the first song's page beside them.
const priya = await page(`${APP}a/night-drive-ep/${code}`, undefined, "priya");
await priya.waitForSelector("#album #review-song", { timeout: 20000 });
ok("the album page: cover, name, both songs", await until(priya, () => document.querySelector("#album-cover")?.naturalWidth > 0)
  && (await priya.textContent("#album-title")) === "Night Drive EP" && await priya.locator("#album-songs [data-album-song]").count() === 2);
ok("the first song is open", (await priya.textContent("#review-title")) === "Static Hearts");
// Near its end: it plays out, the 1 s gap, and the next song plays by itself.
await priya.waitForFunction(() => document.querySelector("audio")?.duration > 0, null, { timeout: 20000 });
await priya.evaluate(() => { const a = document.querySelector("audio"); a.currentTime = a.duration - 1.2; void a.play(); });
ok("the album plays on into the next song", await until(priya, () => document.querySelector("#review-title")?.textContent === "Night Drive"
  && !document.querySelector("audio").paused && document.querySelector("audio").currentTime > 0.2, null, 20000));
await priya.keyboard.press(" ");
await priya.keyboard.press("c");
await priya.fill("#review-draft", "The kick is lost in the chorus.");
await priya.keyboard.press("Meta+Enter");
ok("a comment on the song is saved", await until(priya, () => !!document.querySelector("#review-comments [data-review-thread]"), null, 20000));
await priya.click("[data-album-tab=comments]");
await priya.fill("#album-draft", "Swap songs 1 and 2? Night Drive is the single.");
await priya.click("#album-send");
ok("an album comment shows on the album page", await until(priya, () => /Night Drive is the single/.test(document.querySelector("#album-comments")?.textContent ?? ""), null, 15000));
if (SHOTS) await priya.screenshot({ path: `${SHOTS}/album-page.png` });

// The song's comment is in Night Drive's project, named with the album; the album comment in the album window.
const nd = (await api("anna", `/v1/projects/${songs[1]}/reviews`)).reviews[0];
const c = nd.comments.find((x) => x.body === "The kick is lost in the chorus.");
const who = nd.reviewers.find((p) => p.id === c?.reviewer);
ok("the song comment is a review comment of that song, from the album", !!c && who?.album === "Night Drive EP" && who?.name === "Priya", JSON.stringify(who));
const ac = (await api("anna", `/v1/albums/${album.id}/reviews`)).reviews[0].comments ?? [];
const asked = ac.find((x) => /Night Drive is the single/.test(x.body));
ok("the team gets the album comment", !!asked, JSON.stringify(ac));
await api("anna", `/v1/albums/${album.id}/reviews/${sent.id}/comments`, "POST", { parent: asked?.id, body: "Good call, swapping them." });
await priya.reload();
await priya.waitForSelector("#album #review-song", { timeout: 20000 });
await priya.click("[data-album-tab=comments]");
ok("the team's reply reaches Priya", await until(priya, () => /swapping them/.test(document.querySelector("#album-comments")?.textContent ?? ""), null, 30000));

// A phone: the list, then a song with ‹ back.
const phone = await page(`${APP}a/night-drive-ep/${code}`, { width: 390, height: 844 }, "priya-phone");
await phone.waitForSelector("#album-phone", { timeout: 20000 });
ok("a phone gets the album's songs as a list", await phone.locator("#album-songs [data-album-song]").count() === 2);
if (SHOTS) await phone.screenshot({ path: `${SHOTS}/album-phone.png` });
await phone.click("[data-album-song='1']");
await phone.waitForSelector("#review-phone #review-back", { timeout: 20000 });
ok("a song opens with a way back to the album", (await phone.textContent("#review-back")).includes("Night Drive EP"));
await phone.click("#review-back");
ok("and back", !!(await phone.waitForSelector("#album-phone", { timeout: 5000 }).catch(() => null)));

// Turning Priya's album link off ends the album and her songs.
await api("anna", `/v1/albums/${album.id}/reviewers/${sent.reviewers[0].id}`, "PATCH", { off: true });
const ended = await page(`${APP}a/night-drive-ep/${code}`, undefined, "priya-ended");
ok("an album link that's off says who to ask", await until(ended, () => /This album link has ended\. Ask anna/.test(document.body.textContent), null, 10000));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Albums end to end (Leo 2026-11-08, song and album reviews, options 7, 8,
// 10, 11, 12). Anna sends two songs for review, groups them into an album in
// the Projects panel (New Album, Add to, Move Up) and sends the album from
// its menu: each song uses the mix already sent. Priya's one link plays the
// songs in order with the gap between, a comment on a song lands in that
// song's project (named with the album), and an album comment comes back to
// Anna's album window, where she replies. A phone gets the list; a link
// turned off ends. Album sharing (Leo 2026-11-09): Night Drive has no mix of
// its own yet, so the album window's Send Mix… sends one from its Share and
// ‹ Back returns (A2); Share's Review tab offers the album (A1); Invite
// People… invites Ben to both projects (A5).
// Starts and kills its own relay (:8106), media-jobs (:8107) and the media
// edge (wrangler dev, local R2); expects the api with MEDIA_TOKEN_SECRET and
// the web app built with VITE_MEDIA_URL=http://localhost:8787 (or MEDIA_PORT).
// Usage: RELAY_BIN=services/target/debug/relay MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... node web/scripts/album-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787";
const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, MEDIA_JOBS_BIN, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
if (!APP || !RELAY_BIN || !MEDIA_JOBS_BIN || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: RELAY_BIN=... MEDIA_JOBS_BIN=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... album-e2e.mjs <app url> [shots dir]");
}
const PROTOCOL = readFileSync(new URL("../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
const RELAY_PORT = "8106", EDGE = `http://localhost:${MEDIA_PORT}`, API = process.env.API_URL ?? "http://localhost:8081";
const COVER = fileURLToPath(new URL("./fixtures/cover.jpg", import.meta.url));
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
start(RELAY_BIN, [], { PORT: RELAY_PORT, SUPABASE_URL: "" });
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

// Two songs; Static Hearts is sent for review on its own first (the album uses that mix).
const songs = [randomUUID(), randomUUID()];
const names = ["Static Hearts", "Night Drive"];
let anna;
for (const [i, id] of songs.entries()) {
  anna = await page(`${APP}arrange.html?project=${id}&dev_user=anna&relay=ws://localhost:${RELAY_PORT}/v1`, { width: 1680, height: 900 }, `anna-${i}`);
  await anna.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  await anna.click("#demo");
  await anna.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending).length >= 6, null, { timeout: 30000 });
  await api("anna", `/v1/projects/${id}`, "PATCH", { name: names[i] });
  if (i === 1) break; // Night Drive's mix comes from the album window (A2)
  await anna.click("#share");
  await anna.click("[role=dialog] [data-group=share-tab] [data-pick=review]");
  await anna.fill("[role=dialog] [name=reviewer-name-0]", "Tom");
  await anna.fill("[role=dialog] [name=review-label]", i ? "Final Mix" : "Mix 2");
  await anna.click("[role=dialog] [data-send]");
  ok(`${names[i]} is sent for review on its own`, await until(anna, () => !!document.querySelector("[role=dialog] [data-review-sent]"), null, 180000));
  await anna.keyboard.press("Escape");
  await anna.close();
}

// Night Drive is open: New Album puts it in; Static Hearts is added from its menu, then moved up.
await anna.click('#browser [data-section="projects"]');
await anna.click("[data-item='al:new']");
await anna.fill("#ask [name=answer]", "Night Drive EP");
await sleep(400); // the question ignores answers in its first 300 ms (ui/ask.tsx)
await anna.press("#ask [name=answer]", "Enter");
let album = null; // this run's Night Drive (by its song id): earlier runs leave their own "Night Drive EP"
for (let i = 0; i < 40 && !album; i++) { album = (await api("anna", "/v1/albums")).albums.find((a) => a.songs.some((s) => s.id === songs[1])); if (!album) await sleep(250); }
ok("New Album makes the album with the song open in it", album?.songs.map((s) => s.name).join() === "Night Drive", JSON.stringify(album));
await anna.waitForSelector(`[data-item='al:${album.id}']`);
await anna.waitForSelector(`[data-item='p:${songs[0]}']`);
await anna.click(`[data-item='p:${songs[0]}']`, { button: "right" });
await anna.getByRole("menuitem", { name: "Add to Night Drive EP", exact: true }).click();
await until(anna, (id) => /2 projects/.test(document.querySelector(`[data-item='al:${id}']`)?.textContent ?? ""), album.id);
await anna.click(`[data-item='al:${album.id}'] button`);
await anna.waitForSelector(`[data-item='als:${album.id}:${songs[0]}']`);
await anna.click(`[data-item='als:${album.id}:${songs[0]}']`, { button: "right" });
await anna.getByRole("menuitem", { name: "Move Up", exact: true }).click();
await sleep(800);
album = (await api("anna", "/v1/albums")).albums.find((a) => a.id === album.id);
ok("Add to and Move Up set the order", album.songs.map((s) => s.name).join() === "Static Hearts,Night Drive", album.songs.map((s) => s.name).join());
if (SHOTS) await anna.locator("#browser").screenshot({ path: `${SHOTS}/album-panel.png` });

// A1: Share's Review tab in Night Drive offers the album, which opens its window.
await anna.click("#share");
await anna.click("[role=dialog] [data-group=share-tab] [data-pick=review]");
await anna.waitForSelector("[role=dialog] [data-review-what]");
ok("Share's Review offers the album this project is on", /Night Drive EP \(Album, 2\)/.test(await anna.textContent("[role=dialog] [data-review-what]")));
if (SHOTS) await anna.locator("[role=dialog]").screenshot({ path: `${SHOTS}/share-album.png` });
await anna.click(`[role=dialog] [data-review-what] [data-pick='${album.id}']`);
await anna.waitForSelector("#album-sheet [data-album-row='0'] [data-name='album-mix-0']", { timeout: 15000 });
// A2: Night Drive has no mix yet: Send Mix… sends one from its Share, with no reviewers of its own.
await anna.waitForSelector("#album-sheet [data-album-row='1'] [data-send-mix]");
ok("a project with no mix has Send Mix…, and Send counts what goes", (await anna.textContent("#album-sheet [data-album-send]")) === "Send 1 of 2");
await anna.click("#album-sheet [data-album-row='1'] [data-send-mix]");
await anna.waitForSelector("[role=dialog] [data-review-form]");
ok("Share opens to send a mix for the album, with no reviewer rows",
  /for “Night Drive EP”/.test(await anna.textContent("[role=dialog] [data-review-form]")) && await anna.locator("[role=dialog] [name=reviewer-name-0]").count() === 0);
await anna.fill("[role=dialog] [name=review-label]", "Final Mix");
if (SHOTS) await anna.locator("[role=dialog]").screenshot({ path: `${SHOTS}/album-mix.png` });
await anna.click("[role=dialog] [data-send]");
ok("the mix is made", await until(anna, () => !!document.querySelector("[role=dialog] [data-review-sent]"), null, 180000));
if (SHOTS) await anna.locator("[role=dialog]").screenshot({ path: `${SHOTS}/album-mix-sent.png` });
await anna.click("[role=dialog] [data-back-to-album]");

// The album window again: each song with the mix sent from it, a gap, a cover, Priya.
await anna.waitForSelector("#album-sheet [data-album-row='1'] [data-name='album-mix-1']", { timeout: 15000 });
ok("each song shows the mix sent from it", (await anna.textContent("#album-sheet [data-album-row='0']")).includes("Mix v1 · Mix 2")
  && (await anna.textContent("#album-sheet [data-album-row='1']")).includes("Mix v1 · Final Mix") && (await anna.textContent("#album-sheet [data-album-send]")) === "Send Album");
const [cf] = await Promise.all([anna.waitForEvent("filechooser"), anna.click("#album-sheet [data-album-cover]")]);
await cf.setFiles(COVER);
await anna.waitForSelector("#album-sheet [data-album-cover-thumb]");
await anna.click("#album-sheet [data-name='album-gap-0']");
await anna.getByRole("option", { name: "Gap 1 s", exact: true }).click();
await anna.fill("#album-sheet [name=album-reviewer-0]", "Priya");
if (SHOTS) await anna.locator("#album-sheet").screenshot({ path: `${SHOTS}/album-send.png` });
await anna.click("#album-sheet [data-album-send]");
ok("the album is sent: Priya is listed with Copy Link", await until(anna, () => !!document.querySelector("#album-sheet [data-album-sent='1'] [data-copy-album]"), null, 20000));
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
await anna.locator("#album-sheet").getByRole("button", { name: "Done", exact: true }).click();
await anna.click(`[data-item='al:${album.id}']`, { button: "right" });
await anna.getByRole("menuitem", { name: "Send Album for Review…", exact: true }).click();
ok("Anna sees the album comment in the album window", await until(anna, () => /Night Drive is the single/.test(document.querySelector("#album-sheet [data-album-team-comments]")?.textContent ?? ""), null, 15000));
await anna.click("#album-sheet [data-album-team-comments] button:has-text('Reply')");
await anna.fill("#album-sheet [aria-label=Reply]", "Good call, swapping them.");
await anna.click("#album-sheet [data-album-team-reply]");
ok("Anna's reply reaches Priya", await until(priya, () => /swapping them/.test(document.querySelector("#album-comments")?.textContent ?? ""), null, 30000));
if (SHOTS) await anna.locator("#album-sheet").screenshot({ path: `${SHOTS}/album-sent.png` });
await anna.locator("#album-sheet").getByRole("button", { name: "Done", exact: true }).click();

// A5: Invite People… on the album invites Ben to both projects at once.
await api("ben", "/v1/projects");
await anna.click(`[data-item='al:${album.id}']`, { button: "right" });
await anna.getByRole("menuitem", { name: "Invite People…", exact: true }).click();
await anna.fill("#album-invite [name=album-invite-email]", "ben@dev.local");
await anna.click("#album-invite [data-album-invite]");
await anna.waitForSelector("#album-invite [data-album-invited]");
if (SHOTS) await anna.locator("#album-invite").screenshot({ path: `${SHOTS}/album-invite.png` });
const inBoth = await Promise.all(songs.map(async (id) => {
  const i = await api("anna", `/v1/projects/${id}`);
  return [...(i.people ?? []), ...(i.invites ?? [])].some((m) => m.email === "ben@dev.local" && m.role === "editor");
}));
ok("Ben is in both projects as Can edit", inBoth.every(Boolean), JSON.stringify(inBoth));
await anna.locator("#album-invite").getByRole("button", { name: "Done", exact: true }).click();
// The song's own Share window doesn't list Priya's hidden song link, it names the album.
await anna.reload();
await anna.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await anna.click("#comments-toggle");
await anna.waitForFunction(() => window.__arrange.collab()?.reviews.length > 0, null, { timeout: 10000 });
await anna.click("#comments-tab-pins");
await anna.click("[data-cperson]");
await anna.getByRole("option", { name: "Reviewers", exact: true }).click({ timeout: 10000 });
ok("the team's panel names the album", await until(anna, () => [...document.querySelectorAll("[data-open-thread^='rv:']")].some((x) => /Night Drive EP/.test(x.textContent)), null, 15000));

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

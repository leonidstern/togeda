// Can review end to end (video design v9 sections F to H, Leo 2026-10-28:
// reviewers are added in the Share window and see the project page in review
// mode). Anna invites Priya with "Can review": the mix is made, encoded and
// uploaded with the picture's shared copy, and Priya's link opens the page
// with only the picture and the mix, lined up with the picture to the
// sample. Priya comments at a time (reviewers only comment: no approvals,
// Leo 2026-10-28); Anna sees it in the Comments panel's Reviewers tab,
// replies and resolves it; Priya sees both. A second reviewer joins the same
// version; a phone gets the lighter layout; a link turned off ends. Voice
// notes: Priya posts one through her link (it uploads in the sender's name),
// Anna plays it, and Tom records one with his phone comment.
// Starts and kills its own relay (:8104), media-jobs (:8105) and the media
// edge (wrangler dev, local R2, :8787); expects the api with
// MEDIA_TOKEN_SECRET and the web app built with VITE_MEDIA_URL=http://localhost:8787 (or MEDIA_PORT).
// Usage: RELAY_BIN=services/target/debug/relay MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... node web/scripts/review-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787"; // the media edge (local-tests.sh may move it)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, MEDIA_JOBS_BIN, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
if (!APP || !RELAY_BIN || !MEDIA_JOBS_BIN || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: RELAY_BIN=... MEDIA_JOBS_BIN=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... review-e2e.mjs <app url> [shots dir]");
}
// The page's protocol (src/protocol.ts): an older X-Daw gets 426 from the api.
const PROTOCOL = readFileSync(new URL("../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
const RELAY_PORT = "8104", EDGE = `http://localhost:${MEDIA_PORT}`, API = process.env.API_URL ?? "http://localhost:8081";
const VIDEO = process.env.PICTURE_VIDEO ?? fileURLToPath(new URL("./fixtures/picture-v13.mp4", import.meta.url));
const COVER = fileURLToPath(new URL("./fixtures/cover.jpg", import.meta.url));
const dir = mkdtempSync(join(tmpdir(), "review-"));
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (page, fn, arg, ms = 10000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
const pick = async (page, trigger, label) => {
  await page.click(trigger);
  await page.getByRole("option", { name: label, exact: true }).click();
};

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

// Chromium's fake microphone plays a beep each second, for the voice notes.
const browser = await chromium.launch({
  args: ["--autoplay-policy=no-user-gesture-required", "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"],
});
const project = randomUUID();
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL, "X-Dev-User": user }, body: body ? JSON.stringify(body) : undefined,
}).then((r) => r.json());
async function page(url, size = { width: 1440, height: 860 }, who = "") {
  const ctx = await browser.newContext({ viewport: size, deviceScaleFactor: 2 });
  await ctx.addInitScript(() => { delete window.showOpenFilePicker; });
  const p = await ctx.newPage();
  p.on("pageerror", (e) => { failed++; console.log("error", who, e.message); });
  await p.goto(url);
  return p;
}

// Anna's project: the demo song and a picture she shares.
const anna = await page(`${APP}arrange.html?project=${project}&dev_user=anna&relay=ws://localhost:${RELAY_PORT}/v1`, { width: 1680, height: 900 }, "anna");
await anna.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await anna.click("#demo");
await anna.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending).length >= 6, null, { timeout: 30000 });
const [fc] = await Promise.all([anna.waitForEvent("filechooser"), anna.click("#add-video")]);
await fc.setFiles(VIDEO);
// Sharing the copy is from the track's menu (Share Picture Copy…), never right after Add Video.
await anna.waitForFunction(() => __arrange.pic.state === "linked", null, { timeout: 20000 });
await anna.evaluate(() => __arrange.picEdit.openShare());
await anna.waitForSelector("#share-copy", { timeout: 20000 });
await anna.click("#share-copy");
await anna.waitForFunction(() => !!__arrange.model.videoCopy(), null, { timeout: 180000 });

// The Share window: People (Can edit, Can comment; no Can view) and Review tabs.
const msgText = (p) => p.evaluate(() => document.querySelector("[role=dialog] .msg")?.textContent ?? "");
await anna.click("#share");
await anna.waitForSelector("[role=dialog] [data-invite]");
await anna.click("[role=dialog] [data-name=invite-role]");
const roles = (await anna.getByRole("option").allTextContents()).map((t) => t.replace("✓", "")).filter((t) => t.startsWith("Can "));
ok("people in the project get Can edit or Can comment", roles.join("|") === "Can edit|Can comment", roles.join("|"));
await anna.getByRole("option", { name: "Can edit", exact: true }).click();
await anna.click("[role=dialog] [data-group=share-tab] [data-pick=review]");
await anna.fill("[role=dialog] [name=reviewer-name-0]", "Priya");
await anna.fill("[role=dialog] [name=review-label]", "Final Mix");
ok("a new version shows timecode for a project with a picture",
  await anna.getAttribute("[role=dialog] [data-group=review-times] [data-pick=timecode]", "aria-pressed") === "true");
if (SHOTS) await anna.locator("[role=dialog]").screenshot({ path: `${SHOTS}/review-invite.png` });
await anna.click("[role=dialog] [data-send]");
await anna.waitForSelector("[role=dialog] [data-review-cancel]");
ok("the toolbar shows the sending progress", await until(anna, () => /^Sending: \d+%$/.test(document.querySelector("#review-chip")?.textContent ?? "")));
if (SHOTS) await anna.locator("[role=dialog]").screenshot({ path: `${SHOTS}/review-sending.png` });
await anna.click("[role=dialog] [data-review-cancel]");
ok("Cancel stops the send", await until(anna, () => /Canceled\. Nothing was sent\./.test(document.querySelector("[role=dialog] .msg")?.textContent ?? ""), null, 60000), await msgText(anna));
ok("and nothing was sent", (await api("anna", `/v1/projects/${project}/reviews`)).reviews.length === 0);
const t0 = Date.now();
await anna.click("[role=dialog] [data-send]");
ok("sending makes and uploads the mix", await until(anna, () => !!document.querySelector("[role=dialog] [data-review-sent]"), null, 180000), await msgText(anna));
console.log(`  (${Date.now() - t0} ms)`);
ok("it says the version is ready to send; Priya is marked New with Copy Link", (await anna.textContent("[role=dialog] [data-review-sent]")).includes("v1 · Final Mix is ready to send")
  && await anna.locator("[role=dialog] #share-reviewers [data-reviewer] [data-new]").count() === 1
  && await anna.locator("[role=dialog] #share-reviewers [data-reviewer] [data-copy-review]").count() === 1
  && await anna.locator("[role=dialog] [data-copy-message]").count() === 0);
const reviews = (await api("anna", `/v1/projects/${project}/reviews`)).reviews;
const rv = reviews[0];
ok("the review has the mix, the picture and Priya", reviews.length === 1 && rv.n === 1 && rv.label === "Final Mix" && !!rv.picture && rv.reviewers[0]?.name === "Priya" && rv.times === "timecode");
const versions = (await api("anna", `/v1/projects/${project}/versions`)).versions;
ok("sending saved a named version", versions.some((v) => v.name === "Review v1 · Final Mix"));
await anna.waitForSelector("[role=dialog] #share-reviewers [data-copy-review]");
ok("the Share window lists Priya with Copy Link", (await anna.textContent("[role=dialog] #share-reviewers")).includes("Not opened yet"));
if (SHOTS) await anna.locator("[role=dialog]").screenshot({ path: `${SHOTS}/review-sent.png` });
await anna.keyboard.press("Escape");

// Priya's link is named after the song and version (Leo 2026-10-29, prettier links), with its preview card.
const code = rv.reviewers[0].code ?? "";
const slug = (await api("anna", `/v1/projects/${project}`)).name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") || "song";
ok("the reviewer's link has a 16-letter code", /^[0-9A-Za-z]{16}$/.test(code), code);
let preview = null;
for (let i = 0; i < 40 && !preview?.card; i++) {
  preview = await (await fetch(`${API}/v1/review/${code}/card`)).json();
  if (!preview?.card) await new Promise((r) => setTimeout(r, 250));
}
ok("the review's preview: song, version, who sent it, its card", preview?.card === true && preview.n === 1 && preview.label === "Final Mix" && preview.by === "anna" && preview.duration > 0, JSON.stringify(preview));
const cardPng = await fetch(`${API}/v1/review/${code}/card.png`);
ok("the review's card is a PNG", cardPng.ok && cardPng.headers.get("content-type") === "image/png");
if (SHOTS) writeFileSync(`${SHOTS}/review-card.png`, Buffer.from(await cardPng.arrayBuffer()));

// Priya's link: the project page in review mode.
const priya = await page(`${APP}r/${slug}-v1/${code}`, undefined, "priya");
await priya.waitForFunction(() => window.__arrange?.media.get(window.__arrange.model.clips()[0]?.blob), null, { timeout: 60000 });
const shape = await priya.evaluate(() => ({
  tracks: __arrange.model.tracks().map((t) => t.name), clips: __arrange.model.clips().length, picture: !!__arrange.model.videoCopy(),
  rows: __arrange.rows().map((r) => r.kind), share: !!document.querySelector("#share"), browser: !!document.querySelector("#browser"),
  comment: !!document.querySelector("#review-comment"), approve: !!document.querySelector("#review-approve, #review-changes"), title: document.querySelector("#project-name")?.textContent,
}));
ok("the reviewer sees only the picture and the mix", shape.tracks.join() === "Mix v1" && shape.clips === 1 && shape.picture && shape.rows.join() === "picture,track", JSON.stringify(shape));
ok("the reviewer can't change the picture", await priya.evaluate(() => !document.querySelector("#picture-lock, #picture-version, #picture-link-original, #view-session")));
ok("no Share, no browser panel, no Approve; + Comment is there", !shape.share && !shape.browser && !shape.approve && shape.comment);
ok("the toolbar names the version", shape.title === "Review v1 · Final Mix", shape.title);
// The decoded mix lines up with Anna's own render, to the sample.
const at = 96000, n = 4096;
const mine = await anna.evaluate(async ([at, n]) => {
  const r = await __arrange.exportRender({ kind: "mix", mode: "mixing", format: "float32", tracks: [], range: "song", plugins: "off", notes: "", gainDb: new Map() });
  const buf = await r.files[0].data.arrayBuffer(), v = new DataView(buf);
  let o = 12;
  while (o < buf.byteLength && String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3)) !== "data") o += 8 + v.getUint32(o + 4, true);
  const f = new Float32Array(buf.slice(o + 8, o + 8 + (((buf.byteLength - o - 8) >> 3) << 3)));
  return Array.from({ length: n }, (_, i) => f[(at + i) * 2]);
}, [at, n]);
const theirs = await priya.evaluate(([at, n]) => Array.from(__arrange.media.get(__arrange.model.clips()[0].blob).channels[0].subarray(at - 200, at + n + 200)), [at, n]);
let best = 0, bestScore = -Infinity;
for (let lag = -200; lag <= 200; lag++) {
  let dot = 0, norm = 1e-12;
  for (let i = 0; i < n; i++) { const x = theirs[200 + lag + i]; dot += x * mine[i]; norm += x * x; }
  const s = dot / Math.sqrt(norm);
  if (s > bestScore) { bestScore = s; best = lag; }
}
ok("the reviewer's mix lines up with the song to the sample", Math.abs(best) <= 1, `off by ${best} frames; decoder lag ${await priya.evaluate(() => __arrange.reviewLag())}`);
const opens = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].reviewers[0].opens;
ok("opening the link counts", opens === 1, String(opens));

// The reviewer test's findings (2026-10-28): links stay with editors, times stay in the mix,
// polls keep the same media token, and the team can mark reviewer comments read.
const raw = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL, ...(user ? { "X-Dev-User": user } : {}) }, body: body ? JSON.stringify(body) : undefined,
});
await api("carl", "/v1/me");
await api("anna", `/v1/projects/${project}/members`, "POST", { email: "carl@dev.local", role: "commenter" });
const carlSees = (await api("carl", `/v1/projects/${project}/reviews`)).reviews?.[0]?.reviewers?.[0];
ok("someone who only comments doesn't get reviewers' links or emails", !!carlSees && carlSees.token === undefined && carlSees.email === undefined, JSON.stringify(carlSees));
const tok = rv.reviewers[0].token;
ok("a comment past the end of the mix is refused", (await raw(null, `/v1/review/${tok}/comments`, "POST", { at: 1e9, body: "far" })).status === 400);
const poll1 = await (await raw(null, `/v1/review/${tok}?poll=1`)).json(), poll2 = await (await raw(null, `/v1/review/${tok}?poll=1`)).json();
ok("polls keep the same media token", poll1.media.mix === poll2.media.mix && poll1.media.expires * 1000 - Date.now() <= 61 * 60_000);
ok("the team can mark a reviewer comment read", (await raw("anna", `/v1/projects/${project}/comment-reads`, "PUT", { threads: ["rv:00000000-0000-4000-8000-000000000001"], at: Date.now() })).status === 204);

// A comment at a time on the mix.
await priya.click("#review-comment");
const box = await priya.locator("#canvas").boundingBox();
await priya.mouse.click(box.x + 120, box.y + 56 + 104 + 60); // left of the picture window, on the mix
await priya.waitForSelector("#draft-body");
await priya.fill("#draft-body", "The score swells too early here.");
await priya.click("[data-post]");
ok("the comment is pinned on the mix", await until(priya, () => document.querySelectorAll("#pins [data-thread]").length === 1));
const sent = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].comments;
ok("the comment is kept with its time in the mix", sent.length === 1 && sent[0].at > 0 && sent[0].reviewer === rv.reviewers[0].id, JSON.stringify(sent[0]));
if (SHOTS) { await priya.waitForFunction(() => [...document.querySelectorAll("#toast")].every((t) => getComputedStyle(t).opacity === "0"), null, { timeout: 15000 }); await priya.screenshot({ path: `${SHOTS}/review-mode.png` }); }

// Anna: the Reviewers tab, a reply and Resolve.
await anna.reload();
await anna.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await anna.click("#comments-toggle");
// Reviewers in the panel's Show menu, once the reviews have loaded.
await anna.waitForFunction(() => window.__arrange.collab()?.reviews.length > 0, null, { timeout: 10000 });
await anna.click("[data-cfilter]");
await anna.getByRole("option", { name: "Reviewers", exact: true }).click({ timeout: 10000 });
const card = anna.locator("[data-open-thread^='rv:']");
ok("the team sees the reviewer's comment in the Reviewers tab", (await card.textContent()).includes("The score swells too early here.") && (await card.textContent()).includes("Review v1"));
await card.click();
await anna.fill("#reply-body", "Moved the swell two bars later.");
await anna.click("[data-reply^='rv:']");
await anna.waitForFunction(() => document.querySelector("[data-open-thread^='rv:']")?.textContent.includes("Moved the swell"), null, { timeout: 10000 });
if (SHOTS) await anna.screenshot({ path: `${SHOTS}/review-team.png` });
await anna.click("[data-resolve^='rv:']");
await sleep(800);
const after = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].comments;
ok("the reply and Resolve are saved with the review", after.length === 2 && after.find((c) => !c.parent).done);

// Priya sees the reply.
await priya.reload();
await priya.waitForFunction(() => window.__arrange?.collab()?.reviewer, null, { timeout: 20000 });
await priya.click("[data-cfilter]");
await priya.getByRole("option", { name: "Resolved", exact: true }).click();
ok("the reviewer sees the team's reply and that it's done", await until(priya, () => document.querySelector("[data-open-thread]")?.textContent.includes("1 reply")));

// A voice note from Priya: no account, so it uploads through her link in the sender's name.
const fakeVoice = { h: "ab".repeat(32), s: 2, t: "audio/webm", w: "0123456789" };
ok("a comment can't name a voice note that isn't uploaded and checked", (await raw(null, `/v1/review/${tok}/comments`, "POST", { at: 1, body: "", voice: fakeVoice })).status === 409);
ok("a reviewer's voice note over 2 MB is refused", (await raw(null, `/v1/review/${tok}/voice`, "POST", { hash: "cd".repeat(32), size: 3_000_000 })).status === 400);
await priya.click("#review-comment");
await priya.mouse.click(box.x + 260, box.y + 56 + 104 + 60);
await priya.waitForSelector("#draft-body");
await priya.click("[data-voice-record]");
await sleep(1600);
await priya.click("[data-voice-stop]");
await priya.waitForSelector("[data-voice-take]");
await priya.click("[data-post]");
ok("a reviewer's voice-only comment posts once the file is checked", await until(priya, () => !document.querySelector("#draft-body"), null, 60000), await priya.evaluate(() => [...document.querySelectorAll("#toast")].map((t) => t.textContent).join(" / ")));
const spoken = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].comments.find((c) => c.voice);
ok("it's kept with the review as a voice note, with no text", !!spoken && spoken.body === "" && spoken.voice.s > 1 && /^[0-9a-f]{64}$/.test(spoken.voice.h)
  && spoken.reviewer === rv.reviewers[0].id, JSON.stringify(spoken));
await priya.click("[data-cfilter]");
await priya.getByRole("option", { name: "Open", exact: true }).click();
await priya.locator("[data-open-thread^='rv:']").first().click();
ok("Priya plays her note back", await until(priya, () => !!document.querySelector("[data-voice-note]"), null, 10000));
// Anna gets it in the Reviewers tab and plays it from the project's own media.
await anna.evaluate(() => __arrange.collab().reloadReviews());
ok("the team sees the reviewer's voice note", await until(anna, () => __arrange.collab().threads().some((t) => t.review && t.voice), null, 10000));
await anna.locator(`[data-open-thread='rv:${spoken.id}']`).click();
await anna.click(`[data-voice-note] button`);
ok("Anna plays it", await until(anna, () => __arrange.collab().voiceOn(), null, 15000));
if (SHOTS) await anna.screenshot({ path: `${SHOTS}/review-voice.png` });

// A second reviewer on the same version: no new mix.
await anna.click("#share");
await anna.click("[role=dialog] [data-group=share-tab] [data-pick=review]");
await anna.waitForSelector("[role=dialog] [data-add-to='1']");
await anna.click("[role=dialog] [data-add-to='1']");
const versionLabel = await anna.textContent("[role=dialog] [data-name=review-to]");
ok("Add Reviewer picks the version sent", versionLabel.startsWith("v1 · Final Mix, sent") && (await anna.textContent("[role=dialog] [data-send]")) === "Add to v1", versionLabel);
await anna.fill("[role=dialog] [name=reviewer-name-0]", "Tom");
await anna.click("[role=dialog] [data-send]");
ok("a second reviewer joins at once, marked New (Priya isn't)", await until(anna, () => {
  const rows = [...document.querySelectorAll("[role=dialog] [data-reviewer]")];
  return !!document.querySelector("[role=dialog] [data-review-sent]") && rows.some((r) => /Tom/.test(r.textContent) && r.querySelector("[data-new]"))
    && rows.some((r) => /Priya/.test(r.textContent) && !r.querySelector("[data-new]"));
}, null, 15000), await msgText(anna));
const both = (await api("anna", `/v1/projects/${project}/reviews`)).reviews;
ok("same review, two people", both.length === 1 && both[0].reviewers.length === 2);
const tom = both[0].reviewers[1];

// Tom on a phone: the lighter layout, the mix in <audio>, no timeline.
const phone = await page(`${APP}r/${tom.token}`, { width: 390, height: 844 }, "tom");
await phone.waitForSelector("#review-phone", { timeout: 20000 });
ok("a phone gets the phone layout", await phone.evaluate(() => !document.querySelector("#canvas") && !!document.querySelector("audio") && !!document.querySelector("#review-video")));
ok("the phone shows Priya's comment and the team's reply", (await phone.textContent("#review-phone")).includes("The score swells too early here."));
await phone.click("#review-play");
ok("the mix plays", await until(phone, () => document.querySelector("audio").currentTime > 0.3, null, 15000));
await phone.click("#review-play");
ok("the phone shows Priya's voice note", await until(phone, () => !!document.querySelector("#review-phone [data-voice-note]"), null, 10000));
await phone.click("#review-comment");
await phone.click("[data-voice-record]");
await sleep(1200);
await phone.click("[data-voice-stop]");
await phone.waitForSelector("[data-voice-take]");
await phone.fill("#review-draft", "Love the ending.");
await phone.click("#review-send");
ok("a comment from the phone is saved at its time", await until(phone, () => document.querySelectorAll("[data-review-thread]").length === 3, null, 60000));
const fromPhone = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].comments.find((c) => c.body === "Love the ending.");
ok("with its voice note", fromPhone?.voice?.s > 0.8, JSON.stringify(fromPhone));
// 👍 on the message, as Telegram: double-tap a comment.
await phone.locator("[data-review-thread] p", { hasText: "The score swells too early here." }).dblclick();
ok("a double-tap gives a comment a thumbs up, on the message with who as an avatar icon", await until(phone, () => {
  const chip = document.querySelector("[data-review-like][aria-pressed=true]");
  return chip?.querySelectorAll(".faces .avatar").length === 1 && chip.textContent === "T" && !!chip.querySelector("[data-icon=thumb]");
}));
// A long press on the 👍 shows who, in words.
const chip = await phone.locator("[data-review-like][aria-pressed=true]").boundingBox();
await phone.mouse.move(chip.x + chip.width / 2, chip.y + chip.height / 2);
await phone.mouse.down();
await sleep(700);
await phone.mouse.up();
ok("a long press shows who gave it, and doesn't take it back", await until(phone, () => document.querySelector("[data-review-likers]")?.textContent === "You"
  && !!document.querySelector("[data-review-like][aria-pressed=true]")));
if (SHOTS) await phone.screenshot({ path: `${SHOTS}/review-phone.png` });

// Turn Off ends Tom's link.
await anna.click(`[role=dialog] [data-review-off='${tom.id}']`);
ok("the link switch turns Tom's link off", await until(anna, (id) => document.querySelector(`[data-review-off='${id}']`)?.textContent === "Off", tom.id));
const ended = await page(`${APP}r/${tom.token}`, undefined, "tom-ended");
ok("a link that's off says who to ask", await until(ended, () => /This review link has ended\. Ask anna/.test(document.body.textContent), null, 10000), await ended.textContent("body"));

// A song with no picture (Leo 2026-11-08, song reviews 1-3): the music page on a
// computer, the song's sections under the waveform and in the comments, and a cover.
const song = randomUUID();
const annaSong = await page(`${APP}arrange.html?project=${song}&dev_user=anna&relay=ws://localhost:${RELAY_PORT}/v1`, { width: 1680, height: 900 }, "anna-song");
await annaSong.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await annaSong.click("#demo");
await annaSong.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending).length >= 6, null, { timeout: 30000 });
// The demo song's sections: Intro, Verse, Chorus, Verse 2, Outro.
const songSections = await annaSong.evaluate(() => __arrange.model.sections().map((x) => x.name).join());
await annaSong.click("#share");
await annaSong.click("[role=dialog] [data-group=share-tab] [data-pick=review]");
await annaSong.fill("[role=dialog] [name=reviewer-name-0]", "Priya");
await annaSong.fill("[role=dialog] [name=review-label]", "Final Mix");
const [cf] = await Promise.all([annaSong.waitForEvent("filechooser"), annaSong.click("[role=dialog] [data-cover-choose]")]);
await cf.setFiles(COVER);
ok("the picked cover shows in the Review tab", await until(annaSong, () => document.querySelector("[role=dialog] [data-cover-thumb]")?.naturalWidth > 0));
if (SHOTS) await annaSong.locator("[role=dialog]").screenshot({ path: `${SHOTS}/review-cover.png` });
await annaSong.click("[role=dialog] [data-send]");
ok("the song is sent", await until(annaSong, () => !!document.querySelector("[role=dialog] [data-review-sent]"), null, 180000), await msgText(annaSong));
const srv = (await api("anna", `/v1/projects/${song}/reviews`)).reviews[0];
ok("the song's review has its sections and a cover, no picture", srv.cover === true && srv.picture === null
  && srv.info.sections?.map((x) => x.name).join() === songSections && srv.info.sections.length >= 4, JSON.stringify({ cover: srv.cover, sections: srv.info.sections }));
const songCode = srv.reviewers[0].code;
const cov = await fetch(`${API}/v1/review/${songCode}/cover`);
ok("the reviewer's link reads the cover (a square JPEG)", cov.ok && cov.headers.get("content-type") === "image/jpeg");
ok("someone else's cover isn't readable without the project", (await fetch(`${API}/v1/projects/${song}/reviews/${srv.id}/cover`)).status >= 400);
let songCard = null;
for (let i = 0; i < 40 && !songCard?.ok; i++) { songCard = await fetch(`${API}/v1/review/${songCode}/card.png`); if (!songCard.ok) await sleep(250); }
ok("the song's card is drawn", songCard?.ok);
if (SHOTS && songCard?.ok) writeFileSync(`${SHOTS}/review-card-cover.png`, Buffer.from(await songCard.arrayBuffer()));
await annaSong.keyboard.press("Escape");

const songSlug = (await api("anna", `/v1/projects/${song}`)).name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") || "song";
const priyaSong = await page(`${APP}r/${songSlug}-v1/${songCode}`, { width: 1440, height: 860 }, "priya-song");
await priyaSong.waitForSelector("#review-song", { timeout: 20000 });
ok("a song with no picture gets the music page on a computer", await priyaSong.evaluate(() => !document.querySelector("#canvas") && !!document.querySelector("audio") && !document.querySelector("#review-video")));
ok("with the cover", await until(priyaSong, () => document.querySelector("#review-cover")?.naturalWidth > 0));
ok("and the sections under the waveform", await priyaSong.locator("#review-sections [data-section]").count() === srv.info.sections.length);
await priyaSong.keyboard.press(" ");
ok("Space plays", await until(priyaSong, () => document.querySelector("audio").currentTime > 0.3 && !document.querySelector("audio").paused, null, 15000));
await priyaSong.keyboard.press(" ");
ok("Space stops", await until(priyaSong, () => document.querySelector("audio").paused));
const chorus = srv.info.sections[2];
await priyaSong.evaluate((t) => { document.querySelector("audio").currentTime = t; }, chorus.s + 0.4);
ok("the toolbar names the section playing", await until(priyaSong, (n) => document.querySelector("#review-section")?.textContent === n, chorus.name), chorus.name);
await priyaSong.keyboard.press("c");
await priyaSong.fill("#review-draft", "Vocal a bit buried under the keys.");
await priyaSong.keyboard.press("Meta+Enter");
ok("a comment from the music page says its section", await until(priyaSong, (n) => (document.querySelector("#review-comments [data-review-thread]")?.textContent ?? "").includes(`· ${n}`), chorus.name, 30000));
if (SHOTS) await priyaSong.screenshot({ path: `${SHOTS}/review-song.png` });
const songPhone = await page(`${APP}r/${songSlug}-v1/${songCode}`, { width: 390, height: 844 }, "priya-song-phone");
await songPhone.waitForSelector("#review-phone", { timeout: 20000 });
ok("on a phone: the cover and the sections too", await until(songPhone, () => document.querySelector("#review-cover")?.naturalWidth > 0)
  && await songPhone.locator("#review-sections [data-section]").count() === srv.info.sections.length);
if (SHOTS) await songPhone.screenshot({ path: `${SHOTS}/review-song-phone.png` });
// Anna's Comments panel names the section too.
await annaSong.reload();
await annaSong.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await annaSong.click("#comments-toggle");
await annaSong.waitForFunction(() => window.__arrange.collab()?.reviews.length > 0, null, { timeout: 10000 });
await annaSong.click("[data-cfilter]");
await annaSong.getByRole("option", { name: "Reviewers", exact: true }).click({ timeout: 10000 });
ok("the team's panel names the section", await until(annaSong, (n) => [...document.querySelectorAll("[data-open-thread^='rv:']")].some((x) => x.textContent.includes(`Review v1 · ${n}`)), chorus.name, 30000));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

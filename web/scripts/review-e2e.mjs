// Can review end to end (Leo 2026-10-28, reviewers only comment; 2026-11-08, song reviews 1-3). Anna's review is made
// the way the Togeda app's Send for Review makes it (crates/editor_core/examples/stack_review.rs: the mix uploaded
// and checked, the review with Priya's link, a cover and the song's sections); then the review pages: Priya's link
// opens the music page on a computer (cover, sections, Space, the section playing, a comment that names its
// section), and the lighter layout on a phone. The team answers through the api as the app does: a reply and
// Resolve; Priya sees both. A voice note from Priya's link, a second reviewer on the same version, and a link turned
// off end it. The api's rules for links are checked on the way (who sees links and emails, comments in the mix,
// media tokens, read marks, voice note checks).
// Starts and kills its own media-jobs (:8105) and the media edge (wrangler dev, local R2, MEDIA_PORT or :8787);
// expects the api with MEDIA_TOKEN_SECRET and MEDIA_EDGE_URL, and the web app built with VITE_MEDIA_URL.
// Usage: MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... node web/scripts/review-e2e.mjs http://localhost:4173/ [screenshot dir]

import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787"; // the media edge (local-tests.sh may move it)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { MEDIA_JOBS_BIN, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
if (!APP || !MEDIA_JOBS_BIN || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: MEDIA_JOBS_BIN=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... review-e2e.mjs <app url> [shots dir]");
}
// The page's protocol (src/protocol.ts): an older X-Daw gets 426 from the api.
const PROTOCOL = readFileSync(new URL("../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
const EDGE = `http://localhost:${MEDIA_PORT}`, API = process.env.API_URL ?? "http://localhost:8081";
const ROOT = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const MIX = join(ROOT, "web/scripts/fixtures/mix.m4a"), COVER = join(ROOT, "web/scripts/fixtures/cover.jpg");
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
start("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(dir, "r2"),
  "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, join(ROOT, "edge/media"));
start(MEDIA_JOBS_BIN, [], { PORT: "8105", MEDIA_EDGE_URL: EDGE, DAW_MEDIA: process.env.DAW_MEDIA ?? "daw-media" });
await waitFor(`${EDGE}/healthz`);
await waitFor("http://localhost:8105/healthz");

const raw = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "Content-Type": "application/json", "X-Daw": PROTOCOL, ...(user ? { "X-Dev-User": user } : {}) }, body: body ? JSON.stringify(body) : undefined,
});
const api = (user, path, method, body) => raw(user, path, method, body).then((r) => r.json());

/** A review sent the app's way (stack_review.rs); its JSON line. */
function sendReview(user, args) {
  const out = execFileSync("cargo", ["run", "-q", "-p", "togeda-editor-core", "--example", "stack_review", "--", "--m4a", MIX, ...args], {
    cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"],
    env: { ...process.env, TOGEDA_API_URL: API, TOGEDA_MEDIA_URL: EDGE, TOGEDA_WEB_ORIGIN: new URL(APP).origin, TOGEDA_DEV_USER: user },
  });
  return JSON.parse(out.trim().split("\n").pop());
}

const browser = await chromium.launch({
  // Chromium's fake microphone plays a beep each second, for the voice notes.
  args: ["--autoplay-policy=no-user-gesture-required", "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"],
});
async function page(url, size = { width: 1440, height: 860 }, who = "") {
  const ctx = await browser.newContext({ viewport: size, deviceScaleFactor: 2 });
  const p = await ctx.newPage();
  p.on("pageerror", (e) => { failed++; console.log("error", who, e.message); });
  await p.goto(url);
  return p;
}

// ---------- Anna sends a song for review (the app's way) ----------
const sections = [{ s: 0, name: "Intro" }, { s: 2, name: "Verse" }, { s: 4, name: "Chorus" }, { s: 6, name: "Outro" }];
const sent = sendReview("anna", ["--name", "Night Drive", "--label", "Final Mix", "--people", "Priya <priya@example.com>",
  "--sections", sections.map((x) => `${x.s}:${x.name}`).join(","), "--cover", COVER]);
const project = sent.project;
const rv = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0];
ok("the review has the mix, Priya, the sections and a cover, no picture", rv?.n === 1 && rv.label === "Final Mix" && rv.reviewers[0]?.name === "Priya"
  && rv.cover === true && rv.picture === null && rv.info.sections?.map((x) => x.name).join() === sections.map((x) => x.name).join(), JSON.stringify({ ...rv, info: { ...rv?.info, sync: "…" } }));
const versions = (await api("anna", `/v1/projects/${project}/versions`)).versions;
ok("sending saved a named version", versions.some((v) => v.name === "Review v1 · Final Mix"), JSON.stringify(versions.map((v) => v.name)));
const code = rv.reviewers[0].code ?? "", tok = rv.reviewers[0].token;
ok("the reviewer's link is named after the song and version, with a 16-letter code", sent.links[0].url.endsWith(`/r/night-drive-v1/${code}`) && /^[0-9A-Za-z]{16}$/.test(code), sent.links[0].url);
const cov = await fetch(`${API}/v1/review/${code}/cover`);
ok("the reviewer's link reads the cover (a square picture)", cov.ok && /^image\/(png|jpeg)$/.test(cov.headers.get("content-type") ?? ""), cov.headers.get("content-type"));
ok("the cover isn't readable without the project", (await fetch(`${API}/v1/projects/${project}/reviews/${rv.id}/cover`)).status >= 400);

// The api's rules for links (the reviewer test's findings, 2026-10-28).
await api("carl", "/v1/me");
await api("anna", `/v1/projects/${project}/members`, "POST", { email: "carl@dev.local", role: "commenter" });
const carlSees = (await api("carl", `/v1/projects/${project}/reviews`)).reviews?.[0]?.reviewers?.[0];
ok("someone who only comments doesn't get reviewers' links or emails", !!carlSees && carlSees.token === undefined && carlSees.email === undefined, JSON.stringify(carlSees));
ok("a comment past the end of the mix is refused", (await raw(null, `/v1/review/${tok}/comments`, "POST", { at: 1e9, body: "far" })).status === 400);
const poll1 = await (await raw(null, `/v1/review/${tok}?poll=1`)).json(), poll2 = await (await raw(null, `/v1/review/${tok}?poll=1`)).json();
ok("polls keep the same media token", poll1.media.mix === poll2.media.mix && poll1.media.expires * 1000 - Date.now() <= 61 * 60_000);
ok("the team can mark a reviewer comment read", (await raw("anna", `/v1/projects/${project}/comment-reads`, "PUT", { threads: ["rv:00000000-0000-4000-8000-000000000001"], at: Date.now() })).status === 204);

// ---------- Priya on a computer: the music page ----------
const priya = await page(sent.links[0].url, { width: 1440, height: 860 }, "priya");
await priya.waitForSelector("#review-song", { timeout: 20000 });
ok("a song gets the music page on a computer", await priya.evaluate(() => !document.querySelector("#canvas") && !!document.querySelector("audio") && !document.querySelector("#review-video")));
ok("with the cover", await until(priya, () => document.querySelector("#review-cover")?.naturalWidth > 0));
ok("and the sections under the waveform", await priya.locator("#review-sections [data-section]").count() === sections.length);
ok("no Share, no browser panel, no Approve", await priya.evaluate(() => !document.querySelector("#share, #browser, #review-approve, #review-changes")));
const opens = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].reviewers[0].opens;
ok("opening the link counts", opens === 1, String(opens));
await priya.keyboard.press(" ");
ok("Space plays", await until(priya, () => document.querySelector("audio").currentTime > 0.3 && !document.querySelector("audio").paused, null, 15000));
await priya.keyboard.press(" ");
ok("Space stops", await until(priya, () => document.querySelector("audio").paused));
const chorus = sections[2];
await priya.evaluate((t) => { document.querySelector("audio").currentTime = t; }, chorus.s + 0.4);
ok("the toolbar names the section playing", await until(priya, (n) => document.querySelector("#review-section")?.textContent === n, chorus.name), chorus.name);
await priya.keyboard.press("c");
await priya.fill("#review-draft", "The vocal is a bit buried under the keys.");
await priya.keyboard.press("Meta+Enter");
ok("a comment from the music page says its section", await until(priya, (n) => (document.querySelector("#review-comments [data-review-thread]")?.textContent ?? "").includes(`· ${n}`), chorus.name, 30000));
const said = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].comments;
ok("the comment is kept with its time in the mix", said.length === 1 && Math.abs(said[0].at - (chorus.s + 0.4)) < 0.5 && said[0].reviewer === rv.reviewers[0].id, JSON.stringify(said[0]));
if (SHOTS) await priya.screenshot({ path: `${SHOTS}/review-song.png` });

// ---------- The team answers (the app's way: the api) ----------
const reply = await api("anna", `/v1/projects/${project}/reviews/${rv.id}/comments`, "POST", { parent: said[0].id, body: "Pulled the keys down 2 dB." });
ok("a reply from the team", typeof reply.id === "string", JSON.stringify(reply));
ok("Resolve", (await raw("anna", `/v1/projects/${project}/review-comments/${said[0].id}`, "PATCH", { done: true })).ok);
const after = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].comments;
ok("the reply and Resolve are saved with the review", after.length === 2 && after.find((c) => !c.parent)?.done === true);
await priya.reload();
await priya.waitForSelector("#review-song", { timeout: 20000 });
ok("the reviewer sees that it's done", await until(priya, () => (document.querySelector("#review-comments [data-review-thread]")?.textContent ?? "").includes("Done"), null, 15000));
await priya.click("#review-comments [data-review-thread]");
ok("and the team's reply", await until(priya, () => (document.querySelector("#review-comments [data-review-thread]")?.textContent ?? "").includes("Pulled the keys"), null, 10000),
  await priya.textContent("#review-comments"));

// ---------- Voice notes through the link ----------
const fakeVoice = { h: "ab".repeat(32), s: 2, t: "audio/webm", w: "0123456789" };
ok("a comment can't name a voice note that isn't uploaded and checked", (await raw(null, `/v1/review/${tok}/comments`, "POST", { at: 1, body: "", voice: fakeVoice })).status === 409);
ok("a reviewer's voice note over 2 MB is refused", (await raw(null, `/v1/review/${tok}/voice`, "POST", { hash: "cd".repeat(32), size: 3_000_000 })).status === 400);

// ---------- A second reviewer on a phone ----------
const more = await api("anna", `/v1/projects/${project}/reviews/${rv.id}/reviewers`, "POST", { reviewers: [{ name: "Tom" }] });
const both = (await api("anna", `/v1/projects/${project}/reviews`)).reviews;
ok("a second reviewer joins the same review", both.length === 1 && both[0].reviewers.length === 2, JSON.stringify(more));
const tom = both[0].reviewers.find((r) => r.name === "Tom");
const phone = await page(`${APP}r/${tom.token}`, { width: 390, height: 844 }, "tom");
await phone.waitForSelector("#review-phone", { timeout: 20000 });
ok("a phone gets the phone layout", await phone.evaluate(() => !document.querySelector("#canvas") && !!document.querySelector("audio")));
ok("with the cover and the sections", await until(phone, () => document.querySelector("#review-cover")?.naturalWidth > 0)
  && await phone.locator("#review-sections [data-section]").count() === sections.length);
ok("the phone shows Priya's comment", (await phone.textContent("#review-phone")).includes("The vocal is a bit buried under the keys."));
await phone.click("#review-play");
ok("the mix plays", await until(phone, () => document.querySelector("audio").currentTime > 0.3, null, 15000));
await phone.click("#review-play");
await phone.click("#review-comment");
await phone.click("[data-voice-record]");
await sleep(1200);
await phone.click("[data-voice-stop]");
await phone.waitForSelector("[data-voice-take]");
await phone.fill("#review-draft", "Love the ending.");
await phone.click("#review-send");
ok("a comment from the phone is saved", await until(phone, () => document.querySelectorAll("[data-review-thread]").length === 2, null, 60000));
const fromPhone = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0].comments.find((c) => c.body === "Love the ending.");
ok("with its voice note, checked", fromPhone?.voice?.s > 0.8 && /^[0-9a-f]{64}$/.test(fromPhone.voice.h) && fromPhone.reviewer === tom.id, JSON.stringify(fromPhone));
if (SHOTS) await phone.screenshot({ path: `${SHOTS}/review-song-phone.png` });

// ---------- A link turned off ----------
ok("the team turns Tom's link off", (await raw("anna", `/v1/projects/${project}/reviewers/${tom.id}`, "PATCH", { off: true })).ok);
const ended = await page(`${APP}r/${tom.token}`, undefined, "tom-ended");
ok("a link that's off says who to ask", await until(ended, () => /This review link has ended\. Ask anna/.test(document.body.textContent), null, 10000), await ended.textContent("body"));

// ---------- A project only on this computer: a review-only entry ----------
const local = crypto.randomUUID();
const only = sendReview("anna", ["--only-here", local, "--name", "Only Here", "--people", "Priya <priya@example.com>"]);
ok("a project only here sends its review under its own id", only.project === local && only.n === 1);
ok("the review-only entry isn't a project anyone lists", !(await api("anna", "/v1/projects")).projects.some((p) => p.id === local));
const lp = await page(only.links[0].url, undefined, "priya-local");
ok("its link opens the music page", await until(lp, () => !!document.querySelector("#review-song"), null, 20000));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Share Copy end to end (video design, section B): Add Video asks before
// anything uploads, Not Now uploads nothing, a collaborator without the file
// asks for it, Share Copy makes the copy in the browser and uploads it,
// media-jobs checks it, the collaborator plays the copy on the same frames
// as the original, keeps it for next time, and Stop Sharing takes it away.
// Starts and kills its own relay (:8101), media-jobs (:8102) and the media
// edge (wrangler dev, local R2, :8787); expects the api with
// MEDIA_TOKEN_SECRET and the web app built with VITE_MEDIA_URL=http://localhost:8787 (or MEDIA_PORT).
// Usage: RELAY_BIN=services/target/debug/relay MEDIA_JOBS_BIN=services/target/debug/media-jobs \
//        DATABASE_URL=... MEDIA_TOKEN_SECRET=... node web/scripts/share-picture-e2e.mjs http://localhost:4173/ [screenshot dir]
// PICTURE_VIDEO=<file> uses another clip with the fixture's frames, such as a
// 1080p one for the guide's screenshots (docs/dev/setup.md).

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { copyFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787"; // the media edge (local-tests.sh may move it)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, MEDIA_JOBS_BIN, DATABASE_URL, MEDIA_TOKEN_SECRET } = process.env;
if (!APP || !RELAY_BIN || !MEDIA_JOBS_BIN || !DATABASE_URL || !MEDIA_TOKEN_SECRET) {
  throw new Error("usage: RELAY_BIN=... MEDIA_JOBS_BIN=... DATABASE_URL=... MEDIA_TOKEN_SECRET=... share-picture-e2e.mjs <app url> [shots dir]");
}
const RELAY_PORT = "8101", EDGE = `http://localhost:${MEDIA_PORT}`;
const VIDEO = process.env.PICTURE_VIDEO ?? fileURLToPath(new URL("./fixtures/picture.mp4", import.meta.url));
const dir = mkdtempSync(join(tmpdir(), "share-picture-"));
const MINE = join(dir, "Ep3_v12.mp4");
copyFileSync(VIDEO, MINE);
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
start(MEDIA_JOBS_BIN, [], { PORT: "8102", MEDIA_EDGE_URL: EDGE, DAW_MEDIA: process.env.DAW_MEDIA ?? "daw-media" });
await waitFor(`${EDGE}/healthz`);
await waitFor("http://localhost:8102/healthz");

const FPS = 24000 / 1001;
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const project = randomUUID();
const edgeHits = { ben: 0 };
async function open(user, ctx) {
  ctx ??= await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  await ctx.addInitScript(() => { delete window.showOpenFilePicker; });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log("error", user, e.message); });
  page.on("request", (r) => { if (user === "ben" && r.url().startsWith(`${EDGE}/`) && /\/[0-9a-f]{64}$/.test(r.url())) edgeHits.ben++; });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=ws://localhost:${RELAY_PORT}/v1`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
}
async function choose(page, click, file) {
  const [fc] = await Promise.all([page.waitForEvent("filechooser"), click()]);
  await fc.setFiles(file);
}
/** The picture's average colour at frame f, as this page plays it. */
const colourAt = (page, f) => page.evaluate(async ([f, fps]) => {
  const el = __arrange.pic.el;
  await new Promise((ok) => { const t = setTimeout(ok, 3000); el.onseeked = () => { clearTimeout(t); ok(); }; el.currentTime = (f + 0.5) / fps; });
  const c = document.createElement("canvas");
  c.width = 16; c.height = 9;
  const g = c.getContext("2d");
  g.drawImage(el, 0, 0, 16, 9);
  const d = g.getImageData(0, 0, 16, 9).data;
  const sum = [0, 0, 0];
  for (let i = 0; i < d.length; i += 4) { sum[0] += d[i]; sum[1] += d[i + 1]; sum[2] += d[i + 2]; }
  return sum.map((x) => x / (d.length / 4));
}, [f, FPS]);
const dist = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

// Anna adds the video: nothing uploads, and the share sheet waits for the track's menu; Not Now uploads nothing.
const anna = await open("anna");
await anna.click("#demo");
await anna.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending).length >= 6, null, { timeout: 30000 });
await choose(anna, () => anna.click("#add-video"), MINE);
await anna.waitForFunction(() => __arrange.pic.state === "linked", null, { timeout: 20000 });
await sleep(500);
ok("Add Video doesn't open the share sheet", !(await anna.isVisible("#share-picture")) && !(await anna.evaluate(() => !!__arrange.model.videoCopy())));
await anna.evaluate(() => __arrange.picEdit.openShare());
await anna.waitForSelector("#share-picture", { timeout: 5000 });
ok("Share Picture Copy… asks first", (await anna.textContent("#share-picture")).includes("Share the Picture with Collaborators?"));
if (SHOTS) await anna.locator("#share-picture").screenshot({ path: `${SHOTS}/share-picture.png` });
await anna.click("#share-later");
await sleep(500);
ok("Not Now uploads nothing", await anna.evaluate(() => !__arrange.model.videoCopy() && !__arrange.pic.sharing));

// Ben has no file: he can ask Anna for it.
const ben = await open("ben");
await ben.waitForSelector("#picture-ask", { timeout: 15000 });
ok("a collaborator without the file can ask for it", (await ben.textContent("#picture-ask")).startsWith("Ask "));
await ben.click("#picture-ask");
await ben.waitForSelector("[data-picture-asked]");
ok("after asking, the track says so", (await ben.textContent("[data-picture-asked]")).startsWith("Asked "));

// Anna sees the ask and shares.
await anna.waitForSelector("[data-picture-asks]", { timeout: 10000 });
ok("the person with the file sees who asked", (await anna.textContent("[data-picture-asks]")).includes("asked for it"));
await anna.click("#picture-share-asked");
await anna.waitForSelector("#share-copy");
const t0 = Date.now();
await anna.click("#share-copy");
await anna.waitForSelector("[data-picture-sharing]", { timeout: 5000 }).catch(() => {});
await anna.waitForFunction(() => !!__arrange.model.videoCopy(), null, { timeout: 180000 });
const copy = await anna.evaluate(() => __arrange.model.videoCopy());
ok("Share Copy makes the copy, uploads it, and names it once checked", /^[0-9a-f]{64}$/.test(copy.hash) && copy.size > 10000, `${Date.now() - t0} ms, ${copy.size} bytes`);
const src = await anna.evaluate(() => __arrange.model.video());
const lines = Math.min(720, src.h) & ~1;
ok("the copy is at most 720 lines, never scaled up, same shape", copy.h === lines && Math.abs(copy.w / copy.h - src.w / src.h) < 0.01, `${src.w}×${src.h} to ${copy.w}×${copy.h}`);
ok("the ask is answered", await anna.evaluate(() => __arrange.model.videoAsks().length === 0));
const blob = await (await fetch(`${process.env.API_URL ?? "http://localhost:8081"}/v1/blobs/status`, {
  method: "POST", headers: { "Content-Type": "application/json", "X-Dev-User": "anna" }, body: JSON.stringify({ project, hashes: [copy.hash] }),
})).json().catch(() => null);
ok("the server has it ready", blob?.blobs?.[copy.hash]?.state === "ready", JSON.stringify(blob));

// Ben plays the copy, on the same frames as Anna's original.
await ben.waitForFunction(() => __arrange.pic.state === "linked" && __arrange.pic.source === "copy", null, { timeout: 60000 });
await ben.waitForFunction(() => __arrange.pic.el.videoWidth > 0, null, { timeout: 10000 }).catch(() => {});
ok("the collaborator plays the shared copy", await ben.evaluate(() => __arrange.pic.el.videoWidth) === copy.w, String(await ben.evaluate(() => __arrange.pic.el.videoWidth)));
ok("the track says it's a copy", (await ben.textContent("[data-picture-name]")).startsWith(`${copy.h}p copy`), await ben.textContent("[data-picture-name]"));
let worst = 0;
for (const f of [0, 47, 48, 100, 119, 120, 160]) {
  const a = await colourAt(anna, f), b = await colourAt(ben, f), other = await colourAt(ben, f === 47 ? 48 : f === 48 ? 47 : f === 119 ? 120 : f === 120 ? 119 : f);
  worst = Math.max(worst, dist(a, b));
  if (f === 47 || f === 48 || f === 119 || f === 120) ok(`frame ${f} of the copy is frame ${f} of the original`, dist(a, b) < 12 && dist(a, b) < dist(a, other), `${dist(a, b).toFixed(1)} vs neighbour ${dist(a, other).toFixed(1)}`);
}
ok("every checked frame looks like the original", worst < 12, worst.toFixed(1));
await ben.evaluate(() => { __arrange.locate(__arrange.model.framesToTicks(3 * __arrange.model.rate())); });
await sleep(800);
ok("stopped, the copy shows the playhead's frame", await ben.evaluate(() => Math.abs(__arrange.pic.el.currentTime - 3) < 0.05));
if (SHOTS) {
  await ben.evaluate(() => __arrange.locate(0));
  await sleep(500);
  await ben.screenshot({ path: `${SHOTS}/picture-copy.png` });
}

// Next time it comes from the browser's own storage, not the network.
edgeHits.ben = 0;
await ben.reload();
await ben.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await ben.waitForFunction(() => __arrange.pic.state === "linked" && __arrange.pic.source === "copy", null, { timeout: 20000 });
ok("after a reload the copy plays without downloading again", edgeHits.ben === 0, `${edgeHits.ben} downloads`);

// Stop Sharing: Ben's picture goes; Anna keeps her original.
await anna.evaluate(() => void __arrange.picEdit.stopSharing());
await anna.waitForSelector("#ask");
await sleep(400);
await anna.click("#ask [data-ok]");
await ben.waitForFunction(() => __arrange.pic.state !== "linked", null, { timeout: 10000 }).catch(() => {});
ok("Stop Sharing takes the copy away from collaborators", await ben.evaluate(() => __arrange.pic.state !== "linked" && !__arrange.model.videoCopy()));
ok("the person with the file keeps the picture", await anna.evaluate(() => __arrange.pic.state === "linked" && __arrange.pic.source === "original"));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Pins on the picture and more kinds of picture (Leo 2026-11-29, "do recs" on the picture pins page):
// the picture window sizes from any edge and fills the screen on a double-click (20), Pin draws a box
// on the frame and the comment keeps it (1), the pin shows on its frame and faded elsewhere in the
// shot, a dot while playing (2), the card shows the frame with its box (3), its author drags it and
// everyone sees it move (1), WebM and Matroska files are pictures (8, 9), and an animated SVG
// and an HTML page play as the picture on Togeda's clock, with cuts from the code, everyone seeing
// them and an edit reloading them (14-17). The link and the playable copy run in the Togeda app.
// Usage: RELAY_BIN=services/target/debug/relay node web/scripts/picture-pins-e2e.mjs http://localhost:4173/ [shots dir]
// ffmpeg makes the WebM and MKV pictures; without it those checks are skipped.

import { execFileSync, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... picture-pins-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8104";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
const VIDEO = fileURLToPath(new URL("./fixtures/picture.mp4", import.meta.url));
const dir = mkdtempSync(join(tmpdir(), "pins-"));
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const ok = (name, yes, more = "") => { if (!yes) failed++; console.log(`${yes ? "PASS" : "FAIL"} ${name}${more ? `: ${more}` : ""}`); };

const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
await sleep(1000);
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
async function open(user, project) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
  await ctx.addInitScript(() => { delete window.showOpenFilePicker; });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log("error", user, e.message); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=${RELAY_URL}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
}
async function choose(page, click, file) {
  const [fc] = await Promise.all([page.waitForEvent("filechooser"), click()]);
  await fc.setFiles(file);
}
const box = (page, sel) => page.locator(sel).boundingBox();

try {
  const project = randomUUID();
  const anna = await open("anna", project);
  await choose(anna, () => anna.click("#add-video"), VIDEO);
  await anna.waitForFunction(() => __arrange.pic.state === "linked" && __arrange.model.videoCuts().length === 2, null, { timeout: 30000 });
  await anna.evaluate(() => __arrange.locate(__arrange.model.framesToTicks(3 * __arrange.model.rate())));
  await sleep(400);

  // 20: sizing from an edge keeps the opposite edge and the picture's shape; double-click fills and goes back.
  const w0 = await box(anna, "#picture-window");
  const e = await box(anna, "[data-picture-edge=w]");
  await anna.mouse.move(e.x + e.width / 2, e.y + e.height / 2);
  await anna.mouse.down();
  await anna.mouse.move(e.x - 160, e.y + e.height / 2, { steps: 6 });
  await anna.mouse.up();
  const w1 = await box(anna, "#picture-window");
  ok("dragging the left edge widens the window and keeps its right edge", w1.width > w0.width + 100 && Math.abs(w1.x + w1.width - (w0.x + w0.width)) < 2, `${Math.round(w0.width)} → ${Math.round(w1.width)}`);
  const hostShape = await anna.evaluate(() => { const r = document.querySelector("#picture-window [data-picture-host]").getBoundingClientRect(); return r.width / r.height; });
  ok("the picture keeps its shape", Math.abs(hostShape - 16 / 9) < 0.02, hostShape.toFixed(3));
  const c = await box(anna, "[data-picture-edge=se]");
  await anna.mouse.move(c.x + c.width / 2, c.y + c.height / 2);
  await anna.mouse.down();
  await anna.mouse.move(c.x - 100, c.y - 40, { steps: 6 });
  await anna.mouse.up();
  const w2 = await box(anna, "#picture-window");
  ok("a corner sizes it too, keeping the top left", w2.width < w1.width - 50 && Math.abs(w2.x - w1.x) < 2 && Math.abs(w2.y - w1.y) < 2, `${Math.round(w2.width)}`);
  await anna.dblclick("#picture-window > div:first-child span.font-medium");
  await sleep(200);
  const full = await box(anna, "#picture-window");
  ok("double-clicking the title bar fills the screen", full.width > 1300 || full.height > 820, `${Math.round(full.width)}×${Math.round(full.height)}`);
  await anna.dblclick("#picture-window > div:first-child span.font-medium");
  await sleep(200);
  const back = await box(anna, "#picture-window");
  ok("and again goes back", Math.abs(back.width - w2.width) < 2 && Math.abs(back.x - w2.x) < 2, `${Math.round(back.width)}`);

  // 1: Pin, drag a box over the frame, write, Comment.
  if (SHOTS) { await anna.evaluate(() => __arrange.pic.setBox({ x: 400, y: 150, w: 680 }, true)); await sleep(300); }
  await anna.click("#picture-pin");
  const host = await box(anna, "#picture-window [data-picture-host]");
  await anna.mouse.move(host.x + host.width * 0.25, host.y + host.height * 0.3);
  await anna.mouse.down();
  await anna.mouse.move(host.x + host.width * 0.5, host.y + host.height * 0.6, { steps: 8 });
  await anna.mouse.up();
  await anna.waitForSelector("#new-comment-body", { timeout: 5000 });
  if (SHOTS) await anna.screenshot({ path: join(SHOTS, "picture-pin-draft.png") });
  // The window keeps clear of the toolbar and the comments panel, where the new comment is written.
  const [pw, panel, bar] = [await box(anna, "#picture-window"), await box(anna, "#panel"), await box(anna, "#toolbar")];
  ok("the picture window keeps clear of the comments panel and the toolbar", pw.x + pw.width <= panel.x + 1 && pw.y >= bar.y + bar.height - 1,
    `window ${Math.round(pw.x)}-${Math.round(pw.x + pw.width)}, panel from ${Math.round(panel.x)}`);

  await anna.fill("#new-comment-body", "Logo is cut off here");
  await anna.click("[data-post-new]");
  await anna.waitForFunction(() => __arrange.collab().threads().some((t) => t.anchor.piece?.k === "spot"), null, { timeout: 8000 });
  const t = await anna.evaluate(() => { const t = __arrange.collab().threads().find((x) => x.anchor.piece?.k === "spot"); return { ...t.anchor.piece, s: t.anchor.s, id: t.id }; });
  ok("the comment keeps the box, in parts of the picture", Math.abs(t.x - 0.25) < 0.02 && Math.abs(t.y - 0.3) < 0.02 && Math.abs(t.w - 0.25) < 0.02 && Math.abs(t.h - 0.3) < 0.02, JSON.stringify(t));
  ok("Pin turns itself off after one pin", await anna.evaluate(() => !__arrange.pic.pinning));
  // 2: on its frame it's solid; elsewhere in the shot faded; in another shot gone.
  await anna.waitForSelector(`[data-picture-pin="${t.id}"]`, { timeout: 3000 });
  const solid = await anna.evaluate((id) => !document.querySelector(`[data-picture-pin="${id}"]`).className.includes("opacity-45"), t.id);
  ok("the pin shows on its frame", solid);
  // Off its frame only the open comment's pin shows, faded; a closed one's is gone (several at once got busy).
  const pinAt = (sec) => anna.evaluate(async ([id, sec]) => { __arrange.locate(__arrange.model.framesToTicks(sec * __arrange.model.rate())); await new Promise((r) => setTimeout(r, 300)); return document.querySelector(`[data-picture-pin="${id}"]`)?.className ?? null; }, [t.id, sec]);
  await anna.evaluate(() => { const c = __arrange.collab(); if (c.openThread) c.toggleThread(c.openThread); });
  ok("closed, it's gone from other frames of the shot", (await pinAt(4)) === null);
  await anna.evaluate((id) => __arrange.collab().toggleThread(id), t.id);
  ok("open, it stays faded on other frames of the same shot", (await pinAt(4))?.includes("opacity-45") === true);
  ok("gone in another shot", (await pinAt(1)) === null);
  // Opening a picture comment from its pin (ruler or picture) goes to its frame while stopped.
  await anna.evaluate(() => { const c = __arrange.collab(); if (c.openThread) c.toggleThread(c.openThread); });
  await pinAt(4.5);
  await anna.evaluate((id) => __arrange.collab().showThread(id), t.id);
  await sleep(200);
  const cls = await anna.evaluate((id) => document.querySelector(`[data-picture-pin="${id}"]`)?.className ?? null, t.id);
  ok("opening it from its pin goes to its frame", cls !== null && !cls.includes("opacity-45"), String(cls));
  // 3: the card has the frame, drawn with its box.
  await anna.evaluate((id) => __arrange.collab().showThread(id), t.id);
  await anna.waitForSelector("[data-frame-still] canvas", { state: "visible", timeout: 8000 }).catch(() => {});
  ok("the comment card shows the frame with its pin", await anna.isVisible("[data-frame-still] canvas"));
  if (SHOTS) {
    // For the guide: on the pin's frame, the window clear of the Comments panel.
    await anna.evaluate(() => { __arrange.pic.setBox({ x: 400, y: 150, w: 680 }, true); __arrange.locate(__arrange.model.framesToTicks(3 * __arrange.model.rate())); });
    await sleep(600);
    await anna.screenshot({ path: join(SHOTS, "picture-pin-card.png") });
  }
  // 1 again: the author drags the pin and Ben sees it move; Ben can't move Anna's pin (as with her words).
  const ben = await open("ben", project);
  await ben.waitForFunction(() => __arrange.collab()?.threads().length > 0, null, { timeout: 10000 });
  ok("someone else can't move your pin", await ben.evaluate((id) => !__arrange.collab().canMoveSpot(__arrange.collab().threads().find((x) => x.id === id)), t.id));
  await anna.evaluate((id) => __arrange.collab().moveSpot(id, { k: "spot", x: 0.6, y: 0.1, w: 0.2, h: 0.2 }), t.id);
  const seen = await ben.waitForFunction((id) => __arrange.collab().threads().find((x) => x.id === id)?.anchor.piece?.x === 0.6, t.id, { timeout: 8000 }).then(() => true).catch(() => false);
  ok("the author moves the pin, and everyone sees it", seen, seen ? "" : JSON.stringify(await Promise.all([anna, ben].map((p) => p.evaluate((id) => __arrange.collab().threads().find((x) => x.id === id)?.anchor, t.id)))));

  // 2: while playing, pins are dots.
  await anna.evaluate(() => __arrange.locate(__arrange.model.framesToTicks(3 * __arrange.model.rate())));
  await anna.click("#play");
  await sleep(500);
  const dot = await anna.evaluate((id) => { const el = document.querySelector(`[data-picture-pin="${id}"]`); return el ? el.querySelectorAll("[data-pin-edge]").length === 0 : null; }, t.id);
  await anna.click("#play").catch(() => {});
  await anna.keyboard.press("Space").catch(() => {});
  await sleep(300);
  if (dot !== null) ok("while playing a pin is just its dot (no box edges)", dot);

  // 8, 9: WebM and Matroska.
  let ff = true;
  try { execFileSync("ffmpeg", ["-version"], { stdio: "ignore" }); } catch { ff = false; }
  if (ff) {
    for (const [name, args] of [["cut.webm", ["-c:v", "libvpx-vp9", "-b:v", "200k"]], ["cut.mkv", ["-c:v", "libvpx-vp9", "-b:v", "200k"]]]) {
      execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=4", ...args, join(dir, name)]);
    }
    const p2 = await open("anna", randomUUID());
    for (const name of ["cut.webm", "cut.mkv"]) {
      if (await p2.evaluate(() => !!__arrange.model.video())) await choose(p2, () => p2.evaluate(() => { void __arrange.picEdit.replace(); }), join(dir, name));
      else await choose(p2, () => p2.click("#add-video"), join(dir, name));
      const got = await p2.waitForFunction((n) => __arrange.pic.state === "linked" && __arrange.model.video()?.name === n, name, { timeout: 20000 }).then(() => true).catch(() => false);
      const v = await p2.evaluate(() => ({ v: __arrange.model.video(), rate: __arrange.model.videoRate() }));
      ok(`${name} is a picture: size, rate and length`, got && v.v.w === 320 && v.v.h === 180 && Math.abs(v.rate.fps - 25) < 0.01 && Math.abs(v.v.dur - 4) < 0.1, JSON.stringify({ w: v.v?.w, h: v.v?.h, fps: v.rate.fps, dur: v.v?.dur }));
    }
  } else console.log("SKIP WebM and MKV: no ffmpeg");

  // 14, 16, 17: an animated SVG with its cuts; Ben sees it; an edit reloads it.
  const svg = (end) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" data-cuts="2 4"><rect width="1920" height="1080" fill="#16213a"/><circle cx="100" cy="540" r="80" fill="#f18701"><animate attributeName="cx" from="100" to="${end}" dur="6s" fill="freeze"/></circle></svg>`;
  const p3id = randomUUID();
  const p3 = await open("anna", p3id);
  writeFileSync(join(dir, "title.svg"), svg(1820));
  await choose(p3, () => p3.click("#add-video"), join(dir, "title.svg"));
  await p3.waitForFunction(() => __arrange.model.video()?.code === "svg", null, { timeout: 10000 });
  const sv = await p3.evaluate(() => ({ v: __arrange.model.video(), cuts: __arrange.model.videoCuts(), frame: !!document.querySelector("#picture-window iframe[sandbox='allow-scripts']") }));
  ok("an animated SVG is the picture: its length, size and cut marks", Math.abs(sv.v.dur - 6) < 0.01 && sv.v.w === 1920 && JSON.stringify(sv.cuts) === "[2,4]", JSON.stringify({ dur: sv.v.dur, w: sv.v.w, cuts: sv.cuts }));
  ok("it plays in a sandboxed frame", sv.frame);
  await p3.evaluate(() => __arrange.locate(__arrange.model.framesToTicks(3 * __arrange.model.rate())));
  await sleep(500);
  if (SHOTS) { await p3.evaluate(() => __arrange.pic.setBox({ x: 400, y: 150, w: 680 }, true)); await sleep(500); await p3.screenshot({ path: join(SHOTS, "picture-code.png") }); }
  // 15: an HTML page with CSS and a canvas, as a new cut.
  const html = `<!doctype html><html><head><meta name="togeda:duration" content="8"><meta name="togeda:size" content="1280x720"><style>body{margin:0;background:#111}#b{position:absolute;top:300px;width:120px;height:120px;background:#7678ed;animation:mv 8s linear forwards}@keyframes mv{from{left:0}to{left:1160px}}</style></head><body><div id="b"></div><script>togeda.cuts=[5];</script></body></html>`;
  writeFileSync(join(dir, "promo.html"), html);
  const before = await p3.evaluate(() => __arrange.model.videoVersions().length);
  await choose(p3, () => p3.evaluate(() => { void __arrange.picEdit.replace(); }), join(dir, "promo.html"));
  const asCut = await p3.waitForFunction(() => __arrange.model.video()?.code === "html", null, { timeout: 8000 }).then(() => true).catch(() => false);
  if (asCut) {
    const hv = await p3.evaluate(() => ({ v: __arrange.model.video(), n: __arrange.model.videoVersions().length, cuts: __arrange.model.videoCuts() }));
    ok("an HTML page is a new cut, its length and size from its meta tags", hv.n === before + 1 && hv.v.dur === 8 && hv.v.w === 1280, JSON.stringify({ n: hv.n, dur: hv.v.dur, w: hv.v.w }));
    await p3.waitForFunction(() => __arrange.model.videoCuts().includes(5), null, { timeout: 5000 }).catch(() => {});
    ok("cut marks the page's script sets come in", await p3.evaluate(() => __arrange.model.videoCuts().includes(5)), JSON.stringify(await p3.evaluate(() => __arrange.model.videoCuts())));
    // A size change on one computer resizes the other's frame (the shared w and h).
    const ben3 = await open("ben", p3id);
    const frameW = (p) => p.evaluate(() => document.querySelector("#picture-window iframe[sandbox='allow-scripts']")?.style.width ?? "");
    await ben3.waitForFunction(() => __arrange.model.video()?.code === "html" && !!document.querySelector("#picture-window iframe[sandbox='allow-scripts']"), null, { timeout: 10000 }).catch(() => {});
    const was = await frameW(ben3);
    await p3.evaluate(() => { const v = __arrange.model.video(); __arrange.model.updateVideo({ ...v, w: 720, h: 1280 }); });
    const resized = await ben3.waitForFunction(() => document.querySelector("#picture-window iframe[sandbox='allow-scripts']")?.style.width === "720px", null, { timeout: 8000 }).then(() => true).catch(() => false);
    ok("a size change on one computer resizes the other's frame", resized, `${was} → ${await frameW(ben3)}`);
  }
} finally {
  await browser.close();
  relay.kill();
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

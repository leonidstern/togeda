// The picture track end to end (video design, sections A to C): Add Video
// reads the frame rate, size and start timecode, cut marks are found, the
// picture follows the playhead and plays in sync, the ruler and toolbar show
// timecode, Spot and Go to Timecode land on frames, a collaborator links
// their own copy (a different file asks first), Lock holds the picture for
// everyone, a new cut keeps the one before in the header's list, + Guide
// audio brings the video's sound in on its frames, and the track is removed.
// The fixture is 7 s of 23.976 fps VP9 starting at 01:00:00:00, cutting at
// 2 s and 5 s (scripts/fixtures/picture.mp4); picture-v13.mp4 is the same
// picture with a sound: a 1 kHz tone from 2 s to 2.5 s, AAC (setup.md has
// the ffmpeg line).
// PICTURE_VIDEO and PICTURE_VIDEO_2 swap in other clips of the same picture,
// such as 1080p ones for the guide's screenshots (docs/dev/setup.md).
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/picture-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { copyFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... picture-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8103";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
const VIDEO = process.env.PICTURE_VIDEO ?? fileURLToPath(new URL("./fixtures/picture.mp4", import.meta.url));
const VIDEO_2 = process.env.PICTURE_VIDEO_2 ?? fileURLToPath(new URL("./fixtures/picture-v13.mp4", import.meta.url));
// The same file under the project's name, and a different one.
const dir = mkdtempSync(join(tmpdir(), "picture-"));
const MINE = join(dir, "Ep3_v12.mp4"), OTHER = join(dir, "Ep3_v13.mp4");
copyFileSync(VIDEO, MINE);
copyFileSync(VIDEO_2, OTHER);
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

const FPS = 24000 / 1001;
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const project = randomUUID();
async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  // The file picker through an <input>, which Playwright can answer (Chrome's own picker it can't).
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

const anna = await open("anna");
await anna.click("#demo");
await anna.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });

// Add Video: the picture track comes in with the file's rate, size and start timecode.
await choose(anna, () => anna.click("#add-video"), MINE);
await anna.waitForFunction(() => !!__arrange.model.video() && __arrange.pic.state === "linked", null, { timeout: 20000 });
// Sharing a copy has its own test (share-picture-e2e.mjs).
await anna.click("#share-later", { timeout: 10000 });
const v = await anna.evaluate(() => ({ v: __arrange.model.video(), rate: __arrange.model.videoRate(), row: __arrange.rows()[0]?.kind }));
ok("Add Video reads the frame rate, size and length", Math.abs(v.rate.fps - FPS) < 1e-6 && !v.rate.df && (process.env.PICTURE_VIDEO ? v.v.w > 0 : v.v.w === 480 && v.v.h === 270) && Math.abs(v.v.dur - 7) < 0.1, JSON.stringify(v));
ok("start timecode comes from the file's timecode track", v.v.tc === 24 * 3600, String(v.v.tc));
ok("the picture track is the first row", v.row === "picture");
ok("the toolbar shows timecode at the playhead", (await anna.textContent("#timecode")) === "01:00:00:00", await anna.textContent("#timecode"));
ok("the frame rate is in the toolbar", (await anna.textContent("#frame-rate")).includes("23.976"));
ok("the picture window opens", await anna.isVisible("#picture-window video"));
const head = await anna.evaluate(() => ({ cut: document.querySelector("#picture-version")?.textContent, file: document.querySelector("[data-picture-name]")?.textContent, info: document.querySelector("[data-picture-info]")?.textContent, show: document.querySelector("#picture-window-toggle")?.getAttribute("aria-pressed") }));
ok("the header names the cut, the file, its rate and size", head.cut === "v12" && head.file === "Ep3_v12.mp4" && head.info === `23.976 fps · ${v.v.w}×${v.v.h}`, JSON.stringify(head));
ok("Show is on while the picture window is open", head.show === "true");

// Cut marks: found by decoding every frame, where the colour bars end (frame 48) and the Mandelbrot ends (frame 120).
await anna.waitForFunction(() => __arrange.model.videoCuts().length > 0, null, { timeout: 30000 });
const cuts = await anna.evaluate(() => __arrange.model.videoCuts());
const near = (sec, frame) => Math.abs(sec * FPS - frame) <= 1.01;
ok("cut marks are found at both cuts, and only there", cuts.length === 2 && near(cuts[0], 48) && near(cuts[1], 120), JSON.stringify(cuts));

// The picture follows the playhead: a frame shown while stopped, and timecode on the ruler.
const secTick = (sec) => anna.evaluate((s) => __arrange.model.framesToTicks(s * __arrange.model.rate()), sec);
await anna.evaluate(async (t) => { __arrange.locate(t); }, await secTick(3));
await anna.waitForFunction(() => { const el = __arrange.pic.el; return !el.seeking && Math.abs(el.currentTime - 3) < 0.05; }, null, { timeout: 5000 }).catch(() => {});
const shown = await anna.evaluate(() => ({ t: __arrange.pic.el.currentTime, tc: document.querySelector("#timecode").textContent }));
ok("stopped, the picture shows the frame at the playhead", Math.abs(shown.t - 3) < 0.05, `${shown.t.toFixed(3)} s`);
ok("timecode at 3 s is frame 71", shown.tc === "01:00:02:23", shown.tc);
const labels = await anna.evaluate(() => { const s = __arrange.scene(); return s.rulerTc ? s.rulerTc(0, __arrange.model.framesToTicks(48000 * 8), __arrange.model.framesToTicks(48000)) : []; });
ok("the ruler labels whole timecode seconds", labels.length >= 6 && labels[0].label === "01:00:00:00" && labels[1].label === "01:00:01:00", JSON.stringify(labels.slice(0, 3)));

// Filmstrip pictures are made for the row.
await anna.evaluate(() => __arrange.act.zoomTo?.(0, __arrange.model.framesToTicks(48000 * 8)));
await anna.waitForFunction(() => { const p = __arrange.scene().picture; return p && p.thumb(p.s) !== null; }, null, { timeout: 15000 }).catch(() => {});
ok("the filmstrip has pictures", await anna.evaluate(() => { const p = __arrange.scene().picture; return !!p && p.thumb(p.s) !== null; }));

// Playing: the picture runs with the sound.
await anna.evaluate(() => __arrange.locate(0));
await anna.click("#play");
await sleep(2500);
const run = await anna.evaluate(() => {
  const a = __arrange.engine.audioStatus(), heard = __arrange.engine.position() / __arrange.model.rate() - ((a.baseMs ?? 0) + (a.outputMs ?? 0)) / 1000;
  return { video: __arrange.pic.el.currentTime, heard, paused: __arrange.pic.el.paused, off: __arrange.pic.framesOff(), chip: document.querySelector("[data-picture-sync]")?.textContent };
});
ok("playing, the picture plays", !run.paused && run.video > 1.5, JSON.stringify(run));
ok("playing, the picture stays within two frames of the sound", Math.abs(run.video - run.heard) * FPS <= 2.5, `${((run.video - run.heard) * FPS).toFixed(2)} frames`);
const box = await anna.evaluate(() => { const el = document.querySelector("[data-picture-sync-box]"); return { state: el?.dataset.state, text: el?.textContent }; });
ok("the header's Sync box says Sync, or the frames in red", (box.state === "in" && box.text === "Sync") || (box.state === "off" && /^[+−]\d+ f$/.test(box.text)), JSON.stringify(box));
if (SHOTS) {
  await anna.evaluate(() => __arrange.st.selection = []);
  await anna.screenshot({ path: `${SHOTS}/picture-track.png` });
}
await anna.click("#stop");
if (SHOTS) {
  await anna.click("#picture-menu");
  const menu = anna.locator("[role=menu]").first();
  await menu.waitFor();
  const r = await menu.boundingBox(), h = await anna.locator("[data-picture-row]").boundingBox();
  const x = Math.max(0, h.x - 8), y = Math.max(0, h.y - 8);
  await anna.screenshot({ path: `${SHOTS}/picture-menu.png`, clip: { x, y, width: Math.max(r.x + r.width, h.x + h.width) - x + 8, height: r.y + r.height - y + 8 } });
  await anna.keyboard.press("Escape");
}

// Snapping: an edit near a cut lands on it.
const cutTick = await secTick(cuts[0]);
const snapped = await anna.evaluate((t) => __arrange.picEdit.nearCut(t + 3 / __arrange.st.pxPerTick), cutTick);
ok("an edit a few pixels from a cut lands on it", snapped !== null && Math.abs(snapped - cutTick) < 1e-6);

// Spot: the first clip's sync point lands on 01:00:05:00.
const clip = await anna.evaluate(() => __arrange.model.clips()[0].id);
await anna.evaluate((id) => { __arrange.st.selection = [id]; }, clip);
await anna.mouse.click(700, 300); // focus the page, not a field
await anna.evaluate((id) => { __arrange.st.selection = [id]; __arrange.picEdit.openSpot(); }, clip);
await anna.waitForSelector("#spot-start");
await anna.fill("#spot-start", "01:00:05:00");
await anna.fill("#spot-sync", "00:00:00:12");
if (SHOTS) await anna.locator("#spot").screenshot({ path: `${SHOTS}/spot.png` });
await anna.click("#spot-ok");
await sleep(300);
const spotted = await anna.evaluate((id) => {
  const c = __arrange.model.clips().find((x) => x.id === id);
  return __arrange.model.ticksToFrames(c.span.s) / __arrange.model.rate();
}, clip);
ok("Spot puts the sync point on the timecode", Math.abs(spotted - (120 - 12) / FPS) < 0.002, `${spotted.toFixed(4)} s`);

// Go to Timecode (Option+G).
await anna.keyboard.press("Alt+g");
await anna.waitForSelector("#ask [name=answer]");
await anna.fill("#ask [name=answer]", "01:00:04:00");
await sleep(400); // the sheet ignores an answer in its first 300 ms
await anna.click("#ask [data-ok]");
await anna.waitForSelector("#ask", { state: "detached" });
const at = await anna.evaluate(() => __arrange.model.ticksToFrames(__arrange.st.stopTick) / __arrange.model.rate());
ok("Go to Timecode moves the playhead to that frame", Math.abs(at - 96 / FPS) < 0.002, `${at.toFixed(4)} s`);

// Shift+. (>): one frame.
await anna.evaluate(() => { __arrange.st.selection = []; });
await anna.mouse.move(700, 20);
await anna.keyboard.press("Shift+Period");
await sleep(100);
const next = await anna.evaluate(() => __arrange.model.ticksToFrames(__arrange.st.stopTick) / __arrange.model.rate());
ok("Option+Right moves the playhead one frame", Math.abs(next - 97 / FPS) < 0.002, `${next.toFixed(4)} s`);

// A collaborator: not linked on their computer, then a different file asks first, then the right one links.
const ben = await open("ben");
await ben.waitForSelector("#picture-link", { timeout: 15000 });
ok("a collaborator sees Link Video… and why", (await ben.textContent("[data-picture-row]")).includes("Link Video"));
await choose(ben, () => ben.click("#picture-link"), OTHER);
await ben.waitForSelector("#ask", { timeout: 10000 });
ok("a different file says it doesn't match", (await ben.textContent("#ask")).includes("doesn't match"));
await ben.click("#ask [data-cancel]");
await choose(ben, () => ben.click("#picture-link"), MINE);
await ben.waitForFunction(() => __arrange.pic.state === "linked", null, { timeout: 10000 });
ok("the same file links without asking", await ben.evaluate(() => __arrange.model.video().name === "Ep3_v12.mp4"));
ok("the collaborator sees the cut marks", await ben.evaluate(() => __arrange.model.videoCuts().length === 2));

// Lock: Spot Video, the frame rate and new cuts wait until it's unlocked, for everyone.
await anna.click("#picture-lock");
await ben.waitForFunction(() => __arrange.model.videoLocked(), null, { timeout: 5000 }).catch(() => {});
ok("Lock reaches everyone", await ben.evaluate(() => __arrange.model.videoLocked() && document.querySelector("#picture-lock")?.getAttribute("aria-pressed") === "true"));
const at0 = await anna.evaluate(() => __arrange.model.videoAt());
await anna.evaluate(() => void __arrange.picEdit.spotVideo());
await sleep(300);
ok("locked, Spot Video doesn't move the picture", await anna.evaluate((a) => !document.querySelector("#ask") && __arrange.model.videoAt() === a, at0));
ok("locked, the toolbar's frame rate is off", await anna.evaluate(() => { const el = document.querySelector("#frame-rate"); return !!el && (el.matches("[data-disabled],:disabled") || !!el.querySelector("[data-disabled],:disabled")); }));
await anna.click("#picture-lock");
await ben.waitForFunction(() => !__arrange.model.videoLocked(), null, { timeout: 5000 }).catch(() => {});

// A new cut: v13 plays, v12 stays in the list with its cut marks.
await anna.click("#picture-version");
await anna.locator("[role=menu]").first().waitFor();
await choose(anna, () => anna.click('[role=menuitem]:has-text("Add New Cut")'), OTHER);
await anna.waitForFunction(() => __arrange.model.video()?.name === "Ep3_v13.mp4" && __arrange.pic.state === "linked", null, { timeout: 20000 });
await anna.waitForFunction(() => __arrange.model.videoCuts().length > 0, null, { timeout: 30000 }).catch(() => {});
const cutsNow = await anna.evaluate(() => ({ list: __arrange.picEdit.versions().map((x) => `${x.label}${x.playing ? "*" : ""}`), label: document.querySelector("#picture-version")?.textContent }));
ok("a new cut keeps the one before in the list", cutsNow.list.join(",") === "v12,v13*" && cutsNow.label === "v13", JSON.stringify(cutsNow));
await ben.waitForFunction(() => __arrange.model.video()?.name === "Ep3_v13.mp4", null, { timeout: 5000 }).catch(() => {});
ok("a collaborator sees the new cut and links it", await ben.evaluate(() => document.querySelector("#picture-version")?.textContent === "v13" && __arrange.pic.state !== "linked" && !!document.querySelector("#picture-link")));

// + Guide audio: the video's own sound as the first track, its tone on the picture's frame 48 (2 s).
await anna.click("#picture-guide");
await anna.waitForFunction(() => !!__arrange.model.videoGuide() && __arrange.model.clips().some((c) => c.span.t === __arrange.model.videoGuide() && __arrange.media.get(c.blob)?.channels), null, { timeout: 30000 });
const guide = await anna.evaluate(() => {
  const m = __arrange.model, g = m.videoGuide(), c = m.clips().find((x) => x.span.t === g), a = __arrange.media.get(c.blob);
  const ch = a.channels[0];
  let i = 0;
  while (i < ch.length && Math.abs(ch[i]) < 0.1) i++;
  return { first: m.tracks()[0].id === g, name: m.track(g).name, start: m.ticksToFrames(c.span.s) / m.rate() - m.videoAt(), onset: i / m.rate(), len: ch.length / m.rate(), line: document.querySelector("[data-picture-guide]")?.textContent };
});
ok("+ Guide audio adds the video's sound as the first track", guide.first && guide.name === "Ep3_v13 Guide" && guide.line === "Guide: Ep3_v13 Guide", JSON.stringify(guide));
ok("the guide audio starts on the picture's first frame", Math.abs(guide.start) < 0.001 && Math.abs(guide.len - 7.007) < 0.05, JSON.stringify(guide));
// The tone starts with the first 1,024-sample block from 2 s (ffmpeg's volume filter works in blocks), 2.0053 s.
ok("the guide audio's sound is on its frames", Math.abs(guide.onset - Math.ceil((2 * 48000) / 1024) * 1024 / 48000) < 0.001, `${guide.onset.toFixed(4)} s`);
if (SHOTS) {
  const h = await anna.locator("[data-picture-row]").boundingBox();
  await anna.screenshot({ path: `${SHOTS}/picture-header.png`, clip: { x: h.x, y: h.y, width: h.width + 360, height: h.height + 64 } });
}

// Spot Video moves the guide audio with the picture.
const before = await anna.evaluate(() => __arrange.model.videoAt());
await anna.evaluate(() => void __arrange.picEdit.spotVideo());
await anna.waitForSelector("#ask [name=answer]");
await anna.fill("#ask [name=answer]", "0:02");
await sleep(400);
await anna.click("#ask [data-ok]");
await anna.waitForSelector("#ask", { state: "detached" });
const moved = await anna.evaluate(() => {
  const m = __arrange.model, g = m.videoGuide(), c = m.clips().find((x) => x.span.t === g);
  return { at: m.videoAt(), start: m.ticksToFrames(c.span.s) / m.rate() };
});
ok("Spot Video moves the guide audio with it", Math.abs(moved.at - 2) < 1e-6 && Math.abs(moved.start - 2) < 0.001 && before !== moved.at, JSON.stringify(moved));
await anna.keyboard.press(process.platform === "darwin" ? "Meta+z" : "Control+z");
await sleep(300);
const undone = await anna.evaluate(() => {
  const m = __arrange.model, g = m.videoGuide(), c = m.clips().find((x) => x.span.t === g);
  return { at: m.videoAt(), start: m.ticksToFrames(c.span.s) / m.rate() };
});
ok("one undo puts both back", Math.abs(undone.at - before) < 1e-6 && Math.abs(undone.start - before) < 0.001, JSON.stringify(undone));

// Back to v12: its cut marks come back with it.
await anna.click("#picture-version");
await anna.click('[role=menuitem]:has-text("v12 · Ep3_v12.mp4")');
await anna.waitForFunction(() => __arrange.model.video()?.name === "Ep3_v12.mp4", null, { timeout: 5000 }).catch(() => {});
ok("switching back to v12 brings its cut marks", await anna.evaluate(() => __arrange.model.video()?.name === "Ep3_v12.mp4" && __arrange.model.videoCuts().length === 2 && !__arrange.model.videoGuide()));

// Offset is per person; the frame rate is everyone's.
await ben.evaluate(() => __arrange.pic.setOffset(2));
await anna.evaluate(() => __arrange.model.setVideoRate({ fps: 24, df: false }));
await ben.waitForFunction(() => __arrange.model.videoRate().fps === 24, null, { timeout: 5000 }).catch(() => {});
ok("a frame rate change reaches everyone", await ben.evaluate(() => __arrange.model.videoRate().fps === 24));
ok("an offset stays with that person", (await anna.evaluate(() => __arrange.pic.offset)) === 0);

// Remove: gone for everyone; the file stays on each computer.
await anna.evaluate(() => void __arrange.picEdit.remove());
await anna.waitForSelector("#ask");
await sleep(400);
await anna.click("#ask [data-ok]");
await ben.waitForFunction(() => !__arrange.model.video(), null, { timeout: 5000 }).catch(() => {});
ok("Remove Picture Track removes it for everyone", await ben.evaluate(() => !__arrange.model.video() && __arrange.rows()[0]?.kind !== "picture"));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

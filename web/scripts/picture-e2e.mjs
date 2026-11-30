// The picture track end to end (video design, sections A to C): Add Video
// reads the frame rate, size and start timecode, cut marks are found, the
// picture follows the playhead and plays in sync, the ruler and toolbar show
// timecode, Spot and Go to Timecode land on frames, a collaborator links
// their own copy (a different file asks first), Lock holds the picture for
// everyone (Undo too), a new cut keeps the one before in the header's list,
// + Guide audio brings the video's sound in on its frames, a tempo change
// leaves spotted clips and the guide on the picture, frames at 29.97 read
// back as typed, someone's offset stays out of shared edits, an editor's
// .mov (B-frames, PCM sound) gets its cut marks and sound right, Export ›
// Video copies that picture byte for byte with the mix from its first frame
// and turns it down to a loudness target, To Share makes an .mp4 of the
// whole picture or the loop with the timecode burnt in, and the track is
// removed.
// The fixture is 7 s of 23.976 fps VP9 starting at 01:00:00:00, cutting at
// 2 s and 5 s (scripts/fixtures/picture.mp4); picture-v13.mp4 is the same
// picture with a sound: a 1 kHz tone from 2 s to 2.5 s, AAC; and
// picture-h264-pcm.mov is it as H.264 with B-frames and the tone as 8 kHz
// 24-bit little-endian PCM, left channel only (setup.md has the ffmpeg lines).
// PICTURE_VIDEO and PICTURE_VIDEO_2 swap in other clips of the same picture,
// such as 1080p ones for the guide's screenshots (docs/dev/setup.md).
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/picture-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { copyFileSync, mkdtempSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... picture-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8103";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
const VIDEO = process.env.PICTURE_VIDEO ?? fileURLToPath(new URL("./fixtures/picture.mp4", import.meta.url));
const VIDEO_2 = process.env.PICTURE_VIDEO_2 ?? fileURLToPath(new URL("./fixtures/picture-v13.mp4", import.meta.url));
// The same file under the project's name, and a different one.
const dir = mkdtempSync(join(tmpdir(), "picture-"));
const MINE = join(dir, "Ep3_v12.mp4"), OTHER = join(dir, "Ep3_v13.mp4"), MOV = join(dir, "Ep3_v14.mov");
copyFileSync(VIDEO, MINE);
copyFileSync(VIDEO_2, OTHER);
copyFileSync(fileURLToPath(new URL("./fixtures/picture-h264-pcm.mov", import.meta.url)), MOV);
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
// Sharing a copy has its own test (share-picture-e2e.mjs). Add Video doesn't ask straight away.
await sleep(500);
ok("Add Video doesn't open the share sheet", !(await anna.isVisible("#share-picture")));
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
// After the picture: black, with one line saying where it ended (Leo 2026-10-28), then back on it.
await anna.evaluate(async (t) => { __arrange.locate(t); }, await secTick(9));
await sleep(300);
const after = await anna.evaluate(() => ({ line: document.querySelector("#picture-window [data-picture-outside]")?.textContent, hidden: __arrange.pic.el.style.opacity === "0", chip: document.querySelector("#picture-window [data-picture-sync]")?.textContent }));
ok("after the picture, the window is black and says where it ended", after.hidden && after.line === "After the picture · it ends at 01:00:07:00" && after.chip === "After the Picture", JSON.stringify(after));
await anna.evaluate(async (t) => { __arrange.locate(t); }, await secTick(3));
await sleep(300);
ok("back on the picture, the line goes", await anna.evaluate(() => !document.querySelector("#picture-window [data-picture-outside]")?.textContent && __arrange.pic.el.style.opacity === ""));
const labels = await anna.evaluate(() => { const s = __arrange.scene(); return s.rulerTc ? s.rulerTc(0, __arrange.model.framesToTicks(48000 * 8), __arrange.model.framesToTicks(48000)) : []; });
ok("the ruler labels whole timecode seconds", labels.length >= 6 && labels[0].label === "01:00:00:00" && labels[1].label === "01:00:01:00", JSON.stringify(labels.slice(0, 3)));

// Filmstrip pictures are made for the row.
await anna.evaluate(() => __arrange.act.zoomTo?.(0, __arrange.model.framesToTicks(48000 * 8)));
await anna.waitForFunction(() => { const p = __arrange.scene().picture; return p && p.thumb(p.s) !== null; }, null, { timeout: 15000 }).catch(() => {});
ok("the filmstrip has pictures", await anna.evaluate(() => { const p = __arrange.scene().picture; return !!p && p.thumb(p.s) !== null; }));

// This page has no File System Access (as Safari and Firefox): the original is kept in the browser's storage, so a reload finds it.
await anna.waitForFunction(async () => {
  try {
    for await (const dir of (await (await navigator.storage.getDirectory()).getDirectoryHandle("picture-originals")).values()) for await (const _ of dir.keys()) return true;
  } catch { /* not yet */ }
  return false;
}, null, { timeout: 10000, polling: 200 }).catch(() => {});
await anna.reload();
await anna.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await anna.waitForFunction(() => __arrange.pic.state === "linked", null, { timeout: 10000 }).catch(() => {});
ok("without File System Access, the video is still linked after a reload", await anna.evaluate(() => __arrange.pic.state === "linked" && __arrange.pic.source === "original" && __arrange.pic.file?.name === "Ep3_v12.mp4"), await anna.evaluate(() => `${__arrange.pic.state} ${__arrange.pic.source}`));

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
// On the first whole tick at or after it, so it never reads as the frame before the cut.
ok("an edit a few pixels from a cut lands on it", snapped !== null && snapped >= cutTick - 1e-6 && snapped - cutTick < 1, `${snapped} vs ${cutTick}`);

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

// The sync point at the playhead, between frames (the door's impact): the clip lands to the millisecond, not the frame.
const impact = spotted + 0.5137; // 12.3 frames into the clip at 23.976
await anna.evaluate((t) => __arrange.locate(Math.round(__arrange.model.framesToTicks(t * __arrange.model.rate()))), impact);
await anna.evaluate((id) => { __arrange.st.selection = [id]; __arrange.picEdit.openSpot(); }, clip);
await anna.waitForSelector("#spot-sync-playhead");
await anna.click("#spot-sync-playhead");
const syncText = await anna.inputValue("#spot-sync");
ok("Use Playhead sets the sync point in frames and hundredths", /^00:00:00:12\.\d\d$/.test(syncText), syncText);
await anna.fill("#spot-start", "01:00:06:00");
await anna.click("#spot-ok");
await sleep(300);
const fine = await anna.evaluate((id) => {
  const c = __arrange.model.clips().find((x) => x.id === id);
  return __arrange.model.ticksToFrames(c.span.s) / __arrange.model.rate();
}, clip);
ok("the playhead's moment lands on the timecode, within a millisecond", Math.abs(fine + (impact - spotted) - 144 / FPS) < 0.001, `${((fine + impact - spotted) - 144 / FPS) * 1000} ms`);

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

// At 29.97 a frame starts between two samples (1601.6 at 48 kHz): Go to Timecode
// lands on the frame typed, and the toolbar reads it, not the frame before.
await anna.evaluate(() => __arrange.model.setVideoRate({ fps: 30000 / 1001, df: false }));
const read = [];
for (const ff of ["01", "02", "03", "04", "07", "12"]) {
  await anna.keyboard.press("Alt+g");
  await anna.waitForSelector("#ask [name=answer]");
  await anna.fill("#ask [name=answer]", `01:00:01:${ff}`);
  await sleep(400);
  await anna.click("#ask [data-ok]");
  await anna.waitForSelector("#ask", { state: "detached" });
  await sleep(100);
  read.push(await anna.textContent("#timecode"));
}
ok("at 29.97, Go to Timecode reads back the frame typed", read.join(",") === ["01", "02", "03", "04", "07", "12"].map((f) => `01:00:01:${f}`).join(","), read.join(","));
await anna.evaluate((fps) => __arrange.model.setVideoRate({ fps, df: false }), FPS);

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

// A tempo change: the guide audio and a clip spotted to a timecode keep their time, as the picture does;
// clips on a Bars track stay on their bars. One undo puts it all back.
const spotClip = await anna.evaluate(() => __arrange.model.clips().find((c) => c.span.t !== __arrange.model.videoGuide()).id);
await anna.evaluate((id) => { __arrange.st.selection = [id]; __arrange.picEdit.openSpot(); }, spotClip);
await anna.waitForSelector("#spot-start");
await anna.fill("#spot-start", "01:00:03:05");
await anna.fill("#spot-sync", "");
await anna.click("#spot-ok");
await sleep(300);
const times = () => anna.evaluate((id) => {
  const m = __arrange.model, g = m.videoGuide(), sec = (c) => m.ticksToFrames(c.span.s) / m.rate();
  const spot = m.clips().find((c) => c.id === id), other = m.clips().find((c) => c.id !== id && c.span.t !== g && c.span.s > 0);
  return { bpm: m.bpm(), spot: sec(spot), marked: !!spot.spot, tc: __arrange.pic.tc(sec(spot)), guide: sec(m.clips().find((c) => c.span.t === g)), other: other.span.s, otherId: other.id, at: m.videoAt() };
}, spotClip);
const t0 = await times();
ok("Spot lands on the timecode typed, and marks the clip spotted", t0.tc === "01:00:03:05" && t0.marked, JSON.stringify(t0));
// With a picture, audio tracks are Time until someone chooses: the other clip's track goes to Bars here.
ok("with a picture, audio tracks are Time", await anna.evaluate((id) => {
  const m = __arrange.model, t = m.clips().find((c) => c.id === id).span.t;
  const was = m.track(t).timebase;
  m.setTimebase([t], "bars");
  return was === "time";
}, t0.otherId));
await anna.evaluate((b) => __arrange.act.setTempo(b * 0.75), t0.bpm);
await sleep(300);
const t1 = await anna.evaluate((was) => {
  const m = __arrange.model, g = m.videoGuide(), sec = (c) => m.ticksToFrames(c.span.s) / m.rate();
  const spot = m.clips().find((c) => c.id === was.id);
  return { bpm: m.bpm(), spot: sec(spot), tc: __arrange.pic.tc(sec(spot)), guide: sec(m.clips().find((c) => c.span.t === g)), other: m.clips().find((c) => c.id === was.otherId).span.s, at: m.videoAt() };
}, { id: spotClip, otherId: t0.otherId });
ok("a tempo change keeps spotted clips and the guide audio on the picture", t1.bpm === t0.bpm * 0.75 && Math.abs(t1.spot - t0.spot) < 0.001 && t1.tc === "01:00:03:05" && Math.abs(t1.guide - t0.guide) < 0.001 && t1.at === t0.at, JSON.stringify({ t0, t1 }));
ok("clips on a Bars track stay on their bars", t1.other === t0.other, JSON.stringify({ t0, t1 }));
await anna.keyboard.press(process.platform === "darwin" ? "Meta+z" : "Control+z");
await sleep(300);
ok("one undo puts the tempo back", await anna.evaluate((b) => __arrange.model.bpm() === b, t0.bpm));

// Lock holds the picture against Undo too: Anna's Spot Video, then Ben locks; her Undo waits.
await anna.evaluate(() => void __arrange.picEdit.spotVideo());
await anna.waitForSelector("#ask [name=answer]");
await anna.fill("#ask [name=answer]", "0:03");
await sleep(400);
await anna.click("#ask [data-ok]");
await anna.waitForSelector("#ask", { state: "detached" });
await ben.waitForFunction(() => __arrange.model.videoAt() === 3, null, { timeout: 5000 }).catch(() => {});
await ben.click("#picture-lock");
await anna.waitForFunction(() => __arrange.model.videoLocked(), null, { timeout: 5000 }).catch(() => {});
await anna.mouse.click(700, 300);
await anna.keyboard.press(process.platform === "darwin" ? "Meta+z" : "Control+z");
await sleep(300);
ok("locked, Undo doesn't move the picture", await anna.evaluate(() => __arrange.model.videoAt() === 3 && document.body.textContent.includes("The picture is locked, so Undo waits")));
await ben.click("#picture-lock");
await anna.waitForFunction(() => !__arrange.model.videoLocked(), null, { timeout: 5000 }).catch(() => {});
await anna.keyboard.press(process.platform === "darwin" ? "Meta+z" : "Control+z");
await sleep(300);
ok("unlocked, the same Undo works", await anna.evaluate((b) => Math.abs(__arrange.model.videoAt() - b) < 1e-6, before));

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
// The offset only moves the picture Ben sees: his edits snap to the same cut, and his timecode reads the same.
const snapAt = await anna.evaluate(() => __arrange.model.framesToTicks((__arrange.model.videoAt() + __arrange.model.videoCuts()[0]) * __arrange.model.rate()));
const mineSnap = await anna.evaluate((t) => __arrange.picEdit.nearCut(t), snapAt), hisSnap = await ben.evaluate((t) => __arrange.picEdit.nearCut(t), snapAt);
ok("someone's offset doesn't move where edits snap", mineSnap !== null && mineSnap === hisSnap, `${mineSnap} vs ${hisSnap}`);
ok("someone's offset doesn't change the timecode they read", await ben.evaluate(() => __arrange.pic.tc(2.5)) === await anna.evaluate(() => __arrange.pic.tc(2.5)));

// An editor's .mov: H.264 with B-frames (its edit list starts the picture two frames into the samples)
// and 24-bit little-endian PCM sound, as ffmpeg writes it. Cut marks land on the cut's own frame,
// and the guide audio is the sound, not noise.
await anna.click("#picture-version");
await anna.locator("[role=menu]").first().waitFor();
await choose(anna, () => anna.click('[role=menuitem]:has-text("Add New Cut")'), MOV);
await anna.waitForFunction(() => __arrange.model.video()?.name === "Ep3_v14.mov" && __arrange.pic.state === "linked", null, { timeout: 20000 });
await anna.waitForFunction(() => __arrange.model.videoCuts().length > 0, null, { timeout: 30000 }).catch(() => {});
const movCuts = await anna.evaluate(() => __arrange.model.videoCuts());
ok("B-frames: cut marks are on the cut's own frame", movCuts.length === 2 && Math.abs(movCuts[0] * FPS - 48) < 0.01 && Math.abs(movCuts[1] * FPS - 120) < 0.01, JSON.stringify(movCuts.map((c) => (c * FPS).toFixed(3))));
await anna.click("#picture-guide");
await anna.waitForFunction(() => !!__arrange.model.videoGuide() && __arrange.model.clips().some((c) => c.span.t === __arrange.model.videoGuide() && __arrange.media.get(c.blob)?.channels), null, { timeout: 30000 });
const pcm = await anna.evaluate(() => {
  const m = __arrange.model, g = m.videoGuide(), c = m.clips().find((x) => x.span.t === g), a = __arrange.media.get(c.blob);
  const [l, r] = a.channels;
  let i = 0, peak = 0, right = 0;
  while (i < l.length && Math.abs(l[i]) < 0.1) i++;
  for (const x of l) peak = Math.max(peak, Math.abs(x));
  for (const x of r ?? []) right = Math.max(right, Math.abs(x));
  return { onset: i / m.rate(), peak, right, len: l.length / m.rate(), ch: a.channels.length };
});
// 8 kHz tone, from the first 1,024-sample block from 2 s: 2.048 s.
ok("24-bit little-endian PCM sound reads as the sound, on its frames", pcm.ch === 2 && Math.abs(pcm.onset - 2.048) < 0.002 && pcm.peak > 0.4 && pcm.peak < 0.6 && pcm.right < 1e-3 && Math.abs(pcm.len - 7.007) < 0.05, JSON.stringify(pcm));

// Export › Video, For the Editor: the picture copied byte for byte (with its timecode track) and the mix
// as 24-bit PCM from the picture's first frame. With only the guide playing, its tone starts at 2.048 s.
await anna.evaluate(() => { const m = __arrange.model, g = m.videoGuide(); for (const t of m.tracks()) if (t.id !== g) m.setTrack(t.id, { mute: true }); });
// As in Chrome, Edge and Safari, which make AAC (the guide's picture shows To Share on offer).
await anna.evaluate(() => { window.__shareOpus = true; });
await anna.evaluate(() => __arrange.command("export"));
await anna.click('#export-dialog [data-group="kind"] [data-v="video"]');
await anna.waitForFunction(() => /H\.264/.test(document.querySelector("#export-dialog [data-video-file]")?.textContent ?? "") && !document.querySelector('#export-dialog [data-act="go"]').disabled, null, { timeout: 10000 });
await anna.click('#export-dialog [data-group="target"] [data-v="-24"]');
if (SHOTS) await anna.locator("#export-dialog").screenshot({ path: `${SHOTS}/export-video.png` });
const exportVideo = async (button) => {
  const dl = anna.waitForEvent("download", { timeout: 60000 });
  await anna.click(`#export-dialog [data-act="${button}"]`);
  const d = await dl;
  await anna.waitForFunction(() => !!document.querySelector("#export-dialog [data-loudness]"), null, { timeout: 30000 });
  return { name: d.suggestedFilename(), size: (await readFile(await d.path())).length, summary: await anna.evaluate(() => ({ ...window.__lastExport, blob: undefined })),
    check: await anna.evaluate(() => __arrange.movCheck(window.__lastExport.blob)), line: await anna.textContent("#export-dialog [data-loudness]") };
};
const ev = await exportVideo("go");
ok("Export Video saves a .mov named after the cut", /Ep3_v14\.mov$/.test(ev.name) && ev.size === ev.summary.size, `${ev.name} ${ev.size}`);
ok("it copies the picture and its timecode track byte for byte", ev.check.same && ev.check.codec === "H.264" && ev.check.tracks === 2 && !ev.check.problem, JSON.stringify(ev.check));
ok("its sound is the mix, 48 kHz 24-bit PCM, as long as the picture, from its first frame",
  ev.check.sounds === 1 && ev.check.format === "lpcm" && ev.check.rate === 48000 && ev.check.ch === 2 && Math.abs(ev.check.frames / 48000 - 7.007) < 0.002
  && Math.abs(ev.check.onset - 2.048) < 0.002 && ev.check.peak > 0.4 && ev.check.peak < 0.6 && ev.check.right < 1e-3, JSON.stringify(ev.check));
ok("a mix louder than the target says so and offers Turn Down", /louder than the −24 LUFS target for ATSC/.test(ev.line) && await anna.locator('#export-dialog [data-act="target"]').count() === 1, ev.line);
if (SHOTS) await anna.locator("#export-dialog").screenshot({ path: `${SHOTS}/export-video-done.png` });
const down = await exportVideo("target");
ok("Turn Down exports again on the target", Math.abs(down.summary.loudness.lufs + 24) < 0.2 && !/louder/.test(down.line) && down.check.same, `${down.summary.loudness.lufs.toFixed(2)} LUFS: ${down.line}`);
await anna.click('#export-dialog [data-act="close"]');

// Export › Video, To Share: an .mp4 made here, H.264 with the mix. Without an AAC encoder (Firefox;
// headless Chromium on Linux) To Share is greyed out and says why. Chromium on a Mac has one, so the
// page is told it can't, then the rest runs with Opus in its place (a test-only switch).
await anna.evaluate(() => {
  window.__shareOpus = false;
  const E = window.AudioEncoder;
  if (E) { window.__isConfigSupported = E.isConfigSupported; E.isConfigSupported = async (c) => (String(c?.codec).startsWith("mp4a") ? { supported: false } : window.__isConfigSupported.call(E, c)); }
});
await anna.evaluate(() => __arrange.command("export"));
await anna.waitForFunction(() => document.querySelector('#export-dialog [data-group="for"] [data-v="share"]')?.disabled, null, { timeout: 10000 }).catch(() => {});
const noAac = await anna.evaluate(() => ({ off: document.querySelector('#export-dialog [data-group="for"] [data-v="share"]')?.disabled, text: document.querySelector("#export-dialog").textContent }));
ok("without an AAC encoder To Share is greyed out and says why", noAac.off === true && /can't make AAC, so it offers For the Editor only/.test(noAac.text));
await anna.click('#export-dialog [data-act="close"]');
await anna.evaluate(() => { window.__shareOpus = true; if (window.__isConfigSupported) window.AudioEncoder.isConfigSupported = window.__isConfigSupported; });
// The loop from 1 s to 3 s into the picture: whole frames 24 to 70 (47 frames, from 01:00:01:00).
await anna.evaluate(() => {
  const m = __arrange.model, at = m.videoAt(), t = (s) => m.framesToTicks(Math.round((at + s) * m.rate()));
  __arrange.act.setLoop(t(1), t(3));
});
await anna.evaluate(() => __arrange.command("export"));
await anna.click('#export-dialog [data-group="for"] [data-v="share"]');
await anna.waitForFunction(() => /AAC 256 kbps/.test(document.querySelector("#export-dialog [data-video-file]")?.textContent ?? "") && !document.querySelector('#export-dialog [data-act="go"]').disabled, null, { timeout: 15000 });
const shareCard = await anna.textContent("#export-dialog [data-video-file]");
ok("To Share shows H.264 at the picture's size, AAC and the burn-in", /H\.264 · 480×270/.test(shareCard) && /01:00:00:00/.test(shareCard), shareCard);
// The .mov is 416 KB for 7 s (about 0.48 Mbps): To Share spends no more than that, down to 0.5 Mbps,
// not the 1 Mbps floor of its usual rate (a 20 MB picture had made a 122 MB .mp4).
ok("To Share's rate is no more than the picture's own", /· 0\.5 Mbps/.test(shareCard), shareCard);
if (SHOTS) await anna.locator("#export-dialog").screenshot({ path: `${SHOTS}/export-video-share.png` });
const shareVideo = async () => {
  const dl = anna.waitForEvent("download", { timeout: 120000 });
  await anna.click('#export-dialog [data-act="go"]');
  const d = await dl;
  await anna.waitForFunction(() => !!document.querySelector("#export-dialog [data-act='close']") && /Saved/.test(document.querySelector("#export-dialog").textContent), null, { timeout: 30000 });
  return { name: d.suggestedFilename(), size: (await readFile(await d.path())).length, check: await anna.evaluate(() => __arrange.shareCheck(window.__lastExport.blob)) };
};
// As WebKit (Safari, the Mac app's window): a file handle can't be sent to a worker. To Share once
// sent its output file's handle and failed there with "The object can not be cloned".
await anna.evaluate(() => {
  const send = window.__send = Worker.prototype.postMessage;
  const handle = (v, d = 0) => v instanceof FileSystemHandle || (d < 4 && !!v && typeof v === "object" && !(v instanceof Blob) && !ArrayBuffer.isView(v)
    && !(v instanceof ArrayBuffer) && Object.values(v).some((x) => handle(x, d + 1)));
  Worker.prototype.postMessage = function (m, ...rest) {
    if (handle(m)) throw new DOMException("The object can not be cloned.", "DataCloneError");
    return send.call(this, m, ...rest);
  };
});
const whole = await shareVideo();
// Made on disk in the export folder (opened in the worker), not in memory.
const onDisk = await anna.evaluate(async () => {
  const all = await (await navigator.storage.getDirectory()).getDirectoryHandle("export");
  for await (const d of all.values()) { try { return (await (await d.getFileHandle("share.mp4")).getFile()).size; } catch { /* another tab's */ } }
  return 0;
});
ok("To Share saves an .mp4 named after the cut", /Ep3_v14\.mp4$/.test(whole.name) && whole.size > 10000, `${whole.name} ${whole.size}`);
ok("where a file handle can't go to a worker (WebKit), To Share still writes it in the export folder", onDisk === whole.size, `${onDisk} on disk`);
ok("it's H.264 at 480×270, 23.976 fps, the whole picture, with the timecode burnt in",
  /^avc1/.test(whole.check.codec) && whole.check.w === 480 && whole.check.h === 270 && Math.abs(whole.check.fps - FPS) < 0.01 && Math.abs(whole.check.dur - 7.007) < 0.05
  && whole.check.white > 10 && whole.check.dark > 100, JSON.stringify(whole.check));
// Opus starts with a short pre-roll the decoder trims; a frame's slack covers what's left.
ok("its sound is the mix from the picture's first frame", Math.abs(whole.check.sound - 7.007) < 0.05 && Math.abs(whole.check.onset - 2.048) < 0.03, JSON.stringify(whole.check));
await anna.click('#export-dialog [data-act="close"]');
await anna.evaluate(() => __arrange.command("export"));
await anna.waitForFunction(() => !document.querySelector('#export-dialog [data-act="go"]')?.disabled, null, { timeout: 15000 });
await anna.click('#export-dialog [data-group="range"] [data-v="loop"]');
await anna.click('#export-dialog [data-act="burn-in"]');
const loopRow = await anna.evaluate(() => document.querySelector("#export-dialog").textContent);
ok("Loop is whole frames of the picture, with their timecode", /01:00:01:00 to 01:00:02:23 \(0:02\.0\): the loop/.test(loopRow), loopRow.match(/01:00:0[^)]*\)[^.]*/)?.[0]);
const part = await shareVideo();
ok("a Loop export is just those frames, without the burn-in", Math.abs(part.check.dur - 47 / FPS) < 0.05 && part.check.white < 5, JSON.stringify(part.check));
ok("its sound lines up: the tone 1.047 s in", Math.abs(part.check.sound - 47 / FPS) < 0.05 && Math.abs(part.check.onset - 1.047) < 0.03, JSON.stringify(part.check));
await anna.click('#export-dialog [data-act="close"]');

await anna.evaluate(() => { Worker.prototype.postMessage = window.__send; });

// Remove: gone for everyone; the file stays on each computer.
await anna.evaluate(() => void __arrange.picEdit.remove());
await anna.waitForSelector("#ask");
await sleep(400);
await anna.click("#ask [data-ok]");
await ben.waitForFunction(() => !__arrange.model.video(), null, { timeout: 15000 }).catch(() => {});
ok("Delete Picture Track deletes it for everyone", await ben.evaluate(() => !__arrange.model.video() && __arrange.rows()[0]?.kind !== "picture"));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

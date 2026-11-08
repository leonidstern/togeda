// The picture track's Pro Tools tools (picture vs Pro Tools picks 1-6 and 9,
// 2026-10-29): Set Picture Timecode relabels the frames (one undo), the cut
// mark keys and Sections from Cut Marks, the picture window's sizes, menu
// and timecode overlay (top, song position), the dropped-frames line after a
// play, head and tail pops with the 2-pop check against the picture's flash,
// and Conform to a new cut: clips and sections move with their shots, the
// taken-out shot's clip goes, and one Undo puts it all back.
// The fixtures are 160×90 VP9 at 23.976 fps from 00:59:57:00
// (docs/dev/setup.md has the ffmpeg lines): conform-v1.mp4 is a 3 s leader
// with a white flash at frame 24 (the 2-pop frame), then shots A (72-119),
// B (120-191), C (192-239), D (240-287), E (288-359); conform-v2.mp4 is the
// recut: A without its first 12 frames, a new shot X (36 frames), E moved
// up, then C and D; B is out; regraded a little. TOOLS_V1 and TOOLS_V2 swap in
// bigger clips made the same way, such as 640×360 ones for the guide's screenshots.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/picture-tools-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { copyFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... picture-tools-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8117";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
const dir = mkdtempSync(join(tmpdir(), "picture-tools-"));
const V1 = join(dir, "Reel1_v1.mp4"), V2 = join(dir, "Reel1_v2.mp4");
copyFileSync(process.env.TOOLS_V1 ?? fileURLToPath(new URL("./fixtures/conform-v1.mp4", import.meta.url)), V1);
copyFileSync(process.env.TOOLS_V2 ?? fileURLToPath(new URL("./fixtures/conform-v2.mp4", import.meta.url)), V2);
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const project = randomUUID();
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
await ctx.addInitScript(() => { delete window.showOpenFilePicker; });
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${project}&dev_user=anna&relay=${RELAY_URL}`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
async function choose(click, file) {
  const [fc] = await Promise.all([page.waitForEvent("filechooser"), click()]);
  await fc.setFiles(file);
}
async function answer(fields) {
  await page.waitForSelector("#ask input");
  await sleep(400);
  for (const [k, v] of Object.entries(fields)) await page.fill(`#ask [name=${k}]`, v);
  await page.press("#ask input >> nth=0", "Enter");
  await page.waitForSelector("#ask", { state: "detached", timeout: 5000 }).catch(() => {});
}
const menuItem = async (label) => { await page.locator("[role=menu]").last().waitFor(); await page.click(`[role=menuitem]:has-text("${label}")`); };
const undo = () => page.evaluate(() => __arrange.command("undo"));
// The tick of the picture's frame f (frames from its first), and a tick back to frames.
const tickOfFrame = (f) => page.evaluate((f) => { const m = __arrange.model; return Math.ceil(m.framesToTicks((m.videoAt() + f / m.videoRate().fps) * m.rate()) - 1e-6); }, f);
const FRAME = `(s) => { const m = __arrange.model; return Math.round(((m.ticksToFrames(s) / m.rate()) - m.videoAt()) * m.videoRate().fps * 100) / 100; }`;

// Add Video: Reel1_v1 starts at 00:59:57:00 (its timecode track).
await choose(() => page.click("#add-video"), V1);
await page.waitForFunction(() => __arrange.pic.state === "linked", null, { timeout: 20000 });
await page.waitForFunction(() => __arrange.model.videoCuts().length >= 5 && __arrange.pic.cutsDone === null, null, { timeout: 30000 });
const v1 = await page.evaluate(() => ({ tc: __arrange.model.video().tc, cuts: __arrange.model.videoCuts().map((c) => Math.round(c * __arrange.model.videoRate().fps)) }));
ok("the test cut starts at 00:59:57:00 and its shots are found", v1.tc === 24 * (3600 - 3) && [72, 120, 192, 240, 288].every((f) => v1.cuts.some((c) => Math.abs(c - f) <= 1)), JSON.stringify(v1));

// 2. Set Picture Timecode: the frame at the playhead gets the typed timecode; nothing moves; one undo.
await page.evaluate(async (t) => __arrange.locate(t), await tickOfFrame(72));
await sleep(200);
const at0 = await page.evaluate(() => __arrange.model.videoAt());
await page.evaluate(() => void __arrange.picEdit.setTimecode());
await page.waitForSelector("#ask [name=answer]");
const asked = await page.evaluate(() => ({ label: document.querySelector("#ask label span")?.textContent, value: document.querySelector("#ask [name=answer]").value }));
ok("Set Picture Timecode asks about the frame at the playhead", asked.label?.includes("frame 73") && asked.value === "01:00:00:00", JSON.stringify(asked));
await answer({ answer: "02:00:00:00" });
// The timecode display redraws on the next frame: wait for it rather than read it at once (flaked 2 of 3 runs on 2026-11-06).
await page.waitForFunction(() => document.querySelector("#timecode")?.textContent === "02:00:00:00", null, { timeout: 2000 }).catch(() => {});
const set = await page.evaluate(() => ({ tc: __arrange.model.video().tc, at: __arrange.model.videoAt(), shown: document.querySelector("#timecode").textContent }));
ok("the picture's frames take the new timecode, nothing moves", set.tc === 24 * 7200 - 72 && set.at === at0 && set.shown === "02:00:00:00", JSON.stringify(set));
await undo();
ok("Undo puts the picture's timecode back", await page.evaluate(() => __arrange.model.video().tc === 24 * 3597));

// 9. Cut mark keys: Option+Shift+. and Option+Shift+, (Pro Tools' Tab on a video track).
await page.evaluate(async () => __arrange.locate(0));
await page.evaluate(async () => __arrange.locate(0));
const cuts = await page.evaluate(() => __arrange.model.videoCuts().length);
const where = () => page.evaluate(new Function("return (" + FRAME + ")(__arrange.st.stopTick)"));
await page.keyboard.press("Alt+Shift+Period");
const first = await where();
await page.keyboard.press("Alt+Shift+Period");
const second = await where();
await page.keyboard.press("Alt+Shift+Comma");
const back = await where();
const cut0 = v1.cuts[0], cut1 = v1.cuts[1];
ok("Option+Shift+. goes to the next cut mark", Math.abs(first - cut0) < 0.5 && Math.abs(second - cut1) < 0.5, `${first}, ${second}`);
ok("Option+Shift+, goes back to the one before", Math.abs(back - cut0) < 0.5, String(back));

// Sections from Cut Marks: one per shot, named Shot 1, Shot 2…, in one undo.
const markers0 = await page.evaluate(() => __arrange.model.markers().length);
await page.evaluate(() => void __arrange.picEdit.sectionsFromCuts());
await sleep(300);
const shots = await page.evaluate(() => __arrange.model.markers().map((m) => m.name).filter((n) => n.startsWith("Shot ")));
ok("Sections from Cut Marks adds a section at the picture's start and each cut", shots.length === cuts + 1 && shots[0] === "Shot 1", JSON.stringify(shots));
await undo();
ok("Undo takes them all out", await page.evaluate((n) => __arrange.model.markers().length === n, markers0));

// 4. The picture window: Window ▾ has the sizes; Double Size is 2× the picture's pixels.
await page.click("#picture-window-menu");
await menuItem("Double Size");
await sleep(300);
const w2 = await page.evaluate(() => ({ w: __arrange.model.video().w, box: __arrange.pic.box.w, el: Math.round(document.querySelector("#picture-window").getBoundingClientRect().width) }));
ok("Double Size makes the window twice the picture's width", w2.box === Math.max(200, 2 * w2.w) && w2.el === Math.min(w2.box, 1440 - 32), JSON.stringify(w2));
await page.click("#picture-window-menu");
await menuItem("Actual Size");
await sleep(300);
await page.click("#picture-window [data-picture-host]", { button: "right" });
await page.locator("[role=menu]").last().waitFor();
const items = await page.evaluate(() => [...document.querySelectorAll("[role=menuitem]")].map((x) => x.textContent));
ok("a right-click on the picture opens its menu", ["Quarter Size", "Actual Size", "Enter Full Screen", "Add Comment Here", "Pop Out to Another Display", "Timecode Overlay", "Overlay Style"].every((l) => items.some((x) => x?.startsWith(l))) && items.some((x) => x?.startsWith("Keep on Top")), JSON.stringify(items));
await page.keyboard.press("Escape");
// 5. The overlay: at the top, with the song position under it, saved for this person.
await page.evaluate(() => __arrange.pic.setOverlay({ top: true, bars: true, size: "large" }));
await sleep(300);
const ov = await page.evaluate(() => {
  const host = document.querySelector("#picture-window [data-picture-host]").getBoundingClientRect(), o = document.querySelector("#picture-window [data-picture-overlay]").getBoundingClientRect();
  return { top: o.top - host.top, h: host.height, bars: document.querySelector("#picture-window [data-picture-bars]")?.textContent, saved: JSON.parse(localStorage.getItem("daw.picture") ?? "{}").overlay };
});
ok("the overlay moves to the top", ov.top < ov.h / 4, JSON.stringify(ov));
ok("the song position shows under the timecode", /^\d+\.\d+\.\d+$/.test(ov.bars ?? ""), String(ov.bars));
ok("the overlay settings are saved for this person", ov.saved?.top === true && ov.saved?.bars === true && ov.saved?.size === "large", JSON.stringify(ov.saved));
if (SHOTS) {
  await page.evaluate(async (t) => __arrange.locate(t), await tickOfFrame(110));
  await sleep(500);
  const b = await page.locator("#picture-window").boundingBox();
  await page.click("#picture-window [data-picture-host]", { button: "right", position: { x: 40, y: 40 } });
  await page.locator("[role=menu]").last().waitFor();
  await page.hover('[role=menuitem]:has-text("Overlay Style")');
  await sleep(600);
  const menus = await page.evaluate(() => [...document.querySelectorAll("[role=menu]")].map((m) => { const r = m.getBoundingClientRect(); return { x: r.x, y: r.y, r: r.right, b: r.bottom }; }));
  const x0 = Math.min(b.x, ...menus.map((m) => m.x)) - 8, y0 = Math.min(b.y, ...menus.map((m) => m.y)) - 8;
  const x1 = Math.max(b.x + b.width, ...menus.map((m) => m.r)) + 8, y1 = Math.max(b.y + b.height, ...menus.map((m) => m.b)) + 8;
  await page.screenshot({ path: `${SHOTS}/picture-overlay.png`, clip: { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } });
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
}
await page.evaluate(() => __arrange.pic.setOverlay({ top: false, bars: false, size: "medium" }));

// 6. Dropped frames: a play where the browser drops 4 frames leaves a line that stays after Stop.
await page.evaluate(() => { const el = __arrange.pic.el; let n = 0; el.getVideoPlaybackQuality = () => ({ droppedVideoFrames: n, totalVideoFrames: 0 }); window.__drop = (k) => { n += k; }; });
await page.evaluate(async (t) => { __arrange.locate(t); }, await tickOfFrame(72));
await page.evaluate(() => __arrange.play());
await sleep(1200);
await page.evaluate(() => window.__drop(4));
await sleep(600);
await page.evaluate(() => __arrange.stop());
await sleep(400);
const pass = await page.evaluate(() => document.querySelector("#picture-pass")?.textContent ?? "");
const full = await page.evaluate(() => document.querySelector("#picture-window [data-picture-pass]")?.textContent ?? "");
ok("after Stop, the header says how many frames dropped and where", /^4 frames dropped at 01:00:0\d:\d\d$/.test(pass), pass);
ok("the picture window says it in full", /^Last play: 4 frames dropped(, out of sync by up to \d+ frames)?, from 01:00:0\d:\d\d$/.test(full), full);
await page.evaluate(async () => __arrange.locate(0));
await page.click("#picture-pass");
const passAt = await where();
ok("clicking it goes where the drops started", passAt > 72 && passAt < 72 + 3 * 24, String(passAt));

// 3. Head and tail pops: FFOA 01:00:00:00 after the leader, the 2-pop two seconds before on frame 24, sections at FFOA and LFOA.
await page.evaluate(() => void __arrange.picEdit.addPops());
await page.waitForSelector("#ask [name=ffoa]");
const popAsk = await page.evaluate(() => ({ ffoa: document.querySelector("#ask [name=ffoa]").value, lfoa: document.querySelector("#ask [name=lfoa]").value }));
ok("Add Head and Tail Pops suggests FFOA after the leader and the last frame for LFOA", popAsk.ffoa === "01:00:00:00" && popAsk.lfoa === "01:00:11:23", JSON.stringify(popAsk));
await answer({});
await page.waitForFunction(() => !!__arrange.model.videoPops() && !!document.querySelector("#picture-pops"), null, { timeout: 30000 });
const pops = await page.evaluate(new Function(`const f = ${FRAME}; const m = __arrange.model, t = m.videoPops();
  const cs = m.clips().filter((c) => c.span.t === t).sort((a, b) => a.span.s - b.span.s), a = __arrange.media.get(cs[0].blob);
  let peak = 0; for (const x of a.channels[0]) peak = Math.max(peak, Math.abs(x));
  return { name: m.track(t).name, n: cs.length, head: f(cs[0].span.s), tail: f(cs[1].span.s), len: cs[0].span.n / m.rate(), peak,
    marks: m.markers().filter((x) => x.name === "FFOA" || x.name === "LFOA").map((x) => x.name + "@" + f(x.tick)), line: document.querySelector("#picture-pops").textContent };`));
ok("the pops land on frame 24 and two seconds after LFOA", pops.name === "Pops" && pops.n === 2 && Math.abs(pops.head - 24) < 0.01 && Math.abs(pops.tail - 407) < 0.01, JSON.stringify(pops));
ok("each pop is one frame of tone at −20 dBFS", Math.abs(pops.len - 1001 / 24000) < 0.001 && Math.abs(pops.peak - 0.1) < 0.005, JSON.stringify(pops));
ok("FFOA and LFOA sections", pops.marks.includes("FFOA@72") && pops.marks.includes("LFOA@359"), JSON.stringify(pops.marks));
ok("the 2-pop check finds the picture's flash on the pop's frame", pops.line === "2-pop in sync with the picture's flash", pops.line);
// Two frames late: the check says so.
await page.evaluate(async (k) => {
  const m = __arrange.model, c = m.clips().filter((x) => x.span.t === m.videoPops()).sort((a, b) => a.span.s - b.span.s)[0];
  m.placeClips([{ id: c.id, span: { ...c.span, s: c.span.s + k } }]);
  await __arrange.picEdit.checkPops();
}, (await tickOfFrame(26)) - (await tickOfFrame(24)));
await page.waitForFunction(() => /late|early/.test(document.querySelector("#picture-pops")?.textContent ?? ""), null, { timeout: 3000 }).catch(() => {});
const late = await page.evaluate(() => document.querySelector("#picture-pops")?.textContent);
ok("a 2-pop two frames after the flash reads 2 frames late", late === "2-pop 2 frames late: the flash is at 00:59:58:00", late);
await page.evaluate(async (k) => {
  const m = __arrange.model, c = m.clips().filter((x) => x.span.t === m.videoPops()).sort((a, b) => a.span.s - b.span.s)[0];
  m.placeClips([{ id: c.id, span: { ...c.span, s: c.span.s - k } }]);
  await __arrange.picEdit.checkPops();
}, (await tickOfFrame(26)) - (await tickOfFrame(24)));

// 1. Conform: clips and a section on shots A, B, C and E of v1, then the new cut.
const placed = { A: 100, B: 150, C: 200, E: 300 };
const ticks = {};
for (const [k, f] of Object.entries(placed)) ticks[k] = await tickOfFrame(f);
await page.evaluate(({ ticks }) => {
  const m = __arrange.model, t = m.addTrack("FX");
  for (const [k, tick] of Object.entries(ticks)) m.addClip({ track: t, tick, blob: null, frames: Math.round(m.rate() * 0.3), name: `On ${k}` });
  m.addMarker(ticks.E, "Door");
}, { ticks });
await page.click("#picture-version");
await page.locator("[role=menu]").first().waitFor();
await choose(() => page.click('[role=menuitem]:has-text("Add New Cut")'), V2);
await page.waitForSelector("#conform", { timeout: 60000 }).catch(() => {});
const sheet = await page.evaluate(() => ({ title: document.querySelector("#conform h2")?.textContent, items: [...document.querySelectorAll("#conform-changes li")].map((x) => `${x.dataset.kind}: ${x.textContent}`) }));
ok("a new cut opens Conform with what changed", sheet.title === "Conform to v2?", JSON.stringify(sheet));
ok("the changes are the trim, the new shot, the moved shot and the taken-out shot",
  sheet.items.some((x) => x === "removed: Taken out: 12 frames of v1 at 01:00:00:00") && sheet.items.some((x) => x === "added: New picture at 01:00:01:12, 1 s 12 f")
  && sheet.items.some((x) => x === "moved: Moved: 3 s from 01:00:09:00 in v1 to 01:00:03:00") && sheet.items.some((x) => x === "removed: Taken out: 3 s of v1 at 01:00:02:00"), JSON.stringify(sheet.items));
if (SHOTS) await page.locator("#conform").screenshot({ path: `${SHOTS}/picture-conform.png` });
await page.click("#conform-ok");
await sleep(500);
const after = await page.evaluate(new Function(`const f = ${FRAME}; const m = __arrange.model, t = m.tracks().find((x) => x.name === "FX").id;
  return { clips: Object.fromEntries(m.clips().filter((c) => c.span.t === t).map((c) => [c.name, f(c.span.s)])), door: m.markers().filter((x) => x.name === "Door").map((x) => f(x.tick)),
    pops: m.clips().filter((c) => c.span.t === m.videoPops()).map((c) => f(c.span.s)).sort((a, b) => a - b) };`));
const near = (a, b) => a !== undefined && Math.abs(a - b) < 0.5;
ok("Conform keeps clips on their shots: A 12 frames earlier, C after the new shot", near(after.clips["On A"], 88) && near(after.clips["On C"], 224), JSON.stringify(after));
ok("the moved shot takes its clip and section along", near(after.clips["On E"], 156) && after.door.length === 1 && near(after.door[0], 156), JSON.stringify(after));
ok("the taken-out shot's clip goes with it", !("On B" in after.clips), JSON.stringify(after.clips));
ok("the 2-pop stays on the leader's flash", near(after.pops[0], 24), JSON.stringify(after.pops));
await undo();
await sleep(300);
const undone = await page.evaluate(new Function(`const f = ${FRAME}; const m = __arrange.model, t = m.tracks().find((x) => x.name === "FX").id;
  return Object.fromEntries(m.clips().filter((c) => c.span.t === t).map((c) => [c.name, f(c.span.s)]));`));
ok("one Undo puts every clip back", near(undone["On A"], 100) && near(undone["On B"], 150) && near(undone["On C"], 200) && near(undone["On E"], 300), JSON.stringify(undone));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

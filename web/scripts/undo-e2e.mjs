// Undo end to end (Ardour comparison picks, Leo 2026-10-29 "do recs"): the
// selection comes back with Undo and Redo, and a long Undo History jump runs
// a few steps per frame (the page keeps drawing, Esc stops it).
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/undo-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2], SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... undo-e2e.mjs <app url> [screenshot dir]");
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const PORT = process.env.RELAY_PORT ?? "8121";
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
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 4, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";
const toast = () => page.textContent("#toast").catch(() => "");
const sel = () => page.evaluate(() => ({ selection: __arrange.st.selection, range: __arrange.st.range }));

// 1. Select a clip, delete it: Undo brings it back selected, Redo deletes it again with nothing selected.
const key = await page.evaluate(() => {
  const c = __arrange.scene().clips.find((x) => !x.pending);
  __arrange.st.selection = [c.key]; __arrange.st.range = null; __arrange.act.invalidate();
  return c.key;
});
const id = key.split("@")[0];
await page.evaluate(() => __arrange.command("delete"));
await sleep(200);
ok("Delete takes the clip and the selection", await page.evaluate((id) => !__arrange.model.clips().some((c) => c.id === id) && !__arrange.st.selection.length, id));
await page.keyboard.press(`${mod}+z`);
await sleep(300);
let s = await sel();
ok("Undo puts the clip back, selected", s.selection.join() === key && await page.evaluate((id) => __arrange.model.clips().some((c) => c.id === id), id), JSON.stringify(s));
await page.keyboard.press(`${mod}+Shift+z`);
await sleep(300);
s = await sel();
ok("Redo deletes it again with the selection it had then", !s.selection.length, JSON.stringify(s));
await page.keyboard.press(`${mod}+z`);
await sleep(300);
// A time range comes back too.
const tr = await page.evaluate(() => __arrange.model.tracks()[0].id);
const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
await page.evaluate(({ tr, bar }) => { __arrange.st.selection = []; __arrange.st.range = { s: 2 * bar, e: 3 * bar, tracks: [tr] }; __arrange.act.invalidate(); }, { tr, bar });
await page.evaluate(() => __arrange.command("delete-time"));
await sleep(200);
await page.evaluate(() => { __arrange.st.range = null; __arrange.act.invalidate(); });
await page.keyboard.press(`${mod}+z`);
await sleep(300);
s = await sel();
ok("Undo of Delete Time selects the time again", s.range?.s === 2 * bar && s.range?.e === 3 * bar, JSON.stringify(s));

// 2. A long jump: 15 steps under a big one (1,500 clips), back to the start from the Undo tab.
await page.evaluate((bar) => {
  const { model: m, undo } = __arrange, t = m.tracks()[0].id;
  for (let i = 1; i <= 15; i++) undo.step("Volume", () => m.setTrack(t, { volumeDb: -i }));
  const t2 = m.tracks()[1].id, file = m.clips().find((c) => c.blob)?.blob;
  undo.step("Paste", () => { for (let i = 0; i < 1500; i++) m.addClip({ track: t2, tick: 400 * bar + i * 960, blob: file, frames: 4800, name: `P${i}` }, false); });
}, bar);
const steps = await page.evaluate(() => __arrange.undo.steps().undo.length);
await page.keyboard.press("Alt+KeyH");
await page.waitForSelector("#undo-list [data-step=start]");
// Frame gaps while it runs: each frame should come, not one long freeze.
await page.evaluate(() => { window.__gaps = []; let last = performance.now(); const f = (t) => { window.__gaps.push(t - last); last = t; if (window.__gaps.length < 2000) requestAnimationFrame(f); }; requestAnimationFrame(f); });
await page.click("#undo-list [data-step=start]");
await page.waitForFunction(() => /^Going back/.test(document.querySelector("#toast")?.textContent ?? ""), null, { timeout: 5000 }).catch(() => {});
const going = await toast();
ok("a long jump says how far it is", /^Going back \d+ steps: \d+ done\. Press Esc to stop here\./.test(going), going);
if (SHOTS) await page.screenshot({ path: join(SHOTS, "undo-jump.png") });
await page.waitForFunction(() => !__arrange.undo.canUndo(), null, { timeout: 60000 }).catch(() => {});
const gap = await page.evaluate(() => Math.max(...window.__gaps.slice(1)));
ok("it goes all the way back", await page.evaluate(() => !__arrange.undo.canUndo()), `${steps} steps`);
ok("the page keeps drawing while it runs", gap < 250, `longest frame gap ${gap.toFixed(0)} ms`);
await sleep(300);
ok("then it says what it did", new RegExp(`^Undo ${steps} steps`).test(await toast()), await toast());

// Esc stops a jump where it is.
const last = await page.evaluate(() => __arrange.undo.steps().redo.at(-1).id);
// Esc right after the first frame's steps (a key press from here would come after the whole jump).
// Redo is now fast enough that the whole jump can fit in one frame: each step
// takes 4 ms here, so the first frame runs three and the Esc finds it going.
await page.evaluate((id) => {
  const u = __arrange.undo, toward = u.toward;
  u.toward = (to) => { const t = performance.now(); while (performance.now() - t < 4); return toward.call(u, to); };
  document.querySelector(`#undo-list [data-step="${id}"]`)?.click();
  document.body.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", key: "Escape", bubbles: true }));
  delete u.toward;
}, last);
await sleep(300);
const part = await page.evaluate(() => [__arrange.undo.steps().undo.length, __arrange.undo.steps().redo.length]);
ok("Esc stops it part way", part[0] > 0 && part[1] > 0, JSON.stringify(part));
ok("and says how many ran", /^Redo \d+ steps/.test(await toast()), await toast());

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

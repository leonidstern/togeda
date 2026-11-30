// Pro Tools' small edits end to end (Leo 2026-10-29): the insert line as the
// edit point, Shift+click extending a range, Trim to Selection, Repeat, Paste
// to Fill, Delete and Close Gap, Restore Last Selection, Spot, a typed
// Position, Stop leaving the playhead where it stopped, hidden tracks and Find Track.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/edit-details-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... edit-details-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8102";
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
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 } })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";

const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
const at = (track, tick, f) => page.evaluate(({ track, tick, f }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + (r.h - 6) * f };
}, { track, tick, f });
const spans = (track) => page.evaluate((t) => {
  const m = __arrange.model;
  return m.clips().filter((c) => c.span.t === t && !c.lane).map((c) => [c.span.s, Math.round(c.span.s + m.lengthTicks(c))]).sort((a, b) => a[0] - b[0]);
}, track);
const range = () => page.evaluate(() => __arrange.st.range);
const setRange = (s, e, tracks) => page.evaluate(({ s, e, tracks }) => { __arrange.st.selection = []; __arrange.st.range = { s, e, tracks }; __arrange.act.invalidate(); }, { s, e, tracks });
const answer = async (text) => { await page.waitForSelector("#ask input"); await page.fill("#ask input", text); await sleep(350); await page.keyboard.press("Enter"); await sleep(300); };
const undo = async () => { await page.keyboard.press(`${mod}+z`); await sleep(250); };

await page.keyboard.press("w");
await sleep(300);
const bass0 = await spans(ids.Bass), keys0 = await spans(ids.Keys);

// 1. Shift+click extends a range in time and across tracks.
const dragFrom = await at(ids.Bass, 6 * bar + bar / 64, 0.6), dragTo = await at(ids.Bass, 7 * bar - bar / 64, 0.6);
await page.mouse.move(dragFrom.x, dragFrom.y); await page.mouse.down();
await page.mouse.move(dragTo.x, dragTo.y, { steps: 6 }); await page.mouse.up();
const ext = await at(ids.Keys, 9 * bar, 0.6);
await page.keyboard.down("Shift"); await page.mouse.click(ext.x, ext.y); await page.keyboard.up("Shift");
let r = await range();
ok("Shift+click extends the range to that time and track", r && r.s === 6 * bar && r.e === 9 * bar && r.tracks.includes(ids.Keys) && r.tracks.includes(ids.Bass), JSON.stringify(r));

// 2. Trim to Selection cuts the clips to the range; Restore Last Selection brings back the one before.
await page.keyboard.press("Alt+Shift+KeyT");
await sleep(250);
const trimmed = await spans(ids.Bass);
ok("Trim to Selection leaves only the range's audio", trimmed.length === 1 && trimmed[0][0] === 6 * bar && trimmed[0][1] === 9 * bar, JSON.stringify(trimmed));
await undo();
ok("one undo brings the rest back", JSON.stringify(await spans(ids.Bass)) === JSON.stringify(bass0));
const d1 = await at(ids.Drums, 2 * bar + bar / 64, 0.6), d2 = await at(ids.Drums, 3 * bar - bar / 64, 0.6);
await page.mouse.move(d1.x, d1.y); await page.mouse.down(); await page.mouse.move(d2.x, d2.y, { steps: 6 }); await page.mouse.up();
r = await range();
ok("a new drag selects other time", r && r.s === 2 * bar && r.tracks.join() === ids.Drums, JSON.stringify(r));
await page.keyboard.press(`${mod}+Alt+KeyZ`);
r = await range();
ok("Restore Last Selection goes back to the range before", r && r.s === 6 * bar && r.e === 9 * bar, JSON.stringify(r));

// 3. Delete and Close Gap takes time out of the range's tracks only.
await setRange(6 * bar, 7 * bar, [ids.Bass]);
const drums0 = await spans(ids.Drums);
await page.keyboard.press("Shift+Delete");
await sleep(250);
const shuffled = await spans(ids.Bass);
const bassEnd = bass0.at(-1)[1];
ok("Delete and Close Gap moves the track's later audio up a bar", shuffled.at(-1)[1] === bassEnd - bar, JSON.stringify(shuffled));
ok("other tracks keep their time", JSON.stringify(await spans(ids.Drums)) === JSON.stringify(drums0) && JSON.stringify(await spans(ids.Keys)) === JSON.stringify(keys0));
await undo();

// 4. Repeat places copies end to end.
const keysClip = await page.evaluate((t) => __arrange.model.clips().find((c) => c.span.t === t && !c.lane).id, ids.Keys);
const keysLen = keys0[0][1] - keys0[0][0];
await page.evaluate((id) => { __arrange.st.range = null; __arrange.st.selection = [id]; __arrange.act.invalidate(); }, keysClip);
await page.keyboard.press("Alt+KeyR");
await answer("2");
const rep = await spans(ids.Keys);
ok("Repeat 2 adds two copies end to end", rep.length === keys0.length + 2 && rep.at(-1)[1] === keys0.at(-1)[1] + 2 * keysLen, JSON.stringify(rep));
await undo();
ok("one undo takes both copies away", JSON.stringify(await spans(ids.Keys)) === JSON.stringify(keys0), JSON.stringify(await spans(ids.Keys)));

// 5. Paste to Fill repeats a copied range across a longer one, the last copy cut.
await setRange(6 * bar, 7 * bar, [ids.Bass]);
await page.keyboard.press(`${mod}+c`);
await setRange(20 * bar, 22 * bar + bar / 2, [ids.Guitar]);
const guitar0 = await spans(ids.Guitar);
await page.keyboard.press(`${mod}+Alt+KeyV`);
await sleep(250);
const filled = (await spans(ids.Guitar)).filter(([a, b]) => a >= 20 * bar && b <= 22 * bar + bar / 2 && !guitar0.some(([x, y]) => x === a && y === b));
ok("Paste to Fill fills the range, the last copy cut at its end", filled.length === 3 && filled.at(-1)[1] === 22 * bar + bar / 2, JSON.stringify(filled));
await undo();

// 6. A click leaves the insert line; Cmd+E splits there while stopped.
const pt = await at(ids.Keys, 10 * bar, 0.6);
await page.evaluate(() => { __arrange.st.range = null; __arrange.st.selection = []; __arrange.act.invalidate(); });
await page.mouse.click(pt.x, pt.y);
await page.evaluate(() => { __arrange.st.selection = []; __arrange.act.invalidate(); });
await page.keyboard.press(`${mod}+e`);
await sleep(250);
const cut = await spans(ids.Keys);
ok("Cmd+E splits the clip under the insert line", cut.some(([a]) => a === 10 * bar) && cut.length === keys0.length + 1, JSON.stringify(cut));
ok("the playhead stays where it was", await page.evaluate(() => __arrange.engine.playing() ? true : __arrange.st.stopTick === 0));
await undo();

// 7. Spot moves a clip to a typed position.
await page.evaluate((id) => { __arrange.st.selection = [id]; __arrange.act.invalidate(); }, keysClip);
await page.keyboard.press("Alt+KeyP");
await answer("5.1.1");
ok("Spot moves the clip to bar 5", (await spans(ids.Keys))[0][0] === 4 * bar, JSON.stringify(await spans(ids.Keys)));
await undo();

// 8. A typed position, then Stop leaves the playhead where it stopped (every key set, Leo 2026-11-30).
await page.evaluate(() => { __arrange.st.range = null; __arrange.st.selection = []; __arrange.act.invalidate(); });
await page.keyboard.press("Alt+KeyG");
await page.waitForSelector("#position-edit", { timeout: 3000 });
await page.keyboard.type("9.1.1");
await page.keyboard.press("Enter");
await sleep(200);
ok("Go to Position moves the playhead to a typed bar", await page.evaluate((b) => __arrange.st.stopTick === 8 * b, bar), String(await page.evaluate(() => __arrange.st.stopTick)));
await page.keyboard.press("Space");
await sleep(700);
await page.keyboard.press("Space");
await sleep(200);
ok("Stop leaves the playhead where it stopped", await page.evaluate((b) => __arrange.st.stopTick > 8 * b, bar), String(await page.evaluate(() => __arrange.st.stopTick)));

// 9. Hide a track for me, and Find Track.
await page.evaluate((t) => __arrange.act.hideTracks([t], true), ids.Guitar);
await sleep(200);
ok("a hidden track leaves the timeline", await page.evaluate((t) => !__arrange.rows().some((r) => r.trackId === t), ids.Guitar));
ok("the headers say how many are hidden", (await page.textContent("#hidden-count").catch(() => "")).includes("1 Hidden"));
await page.click("#hidden-count");
await sleep(200);
ok("Show All brings it back", await page.evaluate((t) => __arrange.rows().some((r) => r.trackId === t), ids.Guitar));
await page.keyboard.press(`${mod}+Alt+KeyF`);
await page.waitForSelector("#find-track input");
await page.keyboard.type("gui");
await page.keyboard.press("Enter");
await sleep(200);
ok("Find Track selects the track it finds", await page.evaluate((t) => __arrange.st.selectedTrack === t, ids.Guitar));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

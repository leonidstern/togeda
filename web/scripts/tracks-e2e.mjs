// Several selected tracks (Logic): Cmd-click and Shift-click on track
// headers select tracks; a change to Audio To, mute, solo, volume or pan on
// one of them goes to all of them, as one undo step. Volume and pan move by
// the same amount on each.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/tracks-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... tracks-e2e.mjs <app url> [shots dir]");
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

const browser = await chromium.launch();
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.click("#demo");
await page.waitForFunction(() => __arrange.model.tracks().length >= 5, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const head = (id) => page.locator(`#headers .th[data-track="${id}"] .lbl, #headers .th[data-track="${id}"]`).first();
const clickHead = async (id, modifiers = []) => {
  const box = await page.locator(`#headers .th[data-track="${id}"]`).boundingBox();
  for (const m of modifiers) await page.keyboard.down(m);
  await page.mouse.click(box.x + box.width - 12, box.y + 6);
  for (const m of modifiers) await page.keyboard.up(m);
};
const sel = () => page.evaluate(() => __arrange.st.trackSel.length > 1 ? __arrange.st.trackSel : [__arrange.st.selectedTrack]);
const tracks = () => page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, { mute: t.mute, vol: t.volumeDb, pan: t.pan, out: t.out ?? null }])));

// 1. Click, Cmd-click and Shift-click on headers.
await clickHead(ids.Drums);
ok("a click selects one track", JSON.stringify(await sel()) === JSON.stringify([ids.Drums]));
await clickHead(ids.Keys, [mod]);
ok("Cmd-click adds a track", JSON.stringify(await sel()) === JSON.stringify([ids.Drums, ids.Keys]));
await clickHead(ids.Keys, [mod]);
ok("Cmd-click again takes it out", JSON.stringify(await sel()) === JSON.stringify([ids.Drums]));
await clickHead(ids.Keys, ["Shift"]);
ok("Shift-click selects every track from the last click", JSON.stringify(await sel()) === JSON.stringify([ids.Drums, ids.Bass, ids.Keys]));
await page.waitForFunction(() => document.querySelectorAll("#headers .th.selected").length === 3, null, { timeout: 3000 }).catch(() => {});
const lit = await page.locator("#headers .th.selected").count();
ok("all three headers show as selected", lit === 3, `${lit}`);
if (SHOTS) await page.screenshot({ path: join(SHOTS, "tracks-selected.png"), clip: { x: 0, y: 40, width: 900, height: 420 } });

// 2. Mute on one selected track mutes all three; one undo brings them back.
await page.locator(`[data-mute="${ids.Bass}"]`).first().click();
await sleep(200);
let t = await tracks();
ok("muting one selected track mutes all of them", t.Drums.mute && t.Bass.mute && t.Keys.mute && !t.Vocals.mute, JSON.stringify(t));
await page.keyboard.press(`${mod}+z`);
await sleep(200);
t = await tracks();
ok("one undo unmutes all of them", !t.Drums.mute && !t.Bass.mute && !t.Keys.mute);

// 3. Solo (mine only) goes to all of them too.
await page.locator(`[data-solo="${ids.Keys}"]`).first().click();
const solo = await page.evaluate(() => [...__arrange.st.solo]);
ok("solo on one selected track solos all of them", [ids.Drums, ids.Bass, ids.Keys].every((x) => solo.includes(x)) && solo.length === 3, JSON.stringify(solo));
await page.locator(`[data-solo="${ids.Keys}"]`).first().click();

// 4. Volume and pan move by the same amount on each; a track at -inf stays there.
await page.evaluate((id) => __arrange.model.setTrack(id, { volumeDb: -60 }), ids.Keys);
await page.evaluate((id) => __arrange.model.setTrack(id, { volumeDb: -3 }), ids.Drums);
await page.evaluate((id) => { __arrange.act.volume(id, -4, false); __arrange.act.volume(id, -6, true); }, ids.Bass);
t = await tracks();
ok("volume moves every selected track by as much", t.Bass.vol === -6 && t.Drums.vol === -9 && t.Keys.vol === -60 && t.Vocals.vol === 0, JSON.stringify(t));
await page.evaluate((id) => __arrange.act.pan(id, 0.9, true), ids.Drums);
t = await tracks();
ok("pan too, held inside L50 and R50", t.Drums.pan === 0.9 && t.Bass.pan === 0.9 && t.Keys.pan === 0.9, JSON.stringify([t.Drums.pan, t.Bass.pan, t.Keys.pan]));

// 5. Audio To on one selected track sends all of them to the same place.
const bus = await page.evaluate(() => __arrange.model.addReturn());
await page.evaluate(({ id, bus }) => __arrange.act.audioTo(id, bus), { id: ids.Drums, bus });
t = await tracks();
ok("Audio To on one selected track sets all of them", t.Drums.out === bus && t.Bass.out === bus && t.Keys.out === bus && t.Vocals.out === null, JSON.stringify(t));
await page.keyboard.press(`${mod}+z`);
await sleep(200);
t = await tracks();
ok("one undo puts every Audio To back", t.Drums.out === null && t.Bass.out === null && t.Keys.out === null);

// 6. A plain click goes back to one track; changes then stay on it.
await clickHead(ids.Vocals);
ok("a plain click selects just that track again", JSON.stringify(await sel()) === JSON.stringify([ids.Vocals]));
await page.locator(`[data-mute="${ids.Vocals}"]`).first().click();
await sleep(200);
t = await tracks();
ok("then mute goes to that track only", t.Vocals.mute && !t.Drums.mute && !t.Bass.mute);
// A change on a track outside the selection stays on that track.
await clickHead(ids.Drums);
await clickHead(ids.Bass, [mod]);
await page.locator(`[data-mute="${ids.Keys}"]`).first().click();
await sleep(200);
t = await tracks();
ok("a change on a track that isn't selected stays on it", t.Keys.mute && !t.Drums.mute && !t.Bass.mute);

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

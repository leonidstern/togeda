// Plug-in collections, as Live's (src/arrange/collections.ts): keys 1-5 and 0
// in the browser, the right-click entries, a plug-in staying in a collection
// in every format, the Collections list under the sections, renaming, and the
// Add Plug-in menu listing collected plug-ins first. Togeda Bridge's plug-in
// list is stood in for, so no Bridge is needed.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/collections-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... collections-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8086";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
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
const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
const page = await context.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
const url = `${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=${RELAY_URL}`;
const PLUGINS = [
  ["fab.q4.vst3", "VST3", "Pro-Q 4", "FabFilter", "EQ"], ["fab.q4.au", "AU", "Pro-Q 4", "FabFilter", "EQ"], ["fab.q4.clap", "CLAP", "Pro-Q 4", "FabFilter", "EQ"],
  ["fab.l2", "VST3", "Pro-L 2", "FabFilter", "Dynamics"], ["st.deca", "AU", "Decapitator", "Soundtoys", "Distortion"],
  ["st.echo", "AU", "EchoBoy", "Soundtoys", "Delay"], ["vh.vlr", "VST3", "VintageVerb", "Valhalla DSP", "Reverb"],
  ["uad.1176", "AU", "1176 Classic Limiter", "Universal Audio", "Dynamics"],
].map(([id, format, name, vendor, category]) => ({ id, format, name, vendor, category, version: "1.0" }));
// Togeda Bridge, as far as the panels look: connected, with these plug-ins.
const standIn = (list) => {
  const b = __arrange.bridge;
  b.connect = async () => {};
  b.state = "ready";
  b.plugins = list;
  b.onChange();
};
const open = async () => {
  await page.goto(url);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  await page.evaluate(standIn, PLUGINS);
  await sleep(200);
};
await open();
await page.click("#demo");
await page.waitForFunction(() => __arrange.model.tracks().length >= 5);

// The browser's Plug-ins section: select Pro-Q 4 (VST3), press 1.
await page.click('[data-section="plugins"]');
// Makers start closed when there are more than three: open the ones used below.
const openMaker = async (m) => {
  if (await page.getAttribute(`[data-item="m:${m}"]`, "aria-expanded") === "false") await page.click(`[data-item="m:${m}"] button`);
};
for (const m of ["FabFilter", "Soundtoys", "Valhalla DSP"]) await openMaker(m);
await page.waitForSelector('[data-item="x:fab.q4.vst3"]');
await page.click('[data-item="x:fab.q4.vst3"]');
await page.keyboard.press("1");
await page.keyboard.press("3");
await sleep(100);
const dots = (id) => page.getAttribute(`[data-item="x:${id}"] [data-collections]`, "data-collections").catch(() => null);
ok("1 and 3 put the selected plug-in in Favorites and Yellow", (await dots("fab.q4.vst3")) === "0,2", await dots("fab.q4.vst3"));
ok("in every format: the AU and CLAP show the same dots", (await dots("fab.q4.au")) === "0,2" && (await dots("fab.q4.clap")) === "0,2");
ok("the digits don't reach the arrangement's shortcuts", await page.evaluate(() => document.activeElement?.id === "browser-list"));
await page.keyboard.press("3");
await sleep(100);
ok("3 again takes it out of Yellow", (await dots("fab.q4.vst3")) === "0");

// Right-click: one entry per collection, with its key.
await page.click('[data-item="x:st.deca"]', { button: "right" });
await page.waitForSelector('[data-menu="coll-1"]');
const entries = await page.$$eval('[data-menu^="coll-"]', (els) => els.map((e) => e.textContent));
ok("the menu lists the five collections with keys 1-5", entries.length === 5 && entries[0].includes("Favorites") && entries[0].includes("1") && entries[4].includes("Blue"), JSON.stringify(entries));
if (SHOTS) await page.screenshot({ path: `${SHOTS}/collections-menu.png` });
await page.click('[data-menu="coll-1"]');
await sleep(150);
ok("choosing Orange puts Decapitator in it", (await dots("st.deca")) === "1");
await page.click('[data-item="x:vh.vlr"]');
await page.keyboard.press("1");
await sleep(100);

// The Collections list: Favorites shows Pro-Q 4 in its three formats and VintageVerb.
const count = (i) => page.textContent(`[data-collection="${i}"]`);
ok("Favorites counts its plug-ins", /Favorites\s*2/.test(await count(0)), await count(0));
await page.click('[data-collection="0"]');
await sleep(150);
const shown = await page.$$eval("#browser-list [data-item]", (els) => els.map((e) => e.getAttribute("data-item")));
ok("Favorites lists its plug-ins in every format", JSON.stringify(shown) === JSON.stringify(["x:fab.q4.au", "x:fab.q4.clap", "x:fab.q4.vst3", "x:vh.vlr"]), JSON.stringify(shown));
await page.click('[data-item="x:fab.q4.au"]');
if (SHOTS) {
  await page.setViewportSize({ width: 1440, height: 1060 }); // room for the list under the sections
  await sleep(200);
  await page.locator("#browser").screenshot({ path: `${SHOTS}/collections-browser.png` });
  await page.setViewportSize({ width: 1440, height: 900 });
}
await page.keyboard.press("0");
await sleep(150);
ok("0 takes it out of every collection", (await page.$$("#browser-list [data-item]")).length === 1);
await page.keyboard.press("Escape");

// Rename Orange.
await page.click('[data-collection="1"]', { button: "right" });
await page.click('[data-menu="b-rename-coll"]');
await page.waitForSelector('[role="dialog"] input');
await page.fill('[role="dialog"] input', "Color");
await sleep(400); // the dialog ignores an answer in its first 300 ms
await page.keyboard.press("Enter");
await sleep(200);
ok("renaming a collection", /Color/.test(await count(1)), await count(1));

// Put Pro-Q 4 back for the menu below.
await page.click('[data-section="plugins"]');
await openMaker("FabFilter");
await page.click('[data-item="x:fab.q4.vst3"]');
await page.keyboard.press("1");
await sleep(100);

// The Add Plug-in menu: collected plug-ins first, Down into the list, 2 on a row.
const keys = await page.evaluate(() => __arrange.model.tracks()[2].id);
await page.click(`.th[data-track="${keys}"] [data-insert-add]`);
await page.waitForSelector("#fx-search");
const order = await page.$$eval("[data-fx-insert]", (els) => els.map((e) => e.getAttribute("data-fx-insert")));
ok("the menu lists collected plug-ins first", JSON.stringify(order.slice(0, 5)) === JSON.stringify(["st.deca", "fab.q4.au", "fab.q4.clap", "fab.q4.vst3", "vh.vlr"]), JSON.stringify(order));
ok("under In Collections, then All Plug-ins", /In Collections[\s\S]*All Plug-ins/.test(await page.textContent('[role="dialog"] [role="listbox"]')));
await page.waitForFunction(() => document.activeElement?.id === "fx-search"); // the menu has opened and focused its search
await page.keyboard.press("ArrowDown");
await page.keyboard.press("ArrowDown");
ok("Down moves from the search into the list", await page.evaluate(() => document.activeElement?.getAttribute("data-fx-insert")) === "fab.q4.au");
await page.keyboard.press("2");
await sleep(100);
ok("2 on a row puts it in the second collection", await page.getAttribute('[data-fx-insert="fab.q4.au"] [data-collections]', "data-collections") === "0,1");
if (SHOTS) await page.screenshot({ path: `${SHOTS}/collections-add.png`, clip: await page.locator('[role="dialog"]').boundingBox().then((b) => ({ x: b.x - 140, y: b.y - 60, width: b.width + 160, height: b.height + 80 })) });
await page.keyboard.press("Enter");
const added = await page.waitForFunction((id) => __arrange.model.track(id).fx.map((s) => s.plugin).join() === "fab.q4.au", keys, { timeout: 5000 }).then(() => true, () => false);
ok("Return adds the highlighted plug-in", added, await page.evaluate((id) => __arrange.model.track(id).fx.map((s) => s.plugin).join(), keys));

// After a reload (signed out here: this browser keeps them).
await open();
await page.click('[data-section="plugins"]');
await openMaker("Soundtoys");
await page.waitForSelector('[data-item="x:st.deca"]');
ok("collections and names stay after a reload", (await dots("st.deca")) === "1" && /Color/.test(await count(1)));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

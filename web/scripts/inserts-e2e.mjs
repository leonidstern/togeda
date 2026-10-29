// Inserts in the track headers end to end: names one per line (maker and
// format left off), "N more" when they don't fit, + Add plug-in, a click
// opening Track View on the plug-in, the on/off square, the right-click menu,
// reordering, moving and Option-copying to another track, Main's row, and
// Main staying at the bottom of the view when the tracks don't fit.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/inserts-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... inserts-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8089";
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
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=${RELAY_URL}`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.click("#demo");
await page.waitForFunction(() => __arrange.model.tracks().length >= 5);

// Plug-in slots straight into the project: the headers show them without Togeda Bridge.
const ids = await page.evaluate(() => {
  const m = __arrange.model, [drums, bass, keys] = m.tracks();
  const add = (t, list) => list.forEach(([key, name, vendor]) => m.addFx(t.id, { key, plugin: `test.${key}`, name, vendor, format: "VST3" }));
  add(drums, [["d1", "FabFilter Pro-Q 4", "FabFilter"], ["d2", "Decapitator", "Soundtoys"]]);
  add(bass, [["b1", "EQ", "Test"], ["b2", "Comp (Mono)", "Test"], ["b3", "Delay", "Test"]]);
  const main = m.masterTrack();
  m.addFx(main.id, { key: "m1", plugin: "test.m1", name: "Limiter", vendor: "Test", format: "VST3" });
  return { drums: drums.id, bass: bass.id, keys: keys.id, main: main.id };
});
await sleep(300);
const names = (id) => page.$$eval(`.th[data-track="${id}"] [data-insert] .nm`, (els) => els.map((e) => e.textContent));
const order = (id) => page.evaluate((id) => (__arrange.model.track(id) ?? __arrange.model.masterTrack()).fx.map((s) => s.key), id);

ok("names one per line, without maker or format", JSON.stringify(await names(ids.drums)) === '["Pro-Q 4","Decapitator"]', JSON.stringify(await names(ids.drums)));
ok("a track grows to show all its inserts and the +", (await names(ids.bass)).length === 3
  && !!(await page.$(`.th[data-track="${ids.bass}"] [data-insert-add]`)), JSON.stringify(await names(ids.bass)));
// Sized by hand, it keeps that height: one insert and how many more.
await page.evaluate((id) => __arrange.act.trackHeight(id, 70, true), ids.bass);
await sleep(200);
ok("a track sized by hand shows one insert and how many more", (await names(ids.bass)).length === 1
  && /^2 more/.test(await page.textContent(`.th[data-track="${ids.bass}"] [data-insert-more]`) ?? ""));
ok("a track with none offers + Add plug-in", (await page.textContent(`.th[data-track="${ids.keys}"] [data-insert-add]`))?.includes("Add Plug-in"));
ok("Main shows its inserts and integrated loudness", JSON.stringify(await names("master")) === '["Limiter"]'
  && /LUFS/.test(await page.textContent("#headers [data-loudness]") ?? "") && !/short/.test(await page.textContent("#headers [data-loudness]") ?? ""));

// Taller: everything fits.
await page.evaluate((id) => __arrange.act.trackHeight(id, 96, true), ids.bass);
await sleep(200);
ok("a 96 px track shows all three", (await names(ids.bass)).length === 3, JSON.stringify(await names(ids.bass)));

// A click opens Track View on it, with it picked.
await page.click(`.th[data-track="${ids.drums}"] [data-insert="d2"] .nm`);
await sleep(200);
const picked = await page.evaluate(() => ({ track: __arrange.st.selectedTrack, fx: __arrange.st.fx, sel: __arrange.st.fxSel }));
ok("a click shows the plug-in in Track View", picked.track === ids.drums && picked.fx && JSON.stringify(picked.sel) === '["d2"]', JSON.stringify(picked));

// The square turns it off and on.
await page.click(`[data-insert-bypass="d1"]`);
await sleep(100);
const off = await page.evaluate((id) => __arrange.model.track(id).fx.find((s) => s.key === "d1").bypass, ids.drums);
ok("the square turns it off, greying the name with no Off word", off && !/Off/.test(await page.textContent(`[data-insert="d1"]`) ?? "")
  && await page.$eval(`[data-insert="d1"] .nm`, (e) => e.classList.contains("text-text3")));
await page.click(`[data-insert-bypass="d1"]`);

// Right-click: the menu, and Delete from it.
await page.click(`[data-insert="b3"] .nm`, { button: "right" });
const items = await page.$$eval("[role=menu] [role=menuitem]", (els) => els.map((e) => e.textContent.trim()));
ok("right-click: Plug-in Window, Turn Off, Swap, Rename, Show in Track View, Delete", ["Plug-in Window", "Turn Off", "Swap…", "Rename…", "Show in Track View"].every((w) => items.some((x) => x.startsWith(w)))
  && items.some((x) => x.startsWith("Delete Delay")), JSON.stringify(items));
if (SHOTS) await page.screenshot({ path: `${SHOTS}/inserts-menu.png` });
await page.locator("[role=menu] [role=menuitem]", { hasText: "Delete Delay" }).click();
await sleep(100);
ok("Delete removes it", JSON.stringify(await order(ids.bass)) === '["b1","b2"]', JSON.stringify(await order(ids.bass)));

// Rename… types a name on the line; an empty name goes back to the plug-in's.
const menuPick = async (unit, label) => {
  await page.click(`[data-insert="${unit}"] .nm`, { button: "right" });
  await page.locator("[role=menu] [role=menuitem]", { hasText: label }).click();
};
await menuPick("b1", "Rename…");
await page.fill('[data-insert-rename="b1"]', "Low End EQ");
if (SHOTS) await page.locator(`.th[data-track="${ids.bass}"]`).screenshot({ path: `${SHOTS}/inserts-rename.png` });
await page.keyboard.press("Enter");
await sleep(150);
const label = await page.evaluate((id) => __arrange.model.track(id).fx.find((s) => s.key === "b1").label, ids.bass);
ok("Rename… names the insert", label === "Low End EQ" && (await names(ids.bass))[0] === "Low End EQ", JSON.stringify(await names(ids.bass)));
await menuPick("b1", "Rename…");
await page.fill('[data-insert-rename="b1"]', "");
await page.keyboard.press("Enter");
await sleep(150);
ok("an empty name goes back to the plug-in's", (await names(ids.bass))[0] === "EQ", JSON.stringify(await names(ids.bass)));
await menuPick("b1", "Rename…");
await page.fill('[data-insert-rename="b1"]', "Not this");
await page.keyboard.press("Escape");
await sleep(150);
ok("Escape keeps the name", (await names(ids.bass))[0] === "EQ");
// Swap… without Togeda Bridge says what it needs (the picker lists Bridge's plug-ins).
await menuPick("b1", "Swap…");
await sleep(150);
ok("Swap… without Togeda Bridge says it needs it", /Swapping needs Togeda Bridge/.test(await page.textContent("body") ?? ""));

// Drops: build the drag's data as the browser does, onto the place before an insert.
const drop = (target, before, data, alt) => page.evaluate(({ target, before, data, alt }) => {
  const list = document.querySelector(`[data-inserts="${target}"]`);
  const row = before ? list.querySelector(`[data-insert="${before}"]`).getBoundingClientRect() : list.getBoundingClientRect();
  const y = before ? row.top + 2 : row.bottom - 1;
  const dt = new DataTransfer();
  dt.setData("application/x-daw-fx", data);
  for (const type of ["dragover", "drop"]) list.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: dt, clientY: y, clientX: row.left + 20, altKey: alt }));
}, { target, before, data, alt });
await drop(ids.drums, "d1", `${ids.drums}|d2`, false);
ok("drag reorders on its own track", JSON.stringify(await order(ids.drums)) === '["d2","d1"]', JSON.stringify(await order(ids.drums)));
await drop(ids.bass, "b1", `${ids.drums}|d1`, false);
const moved = await page.evaluate(() => ({ d: __arrange.model.tracks()[0].fx.map((s) => s.name), b: __arrange.model.tracks()[1].fx.map((s) => s.name) }));
ok("drag onto another track moves it there", JSON.stringify(moved) === '{"d":["Decapitator"],"b":["FabFilter Pro-Q 4","EQ","Comp (Mono)"]}', JSON.stringify(moved));
await drop(ids.main, null, `${ids.drums}|d2`, true);
const copied = await page.evaluate(() => ({ d: __arrange.model.tracks()[0].fx.map((s) => s.name), m: __arrange.model.masterTrack().fx.map((s) => s.name) }));
ok("Option-drag copies it, here onto Main", JSON.stringify(copied) === '{"d":["Decapitator"],"m":["Limiter","Decapitator"]}', JSON.stringify(copied));
await page.keyboard.press(process.platform === "darwin" ? "Meta+z" : "Control+z");
await sleep(200);
ok("one undo takes the copy back", JSON.stringify(await page.evaluate(() => __arrange.model.masterTrack().fx.map((s) => s.name))) === '["Limiter"]');

// + Add plug-in without Togeda Bridge: says what it needs.
await page.click(`.th[data-track="${ids.keys}"] [data-insert-add]`);
await sleep(200);
ok("+ without Togeda Bridge says it needs it", /needs Togeda Bridge/.test(await page.textContent("body") ?? ""));
if (SHOTS) await page.locator("#headers").screenshot({ path: `${SHOTS}/inserts-headers.png` });

// More tracks than fit: Main stays at the bottom of the view and the tracks scroll behind it.
await page.keyboard.press("Escape");
await page.evaluate(() => { for (let i = 0; i < 10; i++) __arrange.model.addTrack(`Extra ${i + 1}`); });
await sleep(300);
const box = (sel) => page.$eval(sel, (e) => { const b = e.getBoundingClientRect(); return { top: b.top, bottom: b.bottom, left: b.left, right: b.right }; });
const vp = await box("#header-viewport");
let main = await box('#headers [data-track="master"]');
ok("with many tracks Main stays at the bottom of the view", Math.abs(main.bottom - vp.bottom) <= 1, `${main.bottom} vs ${vp.bottom}`);
// A double-click in Main's band goes to Main's lane, not the track behind it (which would get a new clip).
const cv = await box("#canvas");
const clipsBefore = await page.evaluate(() => __arrange.model.clips().length);
await page.mouse.dblclick(cv.left + 400, (main.top + main.bottom) / 2);
await sleep(200);
ok("Main's band takes the clicks", await page.evaluate(() => __arrange.model.clips().length) === clipsBefore);
// A new track scrolls into view above Main, not behind it.
const added = await page.evaluate(() => { __arrange.act.addTrack(); return __arrange.model.tracks().at(-1).id; });
await sleep(300);
const addedBox = await box(`#headers .th[data-track="${added}"]`);
main = await box('#headers [data-track="master"]');
ok("a new track shows above Main", addedBox.top >= vp.top && addedBox.bottom <= main.top + 1, `${addedBox.bottom} vs ${main.top}`);
await page.click(`.th[data-track="${added}"]`, { position: { x: 8, y: 4 } }); // not covered by Main
await page.keyboard.press("Escape"); // its name opened for typing
await page.mouse.move(vp.left + 100, vp.top + 50);
for (let i = 0; i < 20; i++) await page.mouse.wheel(0, 400);
await sleep(300);
main = await box('#headers [data-track="master"]');
const lastTrack = await page.evaluate(() => { const r = [...document.querySelectorAll("#headers .th[data-track]")].filter((e) => e.dataset.track !== "master").at(-1).getBoundingClientRect(); return r.bottom; });
ok("scrolled to the end, Main is back under the last track", Math.abs(main.top - lastTrack) <= 1, `${main.top} vs ${lastTrack}`);
await page.evaluate((id) => { for (const t of __arrange.model.tracks().filter((t) => t.name.startsWith("Extra") || t.id === id)) __arrange.model.deleteTrack(t.id); }, added);
await sleep(300);
ok("with few tracks Main sits under the last one", await page.$eval("#header-rows", (e) => e.style.getPropertyValue("--pin")) === "0px");

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

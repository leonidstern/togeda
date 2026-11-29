// Rack and plug-in presets end to end (./src/arrange/presets.ts,
// ui/Presets.tsx): arrange.html in headless Chromium with the relay, the api,
// the media edge and daw-bridge-headless's test plug-ins. A rack saved from
// its preset line (name, a collection), Compare, a plug-in's own presets
// through the Bridge, a plug-in preset, the browser's Racks group and presets
// under a plug-in, a rack preset added to another track, a rack dragged to
// another track's inserts, and the inserts' Load Preset menu.
// Local only. With a folder, saves the user guide's presets-*.png.
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        node web/scripts/presets-e2e.mjs http://localhost:4173/ [screenshot dir]
// Needs the api on :8081 with MEDIA_EDGE_URL and the media edge (docs/dev/setup.md).

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... BRIDGE_BIN=... presets-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8107";
const API = process.env.API_URL ?? "http://localhost:8081";
const CODE = "135790";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const procs = [];
const run = (cmd, env) => procs.push(spawn(cmd, [], { env: { ...process.env, ...env }, stdio: ["ignore", "inherit", "inherit"] }));
process.on("exit", () => procs.forEach((p) => p.kill()));
run(RELAY_BIN, { PORT, SUPABASE_URL: "" });
run(BRIDGE_BIN, { DAW_BRIDGE_DATA: mkdtempSync(join(tmpdir(), "bridge-")), DAW_BRIDGE_CODE: CODE,
  DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_ORIGINS: new URL(APP).origin });
await sleep(1000);

// A clean account: anna's presets from earlier runs go.
const H = { "X-Daw": "6", "X-Dev-User": "anna" };
const mine = async () => (await (await fetch(`${API}/v1/presets`, { headers: H })).json()).presets;
for (const e of await mine()) await fetch(`${API}/v1/presets/${e.id}`, { method: "DELETE", headers: H });

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
await page.click("#demo");
await page.waitForFunction(() => __arrange.model.tracks().length >= 5);
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const fx = (id) => page.evaluate((id) => __arrange.model.track(id).fx.map((s) => ({ key: s.key, name: s.name, rack: s.rack, p0: s.params?.gain })), id);
const racks = (id) => page.evaluate((id) => __arrange.model.track(id).racks.map((r) => ({ id: r.id, name: r.name, preset: r.preset?.name ?? null })), id);
const text = async (sel) => ((await page.textContent(sel).catch(() => "")) ?? "").trim();
const menuItems = () => page.$$eval("[role=menuitem], [role=menuitemcheckbox]", (els) => els.map((e) => e.textContent?.trim()));
const pick = async (label) => { await page.locator("[data-menu]", { hasText: new RegExp(`^${label}$`) }).click({ timeout: 4000 }); await sleep(300); };

// Pair, then Test Gain and Test Delay on Drums, grouped into a rack.
await page.click(`.th[data-track="${ids.Drums}"] .name`);
await page.waitForSelector("[data-fx=connect]");
await page.click("[data-fx=connect]");
await until(() => __arrange.bridge.state === "pairing");
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
ok("pairs with Togeda Bridge", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length === 3));
for (const name of ["Test Gain", "Test Delay"]) {
  await page.click("[data-fx=add]");
  await page.fill("#fx-search", name);
  await page.press("#fx-search", "Enter");
}
const ready = (id) => until((id) => __arrange.bridge.chains.get(id)?.slots.length && __arrange.bridge.chains.get(id).slots.every((s) => s.status === "ok"), id);
ok("the chain runs", await ready(ids.Drums));
const [gain, delay] = (await fx(ids.Drums)).map((s) => s.key);
await page.evaluate((a) => __arrange.fxPanel.setParam(a.id, a.key, 0, 0.3), { id: ids.Drums, key: gain });
const rackId = await page.evaluate((a) => __arrange.model.groupFx(a.id, [a.gain, a.delay]), { id: ids.Drums, gain, delay });
const RACK = `rack:${rackId}`;
await sleep(500);
ok("the rack has a preset line, its plug-ins none", !!(await page.$(`[data-preset-line="${RACK}"]`)) && !(await page.$(`[data-preset-line="${gain}"]`)) && !(await page.$(`[data-preset-line="${delay}"]`)));
ok("a fresh rack shows No preset", (await text(`[data-preset-name="${RACK}"]`)) === "No preset");
if (SHOTS) await page.locator(".fx-chain").screenshot({ path: `${SHOTS}/presets-line.png` });

// Save the rack: a name and a collection, toggled on (no None chip).
await page.click(`[data-preset-save="${RACK}"]`);
await page.waitForSelector("#save-preset input[name=preset-name]");
await page.fill("#save-preset input[name=preset-name]", "Drum Bus");
await page.click('#save-preset [data-preset-color="1"]');
await page.click('#save-preset [data-preset-color="2"]');
await page.click('#save-preset [data-preset-color="2"]'); // off again
const chips = await page.$$eval("#save-preset [data-preset-color]", (els) => els.map((e) => e.getAttribute("aria-pressed")));
ok("collection chips toggle on and off, with no None", chips.length === 5 && chips.filter((x) => x === "true").length === 1
  && !(await page.$$eval("#save-preset button", (els) => els.some((e) => e.textContent?.trim() === "None"))), JSON.stringify(chips));
if (SHOTS) await page.locator("#save-preset").screenshot({ path: `${SHOTS}/presets-save.png` });
await page.click("#save-preset [data-ok]");
ok("the rack is saved to the account and takes its name", await until(() => document.querySelector(`[data-preset-name^="rack:"]`)?.textContent === "Drum Bus")
  && (await racks(ids.Drums))[0]?.name === "Drum Bus");
// The account's list can lag the rack's new name by a moment: ask again for up to 5 s.
let list = await mine();
for (let i = 0; i < 25 && !list.some((e) => e.name === "Drum Bus"); i++) { await sleep(200); list = await mine(); }
const bus = list.find((e) => e.name === "Drum Bus");
ok("as a rack preset with its plug-ins and collection", bus?.kind === "rack" && bus.colors === 2 && bus.plugins.map((p) => p.name).join() === "Test Gain,Test Delay", JSON.stringify(bus));

// Compare: an edit lights it; it plays the preset as saved, then the edit again.
// Compare puts the rack back under a new id each time: the one rack in Drums' Track View.
const compare = `.fx-chain [data-preset-compare^="rack:"]`;
ok("Compare is off until something changes", await page.$eval(compare, (e) => e.hasAttribute("data-disabled") || e.disabled));
await page.evaluate((a) => __arrange.fxPanel.setParam(a.id, a.key, 0, 0.6), { id: ids.Drums, key: gain });
ok("an edit turns Compare on", await until((c) => { const e = document.querySelector(c); return e && !e.hasAttribute("data-disabled"); }, compare));
await page.click(compare);
await sleep(300);
const p0 = async () => (await fx(ids.Drums)).find((s) => s.name === "Test Gain")?.p0;
ok("Compare plays the preset as saved", Math.abs((await p0()) - 0.3) < 0.002, String(await p0()));
await page.click(compare);
await sleep(300);
ok("and back to the edit", Math.abs((await p0()) - 0.6) < 0.002, String(await p0()));

// A plug-in's presets are in its card's ··· menu (Leo 2026-10-29): yours, and Save Preset….
const gainNow = (await fx(ids.Drums)).find((s) => s.name === "Test Gain").key;
const cardMenu = async (k) => { await page.click(`[data-fx-slot="${k}"] [aria-label="More for Test Gain"]`); await page.waitForSelector("[data-card-save-preset]"); };
await cardMenu(gainNow);
const items = await menuItems();
ok("the card menu has Load Preset (none yet) and Save Preset…", items.includes("Load Preset") && items.includes("Save Preset…")
  && (await page.locator("[role=menuitem]", { hasText: /^Load Preset$/ }).getAttribute("aria-disabled")) === "true", JSON.stringify(items));
await page.click("[data-card-save-preset]");
await page.waitForSelector("#save-preset input[name=preset-name]");
await page.fill("#save-preset input[name=preset-name]", "Quiet");
await page.click("#save-preset [data-ok]");
ok("a plug-in preset is saved", await until(() => !document.querySelector("#save-preset")));
let quiet;
for (let i = 0; i < 20 && !quiet; i++) { await sleep(250); quiet = (await mine()).find((e) => e.name === "Quiet"); }
ok("for Test Gain in its format", quiet?.kind === "plugin" && quiet.plugins[0]?.name === "Test Gain", JSON.stringify(quiet) + await text("[data-toast], .toast"));
const gainKey = async () => (await fx(ids.Drums)).find((s) => s.name === "Test Gain").key;
await page.evaluate(async (a) => __arrange.fxPanel.setParam(a.id, a.key, 0, 0.2), { id: ids.Drums, key: await gainKey() });
await sleep(300);
await cardMenu(await gainKey());
await page.locator("[role=menuitem]", { hasText: /^Load Preset$/ }).click();
await page.waitForSelector('[data-card-preset="Quiet"]');
if (SHOTS) await page.screenshot({ path: `${SHOTS}/presets-menu.png`, clip: await page.evaluate((k) => {
  const rs = [document.querySelector(`[data-fx-slot="${k}"]`), ...document.querySelectorAll("[role=menu]")].map((e) => e.getBoundingClientRect());
  const x = Math.min(...rs.map((r) => r.left)) - 8, y = Math.min(...rs.map((r) => r.top)) - 8;
  return { x, y, width: Math.max(...rs.map((r) => r.right)) + 8 - x, height: Math.min(Math.max(...rs.map((r) => r.bottom)) + 8, 860) - y };
}, await gainKey()) });
const keyBefore = await gainKey();
await page.click('[data-card-preset="Quiet"]');
ok("Load Preset › Quiet puts its settings back", await (async () => { for (let i = 0; i < 20; i++) { await sleep(200); if (Math.abs((await p0()) - 0.6) < 0.002) return true; } return false; })(), String(await p0()));
// Live edits (Leo 2026-11-29): a preset of the same plug-in goes into the slot that plays, no new copy.
ok("and loads into the plug-in that plays (same slot)", (await gainKey()) === keyBefore, `${keyBefore} → ${await gainKey()}`);

// The browser: Racks on top, presets under their plug-in. Taller, so the
// list shows under the sections and the collections (open once a preset is in one).
await page.setViewportSize({ width: 1440, height: 1200 });
await page.click('[data-section="plugins"]');
ok("the browser lists rack presets", await until((id) => !!document.querySelector(`[data-item="r:${id}"]`), bus.id));
const plugRow = await page.evaluate(() => __arrange.bridge.plugins.find((p) => p.name === "Test Gain").id);
await page.click(`[data-item="x:${plugRow}"] button[aria-label^="Expand"]`);
ok("and plug-in presets under the plug-in", await until((id) => !!document.querySelector(`[data-item="r:${id}"]`), quiet.id));
ok("a collection counts its presets", /1/.test(await text('[data-collection="1"]')), await text('[data-collection="1"]'));
if (SHOTS) {
  await page.mouse.move(900, 600);
  await sleep(400);
  await page.locator("#browser").screenshot({ path: `${SHOTS}/presets-browser.png` });
}

// Double-click a rack preset: it goes on the selected track, settings and all.
await page.evaluate((id) => __arrange.act.selectTrack(id), ids.Bass);
await page.dblclick(`[data-item="r:${bus.id}"]`);
ok("a rack preset loads onto another track", await until((id) => __arrange.model.track(id).racks.length === 1 && __arrange.model.track(id).fx.length === 2, ids.Bass));
const bass = await fx(ids.Bass);
ok("with the saved settings, named after the preset", Math.abs(bass.find((s) => s.name === "Test Gain").p0 - 0.3) < 0.002
  && (await racks(ids.Bass))[0]?.preset === "Drum Bus" && (await racks(ids.Bass))[0]?.name === "Drum Bus",
  JSON.stringify({ bass, racks: await racks(ids.Bass) }));
ok("and runs", await ready(ids.Bass));

await page.setViewportSize({ width: 1440, height: 860 });
await sleep(400);

// A rack dragged from one track's inserts to another's: it moves, preset and all.
const bassRack = `rack:${(await racks(ids.Bass))[0].id}`;
await page.dragAndDrop(`.th[data-track="${ids.Bass}"] [data-insert="${bassRack}"]`, `.th[data-track="${ids.Keys}"] [data-inserts]`);
ok("a rack moves to another track's inserts", await until((a) => __arrange.model.track(a.keys).racks.length === 1 && __arrange.model.track(a.bass).racks.length === 0, { keys: ids.Keys, bass: ids.Bass }));
ok("keeping its preset", (await racks(ids.Keys))[0]?.preset === "Drum Bus", JSON.stringify(await racks(ids.Keys)));

// The inserts' right-click menu: Load Preset and Save Preset (the card's words).
const keysRack = `rack:${(await racks(ids.Keys))[0].id}`;
await page.click(`.th[data-track="${ids.Keys}"] [data-insert="${keysRack}"]`, { button: "right" });
await page.waitForSelector("[data-menu]");
const im = await menuItems();
ok("inserts offer Load Preset and Save Preset", im.includes("Load Preset") && im.includes("Save Preset…"), JSON.stringify(im));
await page.keyboard.press("Escape");

// Collaborators hear it without the owner's presets: the project holds the settings.
const held = await page.evaluate((id) => __arrange.model.track(id).fx.every((s) => s.stateHash || s.state), ids.Keys);
ok("the project holds each plug-in's settings", held);

// Compact rack (Leo 2026-10-29, Live): plug-ins and racks fold to strips, the
// view column shows Macros and Devices, only the macros in use show.
await page.click(`.th[data-track="${ids.Drums}"] .name`);
await sleep(400);
const drum = (await racks(ids.Drums))[0].id;
const R = `[data-fx-rack="${drum}"]`;
const rk = () => page.evaluate((id) => { const r = __arrange.model.track(id).racks[0]; return { folded: r.folded, macros: r.showMacros, devices: r.showDevices, mc: r.macroCount }; }, ids.Drums);
const k0 = (await fx(ids.Drums)).find((s) => s.rack === drum).key;
const slotFolded = () => page.evaluate((a) => !!__arrange.model.track(a.id).fx.find((s) => s.key === a.key)?.folded, { id: ids.Drums, key: k0 });
ok("the rack's preset sits in its title bar", !!(await page.$(`${R} > div:first-child [data-preset-line="rack:${drum}"]`)));
await page.click(`[data-fx-fold="${k0}"]`);
await sleep(300);
const sw = await page.locator(`[data-fx-strip="${k0}"]`).evaluate((e) => e.getBoundingClientRect().width).catch(() => 0);
ok("a plug-in folds to a 22 px strip", (await slotFolded()) && sw > 0 && sw <= 24, `${sw}`);
if (SHOTS) await page.locator(".fx-chain").screenshot({ path: `${SHOTS}/rack-fold.png` });
await page.dblclick(`[data-fx-strip="${k0}"] > span`);
await sleep(300);
ok("double-clicking the strip opens it", !(await slotFolded()));
await page.dblclick(`[data-fx-slot="${k0}"] .nm`);
await sleep(300);
ok("double-clicking a plug-in's title bar folds it", await slotFolded());
await page.click(`[data-fx-open="${k0}"]`);
await sleep(300);
if (!(await rk()).macros) { await page.click(`${R} [data-rack-view=Macros]`); await sleep(300); }
const m0 = (await page.$$(`${R} [data-macro]`)).length;
ok("Macros shows only the macros in use, and + Macro", (await rk()).macros && m0 < 8 && !!(await page.$(`${R} [data-macro-add]`)), `${m0}`);
await page.click(`${R} [data-macro-add]`);
await sleep(300);
ok("+ Macro shows the next macro", (await page.$$(`${R} [data-macro]`)).length === m0 + 1);
await page.click(`${R} [data-rack-view="map:${drum}"]`);
await sleep(300);
ok("Map turns on Map mode", await page.evaluate((id) => __arrange.st.macroMap?.rack === id, drum));
if (SHOTS) await page.locator(".fx-chain").screenshot({ path: `${SHOTS}/rack-map.png` });
await page.click(`${R} [data-rack-view="map:${drum}"]`);
await page.click(`${R} [data-rack-view=Devices]`);
await sleep(200);
await page.click(`${R} [data-rack-view=Macros]`);
await sleep(300);
const shut = await rk();
ok("hiding both views folds the rack", shut.folded && !!(await page.$(`[data-fx-strip="rack:${drum}"]`)));
if (SHOTS) await page.locator(".fx-chain").screenshot({ path: `${SHOTS}/rack-folded.png` });
await page.click(`[data-fx-open="rack:${drum}"]`);
await sleep(300);
const back = await rk();
ok("opening the rack shows its devices", !back.folded && back.devices);

await browser.close();
// Leave the dev account as it was: other tests count collections.
for (const e of await mine()) await fetch(`${API}/v1/presets/${e.id}`, { method: "DELETE", headers: H });
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

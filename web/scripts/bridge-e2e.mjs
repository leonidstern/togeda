// Plug-in tracks end to end: arrange.html in headless Chromium, the relay,
// and daw-bridge-headless with its built-in test plug-ins on port 47800.
// Pairs over wss, inserts plug-ins from the panel, plays, and checks that
// the processed audio is what plays (Test Gain at 0 silences a soloed track)
// with no dropouts. Saves screenshots when a folder is given.
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        node web/scripts/bridge-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, DATABASE_URL, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !DATABASE_URL || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... bridge-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8092";
const project = randomUUID();
const CODE = "135790";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const procs = [];
const run = (cmd, env) => {
  const p = spawn(cmd, [], { env: { ...process.env, ...env }, stdio: ["ignore", "inherit", "inherit"] });
  procs.push(p);
};
process.on("exit", () => procs.forEach((p) => p.kill()));
run(RELAY_BIN, { PORT, SUPABASE_URL: "" });
run(BRIDGE_BIN, { DAW_BRIDGE_DATA: mkdtempSync(join(tmpdir(), "bridge-")), DAW_BRIDGE_CODE: CODE,
  DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_ORIGINS: new URL(APP).origin });
await sleep(1000);

// The bridge's certificate is trusted on a Mac by "Set up Safari"; here Chromium just accepts it.
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });
await page.goto(`${APP}arrange.html?project=${project}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};

await page.click("#demo");
await until(() => __arrange.model.tracks().length >= 5);
const drums = await page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Drums").id);
await page.click(`.th[data-track="${drums}"] .name`);
// Selecting a track opens its Track View; the toolbar button is only needed if it did not.
if (!(await until(() => !!document.querySelector("[data-fx=connect]"), null, 2000))) await page.click("#fx-toggle");
await page.click("[data-fx=connect]");
ok("asks for the pairing code", await until(() => __arrange.bridge.state === "pairing"));
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
ok("pairs over wss", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.url.startsWith("wss")),
  await page.evaluate(() => `${__arrange.bridge.state} ${__arrange.bridge.url} ${__arrange.bridge.message}`));
ok("lists the bridge's plug-ins", await until(() => __arrange.bridge.plugins.length === 2));

// Insert from the search box.
for (const name of ["Test Delay", "Test Gain"]) {
  await page.click("[data-fx=add]");
  await page.fill("#fx-search", name);
  await page.press("#fx-search", "Enter");
}
const fx = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx.map((s) => s.name), drums);
ok("inserts plug-ins into the track's chain in the project", fx.join() === "Test Delay,Test Gain", fx.join());
ok("the bridge runs the chain", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), drums),
  await page.evaluate((id) => JSON.stringify(__arrange.bridge.chains.get(id)), drums));
ok("latency is reported", await page.evaluate((id) => __arrange.bridge.chains.get(id).latency, drums) === 1000);
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-panel.png") });

// Play: processed audio, no dropouts.
await page.click("#play");
await sleep(3500);
const stats = await page.evaluate(() => ({ links: __arrange.bridge.linkStats, lines: __arrange.bridge.summary() }));
const link = stats.links[0];
ok("plays through the bridge without dropouts", link && link.blocks > 20 && link.dropouts === 0,
  JSON.stringify(link));
console.log(stats.lines.map((l) => `  ${l}`).join("\n"));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-playing.png") });

// Solo the track, then Test Gain to 0: the processed (silent) audio is what plays.
const peak = () => page.evaluate(async () => {
  let m = 0;
  const end = performance.now() + 400;
  while (performance.now() < end) { m = Math.max(m, __arrange.engine.peak(null)); await new Promise((r) => setTimeout(r, 5)); }
  return m;
});
await page.click(`.th[data-track="${drums}"] .solo`);
await sleep(400);
const loud = await peak();
const gainKey = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx[1].key, drums);
await page.click(`[data-fx-slot="${gainKey}"] .nm`);
ok("parameters load", await until(() => document.querySelectorAll(".fx-k [role=slider]").length > 0));
// The wheel over a knob moves it without a click first (as in Live), and the
// plug-in's own text for the new value comes back.
const knob = page.locator(`[data-fx-slot="${gainKey}"] .fx-k [role=slider]`).first();
const before = await knob.getAttribute("aria-valuetext");
await knob.hover();
await page.mouse.wheel(0, -120);
ok("the wheel turns a knob and shows the plug-in's text", await until((args) => {
  const el = document.querySelector(`[data-fx-slot="${args.key}"] .fx-k [role=slider]`);
  return el && el.getAttribute("aria-valuetext") !== args.before;
}, { key: gainKey, before }), `${before} -> ${await knob.getAttribute("aria-valuetext")}`);
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-knobs.png") });
await sleep(600); // the wheel move is written to the project 400 ms after the last notch
await page.evaluate((args) => __arrange.bridge.setParam(args.id, args.key, 0, 0), { id: drums, key: gainKey });
await sleep(800);
const quiet = await peak();
ok("plays the processed audio (gain 0 silences the soloed track)", loud > 0.05 && quiet < 0.001, `peak ${loud.toFixed(3)} -> ${quiet.toFixed(4)}`);

ok("each plug-in card shows its CPU while playing", await until(() => document.querySelectorAll("[data-fx-cpu]").length > 0, null, 4000));

// The settings are saved into the project.
ok("saves the plug-in's settings in the project", await until((args) => {
  const s = __arrange.model.tracks().find((t) => t.id === args.id).fx.find((x) => x.key === args.key);
  return s?.state && atob(s.state).length === 5;
}, { id: drums, key: gainKey }, 6000));

// Racks, as in Live: select both devices, Cmd+G, then the rack's switch turns
// all of it off (the soloed track is heard again, unprocessed).
const delayKey = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx[0].key, drums);
await page.click(`[data-fx-slot="${delayKey}"] .nm`);
await page.click(`[data-fx-slot="${gainKey}"] .nm`, { modifiers: ["Shift"] });
await page.keyboard.press("Control+g");
const rack = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).racks[0], drums);
ok("Cmd+G groups the selected devices into a rack", !!rack && await page.evaluate((args) =>
  __arrange.model.tracks().find((t) => t.id === args.id).fx.every((s) => s.rack === args.rack), { id: drums, rack: rack?.id }));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-rack.png") });
await page.click(`[data-fx-rack="${rack?.id}"] [aria-label^="Turn off"]`);
await sleep(800);
const dry = await peak();
ok("the rack's switch turns its devices off", dry > 0.05, `peak ${dry.toFixed(3)}`);
await page.click(`[data-fx-rack="${rack?.id}"] [aria-label^="Turn on"]`);
// Macros, as in Live: Map, click Test Gain's knob (at 0, silent), leave Map,
// then turn Macro 1 all the way up: the gain follows and the track is heard.
await page.click(`[data-rack-map="${rack?.id}"]`);
await page.click(`[data-fx-slot="${gainKey}"] [data-map-param]`);
ok("Map mode maps a knob to the chosen macro", await until((id) => {
  const r = __arrange.model.tracks().find((t) => t.id === id).racks[0];
  return r?.macros[0].maps.length === 1 && document.querySelector("[data-macro-map]");
}, drums));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-macro-map.png") });
await page.click(`[data-rack-map="${rack?.id}"]`);
await page.focus(`[data-rack-macros="${rack?.id}"] [data-macro="0"] [role=slider]`);
await page.keyboard.press("End");
await sleep(1000);
const turned = await peak();
ok("turning the macro turns the mapped parameter", turned > 0.05, `peak ${turned.toFixed(3)}`);
ok("a macro with one mapping is named after it", await page.evaluate((id) =>
  document.querySelector(`[data-rack-macros="${id}"] [data-macro="0"] button`)?.textContent, rack?.id) === "Gain");
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-macros.png") });
await page.click(`[data-fx-rack="${rack?.id}"] [aria-label^="Fold"]`);
ok("a folded rack lists its devices", await until((id) => {
  const el = document.querySelector(`[data-fx-rack="${id}"]`);
  return el && !el.querySelector("[data-fx-slot]") && el.textContent.includes("Test Delay") && el.textContent.includes("Test Gain");
}, rack?.id));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-rack-folded.png") });
await page.click(`[data-fx-rack="${rack?.id}"] [aria-label^="Unfold"]`);
await page.click(`[data-fx-rack="${rack?.id}"] span.font-medium`);
await page.keyboard.press("Control+Shift+g");
ok("Cmd+Shift+G ungroups", await until((id) => __arrange.model.tracks().find((t) => t.id === id).racks.length === 0, drums));

// Swap, as Live's hot-swap: Test Delay becomes Test Gain in its place.
await page.click(`[data-fx-swap="${delayKey}"]`);
await page.fill("#fx-search", "Test Gain");
await page.keyboard.press("Enter");
ok("the swap button replaces a plug-in in place", await until((id) =>
  __arrange.model.tracks().find((t) => t.id === id).fx.map((s) => s.name).join() === "Test Gain,Test Gain", drums),
  await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx.map((s) => s.name).join(), drums));

// Select a device and press Delete: it's gone; Cmd+Z brings it back.
const fxCount = () => page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx.length, drums);
await page.click(`[data-fx-slot="${gainKey}"] .nm`);
await page.keyboard.press("Delete");
ok("Delete removes the selected plug-in", await until((id) => __arrange.model.tracks().find((t) => t.id === id).fx.length === 1, drums), String(await fxCount()));
await page.keyboard.press("Control+z");
ok("…and undo brings it back", await until((id) => __arrange.model.tracks().find((t) => t.id === id).fx.length === 2, drums), String(await fxCount()));

await page.click("#stop");

// A reload reconnects to the paired bridge by itself: no Connect click, no code.
await page.reload();
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
ok("reconnects after a reload without asking", await until(() => __arrange.bridge.state === "ready", null, 10000),
  await page.evaluate(() => `${__arrange.bridge.state} ${__arrange.bridge.message}`));
await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

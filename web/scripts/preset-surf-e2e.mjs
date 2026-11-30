// Preset surfing on a plug-in card end to end (Leo 2026-11-30; arrange/surf.ts, ui/Surf.tsx): arrange.html in
// headless Chromium, the relay, and daw-bridge-headless with its test plug-ins (Test Gain lists two presets of its
// own, Unity and Half). A step plays in the plug-in only: the project keeps its settings until Keep. Esc goes back
// to the settings from before; Keep writes the sound as one Undo step and keeps Before surfing, which the list
// then offers on top. Takes the card with its list open for the guide (docs/guide/images/surf-list.png).
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        node web/scripts/preset-surf-e2e.mjs http://localhost:4173/ [guide images dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs";

const APP = process.argv[2];
const SHOTS = process.argv[3] ?? null;
const { RELAY_BIN, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... preset-surf-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8095";
const CODE = "246802";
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

const browser = await chromium.launch({ args: ["--ignore-certificate-errors"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 })).newPage();
await page.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};

// The track the project starts with, renamed, its Track View open; pair; Test Gain on it.
const track = await page.evaluate(() => { const id = __arrange.model.tracks()[0].id; __arrange.model.renameTrack?.(id, "Keys"); return id; });
await page.click(`.th[data-track="${track}"] .name`);
await page.waitForSelector("[data-fx=connect]");
await page.click("[data-fx=connect]");
await until(() => __arrange.bridge.state === "pairing");
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
ok("pairs", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.some((p) => p.id === "Test:Bridge:Gain:1")));
await page.click("[data-fx=add]");
await page.fill("#fx-search", "Test Gain");
await page.press("#fx-search", "Enter");
ok("Test Gain runs", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), track));
// Its settings read once (which saves them in the project, by hash), so there is something to go back to.
const key0 = await page.evaluate((id) => __arrange.model.track(id).fx[0].key, track);
const plays = () => page.evaluate(async ({ id, key }) => (await __arrange.bridge.slotState(id, key)).data, { id: track, key: key0 });
const beforeData = await plays();
ok("its settings are saved", await until((id) => !!__arrange.model.track(id).fx[0]?.stateHash, track, 20000));
const slot = () => page.evaluate((id) => { const s = __arrange.model.track(id).fx[0]; return { key: s.key, sh: s.stateHash, st: s.state, preset: s.preset, was: s.was }; }, track);
const before = await slot();
ok("the card has a sound line", await page.$(`[data-surf-line="${before.key}"]`) !== null);

// Open the list: Its Presets lists Unity and Half.
await page.click(`[data-surf-menu="${before.key}"]`);
await page.waitForSelector(`[data-surf-list="${before.key}"]`);
ok("Its Presets lists the plug-in's own, after Before surfing", await until(() => [...document.querySelectorAll("[data-surf-item]")].map((x) => x.getAttribute("data-surf-item")).join() === "Before surfing,Unity,Half"),
  await page.$$eval("[data-surf-item]", (b) => b.map((x) => x.getAttribute("data-surf-item")).join()));

// ↓ ↓ ↓ (past Before surfing and Unity): Half plays in the plug-in; the project hasn't changed.
const names = [];
for (let i = 0; i < 3; i++) {
  await page.keyboard.press("ArrowDown");
  await sleep(250);
  names.push(await page.evaluate((n) => document.querySelector(`[data-surf-name="${n}"]`)?.textContent, before.key));
}
console.log("stepped:", names.join(" → "));
ok("a step plays only for me", await until(({ id, key }) => __arrange.bridge.isSurfing(id, key), { id: track, key: before.key }));
await sleep(300);
const half = await plays();
const playingName = await page.evaluate((n) => document.querySelector(`[data-surf-name="${n}"]`)?.textContent, before.key);
ok("the plug-in has the preset", half !== beforeData, `${playingName}: ${beforeData} → ${half}`);
const mid = await slot();
ok("the project keeps its settings while surfing", mid.sh === before.sh && mid.st === before.st && !mid.preset, `${before.sh} → ${mid.sh}`);

// Esc: back to the settings from before, nothing written.
await page.keyboard.press("Escape");
ok("Esc ends the surf", await until(({ id, key }) => !__arrange.bridge.isSurfing(id, key), { id: track, key: before.key }));
await sleep(300);
ok("…and the sound from before plays again", (await plays()) === beforeData);
const after = await slot();
ok("…and the project never changed", after.sh === before.sh && !after.preset && !after.was, `${before.sh} → ${after.sh}`);

// ‹ › on the line, then Keep: Half goes into the project as one named Undo step, with Before surfing.
await page.click(`[aria-label="Next sound for Test Gain"]`);
await page.click(`[aria-label="Next sound for Test Gain"]`);
await until((n) => document.querySelector(`[data-surf-name="${n}"]`)?.textContent === "Half", before.key);
await page.click(`[data-surf-keep="${before.key}"]`);
ok("Keep writes the sound", await until((id) => __arrange.model.track(id).fx[0].preset?.name === "Half", track));
const kept = await slot();
ok("…as a plug-in's own sound", kept.preset?.factory === true && kept.preset?.id === null);
ok("…with the settings it plays", kept.sh !== before.sh);
ok("…and keeps Before surfing", kept.was?.sh === before.sh, JSON.stringify(kept.was));
const undoName = await page.evaluate(() => __arrange.undo.next());
ok("one Undo step named for it", /Load Preset “Half”/.test(undoName ?? ""), String(undoName));

// The list now offers Before surfing on top; for the guide's picture, surf to Unity with it open.
await page.click(`[data-surf-menu="${before.key}"]`);
await page.waitForSelector(`[data-surf-list="${before.key}"]`);
const top = await page.$$eval("[data-surf-item]", (b) => b.map((x) => x.getAttribute("data-surf-item")));
ok("Before surfing is on top of the list", top[0] === "Before surfing", top.join());
await page.keyboard.press("ArrowUp");
await sleep(300);
if (SHOTS) {
  const card = await page.$(`[data-fx-slot="${before.key}"]`), list = await page.$(`[data-surf-list="${before.key}"]`);
  const a = await card.boundingBox(), b = await list.boundingBox();
  const x = Math.min(a.x, b.x) - 8, y = Math.min(a.y, b.y) - 8;
  await page.screenshot({ path: join(SHOTS, "surf-list.png"), clip: { x, y, width: Math.max(a.x + a.width, b.x + b.width) - x + 8, height: Math.max(a.y + a.height, b.y + b.height) - y + 8 } });
  await page.screenshot({ path: join(SHOTS, "..", "surf-window.png") });
}
await page.keyboard.press("Escape");
ok("Esc from Before surfing's list leaves Half kept", await until((id) => __arrange.model.track(id).fx[0].preset?.name === "Half", track));

// Undo takes the kept sound back out.
const nextUndo = await page.evaluate(() => __arrange.undo.next());
ok("Undo's next step is the kept sound", /Load Preset “Half”/.test(nextUndo ?? ""), String(nextUndo));
await page.evaluate(() => __arrange.undo.undo());
ok("Undo takes it back", await until((id) => !__arrange.model.track(id).fx[0].preset, track));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

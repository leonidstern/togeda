// Togeda Bridge CPU with 8 tracks x 2 test plug-ins (the menu's Run 8 x 2 Test):
// plays for ten seconds and prints the bridge's numbers, including where its
// CPU goes (plug-ins, streaming, the rest). MODE=off bypasses every plug-in.
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        [MODE=off] node web/scripts/bridge-cpu.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const APP = process.argv[2];
const { RELAY_BIN, DATABASE_URL, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !DATABASE_URL || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... bridge-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8092";
const project = randomUUID();
const CODE = "135790";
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

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
const page = await ctx.newPage();
page.on("pageerror", (e) => console.log("error", e.message));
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
await page.waitForSelector("[data-fx=connect]");
await page.click("[data-fx=connect]");
await until(() => __arrange.bridge.state === "pairing");
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length === 2);
await page.click("[data-fx=bridge]"); await page.getByText("Run 8 × 2 Test").click();
await sleep(3000);
const mode = process.env.MODE ?? "on";
if (mode === "off") await page.evaluate(() => { const m = __arrange.model; for (const t of m.tracks()) for (const s of t.fx) m.setFxBypass(t.id, s.key, true); m.doc.commit(); });
await page.click("#play");
await sleep(3000);
await sleep(10000);
console.log((await page.evaluate(() => __arrange.bridge.summary())).join("\n"));
console.log(await page.evaluate(() => __arrange.model.tracks().map((t) => t.fx.length + (t.fx.every((s) => s.bypass) ? "off" : "on")).join(" ")));
process.exit(0);

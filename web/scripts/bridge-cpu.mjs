// Togeda Bridge's plug-in stress test (the Bridge menu's Run Plug-in Stress
// Test: 8 tracks x 2 effects, the headless Bridge's test plug-ins): plays for
// PLAY_S seconds and prints the Bridge's numbers (round trip, dropouts, where
// its CPU goes) and its process's CPU from ps. MODE=off bypasses every
// plug-in. Each step fails with its own name and the Bridge's state, so a
// changed menu or a pairing that never finished says so. It starts its own
// headless Bridge on BRIDGE_PORT (47800, the port pages look for) and stops
// if something already listens there (the Togeda Bridge app: quit it).
// PERF_JSON=<file> adds the numbers to that file.
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        [MODE=off] [PLAY_S=10] [RELAY_PORT=8092] node web/scripts/bridge-cpu.mjs http://localhost:4173/

import { execFileSync, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";
import { metric, record } from "./perf-lib.mjs";

const APP = process.argv[2];
const { RELAY_BIN, DATABASE_URL, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !DATABASE_URL || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... bridge-cpu.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8092";
const BRIDGE_PORT = process.env.BRIDGE_PORT ?? "47800";
const PLAY_S = Number(process.env.PLAY_S ?? 10);
const MODE = process.env.MODE ?? "on";
const project = randomUUID();
const CODE = "135790";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const taken = await new Promise((res) => {
  const s = net.connect(Number(BRIDGE_PORT), "127.0.0.1", () => { s.destroy(); res(true); });
  s.on("error", () => res(false));
});
if (taken) { console.log(`FAIL: port ${BRIDGE_PORT} is in use (the Togeda Bridge app?): quit it, then run this again`); process.exit(1); }

const procs = [];
const run = (cmd, env) => { // its output (the Bridge's log) goes to ours
  const p = spawn(cmd, [], { env: { ...process.env, ...env }, stdio: ["ignore", "inherit", "inherit"] });
  procs.push(p);
  return p;
};
process.on("exit", () => procs.forEach((p) => p.kill()));
procs.push(spawn(RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" }));
const bridge = run(BRIDGE_BIN, { DAW_BRIDGE_DATA: mkdtempSync(join(tmpdir(), "bridge-")), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_PORT: BRIDGE_PORT,
  DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_ORIGINS: new URL(APP).origin });
await sleep(1000);
const cpuSecs = () => execFileSync("ps", ["-o", "cputime=", "-p", String(bridge.pid)], { encoding: "utf8" }).trim().split(":").reduce((a, x) => a * 60 + Number(x), 0);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
const page = await ctx.newPage();
page.on("pageerror", (e) => console.log("error", e.message));
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });

/** One step: waits for what it needs, or ends the run here with the step's name and the Bridge's state. */
const step = async (name, fn) => {
  try {
    await fn();
    console.log(`ok   ${name}`);
  } catch (e) {
    const state = await page.evaluate(() => { const b = window.__arrange?.bridge; return b ? `Bridge ${b.state}${b.message ? ` ("${b.message}")` : ""}, ${b.plugins.length} plug-ins` : "no __arrange"; }).catch(() => "page gone");
    console.log(`FAIL ${name}: ${String(e.message).split("\n")[0]} (${state})`);
    await browser.close().catch(() => {});
    process.exit(1);
  }
};
const wait = (fn, arg, ms = 10000) => page.waitForFunction(fn, arg, { timeout: ms });

await step("open a new project", async () => {
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
  await wait(() => window.__arrange?.status().text === "Saved", null, 20000);
});
await step("load the demo song", async () => {
  await page.click("#demo", { timeout: 5000 });
  await wait(() => __arrange.model.tracks().length >= 5 && __arrange.model.clips().every((c) => !c.blob || __arrange.engine.sources.get(c.blob)), null, 30000);
});
await step("open Drums' Track View", async () => {
  const drums = await page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Drums")?.id);
  if (!drums) throw new Error("the demo song has no Drums track");
  await page.click(`.th[data-track="${drums}"] .name`, { timeout: 5000 });
  await page.waitForSelector("[data-fx=connect]", { timeout: 5000 });
});
await step("Open Togeda Bridge asks for the pairing code", async () => {
  await page.click("[data-fx=connect]", { timeout: 5000 });
  await wait(() => __arrange.bridge.state === "pairing");
});
await step("pair, and the Bridge lists its 2 test plug-ins", async () => {
  await page.fill("#fx-code", CODE, { timeout: 5000 });
  await page.click("[data-fx=pair]", { timeout: 5000 });
  await wait(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length === 2);
});
await step("Bridge menu > Run Plug-in Stress Test", async () => {
  await page.click("[data-fx=bridge]", { timeout: 5000 });
  await page.getByText("Run Plug-in Stress Test", { exact: true }).click({ timeout: 5000 });
});
await step("8 tracks get 2 plug-ins each, all loaded in the Bridge", async () => {
  await wait(() => __arrange.model.tracks().filter((t) => t.fx.length >= 2).length >= 8);
  await wait(() => {
    const ids = __arrange.model.tracks().filter((t) => t.fx.length >= 2).map((t) => t.id);
    return ids.every((id) => { const c = __arrange.bridge.chains.get(id); return c && c.slots.length >= 2 && c.slots.every((s) => s.status === "ok"); });
  }, null, 20000);
});
if (MODE === "off") await page.evaluate(() => { const m = __arrange.model; for (const t of m.tracks()) for (const s of t.fx) m.setFxBypass(t.id, s.key, true); m.doc.commit(); });

const samples = [];
let c0 = 0, w0 = 0;
await step(`play ${PLAY_S} s with audio going through the Bridge`, async () => {
  await page.click("#play", { timeout: 5000 });
  await wait(() => __arrange.bridge.stats() !== null, null, 10000);
  await sleep(2000);
  c0 = cpuSecs(); w0 = Date.now();
  for (let i = 0; i < PLAY_S; i++) {
    await sleep(1000);
    samples.push(await page.evaluate(() => __arrange.bridge.stats()));
  }
});
const psCpu = (100 * (cpuSecs() - c0)) / ((Date.now() - w0) / 1000);
const s = samples.at(-1);
console.log((await page.evaluate(() => __arrange.bridge.summary())).join("\n"));
console.log(await page.evaluate(() => __arrange.model.tracks().map((t) => t.fx.length + (t.fx.every((x) => x.bypass) ? "off" : "on")).join(" ")));
console.log(`Togeda Bridge process (ps, ${PLAY_S} s): ${psCpu.toFixed(1)}% of one core`);
const avg = (k) => { const v = samples.map((x) => x?.[k]).filter((x) => typeof x === "number"); return v.length ? v.reduce((a, b) => a + b, 0) / v.length : null; };
record(MODE === "off" ? "bridge-off" : "bridge", {
  [`bridge${MODE === "off" ? " (bypassed)" : ""}: process CPU`]: metric(psCpu, "% of a core", "lower", 3),
  [`bridge${MODE === "off" ? " (bypassed)" : ""}: plug-in load`]: metric((avg("load") ?? NaN) * 100, "% of real time", "lower", 0.5),
  [`bridge${MODE === "off" ? " (bypassed)" : ""}: round trip p50`]: metric(s?.rtt50, "ms", "lower", 1),
  [`bridge${MODE === "off" ? " (bypassed)" : ""}: round trip max`]: metric(Math.max(...samples.map((x) => x?.rttMax ?? 0)), "ms", "lower", 5),
  [`bridge${MODE === "off" ? " (bypassed)" : ""}: dropouts`]: metric(s?.dropouts, "", "lower", 0),
}, { mode: MODE, playS: PLAY_S, psCpu, last: s, samples });
await browser.close();
process.exit(0);

// A plug-in that stops working (option 14 of the 2026-10-29 performance
// page), end to end: arrange.html in headless Chromium, the relay, and
// daw-bridge-headless whose first Test Delay fails every block from its
// 150th (DAW_BRIDGE_TEST_BREAK). While Drums plays through it, its card
// reads "Stopped working · Plays without it · Reload", the track keeps
// playing through Bridge in time (no dry fallback, no dropout), Reload loads
// it again, and once every Test Delay breaks ("+"), an export with Plug-ins:
// Printed and Commit Track stop and name it. With a folder, saves the user
// guide's plugin-stopped.png.
// Local only (CI's smoke job has no bridge).
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        node web/scripts/plugin-stopped-e2e.mjs http://localhost:4173/ [screenshot dir]
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, DATABASE_URL, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !DATABASE_URL || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... plugin-stopped-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8094";
const CODE = "135246";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const procs = [];
const run = (cmd, env) => { const p = spawn(cmd, [], { env: { ...process.env, ...env }, stdio: ["ignore", "inherit", "inherit"] }); procs.push(p); return p; };
process.on("exit", () => procs.forEach((p) => p.kill()));
run(RELAY_BIN, { PORT, SUPABASE_URL: "" });
const data = mkdtempSync(join(tmpdir(), "bridge-"));
const bridge = (brk) => run(BRIDGE_BIN, { DAW_BRIDGE_DATA: data, DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_FORMATS: "test",
  DAW_BRIDGE_ORIGINS: new URL(APP).origin, DAW_BRIDGE_TEST_BREAK: brk });
let br = bridge("150");
await sleep(1000);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
await page.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));

// Pair from Drums' Track View, then Test Delay (1000 frames of latency) on Drums.
await page.click(`.th[data-track="${ids.Drums}"] .name`);
await page.waitForSelector("[data-fx=connect]");
await page.click("[data-fx=connect]");
await until(() => __arrange.bridge.state === "pairing");
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
ok("pairs with Togeda Bridge", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length === 2));
await page.click("[data-fx=add]");
await page.fill("#fx-search", "Test Delay");
await page.press("#fx-search", "Enter");
ok("Test Delay runs on Drums", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), ids.Drums));
const key = await page.evaluate((id) => __arrange.model.track(id).fx[0].key, ids.Drums);

// Play until it breaks (its 150th block, about 3 s in).
const link = () => page.evaluate((id) => {
  const b = __arrange.bridge, k = b.linkOf(id);
  return { k, stats: b.stats?.() ?? null };
}, ids.Drums);
await page.evaluate(() => { __arrange.locate(0); __arrange.play(); });
const stopped = await until((id) => __arrange.bridge.chains.get(id)?.slots[0]?.status === "stopped", ids.Drums, 15000);
ok("Bridge says the plug-in stopped working", stopped);
const card = page.locator(`[data-fx-badge="${key}"]`);
const text = (await card.innerText().catch(() => "")).replace(/\s+/g, " ").trim();
ok("the card reads Stopped working · Plays without it · Reload", text === "Stopped working · Plays without it · Reload", JSON.stringify(text));
const info = await card.getAttribute("data-info");
ok("the info bar says why", /stopped working in (Togeda Bridge|the Togeda app) \(error -66745 from its render \(test\)\)/.test(info ?? ""), info ?? "");
// It plays through Bridge (the slot passes its delayed dry sound): the track's link stays on, no dropouts.
await sleep(1500);
const l = await link();
const drops = await page.evaluate(() => __arrange.drops.list.filter((d) => d.cause !== "output").length);
ok("the track keeps playing through Bridge, in time, with no dropout", l.k >= 0 && drops === 0, `link ${l.k}, dropout lines ${drops}`);
if (SHOTS) {  // Track View with the card, as the guide shows it
  const box = await page.locator(`[data-fx-slot="${key}"]`).boundingBox(), tv = await page.locator("#bottom").boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + 30);  // the info bar names it
  await page.addStyleTag({ content: "#toast, [role=alert] { visibility: hidden !important; }" });
  await sleep(300);
  await page.screenshot({ path: join(SHOTS, "plugin-stopped.png"), clip: { x: tv.x, y: tv.y, width: Math.min(tv.width, box.x + box.width + 260 - tv.x), height: tv.height } });
}

// Reload: a new one from the project's settings.
await page.click(`[data-fx-reload="${key}"]`);
ok("Reload loads it again", await until((id) => __arrange.bridge.chains.get(id)?.slots[0]?.status === "ok", ids.Drums, 10000));
ok("and the card's warning goes", await until((k) => !document.querySelector(`[data-fx-badge="${k}"]`), key, 4000));
await page.evaluate(() => __arrange.stop());

// Every Test Delay breaks now: an export with Plug-ins: Printed and Commit Track stop and name it.
br.kill();
await sleep(500);
br = bridge("40+");
await sleep(1000);
await page.evaluate(() => __arrange.bridge.connect());
ok("connects to Togeda Bridge again", await until((id) => __arrange.bridge.state === "ready" && __arrange.bridge.chains.get(id)?.slots[0]?.status === "ok", ids.Drums, 15000));
const exp = await page.evaluate(async (drums) => {
  try {
    await __arrange.exportRender({ kind: "stems", mode: "heard", format: "float32", range: "song", plugins: "printed", tracks: [drums], notes: "", gainDb: new Map() });
    return "exported";
  } catch (e) { return e.message; }
}, ids.Drums);
ok("an export that prints it stops and names it", /Test Delay: stopped working \(error -66745 from its render \(test\)\)/.test(exp), exp);
await page.evaluate((id) => __arrange.commit(id), ids.Drums);
// An error stays on screen until closed (role=alert), apart from #toast.
const alerts = () => [...document.querySelectorAll("[role=alert]")].map((e) => e.textContent).join(" | ");
ok("Commit Track stops and names it", await until((f) => new Function(`return ${f}`)()().includes("Couldn't commit Drums: Test Delay: stopped working"), alerts.toString(), 30000),
  await page.evaluate(alerts));
ok("no committed track was made", await page.evaluate(() => !__arrange.model.tracks().some((t) => t.name === "Drums Committed")));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

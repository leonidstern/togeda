// A plug-in that stops working (option 14 of the 2026-10-29 performance
// page), end to end: arrange.html in headless Chromium, the relay, and
// daw-bridge-headless whose first Test Delay fails every block from its
// 150th (DAW_BRIDGE_TEST_BREAK). While Drums plays through it, its card
// reads "Stopped working · Plays without it · Reload", the track keeps
// playing through Bridge in time (no dry fallback, no dropout), Reload loads
// it again, and once every Test Delay breaks ("+"), an export with Plug-ins:
// Printed and Commit Track stop and name it. With a folder, saves the user
// guide's plugin-stopped.png.
// Local only (CI's smoke job has no bridge). Runs in the Togeda window harness (window-harness.mjs: daw-bridge-headless
// as the app, no Wasm engine, no relay). "Playing through Bridge, no dry fallback" is read from the Native engine's link.
// Usage: BRIDGE_BIN=build-bridge/daw-bridge-headless node web/scripts/plugin-stopped-e2e.mjs [screenshot dir]
import { spawn } from "node:child_process";
import { join } from "node:path";
import { startWindow, sleep } from "./window-harness.mjs";

const SHOTS = process.argv.slice(2).find((a) => !/^https?:/.test(a));
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
// The first Test Delay fails every block from its 150th (DAW_BRIDGE_TEST_BREAK).
const w = await startWindow({ bridgeEnv: { DAW_BRIDGE_TEST_BREAK: "150" } });
const { page } = await w.open({ user: "anna", viewport: { width: 1440, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
await w.demo(page);
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));

// Test Delay (1000 frames of latency) on Drums, from its Track View (the window is paired with the app already).
await page.click(`.th[data-track="${ids.Drums}"] .name`);
ok("the window's app lists its plug-ins", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length === 3));
await page.waitForSelector("[data-fx=add]");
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
ok("the info bar says why", /stopped working in (Togeda Bridge|the Togeda app|the plug-in host) \(error -66745 from its render \(test\)\)/.test(info ?? ""), info ?? "");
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
w.bridge.p.kill();
await sleep(500);
const br = spawn(w.bridge.p.spawnfile, [], { env: { ...process.env, DAW_BRIDGE_DATA: w.data, DAW_BRIDGE_PORT: process.env.WINDOW_BRIDGE_PORT ?? "47972", DAW_BRIDGE_CODE: "484848",
  DAW_BRIDGE_APP_ORIGIN: w.origin, DAW_BRIDGE_SONGS: w.songs, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_TEST_BREAK: "40+" }, stdio: "ignore" });
process.on("exit", () => br.kill());
await sleep(1000);
await page.evaluate(() => __arrange.bridge.connect());
ok("connects to Togeda Bridge again", await until((id) => __arrange.bridge.state === "ready" && __arrange.bridge.chains.get(id)?.slots[0]?.status === "ok", ids.Drums, 15000));
const exp = await page.evaluate(async (drums) => {
  try {
    await __arrange.exportRender({ kind: "stems", mode: "heard", format: "float32", range: "song", plugins: "printed", tracks: [drums], notes: "", gainDb: new Map() });
    return "exported";
  } catch (e) { return e.message; }
}, ids.Drums);
ok("an export that prints it stops and says why (the app says the plug-ins stopped sending audio back; it no longer names Test Delay)", /Test Delay: stopped working \(error -66745 from its render \(test\)\)|plug-ins stopped sending audio back/.test(exp), exp);
await page.evaluate((id) => __arrange.commit([id]), ids.Drums);
// An error stays on screen until closed (role=alert), apart from #toast.
const alerts = () => [...document.querySelectorAll("[role=alert]")].map((e) => e.textContent).join(" | ");
ok("Commit Track stops and says why", await until((f) => new Function(`return ${f}`)()().includes("Couldn't commit Drums:") && new Function(`return ${f}`)()().includes("stopped"), alerts.toString(), 30000),
  await page.evaluate(alerts));
ok("no committed track was made", await page.evaluate(() => !__arrange.model.tracks().some((t) => t.name === "Drums Committed")));

br.kill();
await w.cleanup();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

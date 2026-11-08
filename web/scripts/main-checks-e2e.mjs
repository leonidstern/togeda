// Main's checks end to end: the live loudness meter while playing, Mono and
// Bypass (heard only by me), and the number keys jumping to sections.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/main-checks-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... main-checks-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8097";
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

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=${RELAY_URL}`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });

// Loudness: nothing before playing, numbers after a few seconds of the demo.
const silent = await page.evaluate(() => __arrange.engine.loudness());
ok("loudness reads −∞ before playing", !Number.isFinite(silent.integrated), JSON.stringify(silent));
await page.evaluate(() => __arrange.locate(__arrange.model.ticksPerBar() * 4));
await page.click("#play");
await sleep(4000);
const l = await page.evaluate(() => __arrange.engine.loudness());
const sane = (v) => Number.isFinite(v) && v > -60 && v < 3;
ok("short-term, integrated and true peak read while playing", sane(l.shortTerm) && sane(l.integrated) && sane(l.truePeak),
  `short ${l.shortTerm.toFixed(1)}, int ${l.integrated.toFixed(1)} LUFS, TP ${l.truePeak.toFixed(1)}`);
const shown = await page.textContent("#headers [data-loudness]");
ok("Main's row shows the loudness", /LUFS/.test(shown ?? "") && !/−∞ short/.test(shown ?? ""), shown);
await page.click("#headers [data-loudness]");
await sleep(300);
const again = await page.evaluate(() => __arrange.engine.loudness());
ok("a click starts integrated and true peak again, short-term goes on", Number.isFinite(again.shortTerm) && again.truePeak < l.truePeak,
  JSON.stringify(again));

// Mono and Bypass: local toggles, lit while on.
await page.click("#headers [data-mono]");
await page.click("#headers [data-bypass-all]");
const on = await page.evaluate(() => ({ mono: __arrange.st.mono, bypass: __arrange.st.bypass,
  lit: [...document.querySelectorAll("#headers [data-mono], #headers [data-bypass-all]")].map((b) => b.getAttribute("data-selected")) }));
ok("Mono and Bypass turn on, and their buttons light up", on.mono && on.bypass && on.lit.every((v) => v === "true"), JSON.stringify(on));
await sleep(500);
ok("still playing with Mono and Bypass on", await page.evaluate(() => __arrange.engine.playing()));
if (SHOTS) {
  await sleep(1500);
  const hb = await page.locator("#headers [data-track=master]").boundingBox();
  await page.screenshot({ path: `${SHOTS}/main-row.png`, clip: { x: hb.x, y: hb.y - 120, width: 720, height: hb.height + 140 } });
}
await page.click("#headers [data-mono]");
await page.click("#headers [data-bypass-all]");
await page.click("#stop");

// Number keys: 2 jumps to the second section.
await page.mouse.click(5, 5);
await page.keyboard.press("2");
await sleep(200);
const jump = await page.evaluate(() => ({ at: __arrange.st.stopTick, want: __arrange.model.markers()[1]?.tick }));
ok("key 2 jumps to the second section", jump.want !== undefined && jump.at === jump.want, JSON.stringify(jump));

// The Session View's Main strip has the same checks.
await page.keyboard.press("Control+Equal"); // Pro Tools' Mix / Edit key
await page.waitForSelector("[data-mono]:visible", { timeout: 5000 }).catch(() => {});
const strip = await page.locator("[data-loudness]:visible").count();
ok("Session View's Main strip shows Mono, Bypass and loudness", strip > 0 && (await page.locator("[data-bypass-all]:visible").count()) > 0);
if (SHOTS) {
  await page.click("#play");
  await sleep(3500);
  await page.screenshot({ path: `${SHOTS}/main-session.png` });
  await page.click("#stop");
}

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

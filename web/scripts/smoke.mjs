// Staging smoke test: opens the check page (/check.html) in headless Chromium and fails
// unless the page is cross-origin isolated, the api and relay answer, and
// the Wasm engine renders audio on its worklet thread.
// Usage: node web/scripts/smoke.mjs https://browser-daw-staging.pages.dev
import { chromium } from "playwright";

const url = process.argv[2];
if (!url) throw new Error("usage: smoke.mjs <url>");

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const page = await browser.newPage();
page.on("pageerror", (e) => console.log(`pageerror: ${e}`));
await page.goto(new URL("check.html", url.endsWith("/") ? url : `${url}/`).href);
await page.waitForSelector("#play:not([disabled])", { timeout: 20000 });
await page.click("#play");
await page.waitForFunction(
  () => document.querySelector('[data-check="engine"] .detail')?.textContent?.includes("rendered"),
  null,
  { timeout: 10000 },
);
const checks = await page.$$eval(".checks li", (lis) =>
  lis.map((li) => ({ name: li.dataset.check, ok: li.dataset.ok === "true", text: li.textContent })),
);
await browser.close();

let failed = false;
for (const c of checks) {
  console.log(`${c.ok ? "ok  " : "FAIL"} ${c.text}`);
  // Sign-in needs a real email round trip, so it is not part of the gate.
  if (!c.ok && c.name !== "auth") failed = true;
}
process.exit(failed ? 1 : 0);

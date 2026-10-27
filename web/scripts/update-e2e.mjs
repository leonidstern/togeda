// The update bar (src/update.ts): a newer build shows "A new version" with
// Later and Reload; a page the services turn away (version.json protocol,
// relay close 4426, api 426) shows "Reload to keep working" for good.
// No services needed: the relay and api are stood in for.
// Usage: pnpm build && pnpm preview & node scripts/update-e2e.mjs http://localhost:4173/ [screenshot dir]
import { randomUUID } from "node:crypto";
import { chromium } from "playwright";

const app = process.argv[2] ?? "http://localhost:4173/";
const shots = process.argv[3];
const browser = await chromium.launch();
let failed = false;
const check = (ok, what) => { console.log(`${ok ? "ok  " : "FAIL"} ${what}`); if (!ok) failed = true; };

async function open({ version, relayClose, api426 } = {}) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  page.on("pageerror", (e) => console.log(`pageerror: ${e}`));
  if (version) await page.route("**/version.json", (r) => r.fulfill({ json: version }));
  await page.routeWebSocket(/\/v1/, (ws) => { if (relayClose) ws.close({ code: relayClose, reason: "reload" }); });
  if (api426) await page.route("http://localhost:8081/**", (r) => r.fulfill({ status: 426, json: { error: "reload" } }));
  await page.goto(`${app}p/${randomUUID()}?dev_user=anna&relay=ws://localhost:8080/v1`);
  await page.waitForSelector("#canvas");
  return page;
}
const bar = (page) => page.$eval("#update-bar", (el) => ({ state: el.dataset.state, text: el.textContent })).catch(() => null);
const focus = (page) => page.evaluate(() => dispatchEvent(new Event("focus")));

// A newer build: the bar, Later hides it, a reload loads the new page.
{
  const own = await open();
  const build = await own.$eval('meta[name="togeda-build"]', (m) => m.content);
  check(/^[0-9a-f]{12}$/.test(build), `page knows its build (${build})`);
  await focus(own);
  await own.waitForTimeout(500);
  check((await bar(own)) === null, "same build: no bar");
  await own.close();

  const page = await open({ version: { build: "000000000000", protocol: 1 } });
  await focus(page);
  await page.waitForSelector("#update-bar[data-state=new]", { timeout: 5000 });
  check(true, "newer build: bar shows");
  if (shots) await page.screenshot({ path: `${shots}/update-new.png`, clip: { x: 0, y: 0, width: 1440, height: 84 } });
  await page.click("#update-bar [data-later]");
  check((await bar(page)) === null, "Later hides it");
  await page.close();

  const again = await open({ version: { build: "000000000000", protocol: 1 } });
  await focus(again);
  await again.waitForSelector("#update-bar[data-state=new]");
  const nav = again.waitForEvent("framenavigated");
  await again.click("#update-bar [data-reload]");
  await nav;
  check(true, "Reload reloads the page");
  await again.close();
}

// Pages the services turn away.
for (const [what, opts] of [
  ["version.json protocol 2", { version: { build: "000000000000", protocol: 2 } }],
  ["relay closes with 4426", { relayClose: 4426 }],
  ["api answers 426", { api426: true }],
]) {
  const page = await open(opts);
  await focus(page);
  const ok = await page.waitForSelector("#update-bar[data-state=reload]", { timeout: 8000 }).then(() => true, () => false);
  check(ok, `${what}: "Reload to keep working"`);
  check(!(await page.$("#update-bar [data-later]")), `${what}: no Later`);
  if (ok && shots && opts.relayClose) await page.screenshot({ path: `${shots}/update-reload.png`, clip: { x: 0, y: 0, width: 1440, height: 84 } });
  await page.close();
}

await browser.close();
process.exit(failed ? 1 : 0);

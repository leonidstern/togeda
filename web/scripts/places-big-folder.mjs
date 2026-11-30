// Places with a big folder (Leo 2026-10-27: the page hung after adding one).
// Fakes the folder picker with a folder in the page's private file system (a
// real FileSystemDirectoryHandle): N files plus a subfolder of N more. Before
// the fix, 10,000 files froze the page 1-2 s per open and ~1 s on each redraw.
// Usage: node web/scripts/places-big-folder.mjs http://localhost:4173/ [N | screenshot dir] [screenshot.png]
// (local-tests.sh passes its screenshots folder second: the picture goes there as places-big-folder.png.)
import { chromium } from "playwright";
const APP = process.argv[2], second = process.argv[3];
const N = second && /^\d+$/.test(second) ? Number(second) : 5000;
const SHOT = process.argv[4] ?? (second && !/^\d+$/.test(second) ? `${second}/places-big-folder.png` : "/tmp/places.png");
const API = "http://localhost:8081";
const { id } = await fetch(`${API}/v1/projects`, { method: "POST", headers: { "X-Dev-User": "anna", "Content-Type": "application/json" }, body: JSON.stringify({ name: "Places hang" }) }).then((r) => r.json());
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 860 } });
page.on("pageerror", (e) => console.log("error", e.message));
await page.addInitScript(() => {
  window.__long = [];
  new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push(e.duration); }).observe({ type: "longtask", buffered: true });
  window.showDirectoryPicker = async () => (await navigator.storage.getDirectory()).getDirectoryHandle("Samples");
});
await page.goto(`${APP}p/${id}?dev_user=anna`);
await page.waitForFunction(() => window.__arrange?.status().joined, null, { timeout: 20000 });
await page.evaluate(async (n) => {
  const root = await navigator.storage.getDirectory();
  const d = await root.getDirectoryHandle("Samples", { create: true });
  const sub = await d.getDirectoryHandle("Loops", { create: true });
  const jobs = [];
  for (let i = 0; i < n; i++) jobs.push(d.getFileHandle(`kick_${i}.wav`, { create: true }), sub.getFileHandle(`loop_${i}.wav`, { create: true }));
  await Promise.all(jobs);
}, N);
await page.mouse.click(900, 300);
await page.click("[data-section=places]");
await page.evaluate(() => { window.__long = []; });
const t0 = Date.now();
await page.click("text=Add Folder…");
const listH = () => page.evaluate(() => document.getElementById("browser-list").scrollHeight);
await page.waitForFunction(() => document.getElementById("browser-list").scrollHeight > 5000, null, { timeout: 120000 }).catch(() => console.log("never opened"));
console.log(`add and open: ${Date.now() - t0} ms, list ${await listH()} px, ${await page.locator("#browser [role=option]").count()} rows drawn`);
const t3 = Date.now();
await page.click("[aria-label='Expand Loops']");
// Open, the subfolder's N rows (41 px each) come under the first N.
await page.waitForFunction((n) => document.getElementById("browser-list").scrollHeight > 41 * 1.5 * n, N, { timeout: 120000 }).catch(() => console.log("sub never opened"));
console.log(`open sub: ${Date.now() - t3} ms, list ${await listH()} px, ${await page.locator("#browser [role=option]").count()} rows drawn`);
// Rows sit where they would without windowing: scroll far down and look.
const probe = await page.evaluate(async (n) => {
  const l = document.getElementById("browser-list");
  l.scrollTop = 29 * Math.floor(n * 1.5);
  await new Promise((r) => setTimeout(r, 200));
  const rows = [...l.querySelectorAll("[role=option]")];
  const lt = l.getBoundingClientRect().top;
  const r = rows.find((x) => x.getBoundingClientRect().top - lt >= 0);
  return { text: r?.innerText.split("\n")[0], at: r && Math.round(r.getBoundingClientRect().top - lt + l.scrollTop) };
}, N);
console.log("probe", JSON.stringify(probe));
let failed = 0;
const check = (name, cond, detail) => { if (!cond) failed++; console.log(`${cond ? "PASS" : "FAIL"} ${name}: ${detail}`); };
check("rows sit where they would without windowing", /^kick_\d+$/.test(probe.text) && probe.at === 58 + 41 * N + 41 * Number(probe.text.slice(5)), JSON.stringify(probe)); // two 28 px folder rows, then 40 px file rows, 1 px apart
const long = await page.evaluate(() => window.__long);
check("adding and opening never blocks for 400 ms", Math.max(0, ...long) < 400, `${long.length} long tasks, max ${Math.max(0, ...long).toFixed(0)} ms`);
// Ordinary use with the list open: move over the timeline, click, play.
await page.evaluate(() => { window.__long = []; });
const t2 = Date.now();
for (let i = 0; i < 30; i++) await page.mouse.move(600 + i * 10, 300 + (i % 5) * 20);
await page.keyboard.press("Space"); await page.waitForTimeout(3000); await page.keyboard.press("Space");
await page.locator("#browser [role=option]").nth(5).click();
const l2 = await page.evaluate(() => window.__long);
check("playing and moving around never blocks for 400 ms", Math.max(0, ...l2) < 400, `${l2.length} long tasks, max ${Math.max(0, ...l2).toFixed(0)} ms`);
// Keys: Down 60 times from the top keeps the chosen row drawn and in view.
await page.evaluate(() => { document.getElementById("browser-list").scrollTop = 0; });
await page.locator("#browser [role=option]").nth(2).click();
for (let i = 0; i < 60; i++) await page.keyboard.press("ArrowDown");
const keys = await page.evaluate(() => {
  const l = document.getElementById("browser-list"), r = l.querySelector("[aria-selected=true]");
  if (!r) return "nothing selected drawn";
  const a = r.getBoundingClientRect(), b = l.getBoundingClientRect();
  return { row: r.innerText.split("\n")[0], inView: a.top >= b.top && a.bottom <= b.bottom };
});
check("Down 60 times keeps the chosen row in view", keys.inView && keys.row === "loop_60", JSON.stringify(keys));
await page.screenshot({ path: SHOT });
await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

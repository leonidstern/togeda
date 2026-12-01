// Opening a project in the Mac app loads its plug-ins first (Leo 2026-11-28: the demo score's
// 11 Omnisphere made the window stutter for seconds after it opened). In the real app, hidden and
// silent (DAW_HEADLESS, no audio out), with the test plug-ins made slow to restore their settings
// (DAW_BRIDGE_TEST_STATE_MS, like an instrument loading samples):
//   - the loader stays up and counts the plug-ins ("Loading plug-ins: 3 of 8"), its bar filling;
//   - the arrangement shows only once every plug-in has loaded;
//   - the window answers all the while: settings restore off the app's main thread
//     (native/services/Bridge.cpp SetUps), so no round trip to the page waits for them;
//   - a project file opened from the Finder switches in the page (no reload), the loader up at once.
//
// Usage: TOGEDA_APP=build-bridge/Togeda.app node web/scripts/app-e2e/plugins-first-e2e.mjs
// (web/dist built; no local stack needed: the project is only on this computer).
Object.assign(process.env, { DAW_HEADLESS: "1", DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_TEST_STATE_MS: process.env.DAW_BRIDGE_TEST_STATE_MS ?? "700" });
const { app, appBinary } = await import("../app/driver.mjs");
const { AppContext } = await import("../app/page.mjs");
if (!appBinary()) { console.log("SKIP plugins-first-e2e: TOGEDA_APP isn't a local build of the Togeda app"); process.exit(0); }

const N = 8, STATE_MS = Number(process.env.DAW_BRIDGE_TEST_STATE_MS);
let failures = 0;
const ok = (what, cond, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail !== "" ? ` (${detail})` : ""}`); if (!cond) failures++; return !!cond; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (page, fn, arg, ms = 20000) => { try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; } };

const ctx = await new AppContext({ viewport: { width: 1200, height: 760 } }).init();
const page = ctx.page;
const a = await app();
try {
  ok("the window opens a project on this computer", await until(page, () => window.__arrange?.status().text === "Only on this computer", null, 40000));
  await sleep(1500); // the demo may open once more
  await until(page, () => window.__arrange?.status().text === "Only on this computer", null, 20000);
  // N tracks, each with a Test Gain that has saved settings (Test Gain at 1.0).
  await page.evaluate((n) => {
    const m = window.__arrange.model;
    for (let i = 0; i < n; i++) {
      const t = m.addTrack(`Slow ${i + 1}`);
      m.addFx(t, { key: `slow${i}`, plugin: "Test:Bridge:Gain:1", name: "Test Gain", vendor: "DAW Bridge", format: "Test" });
      m.setFxState(t, `slow${i}`, "Test:Bridge:Gain:1", "AACAPwA=", []);
    }
  }, N);
  const allOk = (n) => { let k = 0; for (const c of window.__arrange.bridge.chains.values()) for (const s of c.slots) if (/^slow/.test(s.key) && s.status === "ok") k++; return k === n; };
  ok("the plug-ins load in the open project", await until(page, allOk, N, 30000));
  await page.evaluate(() => window.__arrange.sync.flush());
  await sleep(500);

  // Open it again (a reload opens the project from scratch, as opening it from Projects does).
  const t0 = Date.now();
  const pings = [];
  let stop = false;
  const pinger = (async () => { while (!stop) { const s = Date.now(); const v = await a.call("eval", { js: `return JSON.stringify({ boot: !!document.getElementById("boot"), text: document.querySelector("#boot [data-progress], #loading [data-progress]")?.textContent ?? "", bar: document.querySelector("#boot [data-bar] > div, #loading [data-bar] > div")?.style.width ?? "" })` }, 30000).catch(() => null);
    const o = typeof v === "string" ? JSON.parse(v) : v; if (o) pings.push({ at: s - t0, rtt: Date.now() - s, ...o }); await sleep(25); } })();
  await a.call("reload");
  let shown = 0;
  for (let i = 0; i < 600 && !shown; i++) { await sleep(50); const p = pings.at(-1); if (p && !p.boot && pings.some((x) => x.boot)) shown = p.at; }
  const loadedAtShow = await page.evaluate(allOk, N).catch(() => false);
  stop = true;
  await pinger;
  const counting = pings.filter((p) => p.boot && /Loading plug-ins/.test(p.text));
  const texts = [...new Set(counting.map((p) => p.text))];
  const bars = [...new Set(counting.map((p) => p.bar))];
  ok("the loader counts the plug-ins", texts.length >= 2 && texts.every((t) => new RegExp(`of ${N}\\b`).test(t)), texts.join(" | "));
  ok("its bar fills", bars.length >= 2, bars.join(" "));
  ok("the arrangement shows once every plug-in has loaded", !!shown && loadedAtShow, `shown at ${shown} ms`);
  // Their settings restore 4 at a time, never on the main thread: before, they took N × STATE_MS there in a row.
  const worst = Math.max(0, ...counting.map((p) => p.rtt));
  ok("the window answers while they load", worst < Math.min(300, STATE_MS / 2), `worst round trip ${worst} ms while counting; ${N} × ${STATE_MS} ms of settings`);

  // Opening a project file (Finder, Open Recent, the Dock) switches in this page, no reload (Leo 2026-11-28,
  // "cant be in place?"), with the loader from the moment the file is there and the count as before.
  const slowProject = await page.evaluate(() => window.__arrange.project());
  const bytes = await page.evaluate(async () => Array.from(await window.__arrange.songFileBytes()));
  const { writeFileSync, mkdirSync } = await import("node:fs");
  const { join } = await import("node:path");
  const dir = join(a.dir, "Opened");
  mkdirSync(dir, { recursive: true });
  const file = join(dir, "Slow.togeda");
  writeFileSync(file, Buffer.from(bytes));
  await page.menu("File/New Project");
  ok("File › New Project opens in place", await until(page, (prev) => window.__arrange.project() !== prev && !document.querySelector("#loading"), slowProject, 30000));
  await page.evaluate(() => { window.__samePage = true; });
  const seen = [];
  let watching = true;
  const watcher = (async () => { while (watching) { const v = await a.call("eval", { js: `return JSON.stringify({ loader: !!document.querySelector("#loading, #boot"), text: document.querySelector("#loading [data-progress]")?.textContent ?? "", same: !!window.__samePage, project: window.__arrange?.project?.() ?? null })` }, 30000).catch(() => null);
    const o = typeof v === "string" ? JSON.parse(v) : v; if (o) seen.push({ at: Date.now(), ...o }); await sleep(25); } })();
  const t1 = Date.now();
  await a.call("openFiles", { paths: [file] });
  const back = await until(page, (id) => window.__arrange.project() === id && !document.querySelector("#loading"), slowProject, 40000);
  watching = false;
  await watcher;
  const firstLoader = seen.find((x) => x.loader);
  ok("a project file opens that project", back);
  ok("in the same page (no reload)", seen.length > 0 && seen.every((x) => x.same), `${seen.filter((x) => !x.same).length} of ${seen.length} looks were a new page`);
  ok("the loader shows at once", !!firstLoader && firstLoader.at - t1 < 500, firstLoader ? `${firstLoader.at - t1} ms` : "never");
  ok("and counts its plug-ins", seen.some((x) => new RegExp(`of ${N}\\b`).test(x.text)), [...new Set(seen.map((x) => x.text).filter(Boolean))].join(" | "));
} finally {
  await a.quit();
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

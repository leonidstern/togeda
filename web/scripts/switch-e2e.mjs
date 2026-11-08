// Opening another project in the same page (main.tsx switchProject): the
// browser panel stays mounted, the page doesn't load again, the new project
// syncs both ways, undo is the new project's own, and Back/Forward step
// between the two. Uses the api and relay the app was built for (dev sign-in).
// Usage: node web/scripts/switch-e2e.mjs http://localhost:4173/

import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: switch-e2e.mjs <app url>");
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const api = (path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "X-Dev-User": "anna", "Content-Type": "application/json" }, body: body && JSON.stringify(body),
}).then((r) => r.json());

const { id: A } = await api("/v1/projects", "POST", { name: "Switch A" });
const { id: B } = await api("/v1/projects", "POST", { name: "Switch B" });

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const open = async (id) => {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 } })).newPage();
  page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
  await page.goto(`${APP}p/${id}?dev_user=anna`);
  await page.waitForFunction(() => window.__arrange?.status().joined, null, { timeout: 20000 });
  return page;
};
const until = async (page, fn, arg, ms = 10000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
const tracks = (page) => page.evaluate(() => __arrange.model.tracks().map((t) => t.name));

const p1 = await open(A);
await p1.mouse.click(900, 300); // audio unlock
await p1.click("#demo");
ok("A: the demo song loads", await until(p1, () => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, 15000));
const aTracks = await tracks(p1);
await p1.evaluate(() => { window.__samePage = true; document.querySelector("#browser").dataset.kept = "1"; });

const p2 = await open(B);
const bTracks = await tracks(p2);

// Open B from the Projects section.
await p1.click("[data-section=projects]");
await p1.locator("#browser [role=option]").filter({ hasText: "Switch B" }).first().click();
ok("B opens in the same page", await until(p1, (b) => __arrange.project() === b && __arrange.status().joined, B, 20000));
const same = await p1.evaluate(() => ({ page: window.__samePage === true, panel: document.querySelector("#browser")?.dataset.kept === "1",
  section: document.querySelector("[data-section][aria-current]")?.dataset.section, path: location.pathname }));
ok("no page load: the browser panel stays as it was, the address changes", same.page && same.panel && same.section === "projects" && same.path.endsWith(`/p/${B}`), JSON.stringify(same));
const twice = await p1.evaluate(() => ["#toolbar", "#info-bar", "#bottom", "#headers", "#browser", "#canvas"].filter((q) => document.querySelectorAll(q).length > 1));
ok("each panel once: the old project's toolbar, headers and info bar are gone", twice.length === 0, twice.join());
ok("the toolbar names B", await until(p1, () => document.querySelector("#project-name")?.textContent === "Switch B"));
ok("B's tracks, none of A's", JSON.stringify(await tracks(p1)) === JSON.stringify(bTracks) && await p1.evaluate(() => __arrange.model.clips().length) === 0,
  `${(await tracks(p1)).join()} vs ${bTracks.join()}`);
ok("the timeline shows B", await until(p1, () => __arrange.scene().clips.length === 0));

// Edits go both ways in B.
await p1.click("#add-track");
ok("an edit in the switched page reaches B", await until(p2, (n) => __arrange.model.tracks().length === n + 1, bTracks.length));
await p2.click("#add-track");
ok("an edit in B reaches the switched page", await until(p1, (n) => __arrange.model.tracks().length === n + 2, bTracks.length));
// Undo is B's own: one step takes back this page's track, and nothing from A comes back.
await p1.evaluate(() => document.activeElement?.blur());
await p1.keyboard.press("ControlOrMeta+z"); // Cmd+Z on a Mac
await p1.waitForTimeout(500);
const afterUndo = await p1.evaluate(() => ({ n: __arrange.model.tracks().length, clips: __arrange.model.clips().length }));
ok("undo takes back only this page's edit in B", afterUndo.n === bTracks.length + 1 && afterUndo.clips === 0, JSON.stringify(afterUndo));

// Back to A, then Forward to B.
await p1.goBack();
ok("Back opens A again in the same page", await until(p1, (a) => __arrange.project() === a && __arrange.status().joined, A, 20000));
ok("A is as it was, its waveforms drawn", JSON.stringify(await tracks(p1)) === JSON.stringify(aTracks)
  && await until(p1, () => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, 15000));
await p1.goForward();
ok("Forward opens B again", await until(p1, (b) => __arrange.project() === b && __arrange.status().joined, B, 20000)
  && await until(p1, (n) => __arrange.model.tracks().length === n, bTracks.length + 1));
ok("still the same page", await p1.evaluate(() => window.__samePage === true));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

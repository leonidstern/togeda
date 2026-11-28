// Session View clicks and drags end to end: a click on a clip shows its Clip
// View (also from the Track View or with the Detail View hidden), and a clip
// dragged onto another clip swaps places with it instead of deleting it.
// Local only (UI tests stay out of CI).
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/session-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... session-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8104";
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
await page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "session");
await page.evaluate(() => __arrange.session.fromSections());
await page.waitForSelector("#session [data-lclip]");

const slot = (track, scene) => page.locator(`#session [data-slot="${track}/${scene}"]`);
const at = (track, scene) => page.evaluate(([t, s]) => __arrange.session.data.at(t, s)?.id ?? null, [track, scene]);
const shown = async () => { await sleep(200); return page.evaluate(() => ({ hidden: __arrange.st.detailHidden, fx: __arrange.st.fx, sel: __arrange.st.sessionSel,
  head: document.querySelector("#bottom")?.querySelector(".h-bar")?.textContent ?? "" })); };
const { tracks, scenes } = await page.evaluate(() => ({
  tracks: __arrange.model.tracks().map((t) => t.id), scenes: __arrange.session.data.scenes().map((s) => s.id) }));
const drums = tracks[0];
const [s1, s2] = [scenes[1], scenes[2]];
const a = await at(drums, s1), b = await at(drums, s2);
ok("the demo's drums have clips in two scenes", !!a && !!b && a !== b);

// 1. A click shows the clip in the Clip View; from the Track View, Track stays (Leo 2026-11-28, "remember if we in track or clip mode").
await page.click("#detail-track");
await slot(drums, s1).click({ position: { x: 80, y: 30 } });
let s = await shown();
ok("from the Track View a click keeps the Track View, on the clip's track", s.sel.join() === a && s.fx && !s.hidden
  && await page.evaluate((t) => __arrange.st.selectedTrack === t, drums), JSON.stringify(s));
await page.click("#detail-clip");
s = await shown();
ok("Clip shows the selected clip", s.sel.join() === a && !s.fx && !s.hidden && /Session clip on/.test(s.head), JSON.stringify(s));

// 2. With the Detail View hidden, a click brings it back on the Clip View.
await page.click("#detail-hide");
ok("the Detail View hides", (await shown()).hidden);
await slot(drums, s2).click({ position: { x: 80, y: 30 } });
s = await shown();
ok("a click with the Detail View hidden opens it on the clip", s.sel.join() === b && !s.hidden && !s.fx && /Session clip on/.test(s.head), JSON.stringify(s));
if (SHOTS) await page.screenshot({ path: `${SHOTS}/session-clip-view.png` });

/**
 * A drag from one slot to another, with the target scrolled into view first: dragTo scrolls between the
 * press and the move, and the browser then drags whatever slot is under the pointer.
 */
async function drag(from, to) {
  await to.scrollIntoViewIfNeeded();
  const f = await from.boundingBox(), t = await to.boundingBox();
  await page.mouse.move(f.x + 80, f.y + 15);
  await page.mouse.down();
  await page.mouse.move(t.x + 80, t.y + 15, { steps: 8 });
  await page.mouse.up();
}

// 3. Dragging a clip onto another clip swaps them.
await drag(slot(drums, s1), slot(drums, s2));
await sleep(300);
const after = [await at(drums, s1), await at(drums, s2)];
ok("a clip dragged onto another swaps places with it", after[0] === b && after[1] === a, JSON.stringify({ a, b, after }));
ok("the dragged clip stays selected", (await shown()).sel.join() === a);
await page.keyboard.press("ControlOrMeta+z");
await sleep(300);
ok("one undo puts both back", (await at(drums, s1)) === a && (await at(drums, s2)) === b);

// The arrows scroll to the slot they select, clear of the column heads and the mixer (Leo 2026-10-29).
await page.evaluate(() => { document.querySelector("#session-grid").parentElement.parentElement.scrollTop = 0; });
await slot(drums, scenes[0]).click({ position: { x: 80, y: 20 } });
for (let i = 1; i < scenes.length; i++) await page.keyboard.press("ArrowDown");
await sleep(200);
const seen = await page.evaluate(([t, sc]) => {
  const box = document.querySelector("#session-grid").parentElement.parentElement, r = document.querySelector(`#session [data-slot="${t}/${sc}"]`).getBoundingClientRect();
  const head = box.querySelector(".sticky.top-0").getBoundingClientRect(), foot = box.querySelector(".sticky.bottom-0").getBoundingClientRect();
  return { at: __arrange.st.slot?.scene === sc, top: Math.round(r.top - head.bottom), bottom: Math.round(foot.top - r.bottom) };
}, [drums, scenes.at(-1)]);
ok("the arrows scroll to the slot they select, above the mixer", seen.at && seen.top >= 0 && seen.bottom >= 0, JSON.stringify(seen));

// 4. Dragging onto an empty slot still just moves.
const empty = await page.evaluate(([t, sc]) => sc.find((x) => !__arrange.session.data.at(t, x)) ?? null, [tracks[4], scenes]);
const g = empty && await page.evaluate(([t, sc]) => sc.map((x) => __arrange.session.data.at(t, x)?.id).find(Boolean), [tracks[4], scenes]);
if (empty && g) {
  const from = await page.evaluate(([id]) => __arrange.session.data.clips().find((c) => c.id === id).scene, [g]);
  await drag(slot(tracks[4], from), slot(tracks[4], empty));
  await sleep(300);
  ok("a clip dragged onto an empty slot moves there", (await at(tracks[4], empty)) === g && !(await at(tracks[4], from)));
}

// 5. Empty slots run down to the mixer, and a drop there adds a scene (Live).
await page.click("#detail-hide");
await sleep(300);
const fill = await page.evaluate(() => {
  const f = document.querySelector("#session [data-fill]")?.getBoundingClientRect(), s = document.querySelector("#session [data-lstop]")?.getBoundingClientRect();
  return f && s ? { h: Math.round(f.height), gap: Math.round(s.top - f.bottom) } : null;
});
ok("the empty slots fill down to the Stop buttons on the mixer", !!fill && fill.h > 40 && fill.gap <= 4, JSON.stringify(fill));
const nScenes = scenes.length;
{
  const from = await slot(drums, s1).boundingBox(), to = await page.locator(`#session [data-fill="${drums}"]`).boundingBox();
  await page.mouse.move(from.x + 80, from.y + 30);
  await page.mouse.down();
  await page.mouse.move(to.x + 60, to.y + 10, { steps: 8 });
  await page.mouse.up();
}
await sleep(300);
const now = await page.evaluate(() => __arrange.session.data.scenes().map((s) => s.id));
ok("a clip dropped on the empty slots below goes into a new scene", now.length === nScenes + 1 && (await at(drums, now.at(-1))) === a, `${nScenes} → ${now.length}`);
if (SHOTS) await page.screenshot({ path: `${SHOTS}/session-columns.png` });

// Tab switches Arrangement and Session View in every key set (Leo 2026-11-28), even after a click
// on a slot; in a text field it stays the field's.
const view = () => page.evaluate(() => document.querySelector("button[data-view]")?.dataset.view);
await slot(drums, now[0]).click();
await page.keyboard.press("Tab");
await sleep(200);
ok("Tab after a click on a slot goes to the Arrangement", (await view()) === "arrange", await view());
await page.keyboard.press("Tab");
await sleep(200);
ok("Tab again comes back to Session View", (await view()) === "session", await view());
await page.evaluate(() => { const i = document.createElement("input"); i.id = "tab-probe"; document.body.append(i); i.focus(); });
await page.keyboard.press("Tab");
await sleep(200);
ok("Tab in a text field leaves the view alone", (await view()) === "session", await view());
await page.evaluate(() => document.getElementById("tab-probe")?.remove());

await browser.close();
if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all passed");
process.exit(0);

// Retakes the user guide's Arrangement, Clip View, Export, Share, Mixer and
// Session View pictures
// (docs/guide/images) on the local stack: Anna's "Night Drive" demo song with
// Ben in it, at 1440x860, 2x. Run after a change to what they show.
// Usage: node web/scripts/guide-shots.mjs http://localhost:4173/ [out dir] (API on :8081)

import { randomUUID } from "node:crypto";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const APP = process.argv[2] ?? "http://localhost:4173/";
const OUT = process.argv[3] ?? fileURLToPath(new URL("../../docs/guide/images/", import.meta.url));
const API = process.env.API_URL ?? "http://localhost:8081";
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "X-Dev-User": user, "X-Daw": "1", "Content-Type": "application/json" }, body: body && JSON.stringify(body),
});
const project = randomUUID();
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const open = async (user) => {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
  page.on("pageerror", (e) => console.log(user, "error", e.message));
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
};

const A = await open("anna");
await A.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
await A.click("#demo");
await A.waitForFunction(() => __arrange.model.tracks().length >= 5);
await api("ben", "/v1/projects");
await api("carl", "/v1/projects");
await api("anna", `/v1/projects/${project}`, "PATCH", { name: "Night Drive" });
await api("anna", `/v1/projects/${project}/members`, "POST", { email: "ben@dev.local", role: "editor" });
await api("anna", `/v1/projects/${project}/members`, "POST", { email: "carl@dev.local", role: "commenter" });
await A.reload();
await A.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const B = await open("ben");
await A.waitForFunction(() => document.querySelectorAll("#people .avatar").length >= 2, null, { timeout: 10000 });

// Ben points at the Vocals; Anna has the Bass clip selected.
const at = (page, id, dx = 0.4) => page.evaluate(([id, dx]) => {
  const { model, st } = __arrange;
  const c = model.clips().find((x) => x.id === id);
  const row = __arrange.rows().find((r) => r.trackId === c.span.t);
  const cv = document.querySelector("canvas").getBoundingClientRect();
  const len = model.lengthTicks(c);
  return { x: cv.left + (c.span.s + len * dx - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + row.y - st.scrollY + row.h / 2 };
}, [id, dx]);
const clip = (page, track) => page.evaluate((name) => {
  const t = __arrange.model.tracks().find((x) => x.name === name);
  return __arrange.model.clips().find((c) => c.span.t === t.id)?.id;
}, track);
const vocals = await at(B, await clip(B, "Vocals"), 0.25);
for (let i = 4; i >= 0; i--) { await B.mouse.move(vocals.x - i * 20, vocals.y); await B.waitForTimeout(80); }
const bass = await at(A, await clip(A, "Bass"), 0.3);
await A.mouse.click(bass.x, bass.y);
await A.mouse.move(bass.x, bass.y + 400);
await A.waitForTimeout(1500);
await A.screenshot({ path: `${OUT}arrangement.png` });
await A.screenshot({ path: `${OUT}clip-view.png`, clip: { x: 0, y: 860 - 265, width: 1440, height: 265 } });

// Export and Share over the Drums clip.
const drums = await at(A, await clip(A, "Drums"), 0.3);
await A.mouse.click(drums.x, drums.y);
await A.mouse.move(drums.x, drums.y + 600);
await A.click("#export");
await A.waitForTimeout(600);
await A.screenshot({ path: `${OUT}export.png` });
await A.click('#export-dialog [data-act="close"]');
await A.click("#share");
await A.waitForFunction(() => /carl@dev\.local/.test(document.querySelector("[role=dialog]")?.textContent ?? ""), null, { timeout: 10000 });
await A.waitForTimeout(300);
await A.screenshot({ path: `${OUT}share.png` });
await A.keyboard.press("Escape");
await A.waitForTimeout(300);

// The Mixer with one return.
await A.evaluate(() => __arrange.model.addReturn());
await A.click("#mixer-toggle");
await A.waitForTimeout(800);
// Just the strips: the panel is wider than the mix.
const box = await A.evaluate(() => {
  const row = document.querySelector("#bottom.mixer > div:not([aria-hidden])").getBoundingClientRect();
  const last = document.querySelector("#bottom.mixer > div:not([aria-hidden]) > :last-child").getBoundingClientRect();
  return { x: row.left, y: row.top, width: last.right - row.left + 8, height: row.height };
});
await A.screenshot({ path: `${OUT}mixer.png`, clip: box });

// Session View (Tab), its clips and mixer: the top 580 px.
await A.click("#mixer-toggle");
await A.click("#view-session");
await A.getByRole("button", { name: "Make Scenes from Sections" }).click();
await A.waitForTimeout(1500);
await A.screenshot({ path: `${OUT}session-view.png`, clip: { x: 0, y: 0, width: 1440, height: 580 } });
await browser.close();
console.log("saved to", OUT);

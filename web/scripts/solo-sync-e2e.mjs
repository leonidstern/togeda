// Alone in a project (Leo 2026-10-29, solo server use 1-3): no presence goes
// to the relay, a run of edits goes out as one update within 2 s, and a tab
// hidden for 10 minutes with everything saved closes its sockets until it's
// shown. With someone else in, presence and edits go out at once.
// Against the api and relay the app was built for (dev sign-in), like collab-e2e.
// Usage: node web/scripts/solo-sync-e2e.mjs http://localhost:4173/ (API on :8081)

import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2] ?? "http://localhost:4173/";
const API = process.env.API_URL ?? "http://localhost:8081";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "X-Dev-User": user, "Content-Type": "application/json" }, body: body && JSON.stringify(body),
});
const UPDATE = 3, PRESENCE = 6;

const browser = await chromium.launch();
const project = randomUUID();
/** A page with a count of the frames it sends on the project socket (kind -> n) and the sockets it has open. */
async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 } });
  const page = await ctx.newPage();
  const sent = new Map(), sockets = { project: 0, comments: 0 };
  page.on("pageerror", (e) => { failed++; console.log(user, "error", e.message); });
  page.on("websocket", (ws) => {
    const kind = ws.url().includes("doc=comments") ? "comments" : "project";
    sockets[kind]++;
    ws.on("close", () => sockets[kind]--);
    if (kind === "project") ws.on("framesent", (f) => { if (typeof f.payload !== "string") sent.set(f.payload[0], (sent.get(f.payload[0]) ?? 0) + 1); });
  });
  await page.clock.install();
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return { page, sent, sockets, n: (k) => sent.get(k) ?? 0 };
}
const saved = (p) => p.page.waitForFunction(() => __arrange.status().text === "Saved", null, { timeout: 10000 });
const wiggle = async (page) => { for (let i = 0; i < 20; i++) { await page.mouse.move(700 + i * 10, 300 + (i % 5) * 20); await sleep(20); } };
const rename = (page, name) => page.evaluate((n) => { const t = __arrange.model.tracks()[0]; __arrange.act.rename(t.id, n); }, name);
const hide = (page, hidden) => page.evaluate((h) => {
  Object.defineProperty(document, "hidden", { configurable: true, get: () => h });
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => (h ? "hidden" : "visible") });
  document.dispatchEvent(new Event("visibilitychange"));
}, hidden);

// 1. Anna alone: the cursor and selection stay in her browser.
const A = await open("anna");
await A.page.click("#demo");
await A.page.waitForFunction(() => __arrange.model.tracks().length >= 5, null, { timeout: 30000 });
await saved(A);
await sleep(500);
let p0 = A.n(PRESENCE);
await wiggle(A.page);
await A.page.evaluate(() => __arrange.act.selectTrack(__arrange.model.tracks()[1].id));
await sleep(300);
ok("alone, moving and selecting sends no presence", A.n(PRESENCE) === p0, `${A.n(PRESENCE) - p0} sent`);

// 2. A run of five edits alone: one update, and Saved within about 2 s.
let u0 = A.n(UPDATE);
const t0 = Date.now();
for (let i = 1; i <= 5; i++) { await rename(A.page, `Drums ${i}`); await sleep(100); }
await sleep(100);
ok("alone, edits wait for the batch", A.n(UPDATE) === u0, `${A.n(UPDATE) - u0} sent within 600 ms`);
await saved(A);
const took = Date.now() - t0;
ok("alone, five edits go out as one update", A.n(UPDATE) - u0 === 1, `${A.n(UPDATE) - u0} updates`);
ok("and are saved within about 2 s", took < 3500, `${took} ms`);

// 3. Ben joins: each sees the other at once, and edits go out at once.
await api("anna", `/v1/projects/${project}/members`, "POST", { email: "ben@dev.local", role: "editor" });
const B = await open("ben");
const sees = (page, who) => page.waitForFunction((w) => Object.entries(__arrange.sync.presence.getAllStates())
  .some(([k, v]) => k !== __arrange.sync.me && v?.user?.toLowerCase().startsWith(w)), who, { timeout: 5000 }).then(() => true, () => false);
ok("Anna sees Ben", await sees(A.page, "ben"));
ok("Ben sees Anna", await sees(B.page, "anna"));
p0 = A.n(PRESENCE);
await wiggle(A.page);
await sleep(200);
ok("with Ben in, Anna's cursor goes out", A.n(PRESENCE) > p0, `${A.n(PRESENCE) - p0} sent`);
ok("Ben sees Anna's cursor", await B.page.waitForFunction(() => Object.entries(__arrange.sync.presence.getAllStates())
  .some(([k, v]) => k !== __arrange.sync.me && v?.cursor), null, { timeout: 3000 }).then(() => true, () => false));
u0 = A.n(UPDATE);
await rename(A.page, "Drums together");
await sleep(300);
ok("with Ben in, an edit goes out at once", A.n(UPDATE) - u0 === 1, `${A.n(UPDATE) - u0} within 300 ms`);
ok("Ben gets it", await B.page.waitForFunction(() => __arrange.model.tracks()[0].name === "Drums together", null, { timeout: 3000 }).then(() => true, () => false));
ok("Ben's comments socket is open", B.sockets.comments === 1);

// 4. Ben leaves: Anna is alone again, and quiet.
await B.page.context().close();
await A.page.waitForFunction(() => __arrange.sync.alone(), null, { timeout: 5000 }).catch(() => {});
await sleep(300);
p0 = A.n(PRESENCE);
await wiggle(A.page);
await sleep(200);
ok("after Ben leaves, Anna's cursor stays here again", A.n(PRESENCE) === p0, `${A.n(PRESENCE) - p0} sent`);

// 5. An edit just before the tab is hidden goes out with the hiding, not after the batch.
u0 = A.n(UPDATE);
await rename(A.page, "Drums hidden");
await hide(A.page, true);
await sleep(300);
ok("hiding sends the batched edit", A.n(UPDATE) - u0 === 1, `${A.n(UPDATE) - u0} within 300 ms`);
await saved(A);

// 6. Hidden 10 minutes, saved and alone: both sockets close; shown, they open again.
ok("both sockets open before", A.sockets.project === 1 && A.sockets.comments === 1, JSON.stringify(A.sockets));
await A.page.clock.fastForward("09:00");
await sleep(300);
ok("hidden 9 minutes: still connected", A.sockets.project === 1 && A.sockets.comments === 1, JSON.stringify(A.sockets));
await A.page.clock.fastForward("01:30");
await sleep(500);
ok("hidden 10 minutes: both sockets closed", A.sockets.project === 0 && A.sockets.comments === 0, JSON.stringify(A.sockets));
// An edit while hidden (a MIDI controller through Bridge) wakes the project socket to save it, and it sleeps again later.
await rename(A.page, "Drums from MIDI");
await saved(A);
ok("an edit while asleep reconnects and saves", A.sockets.project === 1, JSON.stringify(A.sockets));
await A.page.clock.fastForward("10:30");
await sleep(500);
ok("and it sleeps again 10 minutes later", A.sockets.project === 0, JSON.stringify(A.sockets));
await hide(A.page, false);
await saved(A);
await sleep(300);
ok("shown again: reconnected and saved", A.sockets.project === 1 && A.sockets.comments === 1, JSON.stringify(A.sockets));
await rename(A.page, "Drums awake");
await saved(A);
const back = await (async () => {
  const C = await open("anna");
  const name = await C.page.evaluate(() => __arrange.model.tracks()[0].name);
  await C.page.context().close();
  return name;
})();
ok("an edit after waking reaches the server", back === "Drums awake", back);

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

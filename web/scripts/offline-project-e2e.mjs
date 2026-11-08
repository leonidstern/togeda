// A song that lives on this computer until it's shared (Togeda for Mac; Leo
// 2026-11-08 "online only after sharing"; ../src/localProjects.ts): the page
// opens a song that's only here while the api and relay are down, makes the
// empty song itself (Main and "Audio 1"), says "Only on this computer", takes
// edits; back online it still stays here (nothing on the server) until Share
// puts it online; then the project goes up with its own id, the relay doesn't
// make a second start, and a fresh browser sees one Main, "Audio 1" and the
// edit made here.
//
// "Down" is the page's own view: its api calls fail and relay sockets close
// (Playwright routes), while the stack's api and relay keep running.
//
// Usage, with the local stack up (local-tests.sh, or docs/dev/setup.md and `pnpm build && pnpm preview`):
//   node scripts/offline-project-e2e.mjs http://localhost:4173/
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: offline-project-e2e.mjs <app url>");

let failures = 0;
const ok = (cond, what, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };

const id = randomUUID();

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
try {
  const a = await browser.newContext();
  // The song this browser made offline (what the Browser panel's New Project does in the window).
  await a.addInitScript(([pid]) => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Offline Song", at: Date.now() }]));
  }, [id]);
  // The services are out of reach for this browser.
  await a.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await a.routeWebSocket(/\/v1/, (ws) => ws.close());
  const A = await a.newPage();
  await A.goto(`${APP}p/${id}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
  const tracks = () => A.evaluate(() => window.__arrange.model.tracks().map((t) => t.name));
  ok((await tracks()).join() === "Audio 1", "the song starts with one empty Audio 1", (await tracks()).join());
  ok((await A.evaluate(() => window.__arrange.status().text)) === "Only on this computer", "the status says it's only here",
    await A.evaluate(() => window.__arrange.status().text));
  ok((await A.evaluate(() => document.title)) === "Offline Song · Togeda", "the title has the song's name");
  await A.evaluate(() => window.__arrange.model.addTrack("Made Offline"));
  ok((await A.evaluate(() => window.__arrange.undo.canUndo?.() ?? true)), "the offline edit can be undone");

  // Back online: the song goes up with its own id.
  await a.unrouteAll();
  await a.routeWebSocket(/\/v1/, (ws) => ws.connectToServer());
  const asked = [];
  A.on("request", (r) => { if (r.url().startsWith(API) && r.url().includes(id) || (r.postData() ?? "").includes(id)) asked.push(`${r.method()} ${r.url().slice(API.length)}`); });
  await A.evaluate(() => window.dispatchEvent(new Event("online")));
  await A.waitForTimeout(3000);
  const stillHere = await A.evaluate(() => window.__arrange.status());
  ok(!stillHere.joined && stillHere.text === "Only on this computer", "online, it stays on this computer until shared", stillHere.text);
  ok(asked.length === 0, "nothing about it goes to the server before Share", asked.slice(0, 4).join(", "));
  // Share's Put Online.
  ok(await A.evaluate(() => window.__arrange.putOnline()), "Put Online says it's up");
  await A.waitForFunction(() => { const s = window.__arrange.status(); return s.joined && s.unacked === 0; }, null, { timeout: 60_000 });
  ok(true, "it went up and every edit is saved");
  ok(!(await A.evaluate(() => localStorage.getItem("togeda.localProjects") ?? "")).includes(id), "it's no longer listed as only on this computer");

  // A fresh browser: one Main, Audio 1 and the offline track.
  const b = await browser.newContext();
  const B = await b.newPage();
  await B.goto(`${APP}p/${id}?dev_user=anna`);
  await B.waitForFunction(() => window.__arrange?.status?.().joined && window.__arrange.model.tracks().length >= 2, null, { timeout: 30_000 });
  const seen = await B.evaluate(() => {
    const m = window.__arrange.model;
    const masters = m.doc.getTree("structure").nodes().filter((n) => !n.isDeleted?.() && n.data.get("kind") === "master").length;
    return { tracks: m.tracks().map((t) => t.name).join(), masters };
  });
  ok(seen.tracks === "Audio 1,Made Offline", "another browser sees the song as made", seen.tracks);
  ok(seen.masters === 1, "one Main: the relay didn't start the song again", String(seen.masters));
} finally {
  await browser.close();
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

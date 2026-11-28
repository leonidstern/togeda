// Versions, Trash and presets with no network (Togeda for Mac, plan item 11;
// ../src/outbox.ts). With the api and relay cut off for the page: Save
// Version shows "Waiting to upload" on top of History; back online it goes up
// once the edits it names are there, and the server's copy of it is the song
// as it was when saved (not the edit made after). Move to Trash waits and then
// goes; a preset saved with the page's own id twice is one preset.
//
// Usage, with the local stack up (local-tests.sh, or docs/dev/setup.md and `pnpm build && pnpm preview`):
//   node scripts/offline-history-e2e.mjs http://localhost:4173/
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: offline-history-e2e.mjs <app url>");

let failures = 0;
const ok = (what, cond, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const H = { "X-Dev-User": "anna", "X-Daw": "6", "Content-Type": "application/json" };
const until = async (page, f, arg, ms = 60_000) => { try { await page.waitForFunction(f, arg, { timeout: ms }); return true; } catch { return false; } };

// A project of anna's made for this run (an earlier run's edits and "Offline Mix" can't be picked up), trashed at the end.
const created = [];
const make = async (name) => { const p = await (await fetch(`${API}/v1/projects`, { method: "POST", headers: H, body: JSON.stringify({ name }) })).json(); created.push(p.id); return p; };
const PROJECT = (await make(`Offline History ${Date.now()}`)).id;

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
try {
  const a = await browser.newContext();
  const A = await a.newPage();
  await A.goto(`${APP}p/${PROJECT}?dev_user=anna`);
  ok("opens and joins", await until(A, () => window.__arrange?.status?.().joined));

  // Offline.
  await a.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await a.routeWebSocket(/\/v1/, (ws) => ws.close());
  await A.evaluate(() => window.dispatchEvent(new Event("offline")));
  await A.evaluate(() => window.__arrange.model.addTrack("Before Saving"));
  await A.click("#history-toggle");
  await A.click("#history-versions");
  await A.click("[data-save-version]");
  await A.fill("#ask [name=answer]", "Offline Mix");
  await A.waitForTimeout(350);
  await A.click("#ask [data-ok]");
  ok("History shows it waiting", await until(A, () => /Offline Mix[\s\S]*Waiting to upload/.test(document.querySelector("#panel .version.named")?.textContent ?? "")));
  await A.evaluate(() => window.__arrange.model.addTrack("After Saving"));

  // Move to Trash with no network: a project of anna's made for this.
  const made = await make("Trash Me");
  const sentNow = await A.evaluate((id) => window.__arrange.outbox.sendOrKeep({ kind: "trash", method: "PATCH", path: `/v1/projects/${id}`, body: { trashed: true }, what: "Move to Trash" }), made.id);
  ok("Move to Trash waits", sentNow === false && (await A.evaluate(() => window.__arrange.outbox.waiting("trash").length)) === 1);

  // Back online.
  const backAt = Date.now();
  await a.unrouteAll();
  await a.routeWebSocket(/\/v1/, (ws) => ws.connectToServer());
  await A.evaluate(() => window.dispatchEvent(new Event("online")));
  ok("everything waiting goes up", await until(A, () => window.__arrange.outbox.waiting().length === 0, undefined, 90_000));
  const versions = (await (await fetch(`${API}/v1/projects/${PROJECT}/versions`, { headers: H })).json()).versions;
  const v = versions.find((x) => x.name === "Offline Mix");
  ok("the version is on the server", !!v);
  if (v) {
    const bytes = new Uint8Array(await (await fetch(`${API}/v1/projects/${PROJECT}/versions/${v.id}/snapshot`, { headers: H })).arrayBuffer());
    // Opened with the page's own Loro.
    const names2 = await A.evaluate(async (b) => {
      const C = window.__arrange.sync.doc.constructor;
      const d = new C(); d.import(new Uint8Array(b));
      return d.getTree("structure").nodes().map((n) => n.data.get("name"));
    }, [...bytes]);
    ok("the version is the song as saved", names2.includes("Before Saving") && !names2.includes("After Saving"), names2.join(", "));
    ok("it keeps the time it was saved, not when it went up", v.at < backAt, `${backAt - v.at} ms before`);
  }
  const trashed = (await (await fetch(`${API}/v1/projects?filter=trash`, { headers: H })).json()).projects.some((p) => p.id === made.id);
  ok("the project went to Trash", trashed);

  // A call made on this computer by someone else (another account that was
  // signed in here) waits for them, and holds nothing else up.
  const other = await make("Not Theirs");
  await a.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await A.evaluate(async (id) => {
    const o = window.__arrange.outbox;
    await o.sendOrKeep({ kind: "trash", method: "PATCH", path: `/v1/projects/${id}`, body: { trashed: true }, what: "Move to Trash" });
    o.waiting("trash")[0].user = "00000000-0000-4000-8000-0000000000ee";
    await o.sendOrKeep({ kind: "version", method: "PATCH", path: `/v1/projects/${id}`, body: { name: "Renamed Here" }, what: "Rename" });
  }, other.id);
  await a.unrouteAll();
  await A.evaluate(() => window.__arrange.outbox.flushOutbox());
  ok("someone else's call waits for them", await until(A, () => window.__arrange.outbox.waiting().length === 1 && window.__arrange.outbox.waiting("trash").length === 1));
  const others = (await (await fetch(`${API}/v1/projects?filter=trash`, { headers: H })).json()).projects;
  ok("…and isn't sent as anna", !others.some((p) => p.id === other.id));

  // A preset saved with the page's id, sent twice (a lost answer): one preset.
  const id = crypto.randomUUID();
  const req = { id, kind: "plugin", name: "Offline Preset", plugin: "test|Test Delay", plugins: [{ name: "Test Delay", vendor: "Togeda", format: "Test" }], body: { slots: [] }, colors: 0 };
  const r1 = await fetch(`${API}/v1/presets`, { method: "POST", headers: H, body: JSON.stringify(req) });
  const r2 = await fetch(`${API}/v1/presets`, { method: "POST", headers: H, body: JSON.stringify(req) });
  const mine = (await (await fetch(`${API}/v1/presets`, { headers: H })).json()).presets.filter((p) => p.id === id);
  ok("a preset sent twice is one preset with the page's id", r1.ok && r2.ok && mine.length === 1, `${r1.status} ${r2.status} ${mine.length}`);
} finally {
  await browser.close();
  // Cleanup: this run's projects go to Trash (the server deletes them after 30 days).
  for (const id of created) await fetch(`${API}/v1/projects/${id}`, { method: "PATCH", headers: H, body: JSON.stringify({ trashed: true }) }).catch(() => {});
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

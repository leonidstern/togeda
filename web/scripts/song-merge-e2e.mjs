// Bringing a .togeda's edits into a song this computer has (Togeda for Mac;
// ../src/arrange/songMerge.ts), against the local stack:
//
// 1. A song still only on this computer takes another copy's edits (a peer
//    nobody has sent yet); a version "Before bringing in …" is saved first;
//    at Share the brought-in edits go up too and a fresh browser has them.
// 2. An online song takes edits made offline on another of the same
//    person's computers (their peer is already theirs on the server); they
//    go up and a fresh browser has them.
// 3. An online song doesn't take edits by someone else (Ben's peer) or from
//    a copy that never went online: the file opens as a separate song
//    instead, and the song is unchanged.
//
// The file is the song's bare Loro snapshot (a .togeda of the first format,
// which still opens), handed to the page's test hook as the Finder would.
//
// Usage, with the local stack up (local-tests.sh, or docs/dev/setup.md and `pnpm build && pnpm preview`):
//   node scripts/song-merge-e2e.mjs http://localhost:4173/
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const API = process.env.API_URL ?? "http://localhost:8081";
const PROJECT = "00000000-0000-4000-8000-00000000da00"; // db/seeds/dev.sql, anna's
if (!APP) throw new Error("usage: song-merge-e2e.mjs <app url>");

let failures = 0;
const ok = (what, cond, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const until = async (page, f, arg, ms = 60_000) => { try { await page.waitForFunction(f, arg, { timeout: ms }); return true; } catch { return false; } };
const settled = (page) => until(page, () => { const s = window.__arrange?.status?.(); return s?.joined && s.unacked === 0; });
const bpm = (page) => page.evaluate(() => window.__arrange.sync.doc.getMap("meta").get("bpm"));
/** The open song with one more edit made by `peer` on a copy: what another computer's .togeda would hold. */
const copyWith = (page, peer, value) => page.evaluate(([p, v]) => {
  const C = window.__arrange.sync.doc.constructor;
  const d = new C(); d.import(window.__arrange.sync.doc.export({ mode: "snapshot" }));
  d.setPeerId(BigInt(p)); d.getMap("meta").set("bpm", v); d.commit();
  return [...d.export({ mode: "snapshot" })];
}, [peer, value]);
const bring = (page, bytes, name) => page.evaluate(([b, n]) => window.__arrange.bringIn(new Uint8Array(b), n), [bytes, name]);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
try {
  // 1. A song only on this computer.
  const id = randomUUID();
  const a = await browser.newContext();
  await a.addInitScript(([pid]) => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Merge Song", at: Date.now() }]));
  }, [id]);
  const A = await a.newPage();
  await A.goto(`${APP}p/${id}?dev_user=anna`);
  ok("the local song opens", await until(A, () => window.__arrange?.model?.masterId?.()));
  const file1 = await copyWith(A, "4444444444", 97);
  await A.evaluate(() => { window.__arrange.sync.doc.getMap("meta").set("sig", [3, 4]); window.__arrange.sync.doc.commit(); });
  ok("brought in", (await bring(A, file1, "Copy 1")) === "merged");
  ok("the copy's edit is here and this one's stays", (await bpm(A)) === 97
    && JSON.stringify(await A.evaluate(() => window.__arrange.sync.doc.getMap("meta").get("sig"))) === "[3,4]");
  ok("a version was saved before", await until(A, () => window.__arrange.outbox.waiting("version").some((i) => /Before bringing in Copy 1/.test(i.body.name)), undefined, 5000));
  ok("bringing it in again: already up to date", (await bring(A, file1, "Copy 1")) === "same");
  ok("Put Online", await A.evaluate(() => window.__arrange.putOnline()));
  ok("everything goes up, the copy's edit too", await settled(A));
  const F = await (await browser.newContext()).newPage();
  await F.goto(`${APP}p/${id}?dev_user=anna`);
  ok("a fresh browser has it", await until(F, () => window.__arrange?.status?.().joined && window.__arrange.sync.doc.getMap("meta").get("bpm") === 97));

  // 2. An online song, edits from anna's other computer.
  const P = await a.newPage();
  await P.goto(`${APP}p/${PROJECT}?dev_user=anna`);
  ok("the online song opens", await settled(P));
  const b = await browser.newContext();
  const B = await b.newPage();
  await B.goto(`${APP}p/${PROJECT}?dev_user=anna`);
  await settled(B);
  // B's peer becomes anna's on the server with one edit, then B works offline.
  await B.evaluate(() => { window.__arrange.sync.doc.getMap("meta").set("notes", "other mac"); window.__arrange.sync.doc.commit(); });
  await settled(B);
  await b.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await b.routeWebSocket(/\/v1/, (ws) => ws.close());
  await B.evaluate(() => window.dispatchEvent(new Event("offline")));
  await B.evaluate(() => { window.__arrange.sync.doc.getMap("meta").set("bpm", 101); window.__arrange.sync.doc.commit(); });
  const file2 = await B.evaluate(() => [...window.__arrange.sync.doc.export({ mode: "snapshot" })]);
  await b.close();
  await until(P, () => window.__arrange.sync.doc.getMap("meta").get("notes") === "other mac", undefined, 15000);
  ok("anna's own offline edits are brought in", (await bring(P, file2, "Other Mac")) === "merged" && (await bpm(P)) === 101);
  ok("they go up", await settled(P) && !(await P.evaluate(() => /Not saving/.test(window.__arrange.status().text))), await P.evaluate(() => window.__arrange.status().text));
  const G = await (await browser.newContext()).newPage();
  await G.goto(`${APP}p/${PROJECT}?dev_user=anna`);
  ok("a fresh browser has them", await until(G, () => window.__arrange?.status?.().joined && window.__arrange.sync.doc.getMap("meta").get("bpm") === 101));

  // 3. Someone else's edits, and a copy that never went online.
  const c = await browser.newContext();
  const Ben = await c.newPage();
  await Ben.goto(`${APP}p/${PROJECT}?dev_user=ben`);
  await settled(Ben);
  await Ben.evaluate(() => { window.__arrange.sync.doc.getMap("meta").set("notes", "ben was here"); window.__arrange.sync.doc.commit(); });
  await settled(Ben);
  await c.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await c.routeWebSocket(/\/v1/, (ws) => ws.close());
  await Ben.evaluate(() => window.dispatchEvent(new Event("offline")));
  await Ben.evaluate(() => { window.__arrange.sync.doc.getMap("meta").set("bpm", 77); window.__arrange.sync.doc.commit(); });
  const file3 = await Ben.evaluate(() => [...window.__arrange.sync.doc.export({ mode: "snapshot" })]);
  await c.close();
  await until(P, () => window.__arrange.sync.doc.getMap("meta").get("notes") === "ben was here", undefined, 15000);
  const r3 = await bring(P, file3, "Ben's Copy");
  ok("Ben's edits aren't brought into anna's online song", r3 === "copy" && (await bpm(P)) === 101, `${r3}, bpm ${await bpm(P)}`);
  const file4 = await copyWith(P, "5555555555", 66);
  const r4 = await bring(P, file4, "Old Copy");
  ok("nor a copy that never went online", r4 === "copy" && (await bpm(P)) === 101, `${r4}, bpm ${await bpm(P)}`);
  ok("the song stays saved", await settled(P));
} finally {
  await browser.close();
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

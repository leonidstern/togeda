// Share on a song that's only on this computer (Leo 2026-11-09, cloud upload
// picks 3 and 4; ../src/arrange/shareCopy.ts): Put Online makes a clean copy
// by default. The sheet says what goes (the audio the song plays) and what
// doesn't (unused Project Audio, which can be ticked back in), and offers
// Include History. The copy goes online as a new song and opens: the song
// as it is now, its comments as the sharer's, none of its history; the song
// itself stays on this computer as "<Name> (before sharing)".
//
// Usage, with the local stack up (local-tests.sh, or docs/dev/setup.md and `pnpm build && pnpm preview`):
//   node scripts/share-copy-e2e.mjs http://localhost:4173/ [screenshot folder]
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
const API = process.env.API_URL ?? "http://localhost:8081";
if (!APP) throw new Error("usage: share-copy-e2e.mjs <app url> [screenshot folder]");

let failures = 0;
const ok = (cond, what, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const H = (c) => c.repeat(64);
const id = randomUUID();

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
try {
  const a = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: SHOTS ? 2 : 1 });
  await a.addInitScript(([pid]) => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: "Night Drive", at: Date.now() }]));
  }, [id]);
  await a.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await a.routeWebSocket(/\/v1/, (ws) => ws.close());
  const A = await a.newPage();
  await A.goto(`${APP}p/${id}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });

  // The song: two tracks with clips, one deleted track, Project Audio with a file nothing plays, and history.
  await A.evaluate(([fill, bass, scratch, unused]) => {
    const m = window.__arrange.model;
    const drums = m.addTrack("Drums"), gone = m.addTrack("Scratch");
    m.addClip({ track: drums, tick: 0, blob: fill, frames: 48000, name: "Fill" });
    m.addClip({ track: m.tracks()[0].id, tick: 0, blob: bass, frames: 48000, name: "Bass" });
    m.addClip({ track: gone, tick: 0, blob: scratch, frames: 48000, name: "Scratch Vox" });
    m.addFile(fill, "Fill.wav", 48000); m.addFile(bass, "Bass.wav", 48000); m.addFile(scratch, "Scratch.wav", 48000); m.addFile(unused, "Unused Take.wav", 48000);
    for (let i = 0; i < 20; i++) { m.setNotes(`Draft ${i}`); m.doc.commit(); }
    m.setNotes("Mix notes");
    m.deleteTrack(gone);
    m.doc.commit();
  }, [H("a"), H("b"), H("c"), H("d")]);
  await A.waitForFunction(() => !!window.__arrange.collab?.()?.commentsClient?.(), null, { timeout: 20_000 });
  await A.evaluate(async () => { const c = window.__arrange.collab(); c.draft = { k: "song" }; return c.post("Louder drums"); });

  // Its history: who wrote it and how many edits.
  const ops = (doc) => [...doc.oplogVersion().toJSON().values()].reduce((n, c) => n + c, 0);
  const before = await A.evaluate(`(${((f) => { const d = window.__arrange.model.doc; return { peers: [...d.oplogVersion().toJSON().keys()].map(String), ops: f(d) }; }).toString()})(${ops.toString()})`);

  // Back online, then Share.
  await a.unrouteAll();
  await a.routeWebSocket(/\/v1/, (ws) => ws.connectToServer());
  await A.evaluate(() => window.dispatchEvent(new Event("online")));
  await A.evaluate(() => window.__arrange.collab().setShareOpen(true));
  await A.waitForSelector("[data-put-online-sends]", { timeout: 10_000 });
  const sends = await A.textContent("[data-put-online-sends]");
  ok(/Sends 2 audio files/.test(sends ?? ""), "the sheet says the 2 played files go", sends);
  const unused = await A.textContent("[data-put-online-unused]");
  ok(/Not sent: 2 unused files/.test(unused ?? ""), "…and that 2 unused files don't (the deleted track's and the unused one)", unused);
  ok(/before sharing/.test((await A.textContent("[data-put-online-text]")) ?? ""), "it says the song with its history stays here");
  ok(await A.isVisible("[data-put-online-history]"), "Include History is offered");
  await A.click("[data-put-online-choose]");
  await A.click(`[data-put-online-files] [data-file="${H("d")}"]`);
  ok(/Sends 3 audio files/.test((await A.textContent("[data-put-online-sends]")) ?? ""), "a ticked file goes too");
  if (SHOTS) await A.locator("[data-put-online-plan]").locator("xpath=ancestor::*[contains(@class,'sheet') or @role='dialog'][1]").screenshot({ path: `${SHOTS}/share-put-online.png` }).catch(() => A.screenshot({ path: `${SHOTS}/share-put-online.png` }));

  const checked = [];
  A.on("request", (r) => { if (r.url().includes("/v1/blobs/check")) checked.push(r.postData() ?? ""); });
  await A.click("[data-put-online]");
  await A.waitForURL((u) => !u.pathname.includes(id), { timeout: 30_000 });
  await A.waitForFunction(() => window.__arrange?.status?.(), null, { timeout: 30_000 });
  const copy = await A.evaluate(() => window.__arrange.project());
  ok(copy !== id, "the copy opens, with its own id");
  await A.waitForFunction(() => { const s = window.__arrange.status(); return s.joined && s.unacked === 0; }, null, { timeout: 60_000 });
  ok(true, "the copy is online and saved");
  const list = JSON.parse(await A.evaluate(() => localStorage.getItem("togeda.localProjects") ?? "[]"));
  const kept = list.find((p) => p.id === id);
  ok(kept?.name === "Night Drive (before sharing)" && kept.sharedAs === copy && !kept.online, "the song stays here as “Night Drive (before sharing)”", JSON.stringify(kept));
  ok(!list.some((p) => p.id === copy), "the copy is no longer only here");
  // Its audio goes up: the played and ticked files, not the rest (these test files aren't on this computer, so the uploads end there).
  await A.waitForTimeout(3000);
  const asked = [...new Set(checked.filter((b) => b.includes(copy)).flatMap((b) => JSON.parse(b).files.map((f) => f.hash)))].sort();
  ok(asked.join() === [H("a"), H("b"), H("d")].sort().join(), "its audio goes up: played and ticked files, not the rest", asked.map((h) => h[0]).join());

  // Another browser: the song as it is, the comment as Anna's, none of the history.
  const b = await browser.newContext();
  const B = await b.newPage();
  await B.goto(`${APP}p/${copy}?dev_user=anna`);
  await B.waitForFunction(() => window.__arrange?.status?.().joined && window.__arrange.model.tracks().length >= 2, null, { timeout: 30_000 });
  const seen = await B.evaluate(() => {
    const m = window.__arrange.model;
    return { tracks: m.tracks().map((t) => t.name).join(), notes: m.doc.getText("notes").toString(), clips: m.clips().map((c) => c.name).sort().join(),
      files: m.files().map((f) => f.name).sort().join(), peers: [...m.doc.oplogVersion().toJSON().keys()].map(String),
      ops: [...m.doc.oplogVersion().toJSON().values()].reduce((n, c) => n + c, 0) };
  });
  ok(seen.tracks === "Audio 1,Drums", "another browser sees the song as it is", seen.tracks);
  ok(seen.clips === "Bass,Fill" && seen.notes === "Mix notes", "its clips and notes", `${seen.clips} / ${seen.notes}`);
  ok(seen.files === "Bass.wav,Fill.wav,Unused Take.wav", "Project Audio: played and ticked files", seen.files);
  ok(!seen.peers.some((p) => before.peers.includes(p)) && seen.ops < before.ops, "none of its history went up", `${seen.ops} edits, the song has ${before.ops}`);
  await B.waitForFunction(() => (window.__arrange.collab?.()?.threads?.() ?? []).length >= 1, null, { timeout: 30_000 }).catch(() => {});
  const notes = await B.evaluate(() => { const c = window.__arrange.collab(); return c.threads().map((t) => `${t.author === c.myId() ? "anna" : t.author}:${t.body}`).join("|"); });
  ok(notes === "anna:Louder drums", "the comment is online, as Anna's", notes);

  // The song itself is still here, with its history, and still only here.
  await A.goto(`${APP}p/${id}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
  const here = await A.evaluate(() => ({ text: window.__arrange.status().text, tracks: window.__arrange.model.tracks().map((t) => t.name).join(),
    ops: [...window.__arrange.model.doc.oplogVersion().toJSON().values()].reduce((n, c) => n + c, 0) }));
  ok(here.text === "Only on this computer" && here.tracks === "Audio 1,Drums" && here.ops >= before.ops, "the song before sharing is still here, with its history", JSON.stringify(here));
} finally {
  await browser.close();
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

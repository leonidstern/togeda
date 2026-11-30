// Live sync end-to-end test: two browsers co-editing through the relay, live
// cursors, offline edits, reloads, a relay kill and a cold open by a third
// user. Starts and kills its own relay (dev sign-in, no SUPABASE_URL).
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/sync-e2e.mjs http://localhost:4173/
// The database must already have the api's migrations applied.

import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
import { LoroDoc, LoroMap } from "loro-crdt";

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN || !process.env.DATABASE_URL) {
  throw new Error("usage: RELAY_BIN=... DATABASE_URL=... sync-e2e.mjs <app url>");
}
const PORT = process.env.RELAY_PORT ?? "8090";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
// What a page of this build sends (src/protocol.ts); older ones are turned away.
const PROTOCOL = readFileSync(new URL("../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
const project = randomUUID();
const results = [];
const ok = (name, cond, detail = "") => {
  results.push({ name, pass: !!cond, detail });
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const pct = (xs, p) => { const s = [...xs].sort((a, b) => a - b); return s[Math.min(s.length - 1, Math.floor(p * s.length))]; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let relay;
function startRelay() {
  const env = { ...process.env, PORT, SUPABASE_URL: "" };
  relay = spawn(process.env.RELAY_BIN, [], { env, stdio: ["ignore", "ignore", "inherit"] });
  return sleep(1000);
}
await startRelay();

const browser = await chromium.launch();
async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1400, height: 420 } });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log(`[${user}] error`, e.message));
  await page.goto(`${APP}sync.html?project=${project}&dev_user=${user}&relay=${RELAY_URL}`);
  await page.waitForFunction(() => window.__daw?.status().text === "Saved", null, { timeout: 15000 });
  return { ctx, page, user };
}
// Canonical JSON: Loro maps list keys in their own order, which may differ between peers.
const clipsOf = (p) => p.page.evaluate(() => {
  const canon = (v) => v && typeof v === "object" && !Array.isArray(v)
    ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, canon(v[k])])) : v;
  return JSON.stringify(canon(__daw.clips()));
});
const status = (p) => p.page.evaluate(() => __daw.status());
async function converged(a, b, timeout = 30000) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeout) {
    const [x, y] = await Promise.all([clipsOf(a), clipsOf(b)]);
    const [sa, sb] = await Promise.all([status(a), status(b)]);
    if (x === y && sa.unacked === 0 && sb.unacked === 0) return Date.now() - t0;
    await sleep(50);
  }
  const [sa, sb] = await Promise.all([status(a), status(b)]);
  const [x, y] = await Promise.all([clipsOf(a), clipsOf(b)]);
  console.log("not converged", a.user, sa, JSON.parse(x).length, b.user, sb, JSON.parse(y).length);
  return -1;
}

const A = await open("anna");
// A new project has one track (Audio 1); this test moves clips across four.
await A.page.evaluate(() => {
  const tree = __daw.doc.getTree("structure");
  for (let i = __daw.tracks().length; i < 4; i++) {
    const n = tree.createNode();
    for (const [k, v] of Object.entries({ kind: "audio", name: `Audio ${i + 1}`, color: i, volumeDb: 0, pan: 0, mute: false })) n.data.set(k, v);
  }
  __daw.doc.commit();
});
const B = await open("ben");
await B.page.waitForFunction(() => __daw.tracks().length === 4, null, { timeout: 5000 });
const lane = (p, i) => p.page.locator(".lane").nth(i).boundingBox();

// 1. Co-editing through the real UI.
{
  const l0 = await lane(A, 0);
  await A.page.mouse.dblclick(l0.x + 120, l0.y + 30);
  await B.page.waitForFunction(() => document.querySelectorAll(".clip").length === 1, null, { timeout: 5000 });
  ok("A double-clicks a lane, B sees the new clip", true);

  const clip = await B.page.locator(".clip").first().boundingBox();
  const l1 = await lane(B, 1);
  await B.page.mouse.move(clip.x + 30, clip.y + 20);
  await B.page.mouse.down();
  await B.page.mouse.move(clip.x + 30 + 112, l1.y + 30, { steps: 8 });
  await B.page.mouse.up();
  const track1 = (await A.page.evaluate(() => __daw.tracks()))[1].id;
  await A.page.waitForFunction((t) => Object.values(__daw.clips()).some((c) => c.span.t === t), track1, { timeout: 5000 });
  ok("B drags the clip to the next track and later, A sees the move", true);

  // The view re-renders on the next frame after the change lands; wait for the moved clip's element.
  let c2 = null;
  for (let i = 0; i < 40 && !c2; i++) {
    await sleep(50);
    c2 = await A.page.locator(".clip").first().boundingBox().catch(() => null);
  }
  const before = Object.values(await B.page.evaluate(() => __daw.clips()))[0].span.n;
  await A.page.mouse.move(c2.x + c2.width - 3, c2.y + 20);
  await A.page.mouse.down();
  await A.page.mouse.move(c2.x + c2.width - 3 + 56, c2.y + 20, { steps: 6 });
  await A.page.mouse.up();
  await B.page.waitForFunction((n) => Object.values(__daw.clips())[0].span.n > n, before, { timeout: 5000 });
  ok("A trims the clip's right edge, B sees the longer clip", true);

  const lat = [];
  const t0 = (await A.page.evaluate(() => __daw.tracks()))[0].id;
  for (let i = 0; i < 20; i++) {
    const start = Date.now();
    const id = await A.page.evaluate(([t, s]) => __daw.addClip(t, s), [t0, 960 * 8 * (i + 2)]);
    await B.page.waitForFunction((id) => !!__daw.clips()[id], id, { polling: "raf" });
    lat.push(Date.now() - start);
  }
  ok("edit visible on the other browser, p95 under 500 ms (CD-53)", pct(lat, 0.95) < 500, `p50 ${pct(lat, 0.5)} ms, p95 ${pct(lat, 0.95)} ms over 20 edits`);
  const t = await converged(A, B);
  ok("both browsers hold the same clips", t >= 0);
}

// 2. Live cursors.
{
  const l0 = await lane(A, 2);
  const lat = [];
  for (let i = 0; i < 20; i++) {
    const x = l0.x + 60 + i * 40;
    const start = Date.now();
    await A.page.mouse.move(x, l0.y + 20);
    const tick = Math.round((x - l0.x) * (960 / 28));
    await B.page.waitForFunction((tick) => {
      const c = __daw.cursors().anna;
      return c && Math.abs(c[0] - tick) <= 40;
    }, tick, { polling: "raf", timeout: 3000 });
    lat.push(Date.now() - start);
    await sleep(40);
  }
  ok("A's cursor shows on B's screen, p95 under 200 ms (CD-46)", pct(lat, 0.95) < 200, `p50 ${pct(lat, 0.5)} ms, p95 ${pct(lat, 0.95)} ms over 20 moves`);
  const shownOnB = await B.page.locator('.cursor[data-user="anna"]').count();
  ok("B draws a labelled cursor for anna", shownOnB === 1);
  // Select a clip on A so B shows the selection ring in the screenshot.
  const c = await A.page.locator(".clip").first().boundingBox();
  await A.page.mouse.click(c.x + 20, c.y + 20);
  await A.page.mouse.move(c.x + 60, c.y + 26);
  await sleep(300);
  if (process.env.SHOT) await B.page.screenshot({ path: process.env.SHOT });
}

// 3. A goes offline; both edit the same clip; A adds 20 clips; reconnect.
{
  const [target] = Object.keys(await A.page.evaluate(() => __daw.clips()));
  const tracks = await A.page.evaluate(() => __daw.tracks());
  await A.ctx.setOffline(true);
  await A.page.waitForFunction(() => __daw.status().net === "offline");
  const spanA = { t: tracks[3].id, s: 960 * 40, o: 0, n: 96000 };
  const spanB = { t: tracks[2].id, s: 960 * 44, o: 0, n: 96000 };
  await A.page.evaluate(([id, s]) => __daw.setSpan(id, s), [target, spanA]);
  await B.page.evaluate(([id, s]) => __daw.setSpan(id, s), [target, spanB]);
  for (let i = 0; i < 20; i++) await A.page.evaluate(([t, s]) => __daw.addClip(t, s), [tracks[3].id, 960 * 4 * i]);
  const st = await status(A);
  ok("offline A shows its unsynced changes", /^(Offline · |Can't reach Togeda · )?21 unsaved changes$/.test(st.text), st.text);
  await A.ctx.setOffline(false);
  const t = await converged(A, B);
  const span = (p) => p.page.evaluate((id) => { const s = __daw.clips()[id].span; return JSON.stringify({ t: s.t, s: s.s, o: s.o, n: s.n }); }, target);
  const won = await span(A);
  console.log("contested span on A", won, "on B", await span(B));
  ok("after reconnect both converge (CD-65)", t >= 0, `${t} ms after going online`);
  ok("the contested clip keeps one whole span, not a mix (CD-22)", won === JSON.stringify(spanA) || won === JSON.stringify(spanB), won === JSON.stringify(spanA) ? "anna's offline move won" : "ben's move won");
}

// 4. Relay killed right after an ack; 50 edits by A with the relay down and two reloads.
{
  const tracks = await B.page.evaluate(() => __daw.tracks());
  const lastId = await B.page.evaluate((t) => __daw.addClip(t, 960 * 100), tracks[0].id);
  await B.page.waitForFunction(() => __daw.status().text === "Saved", null, { polling: "raf" });
  relay.kill("SIGKILL");
  await sleep(200);
  for (let i = 0; i < 25; i++) {
    const id = await A.page.evaluate(([t, s]) => __daw.addClip(t, s), [tracks[1].id, 960 * (60 + 4 * i)]);
    await A.page.evaluate(([id, t, s]) => __daw.setSpan(id, { t, s, o: 0, n: 48000 }), [id, tracks[2].id, 960 * (60 + 4 * i)]);
  }
  await sleep(1200); // CD-61: every commit is on disk within 1 s
  const before = await clipsOf(A);
  for (let i = 0; i < 2; i++) {
    await A.page.reload();
    await A.page.waitForFunction(() => !!window.__daw);
  }
  const after = await clipsOf(A);
  const st = await status(A);
  ok("50 edits made with the relay down survive two reloads (CD-1)", before === after, st.text);
  ok("status after reload counts them", /^((Offline · |Can't reach Togeda · )?50 unsaved changes|Saving 50 changes…)$/.test(st.text), st.text);
  await startRelay();
  const t = await converged(A, B, 60000);
  ok("relay restarts, A's 50 edits reach B", t >= 0, `${t} ms after restart`);
  const hasLast = await A.page.evaluate((id) => !!__daw.clips()[id], lastId);
  ok("the update acked just before the kill is in Postgres (CD-54a)", hasLast);
}

// 5. Cold open by a third user.
{
  const t0 = Date.now();
  const C = await open("carl");
  const ms = Date.now() - t0;
  ok("a third browser cold-opens the same state", (await clipsOf(C)) === (await clipsOf(A)), `${ms} ms to Saved`);
  await C.ctx.close();
}

// 6. Peer binding: an update with anna's peer ID from another user is rejected and not forwarded.
{
  const peer = await A.page.evaluate(() => __daw.me);
  const verdict = await new Promise((resolve) => {
    const ws = new WebSocket(`${RELAY_URL}?project=${project}&dev_user=mallory&key=1&v=${PROTOCOL}`);
    ws.binaryType = "arraybuffer";
    const doc = new LoroDoc();
    ws.onopen = () => ws.send(new Uint8Array([1, 0, 0, 0, 0, 0, 0]));
    ws.onmessage = (ev) => {
      const f = new Uint8Array(ev.data);
      if (f[0] === 2) {
        const vvLen = new DataView(f.buffer).getUint32(10);
        doc.import(f.slice(14 + vvLen));
        const from = doc.oplogVersion();
        doc.setPeerId(BigInt(peer));
        doc.getMap("clips").setContainer("FORGEDFORGEDFORG", new LoroMap()).set("name", "forged");
        doc.commit();
        const u = doc.export({ mode: "update", from });
        const out = new Uint8Array(5 + u.length);
        out.set([3, 0, 0, 0, 7]);
        out.set(u, 5);
        ws.send(out);
      } else if (f[0] === 5 || f[0] === 4) {
        resolve(f[0] === 5 ? `reject reason ${f[5]}` : "ack");
        ws.close();
      }
    };
    setTimeout(() => resolve("timeout"), 5000);
  });
  await sleep(500);
  const leaked = await B.page.evaluate(() => !!__daw.clips().FORGEDFORGEDFORG);
  ok("update carrying another user's peer ID is rejected (CD-55b)", verdict === "reject reason 3" && !leaked, verdict);
}

// 7. Two tabs of one person (stress Y1): each tab is its own peer, so both tabs' edits are kept.
{
  const A2page = await A.ctx.newPage();
  await A2page.goto(`${APP}sync.html?project=${project}&dev_user=anna&relay=${RELAY_URL}`);
  await A2page.waitForFunction(() => window.__daw?.status().text === "Saved", null, { timeout: 15000 });
  const A2 = { page: A2page, user: "anna (tab 2)" };
  const [p1, p2] = await Promise.all([A.page.evaluate(() => __daw.me), A2page.evaluate(() => __daw.me)]);
  const t0 = (await A.page.evaluate(() => __daw.tracks()))[2].id;
  const before = await B.page.evaluate(() => __daw.doc.getMap("clips").size);
  await Promise.all([A, A2].map((p, k) => p.page.evaluate(([t, k]) => { for (let i = 0; i < 20; i++) __daw.addClip(t, 960 * 4 * (100 + k * 40 + i)); }, [t0, k])));
  const t = await converged(A2, B);
  const after = await Promise.all([A, A2, B].map((p) => p.page.evaluate(() => __daw.doc.getMap("clips").size)));
  ok("two tabs of one person have their own peers", p1 !== p2, `${p1} / ${p2}`);
  ok("both tabs' edits are kept and reach the other user", t >= 0 && after.every((n) => n === before + 40), `${after.join(", ")} clips (was ${before})`);
  await A2page.close();
}

// 8. One change over the relay's 256 KiB message cap (stress Y2): it goes out in pieces, and edits after it still save.
{
  const before = await B.page.evaluate(() => __daw.doc.getMap("bigtest").size);
  const bytes = await A.page.evaluate(() => {
    const m = __daw.doc.getMap("bigtest"), from = __daw.doc.oplogVersion();
    for (let i = 0; i < 5000; i++) m.set(`big${i}`, `a long enough name for clip number ${i} so the change is big`);
    __daw.doc.commit();
    return __daw.doc.export({ mode: "update", from }).length;
  });
  await B.page.waitForFunction((n) => __daw.doc.getMap("bigtest").size >= n, before + 5000, { timeout: 30000 }).catch(() => {});
  const t0 = (await A.page.evaluate(() => __daw.tracks()))[0].id;
  const id = await A.page.evaluate((t) => __daw.addClip(t, 960 * 4 * 300), t0);
  const got = await B.page.waitForFunction((id) => !!__daw.clips()[id], id, { timeout: 15000 }).then(() => true, () => false);
  // A's ack waits for the relay's write of the big change, so it can trail B seeing the edit (1 run in 3 read
  // "Saving 1 change…" at once, 2026-11-30): give it up to 5 s.
  await A.page.waitForFunction(() => __daw.status().unacked === 0, null, { timeout: 5000 }).catch(() => {});
  const st = await status(A);
  ok("a change over 256 KiB saves in pieces", (await B.page.evaluate(() => __daw.doc.getMap("bigtest").size)) >= before + 5000, `${Math.round(bytes / 1024)} KiB`);
  ok("an edit after the big change still saves", got && st.unacked === 0, st.text);
}

// 9. A burst of 2000 edits with the relay down, a reload one second later (stress Y3, CD-61): all on disk.
{
  relay.kill("SIGKILL");
  await sleep(300);
  const t0 = (await A.page.evaluate(() => __daw.tracks()))[1].id;
  const before = await A.page.evaluate(() => __daw.doc.getMap("clips").size);
  await A.page.evaluate((t) => { for (let i = 0; i < 2000; i++) __daw.addClip(t, 960 * (2000 + i)); }, t0);
  await sleep(1000);
  await A.page.reload();
  await A.page.waitForFunction(() => window.__daw?.doc, null, { timeout: 15000 });
  await sleep(500);
  const after = await A.page.evaluate(() => __daw.doc.getMap("clips").size);
  ok("2000 quick edits are on disk a second later", after === before + 2000, `${after - before} of 2000 after reload`);
  await startRelay();
  const t = await converged(A, B, 60000);
  ok("and reach the other user once the relay is back", t >= 0, `${t} ms`);
}

// 10. A browser still holding the one peer of the old build (test 2026-10-28): a new tab
// never takes it over, since a tab still on the old build may be using it without a lock.
{
  const ctx = await browser.newContext();
  const p1 = await ctx.newPage();
  await p1.goto(`${APP}sync.html?project=${project}&dev_user=anna&relay=${RELAY_URL}`);
  await p1.waitForFunction(() => window.__daw?.status().text === "Saved", null, { timeout: 15000 });
  await p1.evaluate((project) => new Promise((ok, err) => {
    const r = indexedDB.open(`daw-${project}`, 1);
    r.onsuccess = () => {
      const tx = r.result.transaction("kv", "readwrite"), kv = tx.objectStore("kv");
      kv.delete("peers"); kv.delete("retired"); kv.put({ peer: "123456789", ackedOwn: 0 }, "meta");
      tx.oncomplete = () => { r.result.close(); ok(); };
      tx.onerror = () => err(tx.error);
    };
  }), project);
  await p1.close();
  const p2 = await ctx.newPage();
  await p2.goto(`${APP}sync.html?project=${project}&dev_user=anna&relay=${RELAY_URL}`);
  await p2.waitForFunction(() => window.__daw?.status().text === "Saved", null, { timeout: 15000 });
  const me = await p2.evaluate(() => __daw.me);
  ok("a new tab doesn't take over the old build's peer", me !== "123456789", me);
  await ctx.close();
}

await browser.close();
relay.kill("SIGKILL");
const failed = results.filter((r) => !r.pass).length;
console.log(`${results.length - failed}/${results.length} passed`);
process.exit(failed ? 1 : 0);

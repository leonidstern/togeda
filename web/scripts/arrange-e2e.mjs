// Arrangement view end-to-end test: two browsers on arrange.html through the
// relay. Loads the demo song, plays it through the Wasm engine, moves a clip
// on the canvas, checks live cursors and take choice, and saves screenshots.
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/arrange-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN || !process.env.DATABASE_URL) {
  throw new Error("usage: RELAY_BIN=... DATABASE_URL=... arrange-e2e.mjs <app url> [shots dir]");
}
const PORT = process.env.RELAY_PORT ?? "8091";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
const project = randomUUID();
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: ["ignore", "ignore", "inherit"] });
process.on("exit", () => relay.kill());
await sleep(1000);
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });

async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  page.on("console", (m) => { if (m.type() === "error") console.log(`[${user}] console`, m.text()); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=${RELAY_URL}`);
  try {
    await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  } catch (e) {
    console.log(`[${user}]`, await page.evaluate(() => window.__arrange?.status() ?? document.body.innerText.slice(0, 300)));
    throw e;
  }
  return { page, user };
}
const scene = (p) => p.page.evaluate(() => {
  const s = __arrange.scene();
  return { clips: s.clips.map((c) => ({ key: c.key, name: c.name, row: c.row, s: c.s, e: c.e, pending: c.pending, editable: c.editable })),
    rows: s.rows.map((r) => ({ key: r.key, kind: r.kind, y: r.y, h: r.h })), cursors: s.cursors, others: s.others };
});
const until = async (p, fn, arg, ms = 8000) => {
  try { await p.page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};

const A = await open("anna");
const B = await open("ben");
const ready = await A.page.evaluate(() => __arrange.status());
ok("page loads with engine and canvas", ready.engine, JSON.stringify(ready));

// 1. Demo song from A reaches B with waveforms.
await A.page.click("#demo");
const synced = await until(B, () => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, 15000);
const sb = await scene(B);
ok("demo song syncs to B with waveforms", synced, `${sb.clips.length} clips on ${sb.rows.length} rows`);

// 2. Playback through the Wasm engine.
await A.page.click("#play");
await sleep(1500);
const play = await A.page.evaluate(() => ({ q: __arrange.status().quanta, pos: __arrange.engine.position(), playing: __arrange.engine.playing() }));
ok("A plays: engine renders and the playhead moves", play.playing && play.q > 100 && play.pos > 0, JSON.stringify(play));
const meters = await A.page.evaluate(() => [...document.querySelectorAll(".vol .m")].filter((m) => parseFloat(m.style.width) > 0).length);
ok("track meters light up", meters > 0, `${meters} meter bars moving`);
const seen = await until(B, () => __arrange.scene().others.length > 0);
ok("B sees A's playhead", seen);
await A.page.click("#stop");

// 3. Move a clip on the canvas: B sees the new position.
const canvasBox = await A.page.locator("#canvas").boundingBox();
const view = await A.page.evaluate(() => ({ ppt: __arrange.st.pxPerTick, scroll: __arrange.st.scrollTick, scrollY: __arrange.st.scrollY, bar: __arrange.model.ticksPerBar() }));
const sa = await scene(A);
const bass = sa.clips.find((c) => c.name === "Bass" && c.editable);
const row = sa.rows[bass.row];
const x = canvasBox.x + (bass.s - view.scroll) * view.ppt + 40;
const y = canvasBox.y + 40 + row.y - view.scrollY + row.h / 2;
await A.page.mouse.move(x, y);
await A.page.mouse.down();
await A.page.mouse.move(x + view.bar * view.ppt * 0.5, y, { steps: 6 });
await A.page.mouse.move(x + view.bar * view.ppt, y, { steps: 6 });
await A.page.mouse.up();
const moved = await until(B, ([key, s]) => __arrange.scene().clips.find((c) => c.key === key)?.s === s, [bass.key, bass.s + view.bar]);
ok("A drags Bass one bar later, B sees it", moved);

// 4. Live cursor: A hovers, B sees a named cursor.
await A.page.mouse.move(x + 200, y + 10);
const cursor = await until(B, () => __arrange.scene().cursors.some((c) => c.name.toLowerCase().includes("anna")));
ok("B sees A's live cursor", cursor);

// 5. Takes: B picks a different take for the chorus, A hears it.
const take = await B.page.evaluate(() => {
  const m = __arrange.model;
  const t = m.tracks().find((x) => x.name === "Vocals");
  const chorus = m.sections().find((s) => s.name === "Chorus");
  const before = m.compLane(t, chorus.key);
  const other = t.lanes.find((l) => l.id !== before);
  m.chooseTake(t.id, chorus.key, other.id);
  return { track: t.id, key: chorus.key, lane: other.id };
});
const chosen = await until(A, (t) => {
  const m = __arrange.model;
  return m.compLane(m.tracks().find((x) => x.id === t.track), t.key) === t.lane;
}, take);
ok("B chooses another chorus take, A gets it", chosen);

if (SHOTS) {
  await B.page.mouse.move(canvasBox.x + 700, canvasBox.y + 260);
  await A.page.mouse.move(canvasBox.x + 520, canvasBox.y + 330);
  await sleep(500);
  await A.page.screenshot({ path: `${SHOTS}/arrange-anna.png` });
  await B.page.click("#mixer-toggle");
  await sleep(300);
  await B.page.screenshot({ path: `${SHOTS}/arrange-ben-mixer.png` });
}

await browser.close();
relay.kill();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

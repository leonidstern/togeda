// Automation lanes end to end: volume, pan and Main lanes play and export
// through the Wasm engine, the lane rows edit points with the pointer, and
// Touch, Latch and Write to Selection write the line.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/automation-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... automation-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8099";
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

/** RMS in dB per window, per channel, of one export pass: track -1 is the mix; mode 0 for mixing, 1 as heard. */
const render = (track, mode, windows) => page.evaluate(async ({ track, mode, windows }) => {
  const { model, media, engine } = __arrange;
  await engine.warps.idle();
  const m = engine.prepareExport(model, media);
  const i = track === null ? -1 : engine.trackIndexOf(model.tracks().find((x) => x.name === track).id);
  const ch = m._daw_export_begin(i, mode, 1, 2, 0, 48000);
  const out = m._malloc(4096 * 2 * 4);
  const L = [], R = [];
  for (;;) {
    const got = m._daw_export_render(4096, 1, 1, out);
    if (!got) break;
    const a = m.HEAPF32.slice(out >> 2, (out >> 2) + got * ch);
    for (let k = 0; k < got; k++) { L.push(a[k * ch]); R.push(a[k * ch + ch - 1]); }
  }
  m._daw_export_end();
  m._free(out);
  // A window past the rendered audio is an error, not silence; the -180 dB floor is for a valid window with zero RMS.
  const rms = (x, a, b) => {
    if (!(a >= 0 && b > a && b <= x.length)) throw new Error(`audio window ${a}..${b} is outside the ${x.length} frames rendered`);
    let s = 0;
    for (let k = a; k < b; k++) { if (!Number.isFinite(x[k])) throw new Error(`non-finite sample at ${k}`); s += x[k] * x[k]; }
    return 20 * Math.log10(Math.sqrt(s / (b - a)) || 1e-9);
  };
  return windows.map(([a, b]) => ({ l: rms(L, a, b), r: rms(R, a, b) }));
}, { track, mode, windows });
const fmt = (w) => w.map((x) => `${x.l.toFixed(1)}/${x.r.toFixed(1)}`).join(", ");

const bass = await page.evaluate(() => {
  const m = __arrange.model;
  const t = m.tracks().find((x) => x.name === "Bass");
  const cs = m.clips().filter((c) => c.span.t === t.id && !c.lane).sort((a, b) => a.span.s - b.span.s);
  const c = cs[0];
  const len = Math.min(m.srcToTicks(c, c.span.n), m.ticksPerBar() * 4);
  return { id: t.id, s: c.span.s, len, f: (tick) => tick, fs: m.ticksToFrames(c.span.s), fe: m.ticksToFrames(c.span.s + len) };
});
const q = Math.floor((bass.fe - bass.fs) / 4);
const win = [[bass.fs + 2400, bass.fs + q], [bass.fs + 3 * q, bass.fe - 2400]];
const t = (k) => Math.round(bass.s + bass.len * k); // a tick k of the way through the window

// ---------- Engine: lanes play in the mix and "As heard" stems, not in "For mixing" ones ----------

const heard0 = await render("Bass", 1, win), dry0 = await render("Bass", 0, win);
await page.evaluate(({ id, a, b }) => __arrange.model.editAuto(id, "vol", { put: [{ tick: a, v: 0 }, { tick: b, v: -60 }] }), { id: bass.id, a: t(0.5), b: t(0.7) });
await sleep(300);
const heard1 = await render("Bass", 1, win), dry1 = await render("Bass", 0, win);
ok("volume lane: before its first point the stem is unchanged", Math.abs(heard1[0].l - heard0[0].l) < 0.05, `${fmt(heard0)} -> ${fmt(heard1)}`);
ok("volume lane: after a point at -60 the stem is silent", heard1[1].l < -100, fmt(heard1));
ok("For mixing stems leave automation out", Math.abs(dry1[1].l - dry0[1].l) < 0.05, `${fmt(dry0)} -> ${fmt(dry1)}`);

await page.evaluate(({ id }) => __arrange.model.setAutoRead(id, "vol", false), { id: bass.id });
await sleep(300);
const off = await render("Bass", 1, win);
ok("Off: the lane stops playing", Math.abs(off[1].l - heard0[1].l) < 0.05, fmt(off));
await page.evaluate(({ id }) => { const m = __arrange.model; m.setAutoRead(id, "vol", true); m.editAuto(id, "vol", { remove: m.autoLane(id, "vol").pts.map((p) => p.id) }); }, { id: bass.id });

await page.evaluate(({ id, a }) => __arrange.model.editAuto(id, "pan", { put: [{ tick: a, v: -1 }] }), { id: bass.id, a: t(0) });
await sleep(300);
const panned = await render("Bass", 1, win);
ok("pan lane: hard left leaves the right side silent", panned[1].r < -100 && panned[1].l > heard0[1].l - 1, fmt(panned));
await page.evaluate(({ id }) => { const m = __arrange.model; m.editAuto(id, "pan", { remove: m.autoLane(id, "pan").pts.map((p) => p.id) }); }, { id: bass.id });

// The mix's baseline just before: the demo's better audio copies can still
// be arriving earlier on, which moves the mix a few tenths of a dB.
const mix0 = await render(null, 1, win);
await page.evaluate(({ a, b }) => { const m = __arrange.model; m.editAuto(m.masterId(), "vol", { put: [{ tick: a, v: 0 }, { tick: b, v: -60 }] }); }, { a: t(0.5), b: t(0.7) });
await sleep(300);
const mix1 = await render(null, 1, win);
ok("Main lane: the mix fades out", Math.abs(mix1[0].l - mix0[0].l) < 0.05 && mix1[1].l < -100, `${fmt(mix0)} -> ${fmt(mix1)}`);
await page.evaluate(() => { const m = __arrange.model, id = m.masterId(); m.editAuto(id, "vol", { remove: m.autoLane(id, "vol").pts.map((p) => p.id) }); });

// ---------- Lane rows: A shows them, the pointer edits points ----------

await page.evaluate(() => __arrange.locate(0));
await page.locator("#canvas").click({ position: { x: 5, y: 5 } }).catch(() => {});
// Where every track and Main sit: showing automation moves none of them (Leo 2026-10-29, as in Live and Logic).
const places = () => page.evaluate(() => __arrange.rows().filter((r) => r.kind === "track" || r.kind === "master").map((r) => `${r.key} ${r.y} ${r.h}`).join(", "));
const placesOff = await places();
await page.keyboard.press("a");
await page.waitForFunction(() => __arrange.rows().some((r) => r.kind === "auto"), null, { timeout: 3000 }).catch(() => {});
ok("A keeps every track's height and place", (await places()) === placesOff, await places());
ok("A draws each track's lane on its own row", await page.evaluate(() => {
  const rows = __arrange.rows();
  return rows.filter((r) => r.kind === "track" || r.kind === "master")
    .every((t) => rows.some((r) => r.kind === "auto" && r.over && r.trackId === t.trackId && r.y === t.y && r.h === t.h));
}));
ok("its pickers sit in the track's header, with no lane header of their own", await page.evaluate((id) =>
  !!document.querySelector(`[data-auto-on-track="${id}"] [data-auto-target]`) && !document.querySelector(`#header-rows > .th.auto[data-auto="${id}/vol"]`), bass.id));
const autoRows = await page.evaluate(() => __arrange.rows().filter((r) => r.kind === "auto").map((r) => r.key));
ok("A shows a Volume lane on each track and Main", autoRows.length >= 2 && autoRows.includes("master/auto:vol"), autoRows.join(" "));

const box = await page.locator("#canvas").boundingBox();
const geo = () => page.evaluate((key) => {
  const a = __arrange, i = a.rows().findIndex((r) => r.key === key), r = a.rows()[i];
  return { ppt: a.st.pxPerTick, scroll: a.st.scrollTick, scrollY: a.st.scrollY, ruler: a.rulerH, y: r.y, h: r.h, top: r.over ? 21 : 6 };
}, `${bass.id}/auto:vol`);
// Screen point for a tick and a lane height (0 bottom, 1 top); on its track the lane starts under the clips' name bars (canvas.ts autoBox).
const at = (g, tick, f) => ({ x: box.x + (tick - g.scroll) * g.ppt, y: box.y + g.ruler + g.y - g.scrollY + (g.h - 6) - f * (g.h - 6 - g.top) });
const pts = () => page.evaluate((id) => __arrange.model.autoLane(id, "vol")?.pts.map((p) => [p.tick, +p.v.toFixed(2)]) ?? [], bass.id);
const ticksPerBar = await page.evaluate(() => __arrange.model.ticksPerBar());
let g = await geo();
// The line sits at the track's 0 dB, fader position 0.8.
let p = at(g, ticksPerBar * 2, 0.8);
await page.mouse.click(p.x, p.y);
await page.waitForFunction((id) => __arrange.model.autoLane(id, "vol")?.pts.length === 1, bass.id, { timeout: 3000 }).catch(() => {});
let now = await pts();
ok("click on the line adds a point at the line's value", now.length === 1 && Math.abs(now[0][1]) < 0.5, JSON.stringify(now));
await page.mouse.move(p.x, p.y);
await page.mouse.down();
await page.mouse.move(p.x, p.y + 8, { steps: 4 });
await page.mouse.move(p.x, p.y + 16, { steps: 4 });
await page.mouse.up();
now = await pts();
ok("dragging a point lowers it", now.length === 1 && now[0][1] < -3, JSON.stringify(now));
// Empty space above the line: a click adds a point at that height.
p = at(g, ticksPerBar * 4, 0.95);
await page.mouse.click(p.x, p.y);
await page.waitForFunction((id) => __arrange.model.autoLane(id, "vol")?.pts.length === 2, bass.id, { timeout: 3000 }).catch(() => {});
now = await pts();
ok("click on empty lane space adds a point at that height", now.length === 2 && now[1][1] > 2, JSON.stringify(now));
// Double-click the second point (its height from the lane: dbToPos).
const f2 = now[1][1] >= 0 ? 0.8 + 0.2 * (now[1][1] / 6) : null;
p = at(g, now[1][0], f2 ?? 0.8);
await page.mouse.dblclick(p.x, p.y);
await page.waitForFunction((id) => __arrange.model.autoLane(id, "vol")?.pts.length === 1, bass.id, { timeout: 3000 }).catch(() => {});
ok("double-click on a point removes it", (await pts()).length === 1, JSON.stringify(await pts()));

// A drag on empty space selects a time range; Delete removes its points.
await page.evaluate(({ id, a, b }) => __arrange.model.editAuto(id, "vol", { put: [{ tick: a, v: -6 }, { tick: b, v: -12 }] }), { id: bass.id, a: ticksPerBar * 6, b: ticksPerBar * 7 });
g = await geo();
const r0 = at(g, ticksPerBar * 5.5, 0.1), r1 = at(g, ticksPerBar * 7.5, 0.1);
await page.mouse.move(r0.x, r0.y);
await page.mouse.down();
await page.mouse.move((r0.x + r1.x) / 2, r0.y, { steps: 5 });
await page.mouse.move(r1.x, r1.y, { steps: 5 });
await page.mouse.up();
const sel = await page.evaluate(() => __arrange.st.autoSel && { s: __arrange.st.autoSel.s, e: __arrange.st.autoSel.e, n: __arrange.st.autoSel.ids.length });
ok("a drag on empty lane space selects a time range", sel && sel.e > sel.s && sel.n === 2, JSON.stringify(sel));
await page.keyboard.press("Delete");
now = await pts();
ok("Delete removes the points in the range", now.length === 1, JSON.stringify(now));

// Write to Selection: the value heard now, flat across the range, with the line outside kept.
await page.evaluate(({ id, a, b }) => {
  const a_ = __arrange;
  a_.model.setTrack(id, { volumeDb: -9 });
  a_.model.editAuto(id, "vol", { remove: a_.model.autoLane(id, "vol").pts.map((p) => p.id) });
  a_.model.setAutoRead(id, "vol", true);
  a_.st.autoSel = { node: id, target: "vol", s: a, e: b, ids: [] };
  a_.autoEdit.writeToSelection();
}, { id: bass.id, a: t(0.5), b: t(0.7) });
now = await pts();
ok("Write to Selection puts the current value across the range", now.length === 4 && now.every((x) => Math.abs(x[1] + 9) < 0.05)
  && now[1][0] === t(0.5) && now[2][0] === t(0.7), JSON.stringify(now));
await page.evaluate((id) => { const m = __arrange.model; m.setTrack(id, { volumeDb: 0 }); m.editAuto(id, "vol", { remove: m.autoLane(id, "vol").pts.map((p) => p.id) }); }, bass.id);

// ---------- On the track: name bars still move clips, more lanes open under the track ----------

{
  const clip = await page.evaluate((id) => { const c = __arrange.model.clips().find((x) => x.span.t === id && !x.lane); return { id: c.id, s: c.span.s }; }, bass.id);
  const g2 = await geo(), x0 = box.x + (clip.s - g2.scroll) * g2.ppt + 40, y0 = box.y + g2.ruler + g2.y - g2.scrollY + 9; // the name bar
  await page.mouse.move(x0, y0);
  await page.mouse.down();
  await page.mouse.move(x0 + ticksPerBar * g2.ppt / 2, y0, { steps: 6 });
  await page.mouse.move(x0 + ticksPerBar * g2.ppt, y0, { steps: 6 });
  await page.mouse.up();
  const moved = await page.evaluate((id) => __arrange.model.clips().find((x) => x.id === id).span.s, clip.id);
  ok("with automation shown, a clip's name bar still moves it", moved - clip.s === ticksPerBar, `${clip.s} -> ${moved}`);
  ok("and moving it adds no automation point", (await pts()).length === 0, JSON.stringify(await pts()));
  await page.evaluate(({ id, s }) => { const m = __arrange.model, c = m.clips().find((x) => x.id === id); m.setSpan(id, { ...c.span, s }); }, { id: clip.id, s: clip.s });
}
const lanePlace = () => page.evaluate((id) => __arrange.rows().filter((r) => r.trackId === id && r.kind === "auto").map((r) => `${r.laneId}${r.over ? " on" : ""} ${r.y} ${r.h}`).join(", "), bass.id);
const placesOn = await places();
await page.evaluate((id) => __arrange.act.autoLaneShown(id, "pan", true), bass.id);
await sleep(150); // the rows are built on the next frame
const bassRow = await page.evaluate((id) => __arrange.rows().find((r) => r.key === id), bass.id);
ok("Show Pan in Own Lane opens a 44 px lane under the track", (await lanePlace()) === `vol on ${bassRow.y} ${bassRow.h}, pan ${bassRow.y + bassRow.h} 44`, await lanePlace());
ok("and only the tracks under it move down", await page.evaluate(({ before, id }) => {
  const rows = __arrange.rows(), b = rows.find((r) => r.key === id);
  return before.split(", ").every((x) => { const [k, y, h] = x.split(" "), r = rows.find((q) => q.key === k);
    return r && r.h === +h && r.y === (+y > b.y ? +y + 44 : +y); });
}, { before: placesOn, id: bass.id }));
await page.evaluate((id) => __arrange.act.autoTarget(id, "vol", "pan"), bass.id);
await sleep(150);
ok("picking Pan on the track swaps it with the lane under it", (await lanePlace()).startsWith("pan on") && (await lanePlace()).includes("vol " + (bassRow.y + bassRow.h)), await lanePlace());
await page.evaluate((id) => { __arrange.act.autoTarget(id, "pan", "vol"); __arrange.act.autoLaneShown(id, "pan", false); }, bass.id);
await sleep(150);
ok("Hide This Lane takes the lane away again", (await places()) === placesOn && !(await lanePlace()).includes("pan"), await lanePlace());

// ---------- Touch and Latch: moves while playing are written to the lane ----------

const record = async (mode, holdMs, afterMs) => {
  await page.evaluate(({ id, mode }) => { __arrange.act.autoMode(id, mode); __arrange.locate(0); __arrange.play(); }, { id: bass.id, mode });
  await sleep(600);
  for (let k = 0; k <= 10; k++) {
    await page.evaluate(({ id, v }) => __arrange.act.volume(id, v, false), { id: bass.id, v: -k * 2 });
    await sleep(holdMs / 10);
  }
  await page.evaluate(({ id }) => __arrange.act.volume(id, -20, true), { id: bass.id });
  await sleep(afterMs);
  await page.evaluate(() => __arrange.stop());
  await sleep(200);
  return pts();
};
now = await record("touch", 600, 600);
const tpb = ticksPerBar;
ok("Touch writes the moves while held", now.length >= 4 && now.some((x) => x[1] <= -19), JSON.stringify(now.map((x) => x[1])));
ok("Touch returns to the old line after release", now.length > 0 && Math.abs(now.at(-1)[1]) < 0.05, `last ${JSON.stringify(now.at(-1))}`);
await page.evaluate((id) => { const m = __arrange.model; m.editAuto(id, "vol", { remove: m.autoLane(id, "vol").pts.map((p) => p.id) }); }, bass.id);
now = await record("latch", 600, 800);
const holds = now.filter((x) => Math.abs(x[1] + 20) < 0.05);
ok("Latch holds the last value until Stop", holds.length >= 2 && holds.at(-1)[0] - holds[0][0] > tpb / 8, JSON.stringify(now.slice(-4)));
ok("Latch lets go of the value at Stop", await page.evaluate((id) => !__arrange.st.liveVol.has(id), bass.id));

// A move on a lane that plays, in Read, is heard until release and then the lane takes over.
await page.evaluate((id) => __arrange.act.autoMode(id, "read"), bass.id);
const kept = await page.evaluate((id) => { const a = __arrange; a.act.volume(id, -30, true); return a.model.track(id).volumeDb; }, bass.id);
ok("Read: letting go of a control leaves the static value alone", kept === 0, `volumeDb ${kept}`);

// ---------- Screenshot for the guide ----------

if (SHOTS) {
  await page.evaluate(({ id, tpb }) => {
    const m = __arrange.model;
    m.editAuto(id, "vol", { remove: m.autoLane(id, "vol").pts.map((p) => p.id) });
    m.editAuto(id, "vol", { put: [{ tick: tpb * 2, v: 0 }, { tick: tpb * 4, v: -24 }, { tick: tpb * 6, v: -24 }, { tick: tpb * 8, v: 0 }] });
    m.editAuto(m.masterId(), "vol", { put: [{ tick: tpb * 14, v: 0 }, { tick: tpb * 16, v: -60 }] });
    m.editAuto(id, "pan", { put: [{ tick: tpb * 8, v: 0 }, { tick: tpb * 10, v: -0.6 }, { tick: tpb * 12, v: 0.6 }] });
    __arrange.act.autoLaneShown(id, "pan", true); // Pan in its own lane under the track
    __arrange.act.autoMode(id, "touch");
    __arrange.st.autoSel = { node: id, target: "vol", s: tpb * 10, e: tpb * 12, ids: [] };
  }, { id: bass.id, tpb });
  await page.mouse.move(box.x + box.width - 40, box.y + box.height - 40);
  await page.waitForFunction(() => !document.querySelector("#toast")?.textContent?.trim(), null, { timeout: 8000 }).catch(() => {});
  await sleep(500);
  await page.screenshot({ path: `${SHOTS}/automation.png` });
}

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

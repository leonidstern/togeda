// Bitwig picks end to end (Leo 2026-10-31, "do recs" on the Bitwig page):
// typed automation point values and Hold (1), Automation Follows Edit (2),
// each insert's latency on its line and card (3), and the clip gain step
// buttons (4); slipping the audio inside a clip (8) and stretching a clip
// from its edge, Pro Tools' TCE Trim (9).
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/bitwig-recs-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2], SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... bitwig-recs-e2e.mjs <app url> [screenshot dir]");
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const PORT = process.env.RELAY_PORT ?? "8106";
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
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: SHOTS ? 2 : 1 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 4, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";
const undo = async () => { await page.keyboard.press(`${mod}+z`); await sleep(300); };
const shot = async (name, clip) => { if (SHOTS) await page.screenshot({ path: join(SHOTS, name), ...(clip ? { clip } : {}) }); };

const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
const first = (track) => page.evaluate((t) => __arrange.model.clips().filter((c) => c.span.t === t && !c.lane).sort((a, b) => a.span.s - b.span.s)[0], track);
const pts = (track, target = "vol") => page.evaluate(({ t, target }) => (__arrange.model.autoLane(t, target)?.pts ?? []).map((p) => [p.tick, Math.round(p.v * 10) / 10, p.sub]), { t: track, target });
const bass = ids.Bass, vocals = ids.Keys;

// ---------- 4. Clip gain step buttons ----------
const c0 = await first(bass);
await page.evaluate((id) => { __arrange.st.selection = [id]; __arrange.act.invalidate(); }, c0.id);
await page.waitForSelector("[data-gain-step='6']");
const gain = () => page.evaluate((id) => __arrange.model.clipById(id).gainDb, c0.id);
const g0 = await gain();
await page.click("[data-gain-step='6']");
await page.click("[data-gain-step='-1']");
await sleep(200);
ok("gain steps: +6 then −1 adds 5 dB", Math.abs((await gain()) - (g0 + 5)) < 1e-6, `${g0} -> ${await gain()}`);
await shot("clip-gain-steps.png", await page.locator("#bottom .inspector").first().boundingBox());
await undo();
ok("gain steps: each press is its own undo step", Math.abs((await gain()) - (g0 + 6)) < 1e-6, `${await gain()}`);
await undo();

// ---------- 1. Typed point values and Hold ----------
await page.evaluate(() => { __arrange.st.selection = []; __arrange.act.invalidate(); });
await page.evaluate(({ id, b }) => __arrange.model.editAuto(id, "vol", { put: [{ tick: 2 * b, v: -6 }, { tick: 4 * b, v: -18 }, { tick: 6 * b, v: -3 }] }), { id: bass, b: bar });
await page.evaluate(() => { if (!__arrange.st.autoShow) __arrange.act.toggleAuto(); });
await page.evaluate((id) => __arrange.revealTrack(id), bass);
const laneIds = await page.evaluate((id) => __arrange.model.autoLane(id, "vol").pts.map((p) => p.id), bass);
await page.evaluate(({ id, sel }) => { __arrange.st.autoSel = { node: id, target: "vol", s: 0, e: 0, ids: [sel] }; __arrange.act.invalidate(false); }, { id: bass, sel: laneIds[0] });
await page.waitForSelector("#point-value");
ok("point panel: shows in the Detail View with the point's value", (await page.inputValue("#point-value")).includes("-6.0"), await page.inputValue("#point-value"));
await page.fill("#point-value", "-9");
await page.press("#point-value", "Enter");
await sleep(200);
ok("point panel: typing a value sets the point", (await pts(bass))[0][1] === -9, JSON.stringify(await pts(bass)));
await page.fill("#point-time", "2.1.1");
await page.press("#point-time", "Enter");
await sleep(200);
ok("point panel: typing a time moves the point to bar 2", (await pts(bass))[0][0] === bar, JSON.stringify(await pts(bass)));
await page.click("#point-hold");
await sleep(200);
const held = await pts(bass);
ok("Hold: a point at the next point's time carries the value, before it", held.length === 4 && held[1][0] === 4 * bar && held[1][1] === -9 && held[1][2] < held[2][2], JSON.stringify(held));
ok("Hold: the button reads On", (await page.textContent("#point-hold")).trim() === "On");
await page.evaluate(() => { const a = __arrange; a.st.scrollY = 0; a.st.scrollTick = 0; a.act.invalidate(); });
await page.evaluate(() => { const t = document.querySelector("#toast"); if (t) t.style.visibility = "hidden"; }); // the gain step's undo note
await page.mouse.move(1200, 860);
await sleep(400);
await shot("automation-point.png");
await page.click("#point-hold");
await sleep(200);
ok("Hold: off again removes the extra point", JSON.stringify((await pts(bass)).map((p) => p[2])) === "[0,0,0]", JSON.stringify(await pts(bass)));

await page.evaluate(() => { const t = document.querySelector("#toast"); if (t) t.style.visibility = ""; });

// ---------- 2. Automation Follows Edit ----------
// Off (the default): a moved clip leaves its automation on the timeline.
await page.evaluate((id) => { const m = __arrange.model; m.editAuto(id, "vol", { remove: (m.autoLane(id, "vol")?.pts ?? []).map((p) => p.id) }); }, vocals);
const v0 = await first(vocals);
const len = await page.evaluate((id) => __arrange.model.lengthTicks(__arrange.model.clipById(id)), v0.id);
const a = v0.span.s + Math.round(len / 4), z = v0.span.s + Math.round((len * 3) / 4);
await page.evaluate(({ id, a, z }) => __arrange.model.editAuto(id, "vol", { put: [{ tick: a, v: -12 }, { tick: z, v: -2 }] }), { id: vocals, a, z });
ok("Follows Edit: off by default", !(await page.evaluate(() => __arrange.st.autoFollows)));
await page.evaluate((id) => { __arrange.st.selection = [id]; __arrange.st.autoSel = null; __arrange.act.invalidate(); }, v0.id);
await page.evaluate(() => { __arrange.st.nudge = "1"; }); // a bar per press
await page.evaluate(() => __arrange.command("nudge-right"));
await sleep(300);
ok("Follows Edit off: the clip moves, its points stay", JSON.stringify((await pts(vocals)).map((p) => p[0])) === JSON.stringify([a, z]), JSON.stringify(await pts(vocals)));
await undo();
await page.evaluate(() => __arrange.command("auto-follows"));
ok("Follows Edit: the command turns it on and remembers it", await page.evaluate(() => __arrange.st.autoFollows && localStorage.getItem("togeda.autoFollows") === "1"));
await page.evaluate((id) => { __arrange.st.selection = [id]; __arrange.act.invalidate(); }, v0.id);
await page.evaluate(() => __arrange.command("nudge-right"));
await sleep(300);
const moved = await pts(vocals);
const at = (list, t) => list.find((p) => p[0] === t);
ok("Follows Edit on: the points move a bar with the clip", !!at(moved, a + bar) && at(moved, a + bar)[1] === -12 && !!at(moved, z + bar) && at(moved, z + bar)[1] === -2 && !at(moved, a), JSON.stringify(moved));
ok("Follows Edit on: the clip moved a bar", (await page.evaluate((id) => __arrange.model.clipById(id).span.s, v0.id)) === v0.span.s + bar);
await undo();
ok("Follows Edit on: one Cmd+Z puts clip and points back", (await page.evaluate((id) => __arrange.model.clipById(id).span.s, v0.id)) === v0.span.s
  && JSON.stringify((await pts(vocals)).map((p) => p[0])) === JSON.stringify([a, z]), JSON.stringify(await pts(vocals)));
const menu = await page.evaluate((t) => __arrange.autoEdit.menu(t, "vol", null).filter((x) => typeof x === "object").map((x) => [x.id, !!x.checked]), vocals);
ok("Follows Edit: the lane's menu shows it ticked", menu.some(([id, c]) => id === "auto-follows" && c), JSON.stringify(menu));
await page.evaluate(() => __arrange.command("auto-follows"));

// ---------- 3. Insert latency ----------
await page.evaluate(() => { if (__arrange.st.autoShow) __arrange.act.toggleAuto(); __arrange.st.selection = []; __arrange.act.invalidate(); });
const fx = await page.evaluate((id) => {
  const { model, bridge } = __arrange;
  const t = model.track(id);
  if (!t.fx.length) model.addFx(id, { key: "lim1", plugin: "test:limiter", name: "Pro-L 2", vendor: "FabFilter", format: "VST3" });
  const fx = model.track(id).fx;
  bridge.state = "ready"; bridge.scanning = false;
  bridge.plugins = fx.map((f) => ({ id: f.plugin, format: f.format, name: f.name, vendor: f.vendor, version: "", category: "" }));
  bridge.chains.set(id, { stream: 0, latency: 2400, slots: fx.map((f, i) => ({ key: f.key, plugin: f.plugin, name: f.name, status: "ok", latency: i === 0 ? 2400 : 0 })) });
  bridge.change("ready");
  return fx.map((f) => f.key);
}, vocals);
await page.evaluate((id) => __arrange.revealTrack(id), vocals);
await sleep(400);
const line = await page.locator(`[data-insert-latency="${fx[0]}"]`).first().textContent().catch(() => "");
ok("latency: the insert line shows 2400 samples as 50.0 ms", line === "50.0 ms", line);
const hdr = await page.locator(`[data-insert="${fx[0]}"]`).first().boundingBox();
if (hdr) await shot("insert-latency.png", { x: Math.max(0, hdr.x - 160), y: hdr.y - 40, width: 420, height: 110 });

// ---------- 8. Slip the audio inside a clip ----------
const xy = (track, tick, f) => page.evaluate(({ track, tick, f }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + (r.h - 6) * f };
}, { track, tick, f });
const slipDown = async () => { await page.keyboard.down("Control"); await page.keyboard.down(process.platform === "darwin" ? "Meta" : "Shift"); };
const slipUp = async () => { await page.keyboard.up(process.platform === "darwin" ? "Meta" : "Shift"); await page.keyboard.up("Control"); };
const clipNow = (id) => page.evaluate((id) => { const m = __arrange.model, c = m.clipById(id); return { ...c.span, len: m.lengthTicks(c), wb: c.wb, on: !!c.warp?.on }; }, id);
await page.evaluate(() => { const a = __arrange; a.st.selection = []; a.st.scrollY = 0; a.st.scrollTick = 0; a.act.invalidate(); });
// A clip cut from the middle of its file (4 bars from bar 2 of the audio), so the audio can slide both ways.
await page.evaluate(({ id, b }) => { const m = __arrange.model, c = m.clipById(id), f = Math.round(m.srcPerTick(c) * b); m.setSpan(id, { ...c.span, o: f, n: 4 * f }); }, { id: c0.id, b: bar });
await page.evaluate((id) => __arrange.revealTrack(id), bass);
await sleep(300);
const s0 = await clipNow(c0.id);
const mid = s0.s + s0.len / 2, dir = s0.o > 0 ? 1 : -1; // audio later needs audio before the clip's start
const p1 = await xy(bass, mid, 0.6), p2 = await xy(bass, mid + dir * bar / 2, 0.6);
await slipDown();
await page.mouse.move(p1.x, p1.y); await page.mouse.down(); await page.mouse.move(p2.x, p2.y, { steps: 8 });
const slipText = await page.evaluate(() => document.querySelector("#info-text")?.textContent ?? "");
await page.mouse.up();
await slipUp();
await sleep(200);
const s1 = await clipNow(c0.id);
ok("slip: the audio moves inside the clip", s1.o !== s0.o && Math.sign(s0.o - s1.o) === dir, `${s0.o} -> ${s1.o}`);
ok("slip: the clip's place and length stay", s1.s === s0.s && s1.n === s0.n && s1.t === s0.t, JSON.stringify([s0, s1]));
ok("slip: no right-click menu opened", !(await page.locator("[role=menu]").count()));
ok("slip: the info bar says what it does", /inside the clip/.test(slipText), slipText);
await undo();
ok("slip: one Cmd+Z puts the audio back", (await clipNow(c0.id)).o === s0.o);

// ---------- 9. Stretch from an edge (TCE Trim) ----------
const e1 = await xy(bass, s0.s + s0.len, 0.6), e2 = await xy(bass, s0.s + s0.len + bar, 0.6);
await slipDown();
await page.mouse.move(e1.x - 2, e1.y); await page.mouse.down(); await page.mouse.move(e2.x - 2, e2.y, { steps: 8 });
const stretchText = await page.evaluate(() => document.querySelector("#info-text")?.textContent ?? "");
await shot("clip-stretch.png", await page.evaluate(({ a, b }) => ({ x: Math.max(0, a.x - 420), y: a.y - 70, width: b.x - a.x + 600, height: 140 }), { a: e1, b: e2 }));
await page.mouse.up();
await slipUp();
await sleep(200);
const s2 = await clipNow(c0.id);
ok("stretch: the end goes a bar later, the start stays", Math.abs(s2.len - (s0.len + bar)) <= bar / 32 && s2.s === s0.s, `${s0.len} -> ${s2.len}`);
ok("stretch: the same audio, warped to fit", s2.o === s0.o && s2.n === s0.n && s2.on, JSON.stringify(s2));
ok("stretch: the info bar shows the percentage", /Stretch to \d/.test(stretchText), stretchText);
await undo();
const s3 = await clipNow(c0.id);
ok("stretch: one Cmd+Z puts it back", Math.abs(s3.len - s0.len) < 1 && s3.on === s0.on && s3.wb === s0.wb, JSON.stringify(s3));
// The left edge: the end stays and the start moves.
const l1 = await xy(bass, s0.s, 0.6), l2 = await xy(bass, s0.s + bar, 0.6);
await slipDown();
await page.mouse.move(l1.x + 2, l1.y); await page.mouse.down(); await page.mouse.move(l2.x + 2, l2.y, { steps: 8 }); await page.mouse.up();
await slipUp();
await sleep(200);
const s4 = await clipNow(c0.id);
ok("stretch from the start: the end stays, a bar shorter", Math.abs(s4.s + s4.len - (s0.s + s0.len)) <= bar / 32 && Math.abs(s4.len - (s0.len - bar)) <= bar / 32, JSON.stringify([s0, s4]));
await undo();

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

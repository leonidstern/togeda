// Bitwig picks end to end (Leo 2026-10-31, "do recs" on the Bitwig page):
// typed automation point values and Hold (1), Automation Follows Edit (2),
// each insert's latency on its line and card (3), and the clip gain step
// buttons (4).
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/bitwig-recs-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";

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

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Plug-in tracks end to end: arrange.html in headless Chromium, the relay,
// and daw-bridge-headless with its built-in test plug-ins on port 47800.
// Pairs over wss, inserts plug-ins from the panel, plays, and checks that
// the processed audio is what plays (Test Gain at 0 silences a soloed track)
// with no dropouts. Saves screenshots when a folder is given.
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        node web/scripts/bridge-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, DATABASE_URL, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !DATABASE_URL || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... bridge-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8092";
const project = randomUUID();
const CODE = "135790";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const procs = [];
const run = (cmd, env) => {
  const p = spawn(cmd, [], { env: { ...process.env, ...env }, stdio: ["ignore", "inherit", "inherit"] });
  procs.push(p);
};
process.on("exit", () => procs.forEach((p) => p.kill()));
run(RELAY_BIN, { PORT, SUPABASE_URL: "" });
run(BRIDGE_BIN, { DAW_BRIDGE_DATA: mkdtempSync(join(tmpdir(), "bridge-")), DAW_BRIDGE_CODE: CODE,
  DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_ORIGINS: new URL(APP).origin });
await sleep(1000);

// The bridge's certificate is trusted on a Mac by "Set up Safari"; here Chromium just accepts it.
const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });
await page.goto(`${APP}arrange.html?project=${project}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};

await page.click("#demo");
await until(() => __arrange.model.tracks().length >= 5);
const drums = await page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Drums").id);
await page.click(`.th[data-track="${drums}"] .name`);
// Selecting a track opens its Track View (as in Live). Wait for it: clicking
// the toolbar's Plug-ins button before it draws would toggle it shut again.
await page.waitForSelector("[data-fx=connect]");
await page.click("[data-fx=connect]");
ok("asks for the pairing code", await until(() => __arrange.bridge.state === "pairing"));
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
ok("pairs over wss", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.url.startsWith("wss")),
  await page.evaluate(() => `${__arrange.bridge.state} ${__arrange.bridge.url} ${__arrange.bridge.message}`));
ok("lists the bridge's plug-ins", await until(() => __arrange.bridge.plugins.length === 2));

// Insert from the search box.
for (const name of ["Test Delay", "Test Gain"]) {
  await page.click("[data-fx=add]");
  await page.fill("#fx-search", name);
  await page.press("#fx-search", "Enter");
}
const fx = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx.map((s) => s.name), drums);
ok("inserts plug-ins into the track's chain in the project", fx.join() === "Test Delay,Test Gain", fx.join());
ok("the bridge runs the chain", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), drums),
  await page.evaluate((id) => JSON.stringify(__arrange.bridge.chains.get(id)), drums));
ok("latency is reported", await page.evaluate((id) => __arrange.bridge.chains.get(id).latency, drums) === 1000);
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-panel.png") });

// Offline render (bridge.render, for exports and Commit): Togeda Bridge's own
// copy of the chain, as fast as it goes, latency taken out. Test Delay and
// Test Gain at their defaults pass the input through unchanged.
const rendered = await page.evaluate(async (id) => {
  const N = 48000, T = 4800, x = new Float32Array(N);
  for (let i = 0; i < N; i++) x[i] = Math.sin(i * 0.05) * (i < N / 2 ? 0.5 : 0.1);
  const out = [new Float32Array(N + T), new Float32Array(N + T)];
  let last = -1, ordered = true;
  const t0 = performance.now();
  const { latency } = await __arrange.bridge.render(id, N, { tail: T, read: (p, n) => [x.subarray(p, p + n), x.subarray(p, p + n)],
    write: (p, l, r) => { if (p <= last) ordered = false; last = p; out[0].set(l, p); out[1].set(r, p); } });
  let err = 0, tail = 0;
  for (let i = 0; i < N; i++) err = Math.max(err, Math.abs(out[0][i] - x[i]), Math.abs(out[1][i] - x[i]));
  for (let i = N; i < N + T; i++) tail = Math.max(tail, Math.abs(out[0][i]), Math.abs(out[1][i]));
  return { latency, err, tail, ordered, ms: Math.round(performance.now() - t0) };
}, drums);
ok("renders the chain offline, latency taken out", rendered.latency === 1000 && rendered.err < 1e-6 && rendered.tail < 1e-6 && rendered.ordered,
  JSON.stringify(rendered));
ok("the live chain carries on after a render", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), drums));

// Play: processed audio, no dropouts.
await page.click("#play");
await sleep(3500);
const stats = await page.evaluate(() => ({ links: __arrange.bridge.linkStats, lines: __arrange.bridge.summary() }));
const link = stats.links[0];
ok("plays through the bridge without dropouts", link && link.blocks > 20 && link.dropouts === 0,
  JSON.stringify(link));
console.log(stats.lines.map((l) => `  ${l}`).join("\n"));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-playing.png") });

// Solo the track, then Test Gain to 0: the processed (silent) audio is what plays.
const peak = () => page.evaluate(async () => {
  let m = 0;
  const end = performance.now() + 400;
  while (performance.now() < end) { m = Math.max(m, __arrange.engine.peak(null)); await new Promise((r) => setTimeout(r, 5)); }
  return m;
});
await page.click(`.th[data-track="${drums}"] [data-solo]`);
await sleep(400);
const loud = await peak();
const gainKey = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx[1].key, drums);
await page.click(`[data-fx-slot="${gainKey}"] .nm`);
ok("parameters load", await until(() => document.querySelectorAll(".fx-k [role=slider]").length > 0));
// The wheel over a knob moves it without a click first (as in Live), and the
// plug-in's own text for the new value comes back.
const knob = page.locator(`[data-fx-slot="${gainKey}"] .fx-k [role=slider]`).first();
const before = await knob.getAttribute("aria-valuetext");
await knob.hover();
await page.mouse.wheel(0, -120);
ok("the wheel turns a knob and shows the plug-in's text", await until((args) => {
  const el = document.querySelector(`[data-fx-slot="${args.key}"] .fx-k [role=slider]`);
  return el && el.getAttribute("aria-valuetext") !== args.before;
}, { key: gainKey, before }), `${before} -> ${await knob.getAttribute("aria-valuetext")}`);
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-knobs.png") });
await sleep(600); // the wheel move is written to the project 400 ms after the last notch
await page.evaluate((args) => __arrange.fxPanel.setParam(args.id, args.key, 0, 0), { id: drums, key: gainKey });
await sleep(800);
const quiet = await peak();
ok("plays the processed audio (gain 0 silences the soloed track)", loud > 0.05 && quiet < 0.001, `peak ${loud.toFixed(3)} -> ${quiet.toFixed(4)}`);

// Meters: in/out bars on the devices on screen, from levels of the block
// playing now; Test Gain reports its cut as gain reduction.
ok("devices on screen show in/out meters", await until(() => document.querySelectorAll("[data-fx-io]").length === 2));
const lv = await until((args) => {
  const l = __arrange.bridge.levelNow(args.id, args.key);
  return l && l.in > -60 && l.out < -100 && l.gr !== null && l.gr < -40 ? l : null;
}, { id: drums, key: gainKey });
ok("levels follow the playhead: signal in, silence out, the plug-in's own gain reduction", !!lv,
  JSON.stringify(await page.evaluate((args) => __arrange.bridge.levelNow(args.id, args.key), { id: drums, key: gainKey })));
if (SHOTS) { // the user guide's picture (docs/guide/images/device-meters.png), with some signal coming out
  await page.evaluate((args) => __arrange.fxPanel.setParam(args.id, args.key, 0, 0.4), { id: drums, key: gainKey });
  await sleep(900);
  const r = await page.locator(`[data-fx-slot="${gainKey}"]`).boundingBox();
  await page.screenshot({ path: join(SHOTS, "device-meters.png"), clip: { x: 0, y: r.y - 44, width: Math.min(1440, Math.max(r.x + r.width + 12, 460)), height: r.height + 52 } });
  // The same two in a rack (docs/guide/images/rack.png), then out again.
  const delayKey = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx[0].key, drums);
  await page.click(`[data-fx-slot="${delayKey}"] .nm`);
  await page.click(`[data-fx-slot="${gainKey}"] .nm`, { modifiers: ["Shift"] });
  await page.keyboard.press("Control+g");
  await sleep(1200);
  const g = await page.locator(`[data-fx-slot="${delayKey}"]`).boundingBox();
  await page.screenshot({ path: join(SHOTS, "rack.png"), clip: { x: 0, y: g.y - 72, width: 1440, height: g.height + 80 } });
  await page.keyboard.press("Control+Shift+g");
  await sleep(300);
  await page.evaluate((args) => __arrange.fxPanel.setParam(args.id, args.key, 0, 0), { id: drums, key: gainKey });
}

// A device that is off shows no level (Leo 2026-11-03): its bars stay dark
// while the sound still passes through it to the next one.
{
  const delayKey = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx[0].key, drums);
  await page.evaluate((args) => __arrange.fxPanel.setParam(args.id, args.key, 0, 0.4), { id: drums, key: gainKey });
  // Lit pixels (green, yellow or red) in a device's two bars.
  const lit = (k) => page.evaluate((key) => {
    let n = 0;
    for (const cv of document.querySelectorAll(`[data-fx-io="${key}"] canvas`)) {
      const d = cv.getContext("2d").getImageData(0, 0, cv.width, cv.height).data;
      for (let i = 0; i < d.length; i += 4) if (Math.max(d[i], d[i + 1]) > 120) n++;
    }
    return n;
  }, k);
  await sleep(900);
  ok("a device that is on lights its meters", (await lit(delayKey)) > 0);
  await page.click(`[data-fx-bypass="${delayKey}"]`);
  ok("turning a device off keeps its meter column, dark", await until((k) => !!document.querySelector(`[data-fx-io="${k}"][data-off]`), delayKey));
  await sleep(900);
  const dark = await lit(delayKey), next = await lit(gainKey);
  ok("a device that is off shows no level; the next one still does", dark === 0 && next > 0, `off ${dark} px lit, next ${next} px lit`);
  if (SHOTS) {
    const a = await page.locator(`[data-fx-slot="${delayKey}"]`).boundingBox(), b = await page.locator(`[data-fx-slot="${gainKey}"]`).boundingBox();
    await page.screenshot({ path: join(SHOTS, "device-meters-off.png"), clip: { x: 0, y: a.y - 44, width: Math.min(1440, Math.max(b.x + b.width + 12, 460)), height: a.height + 52 } });
  }
  await page.click(`[data-fx-bypass="${delayKey}"]`);
  await until((k) => !document.querySelector(`[data-fx-io="${k}"][data-off]`), delayKey);
  await sleep(900);
  ok("turning it on again lights it", (await lit(delayKey)) > 0);
  await page.evaluate((args) => __arrange.fxPanel.setParam(args.id, args.key, 0, 0), { id: drums, key: gainKey });
}

// The settings are saved: in the bucket with their hash in the project when
// the api can store them, else inline as before.
ok("saves the plug-in's settings in the project", await until(async (args) => {
  const s = __arrange.model.tracks().find((t) => t.id === args.id).fx.find((x) => x.key === args.key);
  const saved = s?.stateHash ? await __arrange.fxState(s.stateHash) : s?.state;
  return saved && atob(saved).length === 5;
}, { id: drums, key: gainKey }, 6000));

// Configure (as in Live): pick a device's picture and knobs, saved in the project.
{
  const dk = await page.evaluate((id) => __arrange.model.tracks().find((t) => t.id === id).fx[0].key, drums);
  const card = `[data-fx-slot="${dk}"]`;
  const look = () => page.evaluate((args) => __arrange.model.tracks().find((t) => t.id === args.id).fx.find((x) => x.key === args.key).look, { id: drums, key: dk });
  await page.click(`${card} [aria-label^="More for"]`);
  await page.click('[role=menuitem]:has-text("Configure")');
  ok("Configure opens on the card", await until((k) => !!document.querySelector(`[data-fx-configure="${k}"]`), dk));
  // Latency alone
  if (!(await page.locator(`${card} [data-fx-knob="latency"] input`).isChecked())) await page.click(`${card} [data-fx-knob="latency"]`);
  if (await page.locator(`${card} [data-fx-knob="gain"] input`).isChecked()) await page.click(`${card} [data-fx-knob="gain"]`);
  if (SHOTS) {
    const r = await page.locator(card).boundingBox();
    await page.screenshot({ path: join(SHOTS, "configure.png"), clip: { x: 0, y: r.y - 44, width: Math.min(1440, Math.max(r.x + r.width + 12, 460)), height: r.height + 52 } });
  }
  await page.click(`${card} [data-fx-kind="${dk}"]`);
  await page.click('[role=option]:has-text("No picture")');
  await page.click(`${card} [data-fx-look-done="${dk}"]`);
  const l = await look();
  ok("Configure saves the picture and knobs in the project", l.kind === "none" && l.knobs?.join() === "latency", JSON.stringify(l));
  ok("the card shows no picture and only the picked knob", await until((k) => {
    const c = document.querySelector(`[data-fx-slot="${k}"]`);
    const ks = [...c.querySelectorAll(".fx-k [aria-label]")];
    return !c.querySelector(".fx-pic") && ks.length === 1 && /latency/i.test(ks[0].getAttribute("aria-label") ?? "");
  }, dk));
  await page.click(`${card} [aria-label^="More for"]`);
  await page.click('[role=menuitem]:has-text("Configure")');
  await page.click(`${card} [data-fx-look-reset="${dk}"]`);
  await page.click(`${card} [data-fx-look-done="${dk}"]`);
  const back = await look();
  ok("Automatic goes back to the detected picture and knobs", back.kind === null && back.knobs === null, JSON.stringify(back));
}

// The Master's plug-ins: the whole mix goes through them.
await page.click(`.th[data-track="${drums}"] [data-solo]`);
await page.click(`.th[data-track="master"]`);
await page.click("[data-fx=add]");
await page.fill("#fx-search", "Test Gain");
await page.press("#fx-search", "Enter");
const master = await page.evaluate(() => __arrange.model.masterId());
ok("inserts a plug-in on the Master", await until(() => __arrange.model.masterTrack()?.fx.map((s) => s.name).join() === "Test Gain"));
ok("the bridge runs the Master's chain", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), master));
await sleep(1500);
const mixLoud = await peak();
const masterKey = await page.evaluate(() => __arrange.model.masterTrack().fx[0].key);
await page.evaluate((args) => __arrange.fxPanel.setParam(args.id, args.key, 0, 0), { id: master, key: masterKey });
await sleep(1200);
const mixQuiet = await peak();
ok("the mix plays through the Master's plug-ins (gain 0 silences everything)", mixLoud > 0.05 && mixQuiet < 0.001,
  `peak ${mixLoud.toFixed(3)} -> ${mixQuiet.toFixed(4)}`);
// Bypass on Main: every plug-in out, so the mix is back; off again, silent again.
await page.click("#headers [data-bypass-all]");
await sleep(1200);
const bypassed = await peak();
await page.click("#headers [data-bypass-all]");
await sleep(1500);
const back = await peak();
ok("Bypass takes Main's plug-ins out and puts them back", bypassed > 0.05 && back < 0.001,
  `peak ${bypassed.toFixed(3)} bypassed -> ${back.toFixed(4)}`);
const ms =await page.evaluate((id) => __arrange.bridge.linkStats.find((l) => l.track === id), master);
ok("the Master's chain plays without dropouts", ms && ms.blocks > 20 && ms.dropouts === 0, JSON.stringify(ms));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "plugins-master.png") });

await page.click("#stop");

// A reload reconnects to the paired bridge by itself: no Connect click, no code.
await page.reload();
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
ok("reconnects after a reload without asking", await until(() => __arrange.bridge.state === "ready", null, 10000),
  await page.evaluate(() => `${__arrange.bridge.state} ${__arrange.bridge.message}`));
await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

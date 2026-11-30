// Outboard gear (Leo 2026-11-09, "do 1-3"), end to end: arrange.html in
// headless Chromium, the relay, and daw-bridge-headless with its loop-back
// test gear (DAW_BRIDGE_HW=loop:2000: outputs come back into the inputs 2000
// frames later at half level, a test synth clicks on inputs 7-8 on each
// beat while it follows MIDI Clock). Hardware Insert goes on Drums from the
// plug-in list, its card picks Output and Input, Ping sets Delay to the
// round trip, and the Audio menu's Hardware Interface shows the open
// interface; Hardware Instrument goes on a new track with the test synth's
// MIDI port, and Commit Track prints it (no clips) with its clicks on the
// beats; a track with Synth as its Input records it as a take, its clicks
// on the beats too, and the Input menu offers the interface's In 1-2 to In
// 7-8 (they record in Native; Browser says so). Recording recs 3 and 4 (Leo
// 2026-11-10): Calibrate measures the input's latency (the engine's output
// as the "microphone"), and recording over a loop puts each pass on its own
// take lane with its clicks on the beats. With a folder, saves the user
// guide's hardware-insert.png, hardware-instrument.png,
// hardware-interface.png, record-gear.png, input-pairs.png, calibrate.png,
// loop-record.png and loop-takes.png.
// Local only (CI's smoke job has no bridge).
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        node web/scripts/hardware-e2e.mjs http://localhost:4173/ [screenshot dir]
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs";

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, DATABASE_URL, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !DATABASE_URL || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... hardware-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8095";
const CODE = "246813";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const procs = [];
const run = (cmd, env) => { const p = spawn(cmd, [], { env: { ...process.env, ...env }, stdio: ["ignore", "inherit", "inherit"] }); procs.push(p); return p; };
process.on("exit", () => procs.forEach((p) => p.kill()));
run(RELAY_BIN, { PORT, SUPABASE_URL: "" });
run(BRIDGE_BIN, { DAW_BRIDGE_DATA: mkdtempSync(join(tmpdir(), "bridge-")), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_FORMATS: "test",
  DAW_BRIDGE_ORIGINS: new URL(APP).origin, DAW_BRIDGE_HW: "loop:2000", DAW_BRIDGE_HW_MAC: "Anna's MacBook Pro" });
await sleep(1000);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
await page.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
await page.addStyleTag({ content: "#toast, [role=alert] { visibility: hidden !important; }" });

// Pair from Drums' Track View, then Hardware Insert from the plug-in list.
await page.click(`.th[data-track="${ids.Drums}"] .name`);
await page.waitForSelector("[data-fx=connect]");
await page.click("[data-fx=connect]");
await until(() => __arrange.bridge.state === "pairing");
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
ok("pairs with the app, which offers Hardware", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.formats.includes("Hardware")
  && __arrange.bridge.plugins.some((p) => p.id === "Hardware:Insert")));
await page.click("[data-fx=add]");
await page.fill("#fx-search", "Hardware Insert");
await page.press("#fx-search", "Enter");
ok("Hardware Insert runs on Drums", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), ids.Drums));
const key = await page.evaluate((id) => __arrange.model.track(id).fx[0].key, ids.Drums);
ok("its card shows Output and Input", await until((k) => document.querySelector(`[data-hw-out="${k}"]`) && document.querySelector(`[data-hw-in="${k}"]`), key));
ok("the interface opens", await until(() => __arrange.bridge.hardware?.open === true));

// Output 3-4 and Input 3-4 (the defaults), then Ping.
await page.click(`[data-hw-ping="${key}"]`);
ok("Ping sets Delay to the round trip", await until((k) => /Round trip 2000 samples: Delay set/.test(document.querySelector(`[data-hw-ping-result="${k}"]`)?.textContent ?? ""), key, 8000),
  await page.evaluate((k) => document.querySelector(`[data-hw-ping-result="${k}"]`)?.textContent, key));
ok("and the chain's latency follows", await until((id) => (__arrange.bridge.chains.get(id)?.latency ?? 0) > 2000, ids.Drums));
ok("the Delay is saved in the project", await until((a) => {
  const s = __arrange.model.track(a[0]).fx.find((x) => x.key === a[1]);
  return !!(s?.state || s?.stateHash);
}, [ids.Drums, key], 8000));
if (SHOTS) {  // Track View with the card
  const box = await page.locator(`[data-fx-slot="${key}"]`).boundingBox(), tv = await page.locator("#bottom").boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + 10);
  await sleep(300);
  await page.screenshot({ path: join(SHOTS, "hardware-insert.png"), clip: { x: tv.x, y: tv.y, width: Math.min(tv.width, box.x + box.width + 260 - tv.x), height: tv.height } });
}

// Play with the insert: the track plays through the gear, no dropouts from it.
await page.evaluate(() => { __arrange.locate(0); __arrange.play(); });
await sleep(3000);
await page.evaluate(() => __arrange.stop());
const drops = await page.evaluate(() => __arrange.drops.list.filter((d) => d.cause === "plugins"));
ok("playback goes through the gear without plug-in dropouts", drops.length === 0, JSON.stringify(drops));

// Audio menu: Hardware Interface.
await page.click("#audio-toggle");
ok("the Audio menu shows the Hardware Interface", await until(() => /Togeda Test Interface is open at 48 kHz/.test(document.querySelector("#hardware-interface")?.textContent ?? "")));
if (SHOTS) {
  await sleep(400);
  const sec = await page.locator("#hardware-interface").boundingBox(), menu = await page.locator("#audio-menu").boundingBox();
  await page.screenshot({ path: join(SHOTS, "hardware-interface.png"), clip: { x: menu.x, y: sec.y - 4, width: menu.width, height: sec.height + 18 } });
}
await page.keyboard.press("Escape");

// Hardware Instrument on a new audio track, the test synth on In 7-8.
const synth = await page.evaluate((drums) => {
  const m = __arrange.model, id = m.addTrack("Synth", undefined, drums);
  m.doc.commit();
  return id;
}, ids.Drums);
await until((id) => !!document.querySelector(`.th[data-track="${id}"] .name`), synth);
await page.click(`.th[data-track="${synth}"] .name`);
await page.click("[data-fx=add]");
await page.fill("#fx-search", "Hardware Instrument");
await page.press("#fx-search", "Enter");
ok("Hardware Instrument runs on Synth", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), synth));
const skey = await page.evaluate((id) => __arrange.model.track(id).fx[0].key, synth);
await until((k) => document.querySelector(`[data-hw-port="${k}"]`), skey);
await page.click(`[data-hw-port="${skey}"]`);
await page.click("[role=option]:has-text('Togeda Test Synth')");
ok("its MIDI port is the test synth", await until((k) => [...__arrange.bridge.hw.entries()].some(([x, v]) => x.endsWith(`|${k}`) && v.port === "Togeda Test Synth"), skey));
await page.click(`[data-hw-in="${skey}"]`);
await page.click("[role=option]:has-text('In 7-8')");
await sleep(300);
await page.click(`[data-hw-ping="${skey}"]`);
ok("Ping by a note", await until((k) => /Round trip 2300 samples: Delay set/.test(document.querySelector(`[data-hw-ping-result="${k}"]`)?.textContent ?? ""), skey, 8000),
  await page.evaluate((k) => document.querySelector(`[data-hw-ping-result="${k}"]`)?.textContent, skey));
if (SHOTS) {
  const box = await page.locator(`[data-fx-slot="${skey}"]`).boundingBox(), tv = await page.locator("#bottom").boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + 10);
  await sleep(300);
  await page.screenshot({ path: join(SHOTS, "hardware-instrument.png"), clip: { x: tv.x, y: tv.y, width: Math.min(tv.width, box.x + box.width + 260 - tv.x), height: tv.height } });
}

// Calibrate (recs 4): the input is a cable from the engine's own output
// (a MediaStream loop inside the browser), so the round trip is measured.
await page.evaluate(() => {
  navigator.mediaDevices.getUserMedia = async () => {
    const h = __arrange.engine.handle(), ctx = h.emscriptenGetAudioObject(h._daw_context()), node = h.emscriptenGetAudioObject(h._daw_node());
    const d = ctx.createMediaStreamDestination();
    node.connect(d);
    return d.stream;
  };
});
await page.click("#audio-toggle");
await page.click("[data-calibrate]");
ok("Calibrate measures the round trip", await until(() => document.querySelector("[data-calibration]")?.dataset.calibration === "done", null, 15000),
  await page.evaluate(() => document.querySelector("#record-latency")?.textContent));
ok("and takes from the input move back by it", await page.evaluate(() => /Takes move back [\d.]+ ms, calibrated\./.test(document.querySelector("#record-latency")?.textContent ?? "")));
if (SHOTS) {
  await page.mouse.move(0, 0);
  await sleep(300);
  const sec = await page.locator("#record-latency").boundingBox(), menu = await page.locator("#audio-menu").boundingBox();
  await page.screenshot({ path: join(SHOTS, "calibrate.png"), clip: { x: menu.x, y: sec.y - 4, width: menu.width, height: sec.height + 14 } });
}
await page.keyboard.press("Escape");

// Record the gear's return (Leo 2026-11-10, "add it back"): a new track
// whose Input is Synth records it as a take while it plays, in time.
const view = async (v) => {
  await page.evaluate((v) => { const b = document.querySelector("button[data-view]"); if (b?.dataset.view !== v) b?.click(); }, v);
  if (!(await until((v) => document.querySelector("button[data-view]")?.dataset.view === v, v, 5000))) throw new Error(`the "${v}" view didn't show within 5 s`);
};
const take = await page.evaluate((synth) => { const m = __arrange.model, id = m.addTrack("Synth Take", undefined, synth); m.doc.commit(); return id; }, synth);
await view("session");
ok("a new track's Input is None (Leo 2026-11-10)", await page.evaluate((id) => __arrange.model.track(id).input === null
  && document.querySelector(`[data-audio-from="${id}"]`)?.textContent.includes("None"), take));
await page.click(`[data-audio-from="${take}"]`);
// The interface's input pairs are offered too (recs 1 and 2): In 1-2 to In 7-8 on the test gear.
const pairs = await page.evaluate(() => [...document.querySelectorAll("[role=option]")].map((o) => o.textContent.trim()).filter((t) => /^In \d+-\d+$/.test(t)));
ok("the Input menu offers the interface's inputs", pairs.join() === "In 1-2,In 3-4,In 5-6,In 7-8", pairs.join());
if (SHOTS) {
  await sleep(300);
  const lb = await page.getByRole("listbox", { name: "Input for Synth Take" }).boundingBox(), sel = await page.locator(`[data-audio-from="${take}"]`).boundingBox();
  const x = Math.min(lb.x, sel.x) - 8, y = Math.min(lb.y, sel.y) - 8;
  await page.screenshot({ path: join(SHOTS, "input-pairs.png"), clip: { x, y, width: Math.max(lb.x + lb.width, sel.x + sel.width) - x + 8, height: Math.max(lb.y + lb.height, sel.y + sel.height) - y + 8 } });
}
await page.getByRole("option", { name: "Synth", exact: true }).click();
await view("arrange");
await page.evaluate((id) => __arrange.revealTrack(id), take);
await page.click(`[data-arm="${take}"]`);
ok("Synth Take records from Synth", await until((id) => document.querySelector(`[data-from-tag="${id}"]`)?.textContent?.includes("Synth"), take));
await page.evaluate(() => __arrange.locate(0));
await page.click("#record");
ok("recording starts", await until(() => __arrange.rec.on, null, 10000));
await sleep(4000);
await page.click("#record");
ok("the take lands on Synth Take", await until((id) => __arrange.model.tracks().find((t) => t.id === id)?.lanes.length === 1
  && __arrange.model.clips().some((c) => c.span.t === id && c.lane), take, 20000));
await sleep(800);
if (SHOTS) {
  const hd = await page.locator(`.th[data-track="${synth}"]`).boundingBox(), tk = await page.locator(`.th[data-track="${take}"]`).boundingBox();
  await page.screenshot({ path: join(SHOTS, "record-gear.png"), clip: { x: hd.x, y: hd.y - 4, width: hd.width + 560, height: tk.y + tk.height - hd.y + 8 } });
}
const rec = await page.evaluate(async (id) => {
  const m = __arrange.model, t = m.track(id), c = m.clips().find((x) => x.span.t === id && x.lane);
  const pcm = c && await __arrange.media.pcm(c.blob);
  if (!pcm) return null;
  const l = pcm[0], perBeat = 48000 * 60 / m.bpm(), at = m.ticksToFrames(c.span.s) - (c.span.o ?? 0), hits = [];
  for (let i = 0; i < l.length; i++) if (Math.abs(l[i]) > 0.25) { hits.push(at + i); i += 1000; }
  return { src: t.lanes[0].src, channels: pcm.length, secs: +(l.length / 48000).toFixed(2), hits: hits.slice(0, 6), perBeat };
}, take);
ok("its clicks are on the beats", rec && rec.src === "Recorded from Synth" && rec.hits.length > 2
  && rec.hits.every((h) => Math.abs(h / rec.perBeat - Math.round(h / rec.perBeat)) * rec.perBeat < 2), JSON.stringify(rec));

// Loop recording (recs 3): Loop on over bar 2, two passes and most of a third:
// each pass is a take on its own lane at the loop's start, clicks on the
// beats, and the newest whole pass plays on the track.
await page.evaluate(() => {
  const m = __arrange.model, st = __arrange.st;
  st.loop = { on: false, s: m.ticksPerBar(), e: 2 * m.ticksPerBar() };
  st.scrollTick = 0;
  st.pxPerTick = 520 / (2.2 * m.ticksPerBar()); // two bars in the guide's picture
});
await page.click("#loop");
await page.evaluate(() => __arrange.locate(__arrange.st.loop.s));
await page.click("#record");
ok("loop recording starts with Loop on", await until(() => __arrange.rec.on && __arrange.rec.loop, null, 10000) && await page.evaluate(() => __arrange.st.loop.on));
// Where the timeline's recording box is: its pass and the playhead (ticks).
const at = (pass, part) => until(([pass, part]) => {
  const r = __arrange.canvas().rec, st = __arrange.st;
  return r.pass > pass || (r.pass === pass && r.last > st.loop.s + part * (st.loop.e - st.loop.s));
}, [pass, part], 15000);
await at(2, 0.25);
if (SHOTS) {
  const hd = await page.locator(`.th[data-track="${synth}"]`).boundingBox(), tk = await page.locator(`.th[data-track="${take}"]`).boundingBox();
  await page.screenshot({ path: join(SHOTS, "loop-record.png"), clip: { x: hd.x, y: hd.y - 4, width: hd.width + 560, height: tk.y + tk.height - hd.y + 8 } });
}
await at(3, 0.7); // two passes and most of a third
await page.click("#record");
ok("each pass lands as a take of its own (Take 2 on)", await until((id) => __arrange.model.track(id)?.lanes.length >= 4, take, 20000),
  await page.evaluate((id) => JSON.stringify(__arrange.model.track(id)?.lanes.map((l) => l.name)), take));
const passes = await page.evaluate(async (id) => {
  const m = __arrange.model, t = m.track(id), out = [], perBeat = 48000 * 60 / m.bpm(), s = m.ticksPerBar();
  for (const lane of t.lanes.slice(1)) {
    const c = m.clips().find((x) => x.span.t === id && x.lane === lane.id);
    const pcm = c && await __arrange.media.pcm(c.blob);
    if (!pcm) { out.push(null); continue; }
    const l = pcm[0], o = c.span.o ?? 0, at = m.ticksToFrames(c.span.s), hits = [];
    for (let i = o; i < o + c.span.n; i++) if (Math.abs(l[i]) > 0.25) { hits.push(at + i - o); i += 1000; }
    out.push({ name: lane.name, src: lane.src, start: c.span.s === s, whole: c.span.n === m.ticksToFrames(s), bars: +(c.span.n / m.ticksToFrames(s)).toFixed(2), hits: hits.length, onBeat: hits.every((h) => Math.abs(h / perBeat - Math.round(h / perBeat)) * perBeat < 2) });
  }
  // What Main plays over the loop: the newest copy there (Copy to Main).
  const comp = t.comps.filter((c) => c.s <= s && c.e >= 2 * s).sort((a, b) => a.at - b.at).at(-1);
  const whole = t.lanes.slice(1).filter((l, i) => out[i]?.whole).at(-1);
  return { out, main: t.lanes.find((l) => l.id === comp?.lane)?.name, whole: whole?.name };
}, take);
// The last pass may be cut short by Stop; every other pass is the loop's bar.
ok("each pass starts at the loop, a bar long, clicks on the beats", passes.out.length >= 3 && passes.out.every((p, i) => p && p.start
  && (p.whole || i === passes.out.length - 1) && p.hits >= 2 && p.onBeat && p.src === `Recorded from Synth, loop pass ${i + 1}`), JSON.stringify(passes.out));
ok("the newest whole pass plays on the track", passes.main && passes.main === passes.whole, JSON.stringify(passes));
if (SHOTS) {
  await page.click(`.th[data-track="${take}"] [aria-label="Show takes"]`);
  await sleep(500);
  const hd = await page.locator(`.th[data-track="${take}"]`).boundingBox();
  const rows = await page.evaluate((id) => __arrange.rows().filter((r) => r.trackId === id).reduce((h, r) => h + r.h, 0), take);
  await page.screenshot({ path: join(SHOTS, "loop-takes.png"), clip: { x: hd.x, y: hd.y - 4, width: hd.width + 560, height: rows + 8 } });
  await page.click(`.th[data-track="${take}"] [aria-label="Hide takes"]`);
}
await page.click("#loop");

// In a browser, a take from In 1-2 says it records only in the Togeda app (B1)
// (the toast is in textContent: toasts are hidden for the pictures).
await page.evaluate((id) => __arrange.act.audioFrom(id, "hw:0"), take);
await page.click("#record");
ok("in a browser, In 1-2 says it records only in the Togeda app", await until(() => /In 1-2 records only in the Togeda app/.test(document.body.textContent))
  && !(await page.evaluate(() => __arrange.rec.on)));
await page.evaluate((id) => __arrange.act.audioFrom(id, null), take);
await page.click("#record");
ok("with Input None, Record asks for an Input", await until(() => /has no Input/.test(document.body.textContent)) && !(await page.evaluate(() => __arrange.rec.on)));

// Commit Track prints the synth (no clips) over the project's length, in
// real time: the project is cut to its first 4 bars first, to keep it short.
const secs = await page.evaluate(() => {
  const m = __arrange.model, end = 4 * m.ticksPerBar();
  if (m.songEndTick() > end) m.deleteTime(end, m.songEndTick());
  m.doc.commit();
  return m.ticksToFrames(m.songEndTick()) / 48000;
});
const t0 = Date.now();
await page.evaluate((id) => __arrange.commit(id), synth);
const alerts = () => [...document.querySelectorAll("[role=alert]")].map((e) => e.textContent).join(" | ");
const committed = await until(() => __arrange.model.tracks().some((t) => t.name === "Synth Committed"), null, (secs + 30) * 1000);
ok("Commit Track prints the Hardware Instrument, in real time", committed && (Date.now() - t0) / 1000 > secs * 0.8,
  `${((Date.now() - t0) / 1000).toFixed(1)} s for a ${secs.toFixed(1)} s project ${committed ? "" : await page.evaluate(alerts)}`);
if (committed) {
  // The committed clip's audio: the test synth's clicks land on the beats.
  const beats = await page.evaluate(async () => {
    const m = __arrange.model, t = m.tracks().find((x) => x.name === "Synth Committed");
    const c = m.clips().find((x) => x.span.t === t.id);
    const pcm = await __arrange.media.pcm(c.blob);
    if (!pcm) return null;
    const l = pcm[0], hits = [], perBeat = 48000 * 60 / m.bpm();
    for (let i = 0; i < l.length; i++) if (Math.abs(l[i]) > 0.25) { hits.push(i); i += 1000; }
    return { hits: hits.slice(0, 6), perBeat };
  });
  ok("its clicks are on the beats (decoded audio, not none)", !!beats && beats.hits.length > 2 && beats.hits.every((h) => Math.abs(h / beats.perBeat - Math.round(h / beats.perBeat)) * beats.perBeat < 2), JSON.stringify(beats));
}

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

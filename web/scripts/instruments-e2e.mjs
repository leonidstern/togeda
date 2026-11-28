// Instruments on MIDI tracks end to end (Leo 2026-11-28, "it should be just instrument on track"): arrange.html
// in headless Chromium, the relay, and daw-bridge-headless with its test plug-ins (Test Synth: a square wave
// per held note). The picker offers the instrument on a MIDI track (first, ahead of effects) and not on an
// audio track; the notes reach it as note on/off with the audio blocks: playing, the track sounds through
// the instrument (not the test tone), and a printed export has the square wave where the notes are and
// silence where none.
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        node web/scripts/instruments-e2e.mjs http://localhost:4173/

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs";

const APP = process.argv[2];
const { RELAY_BIN, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... instruments-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8094";
const CODE = "135791";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const procs = [];
const run = (cmd, env) => procs.push(spawn(cmd, [], { env: { ...process.env, ...env }, stdio: ["ignore", "inherit", "inherit"] }));
process.on("exit", () => procs.forEach((p) => p.kill()));
run(RELAY_BIN, { PORT, SUPABASE_URL: "" });
run(BRIDGE_BIN, { DAW_BRIDGE_DATA: mkdtempSync(join(tmpdir(), "bridge-")), DAW_BRIDGE_CODE: CODE,
  DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_MIDI: "test", DAW_BRIDGE_ORIGINS: new URL(APP).origin });
await sleep(1000);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 } })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};

// A MIDI track with C4 on beat 1 and A4 on beat 3 (a beat each, 120 BPM: 0.5 s), and the audio track the project starts with.
const ids = await page.evaluate(() => {
  const m = __arrange.model, Q = m.ticksPerBar() / 4;
  const audio = m.tracks()[0].id, keys = m.addMidiTrack("Keys");
  m.addMidiClip({ track: keys, tick: 0, ticks: 4 * Q * 2, notes: [{ p: 60, t: 0, d: Q, v: 100 }, { p: 69, t: 2 * Q, d: Q, v: 100 }] });
  __arrange.st.selectedTrack = keys;
  __arrange.act.invalidate();
  return { audio, keys };
});

// Pair with the bridge from the MIDI track's Track View.
await page.click(`.th[data-track="${ids.keys}"] .name`);
await page.waitForSelector("[data-fx=connect]");
await page.click("[data-fx=connect]");
await until(() => __arrange.bridge.state === "pairing");
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
ok("pairs, and the bridge lists Test Synth as an instrument", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.some((p) => p.id === "Test:Bridge:Synth:1" && p.category === "Instrument")));

// The picker: on the audio track no instruments; on the MIDI track Test Synth, first in the list.
const offered = async (track) => {
  await page.click(`.th[data-track="${track}"] .name`);
  await page.waitForSelector("[data-fx=add]");
  await page.click("[data-fx=add]");
  await page.waitForSelector("[data-fx-insert]");
  const list = await page.$$eval("[data-fx-insert]", (b) => b.map((x) => x.getAttribute("data-fx-insert")));
  await page.keyboard.press("Escape");
  return list;
};
const onAudio = await offered(ids.audio);
ok("an audio track's picker offers no instruments", !onAudio.includes("Test:Bridge:Synth:1"), onAudio.join(", "));
const onMidi = await offered(ids.keys);
ok("a MIDI track's picker offers its instruments first", onMidi[0] === "Test:Bridge:Synth:1", onMidi.join(", "));

// Test Gain first, then the instrument: it goes ahead of the effect, flagged as the instrument.
for (const name of ["Test Gain", "Test Synth"]) {
  await page.click(`.th[data-track="${ids.keys}"] .name`);
  await page.click("[data-fx=add]");
  await page.fill("#fx-search", name);
  await page.press("#fx-search", "Enter");
}
const fx = await page.evaluate((id) => __arrange.model.track(id).fx.map((s) => `${s.name}${s.inst ? " (instrument)" : ""}`), ids.keys);
ok("the instrument sits first, ahead of the effect", fx.join() === "Test Synth (instrument),Test Gain", fx.join());
ok("the chain runs", await until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), ids.keys));

// Playing: the track sounds through the instrument (a square wave at 0.25), not the test tone (a sine at 0.3 × velocity).
const peak = (ms) => page.evaluate(async (ms) => {
  let m = 0;
  const end = performance.now() + ms;
  while (performance.now() < end) { m = Math.max(m, __arrange.engine.peak(null)); await new Promise((r) => setTimeout(r, 5)); }
  return m;
}, ms);
await page.evaluate(() => { __arrange.act.locate(0); __arrange.act.play(); });
const playing = await peak(900);
await page.evaluate(() => __arrange.act.stop());
ok("playing, the MIDI track sounds through its instrument", playing > 0.05, `peak ${playing.toFixed(3)}`);
const stats = await page.evaluate(() => __arrange.bridge.linkStats?.[0] ?? null);
ok("…without dropouts", !stats || stats.dropouts === 0, JSON.stringify(stats));

// A printed export of the track's stem: the square wave at C4 on beat 1 and A4 on beat 3, silence on beats 2 and 4.
const printStem = (id) => page.evaluate(async (id) => {
  const { files } = await __arrange.exportRender({ kind: "stems", mode: "heard", format: "float32", range: "song", plugins: "printed",
    tracks: [id], notes: "", gainDb: new Map() });
  const f = files.find((x) => x.key === id);
  const b = await f.data.arrayBuffer(), v = new DataView(b);
  let o = 12;
  while (String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3)) !== "data") o += 8 + v.getUint32(o + 4, true);
  const x = new Float32Array(b.slice(o + 8, o + 8 + v.getUint32(o + 4, true)));
  const rate = 48000, beat = rate / 2;
  // Left channel; zero crossings a second give the pitch of a square wave (twice its frequency).
  const look = (a0, b0) => {
    const n = x.length / 2, a = Math.min(n, Math.floor(a0)), b = Math.min(n, Math.floor(b0));
    let peak = 0, zc = 0, prev = 0;
    for (let i = a; i < b; i++) { const s = x[2 * i]; peak = Math.max(peak, Math.abs(s)); if (i > a && (prev < 0) !== (s < 0) && s !== 0 && prev !== 0) zc++; if (s !== 0) prev = s; }
    return { peak: +peak.toFixed(3), hz: Math.round(zc / 2 / ((b - a) / rate)) };
  };
  return { b1: look(0.1 * beat, 0.9 * beat), b2: look(1.1 * beat, 1.9 * beat), b3: look(2.1 * beat, 2.9 * beat), b4: look(3.1 * beat, 3.9 * beat) };
}, id);
const stem = await printStem(ids.keys);
ok("the export has C4 on beat 1 (262 Hz)", stem.b1.peak > 0.1 && Math.abs(stem.b1.hz - 262) < 6, JSON.stringify(stem.b1));
ok("…A4 on beat 3 (440 Hz)", stem.b3.peak > 0.1 && Math.abs(stem.b3.hz - 440) < 8, JSON.stringify(stem.b3));
ok("…and silence on beats 2 and 4 (no test tone)", stem.b2.peak < 1e-4 && stem.b4.peak < 1e-4, `${JSON.stringify(stem.b2)} ${JSON.stringify(stem.b4)}`);

// Controller lanes (pick 2): Volume (CC7) at half the whole clip, pitch bend up a whole step (Test Synth: ±2
// semitones) from beat 3. The export: half as loud, and A4 bent to B4.
await page.evaluate((id) => {
  const m = __arrange.model, c = m.clips().find((x) => x.span.t === id && x.notes), Q = 960, o = c.span.o / m.midiFramesPerTick();
  m.setClipCC(c.id, "7", [[o, 64 / 127]]);
  m.setClipCC(c.id, "pb", [[o, 0.5], [o + 2 * Q - 1, 0.5], [o + 2 * Q, 1]]);
}, ids.keys);
const bent = await printStem(ids.keys);
ok("Volume at half: the instrument plays half as loud", Math.abs(bent.b1.peak - 0.126) < 0.01 && Math.abs(bent.b1.hz - 262) < 6, JSON.stringify(bent.b1));
ok("pitch bend up a whole step: A4 plays as B4 (494 Hz)", Math.abs(bent.b3.hz - 494) < 9, JSON.stringify(bent.b3));
// Playing from beat 4 (a jump): the lanes are chased, so the instrument starts bent and at half volume.
await page.evaluate(() => { __arrange.act.locate(960 * 2 + 480); __arrange.act.play(); });
const chased = await peak(500);
await page.evaluate(() => __arrange.act.stop());
ok("…and played from a jump, the lanes are chased (half volume)", chased > 0.25 * playing && chased < 0.7 * playing, `peak ${chased.toFixed(3)} of ${playing.toFixed(3)}`);

// Recording from a controller and Capture (pick 1): the test controller's notes reach the Keys track's
// instrument as they're played, Record keeps them where they were heard, Capture keeps what was played without it.
const key = (d) => page.evaluate((m) => __arrange.bridge.send(m), { t: "midiTest", port: "Togeda Test Controller", d });
const Q = 960, bar = 4 * Q;
await page.evaluate((id) => { __arrange.st.selectedTrack = id; __arrange.act.invalidate(); __arrange.act.locate(4 * 3840); __arrange.act.play(); }, ids.keys);
await sleep(600);
const quiet = await peak(200);
await key([0x90, 72, 100]);
const thru = await peak(300);
await key([0x80, 72, 0]);
await page.evaluate(() => __arrange.act.stop());
ok("a controller's note plays the selected MIDI track's instrument", quiet < 0.01 && thru > 0.1, `before ${quiet.toFixed(3)}, playing ${thru.toFixed(3)}`);
// Record: from bar 9, C5 held about a beat (0.5 s), then G4.
const clipsOn = () => page.evaluate((id) => __arrange.model.clips().filter((c) => c.span.t === id).map((c) => ({ id: c.id, s: c.span.s, notes: (c.notes ?? []).map((n) => ({ p: n.p, t: n.t, d: n.d })) })), ids.keys);
const before = (await clipsOn()).length;
await page.evaluate(() => { __arrange.act.locate(8 * 3840); __arrange.act.record(); });
await sleep(700);
await key([0x90, 72, 100]); await sleep(500); await key([0x80, 72, 0]);
await key([0x90, 67, 90]); await sleep(250); await key([0x80, 67, 0]);
await sleep(300);
await page.evaluate(() => __arrange.act.record());
await sleep(300);
const after = await clipsOn();
const take = after.find((c) => c.s === 8 * bar);
ok("Record on a MIDI track makes a clip on the bar it started, with what was played", after.length === before + 1 && !!take && take.notes.length === 2 && take.notes[0].p === 72 && take.notes[1].p === 67, JSON.stringify(take));
ok("…each note about as long as it was held (C5 a beat, G4 half one)", !!take && Math.abs(take.notes[0].d - Q) < Q * 0.3 && Math.abs(take.notes[1].d - Q / 2) < Q * 0.3, JSON.stringify(take?.notes));
// Capture: stopped, play three notes; Capture MIDI puts them on the playhead's bar at the project's tempo.
await page.evaluate(() => __arrange.act.locate(12 * 3840));
for (const p of [60, 64, 67]) { await key([0x90, p, 100]); await sleep(250); await key([0x80, p, 0]); await sleep(250); }
await page.evaluate(() => __arrange.command("capture-midi"));
await sleep(300);
const cap = (await clipsOn()).find((c) => c.s === 12 * bar);
ok("Capture MIDI keeps what was played while stopped, from the playhead's bar, a beat apart", !!cap && cap.notes.map((n) => n.p).join() === "60,64,67" && Math.abs(cap.notes[1].t - cap.notes[0].t - Q) < Q * 0.25, JSON.stringify(cap));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

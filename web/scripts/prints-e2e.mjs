// Printed plug-ins end to end (./src/arrange/prints.ts, export.ts, commit.ts): the Togeda window harness
// (window-harness.mjs: daw-bridge-headless as the app with its test plug-ins). Exports with Plug-ins: Printed hear each
// track's chain and Main's (the mix only), latency taken out; Left Out is as before; Commit
// Track prints a track to a new one under it in one undo step. The app renders every export into the project's
// Bounced Files; the files are read here, in Node.
// Local only (CI's smoke job has no bridge). With a folder, saves the user
// guide's export-plugins.png and commit-track.png.
// Usage: BRIDGE_BIN=build-bridge/daw-bridge-headless node web/scripts/prints-e2e.mjs [screenshot dir]

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { startWindow, sleep } from "./window-harness.mjs";

const SHOTS = process.argv.slice(2).find((a) => !/^https?:/.test(a));
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const w = await startWindow();
const { page } = await w.open({ user: "anna", viewport: { width: 1440, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
/** One export in the app: where its files are, not their samples. */
const exportIn = (o) => page.evaluate(async (o) => {
  const r = await __arrange.exportRender({ format: "float32", notes: "", gainDb: new Map(), ...o });
  return { dir: r.inApp?.dir ?? "", frames: r.frames, tail: r.tail, rate: r.rate,
    files: r.files.map((f) => ({ key: f.key, name: f.name, frames: f.frames })) };
}, o);
/** A 32-bit float WAV's samples (interleaved). */
const samples = (dir, name) => {
  const b = readFileSync(join(dir, name));
  let o = 12;
  while (b.toString("latin1", o, o + 4) !== "data") o += 8 + b.readUInt32LE(o + 4);
  const n = b.readUInt32LE(o + 4) / 4, x = new Float32Array(n);
  for (let i = 0; i < n; i++) x[i] = b.readFloatLE(o + 8 + i * 4);
  return x;
};
const db = (x, lo = 0, hi = x.length) => { let q = 0; for (let i = lo; i < hi; i++) q += x[i] * x[i]; return 20 * Math.log10(Math.sqrt(q / (hi - lo)) || 1e-9); };
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
await w.demo(page);
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));

/**
 * One export (As Heard stems of Drums and Bass, 32-bit float): RMS in dB of
 * each file, keeping the samples as P[tag] for comparing.
 */
const P = {};
const exp = async (plugins, tag) => {
  const r = await exportIn({ kind: "stems", mode: "heard", range: "song", plugins, tracks: [ids.Drums, ids.Bass] });
  const out = {};
  P[tag] = {};
  for (const f of r.files) { const x = samples(r.dir, f.name); out[f.key] = db(x); P[tag][f.key] = x; }
  return out;
};
/** Largest sample difference between two exports' files. */
const diff = (a, b, key) => {
  const x = P[a][key], y = P[b][key];
  if (!x || !y || x.length !== y.length) return Infinity;
  let d = 0;
  for (let i = 0; i < x.length; i++) d = Math.max(d, Math.abs(x[i] - y[i]));
  return d;
};
const f2 = (x) => x.toFixed(2);

// The demo's better audio copies can still be arriving: wait until two exports in a row match.
let dry = await exp("off", "dry");
for (let i = 0; i < 6; i++) {
  await sleep(1500);
  const again = await exp("off", "dry");
  if (Math.abs(again.mix - dry.mix) < 1e-4) break;
  dry = again;
}

// Pair with Togeda Bridge from Drums' Track View, then plug-ins on Drums (Test Delay: 1000 frames of latency), Bass and Main (Test Gain).
const insert = async (trackSel, names) => {
  await page.click(trackSel);
  await page.waitForSelector("[data-fx=add]");
  for (const name of names) {
    await page.click("[data-fx=add]");
    await page.fill("#fx-search", name);
    await page.press("#fx-search", "Enter");
  }
};
ok("the app lists its plug-ins", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length === 3));
await insert(`.th[data-track="${ids.Drums}"] .name`, ["Test Delay"]);
await insert(`.th[data-track="${ids.Bass}"] .name`, ["Test Gain"]);
const ready = (id) => until((id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), id);
ok("the chains run", (await ready(ids.Drums)) && (await ready(ids.Bass)));
const bassGain = await page.evaluate((id) => __arrange.model.track(id).fx[0].key, ids.Bass);
await page.evaluate((a) => __arrange.fxPanel.setParam(a.id, a.key, 0, 0.25), { id: ids.Bass, key: bassGain }); // gain 0.5: -6.02 dB
await sleep(800);

// Left Out: as before plug-ins existed.
const off = await exp("off", "off");
ok("Left Out leaves the plug-ins out", (await diff("dry", "off", "mix")) < 1e-6 && (await diff("dry", "off", ids.Bass)) < 1e-6,
  `mix ${f2(dry.mix)} -> ${f2(off.mix)}, Bass ${f2(dry[ids.Bass])} -> ${f2(off[ids.Bass])} dB`);

// Printed: each track's chain in its stem and in the mix.
const t0 = Date.now();
const pr = await exp("printed", "printed");
const ms = Date.now() - t0;
const bassDrop = pr[ids.Bass] - off[ids.Bass];
ok("a printed stem has its track's plug-ins (Test Gain at half: -6.02 dB)", Math.abs(bassDrop + 6.02) < 0.05, `${f2(bassDrop)} dB`);
const drumsDiff = await diff("off", "printed", ids.Drums);
ok("a chain's latency is taken out (Test Delay's 1000 frames: the stem lines up)", drumsDiff < 1e-5, `largest difference ${drumsDiff.toExponential(1)}`);
ok("the mix hears the printed chains", pr.mix < off.mix - 0.05, `${f2(off.mix)} -> ${f2(pr.mix)} dB`);
console.log(`  printed export took ${ms} ms`);

// Main's plug-ins: in the mix only.
await page.click(`.th[data-track="master"]`);
// Main has a view of its own (Bottom.tsx MasterView): until it shows, the add button is still the last track's.
await page.waitForFunction(() => __arrange.st.selectedTrack === "master");
await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
// Main's Track View sits under the bottom edge at this size: press the button directly.
await page.locator("[data-fx=add]").dispatchEvent("click");
await page.fill("#fx-search", "Test Gain");
await page.press("#fx-search", "Enter");
const main = await page.evaluate(() => __arrange.model.masterId());
ok("Main's chain runs", await ready(main));
const mainGain = await page.evaluate(() => __arrange.model.masterTrack().fx[0].key);
await page.evaluate((a) => __arrange.fxPanel.setParam(a.id, a.key, 0, 0.25), { id: main, key: mainGain });
await sleep(800);
const pm = await exp("printed", "main");
ok("Main's plug-ins are in the mix (-6.02 dB)", Math.abs(pm.mix - pr.mix + 6.02) < 0.05, `${f2(pm.mix - pr.mix)} dB`);
ok("and not in the stems", (await diff("printed", "main", ids.Bass)) < 1e-6 && (await diff("printed", "main", ids.Drums)) < 1e-6);
await page.evaluate((a) => __arrange.fxPanel.setParam(a.id, a.key, 0, 0.5), { id: main, key: mainGain });
await sleep(800);

// Tail: 2 s adds two seconds to every file; Until Silent adds only what still rings
// (Test Gain and Test Delay leave nothing after the end); Left Out has nothing to ring.
const tails = await page.evaluate(async (tracks) => {
  const run = (plugins, tail) => __arrange.exportRender({ kind: "stems", mode: "heard", format: "float32", range: "song", plugins, tail,
    tracks, notes: "", gainDb: new Map() });
  const none = await run("printed", "none"), two = await run("printed", "2s"), silent = await run("printed", "silent"), off = await run("off", "2s");
  return { none: none.frames, two: two.frames, silent: silent.frames, tail: silent.tail, off: off.frames, same: two.files.every((f) => f.frames === two.frames) };
}, [ids.Drums, ids.Bass]);
ok("Tail 2 s adds two seconds to every file", tails.two - tails.none === 96000 && tails.same, JSON.stringify(tails));
// A range's tail rings out over silence: the bars after it aren't in the files.
const rangeTail = await (async () => {
  const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
  const r = await exportIn({ kind: "mix", mode: "heard", range: "bars", bars: [2 * bar, 4 * bar], plugins: "printed", tail: "2s", tracks: [ids.Drums, ids.Bass] });
  const x = samples(r.dir, r.files[0].name), n = x.length, tail = 2 * 96000; // 2 s, stereo
  return { range: db(x, 0, n - tail), tail: db(x, n - tail + 4800, n) };
})();
ok("a range's tail has no music from after the range", rangeTail.range > -40 && rangeTail.tail < -90, JSON.stringify(rangeTail));
ok("Until Silent adds only what rings on (here under 0.1 s)", tails.silent - tails.none === tails.tail && tails.tail < 4800, `${tails.tail} frames`);
ok("with plug-ins left out there is no tail", tails.off === tails.none);

// 44.1 kHz with printed plug-ins and a tail: the prints play through the resampler in step.
const r44 = await (async () => {
  const run = (rate) => exportIn({ kind: "stems", mode: "heard", rate, range: "song", plugins: "printed", tail: "2s", tracks: [ids.Drums, ids.Bass] });
  // Each export's files are removed at the next one: measure before running the next.
  const a = await run(48000), la = a.files.map((f) => db(samples(a.dir, f.name)));
  const b = await run(44100), lb = b.files.map((f) => db(samples(b.dir, f.name)));
  const drift = la.map((l, i) => Math.abs(l - lb[i]));
  return { a: a.frames, b: b.frames, rate: b.rate, drift: Math.max(...drift), same: b.files.every((f) => f.frames === b.frames) };
})();
ok("44.1 kHz printed: every file resampled to the same length and level as at 48 kHz",
  r44.rate === 44100 && r44.b === Math.ceil(r44.a * 147 / 160) && r44.same && r44.drift < 0.2, JSON.stringify(r44));

// The Export window offers Printed with Togeda Bridge connected.
await page.click("#export");
ok("the Export window offers Printed and Left Out", await until(() =>
  /Printed/.test(document.querySelector("#export-dialog")?.textContent ?? "") && /Left Out/.test(document.querySelector("#export-dialog").textContent)));
if (SHOTS) {
  await sleep(400);
  await page.locator("#export-dialog").screenshot({ path: join(SHOTS, "export-plugins.png") });
}
await page.click('#export-dialog [data-act="close"]');
if (SHOTS) {
  await page.click(`.th[data-track="${ids.Bass}"] .name`, { button: "right" });
  await page.waitForSelector('[role=menuitem]:has-text("Commit Track")');
  await sleep(300);
  const h = await page.locator(`.th[data-track="${ids.Bass}"]`).boundingBox(), mb = await page.locator("[role=menu]").boundingBox();
  const x = Math.max(0, Math.min(h.x, mb.x) - 12), y = Math.max(0, Math.min(h.y, mb.y) - 12);
  await page.screenshot({ path: join(SHOTS, "commit-track.png"),
    clip: { x, y, width: Math.max(h.x + h.width, mb.x + mb.width) + 12 - x, height: Math.max(h.y + h.height, mb.y + mb.height) + 12 - y } });
  await page.keyboard.press("Escape");
}

// Without Togeda Bridge a printed export says so.
const err = await page.evaluate(async (tracks) => {
  const b = __arrange.bridge, state = b.state;
  try {
    b.state = "off";
    await __arrange.exportRender({ kind: "mix", mode: "heard", format: "float32", range: "song", plugins: "printed", tracks, notes: "", gainDb: new Map() });
    return "exported";
  } catch (e) { return e.message; } finally { b.state = state; }
}, [ids.Bass]);
ok("a printed export without Togeda Bridge asks for it", /Connect (Togeda Bridge|the Togeda app|the plug-in host)/.test(err), err);

// Commit Track: Bass to a new track under it, the original muted with its plug-ins off, one undo step.
const before = await page.evaluate(() => __arrange.model.tracks().map((t) => t.name));
await page.evaluate((id) => __arrange.commit([id]), ids.Bass);
const made = await until(() => __arrange.model.tracks().some((t) => t.name === "Bass Committed"), null, 30000);
if (!made) console.log("  toast:", await page.evaluate(() => document.querySelector("#toast")?.textContent));
const after = await page.evaluate((bass) => {
  const m = __arrange.model, ts = m.tracks(), i = ts.findIndex((t) => t.name === "Bass Committed"), b = m.track(bass);
  return { names: ts.map((t) => t.name), under: ts[i - 1]?.id === bass, id: ts[i]?.id,
    clips: m.clips().filter((c) => c.span.t === ts[i]?.id).length, mute: b.mute, bypassed: b.fx.every((s) => s.bypass) };
}, ids.Bass);
ok("Commit Track makes a new track right under the original", made && after.under && after.clips === 1, after.names.join(", "));
ok("the original is muted with its plug-ins off", after.mute && after.bypassed, JSON.stringify({ mute: after.mute, bypassed: after.bypassed }));
await page.waitForFunction((id) => __arrange.scene().clips.some((c) => c.track === id && !c.pending && c.wave)
  || __arrange.model.clips().some((c) => c.span.t === id), after.id, { timeout: 15000 }).catch(() => {});
await sleep(1500);
const committed = await (async () => {
  const r = await exportIn({ kind: "stems", mode: "heard", range: "song", plugins: "off", tracks: [after.id] });
  const x = samples(r.dir, r.files.find((f) => f.key === after.id).name), y = P.printed[ids.Bass];
  let d = 0;
  for (let i = 0; i < Math.min(x.length, y.length); i++) d = Math.max(d, Math.abs(x[i] - y[i]));
  return { d, rms: db(x) };
})();
ok("the committed track sounds like the printed stem, in time", committed.d < 1e-4,
  `largest difference ${committed.d.toExponential(1)}, ${f2(committed.rms)} vs ${f2(pr[ids.Bass])} dB`);
await page.evaluate(() => __arrange.sync.undo.undo());
const undone = await page.evaluate((bass) => {
  const b = __arrange.model.track(bass);
  return { names: __arrange.model.tracks().map((t) => t.name), mute: b.mute, bypassed: b.fx.some((s) => s.bypass) };
}, ids.Bass);
ok("one undo takes the Commit back", undone.names.join() === before.join() && !undone.mute && !undone.bypassed, JSON.stringify(undone));

// A track that others play into can't be committed: it says why.
const why = await page.evaluate(async (a) => {
  const m = __arrange.model;
  m.setAudioTo(a.drums, a.bass);
  await __arrange.commit([a.bass]);
  await new Promise((r) => setTimeout(r, 300));
  const t = document.querySelector("#toast")?.textContent ?? "";
  m.setAudioTo(a.drums, null);
  return `${t} (${m.tracks().length} tracks)`;
}, { drums: ids.Drums, bass: ids.Bass });
ok("a track others play into says why it can't be committed", /play into/.test(why), why);

await w.cleanup();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

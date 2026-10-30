// Process Clip end to end (./src/arrange/process.ts, ui/ProcessView.tsx):
// arrange.html in headless Chromium, the relay, and daw-bridge-headless with
// its test plug-ins. Processes a clip that was split in two with Test Gain at
// half (both pieces get the step, 2 s handles), plays the original and the
// step, changes the step (silence), undoes that, and removes the step.
// Local only (CI's smoke job has no bridge). With a folder, saves the user
// guide's process-clip.png.
// Usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=build-bridge/daw-bridge-headless \
//        node web/scripts/process-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";

const APP = process.argv[2];
const SHOTS = process.argv[3];
const { RELAY_BIN, DATABASE_URL, BRIDGE_BIN } = process.env;
if (!APP || !RELAY_BIN || !DATABASE_URL || !BRIDGE_BIN) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... BRIDGE_BIN=... process-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8091";
const CODE = "975310";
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
  DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_ORIGINS: new URL(APP).origin });
await sleep(1000);

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--ignore-certificate-errors"] });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
page.on("console", (m) => { if (m.type() === "error") console.log("console", m.text()); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));

await page.click(`.th[data-track="${ids.Drums}"] .name`);
await page.waitForSelector("[data-fx=connect]");
await page.click("[data-fx=connect]");
await until(() => __arrange.bridge.state === "pairing");
await page.fill("#fx-code", CODE);
await page.click("[data-fx=pair]");
ok("pairs with Togeda Bridge", await until(() => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length === 2));

// Bass's first clip, split in the middle: two clips that play one recording.
const orig = await page.evaluate((t) => {
  const m = __arrange.model, c = m.clips().filter((x) => x.span.t === t && !x.lane).sort((a, b) => a.span.s - b.span.s)[0];
  const [left, right] = [c.id, m.split([c.id], c.span.s + Math.round(m.lengthTicks(c) / 2))[0]];
  // its start trimmed by 3 s, so the handle before it is in the audio
  const l = m.clips().find((x) => x.id === left), cut = 3 * 48000;
  m.placeClips([{ id: left, span: { ...l.span, s: m.framesToTicks(m.ticksToFrames(l.span.s) + cut), o: l.span.o + cut, n: l.span.n - cut } }]);
  return { left, right, blob: c.blob, o: l.span.o + cut };
}, ids.Bass);
const clip = (id) => page.evaluate((id) => { const c = __arrange.model.clips().find((x) => x.id === id); return { blob: c.blob, o: c.span.o, n: c.span.n, pv: c.pv }; }, id);
ok("the split makes two clips of one recording", !!orig.right && (await clip(orig.right)).blob === orig.blob);

// Alt+Shift+P: Render with Plug-in for the selected clip (Alt+R is Repeat in the Pro Tools set, #160).
await page.evaluate((id) => { __arrange.st.selection = [id]; __arrange.act.invalidate(); }, orig.left);
await page.keyboard.press("Alt+Shift+P");
ok("Alt+Shift+P opens the Process plug-in picker in the Clip View", await until(() => !!document.querySelector("#process") && !!document.querySelector("#fx-search")));
ok("it offers all copies of the audio", await until(() => /All 2 Copies/.test(document.querySelector("#process")?.textContent ?? "")));
await page.click('[data-fx-insert]:has-text("Test Gain")');
const loaded = () => until(() => [...__arrange.bridge.chains.entries()].some(([k, v]) => k.startsWith("process:") && v.slots[0]?.status === "ok"), null, 15000);
ok("the plug-in loads in Bridge", await loaded());
const inst = await page.evaluate(() => [...__arrange.bridge.chains.keys()].find((k) => k.startsWith("process:")));
await page.evaluate((i) => __arrange.bridge.setParam(i, "p", 0, 0.25), inst); // gain 0.5: -6.02 dB
await sleep(300);
await page.click("#proc-preview");
ok("Preview runs", await until(() => document.querySelector("#proc-preview")?.getAttribute("aria-pressed") === "true"));
await sleep(1500);
await page.click("#proc-preview");

await page.click("#proc-run");
ok("Process adds a step to both clips", await until((ids) => ids.every((id) => __arrange.model.clips().find((x) => x.id === id).pv?.steps.length === 1), [orig.left, orig.right], 30000));
const step = (await clip(orig.left)).pv.steps[0];
const level = await page.evaluate(async ({ a, b, at }) => {
  await __arrange.media.ensure(a); await __arrange.media.ensure(b);
  // a long file plays from disk (#191): no channels in memory, so read it
  const x = (await __arrange.media.pcm(a))[0], y = (await __arrange.media.pcm(b))[0];
  let err = 0, peak = 0;
  for (let i = 0; i < y.length; i++) { err = Math.max(err, Math.abs(y[i] - 0.5 * x[at + i])); peak = Math.max(peak, Math.abs(y[i])); }
  return { err, peak };
}, { a: orig.blob, b: step.b, at: step.at });
ok("the step is the clip's audio through the plug-in (half gain)", level.err < 1e-5 && level.peak > 0.01, JSON.stringify(level));
const left = await clip(orig.left), right = await clip(orig.right);
ok("both play the step, at the same place in the audio", left.blob === step.b && right.blob === step.b && left.o === orig.o - step.at,
  `offset ${orig.o} -> ${left.o}, step from ${step.at}`);
ok("the step starts 2 s before the clips", orig.o >= 96000 && step.at === orig.o - 96000, `step from ${step.at}, clip from ${orig.o}`);
ok("the clip says which version plays", await page.evaluate((id) => __arrange.scene().clips.find((c) => c.clipId === id)?.name.endsWith(" (Test Gain)"), orig.left));
// The Plays menu: the original and each step.
if (SHOTS) {
  await sleep(6000); // the "Rendered" note gone
  await page.screenshot({ path: join(SHOTS, "process-clip.png") });
}
await page.click("#proc-versions");
ok("the Version menu lists the original and the step", await until(() => document.querySelectorAll("[data-proc-versions] [data-proc-version]").length === 2));

// Playing a version: the original, then the step again.
await page.click('[data-proc-version="0"]');
ok("picking Original plays it", await until((a) => {
  const c = __arrange.model.clips().find((x) => x.id === a.id);
  return c.blob === a.blob && c.span.o === a.o && c.pv?.on === 0;
}, { id: orig.left, blob: orig.blob, o: orig.o }));
await page.click("#proc-versions");
await page.click('[data-proc-version="1"]');
ok("and the step again", await until((a) => __arrange.model.clips().find((x) => x.id === a.id).blob === a.b, { id: orig.left, b: step.b }));

// Change: the step again with gain 0.
await page.click("#proc-versions");
await page.click('[data-proc-change="1"]');
ok("Change opens the step's plug-in", await loaded());
const inst2 = await page.evaluate(() => [...__arrange.bridge.chains.keys()].find((k) => k.startsWith("process:")));
await page.evaluate((i) => __arrange.bridge.setParam(i, "p", 0, 0), inst2);
await sleep(300);
await page.click("#proc-change");
ok("Edit Settings and Render replace the step", await until((a) => {
  const c = __arrange.model.clips().find((x) => x.id === a.id);
  return c.pv?.steps.length === 1 && c.pv.steps[0].b !== a.b && c.blob === c.pv.steps[0].b;
}, { id: orig.left, b: step.b }, 30000));
const silent = await page.evaluate(async (id) => {
  const c = __arrange.model.clips().find((x) => x.id === id);
  await __arrange.media.ensure(c.blob);
  return (await __arrange.media.pcm(c.blob))[0].reduce((m, v) => Math.max(m, Math.abs(v)), 0);
}, orig.left);
ok("with its new settings (gain 0: silence)", silent < 1e-6, `peak ${silent}`);
await page.keyboard.press("ControlOrMeta+z");
ok("one undo brings the half-gain step back", await until((a) => __arrange.model.clips().find((x) => x.id === a.id).blob === a.b, { id: orig.left, b: step.b }));

// Remove: back to a plain clip on the original.
await page.click("#proc-versions");
await page.click('[data-proc-remove="1"]');
ok("Remove takes the only step out: a plain clip again", await until((a) => {
  const cs = __arrange.model.clips(), l = cs.find((x) => x.id === a.left), r = cs.find((x) => x.id === a.right);
  return !l.pv && !r.pv && l.blob === a.blob && r.blob === a.blob && l.span.o === a.o;
}, orig, 15000));

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

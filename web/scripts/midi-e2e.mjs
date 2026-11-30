// MIDI controllers end to end: the Togeda window harness (window-harness.mjs: daw-bridge-headless as the app, with its test
// MIDI port "Togeda Test Controller", DAW_BRIDGE_MIDI=test). Maps a fader and a button in MIDI Map mode, moves
// them, and checks takeover, the LED feedback, that mappings stay out of
// Undo, and that they're still there after a reload. Saves the guide's
// pictures when a folder is given. (The window is paired with the app already: the old "connect and pair" steps are gone.)
// Usage: BRIDGE_BIN=build-bridge/daw-bridge-headless node web/scripts/midi-e2e.mjs [screenshot dir]

import { join } from "node:path";
import { startWindow, sleep } from "./window-harness.mjs";

const SHOTS = process.argv.slice(2).find((a) => !/^https?:/.test(a));
const NAME = "Togeda Test Controller";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const w = await startWindow({ bridgeEnv: { DAW_BRIDGE_MIDI: "test" } });
const { page } = await w.open({ user: "anna", viewport: { width: 1440, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};
/** The test controller sends this, as if a knob, fader or button moved. */
const midi = (d) => page.evaluate((m) => __arrange.bridge.send(m), { t: "midiTest", port: NAME, d });
const watchSent = () => page.evaluate(() => { window.__sent = []; __arrange.bridge.onMidiSent = (d) => window.__sent.push(d); });

await w.demo(page);
const drums = await page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Drums").id);
await page.evaluate((id) => __arrange.act.volume(id, 0, true), drums);

// MIDI Map mode (the app is already paired).
await page.keyboard.press("Alt+M");
ok("Alt+M opens MIDI Map mode", await until(() => !!document.querySelector("#midi-panel")));
ok("sees the controller and has it", await until((n) => __arrange.bridge.midiIns.some((p) => p.name === n && p.open) && __arrange.bridge.midiMine, NAME),
  await page.evaluate(() => JSON.stringify([__arrange.bridge.midiIns, __arrange.bridge.midiMine])));
ok("tints the controls that can be mapped", await until(() => document.querySelectorAll("#midi-overlay [data-midi-box]").length > 10));

// A click picks the Drums volume (and doesn't start a drag); a fader on CC 7 maps it.
const before = await page.evaluate((id) => __arrange.model.track(id).volumeDb, drums);
await page.click(`[id="hvol-${drums}"]`);
ok("a click picks the control", await page.evaluate((id) => __arrange.midi.learning === `vol:${id}`, drums));
await midi([0xb0, 7, 64]);
ok("moving a fader maps it", await until((id) => __arrange.midi.forTarget(`vol:${id}`)?.src.n === 7, drums));
ok("mapping doesn't move the volume", await page.evaluate(([id, v]) => __arrange.model.track(id).volumeDb === v, [drums, before]));
ok("the mapping is listed in full text", (await page.textContent("#midi-mappings")).includes("Drums · Volume"),
  await page.textContent("#midi-mappings"));

// Play, picked on the toolbar like any other control, on a button (note C3).
await page.click("#play");
ok("a click on Play picks it, without playing", await page.evaluate(() => __arrange.midi.learning === "play" && !__arrange.engine.playing()));
await midi([0x90, 60, 127, 0x80, 60, 0]);
ok("a button maps to Play", await until(() => __arrange.midi.forTarget("play")?.src.kind === "note"));
ok("the CC 7 row shows its source", (await page.textContent("#midi-mappings")).includes("CC 7 · Ch 1"));
ok("Play's row says it's in all projects", (await page.textContent("#midi-mappings")).includes("Play · all projects"),
  await page.textContent("#midi-mappings"));
if (SHOTS) await page.screenshot({ path: join(SHOTS, "midi-map.png") });
await page.keyboard.press("Escape");
ok("Esc leaves MIDI Map mode", await until(() => !document.querySelector("#midi-panel") && !__arrange.midi.mapping));

// Pickup: the fader is at 70 (about -9 dB) and the volume at 0 dB (101.6), so it
// waits until the fader passes the volume, then follows it.
await midi([0xb0, 7, 70]);
await sleep(100);
ok("pickup: a fader below the volume doesn't jump it", await page.evaluate(([id, v]) => __arrange.model.track(id).volumeDb === v, [drums, before]));
await midi([0xb0, 7, 108]);
await midi([0xb0, 7, 90]);
ok("then follows once it passed it, and is saved when let go",
  await until((id) => Math.abs(__arrange.model.track(id).volumeDb - (-6.85)) < 0.1, drums, 3000),
  String(await page.evaluate((id) => __arrange.model.track(id).volumeDb, drums)));

// The Play button lights while playing; Play isn't a step for Undo, and the mappings aren't either.
await watchSent();
await midi([0x90, 60, 127, 0x80, 60, 0]);
ok("the button plays", await until(() => __arrange.engine.playing()));
ok("and its LED lights", await until(() => window.__sent.some((d) => d[0] === 0x90 && d[1] === 60 && d[2] === 127)),
  JSON.stringify(await page.evaluate(() => window.__sent)));
await page.keyboard.press(" ");
const vol = await page.evaluate((id) => __arrange.model.track(id).volumeDb, drums);
await page.keyboard.press("Meta+z");
await sleep(300);
ok("Undo takes back the fader's move", await page.evaluate(([id, v]) => __arrange.model.track(id).volumeDb !== v, [drums, vol]));
ok("but not the mapping", await page.evaluate((id) => !!__arrange.midi.forTarget(`vol:${id}`), drums));

// The Audio menu lists the controller with its switches.
await page.click("#audio-toggle");
ok("the Audio menu lists the controller", await until((n) => document.querySelector("#midi-ports")?.textContent.includes(n), NAME));
if (SHOTS) await page.locator("#audio-menu").screenshot({ path: join(SHOTS, "midi-ports.png") });
await page.click(`#midi-ports [aria-label="Use ${NAME}"]`, { force: true });
ok("Use off closes the input", await until((n) => __arrange.bridge.midiIns.find((p) => p.name === n)?.open === false, NAME));
await page.click(`#midi-ports [aria-label="Use ${NAME}"]`, { force: true });
await until((n) => __arrange.bridge.midiIns.find((p) => p.name === n)?.open, NAME);
await page.keyboard.press("Escape");

// After a reload: the project mapping comes from the project, Play's from the account (here: this browser).
await sleep(500);
await page.reload();
await page.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30000 });
await until(() => __arrange.bridge?.state === "ready", null, 30000);
ok("mappings are still there after a reload", await until((id) => !!__arrange.midi.forTarget(`vol:${id}`) && !!__arrange.midi.forTarget("play"), drums),
  await page.evaluate(() => JSON.stringify(__arrange.midi.all().map((m) => m.target))));

await w.cleanup();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

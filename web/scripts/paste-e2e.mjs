// Cmd+V end to end (Leo 2026-11-02, "one rule for both"): audio files on the
// system clipboard (copied in Finder or Explorer) and Togeda's own clips go
// on the track under the mouse (its lane or its header), else the insert
// line's track, else the selected track, at the insert line (else the
// playhead). A test can't put a file on the real clipboard, so the files come
// in a synthetic paste event on the hidden field Cmd+V gives the keyboard to;
// the clips' copy and paste go through the real (headless) clipboard.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/paste-e2e.mjs http://localhost:4173/ [shots dir]
// With a shots dir (docs/guide/images) it only takes the guide's
// paste-audio.png, with Mac keys (as guide-shots.mjs), and stops.

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... paste-e2e.mjs <app url>");
const PORT = process.env.RELAY_PORT ?? "8101";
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
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: SHOTS ? 2 : 1 });
await ctx.grantPermissions(["clipboard-read", "clipboard-write"]);
if (SHOTS) await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";

const order = await page.evaluate(() => __arrange.model.tracks().filter((t) => t.kind === "audio" && !t.group && !t.vca).map((t) => ({ id: t.id, name: t.name })));
const ids = Object.fromEntries(order.map((t) => [t.name, t.id]));
const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
const [A, B, C, D] = order.map((t) => t.id);
/** Screen point at a tick on a track's row, `f` of the way down it. */
const at = (track, tick, f = 0.6) => page.evaluate(({ track, tick, f }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + (r.h - 6) * f };
}, { track, tick, f });
const header = (track) => page.evaluate((t) => {
  const r = document.querySelector(`#header-rows [data-track="${t}"]`).getBoundingClientRect();
  return { x: r.left + 30, y: r.top + r.height / 2 };
}, track);
const clipsOn = (track) => page.evaluate((t) => __arrange.model.clips().filter((c) => c.span.t === t && !c.lane).map((c) => ({ name: c.name, s: c.span.s, e: Math.round(c.span.s + __arrange.model.lengthTicks(c)) })), track);
const named = async (track, name) => (await clipsOn(track)).filter((c) => c.name === name);
const toast = () => page.textContent("#toast").catch(() => "");
const reset = () => page.evaluate(() => { const { st } = __arrange; st.range = null; st.selection = []; __arrange.act.invalidate(); });
const undo = async () => { await page.mouse.move(5, 5); await page.keyboard.press(`${mod}+z`); await sleep(300); };

/** Cmd+V with `files` on the clipboard: the key (untrusted, so the browser pastes nothing itself), then the paste event the browser would send. */
const pasteFiles = (files, opts = {}) => page.evaluate(async ({ files, opts }) => {
  const isMac = navigator.platform.startsWith("Mac");
  (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key: "v", code: "KeyV", metaKey: isMac, ctrlKey: !isMac, bubbles: true, repeat: !!opts.repeat }));
  if (opts.noEvent) return document.activeElement?.id ?? "";
  const field = document.activeElement;
  const dt = new DataTransfer();
  for (const f of files) {
    if (f.kind === "wav") {
      const n = Math.round(f.sec * 48000), b = new DataView(new ArrayBuffer(44 + n * 2));
      const w = (o, s) => [...s].forEach((ch, i) => b.setUint8(o + i, ch.charCodeAt(0)));
      w(0, "RIFF"); b.setUint32(4, 36 + n * 2, true); w(8, "WAVEfmt "); b.setUint32(16, 16, true); b.setUint16(20, 1, true); b.setUint16(22, 1, true);
      b.setUint32(24, 48000, true); b.setUint32(28, 96000, true); b.setUint16(32, 2, true); b.setUint16(34, 16, true); w(36, "data"); b.setUint32(40, n * 2, true);
      const hz = 10 + [...f.name].reduce((h, ch) => (h * 31 + ch.charCodeAt(0)) % 997, 7) / 50; // each name its own audio (same audio is one file)
      for (let i = 0; i < n; i++) b.setInt16(44 + i * 2, Math.round(Math.sin(i / hz) * 12000), true);
      dt.items.add(new File([b.buffer], f.name, { type: "audio/wav" }));
    } else dt.items.add(new File([new Uint8Array([137, 80, 78, 71])], f.name, { type: "image/png" }));
  }
  if (opts.text) dt.setData("text/plain", opts.text);
  field.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  return field?.id ?? "";
}, { files, opts });
const wav = (name, sec = 1) => ({ kind: "wav", name, sec });
/** Waits until a clip named `name` is somewhere in the song. */
const landed = (name) => page.waitForFunction((n) => __arrange.model.clips().some((c) => c.name === n), name, { timeout: 15000 }).then(() => true, () => false);

await page.keyboard.press("w"); // the whole song on screen
await sleep(300);

// 1. Mouse over track B's lane, playhead at bar 3, track D selected: the file lands on B at bar 3.
await reset();
await page.evaluate(({ D, bar }) => { __arrange.st.selectedTrack = D; __arrange.locate(2 * bar); }, { D, bar });
let p = await at(B, 6 * bar);
await page.mouse.move(p.x, p.y);
const field = await pasteFiles([wav("Kick One.wav")]);
ok("Cmd+V gives the keyboard to the hidden paste field", field === "clip-field", field);
ok("the file comes in", await landed("Kick One"));
let k = await named(B, "Kick One");
ok("on the track under the mouse, at the playhead (not the mouse's time)", k.length === 1 && k[0].s === 2 * bar, JSON.stringify(k));
ok("the keyboard goes back", await page.evaluate(() => document.activeElement?.id !== "clip-field"));
ok("the toast says where it went", /Pasted Kick One on .+ at /.test(await toast()), await toast());
if (SHOTS) { // the guide's picture: the pasted clip on Bass, the toast under the tracks
  await page.evaluate(({ bar }) => { const { st } = __arrange; st.pxPerTick = 1000 / (10 * bar); st.scrollTick = 0; __arrange.act.invalidate(); }, { bar });
  await page.mouse.move(700, 15);
  await sleep(500);
  await page.screenshot({ path: join(SHOTS, "paste-audio.png"), type: "png" });
  await browser.close();
  process.exit(failed ? 1 : 0);
}
ok("the audio under it is cleared, as Paste does", (await clipsOn(B)).filter((c) => c.name !== "Kick One" && c.s < k[0].e && c.e > k[0].s).length === 0, JSON.stringify(await clipsOn(B)));
const names = await page.evaluate(() => __arrange.undo.steps().undo.map((x) => x.name));
ok("one undo step named Paste Audio", names.filter((x) => x === "Paste Audio").length === 1, JSON.stringify(names.slice(-3)));
await sleep(300);
for (let i = 0; i < 3 && (await page.evaluate(() => __arrange.model.clips().some((c) => c.name === "Kick One"))); i++) await undo(); // a warp step may come after it
ok("Cmd+Z takes it back", (await named(B, "Kick One")).length === 0 && !(await page.evaluate(() => __arrange.model.clips().some((c) => c.name === "Kick One"))));

// 2. Mouse over track C's header: the file lands on C.
p = await header(C);
await page.mouse.move(p.x, p.y);
await pasteFiles([wav("Snare Two.wav")]);
await landed("Snare Two");
ok("over a track's header: that track", (await named(C, "Snare Two")).length === 1);

// 3. Mouse off the tracks (the toolbar): the selected track (D).
await page.mouse.move(700, 15);
await pasteFiles([wav("Hat Three.wav")]);
await landed("Hat Three");
ok("mouse off the tracks: the selected track", (await named(D, "Hat Three")).length === 1);

// 4. Back with Cmd+Tab (the window lost focus) without moving the mouse: the selected track, not the stale place.
p = await at(A, 6 * bar);
await page.mouse.move(p.x, p.y);
await page.evaluate(() => { dispatchEvent(new Event("blur")); dispatchEvent(new Event("focus")); });
await pasteFiles([wav("Tom Four.wav")]);
await landed("Tom Four");
ok("after leaving the window, the stale mouse place doesn't count", (await named(D, "Tom Four")).length === 1 && (await named(A, "Tom Four")).length === 0);

// 5. The insert line: a click on track A at bar 6 leaves it there; the mouse then rests over the toolbar.
p = await at(A, 5 * bar + 2, 0.75);
await page.mouse.click(p.x, p.y);
await page.mouse.move(700, 15);
await pasteFiles([wav("Clap Five.wav")]);
await landed("Clap Five");
k = await named(A, "Clap Five");
ok("no mouse over a track: the insert line's track and time", k.length === 1 && Math.abs(k[0].s - 5 * bar) <= bar / 4, JSON.stringify(k));

// 6. Two files: the first on the track, the second on a new track right under it.
await page.evaluate(() => { __arrange.st.range = null; __arrange.st.selection = []; });
p = await at(B, 6 * bar);
await page.mouse.move(p.x, p.y);
await pasteFiles([wav("Boom.wav"), wav("Lav.wav")]);
await landed("Lav");
const after = await page.evaluate(() => __arrange.model.tracks().map((t) => ({ id: t.id, name: t.name })));
const bi = after.findIndex((t) => t.id === B);
ok("several files: the first on the mouse's track", (await named(B, "Boom")).length === 1);
ok("the others on new tracks right under it", after[bi + 1]?.name === "Lav", JSON.stringify(after.map((t) => t.name)));

// 7. Not audio: a toast says what Togeda pastes; Chrome's old icon paste gets its own words.
await pasteFiles([{ kind: "png", name: "image.png" }]);
await sleep(200);
ok("an image isn't pasted, and the toast says why", /pastes audio files/.test(await toast()), await toast());
await pasteFiles([{ kind: "png", name: "image.png" }], { text: "Kick.wav" });
await sleep(200);
ok("a file's icon instead of the file: drag it instead", /icon/.test(await toast()), await toast());

// 8. Holding Cmd+V: the repeats paste nothing more.
const n0 = await page.evaluate(() => __arrange.model.clips().length);
await pasteFiles([wav("Held.wav")], { repeat: true });
await sleep(800);
ok("a held Cmd+V's repeats paste nothing", (await page.evaluate(() => __arrange.model.clips().length)) === n0 && !(await page.evaluate(() => __arrange.model.clips().some((c) => c.name === "Held"))));

// 9. Togeda's clips: copied with the real Cmd+C, pasted with the real Cmd+V (the real clipboard holds the marker): on the mouse's track.
// (Hat Three went under Tom Four: a paste clears what it lands on.)
const src = (await clipsOn(A)).find((c) => c.name === "Clap Five");
await page.evaluate(({ A }) => { const c = __arrange.model.clips().find((x) => x.span.t === A && x.name === "Clap Five"); __arrange.st.range = null; __arrange.st.selection = [c.id]; __arrange.act.invalidate(); }, { A });
await page.evaluate(() => navigator.clipboard.writeText("an old link"));
await page.keyboard.press(`${mod}+c`);
await sleep(200);
// What the real paste then carries: the marker, and no longer the text copied before it.
await page.evaluate(() => {
  window.__seen = null;
  document.addEventListener("paste", (e) => { window.__seen = { types: [...e.clipboardData.types], mark: e.clipboardData.getData("application/x-togeda-clips"), text: e.clipboardData.getData("text/plain") }; }, { capture: true, once: true });
});
await page.evaluate(({ bar }) => { __arrange.st.selection = []; __arrange.st.range = null; __arrange.locate(12 * bar); }, { bar });
p = await at(C, 3 * bar);
await page.mouse.move(p.x, p.y);
await page.keyboard.press(`${mod}+v`);
await sleep(600);
const seen = await page.evaluate(() => window.__seen);
ok("Copy puts only Togeda's marker on the system clipboard: the text copied before it is gone", !!seen?.mark && !seen.text, JSON.stringify(seen));
const onC = await named(C, "Clap Five");
ok("Cmd+V of copied clips: on the track under the mouse too, at the playhead, once", onC.length === 1 && onC[0].s === 12 * bar, JSON.stringify({ onC, src }));

// 10. No paste event at all (a browser that sends none): Togeda's clips still paste, once.
await page.evaluate(({ bar }) => __arrange.locate(16 * bar), { bar });
p = await at(B, 3 * bar);
await page.mouse.move(p.x, p.y);
await pasteFiles([], { noEvent: true });
await sleep(700);
ok("without a paste event, the clips paste after a moment, once", (await named(B, "Clap Five")).filter((c) => c.s === 16 * bar).length === 1, JSON.stringify(await named(B, "Clap Five")));

// 11. A file pasted after a copy of clips wins over them (it came later), and the clips don't paste too.
await page.evaluate(({ bar }) => __arrange.locate(20 * bar), { bar });
await pasteFiles([wav("Later.wav")]);
await landed("Later");
await sleep(500);
ok("files in the paste win, and the clips don't paste as well", (await named(B, "Clap Five")).filter((c) => c.s === 20 * bar).length === 0 && (await named(B, "Later")).length === 1);

// 12. Session View: a pasted file says where it can go.
await page.evaluate(() => __arrange.command("view"));
await sleep(300);
ok("Session View is open", await page.evaluate(() => __arrange.st.view === "session"));
await pasteFiles([wav("Session.wav")]);
await sleep(300);
ok("in Session View, the toast points to the Arrangement", /Arrangement/.test(await toast()), await toast());
await page.evaluate(() => __arrange.command("view"));

// 13. Text fields keep the browser's own paste.
const typed = await page.evaluate(() => {
  const i = document.createElement("input");
  document.body.append(i); i.focus();
  const isMac = navigator.platform.startsWith("Mac");
  i.dispatchEvent(new KeyboardEvent("keydown", { key: "v", code: "KeyV", metaKey: isMac, ctrlKey: !isMac, bubbles: true }));
  const still = document.activeElement === i;
  i.remove();
  return still;
});
ok("Cmd+V in a text field stays in the field", typed);

void ids;
await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

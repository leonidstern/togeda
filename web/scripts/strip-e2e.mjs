// Strip Silence end to end (test scenario DE-01): Anna drops a WAV of three
// notes with silence between them (one gap shorter than Minimum Silence, and
// a click shorter than Minimum Clip), selects the clip and presses Cmd+U. The
// panel's preview shows what stays; a shorter Minimum Silence splits the
// short gap too. Separate cuts and keeps all the audio, Strip takes the quiet
// parts out; each is one Cmd+Z. A range strips only inside it. The panel
// screenshot is the guide's strip-silence.png.
// Local only (UI tests stay out of CI).
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/strip-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... strip-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8107";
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

const RATE = 48000;
// Notes at 0-0.5 s, 1.5-2.0 s and 2.1-2.6 s (a 100 ms gap), a 10 ms click at 3.0 s; 3.5 s long.
const LOUD = [[0, 0.5], [1.5, 2.0], [2.1, 2.6], [3.0, 3.01]];
const wav = (name) => {
  const n = Math.round(3.5 * RATE), b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) {
    const t = i / RATE, on = LOUD.some(([a, e]) => t >= a && t < e);
    b.writeInt16LE(on ? Math.round(Math.sin(i / 8) * 12000) : 0, 44 + i * 2);
  }
  return { name, mimeType: "audio/wav", buffer: b };
};

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
await ctx.addInitScript(() => { delete window.showOpenFilePicker; delete window.showSaveFilePicker; });
await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=${RELAY_URL}`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });

await page.setInputFiles("#file", [wav("Vocal.wav")]);
await page.waitForFunction(() => __arrange.model.clips().length === 1 && !!__arrange.media.get(__arrange.model.clips()[0].blob), null, { timeout: 20000 });
const clips = () => page.evaluate(() => __arrange.model.clips().map((c) => ({ id: c.id, s: c.span.s, o: c.span.o, n: c.span.n })).sort((a, b) => a.o - b.o));
const [whole] = await clips();
ok("the file is one clip of 3.5 s", whole.n === 3.5 * RATE, JSON.stringify(whole));
const boxes = () => page.evaluate(() => (__arrange.scene().strip ?? []).map((b) => b.keep));
const kept = async () => (await boxes()).filter(Boolean).length;
const result = () => page.textContent("#strip-result");

// 1. Cmd+U opens the panel; the preview keeps two pieces (the 100 ms gap and the click don't count).
await page.evaluate(() => __arrange.command("select-all"));
await page.keyboard.press("Meta+u");
await page.waitForSelector("#strip-panel");
await sleep(200);
ok("Cmd+U opens Strip Silence with a preview on the clip", (await boxes()).length > 0, JSON.stringify(await boxes()));
ok("the preview keeps two pieces: short gaps stay and the click goes", (await kept()) === 2, JSON.stringify(await boxes()));
ok("the panel says what Strip does", /takes out 1\.\d s and leaves 2 clips/.test(await result()), await result());

// 2. A shorter Minimum Silence counts the 100 ms gap too.
const type = async (id, text) => { await page.click(`#${id}`); await page.keyboard.press("ControlOrMeta+a"); await page.keyboard.type(text); await page.keyboard.press("Enter"); await sleep(150); };
await type("strip-silence", "50");
ok("Minimum Silence 50 ms: three pieces stay", (await kept()) === 3, JSON.stringify(await boxes()));
await type("strip-clip", "5");
ok("Minimum Clip 5 ms: the click stays too", (await kept()) === 4, JSON.stringify(await boxes()));
await type("strip-clip", "50");
if (SHOTS) { // the guide's picture: the clip across the timeline, the panel beside it
  await page.evaluate(() => { const { st } = __arrange; st.pxPerTick = 480 / 6720; st.scrollTick = -240; __arrange.act.invalidate(); });
  await sleep(400);
  await page.screenshot({ path: `${SHOTS}/strip-silence.png`, clip: { x: 380, y: 90, width: 1060, height: 420 } });
}
await type("strip-silence", "250");

// 3. Separate: cut at the same places, nothing taken out; one undo.
await page.click("#strip-separate");
await sleep(300);
let now = await clips();
ok("Separate cuts the clip into four pieces (the click is no piece)", now.length === 4, JSON.stringify(now));
ok("Separate keeps every frame", now.reduce((n, c) => n + c.n, 0) === whole.n && now.every((c, i) => !i || c.o === now[i - 1].o + now[i - 1].n));
ok("the pieces stay selected", (await page.evaluate(() => __arrange.st.selection.length)) === 4, JSON.stringify(await page.evaluate(() => __arrange.st.selection)));
await page.keyboard.press("Meta+z");
await sleep(300);
ok("one Cmd+Z puts the clip back whole", (await clips()).length === 1);

// 4. Strip: the quiet parts go, the notes stay where they were; one undo.
await page.evaluate(() => __arrange.command("select-all"));
await sleep(100);
await page.click("#strip-go");
await sleep(300);
now = await clips();
const sec = (f) => f / RATE;
ok("Strip leaves two clips", now.length === 2, JSON.stringify(now));
ok("the first keeps its start and ends 80 ms after the note", now[0]?.o === 0 && Math.abs(sec(now[0].o + now[0].n) - 0.58) < 0.005, JSON.stringify(now[0]));
ok("the second starts 10 ms before its note and ends 80 ms after the last", Math.abs(sec(now[1]?.o) - 1.49) < 0.005 && Math.abs(sec(now[1].o + now[1].n) - 2.68) < 0.005, JSON.stringify(now[1]));
const at = await page.evaluate((o) => { const m = __arrange.model, c = m.clips().find((x) => x.span.o === o); return c.span.s - m.clips().find((x) => x.span.o === 0).span.s - m.framesToTicks(o); }, now[1].o);
ok("the second stays at its time on the timeline", Math.abs(at) <= 1, String(at));
await page.keyboard.press("Meta+z");
await sleep(300);
ok("one Cmd+Z brings the silence back", (await clips()).length === 1);

// 5. With a range (dragged over the clip's body), only the part inside it is stripped.
const xy = (sec, f) => page.evaluate(([sec, f]) => {
  const { st, model: m } = __arrange, c = m.clips()[0], r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === c.span.t);
  const cv = document.querySelector("#canvas").getBoundingClientRect(), tick = c.span.s + m.framesToTicks(sec * 48000);
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + (r.h - 6) * f };
}, [sec, f]);
await page.evaluate(() => __arrange.command("fit"));
await sleep(200);
{
  const a = await xy(0.3, 0.7), b = await xy(1.2, 0.7);
  await page.mouse.move(a.x, a.y); await page.mouse.down(); await page.mouse.move(b.x, b.y, { steps: 8 }); await page.mouse.up();
  await sleep(300);
}
const r = await page.evaluate(() => __arrange.st.range);
ok("a drag over the clip's body selects a range", !!r, JSON.stringify(r));
ok("with a range, the preview covers only the range", (await kept()) === 1, JSON.stringify(await boxes()));
await page.click("#strip-go");
await sleep(300);
now = await clips();
ok("Strip in a range keeps the rest of the clip whole", now.length === 2 && Math.abs(sec(now[0].o + now[0].n) - 0.58) < 0.005 && Math.abs(sec(now[1].o) - 1.2) < 0.1 && sec(now[1].o + now[1].n) === 3.5, JSON.stringify(now));

// 6. Esc closes the panel and the preview.
await page.keyboard.press("Escape");
await sleep(200);
ok("Esc closes the panel and the preview", !(await page.$("#strip-panel")) && !(await page.evaluate(() => __arrange.scene().strip)));

await browser.close();
if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("all passed");
process.exit(0);

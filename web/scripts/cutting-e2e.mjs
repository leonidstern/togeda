// Sample cutting in the page (Leo 2026-11-30, "do recs" 1, 3 and 4 on the sample cutting page), silent:
// 3. Quantize Audio's hits fixed by hand: a click on a yellow line takes a hit out, an Option-click puts one in,
//    Reset Hits forgets both; Separate cuts at the hits on every track and moves nothing (one undo).
// 1. Edit › Separate Clip › At Transients (each track at its own hits) and On Grid (Snap's grid), from the menus.
// 4. Find Loop… on a clip: the loops listed best first, Make Loop puts one on its own track, warped and repeated.
// With an out dir, also takes the guide's pictures of the Quantize sheet's hits and of Find Loop.
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... node web/scripts/cutting-e2e.mjs http://localhost:4173/ [out dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs";

const APP = process.argv[2], OUT = process.argv[3];
if (!APP || !process.env.RELAY_BIN || !process.env.DATABASE_URL) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... cutting-e2e.mjs <app url> [out dir]");
const PORT = process.env.RELAY_PORT ?? "8099";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await new Promise((r) => setTimeout(r, 1000));

// Eight bars at 120 played a little loose: a kick on 1 and 3, a snare on 2 and 4, on two tracks with bleed.
const RATE = 48000, BEAT = RATE / 2, BEATS = 32, N = BEATS * BEAT;
let seed = 11;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;
const at = Array.from({ length: BEATS }, (_, k) => k * BEAT + (k === 0 ? 0 : Math.round(rnd() * 0.012 * RATE)));
const kick = (i) => Math.sin((2 * Math.PI * 55 * i) / RATE) * Math.exp(-i / 2500);
const snare = (i) => rnd() * Math.exp(-i / 1500);
const take = (mine) => {
  const x = new Float32Array(N);
  at.forEach((a, k) => {
    const isSnare = k % 2 === 1, f = isSnare ? snare : kick, g = isSnare === (mine === snare) ? 0.8 : 0.1;
    for (let i = 0; i < 20000 && a + i < N; i++) x[a + i] += g * f(i);
  });
  return x;
};
const dir = mkdtempSync(join(tmpdir(), "cutting-e2e-"));
const wav = (name, x) => {
  const d = Buffer.alloc(x.length * 4);
  for (let i = 0; i < x.length; i++) { const v = Math.round(Math.max(-1, Math.min(1, x[i])) * 32767); d.writeInt16LE(v, i * 4); d.writeInt16LE(v, i * 4 + 2); }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + d.length, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20); h.writeUInt16LE(2, 22); h.writeUInt32LE(RATE, 24); h.writeUInt32LE(RATE * 4, 28);
  h.writeUInt16LE(4, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(d.length, 40);
  const f = join(dir, `${name}.wav`);
  writeFileSync(f, Buffer.concat([h, d]));
  return f;
};
const files = [wav("Kick In", take(kick)), wav("Snare Top", take(snare))];

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required", "--mute-audio"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: OUT ? 2 : 1 });
await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
const page = await ctx.newPage();
page.on("pageerror", (e) => { failed++; console.log("pageerror", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.evaluate(() => __arrange.model.setTempo(120));
await page.setInputFiles("#file", files);
await page.waitForFunction(() => ["Kick In", "Snare Top"].every((n) => __arrange.model.clips().some((c) => c.name === n && __arrange.media.get(c.blob))), null, { timeout: 30000 });
await page.waitForTimeout(500);
const ids = await page.evaluate(() => {
  const m = __arrange.model;
  for (const c of m.clips()) { if (c.warp?.on) m.setWarp(c.id, { ...c.warp, on: false }, null); m.setSpan(c.id, { ...c.span, s: 0 }); }
  return [...new Set(m.clips().map((c) => c.span.t))];
});
const BAR = 4 * 960, LEN = 8 * BAR;
const clipsOn = (t) => page.evaluate((t) => __arrange.model.clips().filter((c) => c.span.t === t).sort((a, b) => a.span.s - b.span.s).map((c) => ({ s: c.span.s, o: c.span.o, n: c.span.n })), t);
/** Pieces that play where they did: each one's start is its file frame's place (the take started at 0). */
const inPlace = (cs) => cs.every((c) => Math.abs(c.s - c.o / 24000 * 960) <= 1) && cs.reduce((n, c) => n + c.n, 0) === N;
const undoAll = async () => { await page.keyboard.press("Meta+z"); await page.waitForTimeout(300); };

// ---------- 3. Hits fixed by hand, then Separate ----------
await page.evaluate(([tracks, e]) => __arrange.act.selectRange({ s: 0, e, tracks }), [ids, 2 * BAR]);
await page.evaluate(() => __arrange.command("quantize-audio"));
await page.waitForSelector("#quantize-ok");
await page.waitForFunction(() => /hits? found/.test(document.querySelector("#quantize-count")?.textContent ?? ""), null, { timeout: 20000 });
const count = async () => Number((await page.locator("#quantize-count").innerText()).match(/(\d+) hits? found/)?.[1] ?? -1);
const n0 = await count();
ok("Quantize Audio finds the hits in two bars", n0 >= 6 && n0 <= 10, String(n0));
await page.waitForFunction(() => __arrange.scene().quant?.moves.length > 0, null, { timeout: 5000 }).catch(() => {});
const cv = await page.locator("#canvas").boundingBox();
const rowY = (t) => page.evaluate((t) => { const r = __arrange.rows().find((x) => x.trackId === t); return r.y + r.h / 2 - __arrange.st.scrollY + __arrange.rulerH; }, t);
const xOf = (tick) => page.evaluate((t) => (t - __arrange.st.scrollTick) * __arrange.st.pxPerTick, tick);
const hitTick = await page.evaluate(() => __arrange.scene().quant.moves[1].from);
const y0 = await rowY(ids[0]);
await page.mouse.click(cv.x + (await xOf(hitTick)), cv.y + y0);
await page.waitForFunction((n) => /By hand: 1 taken out/.test(document.querySelector("#quantize-count")?.textContent ?? "") , n0, { timeout: 3000 }).catch(() => {});
ok("a click on a yellow line takes that hit out", (await count()) === n0 - 1 && /By hand: 1 taken out/.test(await page.locator("#quantize-count").innerText()), await page.locator("#quantize-count").innerText());
const range = await page.evaluate(() => __arrange.st.range);
ok("and the selection stays", range && range.e === 2 * BAR, JSON.stringify(range));
await page.keyboard.down("Alt");
await page.mouse.click(cv.x + (await xOf(BAR + 480)), cv.y + y0); // an added hit on the "and" of beat 1 in bar 2
await page.keyboard.up("Alt");
await page.waitForTimeout(200);
ok("an Option-click puts a hit in", (await count()) === n0 && /1 added, 1 taken out/.test(await page.locator("#quantize-count").innerText()), await page.locator("#quantize-count").innerText());
if (OUT) { await page.waitForTimeout(5000); await page.screenshot({ path: `${OUT}/quantize-hits.png`, clip: { x: 0, y: 0, width: 1440, height: 860 } }); console.log("saved", `${OUT}/quantize-hits.png`); }
await page.click("#quantize-reset-hits");
await page.waitForTimeout(200);
ok("Reset Hits forgets both", (await count()) === n0 && !/By hand/.test(await page.locator("#quantize-count").innerText()));
await page.mouse.click(cv.x + (await xOf(hitTick)), cv.y + y0); // out again, then Separate
await page.waitForTimeout(200);
await page.click("#quantize-separate");
await page.waitForSelector("#quantize-ok", { state: "detached" });
await page.waitForTimeout(300);
const sepK = await clipsOn(ids[0]), sepS = await clipsOn(ids[1]);
ok("Separate cuts both tracks at the same hits", sepK.length >= n0 - 1 && sepK.length <= n0 + 1 && JSON.stringify(sepK.map((c) => c.s)) === JSON.stringify(sepS.map((c) => c.s)), `${sepK.length} and ${sepS.length} pieces`);
ok("and moves nothing", inPlace(sepK) && inPlace(sepS));
await undoAll();
ok("one undo puts them back whole", (await clipsOn(ids[0])).length === 1 && (await clipsOn(ids[1])).length === 1);

// ---------- 1. Separate Clip › At Transients and On Grid ----------
await page.evaluate(() => __arrange.act.selectRange(null));
await page.evaluate((ids) => __arrange.select(__arrange.model.clips().filter((c) => ids.includes(c.span.t)).map((c) => c.id)), ids);
await page.evaluate(() => __arrange.command("separate-hits"));
await page.waitForTimeout(400);
const tk = await clipsOn(ids[0]), ts = await clipsOn(ids[1]);
ok("At Transients: each track at its own hits (kicks and snares, bleed under 6 dB+ left out or kept)", tk.length >= 16 && ts.length >= 16 && inPlace(tk) && inPlace(ts), `${tk.length} and ${ts.length} pieces`);
await undoAll();
await page.evaluate(() => { __arrange.st.snap = "4"; });
await page.evaluate((ids) => __arrange.select(__arrange.model.clips().filter((c) => c.span.t === ids[0]).map((c) => c.id)), ids);
await page.evaluate(() => __arrange.command("separate-grid"));
await page.waitForTimeout(300);
const gk = await clipsOn(ids[0]);
ok("On Grid: a piece a beat at 1/4", gk.length === BEATS && gk.every((c, i) => c.s === i * 960) && inPlace(gk), `${gk.length} pieces`);
await undoAll();

// ---------- 4. Find Loop ----------
await page.evaluate((t) => __arrange.select(__arrange.model.clips().filter((c) => c.span.t === t).map((c) => c.id)), ids[0]);
await page.evaluate(() => __arrange.command("find-loop"));
await page.waitForSelector("#find-loop");
await page.waitForFunction(() => document.querySelector("#find-loop-1") || document.querySelector("#find-loop-status[role=alert]"), null, { timeout: 30000 });
const rows = await page.locator("[id^=find-loop-][role=radio]").count();
ok("Find Loop lists the loops in the take, best first", rows >= 3, `${rows} rows; first: ${await page.locator("#find-loop-1").innerText().catch(() => (page.locator("#find-loop-status").innerText()))}`);
if (OUT) { await page.waitForTimeout(5000); await page.screenshot({ path: `${OUT}/find-loop.png`, clip: { x: 0, y: 0, width: 1440, height: 860 } }); console.log("saved", `${OUT}/find-loop.png`); }
const tracksBefore = await page.evaluate(() => __arrange.model.tracks().length);
await page.click("#find-loop-ok");
await page.waitForSelector("#find-loop", { state: "detached" });
await page.waitForTimeout(300);
const made = await page.evaluate((n) => {
  const m = __arrange.model, t = m.tracks()[m.tracks().length - 1];
  const cs = m.clips().filter((c) => c.span.t === t.id).sort((a, b) => a.span.s - b.span.s);
  return { tracks: m.tracks().length - n, name: t.name, clips: cs.length, s: cs.map((c) => c.span.s), len: cs.map((c) => Math.round(m.lengthTicks(c))) };
}, tracksBefore);
ok("Make Loop puts it on its own track, whole bars long (to a tick), 4 times end to end", made.tracks === 1 && made.name === "Kick In Loop" && made.clips === 4 && made.s[0] % BAR === 0 && made.len.every((l) => Math.abs(l % BAR === 0 ? 0 : Math.min(l % BAR, BAR - (l % BAR))) <= 2) && made.s.every((s, i) => i === 0 || Math.abs(s - made.s[i - 1] - made.len[i - 1]) <= 1), JSON.stringify(made));
await undoAll();
ok("one undo takes the loop and its track out", (await page.evaluate(() => __arrange.model.tracks().length)) === tracksBefore);

// The clip's right-click menu has them (Pro Tools' Separate Clip submenu).
await page.evaluate((len) => { const { st } = __arrange, w = document.querySelector("#canvas").getBoundingClientRect().width; st.scrollTick = 0; st.pxPerTick = (w * 0.8) / len; __arrange.select([]); }, LEN);
const pt = await page.evaluate(([t, tick]) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === t), b = document.querySelector("#canvas").getBoundingClientRect();
  return { x: b.left + (tick - st.scrollTick) * st.pxPerTick, y: b.top + __arrange.rulerH + r.y - st.scrollY + 10 };
}, [ids[0], BAR * 5 + 300]);
await page.mouse.click(pt.x, pt.y, { button: "right" });
await page.waitForSelector("[role=menu]", { timeout: 5000 }).catch(() => {});
const items = await page.getByRole("menuitem").allInnerTexts();
ok("the clip's menu has Separate Clip ▸ and Find Loop…", items.some((t) => /^Separate Clip/.test(t)) && items.some((t) => /^Find Loop/.test(t)), items.slice(0, 6).join(" | "));
await page.keyboard.press("Escape");

await browser.close();
if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("cutting-e2e passed");
process.exit(0);

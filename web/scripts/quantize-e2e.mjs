// Quantize Audio end to end (gap plan step 5): a loose kick and snare on two
// tracks recorded together, quantized from the range menu by slicing (the
// same cuts on both, hits on the grid, one undo) and by warp markers. With
// an out dir, also retakes the guide's picture of the sheet and its preview.
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/quantize-e2e.mjs http://localhost:4173/ [out dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2], OUT = process.argv[3];
if (!APP || !process.env.RELAY_BIN || !process.env.DATABASE_URL) throw new Error("usage: RELAY_BIN=... DATABASE_URL=... quantize-e2e.mjs <app url> [out dir]");
const PORT = process.env.RELAY_PORT ?? "8099";
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await new Promise((r) => setTimeout(r, 1000));

// Four bars at 120 played loose: a hit on every beat, each up to 30 ms off. The
// kick track has the kick and the snare's bleed, the snare track the reverse.
const RATE = 48000, BEAT = RATE / 2, BEATS = 16, N = BEATS * BEAT;
let seed = 7;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;
const off = Array.from({ length: BEATS }, (_, k) => (k === 0 ? 0 : Math.round(rnd() * 0.03 * RATE)));
const at = off.map((o, k) => k * BEAT + o);
const kick = (i) => Math.sin((2 * Math.PI * 55 * i) / RATE) * Math.exp(-i / 2500);
const snare = (i) => rnd() * Math.exp(-i / 1500);
const track = (main, bleed) => {
  const x = new Float32Array(N);
  at.forEach((a, k) => {
    const f = k % 2 ? snare : kick, g = (k % 2 ? 1 : 0) === (main === snare ? 1 : 0) ? 0.8 : bleed;
    for (let i = 0; i < 20000 && a + i < N; i++) x[a + i] += g * f(i);
  });
  return x;
};
const dir = mkdtempSync(join(tmpdir(), "quantize-e2e-"));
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
const files = [wav("Kick In", track(kick, 0.12)), wav("Snare Top", track(snare, 0.12))];

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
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
// As recorded: not warped, both at 1.1.1, each on its own track.
const ids = await page.evaluate(() => {
  const m = __arrange.model;
  for (const c of m.clips()) { if (c.warp?.on) m.setWarp(c.id, { ...c.warp, on: false }, null); m.setSpan(c.id, { ...c.span, s: 0 }); }
  return m.clips().map((c) => c.span.t);
});
ok("two tracks, one clip each", new Set(ids).size === 2, JSON.stringify(ids));
const BAR = 4 * 960;
await page.evaluate(([tracks, e]) => __arrange.act.selectRange({ s: 0, e, tracks }), [ids, 4 * BAR]);

/** Where each played hit is heard now, ms off its beat, on one track. */
const heard = (name) => page.evaluate(([name, at, BEAT]) => {
  const m = __arrange.model, t = m.clips().find((c) => c.name === name).span.t;
  const pieces = m.clips().filter((c) => c.span.t === t);
  return at.map((f, k) => {
    // The piece that plays source frame f: the last one to start at or before it, among those that hold it.
    const p = pieces.filter((c) => f >= c.span.o && f < c.span.o + c.span.n).sort((a, b) => b.span.s - a.span.s)[0];
    if (!p) return null;
    const tick = p.span.s + m.srcToTicks(p, f - p.span.o);
    return Math.round((((tick - k * 960) / 960) * 500) * 10) / 10;
  });
}, [name, at, BEAT]);
const worst = (xs) => Math.max(...xs.map((x) => (x === null ? 999 : Math.abs(x))));
ok("before: the hits are up to 30 ms off", worst(await heard("Kick In")) > 15, JSON.stringify(await heard("Kick In")));

// The range menu: Quantize Audio…
const cv = await page.locator("#canvas").boundingBox();
const row = await page.evaluate((t) => { const r = __arrange.rows().find((x) => x.trackId === t); return r.y + r.h / 2 - __arrange.st.scrollY + __arrange.rulerH; }, ids[0]);
const xOf = (tick) => page.evaluate((t) => (t - __arrange.st.scrollTick) * __arrange.st.pxPerTick, tick);
await page.mouse.click(cv.x + (await xOf(BAR)), cv.y + row, { button: "right" });
// In the clip's Process ▸ (Pro Tools' AudioSuite family).
await page.getByRole("menuitem", { name: "Process", exact: true }).hover();
await page.getByRole("menuitem", { name: "Quantize Audio…" }).click();
await page.waitForSelector("#quantize-ok");
await page.click("#quantize-grid");
await page.getByRole("option", { name: "1/4", exact: true }).click();
await page.waitForFunction(() => /hits? found/.test(document.querySelector("#quantize-count")?.textContent ?? ""), null, { timeout: 20000 });
const count = await page.locator("#quantize-count").innerText();
ok("the sheet counts the hits and the moves", /^1[56] hits found, \d+ to move\.$/.test(count), count);
if (process.env.DEBUG) console.log("onsets", JSON.stringify(await page.evaluate((at) => __arrange.model.clips().map((c) => { const on = Array.from(__arrange.engine.warps.onsets(__arrange.media, c.blob) ?? []); return { n: on.length, near: at.map((a) => { const f = on.reduce((b, x) => Math.abs(x - a) < Math.abs(b - a) ? x : b, 1e12); return Math.round((f - a) / 4.8) / 10; }) }; }), at)));
await page.waitForFunction(() => __arrange.scene().quant?.moves.length > 0, null, { timeout: 5000 }).catch(() => {}); // drawn on the next frame
const q = await page.evaluate(() => __arrange.scene().quant);
ok("the timeline shows the cuts on both tracks", q && q.rows.length === 2 && q.moves.length >= 15, JSON.stringify(q && { rows: q.rows, moves: q.moves.length }));
if (OUT) {
  await page.waitForTimeout(4000);
  await page.screenshot({ path: `${OUT}/quantize-audio.png`, clip: { x: 0, y: 0, width: 1440, height: 860 } });
  console.log("saved", `${OUT}/quantize-audio.png`);
}
await page.click("#quantize-ok");
await page.waitForSelector("#quantize-ok", { state: "detached" });
await page.waitForTimeout(300);

const after = { kick: await heard("Kick In"), snare: await heard("Snare Top") };
ok("Slices: every kick and snare is heard within 3 ms of its beat", worst(after.kick) <= 3 && worst(after.snare) <= 3, JSON.stringify(after));
const starts = await page.evaluate((ids) => ids.map((t) => __arrange.model.clips().filter((c) => c.span.t === t).map((c) => c.span.s).sort((a, b) => a - b)), ids);
ok("the same cuts on both tracks, so they stay in phase", starts[0].length >= 15 && JSON.stringify(starts[0]) === JSON.stringify(starts[1]), JSON.stringify(starts.map((s) => s.length)));
const gaps = await page.evaluate((t) => {
  const m = __arrange.model, cs = m.clips().filter((c) => c.span.t === t).sort((a, b) => a.span.s - b.span.s);
  let gap = 0, xf = 0, before = 0;
  for (let i = 1; i < cs.length; i++) {
    const end = cs[i - 1].span.s + m.lengthTicks(cs[i - 1]);
    gap = Math.max(gap, cs[i].span.s - end);
    if (cs[i].xf) xf++;
    if (cs[i].xf && !cs[i].fades?.[0]) before++; // no fade-in after the cut: the piece before stops there
  }
  return { gap, xf, before, n: cs.length };
}, ids[0]);
ok("Fill Gaps: no gaps between pieces, a crossfade at each cut, wholly before it (no hit heard twice)",
  gaps.gap <= 1 && gaps.xf === gaps.n - 1 && gaps.before === gaps.xf, JSON.stringify(gaps));

await page.keyboard.press("Meta+z");
await page.waitForTimeout(300);
const undone = await page.evaluate(() => __arrange.model.clips().map((c) => [c.name, c.span.s, c.span.o, c.span.n]));
ok("one undo puts both clips back whole", undone.length === 2 && undone.every((c) => c[1] === 0 && c[2] === 0 && c[3] === 16 * 24000), JSON.stringify(undone));

// Warp Markers: the same hits pinned to the beat, nothing cut.
await page.evaluate(([tracks, e]) => __arrange.act.selectRange({ s: 0, e, tracks }), [ids, 4 * BAR]);
await page.evaluate(() => __arrange.command("quantize-audio"));
await page.waitForSelector("#quantize-ok");
await page.click("#quantize-warp");
await page.waitForFunction(() => /hits? found/.test(document.querySelector("#quantize-count")?.textContent ?? ""), null, { timeout: 20000 });
ok("Fill Gaps is off for warp markers", await page.locator("#quantize-fill").isDisabled().catch(() => false) || (await page.locator("#quantize-fill input").isDisabled()));
await page.click("#quantize-ok");
await page.waitForSelector("#quantize-ok", { state: "detached" });
await page.waitForTimeout(300);
const w = await page.evaluate(() => __arrange.model.clips().map((c) => ({ name: c.name, warp: !!c.warp?.on, mode: c.warp?.mode, wm: c.wm.length, s: c.span.s })));
ok("Warp Markers: still two clips, warped (Beats), a marker per hit", w.length === 2 && w.every((c) => c.warp && c.mode === "beats" && c.wm >= 15 && c.s === 0), JSON.stringify(w));
const wk = { kick: await heard("Kick In"), snare: await heard("Snare Top") };
ok("and every hit is heard within 3 ms of its beat", worst(wk.kick) <= 3 && worst(wk.snare) <= 3, JSON.stringify(wk));
await page.keyboard.press("Meta+z");
await page.waitForTimeout(300);
const back = await page.evaluate(() => __arrange.model.clips().map((c) => ({ warp: !!c.warp?.on, wm: c.wm.length })));
ok("one undo takes the markers and the warp off again", back.every((c) => !c.warp && !c.wm), JSON.stringify(back));

await browser.close();
if (failed) { console.log(`${failed} failed`); process.exit(1); }
console.log("quantize-e2e passed");
process.exit(0);

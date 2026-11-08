// Clip editing from the Pro Tools, Logic and Live comparison (Leo's picks
// 1 to 6, 2026-10-28): the loop corner repeats a clip, Reverse plays it
// backwards, clip Mute and Clip Color, Consolidate, the Fades dialog (Cmd+F)
// with presets, triplet grids and the nudge amount.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/clip-tools-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { join } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... clip-tools-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8100";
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
const page = await (await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 })).newPage();
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
await page.click("#demo");
await page.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
const mod = process.platform === "darwin" ? "Meta" : "Control";

const ids = await page.evaluate(() => Object.fromEntries(__arrange.model.tracks().map((t) => [t.name, t.id])));
const bar = await page.evaluate(() => __arrange.model.ticksPerBar());
const PPQ = bar / 4; // the demo is in 4/4
/** The clips on a track (no take lanes), by start. */
const clipsOn = (t) => page.evaluate((t) => __arrange.model.clips().filter((c) => c.span.t === t && !c.lane)
  .map((c) => ({ id: c.id, s: c.span.s, e: Math.round(c.span.s + __arrange.model.lengthTicks(c)), o: c.span.o, n: c.span.n, blob: c.blob,
    mute: !!c.mute, color: c.color ?? null, lg: c.lg ?? null, fades: c.fades ?? null, name: c.name }))
  .sort((a, b) => a.s - b.s), t);
/** Screen point at a tick on a track's row, `dy` px below the clip's top. */
const at = (track, tick, dy) => page.evaluate(({ track, tick, dy }) => {
  const { st } = __arrange, r = __arrange.rows().find((x) => x.kind === "track" && x.trackId === track);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  return { x: cv.left + (tick - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + r.y - st.scrollY + 3 + dy };
}, { track, tick, dy });
const selectClips = (list) => page.evaluate((list) => { __arrange.st.range = null; __arrange.st.selection = list; __arrange.act.invalidate(); }, list);
const view = (s, e) => page.evaluate(({ s, e }) => {
  const { st } = __arrange, w = document.querySelector("#canvas").getBoundingClientRect().width;
  st.pxPerTick = (w * 0.8) / (e - s); st.scrollTick = Math.max(0, s - (e - s) * 0.1); __arrange.act.invalidate();
}, { s, e });
const pick = async (trigger, label) => {
  await page.click(trigger);
  await page.getByRole("option", { name: label, exact: true }).click();
};
const until = async (fn, arg, ms = 8000) => {
  try { await page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};

// 1. Loop corner: dragging the name bar's right corner repeats the clip end to end, the last one cut short.
{
  const [src] = await clipsOn(ids.Keys);
  const len = src.e - src.s;
  await view(src.s, src.s + len * 4);
  await sleep(400);
  const corner = await at(ids.Keys, src.e, 7);
  corner.x -= 8;
  const hit = await page.evaluate(({ x, y }) => {
    const cv = document.querySelector("#canvas").getBoundingClientRect(), { st } = __arrange;
    const v = { scrollTick: st.scrollTick, pxPerTick: st.pxPerTick, scrollY: st.scrollY, width: cv.width, height: cv.height };
    return __arrange.canvas().hit(__arrange.scene(), v, x - cv.left, y - cv.top).part;
  }, corner);
  ok("the name bar's right corner is the loop corner", hit === "loop", hit);
  const to = src.e + len * 2 + len / 2;
  const end = await at(ids.Keys, to, 7);
  await page.mouse.move(corner.x, corner.y);
  await page.mouse.down();
  await page.mouse.move((corner.x + end.x) / 2, corner.y, { steps: 4 });
  await page.mouse.move(end.x, corner.y, { steps: 4 });
  const preview = await page.evaluate((id) => __arrange.scene().clips.filter((c) => c.key.startsWith(`${id}~`)).length, src.id);
  ok("while dragging, the repeats are drawn", preview === 3, String(preview));
  await page.mouse.up();
  let all = await clipsOn(ids.Keys);
  const reps = all.filter((c) => c.lg === src.id);
  ok("letting go leaves three repeats: two whole and one cut short at the snap", reps.length === 3 && reps[0].s === src.e && reps[1].s === src.e + len
    && reps[2].n < src.n && Math.abs(reps[2].e - to) <= PPQ / 4, JSON.stringify(reps.map((r) => [r.s, r.e])));
  ok("the repeats play the same audio from the same place", reps.every((r) => r.blob === src.blob && r.o === src.o));
  if (SHOTS) {
    await selectClips([src.id]);
    await sleep(400);
    const a = await at(ids.Drums, src.s, -6), b = await at(ids.Keys, src.s, 80);
    const cv = await page.locator("#canvas").boundingBox();
    await page.screenshot({ path: join(SHOTS, "loop-clip.png"), clip: { x: cv.x, y: a.y - 40, width: cv.width, height: b.y - a.y + 50 } });
  }
  await page.keyboard.press(`${mod}+z`);
  await until((id) => !__arrange.model.clips().some((c) => c.lg === id), src.id);
  ok("Undo takes the repeats away in one step", !(await clipsOn(ids.Keys)).some((c) => c.lg === src.id));
  await page.keyboard.press(`${mod}+Shift+z`);
  await until((id) => __arrange.model.clips().some((c) => c.lg === id), src.id);
  // Dragging back removes them.
  const last = (await clipsOn(ids.Keys)).filter((c) => c.lg === src.id).pop();
  const back = await at(ids.Keys, last.e, 7);
  await page.mouse.move(back.x - 8, back.y);
  await page.mouse.down();
  await page.mouse.move(corner.x, corner.y, { steps: 6 });
  await page.mouse.up();
  all = await clipsOn(ids.Keys);
  ok("dragging the corner back to the clip's end removes the repeats", !all.some((c) => c.lg === src.id), JSON.stringify(all.map((c) => [c.s, c.e, c.lg])));
}

await page.keyboard.press("w");
await sleep(300);

// 2. Clip mute: the clip is silent and drawn gray; the track stays on.
{
  const [c] = await clipsOn(ids.Bass);
  await selectClips([c.id]);
  await page.keyboard.press("Control+m"); // Ctrl+M on a Mac too: Cmd+M minimizes the window
  ok("Mute Clip mutes only the clip", (await clipsOn(ids.Bass))[0].mute && !(await page.evaluate((t) => __arrange.model.track(t).mute, ids.Bass)));
  // The timeline is drawn on the next frame: wait for it rather than read the old one.
  await until((id) => __arrange.scene().clips.find((x) => x.key === id)?.muted, c.id, 3000);
  const drawn = await page.evaluate((id) => __arrange.scene().clips.find((x) => x.key === id), c.id);
  ok("a muted clip says so and is gray", drawn.muted && drawn.name.startsWith("Muted · ") && drawn.color === "#7a7a80", JSON.stringify({ name: drawn.name, color: drawn.color }));
  ok("the Clip View's Mute button is lit", await page.locator("#clip-mute[data-selected]").count() === 1 || await page.locator("#clip-mute[aria-pressed=true]").count() === 1);
  await page.click("#clip-mute");
  ok("the Clip View's Mute button unmutes it", !(await clipsOn(ids.Bass))[0].mute);
}

// 3. Clip Color: a color of its own from the right-click menu, and Track Color again.
{
  const [c] = await clipsOn(ids.Bass);
  await selectClips([c.id]);
  const p = await at(ids.Bass, c.s + (c.e - c.s) / 2, 7);
  await page.mouse.click(p.x, p.y, { button: "right" });
  await page.getByRole("menuitem", { name: "Clip Color", exact: true }).click();
  await page.getByRole("menuitem", { name: "Teal", exact: true }).click();
  await until((id) => __arrange.model.clips().find((x) => x.id === id)?.color === 5, c.id, 3000); // a menu item runs once focus is back
  const teal = (await clipsOn(ids.Bass))[0].color;
  const trackColor = await page.evaluate((t) => __arrange.rows().find((r) => r.kind === "track" && r.trackId === t).color, ids.Bass);
  await until(([id, tc]) => __arrange.scene().clips.find((x) => x.key === id)?.color !== tc, [c.id, trackColor], 3000); // drawn on the next frame
  const drawn = await page.evaluate((id) => __arrange.scene().clips.find((x) => x.key === id).color, c.id);
  ok("Clip Color sets the clip's own color, drawn on the timeline", teal === 5 && drawn !== trackColor, JSON.stringify({ teal, drawn, trackColor }));
  await page.mouse.click(p.x, p.y, { button: "right" });
  await page.getByRole("menuitem", { name: "Clip Color", exact: true }).click();
  await page.getByRole("menuitem", { name: "Track Color", exact: true }).click();
  await until((id) => __arrange.model.clips().find((x) => x.id === id)?.color === undefined, c.id, 3000);
  ok("Track Color takes it back to the track's", (await clipsOn(ids.Bass))[0].color === null);
}

// 4. Reverse: the clip plays its audio backwards from a new file, where it was and as long.
{
  const [c] = await clipsOn(ids.Bass);
  await selectClips([c.id]);
  await page.keyboard.press("Alt+Shift+r");
  await until(({ id, blob }) => __arrange.model.clips().find((y) => y.id === id)?.blob !== blob, { id: c.id, blob: c.blob }, 20000);
  const r = (await clipsOn(ids.Bass)).find((x) => x.id === c.id);
  ok("Reverse keeps the clip where it was and as long", r.blob !== c.blob && r.s === c.s && r.n === c.n, JSON.stringify({ c, r }));
  const same = await page.evaluate(async ({ a, b, o, n, o2 }) => {
    const { media } = __arrange;
    await media.ensure(a); await media.ensure(b);
    // A file of 30 s or more streams from disk (#191) and holds no channels: read it in as the preview does.
    const pcm = async (h) => (media.get(h).channels ?? await media.pcm(h))[0];
    const A = await pcm(a), B = await pcm(b);
    let worst = 0;
    for (let k = 0; k < n; k += 997) worst = Math.max(worst, Math.abs(B[o2 + k] - A[o + n - 1 - k]));
    return worst;
  }, { a: c.blob, b: r.blob, o: c.o, n: c.n, o2: r.o });
  ok("its samples are the old ones backwards", same < 1e-4, String(same));
  await page.keyboard.press(`${mod}+z`);
  await until(({ id, blob }) => __arrange.model.clips().find((y) => y.id === id)?.blob === blob, { id: c.id, blob: c.blob });
  ok("Undo plays it forwards again", (await clipsOn(ids.Bass)).find((x) => x.id === c.id).blob === c.blob);
}

// 5. Consolidate: two bars of Bass, cut in the middle, become one clip that sounds the same.
{
  const rms = (t, lo, hi) => page.evaluate(async ({ t, lo, hi }) => {
    const { model, media, engine } = __arrange;
    await engine.warps.idle();
    const m = engine.prepareExport(model, media);
    const i = engine.trackIndexOf(t);
    const a0 = model.ticksToFrames(lo), a1 = model.ticksToFrames(hi);
    const ch = m._daw_export_begin(i, 1, 1, 2, 0, 48000), out = m._malloc(4096 * 2 * 4);
    let pos = 0, sum = 0, n = 0;
    for (;;) {
      const got = m._daw_export_render(4096, 1, 1, out);
      if (!got) break;
      for (let k = 0; k < got; k++, pos++) if (pos >= a0 && pos < a1) { const v = m.HEAPF32[(out >> 2) + k * ch]; sum += v * v; n++; }
      if (pos >= a1) break;
    }
    m._daw_export_end();
    m._free(out);
    return 10 * Math.log10(sum / Math.max(1, n) || 1e-12);
  }, { t, lo, hi });
  const S = 6 * bar, E = 8 * bar;
  // A cut at bar 8, so there are two clips to make one.
  await page.evaluate(({ t, T }) => {
    const m = __arrange.model, c = m.clips().find((x) => x.span.t === t && !x.lane && x.span.s < T && x.span.s + m.lengthTicks(x) > T);
    if (c) m.split([c.id], T);
  }, { t: ids.Bass, T: 7 * bar });
  const before = await rms(ids.Bass, S, E);
  const n0 = (await clipsOn(ids.Bass)).filter((c) => c.s < E && c.e > S).length;
  await page.evaluate(({ S, E, t }) => { __arrange.st.selection = []; __arrange.st.range = { s: S, e: E, tracks: [t] }; __arrange.act.invalidate(); }, { S, E, t: ids.Bass });
  await page.keyboard.press("Alt+Shift+3");
  await until(({ S, E, t }) => { const m = __arrange.model; const l = m.clips().filter((c) => c.span.t === t && !c.lane && c.span.s < E && c.span.s + m.lengthTicks(c) > S); return l.length === 1 && l[0].span.s === S; }, { S, E, t: ids.Bass }, 20000);
  const inside = (await clipsOn(ids.Bass)).filter((c) => c.s < E && c.e > S);
  ok("Consolidate makes the clips in the selection one clip", n0 >= 1 && inside.length === 1 && inside[0].s === S && Math.abs(inside[0].e - E) <= 1 && inside[0].name.length > 0,
    JSON.stringify({ n0, inside: inside.map((c) => [c.s, c.e, c.name]) }));
  const after = await rms(ids.Bass, S, E);
  ok("and it sounds the same", Math.abs(after - before) < 0.1, `${before.toFixed(2)} dB before, ${after.toFixed(2)} dB after`);
}

// 6. The Fades dialog: fade in and out of the selected clips, a preset saved and used again.
{
  const [c] = await clipsOn(ids.Drums);
  await page.keyboard.press("Escape");
  await selectClips([c.id]);
  await page.keyboard.press(`${mod}+f`);
  await page.waitForSelector("#fades", { timeout: 3000 });
  ok("Cmd+F opens the Fades dialog", await page.locator("#fades").isVisible());
  if (!(await page.locator("#fades-in").isChecked().catch(() => false))) await page.click("#fades-in");
  await page.fill("#fades-in-ms", "50").catch(async () => { await page.click("#fades-in-ms"); await page.keyboard.type("50"); });
  await page.keyboard.press("Tab");
  await pick("#fades-in-shape", "Equal Power");
  if (!(await page.locator("#fades-out").isChecked().catch(() => false))) await page.click("#fades-out");
  await page.fill("#fades-out-ms", "200").catch(async () => { await page.click("#fades-out-ms"); await page.keyboard.type("200"); });
  await page.keyboard.press("Tab");
  if (SHOTS) await page.locator("#fades").screenshot({ path: join(SHOTS, "fades-dialog.png") });
  await page.click("#fades-save-preset");
  await page.fill("#fades-preset-name", "Drums soft");
  await page.click("#fades-preset-ok");
  await page.click("#fades-ok");
  await until(() => !document.querySelector("#fades"), null, 3000);
  const rate = await page.evaluate(() => __arrange.model.rate());
  const f = (await clipsOn(ids.Drums))[0].fades;
  ok("Apply sets the fade lengths and shape", f && Math.abs(f[0] - rate * 0.05) <= 2 && Math.abs(f[1] - rate * 0.2) <= 2 && f[2] === "eqp", JSON.stringify(f));
  await page.keyboard.press(`${mod}+z`);
  await sleep(300);
  // The preset brings the same settings back.
  await page.keyboard.press(`${mod}+f`);
  await page.waitForSelector("#fades");
  await page.click("#fades button:has-text('Drums soft')");
  await page.click("#fades-ok");
  await until(() => !document.querySelector("#fades"), null, 3000);
  const g = (await clipsOn(ids.Drums))[0].fades;
  ok("a saved preset applies the same fades", g && Math.abs(g[0] - rate * 0.05) <= 2 && Math.abs(g[1] - rate * 0.2) <= 2, JSON.stringify(g));
  ok("the preset is kept in this browser", await page.evaluate(() => JSON.parse(localStorage.getItem("togeda.fades") ?? "[]").some((p) => p.name === "Drums soft")));
}

// 7. Triplets and the nudge amount.
{
  await page.evaluate(() => { __arrange.act.setSnap("8"); });
  await page.keyboard.press("Alt+3");
  ok("Alt+3 turns the grid to triplets", await page.evaluate(() => __arrange.st.snap) === "8t");
  await page.click("#snap");
  ok("the Snap menu lists triplets", await page.getByRole("option", { name: "1/16T", exact: true }).count() === 1);
  await page.keyboard.press("Escape");
  await page.evaluate(() => document.activeElement?.blur()); // the arrows are the timeline's, not the pop-up's
  const [c] = await clipsOn(ids.Keys);
  await selectClips([c.id]);
  await page.keyboard.press("ArrowRight");
  let s = (await clipsOn(ids.Keys)).find((x) => x.id === c.id).s;
  ok("with the Grid nudge, an arrow moves a clip by a triplet eighth", Math.abs(s - c.s - PPQ / 3) <= 1, `${s - c.s} ticks, want ${PPQ / 3}`);
  await page.keyboard.press("Alt+3");
  ok("Alt+3 again goes back to straight", await page.evaluate(() => __arrange.st.snap) === "8");
  await pick("#nudge", "10 ms");
  await page.evaluate(() => document.activeElement?.blur());
  await selectClips([c.id]);
  await page.keyboard.press("ArrowRight");
  const ms10 = await page.evaluate(() => __arrange.model.framesToTicks(__arrange.model.rate() / 100));
  const s2 = (await clipsOn(ids.Keys)).find((x) => x.id === c.id).s;
  ok("with a 10 ms nudge, an arrow moves it 10 ms", Math.abs(s2 - s - ms10) <= 1, `${s2 - s} ticks, want ${ms10}`);
  if (SHOTS) await page.locator("#toolbar, header").first().screenshot({ path: join(SHOTS, "nudge.png") }).catch(() => {});
}

await browser.close();
console.log(failed ? `${failed} failed` : "all clip tools checks passed");
process.exit(failed ? 1 : 0);

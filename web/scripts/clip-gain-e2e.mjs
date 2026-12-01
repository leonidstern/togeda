// Clip gain line end to end: points on a clip's gain line play and export
// in the app's export, and Clip View adds, drags and removes them.
// Usage: node web/scripts/clip-gain-e2e.mjs [screenshot dir]   (web built with `npx vite build`)

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { startWindow } from "./window-harness.mjs"; // the Togeda window on daw-bridge-headless (the Wasm engine is gone)

// Window mode (Leo 2026-11-30): a local project in the window, no server; argv[2] = screenshots folder (an app url is ignored).
const SHOTS = process.argv.slice(2).find((a) => !/^https?:/.test(a));
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const w = await startWindow();
const { page } = await w.open({ user: "anna", viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
page.on("pageerror", (e) => { failed++; console.log("error", e.message); });
await w.demo(page);

// The Bass stem (for mixing: its clips only, pre-fader), as RMS per window: the app renders it into Bounced Files.
const bassRms = async (windows) => {
  const made = await page.evaluate(async () => {
    const t = __arrange.model.tracks().find((x) => x.name === "Bass");
    const r = await __arrange.exportRender({ kind: "stems", mode: "mixing", format: "float32", range: "song", plugins: "printed", tracks: [t.id], notes: "", gainDb: new Map() });
    const f = r.files.find((x) => x.key === t.id);
    return { dir: r.inApp?.dir ?? "", name: f?.name ?? "", ch: f?.channels ?? 2 };
  });
  const b = readFileSync(join(made.dir, made.name));
  let o = 12;
  while (b.toString("latin1", o, o + 4) !== "data") o += 8 + b.readUInt32LE(o + 4);
  const frames = b.readUInt32LE(o + 4) / 4 / made.ch;
  return windows.map(([a, z]) => {
    let s = 0;
    for (let i = a; i < Math.min(z, frames); i++) { const v = b.readFloatLE(o + 8 + i * made.ch * 4); s += v * v; }
    return 20 * Math.log10(Math.sqrt(s / (z - a)) || 1e-9);
  });
};

const clip = await page.evaluate(() => {
  const m = __arrange.model;
  const t = m.tracks().find((x) => x.name === "Bass");
  const c = m.clips().find((x) => x.span.t === t.id && !x.lane);
  return { id: c.id, o: c.span.o, n: c.span.n, start: m.ticksToFrames(c.span.s), warped: !!c.warp?.[0] };
});
// Windows: the first and last quarter of the clip, on the timeline.
const q = Math.floor(clip.n / 4);
const win = [[clip.start + 4800, clip.start + q], [clip.start + 3 * q, clip.start + clip.n - 4800]];
const before = await bassRms(win);
// A line from 0 dB at the halfway point down to -24 dB at three quarters.
await page.evaluate(({ id, o, n }) => __arrange.model.setClip(id, { gp: [[o + Math.floor(n / 2), 0], [o + Math.floor((3 * n) / 4), -24]] }), clip);
await sleep(300);
const after = await bassRms(win);
ok("gain line: before its first point the clip is unchanged", Math.abs(after[0] - before[0]) < 0.05, `${before[0].toFixed(2)} -> ${after[0].toFixed(2)} dB`);
ok("gain line: after its last point the clip is 24 dB down", Math.abs(after[1] - before[1] + 24) < 0.3, `${before[1].toFixed(2)} -> ${after[1].toFixed(2)} dB`);

// The Gain field moves the whole line: +6 dB everywhere.
await page.evaluate(({ id }) => __arrange.model.setClip(id, { gainDb: 6 }), clip);
await sleep(300);
const raised = await bassRms(win);
ok("Gain field moves the whole line", Math.abs(raised[0] - before[0] - 6) < 0.1 && Math.abs(raised[1] - before[1] + 18) < 0.3,
  raised.map((v) => v.toFixed(2)).join(", "));
await page.evaluate(({ id }) => __arrange.model.setClip(id, { gainDb: 0, gp: [] }), clip);

// Split keeps the points on the same sound: both halves still play the line.
await page.evaluate(({ id, o, n }) => {
  const m = __arrange.model;
  m.setClip(id, { gp: [[o + Math.floor(n / 2), 0], [o + Math.floor((3 * n) / 4), -24]] });
  const c = m.clips().find((x) => x.id === id);
  m.split([id], c.span.s + m.srcToTicks(c, Math.floor(n * 0.6)));
}, clip);
await sleep(300);
const split = await bassRms(win);
ok("a split clip keeps its gain line", Math.abs(split[1] - before[1] + 24) < 0.3, split.map((v) => v.toFixed(2)).join(", "));
await page.keyboard.press("Meta+z");
await page.evaluate(({ id }) => __arrange.model.setClip(id, { gp: [] }), clip);

// Clip View: select the clip, click the line to add a point, drag it, double-click to remove it.
await page.evaluate(({ id }) => { __arrange.st.selection = [id]; }, clip);
await page.evaluate(() => __arrange.locate(0));
const sel = await page.evaluate(({ id }) => {
  const s = __arrange.scene().clips.find((c) => c.clipId === id && c.editable);
  return s && { key: s.key, row: s.row, s: s.s, e: s.e };
}, clip);
const box = await page.locator("#canvas").boundingBox();
const v = await page.evaluate(() => ({ ppt: __arrange.st.pxPerTick, scroll: __arrange.st.scrollTick, scrollY: __arrange.st.scrollY, ruler: __arrange.rulerH, rows: __arrange.scene().rows }));
const row = v.rows[sel.row];
await page.mouse.click(box.x + (sel.s - v.scroll) * v.ppt + 30, box.y + v.ruler + row.y - v.scrollY + row.h / 2);
const editor = page.locator("#clip-editor");
await editor.waitFor({ timeout: 5000 }).catch(() => {});
const eb = await editor.boundingBox();
ok("Clip View shows the selected clip", !!eb);
if (eb) {
  // The line sits at 0 dB: GAIN range -36..+12 between the ruler (24 + 10) and the bottom (-10).
  const top = eb.y + 34, bottom = eb.y + eb.height - 10, y0 = bottom - (36 / 48) * (bottom - top);
  const gx = eb.x + eb.width / 2;
  await page.mouse.click(gx, y0);
  const added = await page.waitForFunction((id) => __arrange.model.clips().find((c) => c.id === id)?.gp.length === 1, clip.id, { timeout: 3000 }).then(() => true, () => false);
  ok("click on the gain line adds a point", added);
  await page.mouse.move(gx, y0);
  await page.mouse.down();
  await page.mouse.move(gx + 5, y0 + 30, { steps: 5 });
  await page.mouse.move(gx + 10, y0 + 60, { steps: 5 });
  await page.mouse.up();
  const dragged = await page.evaluate((id) => __arrange.model.clips().find((c) => c.id === id)?.gp, clip.id);
  ok("dragging a point lowers it", dragged?.length === 1 && dragged[0][1] < -5, JSON.stringify(dragged));
  // A second point further right, so the line ramps, for the screenshot.
  await page.mouse.click(gx + eb.width * 0.25, y0 + 60);
  await page.waitForFunction((id) => __arrange.model.clips().find((c) => c.id === id)?.gp.length === 2, clip.id, { timeout: 3000 }).catch(() => {});
  const two = await page.evaluate((id) => __arrange.model.clips().find((c) => c.id === id)?.gp, clip.id);
  ok("a second click on the line adds a second point", two?.length === 2, JSON.stringify(two));
  if (two?.length === 2) {
    // Move the first point back up to 0 dB, so the line ramps down from it.
    const p0y = bottom - ((two[0][1] + 36) / 48) * (bottom - top);
    await page.mouse.move(gx + 10, p0y);
    await page.mouse.down();
    await page.mouse.move(gx + 10, y0 - 10, { steps: 5 });
    await page.mouse.move(gx + 10, y0, { steps: 5 });
    await page.mouse.up();
  }
  if (SHOTS) {
    await page.mouse.move(eb.x + 20, eb.y + eb.height - 20);
    await page.waitForFunction(() => !document.querySelector("#toast")?.textContent?.trim(), null, { timeout: 8000 }).catch(() => {});
    await sleep(400);
    await page.screenshot({ path: `${SHOTS}/clip-gain.png` });
    await editor.screenshot({ path: `${SHOTS}/clip-gain-editor.png` });
  }
  const last = await page.evaluate((id) => __arrange.model.clips().find((c) => c.id === id)?.gp, clip.id);
  const lx = gx + eb.width * 0.25;
  const ly = bottom - ((Math.max(-36, Math.min(12, last.at(-1)[1])) + 36) / 48) * (bottom - top);
  await page.mouse.dblclick(lx, ly);
  const removed = await page.waitForFunction((id) => __arrange.model.clips().find((c) => c.id === id)?.gp.length === 1, clip.id, { timeout: 3000 }).then(() => true, () => false);
  ok("double-click on a point removes it", removed);

  // Zoom (Leo 2026-11-08, Z1 Z2 Z4): Cmd+scroll at the pointer, scroll moves along, the bar numbers
  // zoom when dragged up or down and show the whole clip on a double-click.
  const span = async () => { const [a, b] = (await editor.getAttribute("data-view")).split(":").map(Number); return { a, b, len: b - a }; };
  const whole = await span();
  await page.mouse.move(eb.x + eb.width * 0.3, eb.y + eb.height / 2);
  await page.keyboard.down("Meta");
  for (let i = 0; i < 3; i++) await page.mouse.wheel(0, -100);
  await page.keyboard.up("Meta");
  await sleep(200);
  const z = await span();
  ok("Cmd+scroll zooms Clip View in at the pointer", z.len < whole.len / 1.8 && z.a > whole.a, JSON.stringify({ whole, z }));
  ok("and the page itself doesn't zoom", await page.evaluate(() => Math.abs(visualViewport.scale - 1) < 0.01));
  await page.mouse.wheel(0, 120);
  await sleep(200);
  const moved = await span();
  ok("scroll moves along the zoomed clip", moved.a > z.a && Math.abs(moved.len - z.len) < 2, JSON.stringify({ z, moved }));
  await page.mouse.dblclick(eb.x + eb.width * 0.5, eb.y + 12);
  await sleep(200);
  const back = await span();
  ok("double-clicking the bar numbers shows the whole clip", back.a === whole.a && back.b === whole.b, JSON.stringify(back));
  const playhead = await page.evaluate(() => __arrange.engine.position());
  await page.mouse.move(eb.x + eb.width * 0.5, eb.y + 12);
  await page.mouse.down();
  await page.mouse.move(eb.x + eb.width * 0.5, eb.y + 60, { steps: 6 });
  await page.mouse.move(eb.x + eb.width * 0.5, eb.y + 92, { steps: 6 });
  await page.mouse.up();
  await sleep(200);
  const dragged2 = await span();
  ok("dragging down on the bar numbers zooms in (Live)", dragged2.len < whole.len / 1.5, JSON.stringify(dragged2));
  ok("and doesn't move the playhead", await page.evaluate((p) => __arrange.engine.position() === p, playhead));
  if (SHOTS) await editor.screenshot({ path: `${SHOTS}/clip-zoom.png` });
}

await w.cleanup();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

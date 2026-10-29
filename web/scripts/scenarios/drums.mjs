// The F2 multitrack drums in a project (LP-03, MX-04, MX-05, MX-08): six
// mics at 100 BPM, one hit per 8th, each hit late or early by the same
// amount on every mic (the fixture's truth has the played and grid times).

import { clips, command, exp, focusTimeline, habit, importFiles, measure, range, sleep, typeInto } from "./lib.mjs";

export const MICS = ["Kick", "Snare", "Hat", "OH_L", "OH_R", "Room"];
export const TPS = 1600; // ticks a second at 100 BPM

/** The six mics on six tracks at bar 1, not warped (a live take). Returns track ids by mic and in order. */
export async function drumKit(env, page, r) {
  await typeInto(page, "#bpm", "100");
  await importFiles(page, MICS.map((m) => env.fix.path(`F2_${m}.wav`)));
  // Short files come in warped as loops; this is a live take: Cmd+Z turns Warp off, as the toast says.
  if (await page.evaluate(() => __arrange.model.clips().some((c) => c.warp?.on))) { await focusTimeline(page); await page.keyboard.press("Meta+z"); await sleep(300); }
  const warped = await page.evaluate(() => __arrange.model.clips().filter((c) => c.warp?.on).length);
  r.ok("one Cmd+Z leaves the takes unwarped, at bar 1", warped === 0 && (await clips(page)).every((c) => c.s === 0), `${warped} warped`);
  const cs = await clips(page);
  const key = (s) => s.replace(/\.wav$/i, "").replace(/[^a-z0-9]/gi, "").toLowerCase();
  const by = Object.fromEntries(MICS.map((m) => [m, (cs.find((c) => key(c.name) === key(`F2_${m}`)) ?? cs.find((c) => key(c.track ?? "") === key(`F2_${m}`)))?.t]));
  if (Object.values(by).some((x) => !x)) throw new Error(`drum tracks not found: ${cs.map((c) => `${c.track}/${c.name}`).join(", ")}`);
  return { by, tracks: MICS.map((m) => by[m]) };
}

/** Where each played hit is heard now on a track (the piece that plays its source frame), ms off its grid time; null when no piece plays it. */
export const heard = (page, hits, track) => page.evaluate(({ hits, t, tps }) => {
  const m = __arrange.model, pieces = m.clips().filter((c) => c.span.t === t && !c.lane);
  return hits.map((h) => {
    const f = Math.round(h.at * 48000), p = pieces.filter((c) => f >= c.span.o && f < c.span.o + c.span.n).sort((a, b) => b.span.s - a.span.s)[0];
    return p ? ((p.span.s + m.srcToTicks(p, f - p.span.o)) / tps - h.grid) * 1000 : null;
  });
}, { hits, t: track, tps: TPS });

const mean = (x) => x.reduce((a, b) => a + b, 0) / Math.max(1, x.length);

/**
 * Quantize Audio over all eight bars of all six mics (Logic's Q on a group,
 * Pro Tools' Beat Detective), then the checks both personas care about:
 * on the grid, phase kept, no flams, one undo.
 */
export async function quantizeDrums(env, page, r, { grid, gridName, habitKey }) {
  const { by, tracks } = await drumKit(env, page, r);
  const truth = env.fix.F2.hits;
  const before = truth.slice(1).map((h) => Math.abs(h.at - h.grid) * 1000);
  await range(page, 0, 8 * 3840, tracks);
  await habit(page, r, { ...habitKey, does: () => page.locator("#quantize-ok").count() });
  if (!(await page.locator("#quantize-ok").count())) await command(page, "quantize-audio");
  await page.waitForSelector("#quantize-ok");
  await page.click("#quantize-grid");
  await page.getByRole("option", { name: gridName, exact: true }).click();
  await page.waitForFunction(() => /hits? found/.test(document.querySelector("#quantize-count")?.textContent ?? ""), null, { timeout: 30000 });
  r.note(`Quantize Audio: ${await page.locator("#quantize-count").innerText()}`);
  await page.click("#quantize-ok");
  await page.waitForSelector("#quantize-ok", { state: "detached" });
  await sleep(500);
  const cuts = await page.evaluate((ts) => ts.map((t) => __arrange.model.clips().filter((c) => c.span.t === t && !c.lane).map((c) => c.span.s).sort((a, b) => a - b).join(",")), tracks);
  r.ok("every mic is cut and moved the same way (phase kept)", cuts.every((c) => c === cuts[0]) && cuts[0].split(",").length > 20, `${cuts[0].split(",").length} pieces per mic`);
  const after = await heard(page, truth, by.OH_L);
  const abs = after.filter((x) => x !== null).map(Math.abs), missed = after.filter((x) => x === null || Math.abs(x) > 3).length;
  r.ok("after: every hit is heard within 3 ms of the grid", missed === 0,
    `before mean ${mean(before).toFixed(1)} / max ${Math.max(...before).toFixed(1)} ms; after mean ${mean(abs).toFixed(1)} / max ${Math.max(...abs).toFixed(1)} ms; ${missed} of ${truth.length} off`);
  // In the export: the kick mic has only kicks, so any attack off the grid is a flam the edit made.
  await exp(page, { kind: "stems", tracks, mode: "mixing" }, "q");
  const g = grid / TPS;
  const kickOn = await measure(page, "onsets", `q:${by.Kick}`, -30, 0.1);
  const ghosts = kickOn.filter((t) => Math.abs(t - Math.round(t / g) * g) > 0.003);
  r.ok("the exported kick mic has no attack off the grid (no flams at the cuts)", kickOn.length >= 15 && !ghosts.length,
    `${kickOn.length} attacks, ${ghosts.length} off the grid${ghosts.length ? ` at ${ghosts.slice(0, 4).map((t) => `${t.toFixed(3)} s`).join(", ")}` : ""}`);
  const ohOn = await measure(page, "onsets", `q:${by.OH_L}`, -30, 0.1);
  const pairs = kickOn.filter((t) => !ghosts.includes(t)).map((t) => Math.min(...ohOn.map((o) => Math.abs(o - t))) * 1000);
  r.ok("the overhead's kick lines up with the kick mic", Math.max(...pairs) <= 1, `worst ${Math.max(...pairs).toFixed(2)} ms`);
  await focusTimeline(page);
  await page.keyboard.press("Meta+z");
  await sleep(400);
  r.ok("one undo puts the takes back", (await clips(page)).length === MICS.length);
  await r.shot(page, "quantized");
}

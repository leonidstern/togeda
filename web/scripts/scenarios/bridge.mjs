// Togeda Bridge in the scenario tests: pairing the page with the headless
// Bridge the runner started (its test plug-ins: Test Gain, which meters its
// cut as gain reduction, and Test Delay, 1000 frames of latency), and
// inserting plug-ins on a track from its Track View, as a person does.

import { sleep, until } from "./lib.mjs";

/** A track's Track View: a click on its name, or (a row out of view, such as a return under many tracks) the same through the app. */
async function trackView(page, id) {
  if (id !== "master") await page.evaluate((id) => __arrange.revealTrack(id), id);
  const el = page.locator(id === "master" ? `.th[data-track="master"]` : `.th[data-track="${id}"] .name`).first();
  if (await el.isVisible().catch(() => false)) await el.click({ timeout: 5000 }).catch(() => page.evaluate((id) => __arrange.act.openFx(id), id));
  else await page.evaluate((id) => __arrange.act.openFx(id === "master" ? __arrange.model.masterId() : id), id);
  await sleep(200);
}

/** Pairs from a track's Track View (Connect, the code, Pair). */
export async function pair(page, env, trackId) {
  await trackView(page, trackId);
  // The Togeda window is paired with its own app already (no code): just wait for its plug-ins.
  if (await page.evaluate(() => document.documentElement.classList.contains("in-app")))
    return until(page, () => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length >= 2, null, 15000);
  await page.waitForSelector("[data-fx=connect]", { timeout: 10000 });
  await page.click("[data-fx=connect]");
  await until(page, () => __arrange.bridge.state === "pairing");
  await page.fill("#fx-code", env.bridge.code);
  await page.click("[data-fx=pair]");
  return until(page, () => __arrange.bridge.state === "ready" && __arrange.bridge.plugins.length >= 2, null, 15000);
}

/** Inserts plug-ins by name on a track (Track View, + Add plug-in, search, Enter); waits until its chain runs. */
export async function insert(page, trackId, names) {
  await trackView(page, trackId);
  await page.waitForSelector("[data-fx=add]");
  for (const name of names) {
    await page.locator("[data-fx=add]").dispatchEvent("click");
    await page.fill("#fx-search", name);
    await page.press("#fx-search", "Enter");
    await sleep(200);
  }
  const id = trackId === "master" ? await page.evaluate(() => __arrange.model.masterId()) : trackId;
  return until(page, (id) => __arrange.bridge.chains.get(id)?.slots.every((s) => s.status === "ok"), id, 15000);
}

/** Sets a plug-in's parameter 0 (Test Gain's gain: 0.25 is half, -6.02 dB) on a track's nth insert. */
export async function setGain(page, trackId, value, n = 0) {
  await page.evaluate(({ trackId, value, n }) => {
    const m = __arrange.model, id = trackId === "master" ? m.masterId() : trackId;
    const t = trackId === "master" ? m.masterTrack() : m.track(id);
    __arrange.fxPanel.setParam(id, t.fx[n].key, 0, value);
  }, { trackId, value, n });
  await sleep(800);
}

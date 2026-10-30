// The F6 picture in a project (PO, CP and CR scenarios): Add Video, its cut
// marks, Go to Timecode, Spot and the guide audio, as a person does them.

import { sleep, until } from "./lib.mjs";

export const FPS = 24000 / 1001;
/** Seconds of the picture at a frame counted from its first (00:59:58:00). */
export const fsec = (f) => f / FPS;
/** "HH:MM:SS:FF" of a frame from the picture's start (00:59:58:00, non-drop 24 frame labels). */
export function tc(f) {
  const n = Math.round(f) + (59 * 60 + 58) * 24, ff = n % 24, s = Math.floor(n / 24);
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60, ff].map((x) => String(x).padStart(2, "0")).join(":");
}
/** ffmpeg's volume filter switches the guide's beeps in 1,024-sample blocks: when a beep on frame f starts. */
export const beepAt = (f) => (Math.ceil((fsec(f) * 48000) / 1024) * 1024) / 48000;

async function choose(page, click, file) {
  const [fc] = await Promise.all([page.waitForEvent("filechooser"), click()]);
  await fc.setFiles(file);
}

/** Add Video… with a file; waits until it's linked and its cut marks are found. */
export async function addVideo(page, file) {
  await choose(page, () => page.click("#add-video"), file);
  await page.waitForFunction(() => !!__arrange.model.video() && __arrange.pic.state === "linked", null, { timeout: 30000 });
  await until(page, () => __arrange.model.videoCuts().length > 0, null, 90000);
}

/**
 * The picture's cut list › Add New Cut… with a file (the earlier cut stays).
 * Once the cut's frames are read, Conform opens (#188); these scenarios re-fit
 * by hand, so it gets Not Now, else it opens in the middle of their edits and
 * takes their keys.
 */
export async function addCut(page, file, name) {
  await page.click("#picture-version");
  await page.locator("[role=menu]").first().waitFor();
  await choose(page, () => page.click('[role=menuitem]:has-text("Add New Cut")'), file);
  await page.waitForFunction((n) => __arrange.model.video()?.name === n && __arrange.pic.state === "linked", name, { timeout: 30000 });
  await until(page, () => __arrange.model.videoCuts().length > 0, null, 90000);
  if (await page.waitForSelector("#conform-later", { timeout: 60000 }).then(() => true, () => false)) {
    await page.click("#conform-later");
    await page.waitForSelector("#conform", { state: "detached" });
  }
}

/** + Guide Audio: the video's sound as a track; returns its track id once its audio is in. */
export async function guide(page) {
  await page.click("#picture-guide");
  // Its audio is here once media knows it; at 30 s or more it streams from disk (#191), so no channels are held.
  await page.waitForFunction(() => !!__arrange.model.videoGuide() && __arrange.model.clips().some((c) => c.span.t === __arrange.model.videoGuide() && !!__arrange.media.get(c.blob)), null, { timeout: 30000 });
  await sleep(1500); // its clip settles (the first export after it can come out silent otherwise)
  return page.evaluate(() => __arrange.model.videoGuide());
}

/** Go to Timecode (Option+G, or / as Logic's Go to Position), typed. Returns the playhead in seconds of the song. */
export async function goTc(page, text, key = "Alt+g") {
  await page.evaluate(() => document.activeElement?.blur?.());
  await page.keyboard.press(key);
  await page.waitForSelector("#ask [name=answer]");
  await page.fill("#ask [name=answer]", text);
  await sleep(400); // the sheet ignores an answer in its first 300 ms
  await page.click("#ask [data-ok]");
  await page.waitForSelector("#ask", { state: "detached" });
  return page.evaluate(() => __arrange.model.ticksToFrames(__arrange.st.stopTick ?? 0) / __arrange.model.rate());
}

/** Spot Clip to Timecode (Option+P) on one clip: its start (or sync point) to a timecode. */
export async function spot(page, clipId, start, sync = null) {
  await page.evaluate((id) => { __arrange.st.range = null; __arrange.st.selection = [id]; __arrange.act.invalidate(); document.activeElement?.blur?.(); }, clipId);
  await page.keyboard.press("Alt+p");
  await page.waitForSelector("#spot-start");
  if (sync === "playhead") await page.click("#spot-sync-playhead");
  else if (sync) await page.fill("#spot-sync", sync);
  await page.fill("#spot-start", start);
  await page.click("#spot-ok");
  await page.waitForSelector("#spot-start", { state: "detached" }).catch(() => {});
  await sleep(250);
}

/** A clip's start in seconds of the song. */
export const startSec = (page, id) => page.evaluate((id) => { const m = __arrange.model, c = m.clips().find((x) => x.id === id); return c ? m.ticksToFrames(c.span.s) / m.rate() : null; }, id);

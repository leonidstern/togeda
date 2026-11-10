// Arrangement view end-to-end test: two browsers on arrange.html through the
// relay. Loads the demo song, plays it through the Wasm engine, moves a clip
// on the canvas, checks live cursors and take choice, and saves screenshots.
// With MEDIA_JOBS_BIN, DAW_MEDIA and MEDIA_TOKEN_SECRET set (as for
// media-e2e.mjs) it also starts media-jobs and the edge and checks that an
// imported file and a scratch take (fake microphone) reach the other user.
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/arrange-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import { randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787"; // the media edge (local-tests.sh may move it)

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN || !process.env.DATABASE_URL) {
  throw new Error("usage: RELAY_BIN=... DATABASE_URL=... arrange-e2e.mjs <app url> [shots dir]");
}
const PORT = process.env.RELAY_PORT ?? "8091";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
const project = randomUUID();
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const procs = [];
const run = (cmd, args, env, cwd, out = "ignore") => {
  const p = spawn(cmd, args, { env: { ...process.env, ...env }, cwd, stdio: ["ignore", out, "inherit"] });
  procs.push(p);
  return p;
};
process.on("exit", () => procs.forEach((p) => p.kill()));
run(process.env.RELAY_BIN, [], { PORT, SUPABASE_URL: "" });
const { MEDIA_JOBS_BIN, DAW_MEDIA, MEDIA_TOKEN_SECRET } = process.env;
const withMedia = !!(MEDIA_JOBS_BIN && DAW_MEDIA && MEDIA_TOKEN_SECRET);
const tmp = mkdtempSync(join(tmpdir(), "arrange-e2e-"));
if (withMedia) {
  const edgeDir = resolve(new URL("../../edge/media", import.meta.url).pathname);
  run("pnpm", ["exec", "wrangler", "dev", "--local", "--port", MEDIA_PORT, "--persist-to", join(tmp, "r2"),
    "--var", `APP_ORIGIN:${new URL(APP).origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, edgeDir);
  run(MEDIA_JOBS_BIN, [], { PORT: "8093", MEDIA_EDGE_URL: `http://localhost:${MEDIA_PORT}`, DAW_MEDIA: resolve(DAW_MEDIA) });
  for (const url of [`http://localhost:${MEDIA_PORT}/healthz`, "http://localhost:8093/healthz"]) {
    for (let i = 0; i < 120; i++) { try { if ((await fetch(url)).ok) break; } catch {} await sleep(500); }
  }
}
await sleep(1000);
const browser = await chromium.launch({
  args: ["--autoplay-policy=no-user-gesture-required", "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"],
});

async function open(user) {
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  page.on("console", (m) => { if (m.type() === "error") console.log(`[${user}] console`, m.text()); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=${RELAY_URL}&record=1`);
  try {
    await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  } catch (e) {
    console.log(`[${user}]`, await page.evaluate(() => window.__arrange?.status() ?? document.body.innerText.slice(0, 300)));
    throw e;
  }
  return { page, user };
}
const scene = (p) => p.page.evaluate(() => {
  const s = __arrange.scene();
  return { clips: s.clips.map((c) => ({ key: c.key, name: c.name, row: c.row, s: c.s, e: c.e, pending: c.pending, editable: c.editable })),
    rows: s.rows.map((r) => ({ key: r.key, kind: r.kind, y: r.y, h: r.h })), cursors: s.cursors, others: s.others };
});
// Our pop-up buttons (ui/kit.tsx Select): open the menu, pick by its label.
const pick = async (page, trigger, label) => {
  await page.click(trigger);
  await page.getByRole("option", { name: label, exact: true }).click();
};
const until = async (p, fn, arg, ms = 8000) => {
  try { await p.page.waitForFunction(fn, arg, { timeout: ms }); return true; } catch { return false; }
};

const A = await open("anna");
const B = await open("ben");
const ready = await A.page.evaluate(() => __arrange.status());
ok("page loads with engine and canvas", ready.engine, JSON.stringify(ready));

// 1. Demo song from A reaches B with waveforms.
await A.page.click("#demo");
const synced = await until(B, () => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, 15000);
const sb = await scene(B);
ok("demo song syncs to B with waveforms", synced, `${sb.clips.length} clips on ${sb.rows.length} rows`);

// 2. Playback through the Wasm engine.
await A.page.click("#play");
await sleep(1500);
const play = await A.page.evaluate(() => ({ q: __arrange.status().quanta, pos: __arrange.engine.position(), playing: __arrange.engine.playing() }));
ok("A plays: engine renders and the playhead moves", play.playing && play.q > 100 && play.pos > 0, JSON.stringify(play));
// The headers' meters: two bars beside each track's controls, filled from the bottom.
const meters = await A.page.evaluate(() => [...document.querySelectorAll("[data-track] [data-meter] b")].filter((m) => parseFloat(m.style.getPropertyValue("--lv")) > 0).length);
ok("track meters light up", meters > 0, `${meters} meter bars moving`);
const seen = await until(B, () => __arrange.scene().others.length > 0);
ok("B sees A's playhead", seen);
// Latency: Low by default; switching to Safe replaces the AudioContext and
// playback goes on without a gap (the old worklet plays until the new one
// takes over). Lost time = wall time minus audio rendered, so main-thread
// stalls during the switch don't count, only audio that didn't play.
await A.page.click("#audio-toggle");
const low = await A.page.textContent("#audio-status [data-field=latency]");
const before = await A.page.evaluate(() => ({ t: performance.now(), pos: __arrange.engine.position() }));
await A.page.click("#audio-menu [data-mode=safe]");
await sleep(1500);
const safe = await A.page.evaluate(() => ({ t: performance.now(), s: __arrange.engine.audioStatus(), pos: __arrange.engine.position(), playing: __arrange.engine.playing() }));
const lostMs = Math.round((safe.t - before.t) - ((safe.pos - before.pos) / 48000) * 1000);
ok("Audio menu: Safe latency restarts audio and playback goes on",
  safe.s.mode === "safe" && safe.playing && safe.pos > play.pos && safe.s.baseMs !== null, `${low} -> ${JSON.stringify(safe.s)}`);
ok("latency switch while playing leaves no gap (under 150 ms of audio lost)", lostMs < 150, `${lostMs} ms lost`);
await A.page.keyboard.press("Escape");
await A.page.click("#stop");

// 3. Move a clip on the canvas: B sees the new position.
const canvasBox = await A.page.locator("#canvas").boundingBox();
const view = await A.page.evaluate(() => ({ ppt: __arrange.st.pxPerTick, scroll: __arrange.st.scrollTick, scrollY: __arrange.st.scrollY, bar: __arrange.model.ticksPerBar(), ruler: __arrange.rulerH }));
const sa = await scene(A);
const bass = sa.clips.find((c) => c.name === "Bass" && c.editable);
const row = sa.rows[bass.row];
const x = canvasBox.x + (bass.s - view.scroll) * view.ppt + 40;
const y = canvasBox.y + view.ruler + row.y - view.scrollY + 3 + 7; // the clip's name bar moves it (Live)
await A.page.mouse.move(x, y);
await A.page.mouse.down();
await A.page.mouse.move(x + view.bar * view.ppt * 0.5, y, { steps: 6 });
await A.page.mouse.move(x + view.bar * view.ppt, y, { steps: 6 });
await A.page.mouse.up();
const moved = await until(B, ([key, s]) => __arrange.scene().clips.find((c) => c.key === key)?.s === s, [bass.key, bass.s + view.bar]);
ok("A drags Bass one bar later, B sees it", moved);

// 4. Live cursor: A hovers, B sees a named cursor.
await A.page.mouse.move(x + 200, y + 10);
const cursor = await until(B, () => __arrange.scene().cursors.some((c) => c.name.toLowerCase().includes("anna")));
ok("B sees A's live cursor", cursor);

// 5. Takes, as Pro Tools' playlists: B copies two bars of another take to the main track, A hears it.
const take = await B.page.evaluate(() => {
  const m = __arrange.model;
  const t = m.tracks().find((x) => x.name === "Vocals");
  const chorus = m.sections().find((s) => s.name === "Chorus");
  const at = chorus.start + m.ticksPerBar() / 2;
  const before = m.compPlan(t).find((p) => at >= p.s && at < p.e).lane;
  const other = t.lanes.find((l) => l.id !== before);
  m.copyToMain(t.id, chorus.start, chorus.start + 2 * m.ticksPerBar(), other.id);
  return { track: t.id, at, lane: other.id };
});
const playsAt = (t) => __arrange.model.compPlan(__arrange.model.track(t.track)).find((p) => t.at >= p.s && t.at < p.e)?.lane === t.lane;
ok("B copies two bars of another take to the main track, A gets it", await until(A, playsAt, take));

// A does it by hand: Show Takes, drag a range on a take lane, Option+Shift+Up.
const lanePick = await A.page.evaluate(() => {
  const m = __arrange.model, t = m.tracks().find((x) => x.name === "Vocals");
  __arrange.act.fold(t.id);
  const verse = m.sections().find((s) => s.name === "Verse");
  const at = verse.start + m.ticksPerBar();
  const before = m.compPlan(t).find((p) => at >= p.s && at < p.e).lane;
  return { track: t.id, at, lane: t.lanes.find((l) => l.id !== before).id, bar: m.ticksPerBar() };
});
await sleep(300);
const laneRow = await A.page.evaluate((k) => { const r = __arrange.rows().find((x) => x.key === k); const st = __arrange.st; return { y: __arrange.rulerH + r.y - st.scrollY + r.h * 0.75, head: __arrange.rulerH + r.y - st.scrollY + 9, ppt: st.pxPerTick, scroll: st.scrollTick }; }, `${lanePick.track}/${lanePick.lane}`);
const lx = (tick) => canvasBox.x + (tick - laneRow.scroll) * laneRow.ppt;
await A.page.mouse.move(lx(lanePick.at - lanePick.bar / 2), canvasBox.y + laneRow.y);
await A.page.mouse.down();
await A.page.mouse.move(lx(lanePick.at + lanePick.bar / 2), canvasBox.y + laneRow.y, { steps: 6 });
await A.page.mouse.up();
const laneSel = await A.page.evaluate(() => __arrange.st.laneSel);
ok("a drag on a take lane selects a range on that take", laneSel?.lane === lanePick.lane && laneSel.e > laneSel.s, JSON.stringify(laneSel));
await A.page.keyboard.press("Alt+Shift+ArrowUp");
ok("Option+Shift+Up copies it to the main track", await until(A, playsAt, lanePick));
// Delete from the keyboard: the range on the take, then a whole take double-clicked (Leo 2026-11-03).
const undoKey = `${(await A.page.evaluate(() => /Mac/.test(navigator.platform))) ? "Meta" : "Control"}+z`;
await A.page.keyboard.press("Delete");
ok("Delete takes the selected range out of the take", await until(A, (p) => __arrange.model.lane(p.track, p.lane).touching(p.at, p.at).every((c) => !(c.span.s <= p.at && __arrange.model.clipEnd(c) > p.at)), lanePick),
  await A.page.textContent("#toast"));
await A.page.keyboard.press(undoKey);
ok("one undo brings it back", await until(A, (p) => __arrange.model.lane(p.track, p.lane).touching(p.at, p.at).some((c) => c.span.s <= p.at && __arrange.model.clipEnd(c) > p.at), lanePick));
const takeClips = (p) => __arrange.model.clips().filter((c) => c.span.t === p.track && c.lane === p.lane).length;
const takesBefore = await A.page.evaluate(takeClips, lanePick);
await A.page.mouse.dblclick(lx(lanePick.at), canvasBox.y + laneRow.y);
const whole = await A.page.evaluate(() => __arrange.st.laneSel);
await A.page.keyboard.press("Backspace");
ok("double-click a take, then Backspace deletes that take", await until(A, (a) => __arrange.model.clips().filter((c) => c.span.t === a.p.track && c.lane === a.p.lane).length === a.n - 1, { p: lanePick, n: takesBefore }),
  `${JSON.stringify(whole)} ${await A.page.textContent("#toast")}`);
await A.page.keyboard.press(undoKey);
ok("and undo brings the take back", await until(A, (a) => __arrange.model.clips().filter((c) => c.span.t === a.p.track && c.lane === a.p.lane).length === a.n, { p: lanePick, n: takesBefore }));
// A take's name bar moves it, as in Live and Pro Tools (Leo 2026-11-08); the comp sounds the same.
const takeAt = await A.page.evaluate((p) => { const c = __arrange.model.lane(p.track, p.lane).touching(p.at, p.at).find((x) => x.span.s <= p.at && __arrange.model.clipEnd(x) > p.at); return c && { id: c.id, s: c.span.s }; }, lanePick);
const compBefore = await A.page.evaluate((p) => JSON.stringify(__arrange.model.compPieces(__arrange.model.track(p.track), __arrange.model.clips()).map((x) => [x.clip.blob, Math.round(x.s), Math.round(x.e)])), lanePick);
await A.page.mouse.move(lx(lanePick.at), canvasBox.y + laneRow.head);
await A.page.mouse.down();
await A.page.mouse.move(lx(lanePick.at + lanePick.bar / 2), canvasBox.y + laneRow.head, { steps: 4 });
await A.page.mouse.move(lx(lanePick.at + lanePick.bar), canvasBox.y + laneRow.head, { steps: 4 });
await A.page.mouse.up();
ok("dragging a take's name bar moves the take", await until(A, (t) => Math.abs(__arrange.model.clipById(t.id).span.s - t.s - __arrange.model.ticksPerBar()) < __arrange.model.ticksPerBar() / 8, takeAt),
  JSON.stringify(await A.page.evaluate((id) => __arrange.model.clipById(id)?.span, takeAt.id)));
ok("and the take's part in the comp stays where it was, as the track's own clip", await A.page.evaluate(({ p, before }) => {
  const m = __arrange.model, t = m.track(p.track), own = m.clips().filter((c) => c.span.t === p.track && !c.lane);
  const was = JSON.parse(before).filter(([, s, e]) => s <= p.at && e > p.at)[0];
  return !!was && own.some((c) => c.blob === was[0] && c.span.s <= p.at && m.clipEnd(c) > p.at) && !m.compPieces(t, m.clips()).some((x) => x.s <= p.at && x.e > p.at && x.clip.blob === was[0] && x.clip.lane === p.lane);
}, { p: lanePick, before: compBefore }));
await A.page.keyboard.press(undoKey);
ok("one undo puts the take and the comp back", await until(A, (t) => __arrange.model.clipById(t.id).span.s === t.s, takeAt));
await A.page.evaluate((id) => __arrange.act.fold(id), lanePick.track);

// 6. Audio pipeline: an imported file and a scratch take reach the other user.
if (withMedia) {
  const wav = (seconds, freq) => {
    const rate = 48000, frames = seconds * rate, data = Buffer.alloc(frames * 2);
    for (let i = 0; i < frames; i++) data.writeInt16LE(Math.round(Math.sin((2 * Math.PI * freq * i) / rate) * 12000), i * 2);
    const h = Buffer.alloc(44);
    h.write("RIFF", 0); h.writeUInt32LE(36 + data.length, 4); h.write("WAVEfmt ", 8); h.writeUInt32LE(16, 16);
    h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22); h.writeUInt32LE(rate, 24); h.writeUInt32LE(rate * 2, 28);
    h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(data.length, 40);
    return Buffer.concat([h, data]);
  };
  const file = join(tmp, "Pad.wav");
  writeFileSync(file, wav(4, 330));
  await A.page.setInputFiles("#file", file);
  const hash = await A.page.waitForFunction(() => __arrange.model.clips().find((c) => c.name === "Pad")?.blob, null, { timeout: 30000 })
    .then((h) => h.jsonValue()).catch(() => null);
  ok("A imports a file: new track and clip", !!hash);
  const up = await until(A, (h) => __arrange.media.state(h)?.state === "ready", hash, 60000);
  ok("the file uploads and is verified", up, await A.page.evaluate((h) => JSON.stringify(__arrange.media.state(h)), hash));
  const got = await until(B, (h) => !!__arrange.media.get(h) && !!__arrange.media.wave(h), hash, 60000);
  ok("B gets the waveform and the audio", got);

  // Ben records a take on Bass with Chromium's fake microphone (a beep each second).
  const bassId = await B.page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Bass").id);
  await B.page.evaluate((id) => __arrange.act.audioFrom(id, "mic"), bassId); // Input starts at None
  await B.page.click(`[data-arm="${bassId}"]`);
  await B.page.evaluate(() => __arrange.locate(__arrange.model.ticksPerBar() * 8));
  await B.page.click("#record");
  const recording = await until(B, () => __arrange.rec.on, null, 10000);
  ok("B starts recording", recording, await B.page.textContent("#toast").catch(() => ""));
  await sleep(2500);
  await B.page.click("#record");
  const saved = await until(B, (id) => __arrange.model.tracks().find((t) => t.id === id)?.lanes.length === 1, bassId, 20000);
  ok("the take is saved as a take lane on Bass", saved, await B.page.textContent("#toast"));
  const take = await B.page.evaluate((id) => {
    const c = __arrange.model.clips().find((x) => x.span.t === id && x.lane);
    return c && { blob: c.blob, bar: c.span.s / __arrange.model.ticksPerBar(), secs: c.span.n / 48000 };
  }, bassId);
  ok("take sits where recording started (minus latency), 2.5 s or a bit more", take && Math.abs(take.bar - 8) < 0.1 && take.secs > 2.3 && take.secs < 5, JSON.stringify(take));
  const heard = take && await until(A, (h) => !!__arrange.media.get(h), take.blob, 60000);
  ok("A gets the take's audio", heard);
}

// 7. Sends and returns (ENG-24): A adds a return in the Session View's mixer
// and sends Drums to it; B gets both; the return's meter moves while A plays.
await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "session");
await A.page.click('[data-act="add-return"]');
const ret = await A.page.waitForFunction(() => __arrange.model.returns()[0]?.id, null, { timeout: 5000 }).then((h) => h.jsonValue()).catch(() => null);
ok("A adds a return track from the Session View", !!ret);
const drums = await A.page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Drums").id);
await A.page.focus(`[data-send="${drums}|${ret}"]`);
for (let i = 0; i < 20; i++) await A.page.keyboard.press("ArrowUp");
await A.page.click(`[data-send-pre="${drums}|${ret}"]`);
const tSend = Date.now();
const sendSynced = await until(B, ([t, r]) => {
  const s = __arrange.model.tracks().find((x) => x.id === t)?.sends[r];
  return __arrange.model.returns()[0]?.id === r && s && s[0] === 0 && s[1] === true;
}, [drums, ret], 30000);
const sendOf = (p) => p.page.evaluate(([t, r]) => JSON.stringify(__arrange.model.tracks().find((x) => x.id === t)?.sends[r]), [drums, ret]);
ok("Drums send to A Return at 0 dB pre-fader; B gets the return and the send", sendSynced, `A ${await sendOf(A)}, B ${await sendOf(B)} after ${Date.now() - tSend} ms`);
await A.page.evaluate(() => __arrange.locate(0));
await A.page.click("#play");
const retMeter = await until(A, (r) => [...document.querySelectorAll(`[data-meter="${r}"] b`)].some((b) => parseFloat(b.style.getPropertyValue("--lv")) > 0), ret, 5000);
ok("the return's meter moves while A plays", retMeter);
await A.page.click("#stop");
if (SHOTS) await A.page.locator("#session").screenshot({ path: `${SHOTS}/mixer-returns.png` });
await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "arrange");

// 7b. Audio To / Audio From (track routing): A routes Bass into Drums from
// the Session mixer; B gets the route and the header tag; the reverse route is
// greyed out; solo and mute follow the route in the engine; with the media
// services, a new track records the Drums' output as a stereo take.
await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "session");
const bassT = await A.page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Bass").id);
await pick(A.page, `[data-audio-to="${bassT}"]`, "Drums");
const routed = await until(B, ([b, d]) => __arrange.model.routes().get(b)?.to === d, [bassT, drums], 15000);
ok("A routes Bass into Drums; B gets it", routed);
const tag = await until(B, (b) => document.querySelector(`[data-to-tag="${b}"]`)?.textContent?.includes("Drums"), bassT, 5000);
ok("B's Bass header shows → Drums", tag);
await A.page.click(`[data-audio-to="${drums}"]`);
const reverseOff = await A.page.getByRole("option", { name: "Bass", exact: true }).getAttribute("aria-disabled") === "true";
await A.page.keyboard.press("Escape");
ok("Drums can't route into Bass (a loop)", reverseOff === true);
// The master's highest peak over `ms`, after `settle` ms: read where the
// meters read it, since the meters themselves fall slowly.
await A.page.evaluate(() => {
  const e = __arrange.engine, peak = e.peak.bind(e);
  window.__masterTop = 0;
  e.peak = (id) => { const v = peak(id); if (id === null) window.__masterTop = Math.max(window.__masterTop, v); return v; };
});
const masterMoves = async (p, settle = 0, ms = 1000) => {
  await sleep(settle);
  await p.page.evaluate(() => { window.__masterTop = 0; });
  await sleep(ms);
  return p.page.evaluate(() => window.__masterTop);
};
await A.page.evaluate(() => __arrange.locate(__arrange.model.ticksPerBar() * 8)); // inside the Bass clip
await A.page.click(`#session [data-solo="${bassT}"]`);
await A.page.click("#play");
const soloLevel = await masterMoves(A, 300);
await A.page.click(`#session [data-mute="${drums}"]`);
const mutedLevel = await masterMoves(A, 500);
ok("solo Bass plays through Drums; muting Drums silences it", soloLevel > 0 && mutedLevel === 0, `${soloLevel} then ${mutedLevel}`);
await A.page.click("#stop");
await A.page.click(`#session [data-mute="${drums}"]`);
await A.page.click(`#session [data-solo="${bassT}"]`);
if (SHOTS) await A.page.locator("#session").screenshot({ path: `${SHOTS}/mixer-routing.png` });
if (withMedia) {
  await A.page.evaluate(() => __arrange.model.addTrack("Resample"));
  const resample = await A.page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Resample").id);
  await pick(A.page, `[data-audio-from="${resample}"]`, "Drums");
  await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "arrange");
  await A.page.evaluate((id) => __arrange.revealTrack(id), resample); // with many tracks it is behind the pinned Main
  await A.page.click(`[data-arm="${resample}"]`);
  await A.page.evaluate(() => __arrange.locate(0));
  await A.page.click("#record");
  ok("A records from Drums", await until(A, () => __arrange.rec.on, null, 10000), await A.page.textContent("#toast").catch(() => ""));
  await sleep(2500);
  await A.page.click("#record");
  const got = await until(A, (id) => __arrange.model.tracks().find((t) => t.id === id)?.lanes.length === 1, resample, 20000);
  const take = await A.page.evaluate((id) => {
    const t = __arrange.model.tracks().find((x) => x.id === id);
    const c = __arrange.model.clips().find((x) => x.span.t === id && x.lane);
    const a = c && __arrange.media.get(c.blob);
    return c && { src: t.lanes[0].src, start: c.span.s, secs: c.span.n / 48000, channels: a?.channels.length,
      loud: a ? Math.max(...a.channels[0].slice(0, 48000).map(Math.abs)) : null };
  }, resample);
  ok("the take is the Drums' output: stereo, from bar 1, not silent", got && take?.src === "Recorded from Drums" && take.start === 0 &&
    take.channels === 2 && take.loud > 0.01 && take.secs > 2.3, JSON.stringify(take));
  await A.page.evaluate((id) => __arrange.model.deleteTrack(id), resample); // the export checks below expect the demo tracks
  await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "session");
}
await pick(A.page, `[data-audio-to="${bassT}"]`, "Main");
await until(B, (b) => __arrange.model.routes().get(b)?.to === null, bassT, 15000);
await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "arrange");

// 8. Export: stems ZIP and the mix for mastering (mix engineer review).
const wavInfo = (b) => {
  const fmt = b.indexOf("fmt ");
  const data = b.indexOf("data");
  return { channels: b.readUInt16LE(fmt + 10), rate: b.readUInt32LE(fmt + 12), bits: b.readUInt16LE(fmt + 22),
    code: b.readUInt16LE(fmt + 8), frames: b.readUInt32LE(data + 4) / (b.readUInt16LE(fmt + 10) * b.readUInt16LE(fmt + 22) / 8) };
};
const unzip = (b) => {
  const end = b.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  let p = b.readUInt32LE(end + 16);
  const out = new Map();
  for (let i = 0; i < b.readUInt16LE(end + 10); i++) {
    const n = b.readUInt16LE(p + 28), size = b.readUInt32LE(p + 20), off = b.readUInt32LE(p + 42);
    const name = b.subarray(p + 46, p + 46 + n).toString("utf8");
    const ln = b.readUInt16LE(off + 26);
    out.set(name, b.subarray(off + 30 + ln, off + 30 + ln + size));
    p += 46 + n;
  }
  return out;
};
async function exportOnce(kind) {
  // A narrow toolbar folds Export into its More menu.
  if (await A.page.locator("#export").count()) await A.page.click("#export");
  else { await A.page.click("#toolbar-more"); await A.page.click('[data-menu="more-export"]'); }
  // The dialog opens on the last export's settings: pick the kind every time.
  await A.page.click(`#export-dialog [data-group="kind"] [data-v="${kind}"]`);
  if (kind === "stems") await A.page.evaluate(() => __arrange.collab().setNotes("Vocals are comped from two takes.")); // the Notes tab goes into Session info.txt
  if (SHOTS && kind === "stems") await A.page.locator("#export-dialog").screenshot({ path: `${SHOTS}/export-dialog.png` });
  const dl = A.page.waitForEvent("download", { timeout: 60000 });
  await A.page.click('#export-dialog [data-act="go"]');
  const clip = await A.page.waitForSelector('#export-dialog [data-act="float"], #export-dialog .ok', { timeout: 60000 });
  if (await clip.getAttribute("data-act")) {
    console.log("clip warning shown; exporting as float");
    if (SHOTS && kind === "stems") await A.page.locator("#export-dialog").screenshot({ path: `${SHOTS}/export-clip-warning.png` });
    await clip.click();
  }
  const file = await readFile(await (await dl).path());
  const summary = await A.page.evaluate(() => window.__lastExport);
  if (SHOTS) await A.page.locator("#export-dialog").screenshot({ path: `${SHOTS}/export-${kind}-done.png` });
  await A.page.click('#export-dialog [data-act="close"]');
  return { file, name: (await dl).suggestedFilename(), summary };
}
{
  const t0 = Date.now();
  const { file, name, summary } = await exportOnce("stems");
  const files = unzip(file);
  const wavs = [...files.keys()].filter((n) => n.endsWith(".wav"));
  const infos = wavs.map((n) => ({ n, ...wavInfo(files.get(n)) }));
  const tracks = await A.page.evaluate(() => __arrange.model.allTracks().length);
  ok("stems ZIP name carries project, BPM and format", /^.+ - 120bpm - 48k(24|32f) - stems\.zip$/.test(name), name);
  ok("ZIP holds the reference mix, Session info.txt and one stem per track",
    files.has("00 Reference Mix.wav") && files.has("Session info.txt") && wavs.length === tracks + 1, [...files.keys()].join(" | "));
  ok("stems are named NN Track Name.wav in session order", wavs.filter((n) => n !== "00 Reference Mix.wav").every((n, i) => n.startsWith(String(i + 1).padStart(2, "0") + " ")));
  ok("every file has the same length in samples", new Set(infos.map((i) => i.frames)).size === 1 && infos[0].frames > 48000, infos.map((i) => i.frames).join(","));
  ok("mono demo tracks export as 1-channel files, the reference mix and the return as stereo",
    infos.every((i) => i.channels === (i.n.startsWith("00 ") || i.n.endsWith(" A Return.wav") ? 2 : 1)), infos.map((i) => `${i.n}:${i.channels}`).join(", "));
  const retWav = files.get(wavs.find((n) => n.endsWith(" A Return.wav")) ?? "");
  ok("the return's stem holds the Drums send", !!retWav && retWav.subarray(200).some((b) => b !== 0));
  ok("24-bit PCM at 48 kHz", infos.every((i) => i.rate === 48000 && ((i.code === 1 && i.bits === 24) || (i.code === 3 && i.bits === 32))));
  const info = files.get("Session info.txt").toString("utf8");
  if (SHOTS) await writeFile(`${SHOTS}/Session info.txt`, info);
  ok("Session info lists tempo, loudness, tracks and notes", /120 BPM, 4\/4/.test(info) && /Integrated: +[-−]?\d+\.\d LUFS/.test(info) && /Vocals are comped/.test(info) && /Pan law/.test(info) && /Sends and returns/.test(info) && /Drums\.wav: A \+?0\.0 dB pre/.test(info), "");
  console.log(`stems export: ${(file.length / 1e6).toFixed(1)} MB in ${Date.now() - t0} ms; mix ${summary.loudness.lufs.toFixed(1)} LUFS, TP ${summary.loudness.truePeak.toFixed(1)} dBTP`);
  const mix = await exportOnce("mix");
  const mi = wavInfo(mix.file);
  ok("mix for mastering: one stereo WAV, same length as the stems", mix.name.endsWith(" - mix.wav") && mi.channels === 2 && mi.frames === infos[0].frames, `${mix.name} ${JSON.stringify(mi)}`);
  // A folder per export, so two tabs exporting at once keep their own files (test 2026-10-28).
  const folders = await A.page.evaluate(async () => {
    const d = await (await navigator.storage.getDirectory()).getDirectoryHandle("export").catch(() => null);
    const out = [];
    if (d) for await (const [n, h] of d.entries()) if (h.kind === "directory") out.push(n);
    return out;
  });
  ok("each export has its own folder; this tab's next export replaces it", folders.length === 1, JSON.stringify(folders));

  // Export review design B: remembered settings, All / None, typed bars and file name.
  await A.page.click("#export");
  ok("the Export window opens on the last export's kind (Mix)",
    await A.page.getAttribute('#export-dialog [data-group="kind"] [data-v="mix"]', "aria-pressed") === "true");
  await A.page.click('#export-dialog [data-group="kind"] [data-v="stems"]');
  await A.page.click('#export-dialog [data-act="none"]');
  const noneOff = await A.page.isDisabled('#export-dialog [data-act="go"]');
  await A.page.click('#export-dialog [data-act="all"]');
  ok("None leaves nothing to export, All brings every track back", noneOff && !(await A.page.isDisabled('#export-dialog [data-act="go"]')));
  await A.page.click('#export-dialog [data-group="kind"] [data-v="mix"]');
  await A.page.click('#export-dialog [data-group="range"] [data-v="bars"]');
  await A.page.fill('#export-dialog [data-bar="start"]', "2");
  await A.page.press('#export-dialog [data-bar="start"]', "Enter");
  await A.page.fill('#export-dialog [data-bar="end"]', "3");
  await A.page.press('#export-dialog [data-bar="end"]', "Enter");
  await A.page.fill("#export-name", "My Bounce");
  const dl = A.page.waitForEvent("download", { timeout: 60000 });
  await A.page.click('#export-dialog [data-act="go"]');
  const done = await A.page.waitForSelector('#export-dialog [data-act="float"], #export-dialog .ok', { timeout: 60000 });
  if (await done.getAttribute("data-act")) await done.click();
  const bars = await dl;
  const bi = wavInfo(await readFile(await bars.path()));
  ok("typed bars 2 to 3 export two bars (4 s at 120 BPM) under the typed name", bars.suggestedFilename() === "My Bounce.wav" && bi.frames === 4 * 48000,
    `${bars.suggestedFilename()} ${bi.frames} frames`);
  await A.page.click('#export-dialog [data-act="close"]');

  // Export step 2: 16-bit with dither at 44.1 kHz, and the M4A copy where the browser makes AAC.
  await A.page.click("#export");
  await A.page.click('#export-dialog [data-group="kind"] [data-v="mix"]');
  await A.page.click('#export-dialog [data-group="format"] [data-v="int16"]');
  await A.page.click('#export-dialog [data-group="rate"] [data-v="44100"]');
  const aac = await A.page.evaluate(() => typeof AudioEncoder !== "undefined" && AudioEncoder.isConfigSupported(
    { codec: "mp4a.40.2", sampleRate: 44100, numberOfChannels: 2, bitrate: 256000 }).then((r) => !!r.supported, () => false));
  const m4aBox = '#export-dialog [data-act="m4a"]';
  if (aac) await A.page.click(m4aBox);
  else ok("without an AAC encoder the M4A box is greyed out and says why",
    (await A.page.getAttribute(m4aBox, "data-disabled")) !== null && /can't make AAC files/.test(await A.page.textContent("#export-dialog")));
  const got = [];
  const onDl = (d) => got.push(d);
  A.page.on("download", onDl);
  await A.page.click('#export-dialog [data-act="go"]');
  const end16 = await A.page.waitForSelector('#export-dialog [data-act="save"], #export-dialog .ok', { timeout: 60000 });
  if (await end16.getAttribute("data-act")) await end16.click(); // would clip: keep the 16-bit file
  await A.page.waitForSelector("#export-dialog .ok", { timeout: 60000 });
  for (let i = 0; i < 50 && got.length < (aac ? 2 : 1); i++) await A.page.waitForTimeout(100);
  A.page.off("download", onDl);
  const wav16 = got.find((d) => d.suggestedFilename().endsWith(".wav"));
  const w16 = wavInfo(await readFile(await wav16.path()));
  ok("16-bit at 44.1 kHz: a 16-bit PCM header and the length resampled from 48 kHz",
    w16.code === 1 && w16.bits === 16 && w16.rate === 44100 && w16.frames === Math.ceil(mi.frames * 44100 / 48000), JSON.stringify(w16));
  if (aac) {
    const m4a = got.find((d) => d.suggestedFilename().endsWith(".m4a"));
    const mb = m4a ? await readFile(await m4a.path()) : Buffer.alloc(0);
    ok("the M4A copy downloads next to the WAV, an MP4 file much smaller than it", !!m4a && mb.subarray(4, 8).toString() === "ftyp" && mb.length < w16.frames,
      `${m4a?.suggestedFilename()} ${mb.length} bytes`);
  } else console.log("no AAC encoder in this browser: M4A copy not tried");
  await A.page.click('#export-dialog [data-act="close"]');
}

// 9. Delete after a click in Track View leaves the selected clip alone (stress X3).
{
  await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "arrange");
  const drumsT = await A.page.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Drums").id);
  // The steps before leave the track list scrolled down; Drums (the first track) is above the
  // header viewport, where a click lands on the toolbar. Scroll back to the top first.
  const hv = await A.page.locator("#header-viewport").boundingBox();
  await A.page.mouse.move(hv.x + hv.width / 2, hv.y + hv.height / 2);
  await A.page.mouse.wheel(0, -100000);
  await A.page.waitForFunction(() => __arrange.st.scrollY === 0, null, { timeout: 5000 });
  await A.page.click(`.th[data-track="${drumsT}"] .name`);
  await A.page.waitForSelector("#bottom");
  const clip = await A.page.evaluate((t) => {
    const c = __arrange.model.clips().find((x) => x.span.t === t && !x.lane);
    __arrange.st.selection = [c.id];
    return c.id;
  }, drumsT);
  const box = await A.page.locator("#bottom").boundingBox();
  ok("the Detail View keeps one height, with no bar to resize it", Math.round(box.height) === 304 && !(await A.page.$("#bottom .cursor-ns-resize")), String(box.height));
  await A.page.mouse.click(box.x + box.width - 20, box.y + box.height - 10);
  await A.page.keyboard.press("Delete");
  await sleep(200);
  ok("Delete after a Track View click keeps the selected clip", await A.page.evaluate((id) => __arrange.model.clips().some((c) => c.id === id), clip));
  // Browser keys that would leave the project (Back) or cover it, in both views (test 2026-10-28 A5).
  const isMac = await A.page.evaluate(() => /Mac/.test(navigator.platform));
  const keys = [["ArrowLeft", { altKey: true }], ["ArrowRight", { altKey: true }], ["KeyD", { [isMac ? "metaKey" : "ctrlKey"]: true }], ["KeyJ", { [isMac ? "metaKey" : "ctrlKey"]: true }]];
  for (const view of ["arrange", "session"]) {
    await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, view);
    await A.page.click("#canvas, body", { position: { x: 5, y: 5 } }).catch(() => {});
    const taken = await A.page.evaluate((keys) => keys.map(([code, mods]) => {
      const e = new KeyboardEvent("keydown", { code, key: code.replace("Key", "").toLowerCase(), ...mods, bubbles: true, cancelable: true });
      document.body.dispatchEvent(e);
      return e.defaultPrevented;
    }), keys);
    ok(`${view}: Alt+Left/Right, Cmd/Ctrl+D and +J stay in Togeda`, taken.every(Boolean), JSON.stringify(taken));
  }
  await A.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "arrange");
}

// 10. Duplicate Track (Pro Tools' Option+Shift+D, the header menu, and Cmd+D on a track as in Live).
{
  const bass = await A.page.evaluate(() => {
    const m = __arrange.model, t = m.tracks().find((x) => x.name === "Bass");
    m.addFx(t.id, { key: "dupA", plugin: "test:gain", name: "Test Gain", vendor: "Togeda", format: "test" });
    m.addFx(t.id, { key: "dupB", plugin: "test:delay", name: "Test Delay", vendor: "Togeda", format: "test" });
    const rack = m.groupFx(t.id, ["dupA", "dupB"]);
    m.mapMacro(t.id, rack, 0, "dupA", "gain", 0.5);
    const ret = m.returns()[0]?.id ?? m.addReturn("Verb");
    m.setSend(t.id, ret, -6, false);
    m.editAuto(t.id, "vol", { put: [{ tick: 0, v: -3 }, { tick: 3840, v: -9 }] });
    __arrange.st.selection = []; __arrange.st.range = null;
    return t.id;
  });
  const shape = (id) => A.page.evaluate((id) => {
    const m = __arrange.model, t = m.tracks().find((x) => x.id === id);
    return { name: t.name, color: t.color, vol: t.volumeDb, fx: t.fx.map((s) => s.name + ":" + (s.rack ? "r" : "-")), keys: t.fx.map((s) => s.key),
      maps: t.racks.flatMap((r) => r.macros.flatMap((x) => x.maps.map((mm) => mm.param))), sends: Object.values(t.sends).map((v) => v[0]),
      clips: m.clips().filter((c) => c.span.t === id).map((c) => `${c.blob}@${c.span.s}`).sort(), auto: m.autoLane(id, "vol")?.pts.map((p) => p.v) ?? [] };
  }, id);
  const orig = await shape(bass);
  await A.page.click(`.th[data-track="${bass}"] .name`, { button: "right" });
  await A.page.click('[role=menuitem]:has-text("Duplicate Track")');
  // The menu runs its command as it closes: wait for the copy.
  await A.page.waitForFunction((id) => { const ts = __arrange.model.tracks(); return ts[ts.findIndex((t) => t.id === id) + 1]?.name === "Bass.dup1"; }, bass, { timeout: 5000 }).catch(() => {});
  const copy = await A.page.evaluate((id) => { const ts = __arrange.model.tracks(); return ts[ts.findIndex((t) => t.id === id) + 1]?.id; }, bass);
  const dup = await shape(copy);
  ok("Duplicate Track: a copy right under it named Bass.dup1, with clips, plug-ins, rack and macro map, sends, automation, color",
    dup.name === "Bass.dup1" && JSON.stringify({ ...dup, name: 0, keys: 0 }) === JSON.stringify({ ...orig, name: 0, keys: 0 })
    && dup.clips.length > 0 && dup.fx.length === 2 && dup.maps.length === 1 && dup.auto.length === 2 && !dup.keys.some((k) => orig.keys.includes(k)),
    JSON.stringify({ orig, dup }));
  ok("the copy reaches the collaborator", await until(B, (id) => __arrange.model.tracks().some((t) => t.id === id && t.name === "Bass.dup1"), copy));
  await A.page.evaluate(() => document.activeElement?.blur());
  await A.page.keyboard.press(`${(await A.page.evaluate(() => /Mac/.test(navigator.platform))) ? "Meta" : "Control"}+z`);
  ok("one undo takes the copy away", await until(A, (id) => !__arrange.model.tracks().some((t) => t.id === id), copy));
  // Option+Shift+D on the selected track, twice: .dup1 then .dup2.
  await A.page.click(`.th[data-track="${bass}"] .name`);
  await A.page.evaluate(() => { __arrange.st.selection = []; __arrange.st.range = null; document.activeElement?.blur(); });
  await A.page.keyboard.press("Alt+Shift+D");
  await A.page.evaluate((id) => { __arrange.st.selectedTrack = id; __arrange.st.selection = []; }, bass);
  await A.page.keyboard.press("Alt+Shift+D");
  const names = await A.page.evaluate(() => __arrange.model.tracks().map((t) => t.name).filter((n) => n.startsWith("Bass")));
  ok("Option+Shift+D duplicates the selected track; the next copy is .dup2", names.join() === "Bass,Bass.dup2,Bass.dup1", names.join());
  // Cmd+D with only the track selected (Live).
  await A.page.evaluate((id) => { __arrange.st.selectedTrack = id; __arrange.st.selection = []; __arrange.st.range = null; document.activeElement?.blur(); }, bass);
  const n0 = await A.page.evaluate(() => __arrange.model.tracks().length);
  await A.page.keyboard.press(`${(await A.page.evaluate(() => /Mac/.test(navigator.platform))) ? "Meta" : "Control"}+d`);
  ok("Cmd+D with no clips or time selected duplicates the selected track", await until(A, (n) => __arrange.model.tracks().length === n + 1, n0));
}

// 11. The zoom keys zoom at the pointer over the timeline, as the wheel does (Leo 2026-10-29).
{
  const at = (x) => A.page.evaluate((x) => __arrange.st.scrollTick + x / __arrange.st.pxPerTick, x);
  await A.page.mouse.move(canvasBox.x + 300, canvasBox.y + 200);
  const t0 = await at(300);
  await A.page.keyboard.press("=");
  await sleep(100);
  const t1 = await at(300);
  await A.page.keyboard.press("-");
  await sleep(100);
  ok("= and - zoom at the pointer: the time under it stays", Math.abs(t1 - t0) < 2 && Math.abs((await at(300)) - t0) < 2, `${t0} ${t1}`);
}
if (SHOTS) {
  await B.page.mouse.move(canvasBox.x + 700, canvasBox.y + 260);
  await A.page.mouse.move(canvasBox.x + 520, canvasBox.y + 330);
  await sleep(500);
  await A.page.screenshot({ path: `${SHOTS}/arrange-anna.png` });
  await B.page.evaluate(async (v) => { const b = () => document.querySelector("button[data-view]"); if (b()?.dataset.view !== v) b()?.click(); while (b()?.dataset.view !== v) await new Promise((r) => setTimeout(r, 20)); }, "session");
  await sleep(300);
  await B.page.screenshot({ path: `${SHOTS}/arrange-ben-mixer.png` });
}

await browser.close();
procs.forEach((p) => p.kill());
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Arrangement view end-to-end test: two Togeda windows (window-harness.mjs: daw-bridge-headless as the app) on one online
// project through the relay. Loads the demo song, plays it (Native, in the app), moves a clip on the canvas, checks live
// cursors and take choice. With MEDIA_JOBS_BIN, DAW_MEDIA and MEDIA_TOKEN_SECRET set (as for media-e2e.mjs) it also starts
// media-jobs and the edge and checks that an imported file reaches the other user. Needs the stack of docs/dev/setup.md.
// Left out when the Wasm engine went (Leo 2026-11-30), to be rewritten for the app: the Low/Safe latency switch, the browser
// microphone take, a take recorded from a track's output, and Export (stems ZIP, mix, M4A downloads: the app now saves
// into the project's Bounced Files, see piano-roll-e2e.mjs for reading one).
// Usage: RELAY_BIN=services/target/debug/relay DATABASE_URL=... \
//        node web/scripts/arrange-e2e.mjs [http://localhost:4173/ (ignored)] [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { startWindow } from "./window-harness.mjs";
const MEDIA_PORT = process.env.MEDIA_PORT ?? "8787"; // the media edge (local-tests.sh may move it)

const SHOTS = process.argv.slice(2).find((a) => !/^https?:/.test(a));
if (!process.env.RELAY_BIN || !process.env.DATABASE_URL) {
  throw new Error("usage: RELAY_BIN=... DATABASE_URL=... arrange-e2e.mjs [shots dir]");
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
/** Clicks the view button once if the view isn't up, then waits (5 s) for it; fails naming the view. */
async function toView(page, v) {
  await page.evaluate((v) => { const b = document.querySelector("button[data-view]"); if (b?.dataset.view !== v) b?.click(); }, v);
  await page.waitForFunction((v) => document.querySelector("button[data-view]")?.dataset.view === v, v, { timeout: 5000 })
    .catch(() => { throw new Error(`the "${v}" view didn't show within 5 s`); });
}

const w = await startWindow({ stack: true });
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
    "--var", `APP_ORIGIN:${w.origin}`, "--var", `MEDIA_TOKEN_SECRET:${MEDIA_TOKEN_SECRET}`], {}, edgeDir);
  run(MEDIA_JOBS_BIN, [], { PORT: "8093", MEDIA_EDGE_URL: `http://localhost:${MEDIA_PORT}`, DAW_MEDIA: resolve(DAW_MEDIA) });
  for (const url of [`http://localhost:${MEDIA_PORT}/healthz`, "http://localhost:8093/healthz"]) {
    for (let i = 0; i < 120; i++) { try { if ((await fetch(url)).ok) break; } catch {} await sleep(500); }
  }
}
await sleep(1000);
async function open(user) {
  const { page } = await w.open({ user, project, local: false, query: `relay=${encodeURIComponent(RELAY_URL)}&record=1`, deviceScaleFactor: 2, name: "Arrange e2e" });
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  page.on("console", (m) => { if (m.type() === "error") console.log(`[${user}] console`, m.text()); });
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 }).catch(async (e) => {
    console.log(`[${user}]`, await page.evaluate(() => window.__arrange?.status() ?? document.body.innerText.slice(0, 300)));
    throw e;
  });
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
ok("page loads with the app's engine (Native) and canvas", await A.page.evaluate(() => __arrange.engine.nativeOn), JSON.stringify(ready));

// 1. Demo song from A reaches B with waveforms.
await w.demo(A.page);
const synced = await until(B, () => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, 15000);
const sb = await scene(B);
ok("demo song syncs to B with waveforms", synced, `${sb.clips.length} clips on ${sb.rows.length} rows`);

// 2. Playback in the app (Native).
await A.page.click("#play");
await sleep(1500);
const play = await A.page.evaluate(() => ({ pos: __arrange.engine.position(), playing: __arrange.engine.playing() }));
ok("A plays: the app renders and the playhead moves", play.playing && play.pos > 0, JSON.stringify(play));
// The headers' meters: two bars beside each track's controls, filled from the bottom.
const meters = await A.page.evaluate(() => [...document.querySelectorAll("[data-track] [data-meter] b")].filter((m) => parseFloat(m.style.getPropertyValue("--lv")) > 0).length);
ok("track meters light up", meters > 0, `${meters} meter bars moving`);
const seen = await until(B, () => __arrange.scene().others.length > 0);
ok("B sees A's playhead", seen);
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
const undoKey = `${"Meta"}+z`;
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
}

// 7. Sends and returns (ENG-24): A adds a return in the Session View's mixer
// and sends Drums to it; B gets both; the return's meter moves while A plays.
await toView(A.page, "session");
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
await toView(A.page, "arrange");

// 7b. Audio To / Audio From (track routing): A routes Bass into Drums from
// the Session mixer; B gets the route and the header tag; the reverse route is
// greyed out; solo and mute follow the route in the engine; with the media
// services, a new track records the Drums' output as a stereo take.
await toView(A.page, "session");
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
await pick(A.page, `[data-audio-to="${bassT}"]`, "Main");
await until(B, (b) => __arrange.model.routes().get(b)?.to === null, bassT, 15000);
await toView(A.page, "arrange");

// 8. Export (stems ZIP, mix, M4A) is not ported: see the header.

// 9. Delete after a click in Track View leaves the selected clip alone (stress X3).
{
  await toView(A.page, "arrange");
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
    await toView(A.page, view);
    await A.page.click("#canvas, body", { position: { x: 5, y: 5 } }).catch(() => {});
    const taken = await A.page.evaluate((keys) => keys.map(([code, mods]) => {
      const e = new KeyboardEvent("keydown", { code, key: code.replace("Key", "").toLowerCase(), ...mods, bubbles: true, cancelable: true });
      document.body.dispatchEvent(e);
      return e.defaultPrevented;
    }), keys);
    ok(`${view}: Alt+Left/Right, Cmd/Ctrl+D and +J stay in Togeda`, taken.every(Boolean), JSON.stringify(taken));
  }
  await toView(A.page, "arrange");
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
  await A.page.keyboard.press(`${"Meta"}+z`);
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
  await A.page.keyboard.press(`${"Meta"}+d`);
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
  await toView(B.page, "session");
  await sleep(300);
  await B.page.screenshot({ path: `${SHOTS}/arrange-ben-mixer.png` });
}

await w.cleanup();
procs.forEach((p) => p.kill());
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

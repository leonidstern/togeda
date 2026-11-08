// AAF import end to end: Anna adds the editor's picture (01:00:00:00 at
// 23.976 fps), then picks the editor's .aaf in arrange.html. Checks the report
// sheet, that the sequence lines up with the picture by timecode, the
// crossfade, the stereo clip joined from two mono files, the muted clip and
// the markers, that the audio decodes, that Ben (second browser) receives the
// import through the relay, and that one Cmd+Z removes it. The report's
// screenshot is the guide's aaf-import.png.
// Usage: RELAY_BIN=services/target/debug/relay \
//        node web/scripts/aaf-e2e.mjs http://localhost:4173/ [screenshot dir]

import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { copyFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "./app/playwright.mjs"; // the Togeda window too, with APP_DRIVER=1 (./app/)
import { buildAaf } from "./aaf-fixtures.mjs";

const APP = process.argv[2];
const SHOTS = process.argv[3];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... aaf-e2e.mjs <app url> [shots dir]");
const PORT = process.env.RELAY_PORT ?? "8105";
const RELAY_URL = `ws://localhost:${PORT}/v1`;
const dir = mkdtempSync(join(tmpdir(), "aaf-"));
const VIDEO = join(dir, "Reel1_v3.mp4");
copyFileSync(process.env.PICTURE_VIDEO ?? fileURLToPath(new URL("./fixtures/picture.mp4", import.meta.url)), VIDEO);
let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

// ---------- The editor's sequence: 23.976 fps from 01:00:01:00, a second into the picture ----------

const FPS = 24000 / 1001, TC = 3600 * 24 + 24;
/** A 48 kHz 16-bit mono WAV of `sec` seconds: sample t (seconds) is fn(t). */
const pcm = (sec, fn) => {
  const n = Math.round(sec * 48000), b = new Uint8Array(44 + n * 2), v = new DataView(b.buffer);
  b.set([82, 73, 70, 70]); v.setUint32(4, 36 + n * 2, true); b.set([87, 65, 86, 69, 102, 109, 116, 32], 8);
  v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true); v.setUint32(24, 48000, true);
  v.setUint32(28, 96000, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true); b.set([100, 97, 116, 97], 36); v.setUint32(40, n * 2, true);
  for (let i = 0; i < n; i++) v.setInt16(44 + i * 2, Math.round(Math.max(-1, Math.min(1, fn(i / 48000))) * 32767), true);
  return b;
};
let seed = 1;
const noise = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;
// Speech-like: noisy syllables at about four a second, with pauses.
const speech = (t) => noise() * 0.6 * Math.max(0, Math.sin(t * 2 * Math.PI * 2.1)) ** 2 * (Math.sin(t * 1.3) > -0.6 ? 1 : 0.05);
const chord = (hz) => (t) => 0.25 * (Math.sin(2 * Math.PI * hz * t) + Math.sin(2 * Math.PI * hz * 1.5 * t)) * (0.6 + 0.4 * Math.sin(t * 1.7));
const door = (t) => noise() * Math.exp(-t * 9) * 0.9;
const aaf = buildAaf({
  app: ["Adobe", "Premiere Pro"], name: "Reel 1 v3", rate: [24000, 1001], tc: { start: TC, fps: 24, drop: false },
  sources: {
    dia: { name: "SC12_T3.wav", wav: pcm(9, speech) },
    musL: { name: "Score 1M2.L", wav: pcm(6, chord(220)) },
    musR: { name: "Score 1M2.R", wav: pcm(6, chord(277)) },
    door: { name: "Door slam", wav: pcm(1.5, door) },
  },
  tracks: [
    { name: "Dialog", items: [
      { clip: "dia", start: 24, len: 60 },
      { transition: 12, cut: 6 },
      { clip: "dia", start: 120, len: 72 },
      { transition: 12 },
      { filler: 12 },
    ] },
    { name: "Music", items: [{ filler: 24 }, { clip: ["musL", "musR"], start: 0, len: 96, gainDb: -4 }] },
    { name: "FX", items: [{ filler: 48 }, { clip: "door", start: 0, len: 24 }, { filler: 24 }, { clip: "door", start: 0, len: 24, mute: true }] },
  ],
  markers: [{ pos: 0, text: "Scene 12" }, { pos: 66, text: "Door" }],
});

// ---------- Browsers ----------

const browser = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
const project = randomUUID();
async function open(user) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 860 }, deviceScaleFactor: 2 });
  await ctx.addInitScript(() => { delete window.showOpenFilePicker; });
  // The guide is written for the Mac: its key names in the pictures too.
  await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { failed++; console.log(`[${user}] error`, e.message); });
  await page.goto(`${APP}arrange.html?project=${project}&dev_user=${user}&relay=${RELAY_URL}`);
  await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
}
const A = await open("anna");
const [fc] = await Promise.all([A.waitForEvent("filechooser"), A.click("#add-video")]);
await fc.setFiles(VIDEO);
await A.waitForFunction(() => !!__arrange.model.video() && __arrange.pic.state === "linked", null, { timeout: 20000 });
const place = await A.evaluate(() => __arrange.pic.place());
// The picture's cut marks come in on their own; Undo must not take them for the import.
await A.waitForFunction(() => __arrange.model.videoCuts().length > 0, null, { timeout: 30000 });
await A.keyboard.press("Alt+v"); // the picture window out of the way, for the guide's picture

const t0 = Date.now();
await A.setInputFiles("#file", { name: "Reel 1 v3.aaf", mimeType: "application/octet-stream", buffer: Buffer.from(aaf) });
await A.waitForSelector("#import-report", { timeout: 60000 });
console.log(`import took ${Date.now() - t0} ms`);
const report = await A.$eval("#import-report", (el) => el.innerText);
ok("report lists what came in", /3 audio tracks, 5 clips, 2 markers from the sequence Reel 1 v3/.test(report), report);
ok("report says it lines up by timecode", /starts at 01:00:01:00, so its clips line up with the picture by timecode/.test(report), report);
if (SHOTS) await A.screenshot({ path: `${SHOTS}/aaf-report.png` });

const state = (p) => p.evaluate(() => {
  const m = __arrange.model, sec = (tick) => tick / 960 / (m.bpm() / 60);
  const names = new Map(m.tracks().map((t) => [t.id, t.name]));
  return {
    tracks: m.tracks().map((t) => t.name),
    clips: m.clips().map((c) => ({ track: names.get(c.span.t), at: sec(c.span.s), o: c.span.o, n: c.span.n, name: c.name, blob: c.blob, ch: c.ch,
      gainDb: c.gainDb, fades: c.fades, xf: c.xf, mute: !!c.mute, spot: !!c.spot })).sort((a, b) => a.track.localeCompare(b.track) || a.at - b.at),
    xfades: m.crossfades(m.clips(), () => Infinity).length,
    markers: m.markers().map((x) => [+sec(x.tick).toFixed(3), x.name]),
  };
});
const a = await state(A);
// Where a sequence time (in frames) plays: the picture's first frame is 01:00:00:00.
const at = (frames) => place.at + place.offset / FPS + (TC - place.tc + frames) / FPS;
const near = (x, y, eps = 0.001) => Math.abs(x - y) <= eps;
ok("tracks from the sequence", a.tracks.join() === "Dialog,Music,FX", a.tracks.join());
const dia = a.clips.filter((c) => c.track === "Dialog"), mus = a.clips.filter((c) => c.track === "Music"), fx = a.clips.filter((c) => c.track === "FX");
ok("dialog: on the picture's frames, cut at the crossfade", dia.length === 2 && near(dia[0].at, at(0)) && near(dia[1].at, at(54)) && dia.every((c) => c.spot),
  JSON.stringify(dia.map((c) => [c.at, at(0), at(54)])));
ok("the crossfade joins them", a.xfades === 1 && dia[1].xf === Math.round((6 / FPS) * 48000), `${a.xfades} ${dia[1]?.xf}`);
ok("the second dialog clip plays from the cut in its audio and fades out", near(dia[1].o / 48000, (120 + 6) / FPS) && dia[1].fades?.[1] === Math.round((12 / FPS) * 48000), JSON.stringify(dia[1]));
ok("music: one stereo clip at -4 dB", mus.length === 1 && mus[0].ch === null && near(mus[0].gainDb, -4, 1e-6) && near(mus[0].at, at(24)) && mus[0].name === "Score 1M2",
  JSON.stringify(mus));
ok("FX: the door, then the muted one", fx.length === 2 && !fx[0].mute && fx[1].mute && near(fx[0].at, at(48)) && near(fx[1].at, at(96)), JSON.stringify(fx));
ok("markers on their frames", JSON.stringify(a.markers) === JSON.stringify([[+at(0).toFixed(3), "Scene 12"], [+at(66).toFixed(3), "Door"]]), JSON.stringify(a.markers));

const decoded = await A.evaluate(async () => {
  const m = __arrange.model, media = __arrange.media, out = {};
  for (const c of m.clips()) { await media.ensure(c.blob); const r = media.get(c.blob); out[c.name] = r ? [r.channels.length, r.frames] : null; }
  return out;
});
ok("the audio decodes: the score in stereo", JSON.stringify(decoded["Score 1M2"]) === JSON.stringify([2, 6 * 48000]) && JSON.stringify(decoded["SC12_T3"]) === JSON.stringify([1, 9 * 48000]),
  JSON.stringify(decoded));

// Ben sees all of it; one undo takes it away for both.
const B = await open("ben");
const b = await state(B);
ok("Ben receives the import", JSON.stringify(b.clips.map((c) => [c.track, c.at, c.n])) === JSON.stringify(a.clips.map((c) => [c.track, c.at, c.n])) && b.markers.length === 2);
await A.keyboard.press("Escape");
await A.waitForSelector("#import-report", { state: "detached" });
// The guide's picture: zoomed to the sequence, under the picture.
await A.keyboard.press("Meta+a");
await A.keyboard.press("z");
await A.mouse.click(1100, 540); // empty timeline below the tracks: nothing selected
if (SHOTS) { await sleep(800); await A.screenshot({ path: `${SHOTS}/aaf-import.png` }); }

// ---------- And out again: Export > AAF, read back with our reader ----------
// A narrow toolbar folds Export into its More menu.
if (await A.locator("#export").count()) await A.click("#export");
else { await A.click("#toolbar-more"); await A.click('[data-menu="more-export"]'); }
await A.waitForSelector("#export-dialog");
await A.click('[data-group="kind"] [data-v="aaf"]');
if (SHOTS) { await sleep(300); await A.locator("#export-dialog").screenshot({ path: `${SHOTS}/aaf-export.png` }); }
await A.click('#export-dialog [data-act="go"]');
await A.waitForFunction(() => window.__lastExport?.name?.endsWith(".aaf"), null, { timeout: 60000 });
const out = await A.evaluate(async () => {
  const e = window.__lastExport, b = new Uint8Array(await e.blob.arrayBuffer());
  let s = ""; for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return { name: e.name, report: e.report, missing: e.missing, b64: btoa(s), text: document.querySelector("#export-dialog .ok")?.textContent ?? "" };
});
ok("Export AAF saves the file", out.missing.length === 0 && /Saved .*\.aaf/.test(out.text), out.text);
const { createServer } = await import("vite");
const vite = await createServer({ root: fileURLToPath(new URL("..", import.meta.url)), configFile: false, appType: "custom", logLevel: "error",
  server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] } });
const { readAaf } = await vite.ssrLoadModule("/src/arrange/aaf/read.ts");
const plan = await readAaf(new Blob([Buffer.from(out.b64, "base64")]));
await vite.close();
// The sequence starts on the picture's frame at or before the song's start.
const f0 = Math.floor((0 - place.at) * FPS - place.offset + 1e-3), seqAt = place.at + (f0 + place.offset) / FPS;
ok("it starts at the picture's timecode there", plan.tc === place.tc + f0 && near(plan.fps, FPS, 1e-9), `${plan.tc} ${place.tc + f0} ${plan.fps}`);
const back = plan.tracks.map((t) => [t.name, t.clips.map((c) => [+(c.start + seqAt).toFixed(4), c.mute, c.parts.length])]);
const want = ["Dialog", "Music", "FX"].map((n) => [n, a.clips.filter((c) => c.track === n).map((c) => [+c.at.toFixed(4), c.mute, n === "Music" ? 2 : 1])]);
ok("the tracks and clips come back where they were, the score in stereo, the door muted", JSON.stringify(back) === JSON.stringify(want), `${JSON.stringify(back)} vs ${JSON.stringify(want)}`);
const dia2 = plan.tracks[0].clips[1];
ok("the crossfade comes back", dia2.xf !== null && near(dia2.xf, 6 / FPS, 1 / 48000), String(dia2.xf));
ok("clip gain comes back", near(plan.tracks[1].clips[0].gainDb, -4, 1e-6), String(plan.tracks[1].clips[0].gainDb));
ok("the markers come back", plan.markers.map((m) => m.name).join() === "Scene 12,Door", JSON.stringify(plan.markers));
await A.click('#export-dialog [data-act="close"]');
await A.waitForSelector("#export-dialog", { state: "detached" });

await A.keyboard.press("Meta+z"); // the Mac's keys: the page thinks it is on a Mac
const undone = await A.waitForFunction(() => __arrange.model.clips().length === 0 && __arrange.model.markers().length === 0, null, { timeout: 5000 }).then(() => true, () => false);
ok("one Cmd+Z removes the whole import, and only that", undone && (await A.evaluate(() => __arrange.model.videoCuts().length)) > 0, await A.evaluate(() => [document.activeElement?.outerHTML.slice(0, 80), __arrange.model.clips().length, [...document.querySelectorAll("[role=status], .toast")].map((e) => e.textContent).join("|")].join(" / ")));
const gone = await B.waitForFunction(() => __arrange.model.clips().length === 0, null, { timeout: 5000 }).then(() => true, () => false);
ok("and Ben sees it go", gone);

await browser.close();
console.log(failed ? `${failed} failed` : "aaf e2e passed");
process.exit(failed ? 1 : 0);

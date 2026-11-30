// Exports made in the app (Leo 2026-11-30, "do 1 and 3 do more native"; bridge core/NativeExport.h): the
// Togeda window's Export of a mix and of stems runs in the app and lands in the project's Bounced Files.
// daw-bridge-headless stands in for the app (a window origin, a songs folder, its test plug-ins), Chromium for
// its window (a stub message handler makes the page think it's in the app), offline as a project only on this
// Mac. A track with a tone through Test Gain (x0.5): the app's mix must hold the same samples as the page's own
// export of it (the page's path, forced), its stems go in a folder with Session info.txt, and Add the Mix to
// Project Audio reads it back from the app. Silent (muted Chromium).
//
// Usage (web built with `npx vite build`, daw-bridge-headless in build-bridge/; local-tests.sh runs it):
// node web/scripts/app-export-e2e.mjs   (BRIDGE_BIN another headless bridge; SHOTS=docs/guide/images for the guide's picture)
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { connect as wsConnect } from "../../bridge/tests/ws.mjs";

const ROOT = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const BIN = resolve(process.env.BRIDGE_BIN ?? join(ROOT, "build-bridge", "daw-bridge-headless"));
if (!existsSync(BIN)) throw new Error("needs daw-bridge-headless (BRIDGE_BIN or build-bridge/)");
const PAGE_PORT = 47977, BRIDGE_PORT = 47978, CODE = "575757";
const WINDOW = `http://127.0.0.1:${PAGE_PORT}`;
const API = "http://localhost:8081";
const RATE = 48000;

let failures = 0;
const ok = (cond, what, detail = "") => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${detail ? ` (${detail})` : ""}`); if (!cond) failures++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(f, ms = 30_000) {
  const t0 = Date.now();
  let v;
  while (Date.now() - t0 < ms && !(v = await f())) await sleep(200);
  return v;
}
// A WAV's data chunk and whether it has bext.
function chunks(b) {
  let at = 12, data = null, bext = false;
  while (at + 8 <= b.length) {
    const id = b.toString("latin1", at, at + 4), n = b.readUInt32LE(at + 4);
    if (id === "bext") bext = true;
    if (id === "data") data = b.subarray(at + 8, at + 8 + n);
    at += 8 + n + (n & 1);
  }
  return { data, bext };
}
const peak24 = (d) => { let p = 0; for (let i = 0; i + 3 <= d.length; i += 3) p = Math.max(p, Math.abs(d.readIntLE(i, 3) / 8388608)); return p; };

const dir = mkdtempSync(join(tmpdir(), "app-export-"));
const data = join(dir, "data"), songs = join(dir, "Music", "Togeda");
mkdirSync(data, { recursive: true });
mkdirSync(songs, { recursive: true });
// Two seconds of a 440 Hz tone at half scale, 16-bit stereo.
const tone = join(dir, "Tone.wav");
{
  const frames = 2 * RATE, b = Buffer.alloc(44 + frames * 4);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 4, 4); b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 4, 28);
  b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(frames * 4, 40);
  for (let i = 0; i < frames; i++) { const v = Math.round(16384 * Math.sin((2 * Math.PI * 440 * i) / RATE)); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
  writeFileSync(tone, b);
}

// The picture (fixtures/picture.mp4: 23.976 fps, 480×270, from 01:00:00:00), linked from outside the project's folder.
const cut = join(dir, "Cut.mp4");
copyFileSync(fileURLToPath(new URL("./fixtures/picture.mp4", import.meta.url)), cut);

const kids = [];
const run = (cmd, args, env = {}, cwd = ROOT) => {
  const p = spawn(cmd, args, { cwd, env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "pipe"] });
  let log = "";
  p.stdout.on("data", (d) => { log += d; });
  p.stderr.on("data", (d) => { log += d; });
  kids.push(p);
  return { p, log: () => log };
};
const bridge = run(BIN, [], {
  DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(BRIDGE_PORT), DAW_BRIDGE_CODE: CODE, DAW_BRIDGE_APP_ORIGIN: WINDOW,
  DAW_BRIDGE_SONGS: songs, DAW_BRIDGE_FORMATS: "test", DAW_BRIDGE_TEST_VIDEO: "1", // To Share's stand-in: the job as text
  DAW_BRIDGE_TEST_PICTURE: "1", // picture reading's stand-in: ffmpeg decodes instead of AVFoundation
  DAW_BRIDGE_TEST_PICKED: cut, // as if Add Video's file was picked in the app's own panel (rec 7)
});
run(join(ROOT, "web", "node_modules", ".bin", "vite"), ["preview", "--host", "127.0.0.1", "--port", String(PAGE_PORT), "--strictPort"], {}, join(ROOT, "web"));

let browser;
try {
  let pairing = null;
  for (let i = 0; i < 100 && !pairing; i++) {
    try {
      const ws = await wsConnect({ port: BRIDGE_PORT, data, origin: WINDOW });
      await ws.msg("hello");
      ws.send({ t: "pair", code: CODE, name: "Togeda" });
      const m = await ws.msg("paired");
      pairing = { id: m.id, token: m.token };
      ws.close();
    } catch { await sleep(150); }
  }
  if (!pairing) throw new Error(`the bridge didn't start:\n${bridge.log().slice(-1500)}`);
  await until(async () => (await fetch(WINDOW).catch(() => null))?.ok, 20_000);

  const project = randomUUID(), name = "Export Test";
  browser = await chromium.launch({ args: ["--mute-audio"] });
  const ctx = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
  await ctx.addInitScript(([pid, song, port, pair]) => {
    window.webkit = { messageHandlers: { togeda: { postMessage() {} } } }; // in the Togeda window
    delete window.showOpenFilePicker; delete window.showSaveFilePicker;
    window.__togedaBridgePort = port;
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("togeda.localProjects", JSON.stringify([{ id: pid, name: song, at: Date.now() }]));
    localStorage.setItem("daw.bridge", JSON.stringify(pair));
  }, [project, name, BRIDGE_PORT, pairing]);
  await ctx.route((u) => u.href.startsWith(API), (r) => r.abort("internetdisconnected"));
  await ctx.routeWebSocket((u) => /\/v1/.test(u.href) && u.port !== String(BRIDGE_PORT), (ws) => ws.close());
  const A = await ctx.newPage();
  A.on("pageerror", (e) => { failures++; console.log("page error:", e.message); });
  if (process.env.DEBUG) A.on("console", (m) => console.log("page:", m.text()));
  await A.goto(`${WINDOW}/p/${project}?dev_user=anna`);
  await A.waitForFunction(() => window.__arrange?.model?.masterId?.(), null, { timeout: 30_000 });
  const folder = join(songs, name);
  ok(await until(() => existsSync(join(folder, `${name}.togeda`)), 30_000), "the window keeps the project in its folder");

  // The tone on a track through Test Gain at x0.5, its file copied into Audio Files.
  await A.setInputFiles("#file", [tone]);
  await A.waitForFunction(() => __arrange.model.clips().length === 1, null, { timeout: 30_000 });
  ok(await until(() => existsSync(join(folder, "Audio Files")) && readdirSync(join(folder, "Audio Files")).some((f) => f.endsWith(".wav")), 30_000),
    "the tone is in the folder's Audio Files");
  await A.evaluate(() => {
    const t = __arrange.model.clips()[0].span.t;
    __arrange.model.addFx(t, { key: "g", plugin: "Test:Bridge:Gain:1", name: "Test Gain", vendor: "Togeda", format: "test" });
    __arrange.model.setFxParam(t, "g", "gain", 0.25);
  });
  ok(await until(() => A.evaluate(() => __arrange.bridge?.state === "ready" && __arrange.bridge.can.has("exportRun")), 30_000), "the app makes exports");

  const exportMix = async (page) => {
    await A.click("#export");
    await A.click('#export-dialog [data-group="kind"] [data-v="mix"]');
    if (!page) await A.evaluate(() => { delete window.__pageExport; });
    else await A.evaluate(() => { window.__pageExport = true; });
    const dl = page ? A.waitForEvent("download", { timeout: 60_000 }) : null;
    await A.click('#export-dialog [data-act="go"]');
    const done = await A.waitForSelector('#export-dialog [data-act="float"], #export-dialog .ok', { timeout: 60_000 });
    if (await done.getAttribute("data-act")) await done.click();
    const last = await A.evaluate(() => window.__lastExport);
    const bytes = page ? readFileSync(await (await dl).path()) : null;
    return { last, bytes, inApp: !!(await A.$("#export-dialog [data-in-app]")) };
  };

  // ---------- The mix, made in the app ----------
  const app = await exportMix(false);
  ok(app.inApp && app.last?.inApp, "the window's Export runs in the app", JSON.stringify(app.last?.inApp ?? app.last));
  const bounced = join(folder, "Bounced Files");
  const mixName = app.last?.files?.[0]?.name;
  ok(!!mixName && existsSync(join(bounced, mixName)), "the mix is in the project's Bounced Files", mixName);
  const appWav = mixName ? chunks(readFileSync(join(bounced, mixName))) : { data: null };
  ok(appWav.bext && Math.abs(peak24(appWav.data) - 0.25) < 0.01, "stamped, with the plug-in printed (half the tone)", appWav.data ? peak24(appWav.data).toFixed(3) : "");
  ok(/Saved .* in Bounced Files/.test(await A.textContent("#export-dialog [data-in-app]")) && !!(await A.$('#export-dialog [data-act="reveal"]')),
    "the window says where it is, with Show in Finder");
  // The guide's picture of it (docs/guide/09-export.md): SHOTS=<dir>.
  if (process.env.SHOTS) await A.locator("#export-dialog").screenshot({ path: join(process.env.SHOTS, "export-in-app.png") });
  await A.click('#export-dialog [data-act="add-mix"]');
  ok(await until(() => A.evaluate(() => /Added the mix/.test(document.querySelector("#export-dialog")?.textContent ?? "")), 20_000),
    "Add Mix to Project Audio reads it back from the app");
  await A.click('#export-dialog [data-act="close"]');

  // ---------- The same mix, made by the page: the same samples ----------
  const page = await exportMix(true);
  const pageWav = chunks(page.bytes);
  ok(!page.inApp && !!pageWav.data, "the page's own export, for comparison");
  ok(!!appWav.data && !!pageWav.data && Buffer.compare(appWav.data, pageWav.data) === 0, "the app's mix holds the page's samples, every one",
    `${appWav.data?.length} vs ${pageWav.data?.length} bytes`);
  await A.click('#export-dialog [data-act="close"]');
  await A.evaluate(() => { delete window.__pageExport; });

  // ---------- Stems: their own folder, Session info.txt beside them ----------
  await A.click("#export");
  await A.click('#export-dialog [data-group="kind"] [data-v="stems"]');
  await A.click('#export-dialog [data-act="go"]');
  const sd = await A.waitForSelector('#export-dialog [data-act="float"], #export-dialog .ok', { timeout: 60_000 });
  if (await sd.getAttribute("data-act")) await sd.click();
  const stems = await A.evaluate(() => window.__lastExport);
  const stemDir = stems?.inApp?.folder ? join(bounced, stems.inApp.folder) : "";
  ok(!!stemDir && existsSync(stemDir) && stems.files.every((f) => existsSync(join(stemDir, f.name))), "stems go into a folder in Bounced Files",
    stems?.inApp?.folder);
  ok(await until(() => existsSync(join(stemDir, "Session info.txt")), 10_000), "with Session info.txt");
  await A.click('#export-dialog [data-act="close"]');

  // ---------- Commit Track, Consolidate, Render with Plug-in: made in the app (rec 4), the page's samples ----------
  const tools = await A.evaluate(async () => {
    const a = __arrange, m = a.model, b = a.bridge, calls = [];
    const run0 = b.exportRun.bind(b);
    b.exportRun = (body, ...rest) => { calls.push(body.t ?? `exportRun ${body.to ?? ""}`.trim()); return run0(body, ...rest); };
    const pcm = async (hash) => { await a.media.ensure(hash); return a.media.pcm(hash); };
    const diff = (x, y) => {
      if (!x || !y || x.length !== y.length) return `channels ${x?.length} vs ${y?.length}`;
      let d = 0;
      for (let c = 0; c < x.length; c++) {
        if (x[c].length !== y[c].length) return `frames ${x[c].length} vs ${y[c].length}`;
        for (let i = 0; i < x[c].length; i++) d = Math.max(d, Math.abs(x[c][i] - y[c][i]));
      }
      return d;
    };
    const tone = m.clips().find((c) => !c.lane), t = tone.span.t;
    const both = async (f) => {
      console.log("tools: app");
      delete window.__pageExport;
      calls.length = 0;
      const app = await f();
      const appCalls = [...calls];
      a.undo.undo();
      console.log("tools: page");
      window.__pageExport = true;
      const page = await f();
      a.undo.undo();
      delete window.__pageExport;
      return { calls: appCalls, pageCalls: [...calls].slice(appCalls.length), diff: diff(await pcm(app.blob), await pcm(page.blob)), frames: app.frames };
    };
    const commit = await both(async () => {
      const id = await a.tools.commit(t);
      const c = m.clips().find((x) => x.span.t === id);
      return { blob: c.blob, frames: a.media.get(c.blob)?.frames };
    });
    const consolidated = await both(async () => {
      const [id] = await a.tools.consolidate([t], tone.span.s, tone.span.s + m.lengthTicks(tone));
      return { blob: m.clips().find((x) => x.id === id).blob };
    });
    const processed = await both(async () => {
      await a.tools.process([tone.id], { id: "Test:Bridge:Gain:1", name: "Test Gain" }, { gain: 0.25 });
      return { blob: m.clips().find((x) => x.id === tone.id).blob };
    });
    b.exportRun = run0;
    return { commit, consolidated, processed };
  });
  for (const [what, r] of [["Commit Track", tools.commit], ["Consolidate", tools.consolidated], ["Render with Plug-in", tools.processed]]) {
    ok(r.calls.length === 1 && r.pageCalls.length === 0, `${what} is made in the app`, `${r.calls} / page ${r.pageCalls}`);
    ok(r.diff === 0, `${what}: the app's file holds the page's samples, every one`, String(r.diff));
  }
  const audioFiles = readdirSync(join(folder, "Audio Files"));
  ok(["Tone Committed.wav", "Tone Consolidated.wav", "Tone Test Gain.wav"].every((n) => audioFiles.includes(n)),
    "they go into Audio Files under their own names", audioFiles.join(", "));

  // ---------- Straight to disk (rec 5): what the page still makes goes into Bounced Files, no download ----------
  {
    let downloaded = false;
    const onDl = () => { downloaded = true; };
    A.on("download", onDl);
    await A.click("#export");
    await A.click('#export-dialog [data-group="kind"] [data-v="aaf"]');
    await A.click('#export-dialog [data-act="go"]');
    const line = await A.waitForSelector("#export-dialog [data-saved]", { timeout: 60_000 }).catch(() => null);
    const text = line ? await line.textContent() : `${await A.textContent("#export-dialog").catch(() => "")} | downloaded ${downloaded} | ${
      await A.evaluate(() => [__arrange.bridge.state, [...__arrange.bridge.can].join(","), __arrange.bridge.projectId].join(" "))}`;
    const aaf = /Saved (.*\.aaf) in Bounced Files/.exec(text ?? "")?.[1];
    ok(!!aaf && existsSync(join(folder, "Bounced Files", aaf)) && !downloaded, "an AAF goes straight into Bounced Files", text ?? "");
    ok(!!(await A.$('#export-dialog [data-saved] [data-act="reveal"]')), "with Show in Finder");
    A.off("download", onDl);
    await A.click('#export-dialog [data-act="close"]');
  }

  // ---------- To Share: made by the app from a linked picture ----------
  // The picture as Add Video links it from outside the project's folder, picked in the app's own panel (rec 7; a
  // picture in the folder's Picture works the same: bridge/tests/native-export-e2e.mjs). The headless app's
  // stand-in writes the job it was given.
  ok(!existsSync(join(folder, "Picture", "Cut.mp4")), "the picture isn't in the project's folder");
  await A.evaluate(() => {
    const b = __arrange.bridge, run0 = b.exportRun.bind(b);
    window.__reads = [];
    b.exportRun = (body, ...rest) => { if (body.t === "pictureRead") window.__reads.push(body.read); return run0(body, ...rest); };
  });
  const [fc] = await Promise.all([A.waitForEvent("filechooser"), A.click("#add-video")]);
  await fc.setFiles(cut);
  await A.waitForFunction(() => !!__arrange.model.video() && __arrange.pic.state === "linked", null, { timeout: 20_000 });

  // ---------- The picture read by the app (rec 6): cut marks, fingerprints, the guide track ----------
  // The headless app's stand-in decodes with ffmpeg (the Mac's is AVFoundation, mac/ReadPicture.mm).
  const found = await A.waitForFunction(() => __arrange.model.videoCuts().length > 0 && __arrange.pic.cutsDone === null, null, { timeout: 30_000 }).catch(() => null);
  if (!found) console.log("cuts not found", await A.evaluate(() => JSON.stringify({ reads: window.__reads, cutsDone: __arrange.pic.cutsDone,
    cuts: __arrange.model.videoCuts(), can: [...__arrange.bridge.can], appRead: !!__arrange.pic.appRead, source: __arrange.pic.source,
    linked: __arrange.pic.linked, id: __arrange.model.video()?.id, cutsFor: [...__arrange.pic.cutsFor] })));
  const read = await A.evaluate(async () => {
    const a = __arrange, p = a.pic, m = a.model, v = m.video();
    const app = { reads: [...window.__reads], cuts: [...m.videoCuts()], prints: p.prints.get(v.id) };
    const guide = await p.readSound();
    const guideReads = window.__reads.slice(app.reads.length);
    // The page's own reading of the same file, to compare.
    window.__pageExport = true;
    p.cutsFor.delete(v.id);
    m.setVideoCuts(v.id, []);
    p.findCuts(true);
    const t0 = Date.now();
    while ((p.cutsDone !== null || !m.videoCuts().length) && Date.now() - t0 < 30_000) await new Promise((r) => setTimeout(r, 100));
    delete window.__pageExport;
    const page = { cuts: [...m.videoCuts()], prints: p.prints.get(v.id) };
    let d = 0;
    const n = Math.min(app.prints?.data.length ?? 0, page.prints?.data.length ?? 0);
    for (let i = 0; i < n; i++) d += Math.abs(app.prints.data[i] - page.prints.data[i]);
    const fps = m.videoRate().fps, fr = (c) => c.map((t) => Math.round(t * fps));
    return { reads: app.reads, guideReads, guide: guide === null ? null : String(guide), app: fr(app.cuts), page: fr(page.cuts),
      frames: [app.prints?.at.length, page.prints?.at.length], at: [app.prints?.at[10], page.prints?.at[10]], meanDiff: n ? d / n : -1 };
  });
  ok(read.reads.includes("cuts") && read.app.length > 0, "the cut marks are read by the app", JSON.stringify(read.reads));
  ok(read.app.length === read.page.length && read.app.every((f, i) => Math.abs(f - read.page[i]) <= 1), "the same cuts as the page's, to the frame",
    `${JSON.stringify(read.app)} vs ${JSON.stringify(read.page)}`);
  ok(read.frames[0] === read.frames[1] && Math.abs(read.at[0] - read.at[1]) < 1e-3 && read.meanDiff >= 0 && read.meanDiff < 3,
    "and every frame's fingerprint, as the page's", JSON.stringify({ frames: read.frames, at: read.at, meanDiff: read.meanDiff }));
  ok(read.guideReads.includes("sound") && read.guide === null, "the guide track is asked of the app (this picture has no sound)", JSON.stringify(read));
  await A.evaluate(() => {
    const m = __arrange.model, at = m.videoAt(), t = (s) => m.framesToTicks(Math.round((at + s) * m.rate()));
    __arrange.act.setLoop(t(1), t(3));
  });
  await A.click("#export");
  await A.click('#export-dialog [data-group="kind"] [data-v="video"]');
  await A.click('#export-dialog [data-group="for"] [data-v="share"]');
  await A.click('#export-dialog [data-group="range"] [data-v="loop"]').catch(() => {});
  // Chromium here has no AAC encoder: To Share is open only because the app makes it.
  ok(await until(() => A.evaluate(() => !document.querySelector('#export-dialog [data-act="go"]')?.disabled), 15_000), "To Share is offered (the app encodes it)");
  await A.click('#export-dialog [data-act="go"]');
  await A.waitForSelector("#export-dialog [data-in-app]", { timeout: 60_000 });
  const share = await A.evaluate(() => window.__lastExport);
  const mp4 = share?.inApp?.video?.name ? join(bounced, share.inApp.video.name) : "";
  const job = mp4 && existsSync(mp4) ? readFileSync(mp4, "utf8") : "";
  ok(/\.mp4$/.test(mp4) && /Saved .*\.mp4 in Bounced Files/.test(await A.textContent("#export-dialog [data-in-app]")), "the .mp4 is in Bounced Files, and the window says so", mp4);
  ok(/^first=24 count=47 fps=23\.9760 w=480 h=270 .*burn=1 tc=01:00:01:00 /.test(job), "the loop's whole frames, at the picture's size, the timecode burnt in", job.trim());
  ok(Number(/wav=(\d+)/.exec(job)?.[1] ?? 0) > 47 / (24000 / 1001) * RATE * 8, "with the mix for it", /wav=\d+/.exec(job)?.[0]);
} catch (e) {
  ok(false, "ran to the end", e?.stack ?? String(e));
} finally {
  await browser?.close().catch(() => {});
  for (const p of kids) p.kill();
  rmSync(dir, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

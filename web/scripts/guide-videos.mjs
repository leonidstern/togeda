// Records the user guide's motion videos (docs/guide/videos) on the local
// stack: short silent loops at 2x, cropped to what they show, with a drawn
// pointer and a 1 px ring on each click (headless Chromium draws none).
// Re-record a clip whenever a PR changes what it shows:
//
//   together  Arrangement View, two people: clips, named cursors (README, Working together)
//   comment   C, a range comment with an @name, pins (Working together › Comments)
//   review    Share › Review, the reviewer's phone page, the Reviewers tab (› Sending for review)
//   history   Version History panel, Restore (› Version history)
//   picture   picture track, picture window, timecode counter (Working to picture)
//   spot      Spot Clip… sheet, Option+P (Working to picture › Spot)
//   aaf       AAF import report, the imported tracks (Working to picture › AAF)
//   deliver   Export dialog, Video for the editor (Export)
//   stamps    time-stamped WAVs landing at their timecode, the toast (Working to picture › Start timecode)
//   cut       the picture's cut list, Add New Cut… (Working to picture › Cuts of the picture)
//   loudness  Export Video with a loudness target, Turn Down and Export Again (Export › Video)
//   comping   take lanes, Copy to Main (Shift+Option+Up), Used tags (Arrangement View › Takes)
//
// Keys pressed show as a small keycap next to the pointer.
//
// Usage: node web/scripts/guide-videos.mjs http://localhost:4173/ [clip ...]
// Needs the api on :8081 and the relay on :8080; review also needs the media
// edge and media-jobs with MEDIA_TOKEN_SECRET (docs/dev/setup.md), and ffmpeg.
// OUT_DIR puts the files elsewhere.

import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { transformWithEsbuild } from "vite";
import { buildAaf } from "./aaf-fixtures.mjs";

const APP = process.argv[2] ?? "http://localhost:4173/";
const ONLY = process.argv.slice(3);
const OUT = process.env.OUT_DIR ?? fileURLToPath(new URL("../../docs/guide/videos/", import.meta.url));
const API = process.env.API_URL ?? "http://localhost:8081";
const FONT = fileURLToPath(new URL("../public/fonts/Inter-Medium.ttf", import.meta.url));
const PROTOCOL = readFileSync(new URL("../src/protocol.ts", import.meta.url), "utf8").match(/PROTOCOL = (\d+)/)[1];
const api = (user, path, method = "GET", body) => fetch(`${API}${path}`, {
  method, headers: { "X-Dev-User": user, "X-Daw": PROTOCOL, "Content-Type": "application/json" }, body: body && JSON.stringify(body),
}).then((r) => r.json().catch(() => ({})));
const tmp = mkdtempSync(join(tmpdir(), "guide-videos-"));
mkdirSync(OUT, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// The screencast sends frames at device pixels only with the scale forced on the whole browser.
const browser = await chromium.launch({
  args: ["--force-device-scale-factor=2", "--autoplay-policy=no-user-gesture-required", "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"],
});
async function open(user, project, { url, size = { width: 1440, height: 860 } } = {}) {
  const ctx = await browser.newContext({ viewport: size, deviceScaleFactor: 2, acceptDownloads: true });
  await ctx.addInitScript(() => { delete window.showOpenFilePicker; });
  // The guide is written for the Mac: its key names in the videos too.
  await ctx.addInitScript(() => Object.defineProperty(Navigator.prototype, "platform", { get: () => "MacIntel" }));
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log(user, "error", e.message));
  await page.goto(url ?? `${APP}arrange.html?project=${project}&dev_user=${user}`);
  if (!url) await page.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  return page;
}

// ---------- Pointer and recording ----------

/** A plain arrow that follows the mouse (a fingertip on a phone), and a 1 px accent ring that grows and fades on each press. */
const pointer = (page, touch = false) => page.evaluate((touch) => {
  if (document.querySelector("#guide-pointer")) return;
  const p = document.createElement("div");
  p.id = "guide-pointer";
  p.innerHTML = touch ? '<div style="width:22px;height:22px;border-radius:50%;background:rgba(255,255,255,.35);border:1px solid rgba(255,255,255,.7);transform:translate(-7px,-9px)"></div>' : '<svg width="22" height="22" viewBox="0 0 22 22"><path d="M4 2 L4 18 L8.2 14.2 L11 20.5 L13.6 19.4 L10.9 13.2 L16.5 13.2 Z" fill="#fff" stroke="#111" stroke-width="1.2" stroke-linejoin="round"/></svg>';
  Object.assign(p.style, { position: "fixed", left: "-40px", top: "-40px", zIndex: 2147483647, pointerEvents: "none", transform: "translate(-4px,-2px)", filter: "drop-shadow(0 1px 1.5px rgba(0,0,0,.45))" });
  document.documentElement.appendChild(p);
  addEventListener("pointermove", (e) => { p.style.left = `${e.clientX}px`; p.style.top = `${e.clientY}px`; }, true);
  addEventListener("pointerdown", (e) => {
    const r = document.createElement("div");
    Object.assign(r.style, { position: "fixed", left: `${e.clientX - 9}px`, top: `${e.clientY - 9}px`, width: "18px", height: "18px", borderRadius: "50%", border: "1px solid #0a84ff", zIndex: 2147483646, pointerEvents: "none", transition: "transform .35s ease-out, opacity .35s ease-out" });
    document.documentElement.appendChild(r);
    requestAnimationFrame(() => { r.style.transform = "scale(1.8)"; r.style.opacity = "0"; });
    setTimeout(() => r.remove(), 400);
  }, true);
}, touch);

/** Presses a key and shows it as a keycap by the pointer for a moment (`label` in Mac notation). */
async function key(page, keys, label) {
  await page.evaluate(([label, at]) => {
    const k = document.createElement("div");
    k.textContent = label;
    Object.assign(k.style, { position: "fixed", left: `${at.x + 18}px`, top: `${at.y + 20}px`, zIndex: 2147483647, pointerEvents: "none",
      font: "500 13px/1 Inter, system-ui, sans-serif", color: "#e5e5e7", background: "#2c2c2e", border: "1px solid #48484a", borderRadius: "2px",
      padding: "5px 7px", boxShadow: "0 1px 3px rgba(0,0,0,.5)", transition: "opacity .25s" });
    document.documentElement.appendChild(k);
    setTimeout(() => { k.style.opacity = "0"; }, 1100);
    setTimeout(() => k.remove(), 1400);
  }, [label, cur.get(page) ?? { x: 700, y: 400 }]);
  await sleep(250);
  await page.keyboard.press(keys);
}

/** Chromium's screencast: a PNG on every repaint with its time (the wall clock, in seconds). Returns stop() -> the frames. */
async function record(page) {
  const dir = mkdtempSync(join(tmp, "f-"));
  const cdp = await page.context().newCDPSession(page);
  const frames = [];
  cdp.on("Page.screencastFrame", ({ data, metadata, sessionId }) => {
    const f = join(dir, `${String(frames.length).padStart(5, "0")}.png`);
    writeFileSync(f, Buffer.from(data, "base64"));
    frames.push({ f, t: metadata.timestamp });
    cdp.send("Page.screencastFrameAck", { sessionId }).catch(() => {});
  });
  await cdp.send("Page.startScreencast", { format: "png", everyNthFrame: 1 });
  // A first frame even when nothing moves.
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => { document.documentElement.style.outline = "0 solid transparent"; requestAnimationFrame(r); })));
  return async () => {
    frames.end = Date.now() / 1000; // a page that stopped changing sends no more frames: its last one lasts to here
    await page.waitForTimeout(150);
    await cdp.send("Page.stopScreencast");
    await cdp.detach();
    return frames;
  };
}

/** The frames from t0 to t1 (seconds, the screencast's clock) as an ffmpeg concat list. */
function list(frames, t0, t1) {
  const keep = frames.filter((x) => x.t < t1);
  const lines = keep.map((x, i) => `file '${x.f}'\nduration ${Math.max(0.001, (keep[i + 1]?.t ?? t1) - Math.max(t0, x.t)).toFixed(4)}`);
  const f = join(tmp, `${randomUUID()}.txt`);
  writeFileSync(f, `${lines.join("\n")}\nfile '${keep.at(-1).f}'\n`);
  return f;
}

/**
 * Crops each recording (CSS px boxes, doubled for the 2x frames), puts several side by side with a
 * name bar over each, fits the column (1760 px = 880 CSS px at 2x), loops the end into the start,
 * and saves <name>.mp4 with a <name>.jpg poster from `poster` seconds in.
 */
function encode(name, inputs, { poster = 2, fade = 0.4, width = 1760, crf = 26 } = {}) {
  const t0 = Math.max(...inputs.map((i) => i.frames[0].t)), t1 = Math.min(...inputs.map((i) => i.frames.end));
  const dur = t1 - t0, H = Math.max(...inputs.map((i) => i.crop.h)) * 2, bar = inputs.length > 1 ? 52 : 0;
  const args = ["-y", "-loglevel", "error"];
  const chains = inputs.map((inp, k) => {
    args.push("-f", "concat", "-safe", "0", "-i", list(inp.frames, t0, t1));
    const { x, y, w, h } = inp.crop;
    let c = `[${k}]fps=30,crop=${w * 2}:${h * 2}:${x * 2}:${y * 2},pad=${w * 2}:${H + bar}:0:${bar}:color=0x1c1c1e`;
    if (bar) c += `,drawtext=fontfile=${FONT}:text='${inp.label}':x=24:y=16:fontsize=24:fontcolor=0xa1a1a6`;
    return `${c}[v${k}]`;
  });
  const stack = inputs.length > 1 ? `${inputs.map((_, k) => `[v${k}]`).join("")}hstack=inputs=${inputs.length},drawbox=x=${inputs[0].crop.w * 2}:y=0:w=2:h=ih:color=0x000000:t=fill` : "[v0]null";
  // The last `fade` seconds dissolve into the first ones: the file starts `fade` in, so the loop has no seam.
  const loop = `split[a][b];[a]trim=start=${fade},setpts=PTS-STARTPTS[m];[b]trim=end=${fade},setpts=PTS-STARTPTS[h];[m][h]xfade=transition=fade:duration=${fade}:offset=${(dur - 2 * fade).toFixed(3)}`;
  const graph = `${chains.join(";")};${stack},scale='min(${width},iw)':-2:flags=lanczos,format=yuv420p,${loop}[out]`;
  const mp4 = join(OUT, `${name}.mp4`);
  execFileSync("ffmpeg", [...args, "-filter_complex", graph, "-map", "[out]", "-r", "30", "-c:v", "libx264", "-preset", "slow", "-crf", String(crf), "-tune", "animation",
    "-profile:v", "high", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-an", mp4]);
  execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-ss", String(Math.min(poster, dur - 1)), "-i", mp4, "-frames:v", "1", "-q:v", "6", join(OUT, `${name}.jpg`)]);
  const kb = Math.round(readFileSync(mp4).length / 1024);
  console.log(`${name}: ${(dur - fade).toFixed(1)} s, ${kb} KB`);
}

// ---------- Moving like a person ----------

let cur = new WeakMap();
const ease = (k) => (k < 0.5 ? 2 * k * k : 1 - (-2 * k + 2) ** 2 / 2);
/** Moves the mouse to (x, y) over `ms`, timed by the clock, so a clip lasts the same on any machine. */
async function glide(page, to, ms = 700) {
  const from = cur.get(page) ?? to;
  const t0 = Date.now();
  for (;;) {
    const k = Math.min(1, (Date.now() - t0) / ms), e = ease(k);
    await page.mouse.move(from.x + (to.x - from.x) * e, from.y + (to.y - from.y) * e);
    if (k === 1) break;
    await sleep(10);
  }
  cur.set(page, to);
}
const center = async (page, sel) => {
  const b = await page.locator(sel).first().boundingBox();
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
};
async function tap(page, sel, ms = 600) {
  await glide(page, await center(page, sel), ms);
  await sleep(120);
  await page.mouse.down(); await sleep(60); await page.mouse.up();
}
const park = (page, at) => page.mouse.move(at.x, at.y).then(() => cur.set(page, at));
const type = (page, text) => page.keyboard.type(text, { delay: 45 });

/** Where a clip on a track is on screen: dx along its length, the name bar's height (where it moves). */
const clipAt = (page, track, dx = 0, n = 0) => page.evaluate(([track, dx, n]) => {
  const { model, st } = __arrange;
  const t = model.tracks().find((x) => x.name === track);
  const c = model.clips().filter((x) => x.span.t === t.id && !x.lane).sort((a, b) => a.span.s - b.span.s)[n];
  const row = __arrange.rows().find((r) => r.trackId === t.id);
  const cv = document.querySelector("#canvas").getBoundingClientRect();
  const len = model.lengthTicks(c);
  return { x: cv.left + (c.span.s + len * dx - st.scrollTick) * st.pxPerTick, y: cv.top + __arrange.rulerH + row.y - st.scrollY + 7, mid: cv.top + __arrange.rulerH + row.y - st.scrollY + row.h / 2,
    bar: model.ticksPerBar() * st.pxPerTick, id: c.id };
}, [track, dx, n]);
const box = async (page, sel) => {
  const b = await page.locator(sel).first().boundingBox();
  return { x: Math.round(b.x), y: Math.round(b.y), w: Math.round(b.width), h: Math.round(b.height) };
};
/** The bottom of the last track's row (Main's row left out), in page px. */
const tracksEnd = (page) => page.evaluate(() => {
  const rs = __arrange.rows().filter((r) => r.kind === "track" && r.trackId !== __arrange.model.masterTrack()?.id);
  const cv = document.querySelector("#canvas").getBoundingClientRect(), last = rs.at(-1);
  return Math.round(cv.top + __arrange.rulerH + last.y + last.h - __arrange.st.scrollY);
});
/** Even sizes inside the window, for the encoder. */
const fit = (b, size = { width: 1440, height: 860 }) => {
  const x = Math.max(0, Math.round(b.x)), y = Math.max(0, Math.round(b.y));
  const w = Math.min(size.width - x, Math.round(b.w)) & ~1, h = Math.min(size.height - y, Math.round(b.h)) & ~1;
  return { x, y, w, h };
};

// ---------- Projects ----------

/** Anna's "Night Drive" demo song with Ben (editor) in it, both pages open, no Detail View. */
const music = once(async () => {
  const project = randomUUID();
  const A = await open("anna", project);
  await A.evaluate(() => { try { localStorage.clear(); } catch { /* fine */ } });
  await A.click("#demo");
  await A.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
  await api("ben", "/v1/projects");
  await api("anna", `/v1/projects/${project}`, "PATCH", { name: "Night Drive" });
  await api("anna", `/v1/projects/${project}/members`, "POST", { email: "ben@dev.local", role: "editor" });
  await A.reload();
  await A.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  const B = await open("ben", project);
  await A.waitForFunction(() => document.querySelectorAll("#people .avatar").length >= 2, null, { timeout: 10000 });
  for (const p of [A, B]) {
    await p.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 6, null, { timeout: 30000 });
    await p.keyboard.press("Alt+D");
    await park(p, { x: 1400, y: 850 });
  }
  await A.evaluate(() => __arrange.collab().reloadInfo());
  return { project, A, B };
});

// The picture: the test fixture at 1080p H.264 (crisp in the picture window at 2x; Export Video copies it), 01:00:00:00, 23.976 fps.
const PICTURE = join(tmp, "Reel1_v3.mp4");
const picture = once(() => execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-i", fileURLToPath(new URL("./fixtures/picture-v13.mp4", import.meta.url)),
  "-vf", "scale=1920:1080:flags=neighbor", "-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "copy", "-timecode", "01:00:00:00", PICTURE]));

// The editor's next cut: the same shots, the middle one shorter (cuts at 2 s and 4 s).
const CUT = join(tmp, "Reel1_v4.mp4");
const cut = once(() => execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-i", fileURLToPath(new URL("./fixtures/picture-v13.mp4", import.meta.url)),
  "-filter_complex", "[0:v]trim=0:2,setpts=PTS-STARTPTS[a];[0:v]trim=3:7,setpts=PTS-STARTPTS[b];[a][b]concat=n=2:v=1,scale=1920:1080:flags=neighbor[v]",
  "-map", "[v]", "-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p", "-timecode", "01:00:00:00", CUT]));

/** A field recorder's WAV: a 48 kHz mono burst `sec` long, stamped at `at` seconds since midnight (as bwf-e2e.mjs). */
async function stamped(name, sec, at) {
  // Stamped with our own writer, as bwf-e2e.mjs does.
  const mod = new URL("./.guide-videos-bwf.mjs", import.meta.url);
  writeFileSync(mod, (await transformWithEsbuild(readFileSync(new URL("../src/arrange/bwf.ts", import.meta.url), "utf8"), "bwf.ts", { loader: "ts", format: "esm" })).code);
  const { bextChunk, withChunk } = await import(mod.href);
  rmSync(mod);
  const n = Math.round(sec * 48000), b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(96000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  let seed = at;
  for (let i = 0; i < n; i++) {
    seed = (seed * 16807) % 2147483647;
    const t = i / 48000, env = Math.max(0, Math.sin(t * 2 * Math.PI * 1.7)) ** 2;
    b.writeInt16LE(Math.round(((seed / 2147483647) * 2 - 1) * env * 12000), 44 + i * 2);
  }
  return { name, mimeType: "audio/wav", buffer: Buffer.from(Buffer.concat([withChunk(new Uint8Array(b.subarray(0, 44)), bextChunk({ at, rate: 48000, description: name, channels: 1, bits: 16 })), b.subarray(44)])) };
}

/** The editor's AAF: dialog, music and effects from 01:00:01:00, a second into the picture (as aaf-e2e.mjs). */
function editorAaf() {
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
  const speech = (t) => noise() * 0.6 * Math.max(0, Math.sin(t * 2 * Math.PI * 2.1)) ** 2 * (Math.sin(t * 1.3) > -0.6 ? 1 : 0.05);
  const chord = (hz) => (t) => 0.25 * (Math.sin(2 * Math.PI * hz * t) + Math.sin(2 * Math.PI * hz * 1.5 * t)) * (0.6 + 0.4 * Math.sin(t * 1.7));
  const door = (t) => noise() * Math.exp(-t * 9) * 0.9;
  return buildAaf({
    app: ["Adobe", "Premiere Pro"], name: "Reel 1 v3", rate: [24000, 1001], tc: { start: 3600 * 24 + 24, fps: 24, drop: false },
    sources: {
      dia: { name: "SC12_T3.wav", wav: pcm(9, speech) },
      musL: { name: "Score 1M2.L", wav: pcm(6, chord(220)) },
      musR: { name: "Score 1M2.R", wav: pcm(6, chord(277)) },
      door: { name: "Door slam", wav: pcm(1.5, door) },
    },
    tracks: [
      { name: "Dialog", items: [{ clip: "dia", start: 24, len: 60 }, { transition: 12, cut: 6 }, { clip: "dia", start: 120, len: 72 }, { transition: 12 }, { filler: 12 }] },
      { name: "Music", items: [{ filler: 24 }, { clip: ["musL", "musR"], start: 0, len: 96, gainDb: -4 }] },
      { name: "FX", items: [{ filler: 48 }, { clip: "door", start: 0, len: 24 }, { filler: 24 }, { clip: "door", start: 0, len: 24 }] },
    ],
    markers: [{ pos: 0, text: "Scene 12" }, { pos: 66, text: "Door" }],
  });
}
const importAaf = async (A) => {
  await A.setInputFiles("#file", { name: "Reel 1 v3.aaf", mimeType: "application/octet-stream", buffer: Buffer.from(editorAaf()) });
  await A.waitForSelector("#import-report", { timeout: 60000 });
};

/** Anna's film project "Reel 1": the picture, optionally the editor's AAF, the window zoomed to the reel. */
async function film({ aaf = true } = {}) {
  picture();
  const project = randomUUID();
  const A = await open("anna", project);
  await api("anna", `/v1/projects/${project}`, "PATCH", { name: "Reel 1" });
  const [fc] = await Promise.all([A.waitForEvent("filechooser"), A.click("#add-video")]);
  await fc.setFiles(PICTURE);
  await A.waitForFunction(() => !!__arrange.model.video() && __arrange.pic.state === "linked", null, { timeout: 20000 });
  await A.waitForFunction(() => __arrange.model.videoCuts().length > 0, null, { timeout: 30000 });
  if (aaf) {
    await importAaf(A);
    await A.click('#import-report [data-act="close"]');
    await A.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 5, null, { timeout: 30000 });
    // Headroom, so Export doesn't stop to warn about clipping.
    await A.evaluate(() => { const m = __arrange.model; for (const c of m.clips()) m.setClip(c.id, { gainDb: (c.gainDb ?? 0) - 6 }); });
  }
  await A.keyboard.press("Alt+D");
  await A.reload();
  await A.waitForFunction(() => window.__arrange?.status().text === "Saved", null, { timeout: 20000 });
  await A.waitForFunction(() => __arrange.pic.state === "linked" || !!document.querySelector("#picture-link"), null, { timeout: 20000 });
  if (await A.locator("#picture-link").count()) {
    const [fc2] = await Promise.all([A.waitForEvent("filechooser"), A.click("#picture-link")]);
    await fc2.setFiles(PICTURE);
    await A.waitForFunction(() => __arrange.pic.state === "linked", null, { timeout: 20000 });
  }
  if (aaf) await A.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 5, null, { timeout: 30000 });
  await A.evaluate(() => __arrange.command("fit"));
  await park(A, { x: 1400, y: 850 });
  await sleep(800);
  return { project, A };
}
const filmOnce = once(() => film());

function once(fn) { let p; return () => (p ??= fn()); }

// ---------- The clips ----------

const clips = {
  // Ben (left, with the pointer) moves the Bass clip a bar on and back; Anna (right) sees his named cursor and the move.
  async together() {
    const { A, B } = await music();
    await pointer(B);
    const s0 = await clipAt(B, "Bass"), grab = { x: s0.x + 70, y: s0.y };
    const rest = { x: grab.x + 70, y: grab.y + 190 };
    await park(B, rest);
    await sleep(500);
    const stopB = await record(B), stopA = await record(A);
    await sleep(700);
    await glide(B, grab, 900);
    await B.mouse.down();
    await glide(B, { x: grab.x + s0.bar, y: grab.y }, 800);
    await B.mouse.up();
    await sleep(1300);
    await B.mouse.down();
    await glide(B, grab, 800);
    await B.mouse.up();
    await glide(B, rest, 900);
    await sleep(700);
    const [fb, fa] = [await stopB(), await stopA()];
    const head = await box(A, "#headers"), cv = await box(A, "#canvas");
    const crop = fit({ x: head.x, y: cv.y - 46, w: 640, h: 400 });
    encode("together", [{ frames: fb, crop, label: "Ben" }, { frames: fa, crop, label: "Anna" }], { poster: 2.4 });
  },

  // Ben: C, drag across the Bass, a comment naming Anna, Comment. The pin lands on the ruler.
  async comment() {
    const { B } = await music();
    await pointer(B);
    const s = await clipAt(B, "Bass", 0.06), e = await clipAt(B, "Bass", 0.2);
    await park(B, { x: s.x + 160, y: s.mid + 200 });
    const stop = await record(B);
    await sleep(500);
    await key(B, "c", "C");
    await sleep(300);
    await glide(B, { x: s.x, y: s.mid });
    await B.mouse.down();
    await glide(B, { x: e.x, y: s.mid }, 700);
    await B.mouse.up();
    await B.waitForSelector("#draft-body");
    await tap(B, "#draft-body");
    await type(B, "Can we lose the bass here under the vocal? @an");
    await B.keyboard.press("Enter");
    await type(B, "what do you think?");
    await sleep(300);
    await tap(B, "[data-post]", 500);
    await sleep(1600);
    const frames = await stop();
    const head = await box(B, "#headers");
    encode("comment", [{ frames, crop: fit({ x: head.x, y: 40, w: 1440 - head.x, h: 500 }) }], { poster: 6 });
    await B.keyboard.press("Escape");
  },

  // Anna saves a version, Ben's edit goes in, then Version History › Restore brings the version back.
  async history() {
    const { A, B } = await music();
    await pointer(A);
    await A.click("#history-toggle");
    await A.click("[data-save-version]");
    await A.fill("#ask [name=answer]", "Before the new chorus");
    await sleep(350);
    await A.click("#ask [data-ok]");
    await A.waitForFunction(() => document.querySelector("#panel .version.named"), null, { timeout: 10000 });
    await A.click("#history-toggle");
    // Ben's edit: the Keys clip out.
    await B.evaluate(() => { const m = __arrange.model; m.softDelete([m.clips().find((c) => c.name === "Keys").id]); });
    await A.waitForFunction(() => !__arrange.model.clips().some((c) => c.name === "Keys"), null, { timeout: 10000 });
    await park(A, { x: 900, y: 600 });
    const stop = await record(A);
    await sleep(600);
    await key(A, "Alt+h", "⌥H");
    await A.waitForSelector("#panel .version.named [data-restore]");
    await sleep(500);
    await tap(A, "#panel .version.named [data-restore]", 900);
    await A.waitForSelector("#ask [data-ok]");
    await sleep(500);
    await tap(A, "#ask [data-ok]", 600);
    await sleep(600);
    await glide(A, { x: 900, y: 600 }, 800);
    await sleep(1500);
    const frames = await stop();
    const head = await box(A, "#headers");
    encode("history", [{ frames, crop: fit({ x: head.x, y: 40, w: 1440 - head.x, h: 520 }) }], { poster: 2.2 });
    await A.keyboard.press("Alt+h");
  },

  // Reel 1 plays: the picture window, the picture track's frames and the timecode counter move together.
  async picture() {
    const { A } = await filmOnce();
    await pointer(A);
    await A.evaluate(() => __arrange.locate(0));
    await park(A, { x: 700, y: 700 });
    const stop = await record(A);
    await sleep(500);
    await tap(A, "#play", 800);
    await sleep(4200);
    await tap(A, "#stop", 500);
    await A.evaluate(() => __arrange.locate(0));
    await glide(A, { x: 700, y: 700 }, 700);
    await sleep(500);
    const frames = await stop();
    const head = await box(A, "#headers");
    encode("picture", [{ frames, crop: fit({ x: head.x, y: 0, w: 1440 - head.x, h: (await tracksEnd(A)) + 2 }) }], { poster: 3, crf: 28 });
  },

  // Spot: the door slam selected, Option+P, a timecode typed, OK: it lands on that frame.
  async spot() {
    const { A } = await filmOnce();
    await pointer(A);
    await A.keyboard.press("Alt+v").catch(() => {});
    const door = await clipAt(A, "FX", 0.5, 0);
    const was = await A.evaluate((id) => __arrange.model.clips().find((c) => c.id === id).span, door.id);
    await park(A, { x: door.x + 120, y: door.mid + 160 });
    const stop = await record(A);
    await sleep(500);
    await glide(A, { x: door.x, y: door.mid }, 800);
    await A.mouse.down(); await sleep(60); await A.mouse.up();
    await sleep(400);
    await key(A, "Alt+p", "⌥P");
    await A.waitForSelector("#spot-start");
    await sleep(400);
    await tap(A, "#spot-start", 600);
    await A.keyboard.press("ControlOrMeta+a");
    await type(A, "01:00:02:12");
    await sleep(300);
    await tap(A, "#spot-ok", 600);
    await sleep(1400);
    await glide(A, { x: door.x + 120, y: door.mid + 160 }, 700);
    await sleep(400);
    const frames = await stop();
    const head = await box(A, "#headers");
    encode("spot", [{ frames, crop: fit({ x: head.x, y: 40, w: 1440 - head.x, h: (await tracksEnd(A)) + 2 - 40 }) }], { poster: 2.6 });
    await A.evaluate(([id, span]) => __arrange.model.setSpan(id, span), [door.id, was]);
    await A.keyboard.press("Alt+v").catch(() => {});
  },

  // The editor's AAF comes in: the report, Done, and dialog, music and effects line up under the picture.
  async aaf() {
    const { A } = await film({ aaf: false });
    await pointer(A);
    await A.keyboard.press("Alt+v").catch(() => {});
    await park(A, { x: 900, y: 650 });
    const stop = await record(A);
    await sleep(800);
    await importAaf(A);
    await sleep(1600);
    await tap(A, '#import-report [data-act="close"]', 900);
    await A.waitForFunction(() => __arrange.scene().clips.filter((c) => !c.pending && c.wave).length >= 5, null, { timeout: 30000 });
    await glide(A, { x: 900, y: 650 }, 700);
    await sleep(1600);
    const frames = await stop();
    const head = await box(A, "#headers");
    encode("aaf", [{ frames, crop: fit({ x: head.x, y: 40, w: 1440 - head.x, h: (await tracksEnd(A)) + 2 - 40 }) }], { poster: 2.4 });
  },

  // Export › Video for the editor: the picture as it is with the mix, made and saved.
  async deliver() {
    const { A } = await filmOnce();
    await pointer(A);
    await park(A, { x: 760, y: 700 });
    const stop = await record(A);
    await sleep(600);
    await key(A, "Meta+Alt+b", "⌘⌥B"); // Export…
    await A.waitForSelector("#export-dialog");
    await sleep(500);
    await tap(A, '#export-dialog [data-group="kind"] [data-v="video"]', 700);
    await A.waitForFunction(() => /H\.264|VP9/.test(document.querySelector("#export-dialog [data-video-file]")?.textContent ?? "") && !document.querySelector('#export-dialog [data-act="go"]').disabled, null, { timeout: 15000 });
    await sleep(700);
    const save = A.waitForEvent("download", { timeout: 60000 }).catch(() => null);
    await tap(A, '#export-dialog [data-act="go"]', 700);
    await save;
    await A.waitForFunction(() => /Saved/.test(document.querySelector("#export-dialog")?.textContent ?? ""), null, { timeout: 30000 })
      .catch(async (e) => { await A.screenshot({ path: join(OUT, "deliver-fail.png") }); throw e; });
    await sleep(1800);
    const frames = await stop();
    const d = await box(A, "#export-dialog");
    encode("deliver", [{ frames, crop: fit({ x: d.x - 24, y: d.y - 24, w: d.w + 48, h: d.h + 48 }) }], { poster: 4.6, crf: 30 });
    await A.click('#export-dialog [data-act="close"]');
  },

  // Production sound: two WAVs stamped by the recorder land at their timecode under the picture.
  async stamps() {
    const { A } = await filmOnce();
    await pointer(A);
    await A.keyboard.press("Alt+v").catch(() => {});
    await park(A, { x: 900, y: 650 });
    // 01:00:00:00 at 23.976 fps is 3603.6 s after midnight (its timecode runs 0.1% slow): these land at 01:00:01:12 and 01:00:03:00.
    const files = [await stamped("SC12_T3_Boom.wav", 2.5, 3605.1), await stamped("SC12_T3_Lav.wav", 2.5, 3606.6)];
    const stop = await record(A);
    await sleep(900);
    await A.setInputFiles("#file", files);
    await A.waitForFunction(() => __arrange.model.clips().filter((c) => /SC12_T3_/.test(c.name)).length === 2, null, { timeout: 30000 });
    await A.waitForFunction(() => __arrange.scene().clips.filter((c) => /SC12_T3_/.test(c.name) && !c.pending && c.wave).length === 2, null, { timeout: 30000 }).catch(() => {});
    await sleep(2600);
    const frames = await stop();
    const head = await box(A, "#headers");
    encode("stamps", [{ frames, crop: fit({ x: head.x, y: 40, w: 1440 - head.x, h: Math.min(820, (await tracksEnd(A)) + 2) - 40 }) }], { poster: 2.4 });
    await A.evaluate(() => { const m = __arrange.model; for (const t of m.tracks().filter((x) => /SC12_T3_/.test(x.name))) m.deleteTrack(t.id); });
    await A.keyboard.press("Alt+v").catch(() => {});
  },

  // A new cut from the editor: Add New Cut…, v4 plays with its own cut marks, v3 stays in the list.
  async cut() {
    cut();
    const { A } = await filmOnce();
    await pointer(A);
    await park(A, { x: 700, y: 650 });
    const stop = await record(A);
    await sleep(600);
    await tap(A, "#picture-version", 800);
    await A.locator("[role=menu]").first().waitFor();
    await sleep(500);
    const item = A.locator('[role=menuitem]:has-text("Add New Cut")');
    const at = await item.boundingBox();
    await glide(A, { x: at.x + 40, y: at.y + at.height / 2 }, 500);
    await sleep(150);
    const [fc] = await Promise.all([A.waitForEvent("filechooser"), item.click()]);
    await fc.setFiles(CUT);
    await A.waitForFunction(() => /v4/.test(__arrange.model.video()?.name ?? "") && __arrange.pic.state === "linked", null, { timeout: 20000 });
    await A.waitForFunction(() => __arrange.model.videoCuts().length > 0, null, { timeout: 30000 }).catch(() => {});
    await sleep(1000);
    await tap(A, "#picture-version", 700);
    await sleep(1600);
    await A.keyboard.press("Escape");
    await glide(A, { x: 700, y: 650 }, 600);
    await sleep(400);
    const frames = await stop();
    const head = await box(A, "#headers");
    encode("cut", [{ frames, crop: fit({ x: head.x, y: 40, w: 1440 - head.x, h: (await tracksEnd(A)) + 2 - 40 }) }], { poster: 4.5 });
  },

  // Export Video on the −24 LUFS target: the mix is louder, Turn Down and Export Again lands on it.
  async loudness() {
    const { A } = await filmOnce();
    await pointer(A);
    await A.evaluate(() => __arrange.command("export"));
    await A.waitForSelector("#export-dialog");
    await A.click('#export-dialog [data-group="kind"] [data-v="video"]');
    await A.waitForFunction(() => !document.querySelector('#export-dialog [data-act="go"]')?.disabled, null, { timeout: 15000 });
    const d0 = await box(A, "#export-dialog");
    await park(A, { x: d0.x + d0.w - 160, y: d0.y + d0.h - 120 });
    const stop = await record(A);
    await sleep(600);
    await tap(A, '#export-dialog [data-group="target"] [data-v="-24"]', 800);
    await sleep(400);
    await tap(A, '#export-dialog [data-act="go"]', 700);
    await A.waitForSelector('#export-dialog [data-act="target"]', { timeout: 60000 });
    await sleep(1400);
    await tap(A, '#export-dialog [data-act="target"]', 700);
    await A.waitForFunction(() => /Saved/.test(document.querySelector("#export-dialog")?.textContent ?? "") && !document.querySelector('#export-dialog [data-act="target"]'), null, { timeout: 60000 });
    await sleep(2000);
    const frames = await stop();
    const d = await box(A, "#export-dialog");
    encode("loudness", [{ frames, crop: fit({ x: d.x - 24, y: d.y - 24, w: d.w + 48, h: d.h + 48 }) }], { poster: 5, crf: 30 });
    await A.click('#export-dialog [data-act="close"]');
  },

  // Comping as in Pro Tools: the Vocals' takes shown, two bars of Take 3 selected, Shift+Option+Up.
  async comping() {
    const { A } = await music();
    await pointer(A);
    const vocals = await A.evaluate(() => __arrange.model.tracks().find((t) => t.name === "Vocals").id);
    await A.evaluate((id) => { __arrange.act.fold(id); }, vocals);
    await sleep(500);
    const lane = await A.evaluate((id) => {
      const { model: m, st } = __arrange, t = m.track(id), bar = m.ticksPerBar();
      const chorus = m.sections().find((s) => s.name === "Chorus");
      const r = __arrange.rows().filter((x) => x.kind === "lane" && x.trackId === id)[2];
      const cv = document.querySelector("#canvas").getBoundingClientRect();
      const x = (tick) => cv.left + (tick - st.scrollTick) * st.pxPerTick;
      return { y: cv.top + __arrange.rulerH + r.y - st.scrollY + r.h / 2, s: x(chorus.start + 2 * bar), e: x(chorus.start + 4 * bar) };
    }, vocals);
    await park(A, { x: lane.s - 60, y: lane.y + 140 });
    const stop = await record(A);
    await sleep(600);
    await glide(A, { x: lane.s, y: lane.y }, 800);
    await A.mouse.down();
    await glide(A, { x: lane.e, y: lane.y }, 800);
    await A.mouse.up();
    await sleep(500);
    await key(A, "Shift+Alt+ArrowUp", "⇧⌥↑");
    await sleep(1800);
    await glide(A, { x: lane.s - 60, y: lane.y + 140 }, 700);
    await sleep(400);
    const frames = await stop();
    const head = await box(A, "#headers"), rows = await A.evaluate((id) => {
      const rs = __arrange.rows().filter((x) => x.trackId === id), cv = document.querySelector("#canvas").getBoundingClientRect();
      return { top: cv.top + __arrange.rulerH + rs[0].y - __arrange.st.scrollY, bottom: cv.top + __arrange.rulerH + rs.at(-1).y + rs.at(-1).h - __arrange.st.scrollY };
    }, vocals);
    encode("comping", [{ frames, crop: fit({ x: head.x, y: 40, w: 1440 - head.x, h: Math.round(rows.bottom) + 8 - 40 }) }], { poster: 3.4 });
    await A.keyboard.press("Meta+z");
    await A.evaluate((id) => { __arrange.st.laneSel = null; __arrange.act.fold(id); }, vocals);
  },

  // Anna sends Reel 1 for review; Tom's phone plays it and comments; it lands in Anna's Reviewers tab.
  async review() {
    const { project, A } = await film();
    await A.evaluate(() => __arrange.picEdit.openShare());
    await A.waitForSelector("#share-copy", { timeout: 20000 });
    await A.click("#share-copy");
    await A.waitForFunction(() => !!__arrange.model.videoCopy(), null, { timeout: 180000 });
    await A.keyboard.press("Escape").catch(() => {});
    await A.click("#share");
    await A.click("[role=dialog] [data-group=share-tab] [data-pick=review]");
    await A.fill("[role=dialog] [name=reviewer-name-0]", "Tom");
    await A.fill("[role=dialog] [name=review-label]", "Temp Mix");
    await A.click("[role=dialog] [data-send]");
    await A.waitForSelector("[role=dialog] [data-review-sent]", { timeout: 180000 });
    await A.keyboard.press("Escape");
    const rv = (await api("anna", `/v1/projects/${project}/reviews`)).reviews[0];
    const phone = await open("tom", project, { url: `${APP}r/${rv.reviewers[0].token}`, size: { width: 390, height: 760 } });
    await phone.waitForSelector("#review-phone", { timeout: 30000 });
    await pointer(phone, true);
    await A.keyboard.press("Alt+v"); // the picture window away: Anna's side shows the ruler where the pin lands
    await A.click("#comments-toggle");
    await A.click("[data-cfilter]");
    await A.getByRole("option", { name: "Reviewers", exact: true }).click();
    await park(phone, { x: 300, y: 600 });
    await sleep(800);
    const stopP = await record(phone), stopA = await record(A);
    await sleep(600);
    await tap(phone, "#review-play", 700);
    await sleep(2200);
    await tap(phone, "#review-play", 400);
    await tap(phone, "#review-comment", 600);
    await phone.waitForSelector("#review-draft");
    await tap(phone, "#review-draft", 500);
    await type(phone, "The door slam is a frame late.");
    await tap(phone, "#review-send", 600);
    await phone.waitForFunction(() => document.querySelectorAll("[data-review-thread]").length >= 1, null, { timeout: 30000 });
    await A.evaluate(() => __arrange.collab().reloadReviews());
    await sleep(2200);
    const [fp, fa] = [await stopP(), await stopA()];
    const panel = await box(A, "#panel");
    const H = 620;
    encode("review", [
      { frames: fp, crop: fit({ x: 0, y: 0, w: 390, h: H }, { width: 390, height: 760 }), label: "Tom’s phone" },
      { frames: fa, crop: fit({ x: panel.x - 420, y: panel.y, w: panel.w + 420, h: H }), label: "Anna" },
    ], { poster: 7 });
  },
};

for (const name of ONLY.length ? ONLY : Object.keys(clips)) {
  if (!clips[name]) throw new Error(`no clip ${name}: ${Object.keys(clips).join(", ")}`);
  await clips[name]();
}
await browser.close();
rmSync(tmp, { recursive: true, force: true });
console.log("saved to", OUT);

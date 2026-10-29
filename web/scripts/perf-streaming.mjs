// Streaming from disk with many tracks: N different 3-minute stereo files,
// one track each, imported through the Import button into a profile on disk
// (so they stream from the browser's storage), PLAY_S of Play from the start,
// then four jumps while playing. Reports, for each N: the frames the engine
// missed while playing (its disk-miss counter, summed over tracks), the
// dropout lines the app shows (disk and output), Chrome's underruns, the
// silence per track after a jump (the 600 ms the app doesn't count
// included), import time, and whether the engine switched itself to Safe.
// The files are made once with ffmpeg in ~/.cache/togeda-tests/perf-audio
// (34 MB each, 4.4 GB for 128); each run's browser profile (about 100 MB a
// file) is deleted after it. PERF_JSON=<file> adds the numbers to that file.
// Usage: RELAY_BIN=... [N=64,128] [PLAY_S=20] [RELAY_PORT=8106] [CHROME=1] \
//        node web/scripts/perf-streaming.mjs http://localhost:4173/

import { execFile, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { chromium } from "playwright";
import { metric, q, record } from "./perf-lib.mjs";

const APP = process.argv[2];
if (!APP || !process.env.RELAY_BIN) throw new Error("usage: RELAY_BIN=... perf-streaming.mjs <app url>");
const NS = (process.env.N ?? "64,128").split(",").map(Number);
const PLAY_S = Number(process.env.PLAY_S ?? 20);
const PORT = process.env.RELAY_PORT ?? "8106";
const AUDIO = process.env.PERF_AUDIO ?? join(process.env.XDG_CACHE_HOME ?? join(homedir(), ".cache"), "togeda-tests", "perf-audio");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- the files: a tone (its own pitch) under pink noise (its own seed), 48 kHz 16-bit stereo ----
mkdirSync(AUDIO, { recursive: true });
const name = (i) => join(AUDIO, `Stem ${String(i).padStart(3, "0")}.wav`);
const missing = Array.from({ length: Math.max(...NS) }, (_, k) => k + 1).filter((i) => !existsSync(name(i)));
if (missing.length) {
  console.log(`making ${missing.length} 3-minute files in ${AUDIO}`);
  const run = promisify(execFile);
  const make = async (i) => {
    const tmp = `${name(i)}.part.wav`;
    await run("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y",
      "-f", "lavfi", "-i", `sine=frequency=${110 + i * 17}:sample_rate=48000:duration=180`,
      "-f", "lavfi", "-i", `anoisesrc=color=pink:amplitude=0.15:sample_rate=48000:duration=180:seed=${i}`,
      "-filter_complex", "[0:a]volume=0.35[a];[a][1:a]amix=inputs=2:normalize=0,pan=stereo|c0=c0|c1=0.8*c0", "-c:a", "pcm_s16le", tmp]);
    await run("mv", [tmp, name(i)]);
  };
  const queue = [...missing];
  await Promise.all(Array.from({ length: 6 }, async () => { while (queue.length) await make(queue.shift()); }));
}

const relay = spawn(process.env.RELAY_BIN, [], { env: { ...process.env, PORT, SUPABASE_URL: "" }, stdio: "ignore" });
process.on("exit", () => relay.kill());
await sleep(1000);

async function one(N) {
  const profile = mkdtempSync(join(tmpdir(), "perf-stream-"));
  const ctx = await chromium.launchPersistentContext(profile, {
    headless: true, channel: process.env.CHROME === "1" ? "chrome" : undefined,
    args: ["--autoplay-policy=no-user-gesture-required"], viewport: { width: 1600, height: 1000 } });
  try {
    const page = ctx.pages()[0] ?? (await ctx.newPage());
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("crash", () => errors.push("page crashed"));
    await page.goto(`${APP}arrange.html?project=${randomUUID()}&dev_user=anna&relay=ws://localhost:${PORT}/v1`);
    await page.waitForFunction(() => window.__arrange?.status().text === "Saved" && window.__arrange.engine.ready, null, { timeout: 60000 });
    // Every disk miss the engine counts, also the ones the app reads and drops in the 600 ms after a Play or jump.
    await page.evaluate(() => {
      const e = __arrange.engine, m = e.module(), f = m._daw_disk_misses;
      window.__dm = 0;
      m._daw_disk_misses = () => { const n = f(); window.__dm += n; return n; };
      window.__st = () => {
        const clips = __arrange.model.clips().filter((c) => c.blob);
        return { clips: clips.length, inEngine: clips.filter((c) => e.sources.get(c.blob)).length, copying: e.copying.size, refused: e.refused.size,
          paged: e.pagedIds?.size ?? null, mode: e.mode, backedOff: e.backedOff !== null, dm: window.__dm,
          under: e.context()?.playbackStats?.underrunEvents ?? null, drops: __arrange.drops.list.map((d) => d.cause) };
      };
    });
    const st = () => page.evaluate(() => window.__st());

    const t0 = Date.now();
    await page.setInputFiles("#file", Array.from({ length: N }, (_, k) => name(k + 1)));
    let s;
    for (;;) {
      s = await st();
      if (s.clips >= N && s.copying === 0 && (s.inEngine >= s.clips || s.refused > 0)) break;
      if (Date.now() - t0 > 6 * 60000) throw new Error(`import of ${N} files not done after 6 min: ${JSON.stringify(s)}`);
      await sleep(500);
    }
    const importS = (Date.now() - t0) / 1000;
    console.log(`${N} files: imported in ${importS.toFixed(1)} s, ${s.inEngine}/${s.clips} in the engine (${s.paged} from disk), ${s.refused} refused`);

    // ---- steady Play from the start ----
    await page.evaluate(() => { __arrange.drops.clear(); __arrange.locate(0); });
    await sleep(1500);
    await page.evaluate(() => __arrange.play());
    await sleep(1500); // the start-up (its misses are the app's grace and counted under jumps' numbers below)
    const a = await st();
    await sleep(PLAY_S * 1000);
    const b = await st();
    // A switch to Safe makes a new AudioContext: its count starts again.
    const steady = { missedFrames: b.dm - a.dm, underruns: a.under === null ? null : b.under >= a.under ? b.under - a.under : b.under,
      diskLines: b.drops.filter((c) => c === "disk").length, outputLines: b.drops.filter((c) => c === "output").length,
      otherLines: b.drops.filter((c) => c !== "disk" && c !== "output").length };

    // ---- jumps while playing, to places not read yet: ms of silence per track until each sounds ----
    const jumps = [];
    for (const at of [30, 140, 65, 100]) {
      const d0 = (await st()).dm;
      await page.evaluate((s) => __arrange.locate(Math.round(__arrange.model.framesToTicks(s * 48000))), at);
      await sleep(1500);
      jumps.push(((await st()).dm - d0) / N / 48);
    }
    const end = await st();
    await page.evaluate(() => __arrange.stop());
    const res = { n: N, importS, inEngine: end.inEngine, refused: end.refused, paged: end.paged, playS: PLAY_S, ...steady,
      jumpSilenceMsPerTrack: jumps.map(Math.round), linesAfterJumps: end.drops.length - b.drops.length,
      safe: end.backedOff, mode: end.mode, errors: errors.slice(0, 10) };
    console.log(`${N} files, ${PLAY_S} s of Play: missed frames ${res.missedFrames}, dropout lines disk ${res.diskLines} output ${res.outputLines} other ${res.otherLines}, ` +
      `underruns ${res.underruns}; jumps: ${res.jumpSilenceMsPerTrack.join(", ")} ms silent per track; mode ${res.mode}${res.safe ? " (switched to Safe)" : ""}` +
      (errors.length ? `; page errors: ${errors.slice(0, 3).join(" | ")}` : ""));
    return res;
  } finally {
    await ctx.close().catch(() => {});
    rmSync(profile, { recursive: true, force: true });
  }
}

const metrics = {}, detail = {};
for (const N of NS) {
  const r = await one(N);
  detail[N] = r;
  metrics[`streaming ${N}: missed frames while playing`] = metric(r.missedFrames, "frames", "lower", 4800);
  metrics[`streaming ${N}: disk dropout lines`] = metric(r.diskLines, "lines", "lower", 0);
  metrics[`streaming ${N}: output dropout lines`] = metric(r.outputLines, "lines", "lower", 0);
  metrics[`streaming ${N}: underruns`] = metric(r.underruns, "", "lower", 1);
  metrics[`streaming ${N}: silence after a jump (median)`] = metric(q(r.jumpSilenceMsPerTrack, 0.5), "ms/track", "lower", 30);
  metrics[`streaming ${N}: import`] = metric(r.importS, "s", "lower", 3);
  metrics[`streaming ${N}: switched to Safe`] = metric(r.safe ? 1 : 0, "", "lower", 0);
}
record("streaming", metrics, detail);
process.exit(0);

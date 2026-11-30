// Headless speed recs 1-4 (Leo 2026-11-29, "recs" then "add" on the headless speed outline), in a HOME of its own:
//
// 1. serve starts by itself: the first command starts one in the background, the next go through it (a stopped
//    serve holds them up, so they really do); a command with other settings runs here; an idle auto serve ends.
// 2. warm-up: a project serve opens for the first time has its plug-ins printed into the print cache in the
//    background (needs togeda-render and daw-bridge-headless built).
// 3. the Omnisphere host queue (hostQueue.ts): the sound map's busy file and another togeda's turn are waited
//    for, `wait: false` gives up, the turn goes back.
// 4. music --bars: the same tempo, bars, chords and sections as the full read (needs togeda-render).
//
//   node web/scripts/headless-speed-test.mjs
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "..", "..");
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-speed-"));
const HOME = join(tmp, "home");
mkdirSync(HOME, { recursive: true });
let failures = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failures++; };
const clean = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(TOGEDA|DAW)_/.test(k)));
// Only the test plug-ins: in a HOME of its own the host has no scan of the Mac's plug-ins to copy and would scan them all.
const env = { ...clean, HOME, TOGEDA_AGENT: "test", TOGEDA_PLUGIN_FORMATS: "test" };
const togeda = (args, more = {}, timeout = 120_000) => spawnSync(process.execPath, [CLI, ...args], { encoding: "utf8", env: { ...env, ...more }, timeout });
const built = (name) => ["build-bridge", "build"].map((d) => join(ROOT, d, name)).find((p) => existsSync(p));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const note = () => { const f = readdirSync(join(HOME, ".togeda")).find((x) => /^serve-.*\.json$/.test(x)); return f ? JSON.parse(readFileSync(join(HOME, ".togeda", f), "utf8")) : null; };
const alive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } };
const until = async (cond, ms) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) if (cond()) return true; return cond(); };

function wav(path, seconds, clickEvery = 0.5) {
  const frames = Math.round(48000 * seconds), b = Buffer.alloc(44 + frames * 6);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 6, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(48000 * 6, 28); b.writeUInt16LE(6, 32); b.writeUInt16LE(24, 34); b.write("data", 36); b.writeUInt32LE(frames * 6, 40);
  for (let i = 0; i < frames; i++) {
    const t = i / 48000, beat = Math.floor(t / clickEvery), since = t - beat * clickEvery;
    // A click a beat (louder on each bar's one) over a chord that changes every bar.
    const click = since < 0.01 ? (beat % 4 === 0 ? 0.8 : 0.4) * Math.sin(2 * Math.PI * 1500 * since) : 0;
    const root = [220, 174.6, 196, 146.8][Math.floor(beat / 4) % 4];
    const v = click + 0.08 * (Math.sin(2 * Math.PI * root * t) + Math.sin(2 * Math.PI * root * 1.26 * t) + Math.sin(2 * Math.PI * root * 1.5 * t));
    const s = Math.max(-8388607, Math.min(8388607, Math.round(v * 8388607)));
    for (const ch of [0, 1]) b.writeIntLE(s, 44 + i * 6 + ch * 3, 3);
  }
  writeFileSync(path, b);
}

try {
  const P = join(tmp, "Speed");
  ok(togeda(["new", P, "--name", "Speed"], { TOGEDA_AUTOSERVE: "0" }).status === 0, "new project");

  // 1. Serve starts by itself.
  {
    const first = togeda(["info", P]);
    ok(first.status === 0, "a first command runs here");
    ok(await until(() => note()?.auto && alive(note().pid), 15_000), "and a serve started by itself in the background (auto)");
    const s = note();
    const here = togeda(["info", P], { TOGEDA_NO_SERVE: "1" }).stdout;
    ok(togeda(["info", P]).stdout === here, "the next command gives the same answer through it");
    process.kill(s.pid, "SIGSTOP");
    const held = togeda(["info", P], {}, 2500);
    const other = togeda(["info", P], { TOGEDA_FRESH_PRINTS: "1" }, 10_000);
    process.kill(s.pid, "SIGCONT");
    ok(held.error?.code === "ETIMEDOUT", "a command goes to the serve (a stopped one holds it up)");
    ok(other.status === 0, "a command with other settings (TOGEDA_FRESH_PRINTS) runs here");
    ok(togeda(["mix", P, "Audio 1", "--volume", "-3"]).status === 0 && /-3\.0 dB/.test(togeda(["info", P], { TOGEDA_NO_SERVE: "1" }).stdout), "an edit through it is saved to the file");
    process.kill(s.pid, "SIGTERM");
    ok(await until(() => !alive(s.pid), 5000), "it ends when told");
    togeda(["info", P], { TOGEDA_SERVE_IDLE: "0.03" });
    ok(await until(() => note()?.auto && alive(note().pid), 15_000), "a new one starts for the next command");
    const idle = note().pid;
    ok(await until(() => !alive(idle), 10_000), "an auto serve ends after its idle minutes (0.03 here)");
    ok(!note(), "and takes its note with it");
    togeda(["info", P], { TOGEDA_AUTOSERVE: "0" });
    await sleep(1500);
    ok(!note(), "TOGEDA_AUTOSERVE=0 starts none");
  }

  // 1b. Serves never pile up (Leo's Mac had 8 from one checkout, hours old): one that no launcher can reach ends.
  {
    const bundle = join(HERE, "headless", ".build", "togeda.mjs");
    togeda(["info", P]);
    ok(await until(() => note()?.auto && alive(note().pid), 15_000), "a serve for the pile-up checks");
    const a = note();
    // Another serve's note takes this bundle's place (as a serve with other settings or a race would).
    const f = readdirSync(join(HOME, ".togeda")).find((x) => /^serve-.*\.json$/.test(x));
    writeFileSync(join(HOME, ".togeda", f), JSON.stringify({ ...a, pid: process.pid }));
    ok(await until(() => !alive(a.pid), 5000), "a serve whose note another took ends (no launcher reaches it)");
    rmSync(join(HOME, ".togeda", f), { force: true });
    togeda(["info", P]);
    ok(await until(() => note()?.auto && alive(note().pid), 15_000), "a new one starts");
    const b = note();
    // The bundle rebuilt (a checkout or an edit): launchers look for a serve of the new one, this one ends.
    const { utimesSync } = await import("node:fs");
    const now = new Date();
    utimesSync(bundle, now, now);
    ok(await until(() => !alive(b.pid), 5000), "a serve ends once its bundle is rebuilt");
    // Many commands in a row, some rebuilding: at most one serve is left.
    const seen = new Set();
    for (let i = 0; i < 6; i++) {
      const before = note()?.pid;
      const rebuilt = i % 2 === 1;
      if (rebuilt) utimesSync(bundle, new Date(), new Date(Date.now() + i * 1000));
      togeda(["info", P]);
      // After a rebuild only the replacement's note counts (the old serve's may still be there for a moment).
      const up = await until(() => note() && alive(note().pid) && (!rebuilt || note().pid !== before), 10_000);
      if (!up) ok(false, `command ${i + 1}: ${rebuilt ? "no replacement serve after the rebuild" : "no serve"}`);
      if (note()) seen.add(note().pid);
    }
    await sleep(3000);
    const last = note();
    ok(!!last && alive(last.pid), "and the one launchers reach keeps running");
    if (last) seen.add(last.pid);
    const left = [...seen].filter(alive);
    ok(left.length === 1 && left[0] === last?.pid, `six commands leave at most one serve (${left.length} of ${seen.size} still running)`);
    for (const p of left) process.kill(p, "SIGTERM");
    await until(() => left.every((p) => !alive(p)), 5000);
    // A test's own HOME, thrown away after it (the loop and tempo benches do this): its serve ends with it.
    const home2 = join(tmp, "home2");
    mkdirSync(home2, { recursive: true });
    spawnSync(process.execPath, [CLI, "info", P], { encoding: "utf8", env: { ...env, HOME: home2 }, timeout: 60_000 });
    const n2 = join(home2, ".togeda");
    ok(await until(() => readdirSync(n2).some((x) => /^serve-.*\.json$/.test(x)), 15_000), "a command in a throwaway HOME starts a serve there");
    const p2 = JSON.parse(readFileSync(join(n2, readdirSync(n2).find((x) => /^serve-.*\.json$/.test(x))), "utf8")).pid;
    rmSync(home2, { recursive: true, force: true });
    ok(await until(() => !alive(p2), 5000), "and it ends once that HOME is deleted");
  }

  // 1c. A serve lets go of a file's samples after each command (Mac test 2026-11-30: 11 GB held after a loop of a
  // 75-minute take). 10 minutes of stereo is 230 MB as float; the serve keeps well under that once the command is done.
  {
    const M = join(tmp, "Mem"), big = join(tmp, "big.wav");
    togeda(["new", M, "--name", "Mem"], { TOGEDA_AUTOSERVE: "0" });
    wav(big, 600, 0.5);
    const id = /#([\w-]+)/.exec(togeda(["import", M, big], { TOGEDA_AUTOSERVE: "0" }).stdout)?.[1];
    togeda(["info", M]);
    ok(await until(() => note() && alive(note().pid), 15_000), "a serve for the memory check");
    const pid = note().pid, rss = () => Number(spawnSync("ps", ["-o", "rss=", "-p", String(pid)], { encoding: "utf8" }).stdout.trim()) * 1024;
    const before = rss();
    ok(togeda(["strip", M, `#${id}`, "--dry-run"]).status === 0, "a command that reads 10 minutes of audio through the serve");
    await sleep(4000); // the serve collects 2 s after a command
    const after = rss();
    console.log(`     serve ${Math.round(before / 2 ** 20)} MB before, ${Math.round(after / 2 ** 20)} MB after`);
    ok(note()?.pid === pid && after - before < 120 * 2 ** 20, "and lets go of its samples after it (under 120 MB more than before)");
  }

  // 3. The Omnisphere host queue.
  {
    const out = join(tmp, "hostQueue.mjs");
    const esbuild = createRequire(createRequire(join(HERE, "..", "package.json")).resolve("vite"))("esbuild");
    esbuild.buildSync({ entryPoints: [join(HERE, "headless", "hostQueue.ts")], bundle: true, platform: "node", format: "esm", outfile: out, logLevel: "warning" });
    const keep = join(HOME, ".togeda");
    // A child that imports the queue with this HOME and runs a little script.
    const child = (code) => spawn(process.execPath, ["--input-type=module", "-e", `import * as q from ${JSON.stringify(out)}; ${code}`], { env: { ...env }, stdio: ["ignore", "pipe", "pipe"] });
    const lines = (c) => { let t = ""; c.stdout.on("data", (d) => { t += d; }); c.stderr.on("data", (d) => { t += d; }); return () => t; };
    const map = spawn("sleep", ["30"]);
    writeFileSync(join(keep, "host-map.busy"), String(map.pid));
    const a = child(`console.log("try", await q.takeTurn({ wait: false })); console.log("wait", await q.takeTurn({ say: (w) => console.log(w) })); setTimeout(() => { q.releaseTurn(); console.log("released"); }, 1500);`);
    const said = lines(a);
    ok(await until(() => /try false/.test(said()), 5000), "the sound map has the host: wait: false gives up");
    ok(await until(() => /waiting for the plug-in host: the sound map/.test(said()), 5000), "and a song's togeda waits, saying for whom");
    ok(await until(() => existsSync(join(keep, "host-wanted", String(a.pid))), 3000), "it says it wants the host (host-wanted/<pid>: the map yields)");
    map.kill();
    ok(await until(() => /wait true/.test(said()), 5000), "the map gone: it takes the turn");
    ok(Number(readFileSync(join(keep, "host.busy"), "utf8")) === a.pid, "host.busy names it");
    const b = child(`console.log("b", await q.takeTurn({ say: (w) => console.log(w) })); q.releaseTurn();`);
    const saidB = lines(b);
    ok(await until(() => /another togeda/.test(saidB()), 5000), "another togeda waits for it");
    ok(await until(() => /released/.test(said()) && /b true/.test(saidB()), 8000), "and goes on once it gives the turn back");
    await until(() => b.exitCode !== null, 3000);
    ok(!existsSync(join(keep, "host.busy")) && !readdirSync(join(keep, "host-wanted")).length, "nothing left once both are done");
    writeFileSync(join(keep, "host.busy"), "999999");
    const c = child(`console.log("stale", await q.takeTurn({ wait: false })); q.releaseTurn();`);
    const saidC = lines(c);
    ok(await until(() => /stale true/.test(saidC()), 5000), "a stale holder (a pid that's gone) is passed over");
  }

  const render = built("togeda-render"), host = built("daw-bridge-headless");
  // 4. music --bars.
  if (render) {
    const song = join(tmp, "clicks.wav");
    wav(song, 64);
    const t0 = Date.now(), bars = togeda(["music", song, "--bars", "--json"], { TOGEDA_AUTOSERVE: "0" }), tb = Date.now() - t0;
    const t1 = Date.now(), full = togeda(["music", song, "--json"], { TOGEDA_AUTOSERVE: "0" }), tf = Date.now() - t1;
    // --json answers {ok, command, result}.
    const answer = (t) => { const j = JSON.parse(t); return j.result ?? j; };
    const B = answer(bars.stdout), F = answer(full.stdout);
    ok(typeof B.bpm === "number" && B.bars > 0, `--bars read a tempo and bars (${B.bpm} BPM, ${B.bars} bars)`);
    ok(B.barsOnly && !F.barsOnly, "music --bars says it's bars only");
    ok(B.bpm === F.bpm && B.bars === F.bars && JSON.stringify(B.sections) === JSON.stringify(F.sections) && JSON.stringify(B.chords) === JSON.stringify(F.chords),
      `the same tempo, bars, sections and chords as the full read (${B.bpm} BPM, ${B.bars} bars)`);
    ok(!B.groove && F.groove, "the groove and the rest left out");
    console.log(`     music --bars ${tb} ms, full ${tf} ms (64 s of audio, both first reads)`);
    const again = togeda(["music", song, "--bars", "--json"], { TOGEDA_AUTOSERVE: "0" });
    ok(answer(again.stdout).bpm === B.bpm, "--bars again (the full read kept answers it)");
  } else console.log("skip music --bars (togeda-render not built)");

  // 2. Warm-up.
  if (render && host) {
    const W = join(tmp, "Warm");
    togeda(["new", W, "--name", "Warm"], { TOGEDA_AUTOSERVE: "0" });
    const loop = join(tmp, "loop.wav");
    wav(loop, 8);
    togeda(["import", W, loop], { TOGEDA_AUTOSERVE: "0" });
    ok(togeda(["fx", W, "loop", "add", "Test:Bridge:Gain:1"], { TOGEDA_AUTOSERVE: "0" }).status === 0, "a test plug-in on the loop's track");
    togeda(["info", W]);
    ok(await until(() => note()?.auto && alive(note().pid), 15_000), "a serve for the warm-up");
    togeda(["info", W]); // serve sees the project for the first time
    const cache = join(W, "Bounced Files", ".render", "print-cache");
    ok(await until(() => existsSync(cache) && readdirSync(cache).some((f) => f.endsWith(".f32")), 30_000), "serve warmed it by itself: its print in the print cache");
    const t0 = Date.now(), r = togeda(["bounce", W, "--json"]), tb = Date.now() - t0;
    ok(r.status === 0, `the first bounce after it (${tb} ms)`);
    ok(/warm: 1 plug-ins printed/.test(togeda(["warm", W], { TOGEDA_AUTOSERVE: "0", TOGEDA_NO_SERVE: "1" }).stdout), "togeda warm does it now");
    try { process.kill(note().pid, "SIGTERM"); } catch { /* gone */ }
  } else console.log("skip warm-up (togeda-render and daw-bridge-headless not built)");
} finally {
  try { const n = note(); if (n) process.kill(n.pid, "SIGTERM"); } catch { /* gone */ }
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

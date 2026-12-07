// How fast `togeda` answers agents (bench recs 4 and 9 of the bench options, Leo 2026-12-06; gaps 3 and 5, 2026-12-07): local-tests'
// performance stage (perf-stage.sh) and the nightly record it in perf.json beside the engine's and the editor's numbers.
//
// - A command's round trip: `togeda info` on the benches' big project (100 x 50), run on its own (a new process opens
//   the file each time) and through `togeda serve` (the project stays open), first and median of 10.
// - User devices: the CPU a `.togeda-device` takes, an effect and an instrument with every voice sounding, as
//   `togeda device test` measures it through togeda-render (the format runs in the app's own audio thread, so a slow one
//   makes dropouts), turned into microseconds a 128-sample block at 48 kHz.
// - Listening (bench gaps 5, Leo 2026-12-07): `togeda loop` on a minute-long drum take, `togeda similar` over 40 files
//   cold and cached, and one file's fingerprint from the two.
// - Files in and out (bench gaps 3): `togeda export --dawproject` of mkproject's demo, then opening it, and the AAF
//   round trip of the big project (sequence, write, open) through io_bench (crates/editor_core/src/bin/io_bench.rs).
//
// - Prints and slow listening (recs 6 and 9, 2026-12-07): the Demo Song's mix bounced with no plug-ins and, with the
//   headless plug-in host (TOGEDA_PLUGIN_HOST, else beside togeda-render), with two Apple AUs printed, Commit Track;
//   `listen`, `music` and `compare --deep` on that song.
//
// Its server and notes live in a home folder of its own, so a person's `togeda serve` is never touched.
//
//   PERF_JSON=<file> node web/scripts/perf-cli.mjs        (BIG=100x50 for another size)
//   TOGEDA_RENDER=<path>    a built togeda-render (default: build-bridge's, built here if missing)
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { metric, q, record } from "./perf-lib.mjs";

const ROOT = fileURLToPath(new URL("../..", import.meta.url));
const BIN = join(ROOT, "target", "release");
const tmp = mkdtempSync(join(tmpdir(), "togeda-cli-perf-"));
const HOME = join(tmp, "home");
mkdirSync(HOME);
const env = { ...process.env, HOME, TOGEDA_AUTOSERVE: "0" };
const run = (cmd, args, extra = {}) => execFileSync(cmd, args, { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", maxBuffer: 1 << 26, stdio: ["ignore", "pipe", "inherit"] });
const ms = (t) => Number(process.hrtime.bigint() - t) / 1e6;
const timed = (args, extra) => { const t = process.hrtime.bigint(); run(join(BIN, "togeda"), args, extra); return ms(t); };

// A delay with a ducked, saturated feedback (an effect a person might ask for) and a four-voice synth.
const EFFECT = `name = "Ducking Delay"
[params]
time   = { range = [10, 1000], unit = "ms", default = 375, curve = "log" }
wobble = { range = [0, 1], default = 0.2 }
duck   = { range = [0, 24], unit = "dB", default = 9 }
[blocks]
out = { kind = "mix", dry = "in", wet = "sat * db(-duck * env)" }
lfo = { kind = "lfo", shape = "sine", rate = 0.3 }
dly = { kind = "delay", max_ms = 2000, time = "time * (1 + wobble * 0.02 * lfo)", feedback = "0.35 + 0.1 * out" }
sat = { kind = "saturate", input = "dly", drive = 6 }
env = { kind = "follower", input = "in", attack = 5, release = 120 }
`;
const SYNTH = `name = "Little Synth"
kind = "instrument"
voices = 4
[params]
cutoff = { range = [100, 12000], default = 2000, unit = "Hz", curve = "log" }
[blocks]
osc = { kind = "osc", shape = "saw", freq = "freq" }
amp = { kind = "env", gate = "gate", attack = 5, release = 300 }
flt = { kind = "filter", input = "osc", cutoff = "cutoff * (0.5 + velocity)" }
out = { kind = "gain", input = "flt * amp * 0.3" }
`;
const BLOCK_US = (128 / 48000) * 1e6; // one 128-sample block at 48 kHz

/** A 16-bit mono 48 kHz WAV of `bars` bars of drums at `bpm`: kick on 1 and 3, snare on 2 and 4, eighth hats; `seed`
 * changes the tones, so library files differ. */
function drums(bpm, bars, seed) {
  const rate = 48000, beat = (60 / bpm) * rate, n = Math.round(bars * 4 * beat);
  const pcm = new Int16Array(n);
  let r = 1 + seed * 7919;
  const noise = () => ((r = (r * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff) * 2 - 1;
  const hit = (at, len, f) => { for (let i = 0; i < len && at + i < n; i++) pcm[at + i] = Math.max(-32767, Math.min(32767, pcm[at + i] + f(i) * 12000)); };
  for (let b = 0; b < bars * 4; b++) {
    const at = Math.round(b * beat);
    if (b % 2 === 0) hit(at, 9000, (i) => Math.sin(2 * Math.PI * (50 + seed) * i / rate * (1 + 2 * Math.exp(-i / 800))) * Math.exp(-i / 3000));
    else hit(at, 7000, (i) => (noise() * 0.7 + Math.sin(2 * Math.PI * (190 + seed * 3) * i / rate) * 0.3) * Math.exp(-i / 1800));
    for (const h of [0, 0.5]) hit(Math.round(at + h * beat), 2000, (i) => noise() * 0.3 * Math.exp(-i / 300));
  }
  const head = Buffer.alloc(44);
  head.write("RIFF", 0); head.writeUInt32LE(36 + n * 2, 4); head.write("WAVEfmt ", 8); head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20); head.writeUInt16LE(1, 22); head.writeUInt32LE(rate, 24); head.writeUInt32LE(rate * 2, 28);
  head.writeUInt16LE(2, 32); head.writeUInt16LE(16, 34); head.write("data", 36); head.writeUInt32LE(n * 2, 40);
  return Buffer.concat([head, Buffer.from(pcm.buffer)]);
}

let server;
try {
  console.log("building togeda and the big project (release)…");
  run("cargo", ["build", "--release", "-q", "-p", "togeda-cli"]);
  run("cargo", ["build", "--release", "-q", "-p", "gpui-timeline", "--features", "shots", "--bin", "mkproject"]);
  const file = run(join(BIN, "mkproject"), [tmp, "--big", process.env.BIG ?? "100x50"]).trim().split("\n").pop();

  // On its own: every run opens the file.
  const alone = Array.from({ length: 10 }, () => timed(["info", file]));
  // Through serve: one server for this home, then the same command 10 times (the first opens the project in it).
  server = spawn(join(BIN, "togeda"), ["serve", "--auto", "--idle", "2"], { cwd: HOME, env, stdio: "ignore" });
  // It says where it listens in ~/.togeda/serve-<bundle>.json once it's up; a command finds it there.
  const keep = join(HOME, ".togeda");
  const up = Date.now();
  while (!(existsSync(keep) && readdirSync(keep).some((n) => /^serve-.*\.json$/.test(n)))) {
    if (Date.now() - up > 30000) throw new Error("togeda serve didn't come up in 30 s");
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
  }
  const served = Array.from({ length: 10 }, () => timed(["info", file]));

  // User devices through togeda-render.
  let render = process.env.TOGEDA_RENDER;
  if (!render) {
    const dir = join(ROOT, "build-bridge");
    render = join(dir, "togeda-render");
    if (!existsSync(render)) {
      console.log("building togeda-render…");
      if (!existsSync(join(dir, "CMakeCache.txt"))) run("cmake", ["-S", "native", "-B", dir, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release"]);
      run("cmake", ["--build", dir, "--target", "togeda-render"]);
    }
  }
  const cpu = (src, name) => {
    const f = join(tmp, `${name}.togeda-device`);
    writeFileSync(f, src);
    // Best of 3: a busy machine only ever reads higher.
    const reads = Array.from({ length: 3 }, () => {
      const out = run(join(BIN, "togeda"), ["device", "test", f], { TOGEDA_RENDER: render });
      const all = out.match(/about ([\d.]+) % with all/);
      const one = out.match(/CPU ([\d.]+) % of a core/);
      return Number((all ?? one)?.[1]);
    });
    return Math.min(...reads.filter(Number.isFinite));
  };
  const effect = cpu(EFFECT, "effect"), synth = cpu(SYNTH, "synth");

  // Listening on made-up audio: a minute-long drum take for `loop` (its bars and seams), and a library of 40 short
  // files for `similar` (fingerprints made the first time, read from the cache after: the difference over 40 is one
  // file's fingerprint).
  const take = join(tmp, "take.wav");
  writeFileSync(take, drums(120, 32, 0));
  const lib = join(tmp, "library");
  mkdirSync(lib);
  for (let i = 0; i < 40; i++) writeFileSync(join(lib, `sound ${i + 1}.wav`), drums(90 + i * 2, 4, i));
  const withRender = { TOGEDA_RENDER: render };
  const best = (n, f) => Math.min(...Array.from({ length: n }, f));
  const loopMs = best(3, () => timed(["loop", take], withRender));
  const similarCold = timed(["similar", take, "--in", lib], withRender);
  const similarWarm = best(3, () => timed(["similar", take, "--in", lib], withRender));

  // DAWproject: the export of a project with real audio (mkproject's demo: 3 tracks of WAVs), then opening it
  // (io_bench, with the AAF round trip of the big project beside it).
  const demoDir = join(tmp, "demo");
  mkdirSync(demoDir);
  const demo = run(join(BIN, "mkproject"), [demoDir]).trim().split("\n").pop();
  const daw = join(tmp, "bench.dawproject");
  const dawMs = best(3, () => timed(["export", demo, "--dawproject", daw], withRender));
  run("cargo", ["build", "--release", "-q", "-p", "togeda-editor-core", "--bin", "io_bench"]);
  const io = Object.fromEntries([...run(join(BIN, "io_bench"), [file, daw]).matchAll(/(\w+)=([\d.]+)/g)].map(([, k, v]) => [k, Number(v)]));

  // Prints and the slow listening commands on a whole song (Leo 2026-12-07, recs 6 and 9): the Demo Song (33 bars,
  // real audio): the mix bounced with no plug-ins (best of 3); then, on a Mac with the headless plug-in host, Apple's
  // AUDelay on Bass and AUDynamicsProcessor on Drums, the mix bounced once (the plug-ins printed, nothing cached yet)
  // and Commit Track on Bass. `listen` on the project, `music` on its mix, `compare --deep` against the mix.
  const songDir = join(tmp, "song");
  mkdirSync(songDir);
  const song = run(join(BIN, "mkproject"), [songDir, "--demo"]).trim().split("\n").pop();
  const mix = join(tmp, "mix.wav");
  const bounceMs = best(3, () => timed(["bounce", song, mix], withRender));
  const host = process.env.TOGEDA_PLUGIN_HOST ?? join(render, "..", "daw-bridge-headless");
  let printMs = null, commitMs = null;
  const withHost = { ...withRender, TOGEDA_PLUGIN_HOST: host };
  if (process.platform === "darwin" && existsSync(host)) {
    run(join(BIN, "togeda"), ["fx", song, "Bass", "add", "AUDelay"], withHost);
    run(join(BIN, "togeda"), ["fx", song, "Drums", "add", "AUDynamicsProcessor"], withHost);
    printMs = timed(["bounce", song, join(tmp, "mix-fx.wav")], withHost);
    commitMs = timed(["commit", song, "Bass"], withHost);
  } else console.log(`prints skipped: no plug-in host at ${host}`);
  const listenMs = best(3, () => timed(["listen", song], withHost));
  const musicMs = best(3, () => timed(["music", mix], withHost));
  const compareMs = best(2, () => timed(["compare", song, mix, "--deep"], withHost));

  // Noise floors: a process start moves a few ms on the busy Mac Studio; a device's CPU a few hundredths of a percent.
  const metrics = {
    "togeda info alone (first)": metric(alone[0], "ms", "lower", 20),
    "togeda info alone (median)": metric(q(alone, 0.5), "ms", "lower", 10),
    "togeda info through serve (first)": metric(served[0], "ms", "lower", 20),
    "togeda info through serve (median)": metric(q(served, 0.5), "ms", "lower", 5),
    "device effect per block": metric((effect / 100) * BLOCK_US, "us", "lower", 2),
    "device synth per block (4 voices)": metric((synth / 100) * BLOCK_US, "us", "lower", 5),
    "togeda loop (1 min take)": metric(loopMs, "ms", "lower", 50),
    "togeda similar (40 files, cold)": metric(similarCold, "ms", "lower", 100),
    "togeda similar (40 files, cached)": metric(similarWarm, "ms", "lower", 20),
    "fingerprint per file": metric((similarCold - similarWarm) / 40, "ms", "lower", 3),
    "DAWproject export (demo)": metric(dawMs, "ms", "lower", 30),
    "DAWproject open (demo)": metric(io.dawproject_open_ms, "ms", "lower", 5),
    "AAF sequence (5,000 clips)": metric(io.aaf_sequence_ms, "ms", "lower", 2),
    "AAF write (5,000 clips)": metric(io.aaf_write_ms, "ms", "lower", 20),
    "AAF open (5,000 clips)": metric(io.aaf_open_ms, "ms", "lower", 30),
    "bounce mix, no plug-ins (Demo Song)": metric(bounceMs, "ms", "lower", 20),
    "togeda listen (Demo Song)": metric(listenMs, "ms", "lower", 30),
    "togeda music (Demo Song's mix)": metric(musicMs, "ms", "lower", 20),
    "togeda compare --deep (Demo Song)": metric(compareMs, "ms", "lower", 100),
  };
  if (printMs !== null) {
    metrics["bounce mix with 2 plug-ins, printed (Demo Song)"] = metric(printMs, "ms", "lower", 50);
    metrics["Commit Track with a plug-in (Demo Song)"] = metric(commitMs, "ms", "lower", 50);
  }
  for (const [k, m] of Object.entries(metrics)) console.log(`${k}: ${m.v} ${m.unit}`);
  if (Object.values(metrics).some((m) => m.v === null)) { console.error("FAIL: a togeda bench gave no number"); process.exitCode = 1; }
  record("cli", metrics, { project: process.env.BIG ?? "100x50", effectCpuPercent: effect, synthCpuPercent: synth });
} finally {
  server?.kill();
  rmSync(tmp, { recursive: true, force: true });
}

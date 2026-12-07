// How fast `togeda` answers agents (bench recs 4 and 9 of the bench options, Leo 2026-12-06): local-tests'
// performance stage (perf-stage.sh) and the nightly record it in perf.json beside the engine's and the editor's numbers.
//
// - A command's round trip: `togeda info` on the benches' big project (100 x 50), run on its own (a new process opens
//   the file each time) and through `togeda serve` (the project stays open), first and median of 10.
// - User devices: the CPU a `.togeda-device` takes, an effect and an instrument with every voice sounding, as
//   `togeda device test` measures it through togeda-render (the format runs in the app's own audio thread, so a slow one
//   makes dropouts), turned into microseconds a 128-sample block at 48 kHz.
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

  // Noise floors: a process start moves a few ms on the busy Mac Studio; a device's CPU a few hundredths of a percent.
  const metrics = {
    "togeda info alone (first)": metric(alone[0], "ms", "lower", 20),
    "togeda info alone (median)": metric(q(alone, 0.5), "ms", "lower", 10),
    "togeda info through serve (first)": metric(served[0], "ms", "lower", 20),
    "togeda info through serve (median)": metric(q(served, 0.5), "ms", "lower", 5),
    "device effect per block": metric((effect / 100) * BLOCK_US, "us", "lower", 2),
    "device synth per block (4 voices)": metric((synth / 100) * BLOCK_US, "us", "lower", 5),
  };
  for (const [k, m] of Object.entries(metrics)) console.log(`${k}: ${m.v} ${m.unit}`);
  if (Object.values(metrics).some((m) => m.v === null)) { console.error("FAIL: a togeda bench gave no number"); process.exitCode = 1; }
  record("cli", metrics, { project: process.env.BIG ?? "100x50", effectCpuPercent: effect, synthCpuPercent: synth });
} finally {
  server?.kill();
  rmSync(tmp, { recursive: true, force: true });
}

// How fast the native editor is (migration gap T3, 2026-12-02): local-tests' performance stage (perf-stage.sh) records
// it in perf.json beside the web page's numbers, so perf-compare flags a slowdown night to night. On a made-up big
// project (100 tracks x 50 clips, `mkproject --big`): opening the file (cold and median), one edit as the window does
// it (write, read again, timeline, save), one tempo change, and the window offscreen (`shots`): open, one frame's cost
// and a whole frame drawn to pixels; a long history (2,000 edits: save, open, file size); and on `mkproject --views`
// (32 MIDI tracks x 16 full scenes, a clip of 20,000 notes) Session View's and the piano roll's frames; the browser with
// 2,000 plug-ins and the Chat with 1,000 messages (`mkproject --chat`); turning on an agent feature on that long history
// (100 agent runs: the walk for them and what of them is left). Waste: allocations a still frame makes and memory that
// grows with repeated opens and undo/redo. Track View with 12 full cards, drags on the timeline (first edit, clip move,
// fade, trim, Option-copy) and the app's start (launch-bench.sh on Togeda Edge, Leo 2026-12-07 recs 1, 3, 4). Two-second
// motions (`run:`: scroll, zoom, a clip drag, the Detail View's edge, playing; frame times, frames over 8.3 ms, jumps;
// visual fluency recs 1, 5, 6). No screen needed; the windowed zoom swing (`gpui-timeline --bench`) needs one and
// stays a by-hand bench.
//
//   PERF_JSON=<file> node web/scripts/perf-native.mjs       (BIG=100x50 for another size)
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { metric, record } from "./perf-lib.mjs";

const ROOT = fileURLToPath(new URL("../..", import.meta.url));
const BIN = join(ROOT, "target", "release");
const run = (cmd, args) => execFileSync(cmd, args, { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 26, stdio: ["ignore", "pipe", "inherit"] });
/** `key=value` pairs from the line starting with `head` (bench's output). */
const pairs = (out, head) => {
  const line = out.split("\n").find((l) => l.startsWith(head)) ?? "";
  return Object.fromEntries([...line.matchAll(/(\w+)=([\d.]+)/g)].map(([, k, v]) => [k, Number(v)]));
};

const BIG = process.env.BIG ?? "100x50";
const tmp = mkdtempSync(join(tmpdir(), "togeda-native-perf-"));
try {
  console.log("building the benches (release)…");
  run("cargo", ["build", "--release", "-q", "-p", "togeda-project", "--bin", "bench"]);
  run("cargo", ["build", "--release", "-q", "-p", "gpui-timeline", "--features", "shots", "--bin", "mkproject", "--bin", "shots"]);
  const file = run(join(BIN, "mkproject"), [tmp, "--big", BIG]).trim().split("\n").pop();

  const open = pairs(run(join(BIN, "bench"), [file, "5"]), "rust:");
  const edit = pairs(run(join(BIN, "bench"), ["--edit", file, "30"]), "edit:");
  const tempo = pairs(run(join(BIN, "bench"), ["--tempo", file, "30"]), "tempo:");
  const leak = pairs(run(join(BIN, "bench"), ["--leak", file]), "leak:");
  const histOut = run(join(BIN, "bench"), ["--history", file, process.env.HISTORY ?? "2000"]);
  const hist = pairs(histOut, "history:");
  // Offscreen: open, a frame's work (views that didn't change are replayed), then 20 whole frames to pixels.
  const shot = run(join(BIN, "shots"), [file, "--size", "1440x900", "--out", join(tmp, "shots"), "frame", "do:SelectAll", "frame", "--bench", "20"]);
  const frames = shot.split("\n").filter((l) => l.startsWith("frame.ms=")).map((l) => pairs(l, "frame.ms="));
  const json = JSON.parse(shot.split("\n").filter((l) => l.startsWith("{")).pop() ?? "{}");
  // Session View with every slot full, then the piano roll on a clip of 20,000 notes: the frame that shows each (its
  // views built) and the one after (what a redraw costs while it stays).
  const views = run(join(BIN, "mkproject"), [tmp, "--views"]).trim().split("\n").pop();
  const vshot = run(join(BIN, "shots"), [views, "--size", "1440x900", "--out", join(tmp, "vshots"), "frame", "key:tab", "frame", "frame", "key:tab", "click:@clip:Roll", "frame", "frame"]);
  const vframes = vshot.split("\n").filter((l) => l.startsWith("frame.ms=")).map((l) => pairs(l, "frame.ms="));
  // The browser with a big studio's plug-ins (2,000, `plugins:` step) and the Chat with 1,000 messages (`mkproject
  // --chat`): the frame that shows each and the one after.
  const chat = run(join(BIN, "mkproject"), [tmp, "--chat", "1000"]).trim().split("\n").pop();
  const pshot = run(join(BIN, "shots"), [chat, "--size", "1440x900", "--out", join(tmp, "pshots"), "frame", "plugins:2000", "frame", "frame", "do:ShowComments", "frame", "frame"]);
  const pframes = pshot.split("\n").filter((l) => l.startsWith("frame.ms=")).map((l) => pairs(l, "frame.ms="));
  const agents = pairs(histOut, "agents:");
  // Track View with full cards (`mkproject --cards 12`: 12 plug-ins on Main, 24 parameters each, no engine needed): the
  // frame that shows it and the one after. Then drags on the timeline, press to the frame that shows the result
  // (`timed:`, 8 moves and the drop): the first edit of a session apart (it pays one-off costs), then the median of 3 of
  // each: a clip moved, a fade, an edge trimmed, an Option-copy.
  mkdirSync(join(tmp, "cards"));
  const cards = run(join(BIN, "mkproject"), [join(tmp, "cards"), "--cards", "12"]).trim().split("\n").pop();
  const cshot = run(join(BIN, "shots"), [cards, "--size", "1440x900", "--out", join(tmp, "cshots"), "frame", "click:@track:Main", "frame", "frame"]);
  const cframes = cshot.split("\n").filter((l) => l.startsWith("frame.ms=")).map((l) => pairs(l, "frame.ms="));
  const drags = ["timed:drag:@clip:Bass>@lane:Bass|9"];
  for (let i = 0; i < 3; i++) {
    drags.push(`timed:drag:@clip:Bass>@lane:Bass|${i % 2 ? 9 : 11}`, "timed:drag:@clip:Drums|fadein>+20,0",
      "timed:drag:@clip:Guitar|left>+20,0", "timed:drag.alt:@clip:Drums>@lane:Drums|9");
  }
  const dshot = run(join(BIN, "shots"), [cards, "--size", "1440x900", "--out", join(tmp, "dshots"), "frame", ...drags]);
  const timedOf = [...dshot.matchAll(/^timed (\S+): .*total=([\d.]+)/gm)].map(([, step, ms]) => ({ step, ms: Number(ms) }));
  const median = (v) => { const s = [...v].sort((a, b) => a - b); return s.length ? s[Math.floor(s.length / 2)] : null; };
  const dragMs = (re) => median(timedOf.slice(1).filter((t) => re.test(t.step)).map((t) => t.ms));
  // Visual fluency (Leo 2026-12-07, recs 1, 5, 6): two-second motions, one input a frame at 120 Hz (`run:`), each frame
  // timed as the app pays for it: p50/p99, frames over 8.3 ms (a 120 Hz frame) and jumps (a control sized or pushed
  // when the motion shouldn't). The big project: scroll, Cmd+wheel zoom, a clip carried across and back, the Detail
  // View's edge up and back, then playing (playhead, meters, the page turning). The full Session View: scroll, then
  // playing with a scene launched (the blinks too). The steps' order fixes the fake clock, so the backup's tick (5 s
  // after open, on the window's thread) lands in the drag every night.
  const runsOf = (out) => Object.fromEntries([...out.matchAll(/^run (\w+): (.*)$/gm)].map(([, k, rest]) =>
    [k, Object.fromEntries([...rest.matchAll(/(\w+)=([\d.]+)/g)].map(([, a, v]) => [a, Number(v)]))]));
  const arr = runsOf(run(join(BIN, "shots"), [file, "--size", "1440x900", "--out", join(tmp, "rshots"), "frame", "run:scroll", "run:zoom", "run:drag@clip:Clip 2.2", "run:detail", "run:play"]));
  const ses = runsOf(run(join(BIN, "shots"), [views, "--size", "1440x900", "--out", join(tmp, "sshots"), "frame", "key:tab", "frame", "run:scroll", "motion:launch@Scene 1", "run:play"]));
  const fluency = {};
  for (const [label, r] of [["scroll", arr.scroll], ["zoom", arr.zoom], ["clip drag", arr.drag], ["Detail View resize", arr.detail], ["playing", arr.play], ["Session View scroll", ses.scroll], ["Session View playing", ses.play]]) {
    fluency[`motion ${label} p50`] = metric(r?.p50 ?? null, "ms", "lower", 0.5);
    fluency[`motion ${label} p99`] = metric(r?.p99 ?? null, "ms", "lower", 2);
    fluency[`motion ${label} frames over 8.3 ms`] = metric(r?.over8 ?? null, "frames", "lower", 2);
  }
  fluency["motion jumps"] = metric([...Object.values(arr), ...Object.values(ses)].reduce((a, r) => a + (r.jumps ?? 0), 0), "frames", "lower", 0);
  // Waveforms through a zoom (Leo 2026-12-07, "some zooms making it flick"): the big project with peaks as the media
  // store writes them and samples on call (`media:fake`), zoomed in past the finest peak and out again; a wave flip is
  // a clip drawn from its samples, then its peaks for a frame or two, then its samples again (or the other way).
  const waves = runsOf(run(join(BIN, "shots"), [file, "--size", "1440x900", "--out", join(tmp, "wshots"), "media:fake", "view:100", "frame", "run:zoom"]));
  fluency["motion zoom wave flips"] = metric(waves.zoom?.wave_flips ?? null, "frames", "lower", 0);
  // App start (Leo 2026-12-07, rec 4): the Togeda Edge this Mac has (built from main after each merge,
  // /Users/Shared/Togeda Edge) through launch-bench.sh; a session with no window server gives size and time to main
  // only. TOGEDA_APP names another bundle (none there: skipped); LAUNCH_NO_WINDOW=1 keeps windows off a person's screen.
  const app = process.env.TOGEDA_APP ?? "/Users/Shared/Togeda Edge/Togeda Edge.app";
  let launch = {};
  if (existsSync(app)) {
    const out = run(join(ROOT, "crates/app/macos/launch-bench.sh"), ["--app", app, "--label", "nightly", "--runs", "5", "--idle", "5", ...(process.env.LAUNCH_NO_WINDOW === "1" ? ["--no-window"] : [])]);
    const val = (name) => { const l = out.split("\n").find((x) => x.includes(name)); const m = l?.match(/(?:median )?([\d.]+) (?:ms|MB)/); return m ? Number(m[1]) : null; };
    launch = { size: val("executable size"), bundle: val("bundle size"), main: val("time to main (--help, warm)"), window: val("first window"),
      engine: val("engine ready"), open: val("project open"), memory: val("memory") };
  } else console.log(`app start skipped: no app at ${app}`);

  // Noise floors from two nightly runs of the same commit on the busy Mac Studio (2026-12-03): open median moved 2.8 ms,
  // the first frame's work 1 ms. A change under its floor is never flagged.
  const metrics = {
    "open cold": metric(open.cold_ms, "ms", "lower", 10),
    "open median": metric(open.median_ms, "ms", "lower", 5),
    "open peak memory": metric(open.peak_rss_mb, "MB", "lower", 5),
    "edit total": metric(edit.total_ms, "ms", "lower", 2),
    "edit write": metric(edit.write_ms, "ms", "lower", 1),
    "edit read": metric(edit.read_ms, "ms", "lower", 1),
    "edit timeline": metric(edit.timeline_ms, "ms", "lower", 1),
    "edit save": metric(edit.save_ms, "ms", "lower", 2),
    "tempo change": metric((tempo.write_ms ?? NaN) + (tempo.read_ms ?? NaN), "ms", "lower", 1),
    "window open (offscreen)": metric(json.openMs, "ms", "lower", 20),
    "first frame work": metric(frames[0]?.ms, "ms", "lower", 2),
    "frame after Select All": metric(frames[1]?.ms, "ms", "lower", 10),
    "frame to pixels (median)": metric(json.medianShotMs, "ms", "lower", 1),
    "history save (2,000 edits)": metric(hist.save_ms, "ms", "lower", 5),
    "history open (2,000 edits)": metric(hist.open_ms, "ms", "lower", 5),
    "history editor open (2,000 edits)": metric(hist.editor_open_ms, "ms", "lower", 5),
    "history file size (2,000 edits)": metric(hist.file_mb, "MB", "lower", 0.05),
    "Session View first frame": metric(vframes[1]?.ms, "ms", "lower", 5),
    "Session View frame": metric(vframes[2]?.ms, "ms", "lower", 2),
    "piano roll first frame (20,000 notes)": metric(vframes[3]?.ms, "ms", "lower", 5),
    "piano roll frame (20,000 notes)": metric(vframes[4]?.ms, "ms", "lower", 2),
    "browser first frame (2,000 plug-ins)": metric(pframes[1]?.ms, "ms", "lower", 5),
    "browser frame (2,000 plug-ins)": metric(pframes[2]?.ms, "ms", "lower", 2),
    "Chat first frame (1,000 messages)": metric(pframes[3]?.ms, "ms", "lower", 5),
    "Chat frame (1,000 messages)": metric(pframes[4]?.ms, "ms", "lower", 2),
    "agents read (100 runs)": metric(agents.read_ms, "ms", "lower", 1),
    "agents what's left (100 runs)": metric(agents.left_ms, "ms", "lower", 15),
    // Waste (Leo 2026-12-07): what a frame allocates with nothing changed (shots' counting allocator), and memory that
    // grows with more of the same work once warm (an undo/redo cycle adds history ops: that part is by design).
    "frame allocations (arrangement)": metric(frames[0]?.allocs, "allocs", "lower", 300),
    "frame allocated (arrangement)": metric(frames[0]?.alloc_kb, "KB", "lower", 100),
    "frame allocations (piano roll, 20,000 notes)": metric(vframes[4]?.allocs, "allocs", "lower", 300),
    "frame allocated (piano roll, 20,000 notes)": metric(vframes[4]?.alloc_kb, "KB", "lower", 200),
    "frame allocations (Session View)": metric(vframes[2]?.allocs, "allocs", "lower", 300),
    "memory growth, 200 opens": metric(leak.open_growth_mb, "MB", "lower", 1),
    "memory growth, 100 undo/redo cycles": metric(leak.undo_growth_mb, "MB", "lower", 1),
    "Track View first frame (12 cards)": metric(cframes[1]?.ms, "ms", "lower", 3),
    "Track View frame (12 cards)": metric(cframes[2]?.ms, "ms", "lower", 1),
    "frame allocations (Track View)": metric(cframes[2]?.allocs, "allocs", "lower", 300),
    "first drag of a session (clip move)": metric(timedOf[0]?.ms, "ms", "lower", 20),
    "drag: clip move": metric(dragMs(/^drag:@clip:Bass>/), "ms", "lower", 10),
    "drag: fade": metric(dragMs(/fadein/), "ms", "lower", 10),
    "drag: edge trim": metric(dragMs(/\|left/), "ms", "lower", 10),
    "drag: Option-copy": metric(dragMs(/^drag\.alt/), "ms", "lower", 10),
    ...fluency,
  };
  // App start numbers only where the app was there (and the window ones only with a window server).
  const launchMetrics = {
    "app executable size": [launch.size, "MB", 1], "app bundle size": [launch.bundle, "MB", 1], "app time to main": [launch.main, "ms", 5],
    "app first window": [launch.window, "ms", 50], "app engine ready": [launch.engine, "ms", 50], "app project open": [launch.open, "ms", 50],
    "app memory after 5 s": [launch.memory, "MB", 10],
  };
  for (const [k, [v, unit, noise]] of Object.entries(launchMetrics)) if (v !== null && v !== undefined) metrics[k] = metric(v, unit, "lower", noise);
  for (const [k, m] of Object.entries(metrics)) console.log(`${k}: ${m.v} ${m.unit}`);
  if (Object.values(metrics).some((m) => m.v === null)) { console.error("FAIL: a native bench gave no number"); process.exitCode = 1; }
  record("native", metrics, { project: BIG, clips: open.clips, quads: frames[0]?.quads, glyphs: frames[0]?.glyphs });
} finally {
  rmSync(tmp, { recursive: true, force: true });
}

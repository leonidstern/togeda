// The command line's CLI gaps 1-5 (Leo 2026-11-29, "do recs" on the CLI gaps page), on project folders made here:
//
// 1. route, group (and --ungroup), vca, mix-group;
// 2. tempo: steps, ramps and signature changes, --clear, the list;
// 3. commit: a track printed through its plug-ins (Test Gain) onto a new track under it, the original muted
//    with its plug-ins off (needs togeda-render and daw-bridge-headless built);
// 4. time insert and delete: clips and comments move;
// 5. conform: the picture-tools-e2e fixtures (v1 → v2: A trimmed by 12 frames, a new shot, E moved up, B out),
//    clips on shots A, B, C and E, a section on E. The Mac's togeda-picture reads the frames (the fixtures are
//    VP9, so ffmpeg makes H.264 copies first); without it, a stand-in made here reads them with ffmpeg as the
//    window does (16×9 brightness). Skipped without either.
//
// UI trim round 2 (Leo 2026-11-29, "do recs" 8-12 on the UI trim page): comments --csv/--mid, strip, quantize-audio
// (onsets from a stand-in for togeda-render's onsets when it isn't built), fade shapes and crossfades, auto holds,
// rack macros, and process (Render with Plug-in, with the plug-in host only).
//
//   node web/scripts/cli-gaps-test.mjs
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "..", "..");
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-gaps-"));
let failures = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failures++; };
const env = { ...process.env, TOGEDA_AGENT: "test" };
const togeda = (...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env, stdio: ["ignore", "pipe", "pipe"] }).trim();
const has = (cmd) => { try { execFileSync(cmd, ["-version"], { stdio: "ignore" }); return true; } catch { return false; } };
const built = (name) => ["build-bridge", "build"].map((d) => join(ROOT, d, name)).find((p) => existsSync(p));
const tracks = (P) => JSON.parse(togeda("json", P)).tracks;
const named = (P, n) => tracks(P).find((t) => t.name === n);

// A 48 kHz 24-bit stereo WAV: a sine for `seconds`.
function wav(path, seconds, hz = 220, amp = 0.5) {
  const frames = Math.round(48000 * seconds), b = Buffer.alloc(44 + frames * 6);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 6, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(48000 * 6, 28); b.writeUInt16LE(6, 32); b.writeUInt16LE(24, 34); b.write("data", 36); b.writeUInt32LE(frames * 6, 40);
  for (let i = 0; i < frames; i++) {
    const v = Math.round(Math.sin((2 * Math.PI * hz * i) / 48000) * amp * 8388607);
    for (let c = 0; c < 2; c++) b.writeIntLE(v, 44 + i * 6 + c * 3, 3);
  }
  writeFileSync(path, b);
}
/** A 24-bit WAV's peak (its data chunk found by name). */
function peak(path) {
  const b = readFileSync(path);
  let o = 12;
  while (o < b.length && b.toString("ascii", o, o + 4) !== "data") o += 8 + b.readUInt32LE(o + 4);
  let p = 0;
  for (let i = o + 8; i + 3 <= b.length; i += 3) p = Math.max(p, Math.abs(b.readIntLE(i, 3)) / 8388607);
  return p;
}

try {
  // ---------- 1. Routing ----------
  const P = join(tmp, "Mix");
  togeda("new", P, "--name", "Mix");
  for (const n of ["Kick", "Snare", "Bass"]) togeda("midi-track", P, n);
  togeda("group", P, "Drums", "Kick,Snare");
  const g = named(P, "Drums");
  ok(!!g, "group makes a group track");
  ok(togeda("route", P, "Bass") === "Bass → Main", "route with no flag says where a track plays");
  togeda("route", P, "Bass", "--output", "Drums");
  ok(named(P, "Bass").out === g.id, "route --output plays a track into a group");
  togeda("route", P, "Bass", "--output", "main");
  ok(named(P, "Bass").out === null, "--output main plays it into Main again");
  ok(/over Drums, Bass/.test(togeda("vca", P, "Band", "Drums,Bass")), "vca over a group and a track");
  togeda("mix", P, "Band", "--volume", "-6");
  ok(named(P, "Band").volumeDb === -6, "a VCA's volume through mix");
  ok(/Kick, Bass/.test(togeda("mix-group", P, "Rhythm", "Kick,Bass")), "mix-group links tracks");
  ok(/deleted/.test(togeda("mix-group", P, "--delete", "Rhythm")), "mix-group --delete");
  togeda("group", P, "--ungroup", "Drums");
  ok(!named(P, "Drums") && !!named(P, "Kick"), "group --ungroup puts the tracks back");
  let refused = false;
  try { togeda("route", P, "Bass", "--output", "Bass"); } catch { refused = true; }
  ok(refused, "a track can't play into itself");

  // ---------- 2. Tempo map ----------
  togeda("tempo", P, "1=100", "9=128", "17=~90", "--sig", "13=7/8");
  const map = togeda("tempo", P);
  ok(/bar 1: 100 BPM, 4\/4/.test(map) && /9\.1\.1: 128 BPM/.test(map) && /17\.1\.1: ramps to 90 BPM/.test(map) && /bar 13: 7\/8/.test(map), `tempo writes steps, a ramp and a signature change (${map.replace(/\n/g, "; ")})`);
  togeda("tempo", P, "9=132");
  ok(/9\.1\.1: 132 BPM/.test(togeda("tempo", P)) && !/128/.test(togeda("tempo", P)), "a step on a bar that has one changes it");
  togeda("tempo", P, "--clear");
  ok(togeda("tempo", P) === "bar 1: 100 BPM, 4/4", "--clear takes every change out");
  togeda("tempo", P, "120");
  ok(JSON.parse(togeda("json", P)).bpm === 120, "tempo <bpm> still sets the tempo");

  // ---------- 4. Delete Time and Insert Silence ----------
  togeda("midi", P, "Kick", "--at", "5", "--bars", "4", "--notes", '[{"pitch":"C1","at":0,"length":1}]');
  togeda("comment", P, "check here", "--track", "Kick", "--at", "9");
  const at = () => named(P, "Kick").clips[0].at, said = () => JSON.parse(togeda("comments", P, "--json")).result[0].where.from;
  togeda("time", P, "insert", "--at", "3", "--bars", "2");
  ok(at() === "7.1.1" && said() === "11.1.1", `insert --bars moves clips and comments after it (${at()}, ${said()})`);
  togeda("time", P, "delete", "--from", "3", "--to", "5");
  ok(at() === "5.1.1" && said() === "9.1.1", `delete takes the time out (${at()}, ${said()})`);
  togeda("time", P, "insert", "--at", "3", "--seconds", "2.5");
  ok(at() === "6.2.1", `insert --seconds: 2.5 s at 120 BPM is 5 beats (${at()})`);

  // ---------- 3. Commit Track ----------
  if (built("togeda-render") && built("daw-bridge-headless")) {
    const C = join(tmp, "Commit");
    togeda("new", C, "--name", "Commit");
    wav(join(tmp, "tone.wav"), 2);
    togeda("import", C, join(tmp, "tone.wav"));
    togeda("fx", C, "tone", "add", "Test:Bridge:Gain:1");
    togeda("fx", C, "tone", "param", "1", "gain", "0.25");
    togeda("mix", C, "tone", "--volume", "-3");
    const said = togeda("commit", C, "tone");
    const list = tracks(C), t = list.find((x) => x.name === "tone"), k = list.find((x) => x.name === "tone Committed");
    ok(!!k && list.indexOf(k) === list.indexOf(t) + 1, `commit makes "tone Committed" right under the track (${said})`);
    ok(k?.volumeDb === -3 && k.clips.length === 1 && k.plugins.length === 0, "the new track takes over the fader and has the print, no plug-ins");
    ok(t.mute && t.plugins.every((p) => p.bypass), "the original is muted with its plug-ins off");
    togeda("mix", C, "tone Committed", "--volume", "0");
    togeda("bounce", C, join(tmp, "committed.wav"));
    const r = peak(join(tmp, "committed.wav")) / 0.5;
    ok(Math.abs(r - 0.5) < 0.01, `the print plays as the plug-in did (Test Gain 0.5x: ${r.toFixed(3)})`);
  } else console.log("skip: commit (togeda-render and daw-bridge-headless aren't built)");

  // ---------- 5. Conform ----------
  const fx = join(HERE, "fixtures");
  let picture = process.env.TOGEDA_PICTURE ?? built("togeda-picture"), v1 = join(fx, "conform-v1.mp4"), v2 = join(fx, "conform-v2.mp4");
  if (picture && has("ffmpeg")) {
    // The Mac doesn't decode VP9: H.264 copies, frame for frame.
    for (const [from, to] of [[v1, "v1.mov"], [v2, "v2.mov"]]) execFileSync("ffmpeg", ["-v", "error", "-i", from, "-c:v", "libx264", "-crf", "12", "-pix_fmt", "yuv420p", "-timecode", "00:59:57:00", join(tmp, to)]);
    v1 = join(tmp, "v1.mov"); v2 = join(tmp, "v2.mov");
  } else if (!picture && has("ffmpeg") && has("ffprobe")) {
    // A stand-in for togeda-picture: its JSON line and --prints, read with ffmpeg at 32×18 grey (no cuts).
    picture = join(tmp, "picture-standin.mjs");
    writeFileSync(picture, `#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { writeFileSync, statSync } from "node:fs";
import { basename } from "node:path";
const [file, ...rest] = process.argv.slice(2), to = rest[rest.indexOf("--prints") + 1];
const p = JSON.parse(execFileSync("ffprobe", ["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,r_frame_rate:stream_tags=timecode:format=duration", "-of", "json", file], { encoding: "utf8" }));
const s = p.streams[0], [a, b] = s.r_frame_rate.split("/").map(Number), fps = a / b, dur = Number(p.format.duration);
const tcs = (s.tags?.timecode ?? "00:00:00:00").split(":").map(Number), tc = ((tcs[0] * 60 + tcs[1]) * 60 + tcs[2]) + tcs[3] / Math.round(fps);
if (rest.includes("--prints")) {
  const raw = execFileSync("ffmpeg", ["-v", "error", "-i", file, "-vf", "scale=32:18:flags=area,format=gray", "-f", "rawvideo", "-"], { maxBuffer: 1 << 28 });
  const n = raw.length / 576, out = Buffer.alloc(n * 152);
  for (let i = 0; i < n; i++) {
    out.writeDoubleLE(i / fps, i * 152);
    for (let y = 0; y < 9; y++) for (let x = 0; x < 16; x++) {
      const q = i * 576 + y * 64 + x * 2;
      out[i * 152 + 8 + y * 16 + x] = Math.round((raw[q] + raw[q + 1] + raw[q + 32] + raw[q + 33]) / 4);
    }
  }
  writeFileSync(to, out);
}
console.log(JSON.stringify({ name: basename(file), size: statSync(file).size, w: s.width, h: s.height, fps, dur, tc, cuts: [], frames: [] }));
`);
    chmodSync(picture, 0o755);
  }
  if (picture) {
    const V = join(tmp, "Picture");
    togeda("new", V, "--name", "Picture");
    const e = { ...env, TOGEDA_PICTURE: picture };
    const run = (...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env: e, stdio: ["ignore", "pipe", "pipe"] }).trim();
    run("picture", v1, "--to", V, "--attach");
    // Clips on shots A (frame 100), B (150), C (200) and E (300), and a section on E, placed by second: 120 BPM, a 16th is 0.125 s.
    wav(join(tmp, "hit.wav"), 0.2, 440, 0.3);
    const fps = 24000 / 1001, bars = (f) => { const q = Math.round((f / fps) / 0.125); return `${Math.floor(q / 16) + 1}.${Math.floor((q % 16) / 4) + 1}.${(q % 4) + 1}`; };
    const placed = { A: 100, B: 150, C: 200, E: 300 };
    const sec = (b) => { const [x, y, z] = b.split(".").map(Number); return (x - 1) * 2 + (y - 1) * 0.5 + (z - 1) * 0.125; };
    togeda("track", V, "FX");
    for (const [k, f] of Object.entries(placed)) {
      const seen = new Set(named(V, "FX").clips.map((c) => c.id));
      togeda("import", V, join(tmp, "hit.wav"), "--track", "FX", "--at", bars(f));
      togeda("rename", V, `#${named(V, "FX").clips.find((c) => !seen.has(c.id)).id}`, `On ${k}`);
    }
    togeda("section", V, bars(300), "Door");
    const before = Object.fromEntries(named(V, "FX").clips.map((c) => [c.name, sec(c.at)]));
    const said = run("conform", V, v2);
    console.log(said.split("\n").map((l) => `     ${l}`).join("\n"));
    const after = Object.fromEntries(named(V, "FX").clips.map((c) => [c.name, sec(c.at)]));
    // Positions read back in 16ths (the CLI shows bar.beat.sixteenth, rounded down): a clip moved by n frames reads
    // as its old second plus n frames, rounded down to a 16th.
    const moved = (from, n) => Math.floor((from + n / fps) / 0.125 + 1e-6) * 0.125;
    const near = (k, n) => Math.abs(after[k] - moved(before[k], n)) < 1e-6;
    ok(/conformed to/.test(said), "conform compares the cuts and conforms");
    ok(near("On A", -12) && near("On C", 24), `clips keep their shots: A 12 frames earlier, C after the new shot (${after["On A"] - before["On A"]} s, ${after["On C"] - before["On C"]} s)`);
    ok(near("On E", -144), `the moved shot takes its clip along (${after["On E"] - before["On E"]} s)`);
    ok(!("On B" in after), `the taken-out shot's clip goes with it (${Object.keys(after).join(", ")})`);
    const door = JSON.parse(togeda("json", V)).sections.find((s) => s.name === "Door");
    ok(door && Math.abs(sec(door.at) - moved(sec(bars(300)), -144)) < 1e-6, `the section on the moved shot goes with it (${door?.at})`);
    ok(existsSync(join(V, "Picture", "conform-v2.mp4")) || existsSync(join(V, "Picture", "v2.mov")), "the new cut is in the project's Picture folder");
  } else console.log("skip: conform (no togeda-picture, and no ffmpeg for the stand-in)");

  // ---------- UI trim round 2 ----------
  {
    const R = join(tmp, "Round2");
    togeda("new", R, "--name", "Round2");
    // 8. Export Comments from the command line.
    togeda("comment", R, 'more "air", here', "--at", "3");
    togeda("comment", R, "louder", "--at", "5", "--to", "7");
    togeda("comments", R, "--csv", join(tmp, "c.csv"));
    const csv = readFileSync(join(tmp, "c.csv"), "utf8").split("\r\n");
    ok(csv[0].includes("Start (Bars)") && /^1,Open,3\.1\.1,0:04\.000/.test(csv[1]) && csv[1].includes('"more ""air"", here"') && /^2,Open,5\.1\.1,.*7\.1\.1/.test(csv[2]), "comments --csv: the panel's spreadsheet, in timeline order");
    togeda("comments", R, "--mid", join(tmp, "c.mid"));
    const mid = readFileSync(join(tmp, "c.mid"));
    ok(mid.toString("ascii", 0, 4) === "MThd" && mid.includes(Buffer.from("1 test: more")) && mid.includes(Buffer.from("(to 7.1.1)")), "comments --mid: markers named and numbered, a range's end");
    // 9. Strip Silence: loud, quiet, loud, quiet, loud.
    const sr = 48000, segs = [[1, 0.5], [1, 0], [0.5, 0.5], [1.5, 0], [1, 0.4]], n = segs.reduce((x, [d]) => x + d * sr, 0);
    const b = Buffer.alloc(44 + n * 4);
    b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(sr, 24); b.writeUInt32LE(sr * 4, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
    let i = 0;
    for (const [d, amp] of segs) for (let k = 0; k < d * sr; k++, i++) { const v = Math.round(Math.sin(i * 0.05) * amp * 32767); b.writeInt16LE(v, 44 + i * 4); b.writeInt16LE(v, 46 + i * 4); }
    writeFileSync(join(tmp, "dx.wav"), b);
    togeda("import", R, join(tmp, "dx.wav"));
    const st = togeda("strip", R, "dx");
    const dx = () => named(R, "dx").clips;
    ok(dx().length === 3 && /stripped 2\.[0-9] s/.test(st), `strip keeps the 3 loud stretches (${st.split(":")[0]})`);
    // 11. Fades: shapes, then a crossfade at a cut.
    togeda("fade", R, "dx", "--in", "0.05", "--out", "0.1", "--shape", "slow");
    ok(dx().every((c) => c.fades[0] === 0.05 && c.fades[1] === 0.1), "fade --in/--out on a track's clips");
    togeda("split", R, `#${dx()[0].id}`, "--at", "1.2.1");
    ok(/crossfaded 1 edit/.test(togeda("fade", R, `#${dx()[0].id}`, "--xf", "20", "--place", "center")), "fade --xf crossfades where two clips meet");
    // 11. A hold: the value stays until the next point, which jumps.
    ok(togeda("auto", R, "dx", "vol", "1=0", "2=-12!", "4=0") === "1.1.1=0 2.1.1=-12 4.1.1=-12 4.1.1=0", "auto 2=-12! holds -12 until bar 4");
    // 11. A rack's macro mapped and turned.
    togeda("fx", R, "dx", "add", "Test:Bridge:Gain:1");
    togeda("fx", R, "dx", "add", "Test:Bridge:Gain:1");
    togeda("fx", R, "dx", "rack", "1", "2", "--name", "Glue");
    const mac = togeda("fx", R, "dx", "macro", "Glue", "1", "0.25", "--map", "1/gain", "--min", "0.2", "--max", "0.8", "--name", "Drive");
    ok(/^1 Drive 0\.25: Test Gain\/gain 0\.2\.\.0\.8$/i.test(mac) && Math.abs(named(R, "dx").plugins[0].params.gain - 0.35) < 1e-9, `fx macro maps a parameter over a range and turns it (${mac})`);
    // 10. Quantize Audio: hits at 0, 0.52, 1.03 and 1.49 s onto the 1/8 grid (0.25 s at 120 BPM).
    const nk = sr * 2, k = Buffer.alloc(44 + nk * 4);
    k.write("RIFF", 0); k.writeUInt32LE(36 + nk * 4, 4); k.write("WAVEfmt ", 8); k.writeUInt32LE(16, 16); k.writeUInt16LE(1, 20); k.writeUInt16LE(2, 22); k.writeUInt32LE(sr, 24); k.writeUInt32LE(sr * 4, 28); k.writeUInt16LE(4, 32); k.writeUInt16LE(16, 34); k.write("data", 36); k.writeUInt32LE(nk * 4, 40);
    const HITS = [0, 0.52, 1.03, 1.49];
    for (const t of HITS) { const s0 = Math.round(t * sr); for (let q = 0; q < 4800; q++) { const v = Math.round(Math.sin(q * 0.2) * Math.exp(-q / 800) * 30000); k.writeInt16LE(v, 44 + (s0 + q) * 4); k.writeInt16LE(v, 46 + (s0 + q) * 4); } }
    writeFileSync(join(tmp, "kick.wav"), k);
    togeda("import", R, join(tmp, "kick.wav"));
    let renderEnv = env;
    if (!built("togeda-render")) {
      // togeda-render's onsets stood in for: the frames where each hit starts.
      const stub = join(tmp, "onsets-standin.mjs");
      writeFileSync(stub, `#!/usr/bin/env node\nconst [cmd] = process.argv.slice(2);\nif (cmd !== "onsets") { console.log('{"error":"stand-in"}'); process.exit(2); }\nconsole.log(JSON.stringify({ frames: ${nk}, onsets: ${JSON.stringify(HITS.map((t) => Math.round(t * sr)))} }));\n`);
      chmodSync(stub, 0o755);
      renderEnv = { ...env, TOGEDA_RENDER: stub };
    }
    const qa = execFileSync(process.execPath, [CLI, "quantize-audio", R, "kick", "--grid", "1/8"], { encoding: "utf8", env: renderEnv }).trim();
    const starts = named(R, "kick").clips.map((c) => c.at);
    ok(/quantized 3 hits of 4/.test(qa) && starts.join() === "1.1.1,1.1.4,1.2.4,1.3.4", `quantize-audio cuts each hit 2 ms early and moves it onto the grid (${starts.join(" ")})`);
    // 12. Render with Plug-in: Test Gain at 0.5x onto a clip, as a step over the original.
    if (built("daw-bridge-headless")) {
      const c0 = named(R, "kick").clips[0];
      const pr = togeda("process", R, `#${c0.id}`, "Test:Bridge:Gain:1", "--param", "gain=0.25");
      ok(/through Test Gain \(step 1\)/.test(pr), `process renders the clip through the plug-in (${pr})`);
    } else console.log("skip: process (daw-bridge-headless isn't built)");

    // ---------- Speed recs (Leo 2026-11-29, "do recs except 8"): analyze --vs and --at, the process print cache ----------
    if (built("togeda-render")) {
      togeda("mix", R, "kick", "--volume", "-6");
      const vs = JSON.parse(togeda("analyze", R, "--vs"));
      ok(vs.heard.some((h) => /^track kick -[5-7](\.\d)? LU/.test(h)) && vs.edits.some((e) => /kick/.test(e)), `analyze --vs hears the last run's -6 dB on kick (${vs.heard.join("; ")})`);
      ok(JSON.parse(togeda("analyze", R, "--vs", "1")).heard.length >= 1, "analyze --vs 1 takes a number of runs");
    } else console.log("skip: analyze --vs (togeda-render isn't built)");
    if (built("togeda-render") && built("daw-bridge-headless")) {
      togeda("mix", R, "kick", "--volume", "0");
      togeda("fx", R, "kick", "add", "Test:Bridge:Gain:1");
      togeda("fx", R, "kick", "param", "1", "gain", "0.25"); // 0.5x: -6 dB
      const tap = JSON.parse(togeda("analyze", R, "--at", "kick/1"));
      ok(tap.heard.some((h) => /^loudness -[5-7](\.\d)? LU/.test(h)) && !tap.heard.some((h) => /^more|^less|crest/.test(h)), `analyze --at hears Test Gain take about 6 dB off and nothing else (${tap.heard.join("; ")})`);
      // The process print cache: the same clips through the same plug-in again (the project put back as it was)
      // come from Bounced Files/.render/print-cache without the plug-in host.
      const file = join(R, readdirSync(R).find((f) => f.endsWith(".togeda"))), was = readFileSync(file);
      const c1 = named(R, "kick").clips[0];
      let t0 = Date.now();
      togeda("process", R, `#${c1.id}`, "Test:Bridge:Gain:1", "--param", "gain=0.5");
      const cold = Date.now() - t0;
      writeFileSync(file, was);
      t0 = Date.now();
      const again = togeda("process", R, `#${c1.id}`, "Test:Bridge:Gain:1", "--param", "gain=0.5");
      const warm = Date.now() - t0;
      console.log(`     process: ${cold} ms, again from the print cache ${warm} ms`);
      ok(/through Test Gain/.test(again) && warm < cold, `process takes a kept print the second time (${cold} → ${warm} ms)`);
    } else console.log("skip: analyze --at and the process cache (needs togeda-render and daw-bridge-headless)");
  }
} catch (e) { ok(false, `threw: ${e.stderr?.toString() || e.message}`); } finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

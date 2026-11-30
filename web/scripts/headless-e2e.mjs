// The headless command line for agents (scripts/headless/togeda.ts, docs/dev/agents.md),
// end to end on a project folder made here:
//
// - new, import, edits, batch, --dry-run, --json, diff, history, backups;
// - bounce: one track at unity is its file, sample for sample; -6 dB is half;
//   a mute is silence; a range is its length; stems; a warped clip's length;
// - analyze, compare, level, serve, watch;
// - with TOGEDA_APP (the Mac app, a local build): the open window brings an
//   agent's edit in and shows the agent.
//
//   node web/scripts/headless-e2e.mjs        (togeda-render built in build-bridge/ or build/)
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { gunzipSync } from "node:zlib";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const CLI = join(HERE, "headless", "togeda.mjs");
const tmp = mkdtempSync(join(tmpdir(), "togeda-headless-"));
let failures = 0;
const ok = (cond, what) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}`); if (!cond) failures++; };
const togeda = (...args) => execFileSync(process.execPath, [CLI, ...args], { encoding: "utf8", env: { ...process.env, TOGEDA_AGENT: "test" } }).trim();
const json = (...args) => JSON.parse(togeda(...args, "--json"));
const fails = (...args) => { try { togeda(...args); return false; } catch { return true; } };

// A 48 kHz 24-bit stereo WAV: a sine (or silence) for `seconds`.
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
// A 48 kHz 24-bit stereo WAV of several sines, or of clicks on a beat.
function chord(path, seconds, hzs, amp = 0.2) {
  const frames = Math.round(48000 * seconds), b = Buffer.alloc(44 + frames * 6);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 6, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(48000 * 6, 28); b.writeUInt16LE(6, 32); b.writeUInt16LE(24, 34); b.write("data", 36); b.writeUInt32LE(frames * 6, 40);
  for (let i = 0; i < frames; i++) {
    const v = Math.round(hzs.reduce((a, hz) => a + Math.sin((2 * Math.PI * hz * i) / 48000), 0) * amp * 8388607);
    for (let c = 0; c < 2; c++) b.writeIntLE(v, 44 + i * 6 + c * 3, 3);
  }
  writeFileSync(path, b);
}
function clicks(path, seconds, bpm) {
  const frames = Math.round(48000 * seconds), b = Buffer.alloc(44 + frames * 6), every = Math.round((48000 * 60) / bpm);
  b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 6, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(48000 * 6, 28); b.writeUInt16LE(6, 32); b.writeUInt16LE(24, 34); b.write("data", 36); b.writeUInt32LE(frames * 6, 40);
  for (let i = 0; i < frames; i++) {
    const k = i % every, v = k < 2400 ? Math.round(Math.sin((2 * Math.PI * 1000 * k) / 48000) * Math.exp(-k / 300) * 0.8 * 8388607) : 0;
    for (let c = 0; c < 2; c++) b.writeIntLE(v, 44 + i * 6 + c * 3, 3);
  }
  writeFileSync(path, b);
}
// The samples of a 24-bit WAV (after its header's data chunk).
function samples(path) {
  const b = readFileSync(path);
  let o = 12;
  while (o + 8 <= b.length && b.toString("ascii", o, o + 4) !== "data") o += 8 + b.readUInt32LE(o + 4);
  const start = o + 8, n = Math.floor((b.length - start) / 3), out = new Int32Array(n);
  for (let i = 0; i < n; i++) out[i] = b.readIntLE(start + i * 3, 3);
  return out;
}

try {
  const P = join(tmp, "Beat");
  wav(join(tmp, "tone.wav"), 4, 220, 0.5);
  wav(join(tmp, "high.wav"), 4, 5000, 0.25);

  togeda("new", P, "--name", "Beat");
  ok(existsSync(join(P, "Beat.togeda")) && existsSync(join(P, "Audio Files")), "new makes a project folder");
  togeda("import", P, join(tmp, "tone.wav"));
  const d0 = json("info", P).result;
  const tone = d0.tracks.find((t) => t.name === "tone");
  ok(tone && tone.clips.length === 1 && tone.clips[0].at === "1.1.1" && existsSync(join(P, "Audio Files", "tone.wav")), "import: a track, a clip at bar 1, the file in Audio Files");

  // Bounce: one track at unity is its file.
  const b1 = json("bounce", P, join(tmp, "mix1.wav")).result;
  const src = samples(join(tmp, "tone.wav")), mix = samples(join(tmp, "mix1.wav"));
  ok(mix.length === src.length && mix.every((v, i) => v === src[i]), "bounce: one track at unity is its file, sample for sample");
  ok(Math.abs(b1.truePeak - -6) < 0.3, `bounce says its true peak (${b1.truePeak} dBTP)`);

  // Edits, --dry-run, --json.
  const dry = json("mix", P, "tone", "--volume", "-6", "--dry-run");
  ok(dry.dryRun && dry.changes.some((c) => c.includes("volumeDb")) && json("info", P).result.tracks.find((t) => t.name === "tone").volumeDb === 0, "--dry-run says the change and saves nothing");
  togeda("mix", P, "tone", "--volume", "-6");
  json("bounce", P, join(tmp, "mix2.wav"));
  const half = samples(join(tmp, "mix2.wav")), peakOf = (a) => a.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
  ok(Math.abs(peakOf(half) / peakOf(src) - 0.501) < 0.002, "-6 dB on the fader is half the level");
  togeda("mix", P, "tone", "--mute", "on");
  json("bounce", P, join(tmp, "mix3.wav"));
  ok(peakOf(samples(join(tmp, "mix3.wav"))) === 0, "a muted track is silence");
  togeda("mix", P, "tone", "--mute", "off");
  ok(fails("move", P, "#nope", "--at", "3"), "an unknown clip is an error");
  const err = JSON.parse(spawnSync(process.execPath, [CLI, "move", P, "#nope", "--json"], { encoding: "utf8" }).stdout.trim() || "{}");
  ok(err.ok === false && /no clip/.test(err.error), "--json errors: {ok: false, error}");

  // transform strokes: a shaker played as a player moves (push strong, pull soft, the pull's lean the same every
  // beat, a breath at the phrase end, pulls with a chance, a ruff into what comes next).
  {
    const Sh = join(tmp, "Strokes");
    togeda("new", Sh);
    togeda("midi-track", Sh, "Shaker");
    togeda("midi", Sh, "Shaker", "--at", "1", "--bars", "4", "--notes", JSON.stringify(Array.from({ length: 64 }, (_, i) => ({ pitch: "C4", at: i / 4, length: 0.2, velocity: 100 }))));
    togeda("transform", Sh, "Shaker", "strokes", "--grid", "1/16", "--push", "100", "--pull", "70", "--lean", "0,8,0,8", "--breathe", "2", "--rest", "2", "--ghost", "0.8", "--fill");
    const ns = json("bars", Sh, "Shaker", "1-4").result.sort((x, y) => x.at - y.at);
    const pushV = ns.filter((x) => x.at < 15 && Math.round(x.at * 4) % 2 === 0).map((x) => x.velocity), pullV = ns.filter((x) => x.at < 15 && Math.round(x.at * 4) % 2 === 1).map((x) => x.velocity);
    const avg = (a) => a.reduce((p, q) => p + q, 0) / a.length;
    ok(avg(pushV) - avg(pullV) > 20 && pullV.length > 20, `strokes: pushes louder than pulls (${Math.round(avg(pushV))} / ${Math.round(avg(pullV))})`);
    // 8 ms at 120 BPM is 0.016 beats: every pull leans late by about that (±1 ms), pushes stay put.
    const lean = ns.filter((x) => x.at < 15 && Math.round(x.at * 4) % 2 === 1).map((x) => x.at - Math.round(x.at * 4) / 4);
    ok(lean.every((d) => d > 0.012 && d < 0.02), `strokes: the pulls lean the same every beat (${Math.min(...lean).toFixed(3)}-${Math.max(...lean).toFixed(3)} beats)`);
    ok(ns.filter((x) => x.chance !== undefined).every((x) => Math.round(x.at * 4) % 2 === 1 && x.chance === 0.8) && ns.some((x) => x.chance === 0.8), "strokes: the pulls play at the --ghost chance");
    ok(!ns.some((x) => x.at >= 7.45 && x.at < 7.99) && ns.some((x) => x.at >= 7 && x.at < 7.45), "strokes: a breath at the phrase's end (bar 2's last two 16ths rest)");
    const last = ns.filter((x) => x.at >= 15.45);
    ok(last.length === 4 && last.every((x, i) => i === 0 || x.velocity > last[i - 1].velocity), `strokes: a rising ruff of 32nds into the next bar (${last.map((x) => x.velocity).join(" ")})`);
  }

  // library sounds: the sound map read as a lookup (no rendering), from a map's kept numbers.
  {
    const LD = join(tmp, "libs"), MD = join(LD, "sound-map");
    mkdirSync(MD, { recursive: true });
    const rec = (name, x) => ({ product: "Omnisphere", name, folder: "Test/Pads", attackMs: 600, tailMs: 400, holdDb: 0, cen: 300, width: "wide", rough: "0.4/0.8/0.9", mud: 0.1, rich: 0.05, motion: 0.1, wet: 0.5, problems: "", roles: "pad", range: "mid", ...x });
    const rows = [rec("Dark Clean"), rec("Bright Clean", { cen: 3000 }), rec("Dark Muddy", { mud: 0.8 }), rec("Dark Dirty", { rough: "0.4/3/3", rich: 0.4 }), rec("Fast Pluck", { attackMs: 5, holdDb: -20, roles: "pluck" }), { product: "Omnisphere", name: "Copy", folder: "Test/Pads", copyOf: "x" }];
    rows.forEach((r, i) => writeFileSync(join(MD, `${i}.json`), JSON.stringify(r)));
    const look = (...w) => JSON.parse(execFileSync(process.execPath, [CLI, "library", "sounds", "Omnisphere", ...w, "--json"], { encoding: "utf8", env: { ...process.env, TOGEDA_LIBRARIES: LD } }));
    const got = look("clean", "dark", "pad", "slow", "no", "mud");
    ok(got.top[0].name === "Dark Clean" && got.of === 5 && got.ms < 1000, `library sounds: the clean dark slow pad first, copies left out (${got.top.map((x) => x.name).join(", ")}, ${got.ms} ms)`);
    ok(look("bright", "pad").top[0].name === "Bright Clean" && look("fast", "pluck").top[0].name === "Fast Pluck", "library sounds: bright and fast pluck find their own");
    // Drum hits (Leo 2026-11-29: kick, clap and hat queries found nothing): by name first, else by their numbers.
    const hit = (name, x) => ({ product: "Omnisphere", name, folder: "Test/Drums", attackMs: 5, tailMs: 90, holdDb: -40, cen: 1500, lowShare: 0.1, noisy: 0.2, width: "mono", rough: "0/0/0", mud: 0, roles: "percussion", ...x });
    [hit("Boom Kick", { cen: 200, lowShare: 0.8, tailMs: 400 }), hit("Snappy Kick", { cen: 300, lowShare: 0.7, tailMs: 80 }), hit("Wide Clap", { tailMs: 120 }), hit("Tin HiHat Closed", { cen: 8000, tailMs: 40 }),
      hit("Tin HiHat Open", { cen: 8000, tailMs: 500 }), hit("Untitled Thump", { cen: 150, lowShare: 0.9 }), hit("TR-808 Snare Light", { cen: 250, lowShare: 0.6, tailMs: 60 })].forEach((r, i) => writeFileSync(join(MD, `d${i}.json`), JSON.stringify(r)));
    const top = (...q) => look(...q).top.map((x) => x.name);
    ok(top("punchy", "kick")[0] === "Snappy Kick" && top("closed", "hat")[0] === "Tin HiHat Closed" && top("open", "hat")[0] === "Tin HiHat Open" && top("tight", "clap")[0] === "Wide Clap",
      `library sounds: kick, hat and clap find hits by name (${top("punchy", "kick").slice(0, 2).join(", ")}; ${top("closed", "hat")[0]}; ${top("tight", "clap")[0]})`);
    ok(top("kick").includes("Untitled Thump") && !top("kick").slice(0, 3).includes("Clean"), "library sounds: an unnamed low short hit reads as a kick");
    ok(!top("punchy", "kick", "808").slice(0, 3).includes("TR-808 Snare Light") && top("808", "snare")[0] === "TR-808 Snare Light", "library sounds: a snare named so is never a kick, 808 or not");
    // library fx-sounds: the FX map by words: a long clean tail, not the dirty or loud one.
    const FD = join(LD, "fx-vibes");
    mkdirSync(FD, { recursive: true });
    const fx = (name, delta) => ({ product: "Omnisphere", kind: "rack", name, folder: "Racks/Test", source: "pad", delta: { wet: 0, decay: 0, wm: 0, cen: 0, grit: 0, harsh: 0, level: 0, motion: 0, ...delta } });
    [fx("Long Clean", { decay: 900, wet: 0.05 }), fx("Long Dirty", { decay: 950, grit: 0.4 }), fx("Long Loud", { decay: 1000, level: 9 }), fx("Short", { decay: 50 }), { ...fx("Drum one", { decay: 2000 }), source: "drum" }]
      .forEach((r, i) => writeFileSync(join(FD, `${i}.json`), JSON.stringify(r)));
    const fxTop = JSON.parse(execFileSync(process.execPath, [CLI, "library", "fx-sounds", "Omnisphere", "longer", "tail", "--json"], { encoding: "utf8", env: { ...process.env, TOGEDA_LIBRARIES: LD } }));
    ok(fxTop[0]?.name === "Long Clean" && !fxTop.some((r) => r.name === "Drum one"), `library fx-sounds: a long clean tail first, read on the pad (${fxTop.map((r) => r.name).join(", ")})`);
    // library export --private / import (Leo 2026-11-30, pick 1): the map moves to another computer without its tags.
    const cli = (env, ...x) => spawnSync(process.execPath, [CLI, "library", ...x], { encoding: "utf8", env: { ...process.env, TOGEDA_LIBRARIES: env } });
    writeFileSync(join(MD, "tagged.json"), JSON.stringify({ ...rec("Tagged One"), tags: { Mood: ["Dark"] }, description: "from the library's files" }));
    writeFileSync(join(LD, "sound-map.jsonl"), readdirSync(MD).map((f) => readFileSync(join(MD, f), "utf8")).join("\n") + "\n");
    const XD = join(tmp, "export"), LD2 = join(tmp, "libs2");
    ok(cli(LD, "export", "Omnisphere", "--out", XD).status !== 0, "library export: refuses without --private");
    const ex = cli(LD, "export", "Omnisphere", "--private", "--out", XD);
    const exRows = gunzipSync(readFileSync(join(XD, "omnisphere-sound-map.jsonl.gz"))).toString().split("\n").filter(Boolean).map((l) => JSON.parse(l));
    ok(ex.status === 0 && exRows.some((r) => r.name === "Tagged One") && exRows.every((r) => !("tags" in r) && !("description" in r)), `library export: sounds and FX, no tags or descriptions (${exRows.length} rows)`);
    // --with-tags (Leo 2026-11-30, "add them there"): the tag index's tags, category and description go in too.
    writeFileSync(join(LD, "omni-index.json"), JSON.stringify({ plugin: "omni", name: "Omnisphere", vendor: "Spectrasonics", entries: [{ name: "Tagged One", folder: "Test/Pads/Warm", tags: { Mood: ["Dark"] }, description: "a dark pad", source: "files", kind: "patch" }, { name: "Long Clean", folder: "Racks/Test", tags: { Type: ["Reverb"] }, source: "files", kind: "rack" }] }));
    writeFileSync(join(LD, "sound-map.jsonl"), readFileSync(join(LD, "sound-map.jsonl"), "utf8") + JSON.stringify({ ...rec("Tagged One"), folder: "Test/Pads/Warm" }) + "\n");
    const XT = join(tmp, "export-tags"), ext = cli(LD, "export", "Omnisphere", "--private", "--with-tags", "--out", XT);
    const gz = (f) => gunzipSync(readFileSync(join(XT, f))).toString().split("\n").filter(Boolean).map((l) => JSON.parse(l));
    const tagged = gz("omnisphere-sound-map.jsonl.gz").find((r) => r.folder === "Test/Pads/Warm"), fxTagged = gz("omnisphere-fx-map.jsonl.gz").find((r) => r.name === "Long Clean");
    ok(ext.status === 0 && tagged?.tags?.Mood?.[0] === "Dark" && tagged.category === "Pads" && tagged.description === "a dark pad" && fxTagged?.tags?.Type?.[0] === "Reverb" && /1 with tags/.test(ext.stdout),
      `library export --with-tags: tags, category and description from the tag index (${ext.stdout.trim().split("\n")[1] ?? ext.stderr})`);
    const im = cli(LD2, "import", join(XD, "omnisphere-sound-map.jsonl.gz"), join(XD, "omnisphere-fx-map.jsonl.gz"));
    const after = JSON.parse(execFileSync(process.execPath, [CLI, "library", "sounds", "Omnisphere", "closed", "hat", "--json"], { encoding: "utf8", env: { ...process.env, TOGEDA_LIBRARIES: LD2 } }));
    ok(im.status === 0 && after.top[0]?.name === "Tin HiHat Closed" && /added/.test(im.stdout), `library import: another computer's map answers lookups (${im.stdout.trim().split("\n")[0]})`);
  }

  // Batch: one save, one name; history, diff, backups.
  writeFileSync(join(tmp, "bad.txt"), "tempo 90\nnot-a-command x\n");
  ok(fails("batch", P, join(tmp, "bad.txt")) && json("info", P).result.bpm === 120, "a batch with a bad line saves nothing");
  writeFileSync(join(tmp, "ok.txt"), "tempo 96\nsection 2 Verse\n");
  togeda("batch", P, join(tmp, "ok.txt"), "--agent", "Mixer");
  const info = json("info", P).result;
  ok(info.bpm === 96 && info.sections.some((s) => s.name === "Verse"), "batch: every line, one save");
  const hist = togeda("history", P);
  ok(/Mixer: batch of 2/.test(hist) && /test: mix tone --volume -6/.test(hist), "history names each run (<agent>: <what>)");
  ok(/bpm: 120 → 96/.test(togeda("diff", P)), "diff: what the last run changed");
  ok(readdirSync(join(P, "Backups", "Agents")).length >= 3, "a backup before each run (Backups/Agents)");

  // Clips: split, warp, range and stems.
  const clipId = json("info", P).result.tracks.find((t) => t.name === "tone").clips[0].id;
  togeda("warp", P, `#${clipId}`, "on", "--bpm", "120");
  const w = json("bounce", P, join(tmp, "warp.wav")).result;
  ok(Math.abs(w.seconds - 5) < 0.01, `a warped clip follows the tempo (4 s at 120 BPM is 5 s at 96: ${w.seconds} s)`);
  togeda("warp", P, `#${clipId}`, "off");
  const r = json("bounce", P, join(tmp, "range.wav"), "--from", "1", "--to", "2").result;
  ok(Math.abs(r.seconds - 2.5) < 0.01, `a range is its length (bar 1 at 96 BPM: ${r.seconds} s)`);
  togeda("import", P, join(tmp, "high.wav"));
  const stems = json("bounce", P, "--stems").result.files;
  ok(stems.length === 3 && stems.every((f) => existsSync(f.file)), "stems: one file per track");

  // Patterns (Leo 2026-11-28, "remove recs": Togeda's own generators are gone): what's left is material (drummers' takes,
  // lean, saved parts); asking for a rule pattern says to write the part.
  {
    const Y = join(tmp, "Patterns");
    togeda("new", Y);
    ok(/lean .*groove-midi .*e-gmd/s.test(togeda("patterns", "sources")) && !/Togeda rules|Rhythm algorithms/.test(togeda("patterns", "sources")), "patterns sources: drummers and saved parts, no rules or algorithms");
    let said = ""; try { togeda("pattern", Y, "techno"); } catch (e) { said = String(e.stderr ?? e.message); }
    ok(/score --file/.test(said) && fails("arrange", Y, "house"), "a rule pattern or arrange: gone, it says to write the part");
    // The lean source, when this computer has built it (togeda patterns fill lean): a loop with its own notes.
    if (/lean\s+here/.test(togeda("patterns", "sources"))) { const lf = togeda("patterns", "--source", "lean", "--max", "1").split("\n")[0].split(/\s+/)[0]; ok(/notes/.test(togeda("pattern", Y, lf, "--bars", "2", "--at", "5", "--track", "Lean")), `pattern from the lean source (${lf})`); }
  }


  // The score plan (Leo 2026-11-28, "fix" and "do recs" 1 and 4): chords, energy and cues kept in the project, check
  // against them; a saved part played again onto the project's own drum tracks (toms with no track on the Snare).
  {
    const Q = join(tmp, "Score");
    togeda("new", Q); togeda("scale", Q, "F major");
    ok(/chords: 1=Fmaj9 2=Bbmaj9 3=Gsus4 4=A7/.test(togeda("score", Q, "--chords", "Fmaj9 Bbmaj9 Gsus4 A7", "--energy", "1=4 5-6=build 7=9", "--cues", "2.25s=hit")), "score: chords a bar, energy, a cue kept in the project");
    const keys = join(tmp, "keys.json");
    writeFileSync(keys, JSON.stringify({ parts: {
      Keys: { bars: "1-4", pattern: { at: [0.5, 1.5, 2.5, 3.5], pitch: "chord", length: 0.3, velocity: 80 }, notes: [{ at: "2.25s", pitch: "chord", velocity: 120 }] },
      Drums: { role: "drums", at: { "1-4": { at: [0, 1, 2, 3], pitch: 36, velocity: 100 }, "5-6": { at: [0, 0.5, 1, 1.5, 2, 2.5, 3, 3.5], pitch: 38, velocity: [80, 100] },
        "7": { at: [0, 1, 2, 3, 0.5, 1.5, 2.5, 3.5, 0, 2], pitch: [36, 36, 36, 36, 42, 42, 42, 42, 49, 45], velocity: 120 } } } } }));
    togeda("score", Q, "--file", keys, "--keep");
    const ck = json("check", Q).result.plan;
    ok(ck.lines.some((l) => /chords: 4 of 4/.test(l)) && ck.lines.some((l) => /cues: 1 of 1/.test(l)), `check: the chords and the cue (${ck.lines.slice(0, 2).join(" | ")})`);
    togeda("score", Q, "--energy", "1=9 7=2");
    ok(json("check", Q).result.plan.broken.some((b) => /plan goes down/.test(b)), "check: a drop the plan doesn't want is off the plan");
    process.env.TOGEDA_PATTERNS = join(tmp, "patterns");
    ok(/kept/.test(togeda("groove", Q, "save", "my drums", "--tracks", "Drums", "--bars", "7")), "groove save: a part written by hand kept");
    for (const n of ["Kick", "Snare", "Hat"]) togeda("midi-track", Q, n, "--role", "drums");
    togeda("delete", Q, "Drums");
    const placed = togeda("pattern", Q, "my drums", "--at", "9");
    ok(/toms on Snare/.test(placed) && /my drums on Kick/.test(placed) && /crash/.test(placed), `a saved part onto the kit's own tracks: toms on the Snare, no crash track said (${placed.split("\n").slice(-2).join(" | ")})`);
    // A feel on written parts (Leo 2026-11-28, "take 8 i like more"): a part played late on its offbeats, saved, laid on the Hat.
    togeda("midi-track", Q, "Played", "--role", "drums");
    togeda("midi", Q, "Played", "--at", "13", "--bars", "1", "--notes", JSON.stringify([0, 0.5, 1, 1.5, 2, 2.5, 3, 3.5].map((x) => ({ pitch: 42, at: x % 1 ? x + 0.04 : x, length: 0.1, velocity: x % 1 ? 60 : 100 }))));
    togeda("groove", Q, "save", "late hats", "--tracks", "Played", "--bars", "13");
    const hat = json("info", Q).result.tracks.find((t) => t.name === "Hat").clips[0].id;
    const fl = togeda("transform", Q, `#${hat}`, "feel", "--take", "late hats", "--amount", "1");
    const hn = json("bars", Q, "Hat", "9").result;
    ok(/feel of late hats \(its hat\)/.test(fl) && hn.some((n) => Math.abs(n.at * 4 - Math.round(n.at * 4)) > 0.04), `transform feel: a saved part's feel on a written Hat, re-centred (${hn.map((n) => n.at).slice(0, 4).join(", ")})`);
    delete process.env.TOGEDA_PATTERNS;
  }


  // Score files (Leo 2026-11-28, "yes": the agent composes, generators help): parts with bar patterns, notes at cue names
  // and seconds, chords voiced by name, rests, swing; helpers inside (vary).
  {
    const F = join(tmp, "ScoreFile");
    togeda("new", F); togeda("scale", F, "F major");
    for (const n of ["Kick", "Snare", "Hat"]) togeda("midi-track", F, n, "--role", "drums");
    const sf = join(tmp, "score.json");
    writeFileSync(sf, JSON.stringify({
      swing: 62, cues: { land: "4.25s", hits: ["6.25s", "7.25s"] }, chords: ["Fmaj9", "Bbmaj9", "A7b13", "Dm9"],
      voicings: { keys: { Fmaj9: ["E3", "G3", "A3", "C4"] } },
      sections: [{ name: "In", bars: "1-2", energy: 4 }, { name: "Up", bars: "3-4", energy: 9 }],
      parts: {
        Kick: { bars: "1-4", rest: ["2.3-3.1"], pattern: { at: [0, 0.75, 2.5], length: 0.5, velocity: [110, 90, 90] } },
        Snare: { bars: "1-4", pattern: { at: [1, 3], velocity: 100 }, vary: [{ bars: "3-4", ghosts: 1 }] },
        Bass: { bars: "1-4", pattern: { at: [0, 0.75, 2.5, 3.5], pitch: ["root", "root", "root", "fifth"], length: 0.4 } },
        Keys: { voicing: "keys", bars: "1-4", pattern: { at: [0, 1.5], pitch: "chord", length: 0.4 }, notes: [{ at: "hits", pitch: "chord", velocity: 110 }] },
        Lead: { notes: [{ at: "land", pitch: "C5", length: 0.8, velocity: 90 }] },
      },
    }));
    const r = togeda("score", F, "--file", sf);
    const bars = (t, b) => json("bars", F, t, b).result;
    const k1 = bars("Kick", "1").map((n) => n.at), k2 = bars("Kick", "2").map((n) => n.at);
    ok(/5 bars?, \d+ tracks/.test(r) || /bars, \d+ tracks/.test(r), `score --file renders the parts (${r.split("\n")[0]})`);
    ok(k1.length === 3 && Math.abs(k1[1] - 0.81) < 0.001 && k2.length === 2, `bar patterns swung 62% (${k1.join(",")}), the rest before the drop (${k2.join(",")})`);
    ok(JSON.stringify(bars("Keys", "1").filter((n) => n.at === 0).map((n) => n.pitch)) === JSON.stringify(["E3", "G3", "A3", "C4"]), "a chord voiced by name");
    ok(bars("Bass", "1").map((n) => n.pitch).join(" ") === "F1 F1 F1 C2", `the bass on the root with a fifth leading on (${bars("Bass", "1").map((n) => n.pitch).join(" ")})`);
    ok(bars("Keys", "4").some((n) => Math.abs(n.at - 0.5) < 0.01 && n.velocity === 110) && bars("Lead", "3").some((n) => Math.abs(n.at - 0.5) < 0.01 && n.pitch === "C5"), "notes on named cues in seconds (hits, land)");
    ok(bars("Snare", "3").some((n) => n.velocity === 35) && /chords: 1=Fmaj9/.test(togeda("score", F)), "helpers: ghosts on a one-sound Snare; the chords became the plan");
  }

  // Session View scenes headless (Leo 2026-11-28, "ok do it"): from sections, add, a clip in a slot, rename, delete.
  {
    const V = join(tmp, "Scenes");
    togeda("new", V); togeda("import", V, join(tmp, "tone.wav")); togeda("section", V, "1", "Intro"); togeda("section", V, "2", "Drop");
    ok(/made 2 scenes/.test(togeda("scene", V, "from-sections")) && /^1 Intro .*#/.test(togeda("scene", V, "list")), "scene from-sections: a scene per section with the audio there");
    togeda("scene", V, "add", "Extra");
    const cid = json("info", V).result.tracks.find((t) => t.clips.length).clips[0].id;
    ok(/in Extra: /.test(togeda("scene", V, "Extra", "--track", "1", "--clip", `#${cid}`)) && /3 Extra .*#/.test(togeda("scene", V, "list")), "scene: an arrangement clip copied into a slot");
    const before = json("info", V).result.tracks.reduce((n, t) => n + t.clips.length, 0);
    ok(/Drop at 5\.1\.1: 1 clip on the timeline/.test(togeda("scene", V, "Drop", "--to-arrangement", "--at", "5")) && json("info", V).result.tracks.reduce((n, t) => n + t.clips.length, 0) === before + 1, "scene --to-arrangement: the scene's clip committed at bar 5");
    // MIDI in slots (#355): a MIDI track's notes in its section's scene, and back onto the timeline.
    togeda("midi-track", V, "Keys");
    togeda("midi", V, "Keys", "--at", "2", "--bars", "1", "--notes", '[{"pitch":"C3","at":0,"length":1},{"pitch":"E3","at":1,"length":1}]');
    togeda("scene", V, "add", "Keys only");
    const kid = json("info", V).result.tracks.find((t) => t.name === "Keys").clips[0].id;
    ok(/Keys in Keys only: /.test(togeda("scene", V, "Keys only", "--track", "Keys", "--clip", `#${kid}`)) && /1 clip on the timeline/.test(togeda("scene", V, "Keys only", "--to-arrangement", "--at", "9")) && json("bars", V, "Keys", "9").result.length === 2,
      "scene: a MIDI clip in a MIDI track's slot, committed to bar 9 with its notes");
    togeda("scene", V, "delete", "Keys only");
    togeda("scene", V, "rename", "Extra", "Ending"); togeda("scene", V, "delete", "Ending");
    ok(json("scene", V, "list").result.length === 2, "scene rename and delete");
  }

  // Comments with labit's pin manners (Ask Agent): progress, choices with a recommendation, done, suggestions.
  {
    const id = togeda("comment", P, "louder kick?", "--by", "leo").trim().split(" ")[1];
    togeda("reply", P, id, "--progress", "bouncing the verse", "--by", "claude");
    togeda("reply", P, id, "Which way?", "--choice", "Kick up 2 dB", "--hint", "simple", "--choice", "Cut bass at 60 Hz", "--recommend", "B", "--by", "claude");
    let t = JSON.parse(togeda("comments", P, "--all")).find((x) => x.id === id);
    ok(t && !t.resolved && t.replies[0].choices?.join("|") === "A: Kick up 2 dB|B: Cut bass at 60 Hz (recommended)", "reply --choice: choices with the recommended one, the thread stays open");
    togeda("reply", P, id, "Cut 60 Hz on the bass.", "--done", "--by", "claude");
    t = JSON.parse(togeda("comments", P, "--all")).find((x) => x.id === id);
    ok(t?.resolved && t.replies.length === 2, "reply --done answers and resolves");
    const sid = togeda("comment", P, "hats too even", "--at", "1", "--to", "2", "--suggest", "--by", "claude").trim().split(" ")[1];
    ok(JSON.parse(togeda("comments", P)).find((x) => x.id === sid)?.suggestion === true, "comment --suggest: a suggestion to Do It on");
  }

  // compare --deep: section by section, arrangement, groove and low end against a reference.
  {
    clicks(join(tmp, "deep-clicks.wav"), 16, 120);
    const dp = json("compare", P, join(tmp, "deep-clicks.wav"), "--deep").result.deep;
    ok(dp && Array.isArray(dp.sections) && dp.groove.length === 3 && typeof dp.lowEnd.duckAfterBeatDb.mix === "number" && dp.arrangement.bars.length === 2 && (typeof dp.harmony === "string" || typeof dp.harmony?.mix?.barsPerChord === "number"), "compare --deep: sections, arrangement, groove, low end; harmony");
  }

  // The taste ear (Leo 2026-11-28, "do recs as well"): listen, monotony and transitions on a project made here (a
  // drum pattern copied 16 bars, sections), a taste profile from files, taste check, and decisions learned from.
  {
    const E = join(tmp, "Ear"), TD = join(tmp, "taste");
    process.env.TOGEDA_TASTE_DIR = TD;
    togeda("new", E, "--name", "Ear");
    togeda("section", E, "1", "Intro"); togeda("section", E, "9", "Drop");
    const loop = JSON.stringify(Array.from({ length: 16 }, (_, b) => [0, 1, 2, 3].flatMap((q) => [{ pitch: 36, at: b * 4 + q, length: 0.25 }, { pitch: 42, at: b * 4 + q + 0.5, length: 0.25 }, ...(q % 2 ? [{ pitch: 38, at: b * 4 + q, length: 0.25 }] : [])])).flat());
    togeda("midi-track", E, "Drums", "--role", "drums", "--agent", "Claude");
    togeda("midi", E, "Drums", "--at", "1", "--bars", "16", "--notes", loop, "--agent", "Claude");
    togeda("midi-track", E, "Drums 2", "--role", "drums", "--agent", "Claude");
    togeda("midi", E, "Drums 2", "--at", "16", "--bars", "1", "--notes", JSON.stringify([3, 3.25, 3.5, 3.75].map((at) => ({ pitch: 38, at, length: 0.2 }))), "--agent", "Claude");
    const ls = json("listen", E, "--every", "4").result;
    ok(ls.notes.length === 4 && /^1-4 /.test(ls.notes[0]) && ls.sections.length === 2 && ls.transitions.changes === 1 && ls.monotony.repeats.some((r) => r.track === "Drums" && r.toBar - r.fromBar >= 7),
      `listen: a line per 4 bars, the project's sections, its one change, the drums repeated note for note (${ls.monotony.said.slice(0, 1)})`);
    ok(Array.isArray(ls.overall) && ls.overall.some((l) => /^contrast|^tension|^register|^crowded/.test(l)) && ls.overall.some((l) => /^feel/.test(l)),
      `listen: the whole song in lines (${ls.overall.map((l) => l.split(":")[0]).join(", ")})`);
    for (const [n, bpm] of [["r1", 120], ["r2", 126], ["r3", 132]]) clicks(join(tmp, `${n}.wav`), 32, bpm);
    ok(/3 added, 3 songs/.test(togeda("taste", "add", "Clicks", join(tmp, "r1.wav"), join(tmp, "r2.wav"), join(tmp, "r3.wav"))) && existsSync(join(TD, "Clicks.json")), "taste add: three files into a profile (~/.togeda/taste)");
    ok(/introBars/.test(togeda("taste", "show", "Clicks")) && /Clicks\s+3 songs/.test(togeda("taste", "list")), "taste show and list");
    // A link whose player made no sound (Leo 2026-11-29, Envato previews): an error, never a ✓, and no empty song saved.
    {
      const fake = join(tmp, "fake-listen.mjs");
      writeFileSync(fake, `import { writeFileSync } from "node:fs"; const a = process.argv, out = a[a.indexOf("--out") + 1], n = 48000 * 30, b = Buffer.alloc(44 + n * 4);
b.write("RIFF", 0); b.writeUInt32LE(36 + n * 4, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22); b.writeUInt32LE(48000, 24); b.writeUInt32LE(192000, 28); b.writeUInt16LE(4, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 4, 40);
writeFileSync(out, b); console.log(JSON.stringify({ title: "Silent", seconds: 30 }));`);
      const bin = join(tmp, "fake-listen"); writeFileSync(bin, `#!/bin/sh\nexec "${process.execPath}" "${fake}" "$@"\n`); spawnSync("chmod", ["+x", bin]);
      const r = spawnSync(process.execPath, [CLI, "taste", "add", "Silent", "https://example.com/preview.mp3", "--on-request"], { encoding: "utf8", env: { ...process.env, TOGEDA_AGENT: "test", TOGEDA_LISTEN_BIN: bin, TOGEDA_TASTE_DIR: TD } });
      const said = r.stdout + r.stderr;
      ok(/no audio captured/.test(said) && !/sound ✓/.test(said) && !existsSync(join(TD, "Silent.json")), `taste add: a link that played silence says so and saves nothing (${said.trim().split("\n").pop()})`);
    }
    const tc = json("taste", "check", E, "Clicks").result;
    ok(tc.profile === "Clicks" && Array.isArray(tc.outside) && typeof tc.measures === "object", `taste check: where the project falls outside the profile (${tc.outside[0]})`);
    ok(json("compare", E, "--taste", "Clicks").result.taste?.profile === "Clicks", "compare --taste");
    ok(/kept Claude: midi/.test(togeda("taste", "decide", E, "keep")) && /reverted Claude: midi/.test(togeda("taste", "decide", E, "revert")), "taste decide: keep one agent edit, revert another");
    const ln = togeda("taste", "learn", E);
    ok(/2 new decisions measured/.test(ln) && /too few to learn from/.test(ln) && readFileSync(join(TD, "decisions.jsonl"), "utf8").trim().split("\n").length === 2, "taste learn: both measured and logged, nothing learned under 10");
    ok(/too few to rank/.test(togeda("taste", "rank", E, E)), "taste rank: in the order given under 10 decisions");
    ok(fails("taste", "check", E, "Nobody"), "taste check: an unknown profile is an error");
    {
      // Links only ever played (muted players): a stand-in player (no sound at all) that logs when each slot starts and ends.
      const player = join(tmp, "togeda-listen"), log = join(tmp, "players.log");
      writeFileSync(player, `#!/bin/bash
url="$1"; shift
if [ "$1" = "--list" ]; then echo '{"tracks":[{"url":"https://x.bandcamp.com/track/a","title":"A"},{"url":"https://x.bandcamp.com/track/b","title":"B"},{"url":"https://x.bandcamp.com/track/c","title":"C"},{"url":"https://x.bandcamp.com/track/d","title":"D"},{"url":"https://x.bandcamp.com/track/e","title":"E"},{"url":"https://x.bandcamp.com/track/f","title":"F"},{"url":"https://x.bandcamp.com/track/close","title":"Close"}]}'; exit 0; fi
while [ $# -gt 0 ]; do case "$1" in --out) out="$2";; --slot) slot="$2";; esac; shift; done
echo "start $slot $url" >> ${JSON.stringify(log)}
case "$url" in *close*) sleep 3; echo '{"error":"closed"}'; exit 3;; esac
cp ${JSON.stringify(join(tmp, "r1.wav"))} "$out"; echo "togeda-listen: early" >&2; sleep 1
echo "end $slot $url" >> ${JSON.stringify(log)}
echo "{\\"title\\":\\"Track \${url: -1}\\",\\"seconds\\":32,\\"speed\\":2,\\"silent\\":true,\\"rate\\":48000}"
`, { mode: 0o755 });
      Object.assign(process.env, { TOGEDA_LISTEN_BIN: player });
      const pl = togeda("taste", "add", "Played", "https://x.bandcamp.com/album/fake", "--on-request", "--players", "3");
      const lines = readFileSync(log, "utf8").trim().split("\n");
      let now = 0, most = 0;
      for (const l of lines) { now += l.startsWith("start") ? 1 : -1; most = Math.max(most, now); }
      ok(/Track a: played silently, whole/.test(pl) && most === 3 && /not played \(stopped\)|Track f/.test(pl), `players: an album's tracks, 3 at once (${most}), whole tracks, closing a player stops the run`);
      ok(/measured before .*not played again|measured again from its kept numbers/.test(togeda("taste", "add", "Played", "https://x.bandcamp.com/track/a", "--on-request")), "players: a track played once ever (measured again from its kept numbers)");
      ok(fails("taste", "add", "Played", "https://x.bandcamp.com/track/z"), "links: only on request (--on-request)");
      delete process.env.TOGEDA_LISTEN_BIN;
    }
    delete process.env.TOGEDA_TASTE_DIR;
  }

  // A/B at equal loudness, and an EQ match (Mac, the plug-in host): both against the clicks reference.
  {
    const ab = JSON.parse(togeda("ab", P, join(tmp, "deep-clicks.wav")));
    ok(existsSync(ab.file) && existsSync(ab.file.replace(/\.wav$/, " - A.wav")) && ab.loudness.both === -16, "ab: A, B, A, B at -16 LUFS, and A and B apart");
    const hostHere = ["build-bridge", "build"].some((d) => existsSync(join(HERE, "..", "..", d, "daw-bridge-headless")));
    if (process.platform === "darwin" && hostHere) ok(/EQ match to deep-clicks\.wav on Main|already within 2 dB/.test(togeda("match", P, join(tmp, "deep-clicks.wav"))), "match: an AUNBandEQ on Main from the band differences");
  }

  // Headless speed recs 1, 3, 4: a running serve takes the launcher's commands; a bounce again reuses unchanged
  // chains' prints (Mac, the plug-in host); a file's music is read once.
  {
    const hostHere = ["build-bridge", "build"].some((d) => existsSync(join(HERE, "..", "..", d, "daw-bridge-headless")));
    if (process.platform === "darwin" && hostHere) {
      const quiet = { ...process.env, TOGEDA_AGENT: "test", TOGEDA_NO_SERVE: "1", TOGEDA_DEBUG: "1" };
      const debugBounce = () => spawnSync(process.execPath, [CLI, "bounce", P, join(tmp, "cache.wav")], { encoding: "utf8", env: quiet }).stderr;
      togeda("fx", P, "main", "add", "AUDelay");
      debugBounce();
      ok(/chains from the print cache/.test(debugBounce()), "bounce again: unchanged chains' prints reused");
    }
    const a = togeda("music", join(tmp, "deep-clicks.wav"), "--json"), b = togeda("music", join(tmp, "deep-clicks.wav"), "--json");
    ok(a === b, "music on the same file twice: the same answer (the second from the cache)");
    const serve = spawn(process.execPath, [CLI, "serve", "--port", "0"], { env: { ...process.env, TOGEDA_AGENT: "test" }, stdio: ["ignore", "pipe", "pipe"] });
    try {
      await new Promise((r, no) => { serve.stdout.on("data", (d) => { if (String(d).includes("togeda serve on")) r(); }); setTimeout(() => no(new Error("serve didn't start")), 15000); });
      const through = { ...process.env, TOGEDA_AGENT: "test" };
      delete through.TOGEDA_NO_SERVE;
      const handed = spawnSync(process.execPath, [CLI, "info", P], { encoding: "utf8", env: { ...through, TOGEDA_DEBUG: "1" } });
      const here = spawnSync(process.execPath, [CLI, "info", P], { encoding: "utf8", env: { ...process.env, TOGEDA_AGENT: "test", TOGEDA_NO_SERVE: "1" } });
      ok(handed.status === 0 && handed.stdout === here.stdout, "with serve running, a command gives the same answer through it");
      const bad = spawnSync(process.execPath, [CLI, "nosuch", P], { encoding: "utf8", env: through });
      ok(bad.status === 1 && /no command/.test(bad.stderr), "an error through serve still fails, on stderr");
    } finally { serve.kill(); }
  }

  // Find similar (Leo 2026-11-28): in a folder of a tone, a louder tone, a chord and clicks, the tone's closest is the louder tone.
  {
    const dir = join(tmp, "Similar");
    mkdirSync(dir, { recursive: true });
    wav(join(dir, "tone-a.wav"), 4, 220, 0.3); wav(join(dir, "tone-b.wav"), 4, 220, 0.6); chord(join(dir, "chord.wav"), 4, [262, 330, 392]); clicks(join(dir, "clicks.wav"), 4, 120);
    const sim = JSON.parse(togeda("similar", join(dir, "tone-a.wav"), "--in", dir, "--json"));
    ok(sim.closest[0].file.endsWith("tone-b.wav") && sim.closest.at(-1).file.endsWith("clicks.wav"), `similar: the same tone louder first, clicks last (${sim.closest.map((x) => x.file.split("/").pop()).join(", ")})`);
  }

  // Sends, section edits, exports (Leo 2026-11-28, "do recs, 9, 10").
  {
    const X = join(tmp, "Edits");
    togeda("new", X);
    togeda("import", X, join(tmp, "tone.wav"));
    togeda("return", X);
    ok(/A Return: -9 dB pre/.test(togeda("send", X, "tone", "A", "-9", "--pre")), "send: a track's send to a return, pre-fader");
    // The tone is 4 s: 2 bars at 120. A verse of a bar, a chorus of a bar.
    togeda("section", X, "1", "Verse"); togeda("section", X, "2", "Chorus");
    const after = togeda("section", X, "Chorus", "duplicate");
    ok(/Chorus\s+bar 2\.1\.1[\s\S]*Chorus\s+bar 3\.1\.1/.test(after) && json("info", X).result.tracks.find((t) => t.name === "tone").clips.length >= 2, "section duplicate: the chorus and its audio again right after it");
    togeda("section", X, "Verse", "move", "--to", "end");
    ok(/1 Chorus[\s\S]*Verse/.test(togeda("section", X, "list")), "section move --to end: the verse after the choruses");
    const dp = JSON.parse(togeda("export", X, "--dawproject"));
    ok(existsSync(dp.file) && dp.audioFiles === 1, "export --dawproject: a .dawproject with its audio");
    if (process.platform === "darwin") { const m4 = JSON.parse(togeda("export", X, "--m4a")); ok(existsSync(m4.file) && readFileSync(m4.file).includes(Buffer.from("ftyp")), "export --m4a: an M4A of the mix"); }
  }

  // Plug-ins printed by the headless plug-in host (its built-in Test Gain at 0.25: half the level).
  const host = ["build-bridge", "build"].map((d) => join(HERE, "..", "..", d, process.platform === "win32" ? "daw-bridge-headless.exe" : "daw-bridge-headless")).find((p) => existsSync(p));
  if (host) {
    const G = join(tmp, "Gain");
    togeda("new", G);
    togeda("import", G, join(tmp, "tone.wav"));
    togeda("fx", G, "tone", "add", "Test:Bridge:Gain:1");
    ok(/gain\s+Gain/.test(togeda("fx", G, "tone", "show", "1")), "fx add reads the plug-in's parameter names from the plug-in host");
    togeda("fx", G, "tone", "param", "1", "gain", "0.25");
    const pb = json("bounce", G, join(tmp, "gain.wav")).result;
    const printed = samples(join(tmp, "gain.wav"));
    ok(pb.plugins === "printed (plug-in host)" && Math.abs(peakOf(printed) / peakOf(src) - 0.5) < 0.002, `plug-ins printed by the host (Test Gain 0.5x: ${(peakOf(printed) / peakOf(src)).toFixed(3)})`);
    // Plug-in libraries (on request): the test plug-in's two presets, mapped, found, then forgotten.
    const mapped = togeda("library", "map", "Test:Bridge:Gain:1");
    ok(/2 sounds mapped \(2 load by name/.test(mapped) && /found/.test(togeda("library", "search", "--plugin", "Test Gain")), "library map and search: a plug-in's own presets");
    togeda("library", "forget", "Test Gain");
    togeda("fx", G, "tone", "bypass", "1", "on");
    json("bounce", G, join(tmp, "byp.wav"));
    ok(samples(join(tmp, "byp.wav")).every((v, i) => v === src[i]), "a bypassed plug-in leaves the audio as it was");
    // Plug-in automation (Leo 2026-11-28): Test Gain's gain from 0 at bar 1 to 0.5 at bar 2 (2 s at 120), then held: the host plays the lane.
    togeda("fx", G, "tone", "bypass", "1", "off");
    togeda("auto", G, "tone", "1/gain", "1=0", "2=0.5");
    ok(/Test Gain\/[Gg]ain: 1\.1\.1=0 2\.1\.1=0\.5/.test(togeda("auto", G, "tone")), "auto: a plug-in parameter's lane, listed by plug-in and parameter");
    // Shapes (electronic rec 8): a duck on every beat of bar 3 is 4 dips back to the fader, one edit.
    togeda("auto", G, "tone", "vol", "--shape", "duck", "--from", "3", "--to", "4");
    const duck = togeda("auto", G, "tone", "vol");
    ok((duck.match(/=-8/g) ?? []).length === 4 && /4\.1\.1=0/.test(duck), `auto --shape duck: four dips of 8 dB in bar 3 (${duck.slice(0, 80)}…)`);
    togeda("auto", G, "tone", "vol", "--clear");
    json("bounce", G, join(tmp, "auto.wav"));
    const au = samples(join(tmp, "auto.wav")), win = (s) => { let p = 0; for (let i = Math.round(s * 48000); i < Math.round(s * 48000) + 480; i++) p = Math.max(p, Math.abs(au[2 * i])); return p / peakOf(src); };  // interleaved: frame i is au[2i]
    ok(win(0.02) < 0.03 && Math.abs(win(1) - 0.5) < 0.03 && Math.abs(win(3) - 1) < 0.01, `plug-in automation printed: ${[0.02, 1, 3].map((t) => win(t).toFixed(2)).join(", ")} of the source at 0, 1, 3 s`);
  } else console.log("skip printed plug-ins (no daw-bridge-headless)");

  // A template: tracks, mix and plug-ins, no audio.
  const T = join(tmp, "Template");
  togeda("new", T, "--from", P, "--sections");
  const tp = json("info", T).result;
  ok(tp.tracks.map((t) => t.name).join() === json("info", P).result.tracks.map((t) => t.name).join() && tp.tracks.every((t) => !t.clips.length) && !tp.files.length
    && tp.bpm === json("info", P).result.bpm && tp.sections.length === json("info", P).result.sections.length, "new --from: the tracks, tempo and sections, no audio");

  // A video (Mac): rate, cuts, a still per shot; cuts as bars, the project's picture, sections at the cuts.
  const picBin = join(HERE, "..", "..", "build-bridge", "togeda-picture");
  if (process.platform === "darwin" && existsSync(picBin)) {
    const V = join(tmp, "Film");
    togeda("new", V);
    const pv = json("picture", join(HERE, "fixtures", "picture-h264-pcm.mov"), "--frames", join(tmp, "stills"), "--to", V, "--attach", "--markers").result;
    const vi = json("info", V).result;
    ok(pv.cuts.length === 2 && Math.abs(pv.cuts[0].at - 2.002) < 0.05 && pv.frames.length === 3 && vi.sections.length === 3, `picture: cuts (${pv.cuts.map((c) => c.at).join(", ")} s), stills, sections at the cuts`);
  } else console.log("skip picture (Mac with togeda-picture only)");

  // Analyze, compare, level.
  const a = json("analyze", P).result;
  ok(a.lufs !== null && a.balance.highPercent > 5 && a.balance.lowPercent > 5 && a.tracks.length === 3, "analyze: loudness, balance, tracks");
  wav(join(tmp, "ref.wav"), 4, 220, 0.9);
  const c = json("compare", P, join(tmp, "ref.wav")).result;
  ok(c.lufs[2] < 0 && c.summary.some((x) => /quieter/.test(x)), "compare: quieter than a louder reference");
  // compare, further: ten bands, dynamics, streaming, several references, itself before the last run, key and tempo.
  wav(join(tmp, "ref2.wav"), 4, 220, 0.3);
  const c2 = json("compare", P, join(tmp, "ref.wav"), join(tmp, "ref2.wav")).result;
  ok(/average of 2/.test(c2.comparedWith) && c2.bands.length === 10 && c2.plrDb.length === 3 && c2.streaming?.spotify && Array.isArray(c2.suggested), "compare: two references averaged, ten bands, dynamics, streaming, suggestions");
  chord(join(tmp, "am.wav"), 6, [220, 261.63, 329.63]);
  clicks(join(tmp, "clicks.wav"), 16, 120);
  const ck = json("compare", P, join(tmp, "am.wav")).result, bt = json("compare", P, join(tmp, "clicks.wav")).result;
  ok(ck.key.reference[0] === "Am" || ck.key.reference[0] === "C", `the reference's key (A minor triad: ${ck.key.reference[0]})`);
  ok(bt.tempo.reference[0] !== null && Math.abs(bt.tempo.reference[0] - 120) < 2, `the reference's tempo (clicks at 120: ${bt.tempo.reference[0]})`);
  togeda("level", P, "--target", "-24");
  const after = json("analyze", P).result.tracks.filter((t) => t.lufs !== null);
  // A reference as music: chords by bar, sections, tempo; its sections into a project; the brief in Notes.
  {
    const sr = 48000, beat = sr / 2, bar = beat * 4;
    const tri = (root, minor) => [root / 2, (root / 2) * 2 ** ((minor ? 3 : 4) / 12), (root / 2) * 2 ** (7 / 12), root / 4];
    const A = 440, F = 349.23, C = 261.63, G = 392;
    const plan = [[A, 1], [F, 0], [C, 0], [G, 0], [A, 1], [F, 0], [C, 0], [G, 0], [F, 0], [G, 0], [C, 0], [A, 1], [F, 0], [G, 0], [C, 0], [A, 1]];
    const frames = plan.length * bar, b = Buffer.alloc(44 + frames * 6);
    b.write("RIFF", 0); b.writeUInt32LE(36 + frames * 6, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
    b.writeUInt32LE(sr, 24); b.writeUInt32LE(sr * 6, 28); b.writeUInt16LE(6, 32); b.writeUInt16LE(24, 34); b.write("data", 36); b.writeUInt32LE(frames * 6, 40);
    plan.forEach(([root, minor], n) => {
      const fr = tri(root, minor), amp = n >= 8 ? 0.6 : 0.25;
      for (let i = 0; i < bar; i++) {
        const k = i % beat, v = fr.reduce((x, f) => x + Math.sin((2 * Math.PI * f * i) / sr), 0) * (amp / 4) + Math.sin((2 * Math.PI * 1500 * k) / sr) * Math.exp(-k / 200) * 0.3;
        const q = Math.round(Math.max(-1, Math.min(1, v)) * 8388607);
        for (let c = 0; c < 2; c++) b.writeIntLE(q, 44 + (n * bar + i) * 6 + c * 3, 3);
      }
    });
    writeFileSync(join(tmp, "prog.wav"), b);
    const mu = json("music", join(tmp, "prog.wav")).result;
    const want = ["Am", "F", "C", "G", "Am", "F", "C", "G", "F", "G", "C", "Am"];
    const hit = want.filter((c, i) => mu.chords[i] === c).length;
    ok(Math.abs(mu.bpm - 120) < 1 && hit >= 10, `music: tempo ${mu.bpm} and chords by bar (${hit} of 12 right: ${mu.chords.slice(0, 12).join(" ")})`);
    ok(mu.sections.length >= 2, `music: sections (${mu.sections.join(" · ")})`);
    const Cp = join(tmp, "Compose");
    togeda("new", Cp);
    togeda("music", join(tmp, "prog.wav"), "--sections-to", Cp);
    ok(json("info", Cp).result.sections.length >= 2, "music --sections-to: the reference's sections in the project");
    // MIDI in bounce (the piano roll's test tone): a clip of Am then F is heard as Am | F.
    togeda("midi-track", Cp, "Keys");
    togeda("midi", Cp, "Keys", "--at", "1", "--bars", "2", "--notes", JSON.stringify([["A3", 0], ["C4", 0], ["E4", 0], ["F3", 4], ["A3", 4], ["C4", 4]].map(([pitch, at]) => ({ pitch, at, length: 4 }))));
    const mb = json("bounce", Cp, join(tmp, "midi.wav"), "--to", "3").result;
    const heard = json("music", join(tmp, "midi.wav")).result.chords.slice(0, 2).join(" ");
    ok(mb.lufs !== null && heard === "Am F", `MIDI notes in bounce (heard: ${heard})`);
    // A skeleton from the reference: tempo, sections, MIDI tracks of chords, bass, drums and the top line.
    const Sk = join(tmp, "Skeleton");
    togeda("new", Sk);
    const built = json("music", join(tmp, "prog.wav"), "--build", Sk).result.built ?? [];
    const sk = json("info", Sk).result;
    ok(built.some((x) => x.startsWith("Chords")) && sk.tracks.filter((t) => t.midi).length >= 2 && sk.sections.length >= 2 && sk.bpm === 120, `music --build: a skeleton (${built.join(", ")})`);
    togeda("brief", Cp, "Like prog.wav: 120 BPM, Am F C G");
    togeda("brief", Cp, "--add", "Mood: bright");
    ok(/Am F C G[\s\S]*Mood: bright/.test(togeda("brief", Cp)), "brief: the plan in the project's Notes");
  }
  const self = json("compare", P, "--before").result;
  ok(/before the last run/.test(self.comparedWith) && self.lufs[2] !== 0, "compare --before: the mix against itself before the last run (level)");
  ok(after.every((t) => Math.abs(t.lufs - -24) < 0.6), `level: every track at the target (${after.map((t) => t.lufs).join(", ")})`);

  // serve: a command over HTTP; watch: a change by someone else.
  const port = 47880 + Math.floor(Math.random() * 50);
  const srv = spawn(process.execPath, [CLI, "serve", "--port", String(port)], { stdio: "ignore" });
  let up = false;
  for (let i = 0; i < 50 && !up; i++) { await new Promise((ok2) => setTimeout(ok2, 100)); up = await fetch(`http://127.0.0.1:${port}`, { method: "POST", body: '["help"]' }).then((x) => x.ok, () => false); }
  const res = await fetch(`http://127.0.0.1:${port}`, { method: "POST", body: JSON.stringify(["tempo", P, "100", "--json"]) }).then((x) => x.json());
  ok(res.ok && json("info", P).result.bpm === 100, "serve: a command over HTTP, saved to the file");
  srv.kill();
  const watcher = spawn(process.execPath, [CLI, "watch", P, "--once", "--json", "--timeout", "15"], { stdio: ["ignore", "pipe", "ignore"] });
  let seen = "";
  watcher.stdout.on("data", (x) => { seen += x; });
  await new Promise((ok2) => setTimeout(ok2, 800));
  togeda("section", P, "3", "Chorus", "--agent", "Watcher");
  await new Promise((ok2) => watcher.on("exit", ok2));
  ok(/Watcher/.test(seen) && /Chorus/.test(seen), "watch: the next change and who made it");

  // Copy Link for Agent (web/src/agentLink.ts): the link works wherever a project folder does, found through the
  // app's song-folders.json, else by the id in each folder's .togeda; a share link or an unknown id says what to do.
  {
    const id = JSON.parse(execFileSync("unzip", ["-p", join(P, readdirSync(P).find((n) => n.endsWith(".togeda"))), "togeda.json"], { encoding: "utf8" })).project;
    const data = join(tmp, "app-data"); mkdirSync(data, { recursive: true });
    const env = { ...process.env, TOGEDA_AGENT: "test", TOGEDA_SONGS: join(P, ".."), DAW_BRIDGE_DATA: data };
    const viaLink = (...args) => spawnSync(process.execPath, [CLI, ...args], { encoding: "utf8", env });
    const link = `togeda://project/${id}/Some-Name`;
    ok(viaLink("info", link).stdout.includes(".togeda"), "a project link finds its folder by the id in its .togeda");
    writeFileSync(join(data, "song-folders.json"), JSON.stringify({ [id]: { folder: P.split(/[\\/]/).pop(), name: "x" } }));
    ok(viaLink("info", `https://studio.togeda.app/p/${id}`).status === 0, "…and the project's studio address, through the app's song-folders.json");
    ok(viaLink("section", link, "9", "Linked", "--agent", "Linker").status === 0 && /Linked/.test(togeda("info", P)), "…and a write through the link lands in the folder");
    const missing = viaLink("info", "togeda://project/nothing-here-1234");
    ok(missing.status !== 0 && /open it in the Togeda app/.test(missing.stderr + missing.stdout), "an unknown project says to open it in the app");
    const share = viaLink("info", "https://studio.togeda.app/p/night-drive/ABCDEFGHabcdefgh");
    ok(share.status !== 0 && /Copy Link for Agent/.test(share.stderr + share.stdout), "a share link says to use Copy Link for Agent");
  }

  // The open window (Mac app, local build): an agent's edit comes in, with a version and the agent shown.
  if (process.env.TOGEDA_APP) {
    const A = join(HERE, "agent", "togeda-agent.mjs"), name = `e2e-${process.pid}`;
    const agent = (...args) => execFileSync(process.execPath, [A, ...args, "--name", name], { encoding: "utf8" }).trim();
    try {
      agent("start");
      const home = process.env.TOGEDA_AGENTS ?? join((await import("node:os")).homedir(), ".togeda-agents");
      const W = join(home, name, "Music", "Togeda", "Demo Song");
      for (let i = 0; i < 60 && !existsSync(join(W, "Demo Song.togeda")); i++) await new Promise((ok2) => setTimeout(ok2, 500));
      await new Promise((ok2) => setTimeout(ok2, 1500));
      togeda("tempo", W, "101", "--agent", "Claude");
      let bpm = 0;
      for (let i = 0; i < 40 && bpm !== 101; i++) { await new Promise((ok2) => setTimeout(ok2, 250)); bpm = JSON.parse(agent("eval", "window.togedaAgent.project().bpm")); }
      ok(bpm === 101, "the open window brings an agent's edit in");
      const shown = JSON.parse(agent("eval", "!!document.querySelector('#agent-Claude')"));
      ok(shown, "…and shows the agent in the toolbar");
      // Through the inbox (one writer): the window wrote the file itself.
      ok(!existsSync(join(W, ".togeda-inbox")) || readdirSync(join(W, ".togeda-inbox")).length === 0, "…through the window's inbox, nothing left in it");
      // An edit in the window an agent reads at once, before the window's own save (4 s after edits stop).
      agent("eval", "(__arrange.model.setTempo(97), __arrange.model.doc.commit(), true)");
      ok(/\b97 BPM\b/.test(togeda("info", W)), "an agent reads the window's unsaved edit");
    } finally { try { agent("quit"); } catch { /* gone */ } rmSync(join((await import("node:os")).homedir(), ".togeda-agents", name), { recursive: true, force: true }); }
  } else console.log("skip the open window (no TOGEDA_APP)");
} catch (e) {
  ok(false, `threw: ${e.message}`);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

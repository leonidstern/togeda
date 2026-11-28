// The headless command line for agents (scripts/headless/togeda.ts, docs/dev/agents.md),
// end to end on a project folder made here:
//
// - new, import, edits, batch, --dry-run, --json, diff, history, backups;
// - bounce: one track at unity is its file, sample for sample; -6 dB is half;
//   a mute is silence; a range is its length; stems; a warped clip's length;
// - analyze, compare, level, serve, watch;
// - with TOGEDA_APP (the Mac app, a local build): the open window brings an
//   agent's edit in, with a version named after it, and shows the agent.
//
//   node web/scripts/headless-e2e.mjs        (togeda-render built in build-bridge/ or build/)
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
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

  // Patterns (Leo 2026-11-28, "groove midi plus rules"): a rule pattern in the project's key, a fill, a bassline.
  {
    const Y = join(tmp, "Patterns");
    togeda("new", Y);
    togeda("scale", Y, "F minor");
    ok(/techno on Drums at 1\.1\.1, 4 bars, 104 notes/.test(togeda("pattern", Y, "techno", "--bars", "4")), "pattern: 4 bars of techno drums on a new Drums track");
    const bass = json("pattern", Y, "bass-offbeat", "--bars", "1").result;
    const notes = json("info", Y).result.tracks.find((t) => t.name === "Bass").clips[0].notes;
    ok(/4 notes/.test(bass) && notes === 4, "pattern bass-offbeat: four offbeat roots in F minor");
    ok(/arp-up/.test(togeda("patterns", "arp")) && fails("pattern", Y, "no-such-pattern"), "patterns lists them; an unknown one fails");
    // Rhythm algorithms: Euclidean 4 on the kick, E(2,16) moved to the backbeat, every 2nd step on the hats: 4 + 2 + 8 notes a bar.
    ok(/1 bar, 14 notes/.test(togeda("pattern", Y, "algo", "--kick", "e4", "--snare", "e2+4", "--hats", "n2", "--bars", "1", "--at", "3")), "pattern algo: Euclidean, rotated and every-n parts");
    // The lean source, when this computer has built it (togeda patterns fill lean): a loop with its own notes.
    if (/lean\s+here/.test(togeda("patterns", "sources"))) { const lf = togeda("patterns", "--source", "lean", "--max", "1").split("\n")[0].split(/\s+/)[0]; ok(/notes/.test(togeda("pattern", Y, lf, "--bars", "2", "--at", "5", "--track", "Lean")), `pattern from the lean source (${lf})`); }
    // A whole song, variations, pitched generators (Leo 2026-11-28, "do recs").
    const Z = join(tmp, "Arranged");
    togeda("new", Z);
    const arr = togeda("arrange", Z, "house", "--key", "A minor", "--bpm");
    const zi = json("info", Z).result;
    ok(/house at 124 BPM, 4\/4, 88 bars/.test(arr) && zi.bpm === 124 && zi.sections.length === 7 && ["Drums", "Bass", "Chords", "Arp"].every((n) => zi.tracks.some((t) => t.name === n)), "arrange house: 7 sections, 88 bars, drums, bass, chords, arps");
    // Free time (Leo 2026-11-28, "make it time independent"): the project's tempo kept, 7/8, a written form.
    const W = join(tmp, "Free");
    togeda("new", W); togeda("tempo", W, "97");
    const fr = togeda("arrange", W, "techno", "--sig", "7/8", "--form", "intro 4, groove 8, break 2, drop 8 high, outro 4");
    ok(/at 97 BPM .*7\/8, 26 bars/.test(fr) && json("info", W).result.bpm === 97, "arrange keeps the project's tempo, takes 7/8 and a written form");
    ok(/1 bar, 14 notes/.test(togeda("pattern", W, "algo", "--kick", "e5", "--snare", "e2+3", "--hats", "n2", "--bars", "1", "--at", "30", "--track", "X")), "algo in 7/8: 14 steps a bar");
    const dropDrums = zi.tracks.find((t) => t.name === "Drums").clips[2];
    ok(/notes → \d+/.test(togeda("vary", Z, `#${dropDrums.id}`, "--busier", "0.3", "--bar", "4")), "vary: a clip made busier in one bar");
    ok(/bass-in-gaps on Bass 2 at 25\.1\.1, 4 bars, \d+ notes/.test(togeda("pattern", Z, "bass-in-gaps", "--at", "25", "--bars", "4", "--track", "Bass 2")), "pattern bass-in-gaps: a bass in the kick's gaps from the Drums track");
    ok(/melody on Lead at 1\.1\.1, 4 bars, \d+ notes/.test(togeda("pattern", Z, "melody", "--bars", "4", "--track", "Lead")), "pattern melody: a motif tune in the key");
    ok(/algo on Drums at 4\.1\.1, 1 bar, 14 notes/.test(togeda("pattern", Y, "algo", "--style", "house", "--bars", "1", "--at", "4")), "pattern algo --style house: Togeda's own house rows");
  }

  // The score plan (Leo 2026-11-28, "fix" and "do recs" 1-4): chords, energy and cues every generator follows,
  // builds that climb into the fullest drop, a player's velocities, the project's own drum tracks, takes, saved
  // parts, and check against the plan.
  {
    const Q = join(tmp, "Score");
    togeda("new", Q); togeda("scale", Q, "F major");
    for (const n of ["Kick", "Snare", "Hat"]) togeda("midi-track", Q, n, "--role", "drums");
    ok(/chords: 1=Fmaj9 2=Bbmaj9 3=Gsus4 4=A7/.test(togeda("score", Q, "--chords", "Fmaj9 Bbmaj9 Gsus4 A7", "--energy", "1=4 5-6=build 7=9", "--cues", "2.25s=hit")), "score: chords a bar, energy, a cue kept in the project");
    const st = togeda("pattern", Q, "stabs", "--bars", "4", "--track", "Keys");
    const hb = json("check", Q).result.plan.lines.find((l) => /^chords/.test(l));
    ok(/follows the plan: chords, energy, 1 cue/.test(st) && /4 of 4 bars/.test(hb), `pattern stabs follows the plan's chords (${hb})`);
    const keys = json("bars", Q, "Keys", "1-4").result;
    ok(new Set(keys.map((n) => n.velocity)).size > 3 && keys.some((n) => Math.abs(n.at - 4.5) < 0.01 && n.velocity >= 118), "stabs: velocities vary, a loud stab on the cue (2.25 s, beat 4.5)");
    ok(new Set(json("bars", Q, (togeda("pattern", Q, "stabs", "--bars", "1", "--at", "9", "--track", "Flat", "--straight"), "Flat"), "9").result.map((n) => n.velocity)).size === 1, "--straight: one velocity");
    const fill = togeda("pattern", Q, "techno-fill", "--bars", "1", "--at", "8");
    ok(/toms on Snare/.test(fill) && !json("info", Q).result.tracks.some((t) => /drums|tom/i.test(t.name)), "a fill on a kit with no toms: onto the kit's own tracks, toms on the Snare, said");
    togeda("pattern", Q, "garage-build", "--bars", "2", "--at", "5", "--straight");
    togeda("pattern", Q, "garage-drop", "--bars", "1", "--at", "7", "--straight");
    const inBar = (b) => ["Kick", "Snare", "Hat"].flatMap((t) => json("bars", Q, t, String(b)).result);
    const loud = (ns) => ns.reduce((a, n) => a + n.velocity, 0) / Math.max(1, ns.length);
    ok(inBar(7).length > inBar(6).length && loud(inBar(6)) > loud(inBar(5)), `a build climbs (bar 5 ${Math.round(loud(inBar(5)))} → bar 6 ${Math.round(loud(inBar(6)))} loud) into the fullest drop (${inBar(6).length} → ${inBar(7).length} notes)`);
    const ck = json("check", Q).result.plan;
    ok(ck && ck.lines.some((l) => /cues: 1 of 1/.test(l)), `check: the cue has a hit (${ck?.lines.join(" | ")})`);
    togeda("score", Q, "--energy", "1=9 7=2");
    ok(json("check", Q).result.plan.broken.some((b) => /plan goes down/.test(b)), "check: a drop the plan doesn't want is off the plan");
    const tk = togeda("pattern", Q, "arp-up", "--bars", "2", "--at", "11", "--track", "Arp", "--takes", "3");
    ok(/\+2 takes/.test(tk), "pattern --takes 3: two more takes kept as alternatives");
    process.env.TOGEDA_PATTERNS = join(tmp, "patterns");
    ok(/kept/.test(togeda("groove", Q, "save", "my keys", "--tracks", "Keys", "--bars", "1-4")) && /my keys on Keys 2 at 13\.1\.1, 4 bars/.test(togeda("pattern", Q, "my keys", "--at", "13", "--track", "Keys 2")), "groove save: a part kept and played again as a pattern");
    delete process.env.TOGEDA_PATTERNS;
  }

  // Score files (Leo 2026-11-28, "yes": the agent composes, generators help): parts with bar patterns, notes at cue names
  // and seconds, chords voiced by name, rests, swing; helpers inside (vary, a generated fill onto the kit, takes).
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
        Snare: { bars: "1-4", pattern: { at: [1, 3], velocity: 100 }, vary: [{ bars: "3-4", ghosts: 1 }], generate: [{ pattern: "techno-fill", at: "4.1", bars: 1 }] },
        Bass: { bars: "1-4", pattern: { at: [0, 0.75, 2.5, 3.5], pitch: ["root", "root", "root", "fifth"], length: 0.4 } },
        Keys: { voicing: "keys", bars: "1-4", pattern: { at: [0, 1.5], pitch: "chord", length: 0.4 }, notes: [{ at: "hits", pitch: "chord", velocity: 110 }] },
        Lead: { notes: [{ at: "land", pitch: "C5", length: 0.8, velocity: 90 }], generate: [{ pattern: "melody", at: 9, bars: 2, takes: 3 }] },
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
    ok(bars("Snare", "3").some((n) => n.velocity === 35) && bars("Snare", "4").length > 4 && /toms on Snare/.test(r), "helpers: ghosts on a one-sound Snare, a generated fill onto the kit (toms on the Snare)");
    ok(/Lead: .*\(\+2 takes\)/.test(r) && /chords: 1=Fmaj9/.test(togeda("score", F)), "a generated melody with two more takes; the chords became the plan");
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
    togeda("pattern", E, "techno", "--bars", "16", "--agent", "Claude");
    togeda("pattern", E, "techno-fill", "--at", "16", "--bars", "1", "--track", "Drums 2", "--agent", "Claude");
    const ls = json("listen", E, "--every", "4").result;
    ok(ls.notes.length === 4 && /^1-4 /.test(ls.notes[0]) && ls.sections.length === 2 && ls.transitions.changes === 1 && ls.monotony.repeats.some((r) => r.track === "Drums" && r.toBar - r.fromBar >= 7),
      `listen: a line per 4 bars, the project's sections, its one change, the drums repeated note for note (${ls.monotony.said.slice(0, 1)})`);
    ok(Array.isArray(ls.overall) && ls.overall.some((l) => /^contrast|^tension|^register|^crowded/.test(l)) && ls.overall.some((l) => /^feel/.test(l)),
      `listen: the whole song in lines (${ls.overall.map((l) => l.split(":")[0]).join(", ")})`);
    for (const [n, bpm] of [["r1", 120], ["r2", 126], ["r3", 132]]) clicks(join(tmp, `${n}.wav`), 32, bpm);
    ok(/3 added, 3 songs/.test(togeda("taste", "add", "Clicks", join(tmp, "r1.wav"), join(tmp, "r2.wav"), join(tmp, "r3.wav"))) && existsSync(join(TD, "Clicks.json")), "taste add: three files into a profile (~/.togeda/taste)");
    ok(/introBars/.test(togeda("taste", "show", "Clicks")) && /Clicks\s+3 songs/.test(togeda("taste", "list")), "taste show and list");
    const tc = json("taste", "check", E, "Clicks").result;
    ok(tc.profile === "Clicks" && Array.isArray(tc.outside) && typeof tc.measures === "object", `taste check: where the project falls outside the profile (${tc.outside[0]})`);
    ok(json("compare", E, "--taste", "Clicks").result.taste?.profile === "Clicks", "compare --taste");
    ok(/kept Claude: pattern/.test(togeda("taste", "decide", E, "keep")) && /reverted Claude: pattern/.test(togeda("taste", "decide", E, "revert")), "taste decide: keep one agent edit, revert another");
    const ln = togeda("taste", "learn", E);
    ok(/2 new decisions measured/.test(ln) && /too few to learn from/.test(ln) && readFileSync(join(TD, "decisions.jsonl"), "utf8").trim().split("\n").length === 2, "taste learn: both measured and logged, nothing learned under 10");
    ok(/too few to rank/.test(togeda("taste", "rank", E, E)), "taste rank: in the order given under 10 decisions");
    ok(fails("taste", "check", E, "Nobody"), "taste check: an unknown profile is an error");
    // arrange --like (Leo 2026-11-28): a profile of three arranged songs (bounced), then a fresh draft from it; its
    // taste check should find it inside the profile on most measures.
    {
      const refs = [];
      for (const [g, seed] of [["house", 1], ["house", 2], ["trance", 3]]) {
        const R = join(tmp, `Ref-${g}-${seed}`);
        togeda("new", R, "--name", `Ref ${seed}`);
        togeda("arrange", R, g, "--bpm", "--seed", String(seed), "--melody");
        togeda("bounce", R, join(tmp, `ref-${seed}.wav`), "--dry");
        refs.push(join(tmp, `ref-${seed}.wav`));
      }
      togeda("taste", "add", "Arranged", ...refs);
      const D = join(tmp, "Draft");
      togeda("new", D, "--name", "Draft");
      const made = togeda("arrange", D, "--like", "Arranged", "--seed", "4");
      const tc = json("taste", "check", D, "Arranged").result;
      // (Three songs make narrow ranges: most measures inside is the bar, not all.)
      const compared = Object.keys(tc.measures).length, outside = tc.outside.filter((l) => !/^inside|^(the start|the first|before|after|the last|the end)/.test(l)).length;
      ok(/like Arranged \(3 songs\)/.test(made) && /chords: /.test(made) && json("info", D).result.tracks.some((t) => t.name === "Melody") && outside <= compared / 2,
        `arrange --like: a draft from a profile, ${compared - outside} of ${compared} measures inside its ranges`);
      // The ones the first drafts missed (density per band, breaks, the low end, the top line): each within a loose
      // margin of the profile's own range (three songs: a range can be a single value).
      const near = (k, by) => { const r = tc.measures[k]; return !r || (r.yours >= Math.min(r.p10, r.median) - by(r) && r.yours <= Math.max(r.p90, r.median) + by(r)); };
      const loose = (r) => Math.max(0.5, Math.abs(r.median) * 0.4);
      const missed = ["busyLow", "busyMid", "breakShare", "dropoutShare", "hookRange", "hookNotes"].filter((k) => !near(k, k.endsWith("Share") ? () => 0.15 : loose));
      ok(!missed.length, `arrange --like: density, breaks, low end and top line near the profile${missed.length ? ` (outside: ${missed.map((k) => `${k} ${tc.measures[k].yours} vs ${tc.measures[k].p10}-${tc.measures[k].p90}`).join(", ")})` : ""}`);
    }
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
      ok(/measured before .*not played again/.test(togeda("taste", "add", "Played", "https://x.bandcamp.com/track/a", "--on-request")), "players: a track played once ever");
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
    } finally { try { agent("quit"); } catch { /* gone */ } rmSync(join((await import("node:os")).homedir(), ".togeda-agents", name), { recursive: true, force: true }); }
  } else console.log("skip the open window (no TOGEDA_APP)");
} catch (e) {
  ok(false, `threw: ${e.message}`);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);

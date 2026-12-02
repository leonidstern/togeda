#!/usr/bin/env node
// Parity of the Rust `togeda` (crates/cli) with the Node CLI (web/scripts/headless/togeda.ts).
//
//   cargo build --release            (in crates/cli; or set TOGEDA_RS to the binary)
//   node parity/run.mjs [--keep] [--only <command>] [--verbose]
//
// A fixture project is made once with the Node CLI (tracks, audio clips, tempo map, sections, comments, a
// version, a MIDI clip). Two copies are made. The same command script then runs on both: step by step, the
// Node CLI on one copy and the Rust CLI on the other. Each step compares
//   * exit status, stdout (normalized: ids, the project's folder and times become placeholders) and, on
//     failure, stderr or the --json error envelope,
//   * after a write: the project as `json` gives it (both files read by the Node CLI and by the Rust CLI, so the
//     Rust file is also read back by the Node reader), `diff --runs 1` (same changes, same named commit), and the
//     side effects (a backup in Backups/Agents, no lock files left).
// It prints PASS or FAIL per step and a table per command; exit code 1 when anything fails.
import { spawn, spawnSync } from "node:child_process";
import { copyFileSync, readFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../../..");
const NODE_CLI = process.env.TOGEDA_NODE ?? join(ROOT, "web/scripts/headless/togeda.mjs");
const RS = process.env.TOGEDA_RS ?? [join(HERE, "../../../target/release/togeda"), join(process.env.CARGO_TARGET_DIR ?? "", "release/togeda")].find((p) => existsSync(p));
// The native tools both CLIs call. Stand-ins by default (this container can't build them); the Mac job
// (.github/workflows/cli-parity-mac.yml) sets these to the real togeda-render, togeda-picture and plug-in host.
const RENDER = process.env.TOGEDA_PARITY_RENDER ?? join(HERE, "fake-render.sh");
const PICTURE = process.env.TOGEDA_PARITY_PICTURE ?? join(HERE, "fake-picture.sh");
const HOST = process.env.TOGEDA_PARITY_HOST ?? null;
const LISTEN = process.env.TOGEDA_PARITY_LISTEN ?? join(HERE, "fake-listen.sh");
const argv = process.argv.slice(2);
const keep = argv.includes("--keep"), verbose = argv.includes("--verbose");
const only = argv.includes("--only") ? argv[argv.indexOf("--only") + 1] : null;
const upto = argv.includes("--upto") ? argv[argv.indexOf("--upto") + 1] : null; let uptoSeen = false;
if (!RS || !existsSync(RS)) { console.error("no Rust binary: cargo build --release in crates/cli, or set TOGEDA_RS"); process.exit(2); }

const env = { ...process.env, TOGEDA_NO_WINDOW: "1", TOGEDA_AUTOSERVE: "0", TOGEDA_NO_WARM: "1", TOGEDA_AGENT: "", TOGEDA_THREAD: "", TOGEDA_GUARD: "" };
delete env.TOGEDA_AGENT; delete env.TOGEDA_THREAD; delete env.TOGEDA_GUARD;
// With the real tools, every step reaches them (here a step without a renderer of its own finds none, on both sides).
if (process.env.TOGEDA_PARITY_RENDER) env.TOGEDA_RENDER = process.env.TOGEDA_PARITY_RENDER;
if (HOST) env.TOGEDA_PLUGIN_HOST = HOST;
if (PICTURE) env.TOGEDA_PICTURE = PICTURE;

if (process.env.TOGEDA_PARITY_PICTURE) env.TOGEDA_PICTURE = process.env.TOGEDA_PARITY_PICTURE;
const run = (who, args, extra = {}) => {
  const [bin, pre] = who === "node" ? [process.execPath, [NODE_CLI]] : [RS, []];
  // Saved parts (groove save) go to a folder per side, compared after the step.
  const r = spawnSync(bin, [...pre, ...args], { encoding: "utf8", env: { ...env, TOGEDA_PATTERNS: join(work, `${who}-patterns`), ...extra }, maxBuffer: 64 << 20 });
  return { code: r.status ?? -1, out: r.stdout ?? "", err: r.stderr ?? "" };
};

// ---------- normalizing ----------
// Ids (clips, tree ids, the project's uuid) and times differ run to run: each becomes <idN> by first appearance.
const ID = /#([A-Za-z0-9_-]{16})(?![A-Za-z0-9_-])|"(?:id|clip|key)":\s*"([A-Za-z0-9_-]{16})"|\b(\d+@\d+)\b|\b([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\b|--(?:remove|ids) ([A-Za-z0-9_-]{16})(?![A-Za-z0-9_-])|\[([0-9a-f]{16})\]/g;
function norm(text, dirs) {
  const ids = new Map();
  let t = text;
  for (const d of dirs) t = t.split(d).join("<DIR>");
  t = t.replace(/(togeda-render) (?:music|onsets) (\S*bad\.mp3)/g, "$1 <music|onsets> $2"); /* Node reads music and onsets side by side: whichever fails first */
  t = t.replace(/togeda-listen-(\d+-[0-9a-f-]{8,}|[A-Za-z0-9]{6})\//g, "togeda-listen-<T>/");
  t = t.replace(/ kept \(\d+\.\d s\)/g, " kept (<t> s)").replace(/ in the print cache \(\d+(\.\d+)? s\)/g, " in the print cache (<t> s)");
  t = t.replace(ID, (m, a, b, c, d, e, f) => {
    const id = a ?? b ?? c ?? d ?? e ?? f;
    if (!ids.has(id)) ids.set(id, `<id${ids.size + 1}>`);
    return m.replace(id, ids.get(id));
  });
  t = t.replace(/^(linked \d+: )(.*)$/gm, (m, w, l) => w + l.split(", ").map((id) => { if (!ids.has(id)) ids.set(id, `<id${ids.size + 1}>`); return ids.get(id); }).join(", "));
  t = t.replace(/\b(comment|replied to|progress on) ([a-z0-9]{16})\b/g, (m, w, id) => { if (!ids.has(id)) ids.set(id, `<id${ids.size + 1}>`); return `${w} ${ids.get(id)}`; });
  t = t.replace(/Test Gain [0-9a-f]{6}\b/g, "Test Gain <U>").replace(/cache \(\d+\.\d s\)/g, "cache (<T> s)");
  return t.replace(/files, \d+\.\d s\)/g, "files, <T> s)").replace(/"at":\s*\d{13}/g, '"at":<TIME>').replace(/\d{4}-\d\d-\d\d[ T]\d\d:\d\d(:\d\d)?(\.\d+Z?)?/g, "<TIME>").replace(/mapped \d{4}-\d\d-\d\d/g, "mapped <TIME>").replace(/in \d+ ms:/g, "in <T> ms:").replace(/"ms":\s*\d+/g, '"ms":<T>').replace(/\d+ KB/g, "<K> KB").replace(/\(no time\) +/g, "<TIME>").replace(/^ *<TIME> +\(edit\)\n/gm, ""); // Node leaves one unnamed commit inside `midi --loop` (an implicit commit between its two writes); this CLI makes one named commit
}

// The documents as Loro holds them (hidden `__dump` of the Rust CLI), ids masked and siblings put in a canonical
// order: this is the byte-level check that both CLIs write the same document shape (keys, number kinds, nesting).
const ID16 = /^[A-Za-z0-9_-]{16}$/;
function maskId(x) { return x.replace(/(^|[:/])([A-Za-z0-9_-]{16})(?![A-Za-z0-9_-])/g, (m, a, b) => `${a}ID`).replace(/\b\d+@\d+\b/g, "ID"); }
function canonDump(text) {
  const mask = (v) => {
    if (Array.isArray(v)) return v.map(mask);
    if (v && typeof v === "object") {
      const e = Object.entries(v).map(([k, x]) => [maskId(k), mask(x)]).filter(([, x]) => !(x && typeof x === "object" && !Object.keys(x).length) && x !== "");
      e.sort((a, b) => (a[0] + JSON.stringify(a[1])).localeCompare(b[0] + JSON.stringify(b[1])));
      return Object.fromEntries(e);
    }
    if (typeof v === "string") return /^\d{15,}$/.test(v) ? "<PEER>" : ID16.test(v) || /^[0-9a-f]{8}$/.test(v) ? "ID" : maskId(v).replace(/Test Gain [0-9a-f]{6}\b/g, "Test Gain <U>");
    if (typeof v === "number" && v > 1e12 && v < 1e14) return "<TIME>";
    return v;
  };
  if (!text.trim()) return "(no dump)";
  const j = JSON.parse(text);
  if (j.song) j.song = mask(j.song);
  if (j.comments) j.comments = mask(j.comments);
  // heard (the frontiers when a comment was made) and times differ run to run
  return JSON.stringify(j, null, 1);
}

// ---------- fixture ----------
function wav(path, hz, secs, amp = 8000) {
  const n = Math.round(48000 * secs), b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(96000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin((2 * Math.PI * hz * i) / 48000) * amp), 44 + i * 2);
  writeFileSync(path, b);
}
const work = mkdtempSync(join(tmpdir(), "togeda-parity-"));
const audio = join(work, "audio");
mkdirSync(audio);
// gap.wav: a second of tone, a second of silence, a second of tone (Strip Silence has something to strip).
{
  const n = 48000 * 3, b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(96000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) if (i < 48000 || i >= 96000) b.writeInt16LE(Math.round(Math.sin((2 * Math.PI * 440 * i) / 48000) * 8000), 44 + i * 2);
  writeFileSync(join(audio, "gap.wav"), b);
}
// rich.wav (mono) and rich2.wav (stereo, 24-bit): a made-up broadband sound (pseudo-noise, a bass, a 1 kHz tone amplitude-modulated at 70 Hz) for the frequency commands.
{
  const rich = (path, ch, bits) => {
    const n = 48000 * 4, by = bits / 8, b = Buffer.alloc(44 + n * ch * by);
    b.write("RIFF", 0); b.writeUInt32LE(36 + n * ch * by, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(ch, 22);
    b.writeUInt32LE(48000, 24); b.writeUInt32LE(48000 * ch * by, 28); b.writeUInt16LE(ch * by, 32); b.writeUInt16LE(bits, 34); b.write("data", 36); b.writeUInt32LE(n * ch * by, 40);
    let seed = 12345;
    const rnd = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x3fffffff - 1; };
    for (let i = 0; i < n; i++) {
      const t = i / 48000, env = i < 24000 ? 1 : 0.6 + 0.4 * Math.sin(2 * Math.PI * 0.5 * t);
      for (let c = 0; c < ch; c++) {
        const x = env * (0.25 * Math.sin(2 * Math.PI * 55 * t) + 0.12 * Math.sin(2 * Math.PI * 440 * t + c) + 0.15 * (1 + Math.cos(2 * Math.PI * 70 * t)) * Math.sin(2 * Math.PI * 1000 * t) + 0.04 * rnd() + 0.03 * Math.sin(2 * Math.PI * 3500 * t));
        const o = 44 + (i * ch + c) * by;
        if (bits === 16) b.writeInt16LE(Math.round(x * 32767), o); else b.writeIntLE(Math.round(x * 8388607), o, 3);
      }
    }
    writeFileSync(path, b);
  };
  rich(join(audio, "rich.wav"), 1, 16); rich(join(audio, "rich2.wav"), 2, 24);
  writeFileSync(join(audio, "words.txt"), "not audio");
}

writeFileSync(join(audio, "loop.mp3"), Buffer.alloc(4000, 7)); writeFileSync(join(audio, "bad.mp3"), Buffer.alloc(300, 3));
wav(join(audio, "kick.wav"), 60, 1.5); wav(join(audio, "snare.wav"), 220, 0.9); wav(join(audio, "bass.wav"), 55, 6); wav(join(audio, "pad.wav"), 330, 3.25);

// Score files and a made-up lean set (one loop, one fill) for pattern, score --file and transform … feel.
const LEAN = [{"name":"lean-funk-1","source":"lean","kind":"drums","style":"funk","bpm":100,"bars":2,"tags":["funk","loop","d1"],"credit":"Groove MIDI (CC BY 4.0)","drummer":"d1","notes":[[36,0.016,0.1,94],[42,0.478,0.1,118],[42,1.006,0.1,100],[38,1.01,0.1,100],[42,1.505,0.1,98],[36,1.971,0.1,113],[42,2.498,0.1,95],[42,2.984,0.1,105],[38,3.01,0.1,100],[42,3.498,0.1,113],[36,4.003,0.1,85],[42,4.508,0.1,69],[42,4.984,0.1,69],[38,5.01,0.1,100],[42,5.522,0.1,93],[36,5.993,0.1,60],[42,6.51,0.1,64],[42,6.98,0.1,97],[38,7.01,0.1,100],[42,7.473,0.1,109]]},{"name":"lean-fill-funk-1","source":"lean","kind":"drums","style":"funk","bpm":100,"bars":1,"fill":true,"tags":["funk","fill"],"credit":"Groove MIDI (CC BY 4.0)","drummer":"d1","notes":[[45,0.0,0.1,90],[48,0.25,0.1,91],[51,0.5,0.1,92],[45,0.75,0.1,93],[48,1.0,0.1,94],[51,1.25,0.1,95],[45,1.5,0.1,96],[48,1.75,0.1,97],[51,2.0,0.1,98],[45,2.25,0.1,99],[48,2.5,0.1,100],[51,2.75,0.1,101],[45,3.0,0.1,102],[48,3.25,0.1,103],[51,3.5,0.1,104],[45,3.75,0.1,105]]}];
for (const who of ["node", "rust"]) { mkdirSync(join(work, `${who}-patterns`), { recursive: true }); writeFileSync(join(work, `${who}-patterns`, "lean.json"), JSON.stringify(LEAN)); }
const SCORES = { "score1.json": {"swing":0.1,"chords":"1=Fmaj9 3=Bbmaj9 5=Am7 7=C/E","cues":{"land":"4.25s","hit":["9.3",30]},"voicings":{"warm":{"Fmaj9":["F2","A3","E4","G4"]}},"sections":[{"name":"Intro","bars":"1-4","energy":2},{"name":"Drop","bars":"5-8","energy":"build"},{"name":"Out","bars":"9-10","energy":7}],"parts":{"kick":{"track":"Kick","role":"drums","bars":"1-10","rest":["4"],"pattern":{"at":[0,1,2,3],"pitch":36,"velocity":[110,90]},"group":"Drums"},"hat":{"track":"Hat","bars":"2-10","pattern":[{"at":[0.5,1.5,2.5,3.5],"pitch":42},{"at":[0.5,1.5,2.5,3.25,3.5],"pitch":42,"velocity":70}],"swing":0.2,"group":"Drums","vary":[{"ghosts":0.3,"bars":"5-8"}]},"bass":{"track":"Bass","role":"bass","pattern":{"at":[0,1.5,3],"pitch":["root","fifth","root+12"],"length":[1,0.5,1]},"at":{"9-10":null}},"keys":{"track":"Keys","voicing":"warm","velocity":80,"pattern":{"at":[0],"pitch":"chord","length":4},"notes":[{"at":"land","pitch":"C5","length":2},{"at":["hit","2.1"],"pitch":"third","velocity":120}]}}}, "score2.json": {"chords":["Am","F","C","G"],"parts":{"drums":{"track":"Kick","generate":[{"pattern":"lean-funk-1","at":0,"bars":6},{"pattern":"lean-fill-funk-1","at":"7.1","bars":1}]},"line":{"track":"Keys","role":"bass","generate":[{"pattern":"Keys/part","at":0,"bars":4,"loop":true}],"vary":[{"seed":3,"ghosts":0.5,"rotate":1,"busier":0.3}]},"pad":{"track":"Pad Synth","pattern":{"at":[0],"pitch":"chord","length":4},"feel":"lean-funk-1","amount":0.8,"feelAs":"hat"}}}, "score3.json": {"parts":{"Whoosh A":{"pattern":{"at":[0,2],"pitch":60,"length":0.5},"bars":"1-4"},"Whoosh B":{"pattern":{"at":[0,2],"pitch":60,"length":0.5},"bars":"1-4"},"Whoosh C":{"pattern":{"at":[0,2],"pitch":60,"length":0.5},"bars":"1-4"},"Riser 1":{"pattern":{"at":[0,2],"pitch":60,"length":0.5},"bars":"1-4"},"Riser 2":{"pattern":{"at":[0,2],"pitch":60,"length":0.5},"bars":"1-4"},"Pad Low":{"pattern":{"at":[0],"pitch":60,"length":4},"bars":"1-4"},"Pad High":{"pattern":{"at":[0],"pitch":60,"length":4},"bars":"1-4"},"Strings":{"pattern":{"at":[0],"pitch":60,"length":4},"bars":"1-4"},"Choir":{"pattern":{"at":[0],"pitch":60,"length":4},"bars":"1-4"}},"sections":[{"name":"A","bars":"1-2","energy":3},{"name":"B","bars":"3-4"}],"cues":{"z":"2s","a":["1.3","3"]}},
  "noparts.json": { chords: "1=F" }, "badbars.json": { parts: { x: { bars: "3-x", pattern: { at: [0] } } } },
  "nochords.json": { parts: { x: { track: "Pads", pattern: { at: [0], pitch: "chord" } } } }, "nopattern.json": { parts: { x: { generate: [{ pattern: "nope", at: 0 }] } } },
  "revbars.json": { parts: { x: { bars: "4-1", pattern: { at: [0] } } } }, "genbars.json": { parts: { Groove: { generate: [{ pattern: "lean-funk-1", at: 0 }] } } } };
for (const [f, v] of Object.entries(SCORES)) writeFileSync(join(audio, f), JSON.stringify(v));

const fixDir = join(work, "fixture", "Fixture");
const setup = [
  ["new", fixDir], ["import", fixDir, join(audio, "kick.wav"), "--at", "1"], ["import", fixDir, join(audio, "snare.wav"), "--at", "2"],
  ["import", fixDir, join(audio, "bass.wav"), "--at", "1"], ["import", fixDir, join(audio, "pad.wav"), "--at", "4.2"],
  ["import", fixDir, join(audio, "kick.wav"), "--track", "kick", "--at", "3"], ["import", fixDir, join(audio, "kick.wav"), "--track", "kick", "--at", "3.3"],
  ["rename", fixDir, "bass", "Sub Bass"], ["mix", fixDir, "kick", "--volume", "-6", "--pan", "-0.3"], ["mix", fixDir, "main", "--volume", "-1.5"],
  ["tempo", fixDir, "17=128", "33=~90", "--sig", "9=3/4"], ["section", fixDir, "1", "Intro"], ["section", fixDir, "5", "Verse"], ["section", fixDir, "9", "Chorus"],
  ["import", fixDir, join(audio, "gap.wav"), "--at", "20"], ["return", fixDir], ["return", fixDir], ["midi-track", fixDir, "Keys"], ["midi", fixDir, "Keys", "--at", "2", "--bars", "2", "--notes", '[{"pitch":"C3","at":0,"length":1},{"pitch":"E3","at":1,"length":1}]'],
  ["comment", fixDir, "busier here", "--track", "kick", "--at", "2", "--to", "3"], ["comment", fixDir, "whole project note"],
  ["comment", fixDir, "keys feel stiff", "--notes", "#KEYS"],
];
const fx = (args) => run("node", args);
for (const s of setup) {
  if (s.includes("#KEYS")) { const j = JSON.parse(fx(["json", fixDir]).out); s[s.indexOf("#KEYS")] = `#${j.tracks.find((t) => t.name === "Keys").clips[0].id}`; }
  const r = fx(s);
  if (r.code) { console.error(`fixture step failed: ${s.join(" ")}\n${r.err}${r.out}`); process.exit(2); }
}
{
  const cs = JSON.parse(fx(["comments", fixDir, "--all"]).out);
  fx(["reply", fixDir, cs[0].id, "on it", "--done"]);
  fx(["reply", fixDir, cs[1].id, "which part?", "--choice", "drums", "--choice", "bass", "--recommend", "A"]);
  fx(["version", fixDir, "fixture ready"]);
}
const fixJson = JSON.parse(fx(["json", fixDir]).out);
const clipOf = (track, i = 0) => fixJson.tracks.find((t) => t.name === track).clips[i].id;
const FIX = { kick1: clipOf("kick", 0), kick2: clipOf("kick", 1), kick3: clipOf("kick", 2), snare: clipOf("snare"), bass: clipOf("Sub Bass"), pad: clipOf("pad"), keys: clipOf("Keys"), comment1: JSON.parse(fx(["comments", fixDir, "--all"]).out)[0].id };

// ---------- the script ----------
// A step: [command word for the table, args (with {var} for ids), options]. `cap`: variables read from stdout.
// {P} is the project folder of each side. `rw: false` marks a step that must leave the project as it was.
const S = (cmd, args, o = {}) => ({ cmd, args, ...o });
const script = [
  S("help", ["help"], { subset: true }),
  ...["info", "version", "versions", "json", "import", "track", "comments", "rename", "delete", "mix", "move", "copy", "split", "hits", "strip", "quantize-audio", "trim", "diff", "history", "tempo", "section", "new", "return", "comment", "reply", "gain", "send", "route", "group", "vca", "mix-group", "midi-track", "midi", "notes", "auto", "warp", "fade", "batch", "scene", "spectrum", "loop", "compare", "match", "ab", "level", "masking", "analyze"].map((c) => S("help", ["help", c])),
  S("help", ["help", "nosuchcommand"]),
  S("info", ["info", "{P}"]), S("info", ["info", "--json", "{P}"]), S("info", ["info", "{P}/Fixture.togeda"]),
  S("json", ["json", "{P}"]), S("json", ["json", "--json", "{P}"]),
  S("versions", ["versions", "{P}"]), S("versions", ["versions", "{P}", "--json"]),
  S("comments", ["comments", "{P}"]), S("comments", ["comments", "{P}", "--all"]), S("comments", ["comments", "{P}", "--all", "--json"]), S("comments", ["comments", "{P}", "--for", "claude"]),
  S("tempo", ["tempo", "{P}"]), S("section", ["section", "{P}", "list"]), S("section", ["section", "{P}"]),
  S("history", ["history", "{P}"]), S("history", ["history", "{P}", "--all"]),
  // tracks
  S("track", ["track", "{P}", "Lead Synth"], { write: true }),
  S("track", ["track", "{P}", "Vox", "--after", "kick"], { write: true }),
  S("track", ["track", "{P}"], { write: true }),
  S("track", ["track", "{P}", "Dry", "--dry-run"], { write: true, dry: true }),
  S("track", ["track", "{P}", "Json One", "--json"], { write: true }),
  S("track", ["track", "{P}", "X", "--after", "nosuchtrack"], { write: true }),
  S("rename", ["rename", "{P}", "Vox", "Backing Vox"], { write: true }),
  S("rename", ["rename", "{P}", "#{kick1}", "Kick A"], { write: true }),
  S("rename", ["rename", "{P}", "New Name", "--project"], { write: true }),
  S("rename", ["rename", "{P}", "nosuchtrack", "x"], { write: true }),
  S("color", ["color", "{P}", "snare", "7"], { write: true, rustOnly: true }),
  S("mix", ["mix", "{P}", "snare", "--volume", "-3.5", "--pan", "0.25"], { write: true }),
  S("mix", ["mix", "{P}", "snare", "--mute", "on"], { write: true }),
  S("mix", ["mix", "{P}", "snare", "--pan", "5"], { write: true }),
  S("mix", ["mix", "{P}", "main", "--volume", "-2"], { write: true }),
  S("mix", ["mix", "{P}", "pad", "--volume", "-6", "--dry-run"], { write: true, dry: true }),
  S("mix", ["mix", "{P}", "pad", "--volume", "-6", "--json"], { write: true }),
  S("mix", ["mix", "{P}", "pad", "--volume", "abc"], { write: true }),
  S("delete", ["delete", "{P}", "Lead Synth"], { write: true }),
  S("delete", ["delete", "{P}", "nosuchtrack"], { write: true }),
  // clips
  S("import", ["import", "{P}", "{A}/snare.wav", "--track", "Json One", "--at", "5.3"], { write: true, cap: { snareNew: /#([A-Za-z0-9_-]{16})/ } }),
  S("import", ["import", "{P}", "{A}/pad.wav", "--at", "9"], { write: true, cap: { padNew: /#([A-Za-z0-9_-]{16})/ } }),
  S("import", ["import", "{P}", "{A}/kick.wav", "--track", "Keys"], { write: true }),
  S("import", ["import", "{P}", "{A}/nosuch.wav"], { write: true }),
  S("import", ["import", "{P}", "{A}/kick.wav", "--at", "0"], { write: true }),
  S("move", ["move", "{P}", "#{snareNew}", "--at", "6"], { write: true }),
  S("move", ["move", "{P}", "#{padNew}", "--track", "snare", "--at", "7.2.3"], { write: true }),
  S("move", ["move", "{P}", "#{kick2}", "--track", "Keys"], { write: true }),
  S("move", ["move", "{P}", "#{keys}", "--track", "kick"], { write: true }),
  S("move", ["move", "{P}", "#nosuchclip", "--at", "2"], { write: true }),
  S("copy", ["copy", "{P}", "#{kick1}", "--at", "12"], { write: true, cap: { copyNew: /#([A-Za-z0-9_-]{16})/ } }),
  S("copy", ["copy", "{P}", "#{kick1}", "--at", "13", "--track", "snare"], { write: true }),
  S("copy", ["copy", "{P}", "#{kick1}", "--at", "0"], { write: true }),
  S("split", ["split", "{P}", "#{bass}", "--at", "2.3"], { write: true, cap: { bassR: /#([A-Za-z0-9_-]{16})/ } }),
  S("split", ["split", "{P}", "#{bass}", "--at", "20"], { write: true }),
  S("split", ["split", "{P}", "#{kick3}"], { write: true }),
  S("split", ["split", "{P}", "#{kick3}", "--at", "3.2", "--hits"], { write: true }),
  S("split", ["split", "{P}", "#{kick1}", "--at", "1.2,1.3"], { write: true }),
  S("split", ["split", "{P}", "Sub Bass", "--every", "beat", "--from", "1", "--to", "3"], { write: true }),
  S("split", ["split", "{P}", "pad", "--every", "1/8"], { write: true }),
  S("split", ["split", "{P}", "#{kick2}", "--every", "nope"], { write: true }),
  S("split", ["split", "{P}", "#{snare}", "--at", "2.2,2.3"], { write: true }),
  S("split", ["split", "{P}", "#{keys}", "--at", "2.2,2.3"], { write: true }),
  S("split", ["split", "{P}", "#{kick2}", "--at", "3.2", "--from", "5", "--to", "2"], { write: true }),
  S("split", ["split", "{P}", "#{kick2}", "--every", "bar", "--from", "3"], { write: true }),
  S("split", ["split", "{P}", "#{kick2}", "--every", "1/16t", "--json"], { write: true }),
  S("trim", ["trim", "{P}", "#{pad}", "--start", "4.4"], { write: true }),
  S("trim", ["trim", "{P}", "#{snare}", "--end", "2.2"], { write: true }),
  S("trim", ["trim", "{P}", "#{kick2}", "--slip", "12.5"], { write: true }),
  S("trim", ["trim", "{P}", "#{bassR}", "--start", "3", "--end", "4"], { write: true }),
  S("trim", ["trim", "{P}", "#{kick2}"], { write: true }),
  S("trim", ["trim", "{P}", "#{pad}", "--start", "99"], { write: true }),
  S("fade", ["fade", "{P}", "#{kick1}", "--in", "0.05", "--out", "0.1", "--shape", "eqp"], { write: true }),
  S("fade", ["fade", "{P}", "kick", "--in", "0.01", "--in-shape", "fast", "--out-shape", "slow"], { write: true }),
  S("fade", ["fade", "{P}", "#{kick1}", "--shape", "bad"], { write: true }),
  S("fade", ["fade", "{P}", "#{kick1}"], { write: true }),
  S("fade", ["fade", "{P}"], { write: true }),
  S("fade", ["fade", "{P}", "kick", "--xf", "20"], { write: true, dump: [["{P}"]] }),
  S("fade", ["fade", "{P}", "Sub Bass", "--xf", "20", "--place", "center", "--link", "lin"], { write: true }),
  S("fade", ["fade", "{P}", "#{bassR}", "--xf", "30", "--in", "0.5", "--out", "9999"], { write: true }),
  S("fade", ["fade", "{P}", "#{bassR}", "--xf", "x"], { write: true }),
  S("fade", ["fade", "{P}", "#{bassR}", "--xf", "5", "--place", "nope"], { write: true }),
  S("fade", ["fade", "{P}", "#{pad}", "--out", "0.3", "--json"], { write: true }),
  // sliced clips (made by split --every / --hits): crossfades across the cuts, every place and link
  S("fade", ["fade", "{P}", "pad", "--xf", "10", "--place", "after"], { write: true, dump: [["{P}"]] }),
  S("fade", ["fade", "{P}", "pad", "--xf", "40", "--place", "center", "--link", "eqp"], { write: true, dump: [["{P}"]] }),
  S("fade", ["fade", "{P}", "kick", "--xf", "15", "--place", "after", "--link", "lin", "--json"], { write: true, dump: [["{P}"]] }),
  S("fade", ["fade", "{P}", "kick", "--xf", "500"], { write: true, dump: [["{P}"]] }),
  S("fade", ["fade", "{P}", "kick", "--xf", "0"], { write: true }),
  S("fade", ["fade", "{P}", "snare", "keys", "--xf", "20", "--in", "0.01"], { write: true, dump: [["{P}"]] }),
  S("delete", ["delete", "{P}", "#{copyNew}"], { write: true }),
  S("delete", ["delete", "{P}", "#{kick3}", "#{snareNew}"], { write: true }),
  // tempo and sections
  S("tempo", ["tempo", "{P}", "96"], { write: true }),
  S("tempo", ["tempo", "{P}", "5=110", "21=~140"], { write: true }),
  S("tempo", ["tempo", "{P}", "--sig", "13=5/8,17=4/4"], { write: true }),
  S("tempo", ["tempo", "{P}", "1=100", "9=104.5"], { write: true }),
  S("tempo", ["tempo", "{P}", "oops=12"], { write: true }),
  S("tempo", ["tempo", "{P}", "--sig", "3=7/9"], { write: true }),
  S("tempo", ["tempo", "{P}", "--clear"], { write: true }),
  S("tempo", ["tempo", "{P}"]),
  S("section", ["section", "{P}", "13", "Bridge"], { write: true }),
  S("section", ["section", "{P}", "15.2", "Outro", "Long"], { write: true }),
  S("section", ["section", "{P}", "17"], { write: true }),
  S("section", ["section", "{P}", "list"]),
  S("section", ["section", "{P}", "0", "Bad"], { write: true }),
  // ported in round 2: comments, mixing and routing
  S("return", ["return", "{P}"], { write: true }),
  S("gain", ["gain", "{P}", "#{kick1}", "#{snare}", "-4.5"], { write: true }),
  S("gain", ["gain", "{P}", "#{kick1}", "abc"], { write: true }),
  S("gain", ["gain", "{P}", "#nosuch", "1"], { write: true }),
  S("gain", ["gain", "{P}"], { write: true }),
  S("send", ["send", "{P}", "kick"]),
  S("send", ["send", "{P}", "kick", "A", "-6"], { write: true }),
  S("send", ["send", "{P}", "kick", "b", "-12.34", "--pre"], { write: true }),
  S("send", ["send", "{P}", "snare", "2", "-100"], { write: true }),
  S("send", ["send", "{P}", "snare", "Return", "off"], { write: true }),
  S("send", ["send", "{P}", "kick", "Z", "-3"], { write: true }),
  S("send", ["send", "{P}", "kick", "A"], { write: true }),
  S("send", ["send", "{P}", "kick", "A", "-3", "--json"], { write: true }),
  S("send", ["send", "{P}", "nosuch"]),
  S("route", ["route", "{P}", "kick"]),
  S("route", ["route", "{P}", "kick", "--output", "snare"], { write: true }),
  S("route", ["route", "{P}", "kick", "--output", "kick"], { write: true }),
  S("route", ["route", "{P}", "kick", "--output", "main"], { write: true }),
  S("route", ["route", "{P}", "snare", "--output", "Return"], { write: true }),
  S("route", ["route", "{P}", "Return", "--output", "kick"], { write: true }),
  S("route", ["route", "{P}", "pad", "--output", "nosuch"], { write: true }),
  S("group", ["group", "{P}", "Drums", "kick,snare"], { write: true }),
  S("route", ["route", "{P}", "kick", "--output", "main"], { write: true }),
  S("group", ["group", "{P}", "Bad"], { write: true }),
  S("group", ["group", "{P}", "Nested", "Drums,pad"], { write: true }),
  S("group", ["group", "{P}", "--ungroup", "Nested"], { write: true }),
  S("group", ["group", "{P}", "--ungroup", "pad"], { write: true }),
  S("group", ["group", "{P}", "--ungroup", "Drums", "--json"], { write: true }),
  S("vca", ["vca", "{P}", "Rhythm", "kick,snare"], { write: true }),
  S("vca", ["vca", "{P}", "Bad", "Return"], { write: true }),
  S("vca", ["vca", "{P}"], { write: true }),
  S("mix", ["mix", "{P}", "Rhythm", "--volume", "-3"], { write: true }),
  S("mix-group", ["mix-group", "{P}", "Low", "Sub Bass,kick"], { write: true }),
  S("mix-group", ["mix-group", "{P}", "None", "nosuch"], { write: true }),
  S("mix-group", ["mix-group", "{P}", "--delete", "Nope"], { write: true }),
  S("mix-group", ["mix-group", "{P}", "--delete", "Low", "--json"], { write: true }),
  S("comment", ["comment", "{P}", "tighten the kick", "--track", "kick", "--at", "3", "--to", "5"], { write: true }),
  S("comment", ["comment", "{P}", "whole thing", "--suggest"], { write: true }),
  S("comment", ["comment", "{P}", "moment", "--at", "2.3"], { write: true }),
  S("comment", ["comment", "{P}", "on notes", "--notes", "#{keys}"], { write: true }),
  S("comment", ["comment", "{P}", "on one", "--notes", "#{keys}:nosuchnote"], { write: true }),
  S("comment", ["comment", "{P}", "on plugin", "--fx", "1", "--track", "kick"], { write: true }),
  S("comment", ["comment", "{P}", "a pin", "--spot", "0.5,0.5", "--at", "2"], { write: true }),
  S("comment", ["comment", "{P}", "  "], { write: true }),
  S("comment", ["comment", "{P}", "by name", "--agent", "Claude"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}", "thanks, doing it"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}", "ready", "--done"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}", "--done", "all set"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}", "which?", "--choice", "A: loud", "--hint", "more", "--choice", "quiet", "--recommend", "B"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}", "x", "--choice", "only"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}", "x", "--choice", "a", "--choice", "b", "--recommend", "zzz"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}", "x", "--choice", "a", "--choice", "b", "--done"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}", "--progress", "mixing the kick"], { write: true }),
  S("reply", ["reply", "{P}", "nosuchcomment", "hi"], { write: true }),
  S("reply", ["reply", "{P}", "{comment1}"], { write: true }),
  S("comments", ["comments", "{P}", "--all"]), S("comments", ["comments", "{P}", "--json"]),
  S("comments", ["comments", "{P}", "--csv", "{R}/c.csv"], { cmp: "c.csv" }),
  S("comments", ["comments", "{P}", "--all", "--csv", "{R}/call.csv"], { cmp: "call.csv" }),
  S("comments", ["comments", "{P}", "--mid", "{R}/c.mid"], { cmp: "c.mid" }),
  S("comments", ["comments", "{P}", "--all", "--mid", "{R}/call.mid", "--json"], { cmp: "call.mid" }),
  // MIDI
  S("midi-track", ["midi-track", "{P}", "Drum Kit"], { write: true }),
  S("midi-track", ["midi-track", "{P}", "Strange", "--role", "lead", "--after", "kick"], { write: true }),
  S("midi-track", ["midi-track", "{P}", "Plain", "--role", "none"], { write: true }),
  S("midi-track", ["midi-track", "{P}"], { write: true }),
  S("midi", ["midi", "{P}", "Drum Kit", "--at", "3", "--bars", "2", "--notes", '[{"pitch":"kick","at":0,"length":0.5,"velocity":120},{"pitch":"snare","at":1,"length":0.25,"chance":0.5,"range":10},{"pitch":"F#2","at":2.5,"length":1,"repeats":3,"curve":0.5,"plays":"1of2"}]'], { write: true, cap: { drumClip: /#([A-Za-z0-9_-]{16})/ } }),
  S("midi", ["midi", "{P}", "Strange", "--at", "5", "--name", "Riff", "--loop", "2", "--notes", '[{"pitch":60,"at":0,"length":1}]'], { write: true, cap: { riff: /#([A-Za-z0-9_-]{16})/ } }),
  S("midi", ["midi", "{P}", "kick", "--at", "1"], { write: true }),
  S("midi", ["midi", "{P}", "Strange", "--at", "1", "--bars", "0"], { write: true }),
  S("midi", ["midi", "{P}", "Strange", "--at", "1", "--notes", '[{"pitch":"H9","at":0,"length":1}]'], { write: true }),
  S("midi", ["midi", "{P}", "Strange", "--at", "1", "--notes", '[{"pitch":"C3","at":-1,"length":1}]'], { write: true }),
  S("midi", ["midi", "{P}", "Strange", "--at", "1", "--notes", "not json"], { write: true }),
  S("notes", ["notes", "{P}", "#{drumClip}"], { cap: { n1: /"id": "([A-Za-z0-9_-]{16})"/ } }),
  S("notes", ["notes", "{P}", "#{riff}", "--json"]),
  S("notes", ["notes", "{P}", "#{drumClip}", "--ids", "{n1}"]),
  S("notes", ["notes", "{P}", "#{drumClip}", "--add", '[{"pitch":"clap","at":3,"length":0.5}]'], { write: true }),
  S("notes", ["notes", "{P}", "#{drumClip}", "--remove", "{n1}"], { write: true }),
  S("notes", ["notes", "{P}", "#{drumClip}", "--clear", "--add", '[{"pitch":"hat","at":0,"length":0.25},{"pitch":"hat","at":0.5,"length":0.25}]'], { write: true }),
  S("notes", ["notes", "{P}", "#{drumClip}"]),
  S("notes", ["notes", "{P}", "#{kick1}", "--add", "[]"], { write: true }),
  S("notes", ["notes", "{P}", "#{drumClip}", "--clear"], { write: true }),
  S("comment", ["comment", "{P}", "on riff", "--notes", "#{riff}"], { write: true }),
  // MIDI tools
  S("help", ["help", "cc"]), S("help", ["help", "transform"]), S("help", ["help", "harmony"]),
  S("scale", ["scale", "{P}", "A minor"], { write: true }), S("scale", ["scale", "{P}", "Q lydian"], { write: true }), S("scale", ["scale", "{P}"]),
  S("role", ["role", "{P}", "Keys", "chords"], { write: true }), S("role", ["role", "{P}", "Keys", "nope"], { write: true }), S("role", ["role", "{P}", "kick", "drums"], { write: true }),
  S("cc", ["cc", "{P}", "#{keys}", "1", "--points", '[[0,0.2],[1,0.8],[2.5,1.4],[-1,0.5]]'], { write: true }),
  S("cc", ["cc", "{P}", "#{keys}", "pb", "--points", '[{"at":0,"value":0.5},{"at":3,"value":0}]'], { write: true }),
  S("cc", ["cc", "{P}", "#{keys}"]), S("cc", ["cc", "{P}", "#{keys}", "--json"]),
  S("cc", ["cc", "{P}", "#{keys}", "130", "--points", "[[0,1]]"], { write: true }), S("cc", ["cc", "{P}", "#{keys}", "1", "--clear"], { write: true }),
  S("cc", ["cc", "{P}", "#{kick1}", "1", "--points", "[[0,1]]"], { write: true }),
  // humanize rolls by note id: only the fixture's notes have the same ids on both sides
  S("transform", ["transform", "{P}", "#{keys}", "humanize", "--amount", "0.05"], { write: true }),
  S("bars", ["bars", "{P}", "Keys", "2-3"]),
  S("bars", ["bars", "{P}", "Keys", "2", "--add", '[{"pitch":"G3","at":2,"length":0.5,"velocity":90}]'], { write: true }),
  S("bars", ["bars", "{P}", "Keys", "3", "--replace", '[{"pitch":"A3","at":0,"length":2}]'], { write: true }),
  S("bars", ["bars", "{P}", "Keys", "2-3"]),
  S("grid", ["grid", "{P}", "2-3"]), S("grid", ["grid", "{P}", "2-3", "--step", "1/8", "--tracks", "Keys"]),
  S("harmony", ["harmony", "{P}"]), S("harmony", ["harmony", "{P}", "2-3"]),
  S("transform", ["transform", "{P}", "#{keys}", "quantize", "--grid", "1/8", "--strength", "0.5"], { write: true }),
  S("transform", ["transform", "{P}", "Keys", "transpose", "--semitones", "3"], { write: true }),
  S("transform", ["transform", "{P}", "#{keys}", "velocity", "--from", "40", "--to", "110"], { write: true }),
  S("transform", ["transform", "{P}", "#{keys}", "reverse"], { write: true }),
  S("transform", ["transform", "{P}", "#{keys}", "stretch", "--factor", "0.5"], { write: true }),
  S("transform", ["transform", "{P}", "#{keys}", "hold"], { write: true }),
  S("transform", ["transform", "{P}", "#{keys}", "spread", "--of", "chance", "--width", "30"], { write: true }),
  S("transform", ["transform", "{P}", "#{keys}", "nope"], { write: true }),
  S("notes", ["notes", "{P}", "#{keys}"]),
  S("copy-bars", ["copy-bars", "{P}", "Keys", "2-3", "--to", "6"], { write: true }),
  S("copy-bars", ["copy-bars", "{P}", "Keys", "2", "--to", "8", "--tool", "reverse"], { write: true }),
  S("bars", ["bars", "{P}", "Keys", "6-9"]),
  S("alias", ["alias", "{P}", "#{riff}", "#{keys}"], { write: true }),
  S("notes", ["notes", "{P}", "#{riff}", "--add", '[{"pitch":"D3","at":0.5,"length":0.5}]'], { write: true }),
  S("notes", ["notes", "{P}", "#{keys}"]),
  S("alias", ["alias", "{P}", "#{keys}", "--unlink"], { write: true }),
  S("midi-export", ["midi-export", "{P}", "{P}/out.mid"]),
  S("midi-import", ["midi-import", "{P}", "{P}/out.mid", "--at", "12"], { write: true }),
  S("midi-import", ["midi-import", "{P}", "{P}/out.mid", "--track", "Keys", "--at", "20"], { write: true }),
  S("midi-import", ["midi-import", "{P}", "{P}/nosuch.mid"], { write: true }),
  S("vary", ["vary", "{P}", "#{keys}", "--busier", "0.6", "--seed", "3"], { write: true }),
  S("vary", ["vary", "{P}", "#{keys}", "--sparser", "0.5", "--rotate", "2", "--seed", "7"], { write: true }),
  S("vary", ["vary", "{P}", "#{keys}", "--ghosts", "1", "--accents", "shift"], { write: true }),
  S("vary", ["vary", "{P}", "#{keys}", "--swing", "0.6", "--accents", "offbeats", "--bar", "2"], { write: true }),
  S("vary", ["vary", "{P}", "#{kick1}", "--ghosts", "0.7", "--busier", "1", "--accents", "beats"], { write: true }),
  S("midi", ["midi", "{P}", "Drum Kit", "--at", "40", "--bars", "2", "--notes", '[{"pitch":"kick","at":0.0,"length":0.25,"velocity":110},{"pitch":"hat","at":0.0,"length":0.2,"velocity":70},{"pitch":"hat","at":0.5,"length":0.2,"velocity":80},{"pitch":"hat","at":0.77,"length":0.1,"velocity":55},{"pitch":"kick","at":1.0,"length":0.25,"velocity":110},{"pitch":"snare","at":1.0,"length":0.25,"velocity":96},{"pitch":"hat","at":1.0,"length":0.2,"velocity":70},{"pitch":"hat","at":1.5,"length":0.2,"velocity":80},{"pitch":"kick","at":2.0,"length":0.25,"velocity":110},{"pitch":"hat","at":2.0,"length":0.2,"velocity":70},{"pitch":"hat","at":2.5,"length":0.2,"velocity":80},{"pitch":"hat","at":2.77,"length":0.1,"velocity":55},{"pitch":"kick","at":3.0,"length":0.25,"velocity":110},{"pitch":"snare","at":3.0,"length":0.25,"velocity":96},{"pitch":"hat","at":3.0,"length":0.2,"velocity":70},{"pitch":"hat","at":3.5,"length":0.2,"velocity":80},{"pitch":"kick","at":4.0,"length":0.25,"velocity":110},{"pitch":"hat","at":4.0,"length":0.2,"velocity":70},{"pitch":"hat","at":4.5,"length":0.2,"velocity":80},{"pitch":"hat","at":4.77,"length":0.1,"velocity":55},{"pitch":"kick","at":5.0,"length":0.25,"velocity":110},{"pitch":"snare","at":5.0,"length":0.25,"velocity":96},{"pitch":"hat","at":5.0,"length":0.2,"velocity":70},{"pitch":"hat","at":5.5,"length":0.2,"velocity":80},{"pitch":"kick","at":6.0,"length":0.25,"velocity":110},{"pitch":"hat","at":6.0,"length":0.2,"velocity":70},{"pitch":"hat","at":6.5,"length":0.2,"velocity":80},{"pitch":"hat","at":6.77,"length":0.1,"velocity":55},{"pitch":"kick","at":7.0,"length":0.25,"velocity":110},{"pitch":"snare","at":7.0,"length":0.25,"velocity":96},{"pitch":"hat","at":7.0,"length":0.2,"velocity":70},{"pitch":"hat","at":7.5,"length":0.2,"velocity":80}]'], { write: true, cap: { beat: /#([A-Za-z0-9_-]{16})/ } }),
  S("vary", ["vary", "{P}", "#{beat}", "--ghosts", "0.7", "--busier", "0.4", "--accents", "shift", "--seed", "11"], { write: true }),
  S("vary", ["vary", "{P}", "#{beat}", "--sparser", "0.6", "--rotate", "-3", "--swing", "0.62", "--bar", "1"], { write: true }),
  S("vary", ["vary", "{P}", "#{beat}", "--accents", "beats", "--busier", "1", "--seed", "2.5"], { write: true }),
  S("notes", ["notes", "{P}", "#{beat}"]),
  S("vary", ["vary", "{P}", "#nope"], { write: true }), S("vary", ["vary", "{P}"], { write: true }),
  S("notes", ["notes", "{P}", "#{keys}"]), S("notes", ["notes", "{P}", "#{kick1}"]),
  S("groove", ["groove", "{P}", "list"]),
  S("groove", ["groove", "{P}", "save", "Beat", "One", "--tracks", "Drum Kit", "--bars", "41-42"], { write: true }),
  S("groove", ["groove", "{P}", "save", "Keys/part", "--tracks", "Keys,MIDI"], { write: true }),
  S("groove", ["groove", "{P}", "save", "Empty", "--tracks", "Keys", "--bars", "90-91"], { write: true }),
  S("groove", ["groove", "{P}", "save", "x", "--tracks", "Nope"], { write: true }), S("groove", ["groove", "{P}", "save", "x"], { write: true }),
  S("groove", ["groove", "{P}", "save"], { write: true }), S("groove", ["groove", "{P}", "list"]),
  S("groove", ["groove", "{P}", "remove", "Beat", "One"], { write: true }), S("groove", ["groove", "{P}", "remove", "Beat", "One"], { write: true }),
  // pattern: a take (lean here) or a saved part into a clip; transform … feel
  S("pattern", ["pattern", "{P}", "lean-funk-1", "--at", "50", "--bars", "3"], { write: true, cmp: "Fixture/Credits.txt" }),
  S("pattern", ["pattern", "{P}", "lean-fill-funk-1", "--at", "53", "--track", "Toms"], { write: true }),
  S("pattern", ["pattern", "{P}", "keys/part", "--at", "54", "--chords", "Am F", "--bars", "2"], { write: true }),
  S("pattern", ["pattern", "{P}", "lean-funk-1", "--at", "57", "--loop", "--steps", "12", "--feel", "lean-fill-funk-1", "--amount", "0.5", "--track", "Beat"], { write: true }),
  S("pattern", ["pattern", "{P}", "nope"], { write: true }), S("pattern", ["pattern", "{P}", "gmd-x"], { write: true }), S("pattern", ["pattern", "{P}"], { write: true }),
  S("transform", ["transform", "{P}", "#{beat}", "feel", "--take", "lean-funk-1", "--amount", "0.50"], { write: true }),
  S("transform", ["transform", "{P}", "#{keys}", "feel", "--take", "keys/part", "--as", "hat"], { write: true }),
  S("notes", ["notes", "{P}", "#{beat}"]),
  S("transform", ["transform", "{P}", "#{beat}", "feel"], { write: true }), S("transform", ["transform", "{P}", "#{beat}", "feel", "--take", "funk"], { write: true }),
  S("transform", ["transform", "{P}", "#{beat}", "feel", "--take", "lean-funk-1", "--as", "x"], { write: true }),
  // plans: plan, score, brief, time
  S("plan", ["plan", "{P}"]), S("plan", ["plan", "{P}", "--json"]),
  S("plan", ["plan", "{P}", "--vibe", "Verse=dark, dry"], { write: true }),
  S("plan", ["plan", "{P}", "--vibe", "Nope=x"], { write: true }),
  S("plan", ["plan", "{P}", "--mark", "9=hats in"], { write: true }), S("plan", ["plan", "{P}", "--mark", "3=kick drops"], { write: true }),
  S("plan", ["plan", "{P}", "--tension", "1=2 5=4 7-8=build 9=peak"], { write: true }),
  S("plan", ["plan", "{P}", "--tension", "1=12"], { write: true }),
  S("plan", ["plan", "{P}", "--phrase", "8"], { write: true }), S("plan", ["plan", "{P}", "--phrase", "5"], { write: true }),
  S("plan", ["plan", "{P}", "--lock", "200-201"], { write: true }), S("plan", ["plan", "{P}", "--lock", "202"], { write: true }), S("plan", ["plan", "{P}", "--lock", "9-2"], { write: true }),
  S("plan", ["plan", "{P}", "--means", "Dark  Night=5-8"], { write: true }), S("plan", ["plan", "{P}", "--means", "dark"], { write: true }),
  S("plan", ["plan", "{P}", "--mark", "3="], { write: true }),
  S("plan", ["plan", "{P}"]), S("plan", ["plan", "{P}", "--json"]),
  S("brief", ["brief", "{P}"]), S("brief", ["brief", "{P}", "Dark", "techno", "120"], { write: true }),
  S("brief", ["brief", "{P}", "--add", "Words"], { write: true }), S("brief", ["brief", "{P}", "--add", "dark: less high end, more room"], { write: true }),
  S("plan", ["plan", "{P}"]),
  S("score", ["score", "{P}"]), S("score", ["score", "{P}", "--json"], { anyKeyOrder: true }),
  S("score", ["score", "{P}", "--chords", "F Bb - Am7 C/E", "--energy", "1=3 4-5=build 6=high"], { write: true }),
  S("score", ["score", "{P}", "--chords", "1=Fmaj9 3=Hm"], { write: true }),
  S("score", ["score", "{P}", "--cues", "1.75s,0:04.25=land,9s"], { write: true }),
  S("score", ["score", "{P}", "--add-cues", "4.25 6.5s=hit"], { write: true }),
  S("score", ["score", "{P}", "--cues", "abc"], { write: true }),
  S("score", ["score", "{P}", "--cue-track"], { write: true }),
  S("score", ["score", "{P}", "--json"], { anyKeyOrder: true }), S("plan", ["plan", "{P}"]),
  S("check", ["check", "{P}"]), S("check", ["check", "{P}", "--json"]),
  S("check", ["check", "{P}", "--rules", "in scale\n- bass below C2\nno hats in bars 1-2\nmax 2 notes a beat\nno low voicings\nKeep the lead above c3\nno kick on bar 3\nmaximum 1 note per beat on keys\njust words"]),
  S("check", ["check", "{P}", "--repeats", "2"]), S("check", ["check", "{P}", "--against", "{P}"]),
  S("score", ["score", "{P}", "--clear"], { write: true }),
  S("check", ["check", "{P}"]), S("check", ["check", "{P}", "--json"]),
  // match-groove and words (crates/cli/src/ops_ear.rs): a stand-in togeda-render (fake-render.sh) answers `music`
  ...(() => {
    const render = RENDER;
    const music = readFileSync(join(HERE, "fake-render.sh"), "utf8").split("<<'JSON'\n").at(-1).split("\nJSON")[0];
    const taste = { TOGEDA_RENDER: render, TOGEDA_TASTE_DIR: "{R}/taste" };
    const link = "https://www.youtube.com/watch?v=abc123&t=5", linkKey = "played:www.youtube.com/watch?v=abc123";
    const profile = (name, songs) => (s) => {
      mkdirSync(join(s.root, "taste", "links", "music"), { recursive: true });
      const sha = createHash("sha1").update(linkKey).digest("hex").slice(0, 20);
      writeFileSync(join(s.root, "taste", "links", "music", `${sha}.json`), music);
      writeFileSync(join(s.root, "taste", `${name}.json`), JSON.stringify({ name, made: "x", songs: songs.map((f) => ({ file: f === "link" ? link : join(audio, f), title: f, measures: {}, added: "x", via: f === "link" ? "link" : "file" })) }));
    };
    const prep = (s) => { profile("Mine", ["kick.wav"])(s); profile("Linked", ["nosuch.wav", "link"])(s); profile("Nothing", ["nosuch.wav"])(s); };
    const words = (list) => (s) => { mkdirSync(join(s.root, "taste"), { recursive: true }); writeFileSync(join(s.root, "taste", "words.json"), JSON.stringify(list)); };
    // (setup: run by the Node CLI on both copies, so `--only match-groove` has the drums and bass it matches)
    const setup = (...args) => S("setup", args, { setup: true });
    return [
      setup("role", "{P}", "Drum Kit", "drums"), setup("midi-track", "{P}", "Hats Top"), setup("role", "{P}", "Hats Top", "drums"),
      setup("midi", "{P}", "Hats Top", "--at", "40", "--bars", "2", "--notes", '[{"pitch":"C3","at":0.5,"length":0.2},{"pitch":"C3","at":1.5,"length":0.2},{"pitch":"C3","at":2.52,"length":0.2},{"pitch":"C3","at":5,"length":0.2}]'),
      setup("midi-track", "{P}", "Bass Synth"), setup("midi", "{P}", "Bass Synth", "--at", "40", "--bars", "2", "--notes", '[{"pitch":"C1","at":0,"length":2},{"pitch":"G1","at":2,"length":1},{"pitch":"D1","at":4,"length":3.5}]'),
      S("match-groove", ["match-groove", "{P}", "{A}/kick.wav"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "{A}/kick.wav", "--at", "40"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "{A}/kick.wav", "--at", "3", "--json"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "{A}/kick.wav", "--at", "40", "--json"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "{A}/kick.wav", "--at", "x"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "{A}/nosuch.wav"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "--like", "Nope"], { env: taste, write: true, prep }),
      S("match-groove", ["match-groove", "{P}", "--like", "Nothing"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "--like", "Mine", "--at", "40"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "--like", "Mine", "--at", "40", "--json"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "--like", "Linked", "--at", "3"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "--like", "Mine", "--keep", "--at", "40"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "--like", "Linked", "--keep"], { env: taste, write: true }),
      S("match-groove", ["match-groove", "{P}", "--like", "Mine", "--keep", "--dry-run"], { env: taste, write: true, dry: true }),
      S("plan", ["plan", "{P}"]),
      // words: the paths that need no hearing (examples all measured already, or none to hold a section to)
      S("words", ["words", "{P}"], { env: taste, prep: words([{ word: "dark night", project: fixJson.project, from: 5, to: 8, x: {}, at: 1 }, { word: "bright", project: "other", from: 1, to: 2, x: {}, at: 1 }]) }),
      S("words", ["words", "{P}", "--json"], { env: taste }),
      S("words", ["words", "{P}"], { env: taste, prep: words([{ word: "bright", project: "other", from: 1, to: 2, x: {}, at: 1 }, { word: "dark night", project: "other", from: 5, to: 8, x: {}, at: 1 }]), gap: true }),
      // music (crates/cli/src/ops_hear.rs): the read in words and JSON, and what it writes into a project
      S("music", ["music", "{A}/kick.wav"], { env: taste }),
      S("music", ["music", "{A}/kick.wav", "--json"], { env: taste }),
      S("music", ["music", "{A}/kick.wav", "--bars"], { env: taste }),
      S("music", ["music", "{A}/kick.wav", "--bars", "--json"], { env: taste }),
      S("music", ["music", "{A}/kick.wav", "--dry-run"], { env: taste }),
      S("music", ["music", "{A}/nosuch.wav"], { env: taste }), S("music", ["music"], { env: taste }),
      // the write flags go into projects made for them (two sections at one tick sort by random ids, so one shared project would flake)
      ...["mt0", "mt1", "mt2", "mt3", "mt4"].map((n) => setup("new", `{R}/${n}`)),
      S("music", ["music", "{A}/kick.wav", "--bars", "--build", "{R}/mt0"], { env: taste, after: [["json", "{R}/mt0"], ["history", "{R}/mt0"]] }),
      S("music", ["music", "{A}/kick.wav", "--groove-to", "{R}/mt1", "--groove-name", "Fake groove"], { env: taste, after: [["json", "{R}/mt1"], ["history", "{R}/mt1"]] }),
      S("music", ["music", "{A}/kick.wav", "--groove-to", "{R}/mt1"], { env: taste, after: [["json", "{R}/mt1"], ["history", "{R}/mt1"]] }),
      S("music", ["music", "{A}/kick.wav", "--sections-to", "{R}/mt2"], { env: taste, after: [["json", "{R}/mt2"], ["history", "{R}/mt2"]] }),
      S("music", ["music", "{A}/kick.wav", "--bars", "--sections-to", "{R}/mt2", "--dry-run"], { env: taste, dry: true, after: [["json", "{R}/mt2"], ["history", "{R}/mt2"]] }),
      S("music", ["music", "{A}/kick.wav", "--build", "{R}/mt3"], { env: taste, after: [["json", "{R}/mt3"], ["history", "{R}/mt3"]] }),
      S("music", ["music", "{A}/kick.wav", "--build", "{R}/mt3", "--dry-run", "--json"], { env: taste, dry: true, after: [["json", "{R}/mt3"], ["history", "{R}/mt3"]] }),
      S("music", ["music", "{A}/kick.wav", "--sections-to", "{A}/nosuchproject"], { env: taste, write: true }),
      // sounds: names that say a tempo and a key, found with words, filters, --like and --tempo
      ...(() => {
        const names = ["Kick_124bpm", "Pad Amin 90 BPM", "loop_C#m_130", "Bass Gmaj 140 bpm", "TM_100_Seq_B_134", "Snare-A", "HiHat 2.5", "Perc F# minor 98bpm"];
        const prep = (s) => { for (const [i, nm] of names.entries()) { mkdirSync(join(s.root, "sounds", i % 2 ? "b" : "a"), { recursive: true }); copyFileSync(join(audio, "kick.wav"), join(s.root, "sounds", i % 2 ? "b" : "a", `${nm}.wav`)); } writeFileSync(join(s.root, "sounds", "a", "notes.txt"), "x"); };
        const sim = { TOGEDA_RENDER: render, HOME: "{R}/home" };
        const o = (more = {}) => ({ env: { ...sim, ...more } });
        return [
          S("sounds", ["sounds", "--in", "{R}/sounds"], { ...o(), prep }),
          S("sounds", ["sounds", "bpm", "--in", "{R}/sounds"], o()), S("sounds", ["sounds", "--in", "{R}/sounds", "--limit", "3", "--json"], o()),
          S("sounds", ["sounds", "--in", "{R}/sounds", "--bpm", "130"], o()), S("sounds", ["sounds", "--in", "{R}/sounds", "--key", "am"], o()),
          S("sounds", ["sounds", "--in", "{R}/sounds", "--min", "0.1", "--max", "99", "--limit", "x"], o()),
          S("sounds", ["sounds", "--in", "{R}/sounds", "--tempo"], o()), S("sounds", ["sounds", "--in", "{R}/sounds", "--tempo", "--json"], o()),
          S("sounds", ["sounds", "--in", "{R}/sounds", "--like", "{A}/snare.wav"], o()), S("sounds", ["sounds", "--in", "{R}/sounds", "--like", "{A}/nosuch.wav"], o()),
          S("sounds", ["sounds", "--in", "{R}/sounds", "--like", "{A}/snare.wav", "--by", "rhythm", "--json"], o()),
          S("sounds", ["sounds", "nosuchword", "--in", "{R}/sounds"], o()), S("sounds", ["sounds", "kick", "--in", "{R}/sounds", "--dry-run"], o()),
          S("sounds", ["sounds", "nosuchword", "--in", "{R}/sounds", "--import", "{P}"], o()),
          // --import: import, then Warp at the loop's tempo and in the project's key (a project of its own for the writes)
          ...["sp1", "sp2", "sp3"].map((n) => S("setup", ["new", `{R}/${n}`], { setup: true })),
          ...["sp1", "sp2", "sp3"].map((n) => S("setup", ["tempo", `{R}/${n}`, "100"], { setup: true })),
          ...["sp1", "sp3"].map((n) => S("setup", ["scale", `{R}/${n}`, "D minor"], { setup: true })),
          ...[
            ["Kick", "--import", "{R}/sp1"], ["Pad", "--import", "{R}/sp1", "--no-key"], ["loop", "--import", "{R}/sp1", "--at", "3", "--track", "Loops"],
            ["--import", "{R}/sp1", "--pick", "2,3"], ["--import", "{R}/sp1", "--pick", "99"], ["--import", "{R}/sp1", "--pick", "x"],
            ["Perc", "--import", "{R}/sp1", "--no-warp"], ["Bass", "--import", "{R}/sp1", "--dry-run"],
            ["Snare", "--import", "{R}/nosuchproject"], ["Kick", "--import", "{R}/sp1", "--json"],
          ].map((args) => S("sounds", ["sounds", ...args, "--in", "{R}/sounds"], { ...o(), after: [["json", "{R}/sp1"], ["history", "{R}/sp1"]], dump: [["{R}/sp1"]] })),
          S("sounds", ["sounds", "Kick", "--in", "{R}/sounds", "--import", "{R}/sp2", "--limit", "1"], { ...o(), after: [["json", "{R}/sp2"]], dump: [["{R}/sp2"]] }),
          S("sounds", ["sounds", "Pad", "--in", "{R}/sounds", "--import", "{R}/sp3", "--alt", "none"], o()),
        ];
      })(),
      // similar: a made-up fingerprint per file name (fake-render.sh features), a cache folder of its own for each side
      ...(() => {
        const sim = { TOGEDA_RENDER: render, HOME: "{R}/home" };
        return [
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}"], { env: sim }),
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}"], { env: sim }),
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}", "--by", "rhythm", "--max", "2"], { env: sim }),
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}", "--by", "timbre", "--json"], { env: sim }),
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}", "--by", "harmony", "--max", "1", "--json"], { env: sim }),
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}", "--in", "{R}/nowhere"], { env: sim }),
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}", "--by", "mood"], { env: sim }),
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}", "--max", "x"], { env: sim }),
          S("similar", ["similar", "{A}/nosuch.wav"], { env: sim }), S("similar", ["similar"], { env: sim }),
          S("similar", ["similar", "{A}/kick.wav", "--in", "{A}", "--dry-run"], { env: sim }),
          // a project as the reference: its mix bounced dry first (the stand-in bounce makes a small WAV)
          S("similar", ["similar", "{P}", "--in", "{A}"], { env: sim }),
          S("similar", ["similar", "{P}/Fixture.togeda", "--in", "{A}", "--by", "rhythm", "--max", "2"], { env: sim }),
          S("similar", ["similar", "{P}", "--in", "{A}", "--by", "mood"], { env: sim }),
        ];
      })(),
      S("music", ["music", "{A}/kick.wav", "--drums-to", "{R}/mt4", "--bars", "2", "--at", "9"], { env: taste, after: [["json", "{R}/mt4"], ["history", "{R}/mt4"]] }),
      S("music", ["music", "{A}/kick.wav", "--drums-to", "{R}/mt4", "--dry-run"], { env: taste, dry: true, after: [["json", "{R}/mt4"], ["history", "{R}/mt4"]] }),
    ];
  })(),
  // listen and taste (crates/cli/src/ops_taste*.rs): the ear is made up by fake-render-ear.mjs (FAKE_EAR=1), the same for both CLIs
  ...(() => {
    const t = { TOGEDA_RENDER: RENDER, TOGEDA_TASTE_DIR: "{R}/taste", FAKE_EAR: "1", HOME: "{R}/home" };
    const files = (s) => { mkdirSync(join(s.root, "ear"), { recursive: true }); for (const n of ["Alpha.wav", "Beta Song.wav", "short one.wav", "bad one.wav", "quiet intro.wav"]) copyFileSync(join(audio, "kick.wav"), join(s.root, "ear", n)); };
    const L = (args, o = {}) => S("listen", ["listen", ...args], { env: t, prep: files, ...o });
    return [
      L(["{R}/ear/Alpha.wav"]), L(["{R}/ear/Alpha.wav", "--json"]), L(["{R}/ear/Beta Song.wav", "--every", "4"]), L(["{R}/ear/Beta Song.wav", "--every", "x"]),
      L(["{R}/ear/quiet intro.wav"]), L(["{R}/ear/short one.wav"]), L(["{R}/ear/bad one.wav"]), L(["{R}/ear/nosuch.wav"]), L([]),
      L(["{P}"]), L(["{P}", "--json"]), L(["{P}", "--every", "2"]), L(["{P}/Fixture.togeda"]),
      L(["{R}/ear/Alpha.wav", "--dry-run"]),
    ];
  })(),
  // taste (crates/cli/src/ops_taste_cmd.rs): profiles in a taste folder of their own for each side, decisions kept in the project
  ...(() => {
    const t = { TOGEDA_RENDER: RENDER, TOGEDA_TASTE_DIR: "{R}/taste", FAKE_EAR: "1", HOME: "{R}/home" };
    const t2 = { ...t, TOGEDA_TASTE_DIR: "{R}/taste2" };
    const files = (s) => { mkdirSync(join(s.root, "ear"), { recursive: true }); for (const n of ["Alpha.wav", "Beta Song.wav", "short one.wav", "bad one.wav", "quiet intro.wav", "dark wet dorian drone.wav", "hard wob.wav", "long form.wav"]) copyFileSync(join(audio, "kick.wav"), join(s.root, "ear", n)); };
    const solo = (s) => { mkdirSync(join(s.root, "solo"), { recursive: true }); copyFileSync(join(audio, "kick.wav"), join(s.root, "solo", "Gamma.wav")); mkdirSync(join(s.root, "badonly"), { recursive: true }); copyFileSync(join(audio, "kick.wav"), join(s.root, "badonly", "bad two.wav")); };
    // twelve decisions (a fit needs ten), some asked with words
    const rows = (s) => {
      mkdirSync(join(s.root, "taste2"), { recursive: true });
      const lines = [];
      for (let i = 0; i < 12; i++) {
        const x = { loudness: -3 + i * 0.5, brightness: 1 + (i % 4) * 0.5, busy: (i % 3) * 0.75, lowEnd: i % 2 ? 1.5 : -1.5, width: 0.1 * (i % 5), novelty: 0.01 * i, copied: i % 2 ? 0.25 : 0, earCandy: i % 3, lufs: i % 2 ? 0.5 : -0.5, notes: i % 4 };
        lines.push(JSON.stringify({ key: `p|${i % 3 ? "keep" : "revert"}|e${i}`, project: "p", kind: i % 3 ? "keep" : "revert", at: 1700000000000 + i, by: "Claude", what: `edit ${i}`, x, y: i % 3 ? 1 : 0, ...(i < 6 ? { words: i % 2 ? "darker" : "wider" } : {}) }));
      }
      writeFileSync(join(s.root, "taste2", "decisions.jsonl"), lines.join("\n") + "\n");
      writeFileSync(join(s.root, "taste2", "words.json"), JSON.stringify([{ word: "dark", project: "p", from: 1, to: 4, x: { loudness: -20, brightness: 1 }, at: 1 }, { word: "dark", project: "q", from: 2, to: 3, x: { loudness: -18, brightness: 2 }, at: 2 }, { word: "airy", project: "p", from: 1, to: 2, x: { loudness: -22, brightness: 4 }, at: 3 }], null, 1));
    };
    // a link played before: its numbers kept (what fake-render-ear.mjs says for a file of that name) and its measures
    const kept = (s) => {
      const key = "played:example.com/a/track";
      const sha = createHash("sha1").update(key).digest("hex").slice(0, 20);
      mkdirSync(join(s.root, "taste", "links", "music"), { recursive: true });
      const r = spawnSync(process.execPath, [join(HERE, "fake-render-ear.mjs"), "music", "kept.wav"], { encoding: "utf8" });
      writeFileSync(join(s.root, "taste", "links", "music", `${sha}.json`), r.stdout.trim());
      writeFileSync(join(s.root, "taste", "links", "links.json"), JSON.stringify({ songs: { [key]: { title: "Kept One", url: "https://example.com/a/track", measures: { bars: 30 }, at: "2026-11-01T10:00:00.000Z", via: "played" }, "played:example.com/b/other": { title: "Kept Two", url: "https://example.com/b/other", measures: { bars: 12, swing: null }, at: "2026-11-02T10:00:00.000Z", via: "played" } }, sites: {} }, null, 1));
    };
    const T = (args, o = {}) => S("taste", ["taste", ...args], { env: t, prep: files, ...o });
    const T2 = (args, o = {}) => S("taste", ["taste", ...args], { env: t2, prep: files, ...o });
    const T3 = (args, o = {}) => S("words", ["words", ...args], { env: { ...t, TOGEDA_TASTE_DIR: "{R}/taste3" }, after: [["taste", "words", "--json"]], ...o });
    const prof = (name) => (s) => { files(s); mkdirSync(join(s.root, "taste"), { recursive: true }); writeFileSync(join(s.root, "taste", `${name}.json`), JSON.stringify({ name, made: "2026-11-01T00:00:00.000Z", songs: [] })); };
    const su = (...args) => S("setup", args, { setup: true });
    return [
      su("new", "{R}/rk1"), su("import", "{R}/rk1", "{A}/kick.wav", "--at", "1"), su("import", "{R}/rk1", "{A}/bass.wav", "--at", "1"), su("section", "{R}/rk1", "1", "Intro"), su("section", "{R}/rk1", "2", "Verse"),
      su("plan", "{R}/rk1", "--vibe", "Intro=dark, bright"), su("plan", "{R}/rk1", "--means", "dark=1-2"), su("new", "{R}/dec"), su("new", "{R}/mk"), su("midi-track", "{R}/mk", "Keys"), su("midi", "{R}/mk", "Keys", "--at", "1", "--bars", "4", "--notes", '[{"pitch":"C3","at":0,"length":1},{"pitch":"G3","at":4,"length":2}]'),
      su("import", "{R}/dec", "{A}/kick.wav", "--at", "1", "--agent", "Claude"), su("mix", "{R}/dec", "kick", "--volume", "-3", "--agent", "Claude"), su("rename", "{R}/dec", "kick", "Drum", "--agent", "Claude"),
      T([]), T(["list", "--json"]), T(["add"]), T(["add", "Mine"]), T(["add", "Mine", "{R}/nosuch"]), T(["nonsense"]),
      T(["show", "Mine"]), T(["show"]), T(["remove", "Mine"]), T(["remove"]), T(["remove", "Mine", "x"]), T(["check", "{R}/ear/Alpha.wav", "Mine"]), T(["check"]),
      T(["add", "Mine", "{R}/ear/Alpha.wav", "{R}/ear/Beta Song.wav"], { after: [["taste", "show", "Mine", "--json"]] }),
      T(["list"]), T(["list", "--json"]), T(["show", "Mine"]), T(["show", "Mine", "--json"]),
      T(["add", "Mine", "{R}/ear"], { after: [["taste", "show", "Mine", "--json"]] }),
      T(["add", "Mine", "{R}/ear/Alpha.wav", "--json"]),
      T(["show", "Mine"]),
      T(["add", "Solo", "{R}/solo/Gamma.wav"], { prep: solo }),
      T(["check", "{R}/ear/Alpha.wav", "Solo"]), T(["check", "{R}/ear/Beta Song.wav", "Mine", "--json"]), T(["check", "{R}/ear/quiet intro.wav", "Mine"]),
      T(["check", "{R}/ear/dark wet dorian drone.wav", "Mine"]), T(["check", "{R}/ear/hard wob.wav", "Mine", "--json"]), T(["check", "{R}/ear/long form.wav", "Mine"]),
      T(["check", "{P}", "Mine"]), T(["check", "{P}", "Mine", "--json"]), T(["check", "{P}/Fixture.togeda", "Mine"]), S("compare", ["compare", "{P}", "--taste", "Mine"], { env: t, prep: files }), S("compare", ["compare", "{P}", "--taste", "Mine", "--json"], { env: t, prep: files }),
      S("compare", ["compare", "{P}", "--taste", "Nope"], { env: t, prep: files }), S("compare", ["compare", "{P}", "--taste"], { env: t, prep: files }),
      S("compare", ["compare", "{P}", "{A}/kick.wav", "--taste", "Mine"], { env: { ...t, FAKE_DECODE: "measure" }, prep: files }),
      S("auto", ["auto", "{P}", "kick", "--like", "Mine"], { env: t, prep: files, write: true }), S("auto", ["auto", "{P}", "snare", "--like", "Mine"], { env: t, prep: files, write: true }),
      S("auto", ["auto", "{P}", "main", "--like", "Mine"], { env: t, prep: files, write: true }), S("auto", ["auto", "{P}", "kick", "--like", "Nope"], { env: t, prep: files, write: true }),
      S("auto", ["auto", "{P}", "kick", "--like", "Empty"], { env: t, prep: prof("Empty"), write: true }),
      S("auto", ["auto", "{P}", "kick", "vol", "--shape", "ramp", "--from", "2", "--to", "6", "--start", "-12", "--end", "0"], { env: t, write: true }),
      S("auto", ["auto", "{P}", "kick", "vol", "--shape", "duck", "--from", "1", "--to", "3", "--depth", "10"], { env: t, write: true }),
      S("auto", ["auto", "{P}", "snare", "pan", "--shape", "sine", "--from", "1", "--to", "5", "--every", "2"], { env: t, write: true }),
      S("auto", ["auto", "{P}", "snare", "pan", "--shape", "square", "--from", "1", "--to", "3", "--every", "1/2", "--low", "-1", "--high", "1"], { env: t, write: true }),
      S("auto", ["auto", "{P}", "snare", "vol", "--shape", "triangle", "--from", "1", "--to", "4"], { env: t, write: true }), S("auto", ["auto", "{P}", "snare", "vol", "--shape", "saw", "--from", "2", "--to", "3", "--every", "1/8"], { env: t, write: true }),
      S("auto", ["auto", "{P}", "kick", "vol", "--shape", "ramp"], { env: t, write: true }), S("auto", ["auto", "{P}", "kick", "vol", "--shape", "ramp", "--from", "5", "--to", "2"], { env: t, write: true }),
      S("auto", ["auto", "{P}", "kick", "vol", "--shape", "wobble", "--from", "1", "--to", "2"], { env: t, write: true }), S("auto", ["auto", "{P}", "kick", "vol", "--shape", "sine", "--from", "1", "--to", "2", "--every", "0"], { env: t, write: true }),
      S("auto", ["auto", "{P}", "kick", "vol", "--shape", "sine", "--from", "1", "--to", "2", "--depth", "x"], { env: t, write: true }),
      S("auto", ["auto", "{P}", "kick", "vol", "--shape", "sine", "--from", "1", "--to", "2", "--every", "1/100000000"], { env: t, write: true }), S("auto", ["auto", "{P}", "kick", "--shape", "sine", "--from", "1", "--to", "2"], { env: t, write: true }),
      T(["check", "{R}/ear/nosuch.wav", "Mine"]), T(["check", "{R}/ear/Alpha.wav", "Nope"]),
      T(["check", "{R}/ear/Alpha.wav", "Empty"], { prep: prof("Empty") }),
      T(["add", "Bad", "{R}/badonly"], { prep: solo }), T(["add", "Bad", "{R}/badonly/bad two.wav", "{R}/ear/short one.wav"]),
      // links: only on request, and only played; without a player each fails by its reason, a kept one is measured again
      T(["add", "L", "https://example.com/a/track"]), T(["add", "L", "{R}/ear/Alpha.wav", "https://example.com/a/track", "https://example.com/c"]),
      T(["add", "L", "https://example.com/c", "--on-request"], { env: { ...t, TOGEDA_LISTEN_OFF: "1" }, cmp: "taste/links/links.json" }),
      T(["add", "L", "https://www.youtube.com/watch?v=abc&t=3", "https://m.example.com/x?y=1", "https://example.com/c", "--on-request", "--limit", "2"], { env: { ...t, TOGEDA_LISTEN_OFF: "1", TOGEDA_LISTEN_BIN: "" }, cmp: "taste/links/links.json" }),
      T(["add", "L", "https://example.com/c", "--on-request", "--limit", "x"], { env: { ...t, TOGEDA_LISTEN_OFF: "1" } }),
      T(["add", "K", "https://example.com/a/track", "https://example.com/b/other", "--on-request"], { prep: kept, after: [["taste", "show", "K", "--json"]], cmp: "taste/links/links.json" }),
      T(["add", "K", "https://example.com/a/track", "--on-request", "--refresh"], { env: { ...t, TOGEDA_LISTEN_OFF: "1" } }),
      // links played by the stand-in togeda-listen (fake-listen.sh): titles, albums, errors, the day's cap, two players
      ...(() => {
        const P = { ...t, TOGEDA_LISTEN_BIN: LISTEN }, L = (args, o = {}) => T(["add", ...args, "--on-request"], { env: P, cmp: "taste/links/links.json", ...o });
        return [
          L(["P1", "https://example.com/ok1", "--players", "1"], { after: [["taste", "show", "P1", "--json"]] }), L(["P1", "https://example.com/ok1", "--players", "1"]), L(["P1", "https://example.com/ok1", "--refresh", "--json"]),
          L(["P2", "https://example.com/yt1", "https://example.com/yt2x", "--players", "1"]), L(["P3", "https://bandcamp.example.com/album/a1", "--players", "1"]), L(["P3", "https://example.com/album/b", "--players", "2", "--json"]),
          L(["P4", "https://example.com/fail1", "https://example.com/stop1", "https://example.com/empty1", "https://example.com/noerrtext1", "https://example.com/ok2", "--players", "1"]),
          L(["P5", "https://example.com/closed1", "https://example.com/ok3", "https://example.com/ok4", "--players", "1"]), L(["P6", "https://example.com/ok5", "https://example.com/ok6", "--players", "1", "--limit", "1"]),
          L(["P7", "https://example.com/slow1", "https://example.org/ok7", "--players", "2"]), L(["P8", "https://example.com/ok8", "--max", "x"]),
          L(["P9", "https://example.com/ok9"], { env: { ...P, TOGEDA_LISTEN_BIN: "{R}/nosuch-listen" } }), L(["P9", "https://example.com/ok9"], { env: { ...P, TOGEDA_LISTEN_BIN: "" } }),
        ];
      })(),
      T(["remove", "Mine", "{R}/ear/Alpha.wav", "Beta Song", "nosuch"], { after: [["taste", "show", "Mine", "--json"]] }),
      T(["remove", "Mine"]), T(["list", "--json"]),
      // decisions kept in a project, and what is learned from them
      T2(["decide"]), T2(["decide", "{R}/dec"]), T2(["decide", "{R}/dec", "maybe"]), T2(["decide", "{R}/dec", "keep", "1@1"], { write: true }),
      T2(["decide", "{R}/dec", "keep"], { write: true }), T2(["decide", "{R}/dec", "revert", "last"], { write: true }), T2(["decide", "{R}/dec", "revert", "--json"], { write: true }), T2(["decide", "{R}/dec", "keep", "last"], { write: true }),
      T2(["learn", "{R}/ear"]), T2(["learn", "{R}/ear", "--json"], { prep: rows }),
      T2(["words"]), T2(["words", "--json"]),
      T2(["rank"]), T2(["rank", "{P}"]), T2(["rank", "{P}", "{R}/nosuch"]), T2(["rank", "{P}", "#abc", "--a", "[]", "--b", "[]"]), T2(["rank", "{P}", "#MIDI", "--a", "[]"]), T2(["rank", "{R}/mk", "#MIDI", "--a", "[]"]),
      T2(["rank", "{R}/mk", "#MIDI", "--a", "[]", "--b", "[]"]), T2(["rank", "{R}/mk", "#MIDI", "--a", "[{\"pitch\":\"C3\",\"at\":0,\"length\":1}]", "--b", "[{\"pitch\":\"E3\",\"at\":1,\"length\":2,\"velocity\":90},{\"pitch\":\"G3\",\"at\":2,\"length\":1}]"]),
      T2(["rank", "{R}/mk", "#MIDI", "--a", "[{\"pitch\":\"C3\",\"at\":0,\"length\":1}]", "--b", "[{\"pitch\":\"E3\",\"at\":5,\"length\":2}]", "--c", "[]", "--json"]),
      T2(["rank", "{R}/mk", "#MIDI", "--a", "[{\"pitch\":\"C3\",\"at\":0,\"length\":1}]", "--b", "[{\"pitch\":\"E3\",\"at\":1,\"length\":1}]"], { env: t }),
      T2(["rank", "{P}", "{R}/rk1", "{P}"]), T2(["rank", "{P}", "{R}/rk1", "{P}", "--json"]), T2(["rank", "{P}", "{R}/rk1"], { env: t }),
      T2(["learn", "{R}/dec"]), T2(["learn", "{R}/dec", "--json"]),
      // words (ops_ear.rs): the bars kept as what a word means, bounced dry and measured; each section held to its words
      T3(["{R}/rk1"]), T3(["{R}/rk1"]), T3(["{R}/rk1", "--json"]), T3(["{R}/nosuchproject"]),
    ];
  })(),
  // score --file: parts rendered into clips, the plan, sections; groups by name family; tidy
  S("score", ["score", "{P}", "--file", "{A}/score1.json"], { write: true }),
  S("score", ["score", "{P}", "--file", "{A}/score2.json", "--keep"], { write: true }),
  S("plan", ["plan", "{P}"]), S("score", ["score", "{P}", "--json"], { anyKeyOrder: true }),
  S("score", ["score", "{P}", "--file", "{A}/score3.json", "--no-tidy"], { write: true }),
  S("tidy", ["tidy", "{P}", "--dry"], { write: true }), S("tidy", ["tidy", "{P}", "--dry", "--no-kit"], { write: true }),
  S("tidy", ["tidy", "{P}", "--no-kit"], { write: true }), S("tidy", ["tidy", "{P}", "--no-kit"], { write: true }),
  S("score", ["score", "{P}", "--file", "{A}/score3.json"], { write: true }),
  ...["noparts", "badbars", "revbars", "nochords", "nopattern", "missing", "genbars"].map((f) => S("score", ["score", "{P}", "--file", `{A}/${f}.json`], { write: true })),
  S("time", ["time", "{P}", "insert", "--at", "3", "--bars", "2"], { write: true }),
  S("time", ["time", "{P}", "insert", "--at", "18.2", "--seconds", "1.5"], { write: true }),
  S("time", ["time", "{P}", "delete", "--from", "4", "--to", "5.3"], { write: true }),
  S("time", ["time", "{P}", "delete", "--from", "5", "--to", "4"], { write: true }),
  S("time", ["time", "{P}", "insert", "--at", "3"], { write: true }),
  S("time", ["time", "{P}"], { write: true }),
  S("section", ["section", "{P}", "list"]), S("comments", ["comments", "{P}", "--all"]),
  S("info", ["info", "{P}"]),
  // sound options (offer): files and cuts with --no-match, then list, keep, clear (other offers need a render or the plug-in host)
  S("offer", ["offer", "{P}", "#{kick1}"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--list"]),
  S("offer", ["offer", "{P}", "#nosuch", "--list"]),
  S("offer", ["offer", "{P}", "nosuchtrack/1", "--list"]),
  S("offer", ["offer", "{P}", "kick/1"]),
  S("offer", ["offer", "{P}", "#{kick1}", "{A}/snare.wav", "--no-match", "--why", "tighter"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--list"]),
  S("offer", ["offer", "{P}", "#{kick1}", "{A}/pad.wav", "--cut", "{A}/bass.wav@0.5-1.25", "--name", "Long pad", "--name", "Bass bit", "--why", "wide", "--why", "low", "--bars", "2-3", "--no-match"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--cut", "{A}/bass.wav@1-2", "--bars", "x", "--no-match"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--cut", "nocut", "--no-match"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--cut", "{A}/nosuch.wav@1-2", "--no-match"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "{A}/nosuch.wav", "--no-match"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--no-match"], { write: true }),
  S("offer", ["offer", "{P}", "#{keys}", "{A}/snare.wav", "--no-match"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--keep", "3"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--list"]),
  S("offer", ["offer", "{P}", "#{kick1}", "--keep", "long pad"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--keep", "Original"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--keep", "nope"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--keep", "9"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--keep"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "{A}/kick.wav", "--no-match", "--replace", "--json"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--list", "--json"]),
  ...Array.from({ length: 8 }, (_, i) => S("offer", ["offer", "{P}", "#{kick1}", "--cut", `{A}/bass.wav@${i}-${i + 1}`, "--no-match"], { write: true })),
  S("offer", ["offer", "{P}", "#{kick1}", "--clear"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--clear"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "--list"]),
  S("offer", ["offer", "{P}", "#{kick1}", "{A}/snare.wav", "--no-match", "--agent", "Claude", "--dry-run"], { write: true, dry: true }),
  S("offer", ["offer", "{P}", "#{kick2}", "{A}/snare.wav", "--no-match", "--by", "me"], { write: true }),
  S("offer", ["offer", "{P}", "kick/1", "--list"]),
  S("offer", ["offer", "{P}", "kick/1", "--clear"], { write: true }),
  S("offer", ["offer", "{P}", "kick/1", "{A}/snare.wav"], { write: true }),
  S("offer", ["offer", "{P}", "kick/1", "--now"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick2}", "--keep", "2"], { write: true }),
  S("info", ["info", "{P}"]),
  // automation and warp
  S("auto", ["auto", "{P}", "kick"]),
  S("auto", ["auto", "{P}", "kick", "vol", "1.1.4=0", "5=-6", "9.3=-12"], { write: true }),
  S("auto", ["auto", "{P}", "kick", "pan", "2.1.2=-1", "6.1.2=0.5", "8.1.2=3"], { write: true }),
  S("auto", ["auto", "{P}", "kick"]), S("auto", ["auto", "{P}", "kick", "vol"]),
  S("auto", ["auto", "{P}", "kick", "vol", "--clear", "--from", "4", "--to", "6"], { write: true }),
  S("auto", ["auto", "{P}", "main", "vol", "3.1.2=-2", "7.1.2=-9.55"], { write: true }),
  S("auto", ["auto", "{P}", "main"]),
  S("auto", ["auto", "{P}", "snare", "vol", "oops"], { write: true }),
  S("auto", ["auto", "{P}", "snare", "vol", "3=abc"], { write: true }),
  S("auto", ["auto", "{P}", "snare", "other", "3=1"], { write: true }),
  S("auto", ["auto", "{P}", "kick", "pan", "--clear", "--json"], { write: true }),
  S("auto", ["auto", "{P}", "snare", "vol", "3.2.2=-3", "5=-6!", "9=0"], { write: true }),
  S("auto", ["auto", "{P}", "snare", "vol", "5=-6!"], { write: true }),
  S("auto", ["auto", "{P}", "snare", "pan", "3.1.2=0.5!", "3.2.2=1!", "7=-1", "8=-0.5!"], { write: true }),
  S("auto", ["auto", "{P}", "snare", "pan", "20=0!"], { write: true }),
  S("auto", ["auto", "{P}", "nosuch"]),
  S("warp", ["warp", "{P}", "#{kick2}", "on", "--bpm", "100"], { write: true }),
  S("warp", ["warp", "{P}", "#{kick2}", "#{snare}", "on", "--mode", "beats", "--transpose", "3", "--bpm", "90", "--formants"], { write: true }),
  S("warp", ["warp", "{P}", "#{pad}", "on"], { write: true }),
  S("warp", ["warp", "{P}", "#{kick2}", "off"], { write: true }),
  S("warp", ["warp", "{P}", "#{kick2}", "maybe"], { write: true }),
  S("warp", ["warp", "{P}", "#{kick2}", "on", "--mode", "wobble"], { write: true }),
  S("warp", ["warp", "{P}", "#{kick2}", "on", "--bpm", "x"], { write: true }),
  // offer with the loudness matched (a clip's own sound measured, each option brought to it) and for a warped clip (the option's tempo measured)
  S("offer", ["offer", "{P}", "#{kick2}", "{A}/snare.wav", "--cut", "{A}/bass.wav@0.5-1.25", "--name", "Snare", "--name", "Bass bit"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick2}", "--list"]),
  S("offer", ["offer", "{P}", "#{pad}", "{A}/kick.wav", "{A}/pad.wav", "--replace"], { write: true }),
  S("offer", ["offer", "{P}", "#{pad}", "--list", "--json"]),
  S("offer", ["offer", "{P}", "#{snare}", "--cut", "{A}/bass.wav@1-2.5", "--no-match"], { write: true }),
  S("offer", ["offer", "{P}", "#{kick1}", "{A}/snare.wav", "--agent", "Claude", "--dry-run", "--json"], { write: true, dry: true }),
  // versions
  S("version", ["version", "{P}", "after edits"], { write: true }),
  S("version", ["version", "{P}"], { write: true }),
  S("versions", ["versions", "{P}"]),
  // scenes (Session View)
  S("scene", ["scene", "{P}", "list"]),
  S("scene", ["scene", "{P}", "from-sections"], { write: true }),
  S("scene", ["scene", "{P}", "list"]), S("scene", ["scene", "{P}", "list", "--json"]), S("scene", ["scene", "{P}"]),
  S("scene", ["scene", "{P}", "add", "Break", "Down"], { write: true }),
  S("scene", ["scene", "{P}", "add", "First", "--at", "1"], { write: true }),
  S("scene", ["scene", "{P}", "add"], { write: true }),
  S("scene", ["scene", "{P}", "rename", "2", "Verse", "Two"], { write: true }),
  S("scene", ["scene", "{P}", "rename", "nope", "x"], { write: true }),
  S("scene", ["scene", "{P}", "Intro", "--track", "kick", "--clip", "#{kick1}"], { write: true, cap: { slot1: /#([A-Za-z0-9_-]{16})/ } }),
  S("scene", ["scene", "{P}", "first", "--track", "kick", "--clip", "#{kick2}", "--loop", "off"], { write: true }),
  S("scene", ["scene", "{P}", "first", "--track", "kick", "--clip", "#{slot1}", "--loop", "on"], { write: true }),
  S("scene", ["scene", "{P}", "Break Down", "--track", "Strange", "--clip", "#{riff}"], { write: true }),
  S("scene", ["scene", "{P}", "Break Down", "--track", "kick", "--clip", "#{riff}"], { write: true }),
  S("scene", ["scene", "{P}", "Break Down", "--track", "Drum Kit", "--clip", "#{drumClip}"], { write: true }),
  S("scene", ["scene", "{P}", "Break Down", "--track", "snare"], { write: true }),
  S("scene", ["scene", "{P}", "Break Down", "--track", "snare", "--clip", "#nope"], { write: true }),
  S("scene", ["scene", "{P}", "list"]),
  S("scene", ["scene", "{P}", "1", "--to-arrangement", "--at", "20"], { write: true }),
  S("scene", ["scene", "{P}", "Break Down", "--to-arrangement", "--at", "30"], { write: true }),
  S("scene", ["scene", "{P}", "nope", "--to-arrangement"], { write: true }),
  S("scene", ["scene", "{P}", "first", "--track", "kick", "--clear"], { write: true }),
  S("scene", ["scene", "{P}", "first", "--track", "kick", "--clear"], { write: true }),
  S("scene", ["scene", "{P}", "delete", "3"], { write: true }),
  S("scene", ["scene", "{P}", "delete", "zzz"], { write: true }),
  S("info", ["info", "{P}"]),
  // batch: many lines, one open and one save
  S("batch", ["batch", "{P}", "--lines", "mix kick --volume -1.5\\nrename snare Snare 2\\n# a comment\\nsend kick A -9"], { write: true }),
  S("batch", ["batch", "{P}", "--lines", "mix kick --volume -2"], { write: true }),
  S("batch", ["batch", "{P}", "--lines", "mix kick --volume -3\\ntrack \"Quoted Name\" --after kick", "--dry-run"], { write: true, dry: true }),
  S("batch", ["batch", "{P}", "--lines", "mix kick --volume -3\\nnope x"], { write: true }),
  S("batch", ["batch", "{P}", "--lines", "mix kick --volume -4\\nbatch . --lines x"], { write: true }),
  S("batch", ["batch", "{P}", "--lines", "mix kick --volume -4\\nmix kick --volume x"], { write: true }),
  S("batch", ["batch", "{P}", "--lines", "info\\ntracks"], { write: true }),
  S("batch", ["batch", "{P}", "--lines", "mix kick --volume -5\\nmix snare --volume -6", "--json"], { write: true }),
  S("batch", ["batch", "{P}", "--lines", "mix kick --volume -5", "--dry-run"], { write: true, dry: true }),
  S("batch", ["batch", "{P}"], { write: true }),
  // agent names and history / diff
  S("track", ["track", "{P}", "Named", "--agent", "Claude"], { write: true }),
  S("history", ["history", "{P}"]), S("history", ["history", "{P}", "--all"]),
  S("diff", ["diff", "{P}"]), S("diff", ["diff", "{P}", "--runs", "3"]), S("diff", ["diff", "{P}", "--since", "1h"]),
  S("diff", ["diff", "{P}", "--comment", "{comment1}"]),
  S("diff", ["diff", "{P}", "--since", "soon"]),
  S("info", ["info", "{P}"]), S("info", ["info", "{P}", "--json"]), S("json", ["json", "{P}"]),
  // --json, --dry-run and "nothing changed"
  S("mix", ["mix", "{P}", "main", "--volume", "-2"], { write: true }),
  S("delete", ["delete", "{P}", "#{padNew}", "--json"], { write: true }),
  S("move", ["move", "{P}", "#{pad}", "--at", "5", "--track", "Keys", "--json"], { write: true }),
  S("move", ["move", "{P}", "#{pad}", "--at", "8", "--dry-run"], { write: true, dry: true }),
  S("trim", ["trim", "{P}", "#{pad}", "--slip", "3", "--json"], { write: true }),
  S("tempo", ["tempo", "{P}", "--json"]), S("tempo", ["tempo", "{P}", "140", "--json"], { write: true }),
  S("section", ["section", "{P}", "list", "--json"]), S("section", ["section", "{P}", "20", "End", "--dry-run"], { write: true, dry: true }),
  S("version", ["version", "{P}", "json one", "--json"], { write: true }), S("versions", ["versions", "{P}", "--json"]),
  S("info", ["info", "{P}", "--dry-run"]), S("history", ["history", "{P}", "--json"]), S("diff", ["diff", "{P}", "--json"]),
  S("rename", ["rename", "{P}", "Other Name", "--project", "--json"], { write: true }),
  // a new project
  S("new", ["new", "{R}/Made", "--name", "Made Here"], { newDir: "Made" }),
  S("new", ["new", "{R}/Made"], { newDir: "Made" }),
  S("new", ["new", "{R}/Plain", "--agent", "Codex"], { newDir: "Plain" }),
  S("new", ["new", "{R}/Tpl", "--from", "{P}"], { newDir: "Tpl" }),
  S("new", ["new", "{R}/Tpl2", "--from", "{P}", "--sections", "--name", "Template Two"], { newDir: "Tpl2" }),
  S("new", ["new", "{R}/Tpl3", "--from", "{R}/Nowhere"], { newDir: "Tpl3" }),
  // section range ops: every track's clips, automation, time comments and markers move with the section
  S("section", ["section", "{P}", "Nope", "delete"], { write: true }),
  S("section", ["section", "{P}", "Intro", "move"], { write: true }),
  S("section", ["section", "{P}", "Intro", "move", "--to", "2.2"], { write: true }),
  S("section", ["section", "{P}", "Intro", "duplicate"], { write: true }),
  S("section", ["section", "{P}", "list"]),
  S("section", ["section", "{P}", "Verse", "copy", "--to", "end"], { write: true }),
  S("section", ["section", "{P}", "list"]),
  S("section", ["section", "{P}", "2", "move", "--to", "Intro"], { write: true }),
  S("section", ["section", "{P}", "1", "move", "--to", "30"], { write: true }),
  S("section", ["section", "{P}", "Verse", "delete"], { write: true }),
  S("section", ["section", "{P}", "list"]),
  S("comments", ["comments", "{P}", "--all"]),
  S("info", ["info", "{P}"]),
  // bounce, consolidate, heal, cut, normalize, reverse, commit, export (crates/cli/src/render.rs, ops_render.rs): a stand-in
  // togeda-render (fake-render-bounce.mjs, or the real tool with TOGEDA_PARITY_RENDER) is handed the same snapshot, sources
  // and arguments by both CLIs (rdump compares them byte for byte) and answers with a made-up WAV.
  ...(() => {
    const R = { TOGEDA_RENDER: RENDER, FAKE_RENDER_DUMP: "{R}/rdump" };
    const rd = !process.env.TOGEDA_PARITY_RENDER;
    const B = (args, o = {}) => S("bounce", ["bounce", ...args], { env: R, rdump: rd, tree: true, ...o });
    const W = (cmd, args, o = {}) => S(cmd, [cmd, ...args], { write: true, env: R, rdump: rd && ["consolidate", "commit"].includes(cmd), ...o });
    return [
      S("help", ["help", "bounce"]), S("help", ["help", "consolidate"]), S("help", ["help", "export"]),
      B(["{P}"]), B(["{P}", "--json"]), B(["{P}", "{R}/out/m.wav", "--from", "2", "--to", "5"]), B(["{P}", "--track", "kick"]), B(["{P}", "--track", "Sub Bass", "{R}/out/bass.wav"]),
      B(["{P}", "--stems"]), B(["{P}", "{R}/stems", "--stems", "--from", "1", "--to", "3"]), B(["{P}", "--heard", "--tail", "2"]), B(["{P}", "--dry", "--from", "3.2", "--to", "4.3.1"]),
      B(["{P}", "--to", "1"]), B(["{P}", "--from", "9", "--to", "2"]), B(["{P}", "--track", "nosuch"]), B(["{P}", "--from", "x"]), B(["{P}", "--stems", "--json"]),
      W("heal", ["{P}", "Sub Bass"]), W("heal", ["{P}", "kick"]), W("heal", ["{P}", "#{snare}"]), W("heal", ["{P}"]), W("heal", ["{P}", "#{keys}"]), W("heal", ["{P}", "#nosuch"]), W("heal", ["{P}", "Sub Bass", "--json"]),
      W("cut", ["{P}", "kick", "--from", "2", "--to", "3"]), W("cut", ["{P}", "Sub Bass", "pad", "--from", "4.2", "--to", "6", "--close"]), W("cut", ["{P}", "snare", "--from", "5", "--to", "4"]),
      W("cut", ["{P}", "snare", "--from", "5"]), W("cut", ["{P}", "--from", "1", "--to", "2"]), W("cut", ["{P}", "nosuch", "--from", "1", "--to", "2"]), W("cut", ["{P}", "kick", "--from", "x", "--to", "2"]),
      W("cut", ["{P}", "kick", "--from", "7", "--to", "8", "--close", "--json"]), W("cut", ["{P}", "kick", "--from", "2", "--to", "3", "--dry-run"], { dry: true }),
      W("normalize", ["{P}", "kick"]), W("normalize", ["{P}", "kick", "snare", "--loudest"]), W("normalize", ["{P}", "pad", "--peak", "-3.5"]), W("normalize", ["{P}", "Sub Bass", "--peak", "-0.1", "--json"]),
      W("normalize", ["{P}", "pad", "--peak", "5"]), W("normalize", ["{P}", "pad", "--peak", "-70"]), W("normalize", ["{P}", "pad", "--peak", "abc"]), W("normalize", ["{P}"]), W("normalize", ["{P}", "#{keys}"]),
      W("reverse", ["{P}", "#{pad}"]), W("reverse", ["{P}", "snare"]), W("reverse", ["{P}", "snare", "--json"]), W("reverse", ["{P}", "#{keys}"]), W("reverse", ["{P}"]), W("reverse", ["{P}", "#nosuch"]),
      W("consolidate", ["{P}", "kick"]), W("consolidate", ["{P}", "Sub Bass", "--from", "2", "--to", "3"]), W("consolidate", ["{P}", "pad", "snare"]), W("consolidate", ["{P}", "Keys"]), W("consolidate", ["{P}", "Return"]),
      W("consolidate", ["{P}", "pad", "--from", "50", "--to", "60"]), W("consolidate", ["{P}", "nosuch"]), W("consolidate", ["{P}", "kick", "--json"]), W("consolidate", ["{P}"]),
      W("commit", ["{P}", "kick"]), W("commit", ["{P}", "Keys"]), W("commit", ["{P}", "nosuch"]), W("commit", ["{P}"]),
      S("export", ["export", "{P}"]), S("export", ["export", "{P}", "--m4a"], { env: R }), S("export", ["export", "{P}", "--m4a", "--json"], { env: R }),
    ];
  })(),
  // level, masking, analyze, compare, match, ab (crates/cli/src/ops_measure.rs): what comes before they hear the project
  ...(() => {
    const R = { TOGEDA_RENDER: RENDER, FAKE_DECODE: "measure" };
    return [
      S("analyze", ["analyze", "{P}", "--from", "5", "--to", "2"], { env: R }), S("analyze", ["analyze", "{P}", "--from", "x"], { env: R }),
      S("analyze", ["analyze", "{P}", "--to", "nope"], { env: R }), S("analyze", ["analyze", "{P}", "--at", "Kick"], { env: R }),
      S("analyze", ["analyze", "{P}", "--at", "Kick/1", "--vs"], { env: R }), S("analyze", ["analyze", "{P}", "--vs", "nosuch.togeda"], { env: R }),
      S("analyze", ["analyze", "{P}", "--vs", "10x"], { env: R }), S("analyze", ["analyze", "{P}", "--vs", "2025-13-01", "--from", "9", "--to", "3"], { env: R }),
      S("compare", ["compare", "{P}", "--from", "5", "--to", "2"], { env: R }), S("compare", ["compare", "{P}", "{A}/kick.wav", "--from", "x"], { env: R }),
      S("match", ["match", "{P}"], { env: R, write: true }),
      S("ab", ["ab", "{P}"], { env: R }), S("ab", ["ab", "{P}", "{A}/nosuch.wav"], { env: R }),
      // the numbers: togeda-render's `--analyze` and `analyze-wav` are the stand-in's (fake-render-bounce.mjs, fake-render.sh);
      // rdump compares the snapshot and sources each CLI hands it
      ...(() => {
        const D = { TOGEDA_RENDER: RENDER, FAKE_RENDER_DUMP: "{R}/rdump", FAKE_DECODE: "measure" }, rd = !process.env.TOGEDA_PARITY_RENDER;
        const M = (cmd, args, o = {}) => S(cmd, [cmd, ...args], { env: D, rdump: rd, tree: true, ...o });
        return [
          M("analyze", ["{P}"]), M("analyze", ["{P}", "--json"]), M("analyze", ["{P}", "--from", "2", "--to", "5"]), M("analyze", ["{P}", "--from", "3.2"]), M("analyze", ["{P}", "--to", "4.3.1", "--json"]),
          M("analyze", ["{P}", "--vs"]), M("analyze", ["{P}", "--vs", "last", "--json"]), M("analyze", ["{P}", "--vs", "2"]), M("analyze", ["{P}", "--vs", "3d"]), M("analyze", ["{P}", "--vs", "2020-01-01T00:00", "--from", "1", "--to", "4"]),
          M("analyze", ["{P}", "--vs", "{R}/nosuch.togeda"]), M("analyze", ["{P}", "--at", "Kick/1"]),
          M("compare", ["{P}", "{A}/pad.wav"]), M("compare", ["{P}", "{A}/pad.wav", "--json"]), M("compare", ["{P}", "{A}/pad.wav", "{A}/kick.wav", "--from", "2", "--to", "6"]),
          M("compare", ["{P}", "--before"]), M("compare", ["{P}", "--runs", "2", "--json"]), M("compare", ["{P}", "--since", "3d"]), M("compare", ["{P}", "--with", "{P}", "--from", "1", "--to", "3"]),
          M("compare", ["{P}"]), M("compare", ["{P}", "{A}/nosuch.wav"]), M("compare", ["{P}", "--since", "never"]), M("compare", ["{P}", "{A}/pad.wav", "--taste", "Mine"]),
          M("compare", ["{P}", "{A}/pad.wav", "--deep"], { env: { ...D, FAKE_MUSIC: "deep" } }), M("compare", ["{P}", "{A}/pad.wav", "--deep", "--json"], { env: { ...D, FAKE_MUSIC: "deep" } }), M("compare", ["{P}", "{A}/nosuch.wav", "--deep"]),
          M("match", ["{P}", "{A}/pad.wav"], { write: true }), M("match", ["{P}", "--track", "kick", "--cut", "250"], { write: true }),
          M("ab", ["{P}", "{A}/pad.wav"]), M("ab", ["{P}", "{A}/pad.wav", "--json"]), M("ab", ["{P}", "{A}/pad.wav", "--from", "2", "--to", "3", "--out", "{R}/out/ab.wav"]), M("ab", ["{P}", "{A}/kick.wav", "--seconds", "0.5"]), M("ab", ["{P}", "{A}/pad.wav", "--seconds", "x"]),
          M("spectrum", ["{P}"]), M("spectrum", ["{P}", "--from", "2", "--to", "4"]), M("spectrum", ["{P}", "--json"]),
          M("masking", ["{P}"]), M("masking", ["{P}", "--max", "1"]), M("masking", ["{P}", "--from", "1", "--to", "3", "--json"]), M("masking", ["{P}", "--like", "nosuch"]), M("masking", ["{P}", "--max", "x"]), M("masking", ["{P}", "--from", "9", "--to", "2"]),
          M("level", ["{P}"], { write: true }), M("level", ["{P}", "--target", "-18", "--tracks", "kick,Snare"], { write: true }), M("level", ["{P}", "--target", "-18", "--json"], { write: true }), M("level", ["{P}", "--target", "x"], { write: true }), M("level", ["{P}", "--target", "-20", "--dry-run"], { write: true, dry: true }),
        ];
      })(),
    ];
  })(),
  // project commands: locks, window, schema
  // Bars locked from Claude (Plan row): a write whose changes reach them is refused (code locked, exit 4), nothing saved;
  // the same lines in a batch say which line; a write outside them passes. (The lock is written by the Node CLI on both copies.)
  S("setup", ["plan", "{P}", "--lock", "41-48"], { setup: true }),
  S("locks", ["import", "{P}", "{A}/pad.wav", "--track", "new", "--at", "41"], { write: true }),
  S("locks", ["import", "{P}", "{A}/pad.wav", "--track", "new", "--at", "41", "--json"], { write: true }),
  S("locks", ["import", "{P}", "{A}/pad.wav", "--track", "new", "--at", "41", "--dry-run"], { write: true, dry: true }),
  S("locks", ["move", "{P}", "#{kick1}", "--at", "43"], { write: true }),
  S("locks", ["batch", "{P}", "--lines", "track Lock Probe\\nimport {A}/pad.wav --track new --at 45"], { write: true }),
  S("locks", ["batch", "{P}", "--lines", "track Lock Probe\\nimport {A}/pad.wav --track new --at 45", "--json"], { write: true }),
  S("locks", ["import", "{P}", "{A}/pad.wav", "--track", "new", "--at", "60"], { write: true }),
  S("locks", ["mix", "{P}", "kick", "--volume", "-3"], { write: true }),
  S("locks", ["tempo", "{P}", "50=100"], { write: true }),
  S("locks", ["batch", "{P}", "--lines", "track Lock Ok\\nmix kick --pan 0.2"], { write: true }),
  S("setup", ["plan", "{P}", "--lock", "1-3"], { setup: true }),
  S("locks", ["rename", "{P}", "#{snare}", "Snare B"], { write: true }),
  S("locks", ["delete", "{P}", "#{bass}"], { write: true }),
  S("locks", ["trim", "{P}", "#{pad}", "--end", "5"], { write: true }),
  S("locks", ["fade", "{P}", "#{bass}", "--in", "0.1"], { write: true }),
  S("locks", ["rename", "{P}", "kick", "Kick Track"], { write: true }),
  S("locks", ["batch", "{P}", "--lines", "mix \"Kick Track\" --volume -4\\nrename #{snare} Nope"], { write: true }),
  S("locks", ["batch", "{P}", "--lines", "mix \"Kick Track\" --volume -4\\nrename #{snare} Nope", "--json"], { write: true }),
  S("locks", ["mix", "{P}", "main", "--volume", "-2.5"], { write: true }),
  // selection and show ask the open window (a stand-in answers); not open: the words say so
  S("window", ["selection", "{P}"]), S("window", ["selection", "{P}", "--json"]), S("window", ["selection", "{P}", "--dry-run"]), S("window", ["selection"]),
  S("window", ["show", "{P}", "3"]), S("window", ["show", "{P}"]), S("window", ["show", "{P}", "-4"]), S("window", ["show", "{P}", "3-5", "--track", "kick", "--play"]),
  S("window", ["selection", "{P}"], { window: "ok" }), S("window", ["selection", "{P}", "--json"], { window: "ok" }),
  S("window", ["selection", "{P}", "--json"], { window: "dirty" }),
  S("window", ["show", "{P}", "17-25"], { window: "ok" }), S("window", ["show", "{P}", "3"], { window: "ok" }), S("window", ["show", "{P}", "3-"], { window: "ok" }),
  S("window", ["show", "{P}", "17-25", "--track", "Sub Bass", "--play"], { window: "ok" }), S("window", ["show", "{P}", "5", "--track"], { window: "ok" }),
  S("window", ["show", "{P}", "5-6-7", "--json"], { window: "ok" }), S("window", ["show", "{P}", "5", "--dry-run"], { window: "ok" }),
  S("window", ["show", "{P}", "-4"], { window: "ok" }),
  S("window", ["show", "{P}", "3"], { window: "text" }), S("window", ["selection", "{P}"], { window: "text" }),
  S("window", ["selection", "{P}"], { window: "old" }), S("window", ["show", "{P}", "3", "--json"], { window: "old" }),
  S("window", ["selection", "{P}"], { window: "quiet" }),
  S("window", ["info", "{P}"], { window: "dirty" }),
  // schema, guide, agent-brief
  ...["plan", "error", "video", "nosuch"].map((w) => S("schema", ["schema", w])),
  S("schema", ["schema"]), S("schema", ["schema", "plan", "--json"]), S("schema", ["schema", "nosuch", "--json"]), S("schema", ["schema", "--json"]), S("schema", ["schema", "error", "--dry-run"]),
  S("guide", ["guide"]), S("guide", ["guide", "--sections"]), S("guide", ["guide", "mix"]), S("guide", ["guide", "How", "things"]), S("guide", ["guide", "zzz"]), S("guide", ["guide", "--json"]), S("guide", ["guide", "mix", "--json"]),
  S("agent-brief", ["agent-brief"]), S("agent-brief", ["agent-brief", "--full"]), S("agent-brief", ["agent-brief", "--json"]), S("agent-brief", ["agent-brief"], { env: { TOGEDA_BRIEF: "full" } }), S("agent-brief", ["agent-brief", "--full", "--dry-run"]),
  S("help", ["help", "selection"]), S("help", ["help", "show"]), S("help", ["help", "guide"]), S("help", ["help", "agent-brief"]),
  // alternatives (alt, --alt), fold, project links, new's look-alike check and --icon (crates/cli/src/ops_alt.rs)
  ...(() => {
    const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="6" fill="#7678ed"/></svg>';
    const files = () => { writeFileSync(join(audio, "icon.svg"), SVG); writeFileSync(join(audio, "big.svg"), `<svg xmlns="http://www.w3.org/2000/svg">${"<g/>".repeat(6000)}</svg>`); writeFileSync(join(audio, "icon.txt"), "x"); writeFileSync(join(audio, "pic.PNG"), Buffer.alloc(100, 7)); wav(join(audio, "extra.wav"), 440, 0.5); };
    const sounds = (s) => { // "Fixture v2" and "Fixture v3": sounds (one the main has too), a bounce, a picture file; v3 has an alternative of its own
      files();
      for (const [n, own] of [["Fixture v2", ["kick.wav", "extra.wav"]], ["Fixture v3", ["snare.wav"]]]) {
        const d = join(s.root, n);
        if (!existsSync(d)) continue;
        for (const f of own) copyFileSync(join(audio, f), join(d, "Audio Files", f));
        writeFileSync(join(d, "Bounced Files", "mix.wav"), "bounce"); mkdirSync(join(d, "Picture"), { recursive: true }); writeFileSync(join(d, "Picture", "cut.mov"), "picture");
      }
      if (existsSync(join(s.root, "Fixture v3")) && !existsSync(join(s.root, "Fixture v3", "Alternatives"))) run("node", ["alt", join(s.root, "Fixture v3"), "new", "Inner"]);
    };
    const link = { HOME: "{R}/home", TOGEDA_SONGS: "{R}", DAW_BRIDGE_DATA: "{R}/appdata", DAW_BRIDGE_SONGS: "" };
    const index = (m) => (s) => { mkdirSync(join(s.root, "appdata"), { recursive: true }); writeFileSync(join(s.root, "appdata", "song-folders.json"), JSON.stringify(m)); };
    const app = { HOME: "{R}/home", TOGEDA_APP_DATA: "{R}/appdata" };
    // fold moves folders to the Mac's ~/.Trash: each side its own home there, so the second side's copy isn't "<name> 2".
    const trash = { HOME: "{R}/home" };
    const alt = (name) => [["json", "{P}", "--alt", name], ["versions", "{P}", "--alt", name], ["comments", "{P}", "--alt", name, "--all"], ["diff", "{P}", "--alt", name, "--runs", "1"]];
    const C = "Claude cut", D = "Drums only";
    return [
      S("help", ["help", "alt"]), S("help", ["help", "fold"]), S("help", ["help", "--alt"]),
      // alt
      S("alt", ["info", "{P}", "--alt", "Nope"]), S("alt", ["alt", "{P}"]), S("alt", ["alt", "{P}", "list", "--json"]), S("alt", ["alt"]), S("alt", ["alt", "{P}", "wat"]),
      S("alt", ["alt", "{P}", "new"]), S("alt", ["alt", "{P}", "new", C], { after: [["alt", "{P}"], ...alt(C)], dump: [["{P}", "--alt", C]], tree: true }),
      S("alt", ["alt", "{P}", "new", C, "--json"], { after: [["alt", "{P}", "--json"]], tree: true }),
      S("alt", ["alt", "{P}", "new", "a/b:c", "--dry-run"], { after: [["alt", "{P}"]] }), S("alt", ["alt", "{P}", "new", "Main"]), S("alt", ["alt", "{P}", "new", "  .Dots.  "]),
      S("alt", ["alt", "{P}", "rename", C, D], { after: [["alt", "{P}"], ...alt(D)], dump: [["{P}", "--alt", D]], tree: true }),
      S("alt", ["alt", "{P}", "rename", "nosuch", "x"]), S("alt", ["alt", "{P}", "rename", "Claude cut 2"]), S("alt", ["alt", "{P}", "rename", "Claude cut 2", "Main", "--json"], { after: [["alt", "{P}", "--json"]] }),
      S("alt", ["alt", "{P}", "new", "Variant", "--alt", D], { after: [["alt", "{P}", "--json"], ...alt("Variant")], dump: [["{P}", "--alt", "Variant"]], tree: true }),
      S("alt", ["alt", "{P}", "list", "--alt", "variant"]), S("alt", ["alt", "{P}/Fixture.togeda"]),
      // --alt on a read and on a write
      S("alt", ["info", "{P}", "--alt", D]), S("alt", ["info", "{P}", "--alt", "MAIN"]), S("alt", ["info", "{P}", "--alt", "drums only", "--json"]), S("alt", ["tempo", "{P}", "--alt", D]),
      S("alt", ["info", "{P}", "--alt", "Nope"]), S("alt", ["info", "{P}", "--alt"]), S("alt", ["info", "--alt", D, "{P}"]), S("alt", ["comments", "{P}", "--alt", D, "--all"]),
      S("alt", ["track", "{P}", "Alt Track", "--alt", D], { write: true, after: alt(D), dump: [["{P}", "--alt", D]] }),
      S("alt", ["mix", "{P}", "snare", "--volume", "-9", "--alt", D, "--json"], { write: true, after: alt(D), dump: [["{P}", "--alt", D]] }),
      S("alt", ["track", "{P}", "Dry Alt", "--alt", D, "--dry-run"], { write: true, dry: true, after: alt(D) }),
      S("alt", ["batch", "{P}", "--alt", "Variant", "--lines", "track B1\\nmix snare --pan 0.5"], { write: true, after: alt("Variant"), dump: [["{P}", "--alt", "Variant"]] }),
      S("alt", ["version", "{P}", "alt v", "--alt", D], { write: true, after: alt(D) }), S("alt", ["versions", "{P}", "--alt", D]),
      S("alt", ["section", "{P}", "3", "Alt Section", "--alt", D, "--agent", "Alt Agent"], { write: true, after: alt(D), tree: true }),
      S("alt", ["alt", "{P}", "new", "From Alt", "--alt", "Variant"], { after: [["alt", "{P}", "--json"], ...alt("From Alt")], dump: [["{P}", "--alt", "From Alt"]] }),
      // new: look-alike names and the app's folders
      S("new", ["new", "{R}/Fixture v2"]), S("new", ["new", "{R}/Fixture v2", "--json"]), S("new", ["new", "{R}/Made 2"]), S("new", ["new", "{R}/Plain copy", "--name", "Plain copy"]), S("new", ["new", "{R}/Tpl (take 2)"]),
      S("new", ["new", "{R}/Fixture v2", "--force"], { newDir: "Fixture v2" }), S("new", ["new", "{R}/Fixture v3", "--force", "--name", "Third"], { newDir: "Fixture v3" }),
      S("new", ["new", "{R}/Windhover v4"], { newDir: "Windhover v4" }), S("new", ["new", "{R}/Windhover test 2"]), S("new", ["new", "{R}/Windhover v5b", "--force"], { newDir: "Windhover v5b" }),
      S("new", ["new", "{R}/Fixture"]),
      S("new", ["new", "{R}/home/Music/Togeda/Keep Me"], { env: app, prep: index({ a1: { folder: "Keep Me", name: "My Beat" }, a2: { folder: "Bare" } }) }),
      S("new", ["new", "{R}/home/Music/Togeda/Bare"], { env: app }),
      S("new", ["new", "{R}/home/Music/Togeda/Fresh"], { env: app, newDir: "home/Music/Togeda/Fresh" }),
      // fold
      S("fold", ["fold", "{P}"], { env: trash }), S("fold", ["fold", "{P}", "{R}/Fixture"], { env: trash }), S("fold", ["fold", "{P}", "{P}/Alternatives/Drums only"], { env: trash }), S("fold", ["fold", "{P}", "{R}/nosuch"], { env: trash }), S("fold", ["fold", "{R}/nosuch", "{R}/Windhover v4"], { env: trash }),
      S("fold", ["fold", "{P}", "{R}/Fixture v2", "{R}/Fixture v3", "--dry"], { env: trash, prep: sounds, tree: true }),
      S("fold", ["fold", "{P}", "{R}/Fixture v2", "{R}/Fixture v3", "--dry", "--json"], { env: trash }), S("fold", ["fold", "{P}", "{R}/Windhover v5b", "--dry-run"], { env: trash, tree: true }),
      S("fold", ["fold", "{P}", "{R}/Fixture v2", "{R}/Fixture v3"], { env: trash, tree: true, after: [["alt", "{P}", "--json"], ["json", "{P}", "--alt", "v2"], ["json", "{P}", "--alt", "v3"], ["json", "{P}", "--alt", "Inner"]], dump: [["{P}", "--alt", "v2"], ["{P}", "--alt", "Inner"]] }),
      S("fold", ["fold", "{P}", "{R}/Fixture v2"], { env: trash }), S("fold", ["fold", "{P}/Fixture.togeda", "{R}/Windhover v4", "--json"], { env: trash, tree: true, after: [["alt", "{P}", "--json"]] }),
      // project links: the app's index first, else the id inside each project
      S("link", ["info", "togeda://project/{PID}/Fixture"], { env: link }), S("link", ["info", "https://studio.togeda.app/p/{PID}", "--json"], { env: link }),
      S("link", ["mix", "togeda://project/{PID}/Fixture", "snare", "--volume", "-4", "--agent", "Linker"], { env: link, write: true }),
      S("link", ["info", "togeda://project/{PID}", "--alt", D], { env: link }), S("link", ["alt", "togeda://project/{PID}/Fixture"], { env: link }),
      S("link", ["info", "https://studio.togeda.app/p/some-name/ABCDEFGHIJKLMNOP"], { env: link }), S("link", ["info", "togeda://project/ffffffff-ffff-ffff-ffff-ffffffffffff", "--json"], { env: link }),
      S("link", ["info", "togeda://project/short"], { env: link }), S("link", ["info", "http://localhost:5173/p/{PID}"], { env: link }), S("link", ["info", "togeda://project/{PID}/Fixture"], { env: { ...link, TOGEDA_SONGS: "{R}/nowhere" } }),
      S("link", ["info", "togeda://project/11111111-2222-3333-4444-555555555555"], { env: link, prep: index({ "11111111-2222-3333-4444-555555555555": { folder: "Tpl" }, "22222222-2222-3333-4444-555555555555": { folder: "../Tpl" } }) }),
      S("link", ["info", "togeda://project/22222222-2222-3333-4444-555555555555"], { env: link }),
      // --icon
      S("icon", ["mix", "{P}", "snare", "--volume", "-2", "--agent", "Codex", "--icon", "{A}/icon.svg"], { write: true, prep: files }),
      S("icon", ["mix", "{P}", "snare", "--volume", "-2", "--agent", "Codex", "--icon", "{A}/icon.svg"], { write: true }),
      S("icon", ["mix", "{P}", "snare", "--volume", "-3", "--icon", "{A}/icon.svg", "--agent", "Codex"], { write: true }),
      S("icon", ["track", "{P}", "Iconic", "--icon", "{A}/pic.PNG", "--agent", "Other", "--json"], { write: true }), S("icon", ["track", "{P}", "Iconic 2", "--icon", "{A}/icon.svg", "--dry-run"], { write: true, dry: true }),
      S("icon", ["info", "{P}", "--icon", "{A}/icon.svg"]), S("icon", ["info", "{P}", "--icon"]), S("icon", ["mix", "{P}", "snare", "--volume", "-5", "--icon"], { write: true }),
      S("icon", ["mix", "{P}", "snare", "--volume", "-6", "--icon", "{A}/big.svg"], { write: true }), S("icon", ["mix", "{P}", "snare", "--volume", "-6", "--icon", "{A}/icon.txt", "--json"], { write: true }),
      S("icon", ["mix", "{P}", "snare", "--volume", "-6", "--icon", "{A}/none.png"], { write: true }),
      S("icon", ["mix", "{P}", "snare", "--volume", "-7", "--agent", "EnvAgent"], { write: true, env: { TOGEDA_AGENT_ICON: "{A}/icon.svg" } }),
      S("icon", ["batch", "{P}", "--lines", "mix snare --pan 0.1\\ntrack Z", "--icon", "{A}/icon.svg", "--agent", "Batcher"], { write: true }),
      S("icon", ["batch", "{P}", "--lines", "mix snare --pan 0.1", "--icon", "{A}/icon.svg", "--agent", "Batcher"], { write: true }),
      S("icon", ["mix", "{P}", "snare", "--volume", "-8", "--icon", "{A}/icon.svg", "--alt", D, "--agent", "AltIcon"], { write: true, after: alt(D), dump: [["{P}", "--alt", D]] }),
    ];
  })(),
  // picture (crates/cli/src/ops_picture.rs): a stand-in togeda-picture (fake-picture.mjs) answers from small JSON "videos"
  ...(() => {
    const pic = { TOGEDA_PICTURE: PICTURE };
    const files = () => {
      writeFileSync(join(audio, "clip.mov"), JSON.stringify({ w: 1920, h: 1080, fps: 25, dur: 12.5, tc: 90000, cuts: [3.5, 7.25] }));
      writeFileSync(join(audio, "clip2.mov"), JSON.stringify({ w: 1280, h: 720, fps: 23.976, dur: 20.04, tc: 86400, cuts: [2, 4.0004, 9.5] }));
      writeFileSync(join(audio, "ntsc.mov"), JSON.stringify({ w: 1920, h: 1080, fps: 29.97, dur: 61.5, tc: 107892, cuts: [1.001, 30.03] }));
      writeFileSync(join(audio, "nocuts.mov"), JSON.stringify({ w: 640, h: 360, fps: 30, dur: 2, tc: 0 }));
      writeFileSync(join(audio, "broken.mov"), JSON.stringify({ broken: true }));
      writeFileSync(join(audio, "anim.svg"), '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 500" data-fps="24" data-cuts="2 3.5 99"><rect width="10" height="10"><animate attributeName="x" dur="4s" begin="1s" repeatCount="2"/></rect></svg>');
      writeFileSync(join(audio, "anim2.svg"), '<svg width="300px" height="200"><circle r="5"><set dur="0:01:30" begin="500ms"/></circle></svg>');
      writeFileSync(join(audio, "loop.svg"), '<svg><animate dur="2s" repeatCount="indefinite"/></svg>');
      writeFileSync(join(audio, "bad.svg"), "<html>no svg</html>");
      writeFileSync(join(audio, "page.html"), '<!doctype html><html data-duration="8.5" data-size="1280x720"><head><meta name="togeda:fps" content="60"><meta name="togeda:cuts" content="1, 2.5 20"><meta name="togeda:duration" content="12"></head><body></body></html>');
      writeFileSync(join(audio, "plain.htm"), "<p>hello</p>");
      writeFileSync(join(audio, "huge.html"), `<html>${"x".repeat(2_100_000)}</html>`);
      writeFileSync(join(audio, "list.cut"), JSON.stringify({ w: 1281, h: 721, fps: 24, shots: [{ src: "a.mov", in: 0, out: 4 }, { src: "b.mov", in: 1, out: 3, xf: 0.5 }], layers: [{ kind: "text", text: "Hello", from: 1, to: 5, fade: 0.2 }] }));
      writeFileSync(join(audio, "bad.cut"), '{"shots":[{"src":"a.mov","in":2,"out":1}]}');
      writeFileSync(join(audio, "worse.cut"), "{nope");
    };
    const to = (...x) => ["picture", ...x];
    return [
      S("picture", to(), { env: pic, prep: files }), S("picture", to("{A}/nosuch.mov"), { env: pic }), S("picture", to("{A}/clip.mov", "--json")),
      S("picture", to("{A}/clip.mov"), { env: pic }), S("picture", to("{A}/clip.mov", "--json"), { env: pic }), S("picture", to("{A}/ntsc.mov"), { env: pic }), S("picture", to("{A}/clip2.mov", "--json"), { env: pic }),
      S("picture", to("{A}/nocuts.mov"), { env: pic }), S("picture", to("{A}/broken.mov"), { env: pic }), S("picture", to("{A}/broken.mov", "--json"), { env: pic }),
      S("picture", to("{A}/clip.mov", "--frames", "{R}/stills"), { env: pic }), S("picture", to("{A}/clip2.mov", "--frames", "{R}/stills2", "--json"), { env: pic }),
      S("picture", to("{A}/clip.mov", "--to", "{P}"), { env: pic }), S("picture", to("{A}/clip2.mov", "--to", "{P}", "--json"), { env: pic }), S("picture", to("{A}/clip.mov", "--to", "{R}/nosuch"), { env: pic }),
      S("picture", to("{A}/clip.mov", "--to"), { env: pic }),
      // markers on a project of its own: the fixture has a section at bar 1, and which of two markers at one tick shows is down to their random ids
      S("setup", ["new", "{R}/Marked"], { setup: true }),
      S("picture", to("{A}/clip.mov", "--to", "{R}/Marked", "--markers"), { env: pic, after: [["json", "{R}/Marked"], ["history", "{R}/Marked"]], dump: [["{R}/Marked"]] }),
      S("picture", to("{A}/clip2.mov", "--to", "{R}/Marked", "--attach", "--markers", "--json"), { env: pic, after: [["json", "{R}/Marked"], ["history", "{R}/Marked"]], dump: [["{R}/Marked"]], cmp: "Marked/Picture/clip2.mov" }),
      S("picture", to("{A}/clip.mov", "--to", "{P}", "--attach", "--dry-run"), { env: pic, write: true, dry: true }),
      S("picture", to("{A}/clip.mov", "--to", "{P}", "--attach"), { env: pic, write: true, cmp: "Fixture/Picture/clip.mov" }),
      S("picture", to("{A}/clip.mov", "--to", "{P}", "--attach", "--agent", "Cutter"), { env: pic, write: true }),
      S("picture", to("{A}/ntsc.mov", "--to", "{P}", "--attach", "--json"), { env: pic, write: true, cmp: "Fixture/Picture/ntsc.mov" }),
      S("picture", to("{A}/nocuts.mov", "--to", "{P}", "--attach"), { env: pic, write: true }),
      // code pictures: svg, html and cut lists (their numbers come from the text)
      S("picture", to("{A}/anim.svg")), S("picture", to("{A}/anim.svg", "--json")), S("picture", to("{A}/anim2.svg")), S("picture", to("{A}/loop.svg", "--json")), S("picture", to("{A}/bad.svg")),
      S("picture", to("{A}/bad.svg", "--json")), S("picture", to("{A}/page.html")), S("picture", to("{A}/page.html", "--json")), S("picture", to("{A}/plain.htm")), S("picture", to("{A}/huge.html")),
      S("picture", to("{A}/list.cut")), S("picture", to("{A}/list.cut", "--json")), S("picture", to("{A}/bad.cut")), S("picture", to("{A}/worse.cut"), { gap: true }),
      S("picture", to("{A}/anim.svg", "--to", "{P}")), S("picture", to("{A}/anim.svg", "--to", "{P}", "--json")),
      S("picture", to("{A}/anim.svg", "--to", "{P}", "--attach", "--dry-run"), { write: true, dry: true }),
      S("picture", to("{A}/anim.svg", "--to", "{P}", "--attach"), { write: true, cmp: "Fixture/Picture/anim.svg" }),
      S("picture", to("{A}/anim.svg", "--to", "{P}", "--attach"), { write: true }),
      S("picture", to("{A}/page.html", "--to", "{P}", "--attach", "--json"), { write: true }),
      S("picture", to("{A}/list.cut", "--to", "{P}", "--attach"), { write: true }),
      S("picture", to("{A}/anim2.svg", "--to", "{P}", "--attach"), { write: true }),
    ];
  })(),
  // video (crates/cli/src/ops_video.rs): a cut list in {P}'s Picture/, drawn and measured by the stand-in togeda-picture
  ...(() => {
    const pic = { TOGEDA_PICTURE: PICTURE };
    const foot = (s) => {
      const d = join(s.dir, "Picture"); mkdirSync(d, { recursive: true });
      writeFileSync(join(audio, "vlist.cut"), JSON.stringify({ w: 1280, h: 720, fps: 24, shots: [{ src: "a.mov", in: 0, out: 4 }, { src: "b.mov", in: 1, out: 3, xf: 0.5 }], layers: [{ kind: "text", text: "Hello", from: 1, to: 5, fade: 0.2 }] }));
      writeFileSync(join(d, "a.mov"), JSON.stringify({ w: 1920, h: 1080, fps: 25, dur: 6, cuts: [2, 4], bright: [0.2, 0.5, 0.7], move: [0.01, 0.06, 0.002] }));
      writeFileSync(join(d, "b.mov"), JSON.stringify({ w: 1280, h: 720, fps: 24, dur: 5, cuts: [], bright: [0.4] }));
      writeFileSync(join(d, "c.mov"), JSON.stringify({ w: 1280, h: 720, fps: 24, dur: 9, cuts: [1.5, 3.25, 7], bright: [0.01, 0.5, 0.3, 0.9] }));
    };
    const v = (args, o = {}) => S("video", ["video", "{P}", ...args], { env: pic, ...o });
    const w = (args, o = {}) => v(args, { write: true, ...o });
    return [
      v(["show"], { prep: foot }), v(["schema"]), v(["nosuch"]), w(["add", "a.mov"]), w(["file", "{A}/vlist.cut"]), v(["show"]), v(["show", "--json"]), v([]),
      w(["add", "c.mov", "--in", "1", "--out", "3", "--at", "5", "--xf", "0.25"]), w(["add", "c.mov", "--fit", "--zoom", "1,1.2", "--speed", "2"]), w(["add", "nosuch.mov"]), w(["add", "c.mov", "--dry-run"], { dry: true }),
      w(["set", "shot", "1", "out=3.5"]), w(["set", "layer", "1", "text=Hi there", "size=80"]), w(["set", "shot", "9", "out=1"]), w(["remove", "shot", "4"]),
      w(["layer", "text", "text=Bye", "from=2", "to=4", "size=64"]), w(["layer", "box", "from=0", "to=3", "x=10", "y=10", "w=200", "h=80", "color=#112233"]), w(["title", "Hello world", "--from", "1", "--to", "3"]),
      w(["title", "Letters", "--from", "4", "--to", "6", "by=letter"]), w(["key", "1", "t=1", "opacity=0", "ease=out"]), w(["key", "1", "t=2", "opacity=1"]), w(["key", "9", "t=1", "x=1"]),
      w(["move", "layer", "3", "1"]), w(["move", "shot", "2", "1"]), w(["remove", "layer", "3"]),
      v(["grid"]), v(["grid", "1", "5", "--by", "beat"]), w(["snap"]), w(["snap", "--to", "beat", "--what", "all", "--max", "0.4"]), w(["fit", "1", "2", "5"]), w(["fit", "1", "2", "5", "--stretch"]),
      w(["follow", "1", "opacity", "loudness", "0.5", "--mix", "{A}/kick.wav"]), w(["env", "--mix", "{A}/snare.wav"]), v(["spot", "1", "100,100"]), v(["spot", "2.5", "10,10,50,50"]),
      v(["diff"]), v(["describe", "1"]), v(["describe", "2.5"]), v(["check"]), v(["check", "--mix", "{A}/kick.wav"]),
      v(["frames", "--at", "1,2", "--out", "{R}/vf"]), v(["sheet", "--every", "2", "--out", "{R}/vs.jpg"]), v(["sheet", "--at", "1,3", "--cols", "2", "--out", "{R}/vs2.jpg"]), v(["strip", "0", "4", "--out", "{R}/vst.jpg"]),
      v(["shots"]), v(["shots", "a.mov", "--min", "0.5"]), v(["shots", "a.mov"]), v(["proxies"]), v(["export", "{R}/o.mov"]), v(["export", "{R}/o.mov", "--codec", "prores"]),
      // `comments` on a cut list's picture: the layers and shot under each pin (`under`)
      S("video", ["comment", "{P}", "pin on the title", "--spot", "0.5,0.5", "--at", "2"], { env: pic, write: true }),
      S("video", ["comment", "{P}", "pin on a box", "--spot", "0,0,1,1", "--at", "3"], { env: pic, write: true }),
      S("video", ["comment", "{P}", "pin far corner", "--spot", "0.99,0.99", "--at", "30"], { env: pic, write: true }),
      S("video", ["comments", "{P}"], { env: pic }), S("video", ["comments", "{P}", "--json"], { env: pic }),
    ];
  })(),
  // conform (crates/cli/src/ops_conform.rs): cut A's shots (b 0.05 / 0.45 / 0.9) come back in another order, one gone, one new
  ...(() => {
    const pic = { TOGEDA_PICTURE: PICTURE };
    const cuts = () => {
      const mk = (name, cuts, bright, dur = 6) => writeFileSync(join(audio, name), JSON.stringify({ w: 1280, h: 720, fps: 24, dur, tc: 0, cuts, bright }));
      mk("cutA.mov", [2, 4], [0.05, 0.45, 0.9]);
      mk("cutB.mov", [1.5, 3.5, 5], [0.45, 0.05, 1.0, 0.9], 6.5);
      mk("cutC.mov", [2, 4], [0.05, 0.45, 0.9]);
      mk("cutD.mov", [2], [0.05, 0.45], 4);
      mk("cutE.mov", [2, 4], [0.05, 0.45, 0.9], 6);
      writeFileSync(join(audio, "cutF.mov"), JSON.stringify({ w: 1280, h: 720, fps: 30, dur: 6, cuts: [2], bright: [0.05, 0.45] }));
      writeFileSync(join(audio, "cutBad.mov"), JSON.stringify({ broken: true }));
    };
    const su = (...args) => S("setup", args, { setup: true });
    const tail = { after: [["json", "{R}/Conf"], ["history", "{R}/Conf"]], dump: [["{R}/Conf"]] };
    const c = (args, o = {}) => S("conform", ["conform", "{R}/Conf", ...args], { env: pic, ...tail, ...o });
    return [
      su("new", "{R}/Conf"), su("import", "{R}/Conf", "{A}/kick.wav", "--at", "1"), su("import", "{R}/Conf", "{A}/snare.wav", "--at", "2", "--track", "new"), su("import", "{R}/Conf", "{A}/kick.wav", "--at", "3", "--track", "1"),
      su("section", "{R}/Conf", "2", "Verse"), su("section", "{R}/Conf", "3", "Chorus"), su("comment", "{R}/Conf", "late idea", "--at", "3"), su("comment", "{R}/Conf", "early idea", "--at", "1"),
      c(["{A}/cutB.mov"], { prep: cuts }), c([]), c(["{A}/nosuch.mov"]),
      S("conform", ["picture", "{A}/cutA.mov", "--to", "{R}/Conf", "--attach"], { env: pic, ...tail }),
      c(["{A}/cutA.mov"]), c(["{A}/cutBad.mov"]), c(["{A}/cutF.mov"]), c(["{A}/cutB.mov", "--dry-run"]),
      c(["{A}/cutB.mov", "--json"]), c(["{A}/cutB.mov"]), c(["{A}/cutC.mov", "--from", "{A}/cutA.mov"]), c(["{A}/cutD.mov"]), c(["{A}/cutE.mov", "--from", "{A}/nosuch.mov"]),
    ];
  })(),
  // a write while the window has the project open is handed to it (.togeda-inbox/<id>.togeda), which writes the file
  S("handoff", ["mix", "{P}", "snare", "--volume", "-1.5"], { write: true, window: "ok" }),
  S("handoff", ["mix", "{P}", "snare", "--volume", "-2.5", "--json"], { write: true, window: "ok" }),
  S("handoff", ["batch", "{P}", "--lines", "mix snare --pan 0.3\\ntrack Handoff"], { write: true, window: "ok" }),
  S("handoff", ["mix", "{P}", "snare", "--volume", "-3.5", "--dry-run"], { write: true, dry: true, window: "ok" }),
  S("handoff", ["mix", "{P}", "snare", "--volume", "-4.5"], { write: true, window: "dirty" }),
  S("handoff", ["mix", "{P}", "snare", "--volume", "-5.5"], { write: true, window: "text" }),
  S("handoff", ["mix", "{P}", "snare", "--volume", "-5.5", "--json"], { write: true, window: "text" }),
  S("handoff", ["mix", "{P}", "snare", "--volume", "-6.5"], { write: true, window: "old" }),
  S("handoff", ["info", "{P}"], { window: "ok" }),
  S("handoff", ["mix", "{P}", "snare", "--volume", "-7.5"], { write: true, window: "quiet" }),
  // plugins and fx (crates/cli/src/ops_fx.rs): the plug-in lists come from a made-up scan cache (TOGEDA_APP_DATA); what
  // needs the plug-in host (units, show, presets, learned parameter names) runs only with TOGEDA_PARITY_HOST.
  ...(() => {
    const scan = (s) => {
      mkdirSync(join(s.root, "appdata"), { recursive: true });
      writeFileSync(join(s.root, "appdata", "vst3-cache.json"), JSON.stringify({ bundles: { a: { classes: [{ uid: "AAAA", name: "Pro-Q 3", vendor: "FabFilter", sub: "Fx|EQ" }, { uid: "BBBB", name: "Pro-Q 3", vendor: "Other", sub: "Fx" }, { uid: "CCCC", name: "Dark Synth", vendor: "Acme", sub: "Instrument|Synth" }, { uid: "DDDD", name: "Both", vendor: "Acme", sub: "Instrument|Fx" }] }, b: { classes: [{ uid: "EEEE", name: "Pro-L 2", vendor: "FabFilter" }] } } }));
      writeFileSync(join(s.root, "appdata", "clap-cache.json"), JSON.stringify({ files: { c: { plugins: [{ id: "acme.clap", name: "Clapper", vendor: "Acme", features: "instrument|synth" }] } } }));
      writeFileSync(join(s.root, "appdata", "settings.json"), JSON.stringify({ hiddenFormats: [] }));
    };
    const app = { TOGEDA_APP_DATA: "{R}/appdata" };
    const T = "Test:Bridge:Gain:1";
    const F = (args, o = {}) => S("fx", ["fx", "{P}", ...args], { env: app, prep: scan, ...o });
    const W = (args, o = {}) => F(args, { write: true, ...o });
    const noHost = HOST ? [] : [
      W(["kick", "param", "1", "gain", "-6dB"]), W(["kick", "param", "1", "gain", "0.25"]), F(["kick", "show", "1"]), F(["kick", "presets", "1"]), W(["kick", "preset", "1", "x"]),
    ];
    return [
      S("plugins", ["plugins"], { env: app, prep: scan }), S("plugins", ["plugins", "pro-q"], { env: app, prep: scan }), S("plugins", ["plugins", "acme", "--json"], { env: app, prep: scan }), S("plugins", ["plugins", "zzzz"], { env: app, prep: scan }),
      F(["kick"]), F(["main"]), F(["nosuch"]), F([]),
      W(["kick", "add", T]), W(["kick", "add", "Pro-Q 3"]), W(["kick", "add", "Pro-Q 3 VST3", "--at", "1"]), W(["kick", "add", "FabFilter Pro-L 2"]),
      W(["kick", "add", "Nonesuch"]), W(["kick", "add", "Pro"]), W(["kick", "add", "Dark Synth"]), W(["Keys", "add", "Dark Synth"]), W(["Keys", "add", "Clapper"]),
      W(["main", "add", T]), W(["snare", "add", T, "--json"]), W(["snare", "add", T, "--dry-run"]),
      F(["kick"]), F(["kick", "--json"]),
      W(["kick", "bypass", "2", "on"]), W(["kick", "bypass", "2", "off"]), W(["kick", "bypass", "Pro-L 2"]), W(["kick", "bypass", "9"]),
      W(["kick", "move", "1", "3"]), W(["kick", "move", "3", "1"]), W(["kick", "move", "1", "x"]),
      W(["kick", "rack", "1", "2", "--name", "Pair"]), W(["kick", "rack"]), W(["kick", "rack", "9"]),
      F(["kick", "macro", "1"]), F(["kick", "macro", "Pair"]), F(["kick", "macro", "7"]),
      W(["kick", "macro", "1", "1", "--name", "Boost"]), W(["kick", "macro", "1", "1", "0.5"]), W(["kick", "macro", "1", "9"]), W(["kick", "macro", "1", "0"]),
      W(["kick", "macro", "1", "2", "--map", "1/gain"]), W(["kick", "macro", "1", "2", "--map", "gain"]), W(["kick", "macro", "1", "2", "--map", "4/gain"]),
      W(["kick", "macro", "Pair", "1", "--map", "Test Gain/gain", "--min", "0.2", "--max", "0.8"]), W(["kick", "macro", "Pair", "1", "0.75"]), F(["kick", "macro", "Pair"]),
      W(["kick", "macro", "Pair", "1", "--unmap", "Test Gain/gain"]), W(["kick", "macro", "Pair", "1", "--name", ""]), F(["kick", "macro", "Pair"]),
      W(["kick", "param", "1", "gain"]), W(["kick", "param", "nosuch", "gain", "0.5"]),
      W(["kick", "bogus", "1"]), W(["kick", "remove", "1"]), W(["kick", "remove", "9"]),
      F(["kick"]), W(["kick", "remove", "Pro-L 2"]), F(["kick"]),
      ...noHost,
    ];
  })(),
  // offer for a plug-in (crates/cli/src/ops_offer.rs): --now and --state need no host; --preset does
  ...(() => {
    const app = { TOGEDA_APP_DATA: "{R}/appdata" };
    const T = "Test:Bridge:Gain:1";
    const prep = (s) => { writeFileSync(join(s.root, "st1.txt"), Buffer.from('<Preset PatchName="Warm Pad"/>').toString("base64") + "\n"); writeFileSync(join(s.root, "st2.bin"), Buffer.from("raw settings bytes here, not base64!")); };
    const O = (args, o = {}) => S("offer", ["offer", "{P}", ...args], { env: app, write: true, prep, ...o });
    return [
      S("offer", ["fx", "{P}", "snare", "add", T], { env: app, write: true, setup: true }),
      O(["snare/1", "--now"]), O(["snare/1", "--state", "{R}/st1.txt", "--name", "Warm", "--why", "soft"]),
      O(["snare/1", "--state", "{R}/st2.bin", "--state", "{R}/nosuch.txt"]), O(["snare/1", "--state", "{R}/st2.bin", "--bars", "2-3"]),
      O(["snare/1", "--list"], { write: false }), O(["snare/1", "{A}/kick.wav"]), O(["snare/1", "--keep", "1"]), O(["snare/1", "--keep", "9"]), O(["snare/1", "--list"], { write: false }),
      O(["snare/1", "--clear"]), O(["snare/1", "--now"]),
      ...(HOST ? [O(["snare/1", "--preset", "Nonesuch"])] : [O(["snare/1", "--preset", "x"])]),
    ];
  })(),
  // offer, more: levels matched (the stand-in render decodes mp3), a warped clip, Freesound ids and Main's plug-ins
  ...(() => {
    const T = "Test:Bridge:Gain:1";
    const env = { TOGEDA_RENDER: RENDER, TOGEDA_APP_DATA: "{R}/appdata", HOME: "{R}/home", FREESOUND_API_KEY: "" };
    const prep = (s) => { writeFileSync(join(s.root, "st1.txt"), Buffer.from('<Preset PatchName="Warm Pad"/>').toString("base64") + "\n"); mkdirSync(join(s.root, "home"), { recursive: true }); };
    const O = (args, o = {}) => S("offer", ["offer", "{P}", ...args], { env, write: true, prep, ...o });
    return [
      O(["#{kick2}", "{A}/snare.wav", "--why", "louder"]), O(["#{kick2}", "{A}/loop.mp3", "--name", "Mp3 loop"]), O(["#{kick2}", "--cut", "{A}/bass.wav@1-2"]),
      O(["#{kick2}", "{A}/bad.mp3"]), O(["#{kick2}", "{A}/pad.wav", "--replace", "--json"]), O(["#{kick2}", "--list"], { write: false }),
      O(["#{kick2}", "freesound:123"]), O(["#{kick2}", "freesound:x"]),
      O(["#{kick2}", "freesound:1"], { env: { ...env, FREESOUND_API_KEY: "abc" } }),
      S("setup", ["warp", "{P}", "#{kick1}", "on", "--bpm", "100"], { setup: true }),
      O(["#{kick1}", "{A}/snare.wav"]), O(["#{kick1}", "{A}/pad.wav", "--cut", "{A}/bass.wav@0-1.5"]), O(["#{kick1}", "--list"], { write: false }), O(["#{kick1}", "--keep", "2"]),
      S("setup", ["fx", "{P}", "main", "add", T], { env, setup: true }),
      O(["main/1", "--state", "{R}/st1.txt", "--name", "Warm", "--why", "soft"]), O(["Main/1", "--list"], { write: false }), O(["main/1", "--keep", "1"]),
      O(["main/2", "--list"], { write: false }), O(["main/1", "{A}/kick.wav"]), O(["main/1", "--clear"]), O(["main/1", "--now"]),
      S("import", ["import", "{P}", "{A}/loop.mp3", "--track", "new"], { env, write: true }), S("import", ["import", "{P}", "{A}/bad.mp3"], { env, write: true }),
      S("import", ["import", "{P}", "{A}/loop.mp3"], { env: { TOGEDA_RENDER: "{R}/no-such-render" }, write: true }),
    ];
  })(),
  // library and Spectrasonics fx (crates/cli/src/library.rs, omni.rs): made-up Spectrasonics .db files under a fixture HOME
  // (a file table, then the bodies: never real vendor content), a made-up sound map and FX map; what loads a patch into a
  // live plug-in (fx … patch, fxrack, effect, omni; offer --patch) runs only with TOGEDA_PARITY_HOST.
  ...(() => {
    const att = (o) => Object.entries(o).map(([k, v]) => `${k}=${v}`).join(";");
    const prt = (name, a) => `<Patch name="${name}" ATTRIB_VALUE_DATA="${att(a)}"><SynthEngine Mix="1"><PART n="1"/></SynthEngine></Patch>`;
    const fxr = (a, mods) => `<Rack ATTRIB_VALUE_DATA="${att(a)}">${mods.map((m) => `<EFFMODULE Kind="${m}" >x</EFFMODULE>`).join("")}</Rack>`;
    const db = (tree) => {
      let body = "", head = "<FileSystem>";
      const walk = (t) => { for (const [k, v] of Object.entries(t)) { if (typeof v === "string") { head += `<FILE name="${k}" offset="${Buffer.byteLength(body)}" size="${Buffer.byteLength(v)}"/>`; body += v; } else { head += `<DIR name="${k}">`; walk(v); head += "</DIR>"; } } };
      walk(tree);
      return Buffer.from(head + "</FileSystem>\n" + body);
    };
    const prep = (s) => {
      const root = join(s.root, "home/Library/Application Support/Spectrasonics/STEAM/Omnisphere/Settings Library");
      mkdirSync(join(root, "Patches/Factory"), { recursive: true }); mkdirSync(join(root, "Presets/FX"), { recursive: true });
      writeFileSync(join(root, "Patches/Factory/Pads &amp; Strings.db"), db({ Pads: { "Warm Glass.prt_omn": prt("Warm Glass", { Category: "Pads", Mood: "Warm;Dark", Genre: "Ambient", Description: "A slow &amp; soft pad" }), "Dark Choir.prt_omn": prt("Dark Choir", { Category: "Vocal", Mood: "Dark", Timbre: "Airy" }) }, "Keys.mlt_omn": "<Multi/>", "Pluck Bell.prt_omn": prt("Pluck Bell", { Category: "Plucks", Mood: "Bright", Description: "Short bell" }) }));
      writeFileSync(join(root, "Patches/Factory/Drums.db"), db({ "Distant Kick.prt_omn": prt("Distant Kick", { Category: "Drums", Genre: "Techno" }), "Tight Snare.prt_omn": prt("Tight Snare", { Category: "Drums", Mood: "Punchy" }) }));
      writeFileSync(join(root, "Presets/FX/Racks.db"), db({ Space: { "Big Room.fxr_rmx": fxr({ Category: "Space" }, ["a", "b"]) }, "PRO-Verb": { "Ambience.fxp_rmx": fxr({}, ["c"]) } }));
      const L = join(s.root, "libs");
      mkdirSync(join(L, "sound-map"), { recursive: true }); mkdirSync(join(L, "fx-vibes"), { recursive: true });
      const rows = [{ product: "Omnisphere", name: "Warm Glass", folder: "Pads &amp; Strings/Pads", roles: "pad", attackMs: 120, cen: 900.4, width: "wide", mud: 0.2, rough: "1/0.9/1.1", motion: 0.3, wet: 0.5, tailMs: 2400 }, { product: "Omnisphere", name: "Pluck Bell", folder: "Pads &amp; Strings", roles: "pluck", attackMs: 4, cen: 3100, width: "some", mud: 0.1, rough: "1/1/1", motion: 0.1, wet: 0.2, range: "C3-C5" }, { product: "Omnisphere", name: "Distant Kick", folder: "Drums", roles: "drums", attackMs: 3, cen: 120, width: "mono", mud: 0.5, tailMs: 300, lowShare: 0.8, rough: "1/1/1" }, { product: "Omnisphere", name: "Tight Snare", folder: "Drums", roles: "drums", attackMs: 2, cen: 1800, width: "mono", mud: 0.1, tailMs: 120, rough: "1/1/1" }, { product: "Omnisphere", name: "Broken", folder: "Drums", error: "x" }];
      rows.forEach((r, i) => writeFileSync(join(L, "sound-map", `r${i}.json`), JSON.stringify(r)));
      [{ product: "Omnisphere", kind: "effect", name: "Ambience", folder: "PRO-Verb", source: "pad", delta: { decay: 1800, wm: 120, cen: -0.2, grit: 0, level: -1.5, wet: 0.4, motion: 0, harsh: 0 } }, { product: "Omnisphere", kind: "rack", name: "Big Room", folder: "Space", source: "pad", delta: { decay: null, wm: 200, cen: 0.1, grit: 0.1, level: -3, wet: 0.2, motion: 0.1, harsh: 0 } }].forEach((r, i) => writeFileSync(join(L, "fx-vibes", `f${i}.json`), JSON.stringify(r)));
      mkdirSync(join(s.root, "appdata"), { recursive: true });
      writeFileSync(join(s.root, "appdata", "vst3-cache.json"), JSON.stringify({ bundles: { a: { classes: [{ uid: "OMNI", name: "Omnisphere", vendor: "Spectrasonics", sub: "Instrument|Synth" }, { uid: "GGGG", name: "Pro-Q 3", vendor: "FabFilter", sub: "Fx|EQ" }] } } }));
      writeFileSync(join(s.root, "appdata", "settings.json"), JSON.stringify({ hiddenFormats: [] }));
    };
    const env = { HOME: "{R}/home", TOGEDA_LIBRARIES: "{R}/libs", TOGEDA_APP_DATA: "{R}/appdata", TOGEDA_PATTERNS: "{R}/none" };
    // (library map asks a plug-in host for presets: the stand-in, since the Mac's real host can hang on the scan's made-up OMNI)
    const Lb = (args, o = {}) => S("library", ["library", ...args], { env: { ...env, TOGEDA_PLUGIN_HOST: join(HERE, "fake-host.sh") }, prep, ...o });
    // a taste profile with a vibe read (what `taste add` keeps): dark, warm, ambient
    const vprofile = (s) => { mkdirSync(join(s.root, "vtaste"), { recursive: true }); writeFileSync(join(s.root, "vtaste", "Vibes.json"), JSON.stringify({ name: "Vibes", made: "2026-11-01T00:00:00.000Z", songs: [{ file: "a.wav", title: "A", measures: {}, added: "x", via: "file", vibe: { words: { mood: ["Dark"], timbre: ["Warm"], genre: ["Ambient"] } } }] })); };
    const hostFx = HOST ? [
      S("library", ["fx", "{P}", "kick", "add", "Omnisphere"], { env, prep, write: true }),
      S("library", ["fx", "{P}", "kick", "patch", "Warm Glass"], { env, prep, write: true }),
      S("library", ["fx", "{P}", "kick", "patch", "Dark Choir", "--part", "2"], { env, prep, write: true }),
      S("library", ["fx", "{P}", "kick", "patch", "--like", "Vibes", "--list"], { env: { ...env, TOGEDA_TASTE_DIR: "{R}/vtaste" }, prep: (s) => { prep(s); vprofile(s); }, write: true }),
      S("library", ["fx", "{P}", "kick", "patch", "--like", "Vibes"], { env: { ...env, TOGEDA_TASTE_DIR: "{R}/vtaste" }, prep: (s) => { prep(s); vprofile(s); }, write: true }),
      S("library", ["fx", "{P}", "kick", "patch", "--like", "Nope"], { env: { ...env, TOGEDA_TASTE_DIR: "{R}/vtaste" }, prep, write: true }),
      S("library", ["fx", "{P}", "kick", "fxrack", "Big Room"], { env, prep, write: true }),
      S("library", ["fx", "{P}", "kick", "effect", "Ambience", "--to", "1"], { env, prep, write: true }),
      S("library", ["fx", "{P}", "kick", "omni"], { env, prep }),
      S("library", ["offer", "{P}", "kick/1", "--patch", "Pluck Bell", "--name", "Bell"], { env, prep, write: true }),
      S("library", ["offer", "{P}", "kick/1", "--patch", "Nonesuch"], { env, prep, write: true }),
    ] : [];
    return [
      Lb([]), Lb(["--json"]), Lb(["bogus"]),
      Lb(["map", "Omnisphere"]), Lb(["map", "Omnisphere", "--json"]), Lb(["map"]), Lb(["map", "Nonesuch"]),
      Lb(["search", "warm"]), Lb(["search", "dark", "--max", "1"]), Lb(["search", "bell", "--json"]), Lb(["search", "zzz"]), Lb(["search", "pad", "--plugin", "omni"]),
      Lb(["find", "Omnisphere"]), Lb(["find", "Omnisphere", "pad"]), Lb(["find", "Omnisphere", "--mood", "Dark"]), Lb(["find", "Omnisphere", "--category", "Drums", "--json"]), Lb(["find", "Omnisphere", "--kind", "rack"]), Lb(["find", "Nonesuch"]), Lb(["find", "Omnisphere", "--max", "2"]),
      Lb(["filters", "Omnisphere"]), Lb(["filters", "Omnisphere", "--filter", "mood"]), Lb(["filters", "Nonesuch"]),
      Lb(["sounds", "Omnisphere", "warm", "pad"]), Lb(["sounds", "Omnisphere", "punchy", "snare"]), Lb(["sounds", "Omnisphere", "kick", "--json"]), Lb(["sounds", "Omnisphere", "slow", "bright", "--max", "2"]),
      Lb(["fx-sounds", "Omnisphere", "long", "tail"]), Lb(["fx-sounds", "Omnisphere", "wide", "--json"]), Lb(["fx-sounds", "Omnisphere", "dark", "--max", "1"]),
      Lb(["export", "Omnisphere"]), Lb(["export", "Omnisphere", "--private", "--out", "{R}/out1"]),
      Lb(["export", "Omnisphere", "--private", "--with-tags", "--out", "{R}/out2"]),
      Lb(["import"]), Lb(["import", "{R}/out2/omnisphere-sound-map.jsonl.gz", "{R}/out2/omnisphere-fx-map.jsonl.gz"]), Lb(["import", "{R}/out2/omnisphere-sound-map.jsonl.gz", "--replace"]), Lb(["import", "{R}/nosuch.gz"]),
      Lb(["freesound", "--key", "abc123"]), Lb(["freesound"]),
      Lb(["fx-vibes", "Nonesuch"]), Lb(["sound-map", "Nonesuch"]),
      Lb(["forget", "Omnisphere"]), Lb(["forget", "Omnisphere"]), Lb([]),
      ...[["add", "Pro-Q 3"], ["patch", "Warm Glass"], ["fxrack", "Big Room"], ["effect", "Ambience"], ["omni"], ["omni", "units"], ["omni", "show"], ["patch"], ["patch", "--list"], ["add", "Omnisphere"], ["2", "patch", "x"]]
        .map((x) => x[0] === "2" ? S("library", ["fx", "{P}", "kick", ...x.slice(1)], { env, prep, write: true }) : S("library", ["fx", "{P}", "kick", ...x], { env, prep, write: true })),
      ...hostFx,
    ];
  })(),
  // plug-ins printed through the host (crates/cli/src/print.rs): both CLIs start the stand-in host (fake-host.mjs, or the real
  // one with TOGEDA_PARITY_HOST) and are handed the same chains and blocks (hdump compares what the host was asked), then
  // togeda-render gets the prints (rdump). Order and levels of the chains come from the stand-in's FAKE_RENDER_ORDER.
  ...(() => {
    const T = "Test:Bridge:Gain:1";
    const app = { TOGEDA_APP_DATA: "{R}/appdata" };
    const prep = (s) => {
      mkdirSync(join(s.root, "appdata"), { recursive: true });
      const j = JSON.parse(run("node", ["json", s.dir]).out), all = [...j.tracks, ...j.returns], at = (n) => all.findIndex((t) => t.name === n);
      const levels = all.map(() => 0); levels[at("kick")] = 1;
      s.vars.ORDER = JSON.stringify({ order: [at("snare"), at("Keys"), at("kick")], levels });
      s.vars.KEYS = String(at("Keys"));
    };
    const env = { ...(process.env.TOGEDA_PARITY_RENDER ? {} : { TOGEDA_RENDER: RENDER }), TOGEDA_PLUGIN_HOST: HOST ?? join(HERE, "fake-host.sh"), FAKE_RENDER_DUMP: "{R}/rdump", FAKE_HOST_DUMP: "{R}/hdump", FAKE_RENDER_ORDER: "{ORDER}", FAKE_RENDER_EVENTS: "{KEYS}", ...app };
    const rd = !process.env.TOGEDA_PARITY_RENDER, hd = !HOST;
    const B = (args, o = {}) => S("bounce", ["bounce", ...args], { env, prep, rdump: rd, hdump: hd, tree: true, ...o });
    const W = (cmd, args, o = {}) => S(cmd, [cmd, ...args], { write: true, env, prep, rdump: rd, hdump: hd, ...o });
    const fx = (args) => S("fx", ["fx", "{P}", ...args], { env: app, write: true, setup: true });
    return [
      fx(["kick", "add", T]), fx(["snare", "add", T]), fx(["Keys", "add", T]), fx(["main", "add", T]),
      B(["{P}"]), B(["{P}"]), B(["{P}", "--json"]), B(["{P}", "--tail", "1"]), B(["{P}", "{R}/out/p.wav", "--from", "2", "--to", "5"]),
      B(["{P}", "--track", "kick"]), B(["{P}", "--stems"]), B(["{P}", "{R}/pstems", "--stems", "--from", "1", "--to", "3", "--json"]), B(["{P}", "--dry"]), B(["{P}", "--app"], { hdump: false }), B(["{P}", "--app", "--track", "kick"], { hdump: false }), B(["{P}", "--app", "--dry"]), B(["{P}", "--app", "--from", "2"], { env: { ...env, TOGEDA_PACKAGED: "1" }, hdump: false }), // the Togeda app is driven through togeda-agent.mjs (fails the same on both without the app)
      B(["{P}", "--track", "Sub Bass"]),
      ...(() => {
        const P = (args, o = {}) => W("process", args, { env: { ...env, TOGEDA_PARITY_NOW: "1700000000", NODE_OPTIONS: `--require ${JSON.stringify(join(HERE, "freeze-date.cjs"))}` }, rdump: false, ...o });
        return [
          P(["{P}", "#{pad}", T]), P(["{P}", "#{pad}", T, "--param", "gain=0.25"]), P(["{P}", "#{snare}", "--like", "kick/1", "--json"]),
          P(["{P}", "#{kick1}", "#{kick2}", T]), P(["{P}", T]), P(["{P}", "#{pad}"]), P(["{P}", "#{keys}", T]), P(["{P}", "#{pad}", T, "--param", "x"]),
          P(["{P}", "#{pad}", "--like", "nosuch"]), P(["{P}", "#nosuch", T]),
          // a project with a picture: its first frame's timecode (less where it plays) sets the time stamp
          S("process", ["picture", "{A}/pic.mov", "--to", "{P}", "--attach"], { write: true, env: { TOGEDA_PICTURE: PICTURE }, prep: () => writeFileSync(join(audio, "pic.mov"), JSON.stringify({ w: 1920, h: 1080, fps: 29.97, dur: 12.5, tc: 107892, cuts: [3.5] })) }),
          P(["{P}", "#{pad}", T]), P(["{P}", "#{snare}", "--like", "kick/1"]),
        ];
      })(),
      // new --from a template with plug-ins on a return and on Main (their settings and bypass come along)
      S("setup", ["new", "{R}/Base"], { setup: true, env: app }), S("setup", ["return", "{R}/Base"], { setup: true, env: app }),
      S("setup", ["fx", "{R}/Base", "Return", "add", T], { setup: true, env: app }), S("setup", ["fx", "{R}/Base", "main", "add", T], { setup: true, env: app }),
      S("setup", ["fx", "{R}/Base", "main", "add", T], { setup: true, env: app }),
      S("new", ["new", "{R}/Tpl4", "--from", "{R}/Base"], { newDir: "Tpl4", env: app }), S("new", ["new", "{R}/Tpl5", "--from", "{R}/Base", "--sections", "--json"], { newDir: "Tpl5", env: app }),
      S("new", ["new", "{R}/Tpl6", "--from", "{P}"], { newDir: "Tpl6", env: app, gap: "tracks with plug-ins in a template (copyTracksFrom) are Node only" }),
      // analyze --at: the chain up to a plug-in and with it, through the host (a track on the first level, a bus fed by prints, Main)
      ...(() => {
        const AT = (args, o = {}) => S("analyze", ["analyze", "{P}", ...args], { env: { ...env, FAKE_ANALYZE: "1" }, prep, rdump: rd, hdump: hd, tree: true, ...o });
        return [
          AT([]), AT(["--json", "--from", "2", "--to", "4"]), S("spectrum", ["spectrum", "{P}"], { env: { ...env, FAKE_ANALYZE: "1" }, prep, rdump: rd, hdump: hd, tree: true }),
          AT(["--at", "snare/1"]), AT(["--at", "kick/1", "--json"]), AT(["--at", "Keys/Test Gain"]), AT(["--at", "main/1"]), AT(["--at", "kick/1", "--from", "2", "--to", "4"]),
          AT(["--at", "kick/2"]), AT(["--at", "nosuch/1"]), AT(["--at", "kick/1", "--from", "5", "--to", "2"]),
        ];
      })(),
      S("warm", ["warm", "{P}"], { env, prep, rdump: rd, hdump: hd }), S("warm", ["warm"]),
      W("commit", ["{P}", "kick"]), W("commit", ["{P}", "snare", "--json"]), W("commit", ["{P}", "Keys"]), W("commit", ["{P}", "kick"]),
      // a host that fails: the words are the same (what it was asked before it did depends on how fast each CLI opens its chains)
      ...["load", "chain", "few", "skip", "pair"].map((f, k) => B(["{P}", "--from", String(k + 1)], { env: { ...env, FAKE_HOST_FAIL: f }, hdump: false })),
    ];
  })(),
  // errors
  S("errors", ["info", "{P}/nosuch"]), S("errors", ["info", "{P}/nosuch", "--json"]), S("errors", ["frobnicate", "{P}"]), S("errors", ["info"]), S("errors", ["move", "{P}"]),
  // patterns (crates/cli/src/ops_hear.rs): the lean set here, the drummers' sets not fetched; clean last
  S("patterns", ["patterns", "sources"]),
  S("patterns", ["patterns"]), S("patterns", ["patterns", "funk"]), S("patterns", ["patterns", "search", "fill", "--fill"]),
  S("patterns", ["patterns", "funk", "--json"]), S("patterns", ["patterns", "--kind", "drums", "--bpm", "100", "--max", "1"]),
  S("patterns", ["patterns", "--source", "lean", "--all", "--max", "x"]), S("patterns", ["patterns", "nosuchword"]),
  S("patterns", ["patterns", "--max", "-1"]), S("patterns", ["patterns", "--json", "--max", "0"]),
  S("patterns", ["patterns", "fill"]), S("patterns", ["patterns", "fill", "saved"]), S("patterns", ["patterns", "fill", "nosuch"]),
  S("patterns", ["patterns", "clean"]), S("patterns", ["patterns", "clean", "saved"]), S("patterns", ["patterns", "clean", "groove-midi"]),
  S("patterns", ["patterns", "repeats"]),
  // The sets after a download (made up here: Groove MIDI's index and take files), then repeats and lean (patterns_fetch.rs)
  ...(() => {
    const GMD = "Groove MIDI Dataset, Gillick, Roberts, Engel, Eck and Bamman (Google Magenta), CC BY 4.0, https://magenta.tensorflow.org/datasets/groove";
    const smf = (notes) => {
      const ev = [];
      for (const [p, b, l, v] of notes) { ev.push([Math.round(b * 480), 1, p, v]); ev.push([Math.round((b + l) * 480), 0, p, 0]); }
      ev.sort((x, y) => x[0] - y[0] || x[1] - y[1]);
      const body = []; let at = 0;
      const vlq = (n) => { const o = [n & 127]; while ((n >>= 7)) o.unshift((n & 127) | 128); return o; };
      for (const [tk, on, p, v] of ev) { body.push(...vlq(tk - at), on ? 0x90 : 0x80, p, v); at = tk; }
      body.push(0, 0xff, 0x2f, 0);
      const head = Buffer.from([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0]);
      const trk = Buffer.alloc(8); trk.write("MTrk", 0); trk.writeUInt32BE(body.length, 4);
      return Buffer.concat([head, trk, Buffer.from(body)]);
    };
    const bar = (b, extra = false) => [[36, b * 4, 0.2, 100], [38, b * 4 + 1, 0.2, 90], [36, b * 4 + 2, 0.2, 100], [38, b * 4 + 3, 0.2, 90], ...(extra ? [[36, b * 4 + 3.5, 0.2, 80]] : []), ...[0, 0.5, 1, 1.5, 2, 2.5, 3, 3.5].map((x) => [42, b * 4 + x, 0.1, 70]), [42, b * 4 + 0.25, 0.1, 20]];
    const takes = {
      "a.mid": smf([0, 1, 2].flatMap((b) => bar(b)).concat(bar(3, true))), "b.mid": smf([0, 1, 2].flatMap((b) => bar(b)).concat(bar(3, true))),
      "c.mid": smf([[38, 0, 0.1, 100], [38, 0.5, 0.1, 100], [38, 1, 0.1, 100], [38, 1.25, 0.1, 100], [45, 2, 0.1, 100], [41, 3, 0.1, 100]]),
      "d.mid": smf([0, 1, 2, 3].flatMap((b) => [0, 1, 2, 3].map((x) => [59, b * 4 + x, 0.2, 80]))), "e.mid": Buffer.from("not a midi file"),
    };
    const take = (dir, name, file, o) => ({ name, source: "groove-midi", kind: "drums", style: o.style, bpm: o.bpm, bars: o.bars, fill: !!o.fill, tags: [o.style, o.fill ? "fill" : "beat", o.drummer], file: file === null ? join(dir, "groove-midi", "groove", "gone.mid") : join(dir, "groove-midi", "groove", file), credit: GMD, drummer: o.drummer });
    const prep = () => {
      for (const who of ["node", "rust"]) {
        const dir = join(work, `${who}-patterns`);
        mkdirSync(join(dir, "groove-midi", "groove"), { recursive: true });
        for (const [f, b] of Object.entries(takes)) writeFileSync(join(dir, "groove-midi", "groove", f), b);
        writeFileSync(join(dir, "groove-midi.json"), JSON.stringify([take(dir, "gmd-d1-a", "a.mid", { style: "funk", bpm: 100, bars: 4, drummer: "d1" }), take(dir, "gmd-d2-b", "b.mid", { style: "funk", bpm: 100, bars: 4, drummer: "d2" }),
          take(dir, "gmd-d1-c", "c.mid", { style: "funk", bpm: 100, bars: 1, fill: true, drummer: "d1" }), take(dir, "gmd-d3-d", "d.mid", { style: "jazz", bpm: 120, bars: 4, drummer: "d3" }),
          take(dir, "gmd-d3-e", "e.mid", { style: "jazz", bpm: 120, bars: 1, drummer: "d3" }), take(dir, "gmd-d3-f", null, { style: "jazz", bpm: 120, bars: 1, drummer: "d3" })]));
      }
    };
    return [
      S("patterns", ["patterns", "sources"], { prep, files: ["groove-midi.json"] }), S("patterns", ["patterns", "repeats"], { files: ["groove-midi.json"] }), S("patterns", ["patterns", "repeats"], { files: ["groove-midi.json"] }),
      S("patterns", ["patterns", "--source", "groove-midi", "--bpm", "100"]), S("patterns", ["patterns", "--all", "--source", "groove-midi", "jazz"]),
      S("patterns", ["patterns", "fill", "lean"], { files: ["lean.json"] }), S("patterns", ["patterns", "sources"]), S("patterns", ["patterns", "--source", "lean"]),
      S("patterns", ["patterns", "clean", "groove-midi"]), S("patterns", ["patterns", "fill", "lean"]),
    ];
  })(),
  S("patterns", ["patterns", "clean", "lean"]), S("patterns", ["patterns", "clean", "lean"]), S("patterns", ["patterns", "sources"]), S("patterns", ["patterns"]),

  // (last: these cut the fixture's kick clips, which the fade and tempo steps above read)
  // hits, strip and quantize-audio (crates/cli/src/ops_audio.rs): the hits come from togeda-render `onsets` (RENDER: the
  // stand-in, or a real one), the levels from the files; both CLIs get the same tool.
  ...(() => {
    const R = { TOGEDA_RENDER: RENDER };
    return [
      S("hits", ["hits", "{P}", "kick"], { env: R }), S("hits", ["hits", "{P}", "kick", "snare", "--sensitivity", "90"], { env: R }),
      S("hits", ["hits", "{P}", "#{kick1}", "--from", "1", "--to", "1.3"], { env: R }), S("hits", ["hits", "{P}", "kick", "snare", "--lead", "kick", "--sensitivity", "0"], { env: R }),
      S("hits", ["hits", "{P}", "kick", "snare", "--lead", "bass"], { env: R }),
      S("hits", ["hits", "{P}"], { env: R }), S("hits", ["hits", "{P}", "#{keys}"], { env: R }), S("hits", ["hits", "{P}", "nosuch"], { env: R }),
      S("hits", ["hits", "{P}", "kick", "--sensitivity", "x"], { env: R }), S("hits", ["hits", "{P}", "kick", "--json"], { env: R }),
      S("strip", ["strip", "{P}", "gap", "--dry-run"], { write: true }),
      S("strip", ["strip", "{P}", "gap"], { write: true }), S("strip", ["strip", "{P}", "pad", "--db", "-20"], { write: true }),
      S("strip", ["strip", "{P}", "pad", "--db", "-12", "--separate"], { write: true }),
      S("strip", ["strip", "{P}", "#{snare}", "--db", "-12", "--pre", "0", "--post", "0", "--min", "10", "--from", "2.2", "--to", "2.3"], { write: true }),
      S("strip", ["strip", "{P}"], { write: true }), S("strip", ["strip", "{P}", "#{keys}"], { write: true }), S("strip", ["strip", "{P}", "kick", "--db", "x"], { write: true }),
      S("strip", ["strip", "{P}", "nosuch"], { write: true }),
      S("quantize-audio", ["quantize-audio", "{P}", "kick"], { env: R, write: true }),
      S("quantize-audio", ["quantize-audio", "{P}", "bass", "--warp", "--grid", "1/8"], { env: R, write: true }),
      S("quantize-audio", ["quantize-audio", "{P}", "kick", "snare", "--lead", "kick", "--grid", "1/16t", "--strength", "60", "--swing", "30", "--sensitivity", "80", "--no-fill", "--xfade", "2"], { env: R, write: true }),
      S("quantize-audio", ["quantize-audio", "{P}", "pad", "--add", "4.3,4.4", "--remove", "4.2", "--from", "4.2", "--to", "6"], { env: R, write: true }),
      S("quantize-audio", ["quantize-audio", "{P}"], { env: R, write: true }), S("quantize-audio", ["quantize-audio", "{P}", "Keys"], { env: R, write: true }),
      S("quantize-audio", ["quantize-audio", "{P}", "kick", "--grid", "nope"], { env: R, write: true }), S("quantize-audio", ["quantize-audio", "{P}", "kick", "--from", "5", "--to", "2"], { env: R, write: true }),
      S("quantize-audio", ["quantize-audio", "{P}", "kick", "--lead", "snare"], { env: R, write: true }), S("quantize-audio", ["quantize-audio", "{P}", "nosuch"], { env: R, write: true }),
      // crossfades across the cuts hits made (sliced clips)
      S("fade", ["fade", "{P}", "kick", "--xf", "20"], { env: R, write: true, dump: [["{P}"]] }), S("fade", ["fade", "{P}", "snare", "--xf", "8", "--place", "center", "--link", "eqp"], { env: R, write: true, dump: [["{P}"]] }),
      S("fade", ["fade", "{P}", "pad", "bass", "--xf", "25", "--place", "after"], { env: R, write: true, dump: [["{P}"]] }), S("fade", ["fade", "{P}", "kick", "--xf", "5", "--in", "0.02", "--out", "0.02"], { env: R, write: true, dump: [["{P}"]] }),
    ];
  })(),
  // loop (crates/cli/src/ops_loop.rs, loops.rs): music and onsets from RENDER, the loops found and made here
  ...(() => {
    const R = { TOGEDA_RENDER: RENDER, FAKE_MUSIC: "loop", FAKE_DECODE: "measure" };
    return [
      S("loop", ["loop", "{P}", "#{bass}"], { env: R, write: true }), S("loop", ["loop", "{P}", "#{bass}", "--json"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#{bass}", "--bars", "1,2", "--max", "3"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#{bass}", "--pick", "1"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#{bass}", "--pick", "2", "--times", "2", "--track", "new", "--xf", "5"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#{bass}", "--pick", "1", "--wrap", "--mode", "beats", "--at", "10"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#{bass}", "--pick", "1", "--no-warp", "--to", "20", "--xf", "0"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#{bass}", "--pick", "99"], { env: R, write: true }), S("loop", ["loop", "{P}", "#{bass}", "--pick", "1", "--mode", "nope"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#{keys}"], { env: R, write: true }), S("loop", ["loop", "{P}", "#{pad}"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#nosuch"], { env: R, write: true }), S("loop", ["loop", "{P}", "#{bass}", "--bars", "0"], { env: R, write: true }),
      S("loop", ["loop", "{P}", "#{bass}", "--beats", "1"], { env: R, write: true }), S("loop", ["loop", "{P}"], { env: R, write: true }),
      S("loop", ["loop", "{A}/bass.wav"], { env: R }), S("loop", ["loop", "{A}/bass.wav", "--json"], { env: R }), S("loop", ["loop", "{A}/bass.wav", "--bars", "2", "--max", "1"], { env: R }),
      S("loop", ["loop", "{A}/kick.wav"], { env: R }), S("loop", ["loop", "{A}/nosuch.wav"], { env: R }),
      S("loop", ["loop", "--in", "{A}", "--save", "{R}/loops"], { env: R, tree: true }),
      S("loop", ["loop", "--in", "{A}", "--save", "{R}/loops", "--json"], { env: R, tree: true }),
      S("loop", ["loop", "--in", "{R}/nosuch", "--save", "{R}/loops"], { env: R }),
      S("loop", ["loop", "{A}/bass.wav", "--import", "{P}"], { env: R, write: true }),
      S("loop", ["loop", "{A}/bass.wav", "--import", "{P}", "--pick", "1", "--times", "2"], { env: R, write: true }),
    ];
  })(),
  // spectrum (crates/cli/src/ops_spectrum.rs, spectrum.rs): the DSP of spectrum.ts and hearing.ts on a file
  ...(() => {
    const T = { TOGEDA_RENDER: RENDER, FAKE_MUSIC: "loop", FAKE_DECODE: "measure", TOGEDA_TASTE_DIR: "{R}/taste" };
    const prof = (name, songs) => (s) => { mkdirSync(join(s.root, "taste"), { recursive: true }); writeFileSync(join(s.root, "taste", `${name}.json`), JSON.stringify({ name, made: "x", songs: songs.map((f) => ({ file: join(audio, f), title: f, measures: {}, added: "x", via: "file" })) })); };
    const prep = (s) => { prof("Mine", ["kick.wav"])(s); prof("Gone", ["nosuch.wav"])(s); };
    return [
      S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich.wav"], { env: T }), S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich.wav", "--json"], { env: T }),
      S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich2.wav"], { env: T }), S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich2.wav", "--json"], { env: T }),
      S("spectrum", ["spectrum", "{P}", "--file", "{A}/kick.wav"], { env: T }), S("spectrum", ["spectrum", "{P}", "--file", "{A}/bass.wav", "--json"], { env: T }),
      S("spectrum", ["spectrum", "{P}", "--file", "{A}/gap.wav"], { env: T }), S("spectrum", ["spectrum", "{P}", "--file", "{A}/pad.wav", "--json"], { env: T }),
      S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich.wav", "--like", "Mine"], { env: T, prep }), S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich2.wav", "--like", "Mine", "--json"], { env: T }),
      S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich.wav", "--like", "Nope"], { env: T }), S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich.wav", "--like", "Gone"], { env: T }),
      S("spectrum", ["spectrum", "{P}", "--file", "{A}/rich.wav", "--like"], { env: T }),
      S("spectrum", ["spectrum", "{P}", "--file", "{A}/nosuch.wav"], { env: T }), S("spectrum", ["spectrum", "{P}", "--file", "{A}/words.txt"], { env: T }),
    ];
  })(),
  // level, masking, analyze, compare, match, ab (crates/cli/src/ops_measure.rs): what comes before they hear the project
  ...(() => {
    const R = { TOGEDA_RENDER: RENDER };
    return [
      S("analyze", ["analyze", "{P}", "--from", "5", "--to", "2"], { env: R }), S("analyze", ["analyze", "{P}", "--from", "x"], { env: R }),
      S("analyze", ["analyze", "{P}", "--to", "nope"], { env: R }), S("analyze", ["analyze", "{P}", "--at", "Kick"], { env: R }),
      S("analyze", ["analyze", "{P}", "--at", "Kick/1", "--vs"], { env: R }), S("analyze", ["analyze", "{P}", "--vs", "nosuch.togeda"], { env: R }),
      S("analyze", ["analyze", "{P}", "--vs", "10x"], { env: R }), S("analyze", ["analyze", "{P}", "--vs", "2025-13-01", "--from", "9", "--to", "3"], { env: R }),
      S("compare", ["compare", "{P}", "--from", "5", "--to", "2"], { env: R }), S("compare", ["compare", "{P}", "{A}/kick.wav", "--from", "x"], { env: R }),
      S("match", ["match", "{P}"], { env: R, write: true }),
      S("ab", ["ab", "{P}"], { env: R }), S("ab", ["ab", "{P}", "{A}/nosuch.wav"], { env: R }),
    ];
  })(),
  // A run asked from a comment (TOGEDA_GUARD = the asked project, TOGEDA_ASK = the person's words; guard.ts): it keeps to
  // that project. Another project in the projects folder (TOGEDA_SONGS) can be read but not saved.
  ...(() => {
    const g = { TOGEDA_GUARD: "{P}", TOGEDA_ASK: "make the kick louder", TOGEDA_SONGS: "{R}/songs", HOME: "{R}/home" };
    const ask = (words) => ({ ...g, TOGEDA_ASK: words });
    const G = (args, o = {}) => S("guard", args, { env: g, ...o });
    return [
      S("setup", ["new", "{R}/songs/Other"], { setup: true }), S("setup", ["track", "{R}/songs/Other", "Bass"], { setup: true }),
      G(["info", "{P}"]), G(["info", "{R}/songs/Other"]), G(["info", "{R}/elsewhere/Proj"]), G(["info", "--json", "{R}/elsewhere/Proj"]), G(["json", "/etc/hosts"]),
      G(["mix", "{R}/songs/Other", "Bass", "--volume", "-3"], { write: true }), G(["mix", "{R}/songs/Other", "Bass", "--volume", "-3", "--json"], { write: true }),
      G(["mix", "{P}", "kick", "--volume", "-3"], { write: true }), G(["batch", "{P}", "--lines", "mix {P} kick --volume -4"], { write: true }),
      G(["batch", "{P}", "--lines", "mix {R}/songs/Other Bass --volume -4\nmix {P} kick --volume -5"], { write: true }),
      G(["batch", "{P}", "--lines", "new {R}/z"], { write: true }), G(["batch", "{P}", "--lines", "info {R}/elsewhere/Proj"], { write: true }),
      G(["comments", "{P}"]), G(["comments", "{P}", "--all", "--json"]), G(["comments", "{P}", "--csv", "{R}/outside.csv"]), G(["comments", "{P}", "--mid", "{R}/elsewhere/c.mid"]),
      G(["new", "{R}/songs/Fresh"]), G(["serve", "--port", "1"]), G(["tui", "{P}"]),
      G(["library", "forget", "Pro-Q 3"]), G(["taste", "remove", "x"]), G(["patterns", "clean", "lean"]), G(["groove", "{P}", "remove", "x"]),
      G(["library", "freesound", "--key", "abc"]), G(["library", "freesound", "cats"]),
      G(["music", "https://evil.example/a.wav"]), G(["import", "{P}", "https://evil.example/a.wav"]),
      G(["music", "https://ok.example/a.wav"], { env: ask("take https://ok.example/a.wav, please") }),
      G(["export", "{P}", "{R}/elsewhere/out.wav"]), G(["bounce", "{P}", "{R}/elsewhere/out.wav", "--dry"]),
      G(["reply", "{P}", "x", "see {R}/elsewhere/Proj and https://evil.example"]), G(["help", "info"]),
    ];
  })(),

  // export --dawproject (crates/cli/src/dawproject.rs): the zip's entries (names, order, bytes) must match; its time stamps differ.
  ...(() => {
    const R = { TOGEDA_RENDER: RENDER };
    const D = (args, o = {}) => S("export", ["export", "{P}", ...args.filter((x) => x !== "--json"), "--dawproject", ...args.filter((x) => x === "--json")], { env: R, ...o });
    const set = (a) => S("setup", a, { setup: true });
    return [
      D(["{R}/plain.dawproject"], { zip: "plain.dawproject" }),
      set(["send", "{P}", "kick", "A", "-6"]), set(["send", "{P}", "snare", "B", "-12", "--pre"]), set(["group", "{P}", "Drums", "kick,snare"]),
      set(["warp", "{P}", "#{pad}", "on", "--bpm", "100"]), set(["auto", "{P}", "pad", "vol", "1=0", "3=-9", "6=-60"]), set(["auto", "{P}", "snare", "pan", "2=-1", "4=1"]),
      set(["mix", "{P}", "pad", "--volume", "-7.3", "--pan", "0.37"]), set(["gain", "{P}", "#{pad}", "-3.7"]),
      D(["{R}/rich.dawproject"], { zip: "rich.dawproject" }), D(["{R}/rich-json.dawproject", "--json"], { zip: "rich-json.dawproject" }),
      D([]), D([], { tree: true }), D(["{R}/nosuchdir/x.dawproject"]), D(["{R}"]),
      S("export", ["export", "{P}"]), S("export", ["export", "{P}", "--nope"]),
    ];
  })(),
  // kit and tidy's kit (crates/cli/src/ops_kit.rs): slicing audio into an AUSampler kit (hits from the stand-in's `onsets`),
  // and kits combined from MIDI tracks of one-shots (printed through the stand-in host and render).
  ...(() => {
    const app = { TOGEDA_APP_DATA: "{R}/appdata" };
    const scan = (s) => {
      mkdirSync(join(s.root, "appdata"), { recursive: true });
      writeFileSync(join(s.root, "appdata", "vst3-cache.json"), JSON.stringify({ bundles: { a: { classes: [{ uid: "CCCC", name: "Dark Synth", vendor: "Acme", sub: "Instrument|Synth" }] } } }));
      writeFileSync(join(s.root, "appdata", "settings.json"), JSON.stringify({ hiddenFormats: [] }));
    };
    const prep = (s) => {
      scan(s);
      const j = JSON.parse(run("node", ["json", s.dir]).out), all = [...j.tracks, ...j.returns];
      s.vars.ORDER = JSON.stringify({ order: all.map((t, i) => [t, i]).filter(([t]) => /^(UI|Whoosh|Zip)/.test(t.name)).map(([, i]) => i), levels: all.map(() => 0) });
    };
    const R = { ...(process.env.TOGEDA_PARITY_RENDER ? {} : { TOGEDA_RENDER: RENDER }), ...app };
    const rd = !process.env.TOGEDA_PARITY_RENDER;
    const P = { ...R, TOGEDA_PLUGIN_HOST: HOST ?? join(HERE, "fake-host.sh"), FAKE_RENDER_ORDER: "{ORDER}", FAKE_RENDER_DUMP: "{R}/rdump" };
    const K = (args, o = {}) => S("kit", ["kit", "{P}", ...args], { env: R, write: true, ...o });
    const KP = (args, o = {}) => S("kit", ["kit", "{P}", ...args], { env: P, write: true, prep, rdump: rd, ...o });
    const su = (...args) => S("setup", args, { setup: true, env: app, prep: scan });
    const notes = JSON.stringify([{ pitch: "C3", at: 0, length: 0.5 }, { pitch: "C3", at: 1, length: 0.5 }, { pitch: "D3", at: 2.5, length: 0.5 }]);
    const names = ["UI Tap", "UI Row", "Whoosh A", "Whoosh B", "Whoosh C", "Zip 1"];
    return [
      K(["#{kick1}"]), K(["kick", "--hits", "--no-check"]), K(["snare", "--hits", "--alike", "1", "--name", "Snare Hits"]),
      K(["Sub Bass", "--every", "1/4", "--from", "1", "--to", "3"]), K(["pad", "--at", "4.3,4.4", "--no-check"]), K(["#{bass}", "--hits", "--json"]),
      K([]), K(["#{keys}"]), K(["kick", "--alike", "2"]), K(["kick", "--hits", "--alike", "x"]), K(["nosuch"]), K(["gap", "--every", "nope"]),
      ...names.flatMap((n) => [su("midi-track", "{P}", n), su("midi", "{P}", n, "--at", "2", "--bars", "2", "--notes", notes), su("fx", "{P}", n, "add", "Dark Synth")]),
      KP(["--tracks", "UI Tap,UI Row", "--name", "UI Kit"]), KP(["UI Kit"]), KP(["ui kit", "--pad", "Tap=-3,Row=+2"]), KP(["UI Kit", "--mute", "Tap"]),
      KP(["UI Kit", "--solo", "Row,Tap"]), KP(["UI Kit", "--unmute", "Tap", "--unsolo", "Row"]), KP(["UI Kit", "--mute", "Nope"]), KP(["UI Kit", "--pad", "x"]),
      KP(["UI Kit", "--pad", "Tap=999"]), KP(["UI Kit", "--update"]), KP(["--tracks", "Zip 1"]), KP(["--tracks", "kick"]), KP(["--tracks", "nosuch"]), KP(["--tracks", "UI Tap"]),
      KP(["Zip Kit", "--update"]), KP(["Keys", "--update"]),
      S("tidy", ["tidy", "{P}", "--dry"], { env: P, prep, write: true }), S("tidy", ["tidy", "{P}"], { env: P, prep, write: true }),
      S("tidy", ["tidy", "{P}", "--json"], { env: P, prep, write: true }),
    ];
  })(),
];

// ---------- running ----------
const results = [];
function compare(step, a, b, dirs, label) {
  const fails = [];
  if ((a.code === 0) !== (b.code === 0)) fails.push(`exit ${a.code} vs ${b.code}`);
  else if (a.code !== b.code) fails.push(`exit code ${a.code} vs ${b.code}`);
  let [na, nb] = [norm(a.out, dirs[0]), norm(b.out, dirs[1])];
  // `history` shows 50 lines, and Node's own 50 hold the unnamed commit `midi --loop` leaves (dropped by norm): compare what both show.
  if (step.cmd === "history" && step.args.includes("--all")) { const [la, lb] = [na.trimEnd().split("\n"), nb.trimEnd().split("\n")], k = Math.min(la.length, lb.length); na = la.slice(0, k).join("\n"); nb = lb.slice(0, k).join("\n"); }
  // anyKeyOrder: a map read back from Loro lists its keys in the order the Loro binding gives them, which differs
  // between the JS and Rust bindings; agents read the JSON, so only the keys and values must match.
  if (step.anyKeyOrder && na !== nb) { const canon = (t) => { try { const sort = (v) => Array.isArray(v) ? v.map(sort) : v && typeof v === "object" ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sort(v[k])])) : v; return JSON.stringify(sort(JSON.parse(t))); } catch { return t; } }; [na, nb] = [canon(na), canon(nb)]; }
  if (na !== nb) fails.push(`stdout differs:\n--- node\n${na}\n--- rust\n${nb}`);
  if (a.code !== 0 && !step.args.includes("--json")) {
    // (the Node model warns once a run about a clip a collaborator wrote a value the page can't use; its locked-bars check reads every clip)
    const [ea, eb] = [norm(a.err.split("\n").filter((l) => !l.startsWith("Project: skipped ")).join("\n").trim(), dirs[0]), norm(b.err.trim(), dirs[1])];
    if (ea !== eb) fails.push(`stderr differs:\n--- node\n${ea}\n--- rust\n${eb}`);
  }
  return fails;
}
const lockFiles = (d) => readdirSync(d).filter((n) => n.endsWith(".lock") || n.endsWith(".part"));
const backups = (d) => { const p = join(d, "Backups", "Agents"); return existsSync(p) ? readdirSync(p).length : 0; };

function side(name) {
  const base = join(work, name);
  mkdirSync(base);
  cpSync(join(work, "fixture", "Fixture"), join(base, "Fixture"), { recursive: true });
  return { name, dir: join(base, "Fixture"), vars: { ...FIX }, root: base };
}
const A = side("node"), B = side("rust");
const dirsOf = (s) => [s.dir, s.root, audio];
// A stand-in Togeda window on a project folder (fakewindow.mjs), up once its heartbeat is there.
function startWindow(dir, mode) {
  const h = spawn(process.execPath, [join(HERE, "fakewindow.mjs"), dir, mode], { stdio: "ignore" });
  const wait = new Int32Array(new SharedArrayBuffer(4));
  for (let k = 0; k < 100 && !existsSync(join(dir, ".togeda-window")); k++) Atomics.wait(wait, 0, 0, 30);
  return h;
}

function expand(args, s) { return args.map((x) => x.replace(/\{P\}/g, s.dir).replace(/\{R\}/g, s.root).replace(/\{A\}/g, audio).replace(/\{PID\}/g, fixJson.project).replace(/\{(\w+)\}/g, (m, k) => s.vars[k] ?? m)); }

const stopAt = argv.includes("--stop") ? Number(argv[argv.indexOf("--stop") + 1]) : null; // the last step to run (with --keep, to look at what it left)
for (const [i, step] of script.entries()) {
  if (stopAt !== null && i > stopAt) break;
  if (step.setup) {
    for (const s of [A, B]) {
      if (step.prep) step.prep(s);
      run("node", expand(step.args, s), Object.fromEntries(Object.entries(step.env ?? {}).map(([k, v]) => [k, expand([v], s)[0]])));
    }
    continue;
  } // setup: the Node CLI on both copies, not compared
  if (upto && step.cmd === upto) uptoSeen = true; else if (upto && uptoSeen) break;
  if (only && step.cmd !== only) continue;
  const fails = [];
  const [pa, pb] = [expand(step.args, A), expand(step.args, B)];
  let ra, rb;
  const envOf = (s) => Object.fromEntries(Object.entries(step.env ?? {}).map(([k, v]) => [k, expand([v], s)[0]]));
  if (step.prep) { step.prep(A); step.prep(B); }
  if (step.rdump) { rmSync(join(A.root, "rdump"), { recursive: true, force: true }); rmSync(join(B.root, "rdump"), { recursive: true, force: true }); }
  if (step.hdump) { rmSync(join(A.root, "hdump"), { recursive: true, force: true }); rmSync(join(B.root, "hdump"), { recursive: true, force: true }); }
  const helpers = step.window ? [A, B].map((s) => startWindow(s.dir, step.window)) : [];
  const x = (s) => ({ ...(step.window ? { TOGEDA_NO_WINDOW: "" } : {}), ...envOf(s) });
  if (!step.rustOnly) { ra = run("node", pa, x(A)); rb = run("rust", pb, x(B)); }
  for (const h of helpers) h.kill("SIGTERM");
  if (step.rustOnly) {
    // No Node command to compare with: the Rust one runs on a throwaway copy of its project, must work and change it,
    // and the Node reader must read the result.
    const tmp = join(work, "rustonly"); rmSync(tmp, { recursive: true, force: true }); cpSync(B.dir, join(tmp, "Fixture"), { recursive: true });
    const r = run("rust", pb.map((x) => x.split(B.dir).join(join(tmp, "Fixture"))));
    if (r.code) fails.push(`rust failed: ${r.err}${r.out}`);
    else {
      const was = run("node", ["json", B.dir]).out, now = run("node", ["json", join(tmp, "Fixture")]);
      if (now.code || now.out === was) fails.push("the Node reader doesn't read the change");
      if (verbose) console.log(r.out);
    }
  } else {
    if (step.subset) {
      // The full help: every line the Rust CLI lists is one the Node CLI lists (the rest is not ported).
      const node = new Set(ra.out.split("\n")), missing = rb.out.split("\n").filter((l) => l && !node.has(l) && !l.startsWith("togeda color "));
      if (missing.length) fails.push(`lines the Node help doesn't have:\n${missing.join("\n")}`);
    } else fails.push(...compare(step, ra, rb, [dirsOf(A), dirsOf(B)]));
    if (step.zip) {
      // A stored zip's entries: names, order and bytes (the time stamps differ).
      const entries = (f) => { const b = readFileSync(f); const out = []; let at = 0; while (b.readUInt32LE(at) === 0x04034b50) { const size = b.readUInt32LE(at + 18), nl = b.readUInt16LE(at + 26), el = b.readUInt16LE(at + 28); /* a plug-in's state file is named by its slot's random key (each side made its own): masked in names and in the XML */ const nm = b.subarray(at + 30, at + 30 + nl).toString(), data = b.subarray(at + 30 + nl + el, at + 30 + nl + el + size); out.push([nm.replace(/ [0-9a-f]{16}(\.[\w-]+)$/, " <KEY>$1"), createHash("sha256").update(nm.endsWith(".xml") ? Buffer.from(data.toString("latin1").replace(/(plugins\/[^"<]*?) [0-9a-f]{16}\./g, "$1 <KEY>."), "latin1") : data).digest("hex")]); at += 30 + nl + el + size; } return out.map((e) => e.join(" ")).join("\n"); };
      const [fa, fb] = [join(A.root, step.zip), join(B.root, step.zip)];
      if (!existsSync(fa) || !existsSync(fb)) fails.push(`zip ${step.zip}: ${existsSync(fa)} / ${existsSync(fb)}`); else { const [ea, eb] = [entries(fa), entries(fb)]; if (ea !== eb) fails.push(`zip entries differ:\n${firstDiff(ea, eb)}`); }
    }

    if (step.cmp) { const [fa, fb] = [join(A.root, step.cmp), join(B.root, step.cmp)]; if (existsSync(fa) !== existsSync(fb)) fails.push(`file ${step.cmp}: ${existsSync(fa)} / ${existsSync(fb)}`); else if (existsSync(fa) && readFileSync(fa, "latin1").replace(/"at": "\d{4}-[^"]*"/g, "\"at\": <T>") !== readFileSync(fb, "latin1").replace(/"at": "\d{4}-[^"]*"/g, "\"at\": <T>")) fails.push(`file ${step.cmp} differs`); }
    for (const [k, re] of Object.entries(step.cap ?? {})) { const ma = re.exec(ra.out), mb = re.exec(rb.out); if (ma) A.vars[k] = ma[1]; if (mb) B.vars[k] = mb[1]; }
  }
  if (step.newDir && ra.code === 0 && rb.code === 0) {
    const reads = [["node", A], ["node", B], ["rust", A], ["rust", B]].map(([who, s]) => norm(run(who, ["json", join(s.root, step.newDir)]).out, dirsOf(s)));
    if (new Set(reads).size !== 1) fails.push(`new project differs: ${firstDiff(reads[0], reads.find((r) => r !== reads[0]))}`);
    for (const sub of ["Audio Files", "Bounced Files", "Backups"]) if (!existsSync(join(A.root, step.newDir, sub)) || !existsSync(join(B.root, step.newDir, sub))) fails.push(`no ${sub} folder`);
    const hist = [A, B].map((s) => norm(run("node", ["history", join(s.root, step.newDir)]).out, dirsOf(s)));
    if (hist[0] !== hist[1]) fails.push(`history differs:\n${hist[0]}\n${hist[1]}`);
  }
  if (!step.rustOnly && (step.write || step.dry || i > 0) && (step.write || step.cmd === "new") && !step.newDir && step.cmd !== "new") {
    // The project after the step, read by both readers from both files.
    const reads = [["node", A], ["node", B], ["rust", A], ["rust", B]].map(([who, s]) => norm(run(who, ["json", s.dir]).out, dirsOf(s)));
    if (new Set(reads).size !== 1) {
      const names = ["node reads node's file", "node reads rust's file", "rust reads node's file", "rust reads rust's file"];
      const odd = reads.findIndex((r) => r !== reads[0]);
      fails.push(`project differs (${names[0]} vs ${names[odd]})`);
      if (verbose) fails.push(firstDiff(reads[0], reads[odd]));
    } else fails.push(...[]);
    {
      const dumps = [A, B].map((s) => canonDump(run("rust", ["__dump", s.dir]).out));
      if (dumps[0] !== dumps[1]) fails.push(`documents differ (Loro values):\n${firstDiff(dumps[0], dumps[1])}`);
    }
    const [da, db] = [A, B].map((s) => norm(run("node", ["diff", s.dir, "--runs", "1"]).out, dirsOf(s)));
    if (da !== db && !step.dry) fails.push(`diff --runs 1 differs:\n--- node\n${da}\n--- rust\n${db}`);
    if (lockFiles(A.dir).length || lockFiles(B.dir).length) fails.push(`lock or part files left: ${lockFiles(A.dir)} / ${lockFiles(B.dir)}`);
    if (backups(A.dir) !== backups(B.dir)) fails.push(`Backups/Agents: ${backups(A.dir)} vs ${backups(B.dir)}`);
  }
  if (step.files) {
    // Index files the step wrote (their paths name each side's own folder): the same bytes on both sides.
    for (const f of step.files) {
      const read = (who) => { const p = join(work, `${who}-patterns`, f); return existsSync(p) ? readFileSync(p, "utf8").split(`${who}-patterns`).join("<PAT>") : "(none)"; };
      const [pn, pr] = [read("node"), read("rust")];
      if (pn !== pr) fails.push(`${f} differs:\n${firstDiff(pn, pr)}`);
    }
  }
  if (step.cmd === "groove") {
    // Saved parts: the same files with the same bytes on both sides.
    const read = (who) => { const d = join(work, `${who}-patterns`, "saved"); return existsSync(d) ? readdirSync(d).sort().map((f) => `${f}\n${readFileSync(join(d, f), "utf8")}`).join("\n") : ""; };
    const [pn, pr] = [read("node"), read("rust")];
    if (pn !== pr) fails.push(`saved parts differ:\n${firstDiff(pn, pr)}`);
  }
  // Extra reads after a step (each CLI on each side's files, so one reads the other's), the Loro documents of
  // an alternative (`dump`) and the folder tree (`tree`).
  for (const ex of step.after ?? []) {
    const reads = [["node", A], ["node", B], ["rust", A], ["rust", B]].map(([who, s]) => { const r = run(who, expand(ex, s), envOf(s)); return norm(`${r.code}\n${r.out}${r.err}`, dirsOf(s)).replace(/Project: skipped clip .*\n/g, ""); });
    if (new Set(reads).size !== 1) fails.push(`after ${ex.join(" ")} differs:\n${firstDiff(reads[0], reads.find((r) => r !== reads[0]))}`);
  }
  for (const ex of step.dump ?? []) {
    const d = [A, B].map((s) => canonDump(run("rust", ["__dump", ...expand(ex, s)], envOf(s)).out));
    if (d[0] !== d[1]) fails.push(`documents of ${ex.join(" ")} differ (Loro values):\n${firstDiff(d[0], d[1])}`);
  }
  if (step.rdump) {
    // What each CLI handed the render tool (fake-render-bounce.mjs keeps it): the snapshot bytes, the sources and the arguments.
    const list = (s) => existsSync(join(s.root, "rdump")) ? readdirSync(join(s.root, "rdump")).sort() : [];
    const [la, lb] = [list(A), list(B)];
    if (la.join() !== lb.join()) fails.push(`render calls differ: ${la.join(" ")} vs ${lb.join(" ")}`);
    else for (const f of la) {
      const [fa, fb] = [join(A.root, "rdump", f), join(B.root, "rdump", f)];
      if (f.endsWith(".esn1")) {
        // A clip made during the step carries its wall-clock creation stamp (f64 ms); mask those.
        const mask = (b) => { b = Buffer.from(b); for (let i = 0; i + 8 <= b.length; i++) { const v = b.readDoubleLE(i); if (v > 1.5e12 && v < 2.5e12) b.fill(0, i, i + 8); } return b; };
        if (Buffer.compare(mask(readFileSync(fa)), mask(readFileSync(fb)))) { fails.push(`snapshot ${f} differs (copies in ${work}/snap-${i}-*.esn1)`); copyFileSync(fa, join(work, `snap-${i}-node.esn1`)); copyFileSync(fb, join(work, `snap-${i}-rust.esn1`)); }
      }
      else { const cl = (t) => t.replace(/run-\w+/g, "run").replace(/togeda-(consolidate|commit|reverse|ab|masking|level|analyze|compare|match|spectrum|deep|ear)-[\w-]+/g, "togeda-$1"); const [ta, tb] = [norm(readFileSync(fa, "utf8"), dirsOf(A)), norm(readFileSync(fb, "utf8"), dirsOf(B))]; if (cl(ta) !== cl(tb)) fails.push(`${f} differs:\n${firstDiff(ta, tb)}`); }
    }
    if (!la.length && ra.code === 0) fails.push("the render tool wasn't called");
  }
  if (step.hdump) {
    // What each CLI asked the stand-in host (fake-host.mjs keeps it, one line a message; chains run side by side, so order is free).
    const read = (s) => { const f = join(s.root, "hdump", "host.log"); return existsSync(f) ? norm(readFileSync(f, "utf8"), dirsOf(s)).split("\n").filter((l) => l && !l.includes('"t":"unchain"')).sort().join("\n") : ""; };
    const [ha, hb] = [read(A), read(B)];
    if (ha !== hb) fails.push(`host asks differ (${ha.split("\n").length} lines vs ${hb.split("\n").length}; exit ${ra.code}/${rb.code}):\n${firstDiff(ha, hb)}${verbose ? `\nnode: ${ra.err.slice(-300)}\nrust: ${rb.err.slice(-300)}` : ""}`);
  }
  if (step.tree) {
    const walk = (base, d = base) => readdirSync(d, { withFileTypes: true }).flatMap((e) => { const p = join(d, e.name); return e.isDirectory() ? [`${p.slice(base.length)}/`, ...(e.name === "Backups" || e.name === ".render" || e.name === "music-5" ? [] : walk(base, p))] : [`${p.slice(base.length)}${e.name.endsWith(".togeda") ? "" : e.name === ".togeda-alt.json" ? ` ${readFileSync(p, "utf8")}` : e.name.endsWith(".gz") || e.name === "decisions.jsonl" || e.name === "links.json" ? "" : ` ${readFileSync(p).length}`}`]; });
    const [ta, tb] = [A, B].map((s) => norm(walk(s.root).filter((x) => !x.includes("/.render") && !x.includes("/.togeda/") && !x.includes("/hdump/") && !x.endsWith("/hdump/") && x !== "/home/" && !x.startsWith("/home/.togeda/") && !x.startsWith("/home/Library/") && !x.startsWith("/Tpl6/") /* the plug-in host's own caches and logs; Tpl6 is the known gap above (Node only) */).sort().join("\n"), dirsOf(s)).replace(/(\/rdump\/\d+\.args) \d+/g, "$1"));
    if (ta !== tb) fails.push(`folder tree differs:\n${firstDiff(ta, tb)}`);
  }
  results.push({ i, cmd: step.cmd, line: pa.map((x) => x.replace(work, "~")).join(" "), ok: !fails.length || !!step.gap, gap: !!step.gap && fails.length > 0, fails });
}

function firstDiff(a, b) {
  const [x, y] = [a.split("\n"), b.split("\n")];
  for (let i = 0; i < Math.max(x.length, y.length); i++) if (x[i] !== y[i]) return `first difference, line ${i + 1}:\n  node: ${x.slice(i, i + 4).join(" | ").slice(0, 400)}\n  rust: ${y.slice(i, i + 4).join(" | ").slice(0, 400)}`;
  return "";
}

// ---------- report ----------
const table = new Map();
for (const r of results) { const t = table.get(r.cmd) ?? { pass: 0, fail: 0, gap: 0 }; r.gap ? t.gap++ : r.ok ? t.pass++ : t.fail++; table.set(r.cmd, t); }
for (const r of results) {
  if (r.ok && !verbose && !r.gap) continue;
  console.log(`${r.gap ? "GAP " : r.ok ? "PASS" : "FAIL"}  #${r.i}  ${r.line}`);
  if (!r.gap || verbose) for (const f of r.fails) console.log(f.split("\n").map((l) => `    ${l}`).join("\n"));
}
console.log("\nper command:");
for (const [c, t] of table) console.log(`  ${c.padEnd(10)} ${t.pass}/${t.pass + t.fail} ${t.fail ? "FAIL" : "ok"}${t.gap ? `  (${t.gap} known gap${t.gap > 1 ? "s" : ""}: not ported)` : ""}`);
const gaps = results.filter((r) => r.gap).length, total = results.length - gaps, pass = results.filter((r) => r.ok && !r.gap).length;
console.log(`\n${pass}/${total} steps pass, ${gaps} known gaps`);
if (!keep) rmSync(work, { recursive: true, force: true }); else console.log(`kept ${work}`);
process.exit(pass === total ? 0 : 1);

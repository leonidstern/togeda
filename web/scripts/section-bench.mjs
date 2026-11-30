// Section bench (Leo 2026-11-28, taste ear rec 1: "section and transition finding in dense mixes"): songs with a
// known form, heard as files (`togeda listen <file>`: sections from the sound alone), the cuts it finds against the
// true ones. The songs: ear-bench's 72-bar electronic song, and six electronic forms (house, techno, trance,
// garage, dnb, dubstep) written as score files and bounced, their sections the truth. Scores precision and recall of
// cuts within a bar (and exactly), and fails under the floors below.
//   node web/scripts/section-bench.mjs      (SHOW=1 prints each song's cuts)
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const ROOT = join(HERE, "..", "..");
const BIN = ["build-bridge", "build", "build/Release"].map((d) => join(ROOT, d, process.platform === "win32" ? "togeda-render.exe" : "togeda-render")).find((p) => existsSync(p));
if (!BIN) { console.log("skip: no togeda-render (cmake --build build-bridge --target togeda-render)"); process.exit(0); }
const CLI = join(HERE, "headless", "togeda.mjs");
const DIR = mkdtempSync(join(tmpdir(), "section-bench-"));
const env = { ...process.env, TOGEDA_AGENT: "bench", TOGEDA_TASTE_DIR: join(DIR, "taste") };
const togeda = (...a) => execFileSync(process.execPath, [CLI, ...a], { encoding: "utf8", env, maxBuffer: 64 << 20 }).trim();
// 2026-11-28: before (one scale, mean + spread): recall 0.47, precision 0.90, exact 0.23; after (2, 4, 8 bars, phrase
// grid, bars numbered from the song start): recall 0.80, precision 0.78, exact 0.70.
const FLOOR = { recall: Number(process.env.FLOOR_RECALL ?? 0.75), precision: Number(process.env.FLOOR_PRECISION ?? 0.7) };

const songs = [];
// ear-bench's song: its cuts are known.
{
  const out = execFileSync(process.execPath, [join(HERE, "ear-bench.mjs")], { encoding: "utf8", env: { ...process.env, KEEP: "1" } });
  const kept = /kept (\S+)/.exec(out)?.[1];
  if (kept) songs.push({ name: "ear-bench", file: join(kept, "song.wav"), cuts: [9, 29, 41, 49, 57, 65], bars: 72, cleanup: kept });
}
// Songs written as score files (Togeda's own arrangements were removed with its generators, Leo 2026-11-28), bounced:
// their sections are the truth. Each section has its own parts, drums and density, as an arrangement's would.
const KINDS = {
  low: { drums: { 42: [0.5, 1.5, 2.5, 3.5] }, parts: ["Pad"] },
  build: { drums: { 38: [0, 0.5, 1, 1.5, 2, 2.5, 3, 3.25, 3.5, 3.75], 42: [0, 0.5, 1, 1.5, 2, 2.5, 3, 3.5] }, parts: ["Pad", "Arp"] },
  high: { drums: { 36: [0, 1, 2, 3], 38: [1, 3], 42: [0.5, 1.5, 2.5, 3.5], 46: [0.5, 2.5] }, parts: ["Bass", "Chords", "Lead"] },
  break: { drums: {}, parts: ["Pad", "Lead"] },
  verse: { drums: { 36: [0, 2.5], 38: [1, 3], 42: [0, 0.5, 1, 1.5, 2, 2.5, 3, 3.5] }, parts: ["Bass", "Pad"] },
};
const FORMS = {
  house: [["Intro", 16, "low"], ["Build", 8, "build"], ["Drop", 16, "high"], ["Break", 8, "break"], ["Build", 8, "build"], ["Drop", 16, "high"], ["Outro", 16, "low"]],
  techno: [["Intro", 16, "low"], ["Groove", 16, "verse"], ["Break", 8, "break"], ["Build", 8, "build"], ["Peak", 32, "high"], ["Outro", 16, "low"]],
  trance: [["Intro", 16, "low"], ["Build", 16, "build"], ["Drop", 16, "high"], ["Breakdown", 16, "break"], ["Build", 8, "build"], ["Drop", 16, "high"], ["Outro", 16, "low"]],
  garage: [["Intro", 8, "low"], ["Verse", 16, "verse"], ["Drop", 16, "high"], ["Break", 8, "break"], ["Drop", 16, "high"], ["Outro", 8, "low"]],
  dnb: [["Intro", 16, "low"], ["Build", 8, "build"], ["Drop", 32, "high"], ["Break", 16, "break"], ["Build", 8, "build"], ["Drop", 32, "high"], ["Outro", 16, "low"]],
  dubstep: [["Intro", 16, "low"], ["Build", 8, "build"], ["Drop", 16, "high"], ["Break", 8, "break"], ["Build", 8, "build"], ["Drop", 16, "high"], ["Outro", 8, "low"]],
};
const BPM = { house: 124, techno: 130, trance: 138, garage: 132, dnb: 174, dubstep: 140 };
const PITCHED = {
  Pad: { pattern: { at: [0], pitch: "chord", length: 3.9, velocity: 70 } },
  Arp: { pattern: { at: [0, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.25, 2.5, 2.75, 3, 3.25, 3.5, 3.75], pitch: ["chord+12"], length: 0.2, velocity: 80 } },
  Bass: { pattern: { at: [0, 0.5, 1.5, 2, 2.5, 3.5], pitch: "root", length: 0.4, velocity: 105 } },
  Chords: { pattern: { at: [0.5, 1.5, 2.5, 3.5], pitch: "chord", length: 0.3, velocity: 95 } },
  Lead: { pattern: { at: [0, 0.75, 1.5, 2, 3], pitch: ["C5", "D5", "F5", "D5", "C5"], length: 0.4, velocity: 90 } },
};
for (const [genre, form] of Object.entries(FORMS)) {
  const P = join(DIR, genre);
  togeda("new", P, "--name", genre);
  togeda("tempo", P, String(BPM[genre]));
  togeda("scale", P, "A minor");
  togeda("midi-track", P, "Drums", "--role", "drums");
  const parts = {}, sections = [];
  let bar = 1;
  for (const [name, bars, kind] of form) {
    const range = `${bar}-${bar + bars - 1}`;
    sections.push({ name, bars: range });
    for (const [pitch, at] of Object.entries(KINDS[kind].drums)) ((parts[`D${pitch}`] ??= { track: "Drums", at: {} }).at[range] = { at, pitch: Number(pitch), length: 0.2, velocity: kind === "high" ? 110 : 85 });
    for (const part of KINDS[kind].parts) ((parts[part] ??= { at: {} }).at[range] = PITCHED[part].pattern);
    bar += bars;
  }
  const f = join(DIR, `${genre}.json`);
  writeFileSync(f, JSON.stringify({ chords: Array.from({ length: bar - 1 }, (_, i) => ["Am", "F", "C", "G"][Math.floor(i / 2) % 4]), sections, parts }));
  togeda("score", P, "--file", f);
  const marks = sections.map((x) => Number(x.bars.split("-")[0])).filter((b) => b > 1);
  togeda("bounce", P, join(DIR, `${genre}.wav`), "--dry");
  songs.push({ name: genre, file: join(DIR, `${genre}.wav`), cuts: marks, bars: bar - 1 });
}
const kinds = { hit: 0, exact: 0, found: 0, truth: 0 };
for (const s of songs) {
  const r = JSON.parse(togeda("listen", s.file, "--json")).result;
  const got = r.sections.map((x) => x.fromBar).filter((b) => b > 1);
  const used = new Set();
  let hit = 0, exact = 0;
  for (const c of s.cuts) {
    const near = got.find((g) => Math.abs(g - c) <= 1 && !used.has(g));
    if (near !== undefined) { used.add(near); hit++; if (near === c) exact++; }
  }
  kinds.hit += hit, kinds.exact += exact, kinds.found += got.length, kinds.truth += s.cuts.length;
  console.log(`${hit === s.cuts.length && got.length === s.cuts.length ? "ok  " : "~   "} ${s.name.padEnd(10)} truth ${s.cuts.join(",").padEnd(28)} found ${got.join(",")}`);
}
const recall = kinds.hit / Math.max(1, kinds.truth), precision = kinds.hit / Math.max(1, kinds.found), exactShare = kinds.exact / Math.max(1, kinds.truth);
const pass = recall >= FLOOR.recall && precision >= FLOOR.precision;
console.log(`${pass ? "ok  " : "FAIL"} section cuts within a bar: recall ${recall.toFixed(2)}, precision ${precision.toFixed(2)}, exact ${exactShare.toFixed(2)} (${kinds.hit} of ${kinds.truth}, ${kinds.found} found)`);
for (const s of songs) if (s.cleanup) rmSync(s.cleanup, { recursive: true, force: true });
if (!process.env.KEEP) rmSync(DIR, { recursive: true, force: true });
process.exit(pass ? 0 : 1);

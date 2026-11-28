// Section bench (Leo 2026-11-28, taste ear rec 1: "section and transition finding in dense mixes"): songs with a
// known form, heard as files (`togeda listen <file>`: sections from the sound alone), the cuts it finds against the
// true ones. The songs: ear-bench's 72-bar electronic song, and Togeda's own arrangements (house, techno, trance,
// garage, dnb, dubstep) bounced with their markers as the truth. Scores precision and recall of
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
// Togeda's own arrangements, bounced: their markers are the truth.
for (const genre of ["house", "techno", "trance", "garage", "dnb", "dubstep"]) {
  const P = join(DIR, genre);
  togeda("new", P, "--name", genre);
  togeda("arrange", P, genre, "--bpm", "--seed", "3");
  const info = JSON.parse(togeda("json", P));
  const marks = (info.sections ?? info.markers ?? []).map((m) => Number(String(m.at ?? m.bar ?? m.tick).split(".")[0])).filter((b) => b > 1);
  togeda("bounce", P, join(DIR, `${genre}.wav`), "--dry");
  const bars = Number(String(info.end ?? "").split(".")[0]) - 1 || undefined;
  songs.push({ name: genre, file: join(DIR, `${genre}.wav`), cuts: marks, bars });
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

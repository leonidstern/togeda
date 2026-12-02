// Find similar music (Leo 2026-11-28, "what algos there to find similar music", "do recs"): each file's
// fingerprint from togeda-render features (timbre: MFCCs; harmony: key-free chroma; rhythm: tempo, onsets,
// beat strength; bands; dynamics), cached by path, size and time; files ranked by a weighted distance,
// each feature scaled by how much it varies across the files compared. Nothing leaves the computer.
import { execFile } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { availableParallelism, homedir } from "node:os";
import { join } from "node:path";

export type Features = { mfccMean: number[]; mfccStd: number[]; chroma: number[]; bands: number[]; tonic: number; minor: boolean; bpm: number; beatStrength: number;
  onsetsPerSecond: number; onsetLow: number; onsetMid: number; onsetHigh: number; rmsDb: number; crestDb: number; flatness: number; lowSidePercent: number; duckDb: number; seconds: number };
export type By = "all" | "timbre" | "rhythm" | "harmony";
// A new fingerprint (more fields, another measure) is a new file: the old one is read again from scratch.
const DIR = join(homedir(), ".togeda", "similar"), CACHE = join(DIR, "features-5.json");
type Cache = Record<string, { size: number; mtime: number; f: Features | null }>;
let cache: Cache | null = null;
const load = (): Cache => (cache ??= existsSync(CACHE) ? (JSON.parse(readFileSync(CACHE, "utf8")) as Cache) : {});
const save = () => { mkdirSync(DIR, { recursive: true }); writeFileSync(CACHE, JSON.stringify(cache ?? {})); };

/** Fingerprints for files, from the cache or togeda-render (one per core but two, at most 12; the cache saved every 100 files, so a stopped scan keeps its work). */
/** `temp`: a file made for this command only (a bounce), read but not kept in the cache. */
export async function featuresFor(files: string[], bin: string, progress?: (done: number, all: number) => void, temp?: string): Promise<Map<string, Features>> {
  const c = load(), out = new Map<string, Features>(), todo: string[] = [];
  for (const f of files) {
    let st; try { st = statSync(f); } catch { continue; }
    const hit = c[f];
    if (hit && hit.size === st.size && hit.mtime === st.mtimeMs) { if (hit.f) out.set(f, hit.f); } else todo.push(f);
  }
  let done = 0, next = 0;
  const fresh = new Map<string, Features>();
  const one = (f: string) => new Promise<void>((ok) => execFile(bin, ["features", f], { encoding: "utf8", timeout: 60_000, maxBuffer: 1 << 20 }, (_err, stdout) => {
    let feat: Features | null = null;
    try { const j = JSON.parse(stdout); if (!j.error) feat = j; } catch { /* not audio */ }
    if (f !== temp) try { const st = statSync(f); c[f] = { size: st.size, mtime: st.mtimeMs, f: feat }; } catch { /* gone */ }
    if (feat) fresh.set(f, feat);
    progress?.(++done, todo.length);
    if (done % 100 === 0) save();
    ok();
  }));
  await Promise.all(Array.from({ length: Math.min(Math.max(2, Math.min(12, availableParallelism() - 2)), todo.length) }, async () => { while (next < todo.length) await one(todo[next++]); }));
  if (todo.length) save();
  // In the files' order, not as they finished: near-equal distances then rank the same each run (as the Rust CLI does).
  for (const f of todo) { const x = fresh.get(f); if (x) out.set(f, x); }
  return out;
}
/** Audio files under folders (skipping app bundles, libraries and Togeda's own folders). */
export function audioUnder(roots: string[], ext: RegExp, max = 20000): string[] {
  const out: string[] = [];
  const walk = (d: string, depth: number) => {
    if (out.length >= max || depth > 8) return;
    let names: import("node:fs").Dirent[] = [];
    try { names = readdirSync(d, { withFileTypes: true }); } catch { return; }
    for (const n of names) {
      if (n.name.startsWith(".") || /\.(app|photoslibrary|musiclibrary|logicx|band)$/i.test(n.name) || n.name === "Backups") continue;
      const p = join(d, n.name);
      if (n.isDirectory()) walk(p, depth + 1); else if (ext.test(n.name)) out.push(p);
      if (out.length >= max) return;
    }
  };
  for (const r of roots) walk(r, 0);
  return out;
}

const GROUPS: Record<Exclude<By, "all">, (f: Features) => number[]> = {
  // Timbre: the MFCCs past the first (which is loudness), their spread, and the octave balance.
  // Flatness (notes against noise) weighs like several MFCCs: keys and a percussion loop are far apart.
  timbre: (f) => [...f.mfccMean.slice(1), ...f.mfccStd.slice(1).map((x) => x * 0.5), ...f.bands.map((x) => x * 0.3), ...Array(4).fill(Math.log10((f.flatness ?? 0.5) + 1e-3))],
  // Rhythm: tempo (any octave: 70 and 140 read the same), how busy, where in the spectrum the hits are, how steady.
  rhythm: (f) => { const b = f.bpm > 0 ? Math.log2(f.bpm) % 1 : 0.5; return [Math.cos(2 * Math.PI * b) * 3, Math.sin(2 * Math.PI * b) * 3, f.onsetsPerSecond, f.onsetLow * 5, f.onsetMid * 5, f.onsetHigh * 5, Math.min(30, f.beatStrength) / 5]; },
  // Harmony: the key-free chroma (a song and its transposition match) and major or minor.
  harmony: (f) => [...f.chroma.map((x) => x * 20), f.minor ? 1 : 0],
};
const WEIGHTS: Record<Exclude<By, "all">, number> = { timbre: 0.45, rhythm: 0.35, harmony: 0.2 };
/** Flatness under which a file has notes enough for harmony to count. */
const TONAL = 0.25;
/** Files ranked by how close they are to `ref` (0: the same), each part's features scaled across the set. */
export function rank(ref: Features, items: Map<string, Features>, by: By = "all"): { file: string; distance: number; parts: Record<string, number> }[] {
  const parts = (by === "all" ? Object.keys(GROUPS) : [by]) as Exclude<By, "all">[];
  const scale: Record<string, number[]> = {};
  for (const g of parts) {
    const vecs = [ref, ...items.values()].map(GROUPS[g]), n = vecs.length, dims = vecs[0].length;
    scale[g] = Array.from({ length: dims }, (_, i) => { const mu = vecs.reduce((a, v) => a + v[i], 0) / n; return Math.sqrt(vecs.reduce((a, v) => a + (v[i] - mu) ** 2, 0) / n) || 1; });
  }
  const out: { file: string; distance: number; parts: Record<string, number> }[] = [];
  for (const [file, f] of items) {
    const ps: Record<string, number> = {};
    let total = 0, wsum = 0;
    // Harmony only between two things with notes: a drum loop's "chroma" is noise.
    const tonal = (x: Features) => (x.flatness ?? 1) < TONAL;
    for (const g of parts) {
      if (g === "harmony" && by === "all" && !(tonal(ref) && tonal(f))) continue;
      const a = GROUPS[g](ref), b = GROUPS[g](f), sc = scale[g];
      const d = Math.sqrt(a.reduce((s, x, i) => s + ((x - b[i]) / sc[i]) ** 2, 0) / a.length);
      ps[g] = Math.round(d * 100) / 100;
      total += d * WEIGHTS[g]; wsum += WEIGHTS[g];
    }
    out.push({ file, distance: Math.round((total / Math.max(1e-9, wsum)) * 100) / 100, parts: ps });
  }
  return out.sort((x, y) => x.distance - y.distance);
}

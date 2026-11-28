// The drummers' MIDI sets (Google Magenta, CC BY 4.0): Groove MIDI and its expanded edition, fetched to
// this computer only when asked (togeda patterns fill), indexed, checked for repeats, cleaned on request.
// Node only (files, downloads). Their drum notes (a Roland TD-11's) are mapped to General MIDI.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { readSmf } from "../src/arrange/smf";
import { CH, CLAP, CRASH, K, OH, PH, RIDE, RIM, S, TH, TL, TM, type LoopBars, type NoteIn, type Pattern } from "./common";

export const DATA_DIR = process.env.TOGEDA_PATTERNS ?? join(homedir(), ".togeda", "patterns");
const GROOVE_DIR = DATA_DIR;
const GMD_URL = "https://storage.googleapis.com/magentadata/datasets/groove/groove-v1.0.0-midionly.zip";
const EGMD_URL = "https://storage.googleapis.com/magentadata/datasets/e-gmd/v1.0.0/e-gmd-v1.0.0-midi.zip";
export const EGMD_CREDIT = "Expanded Groove MIDI Dataset, Callender, Hawthorne and Engel (Google Magenta), CC BY 4.0, https://magenta.tensorflow.org/datasets/e-gmd";
export const GMD_CREDIT = "Groove MIDI Dataset, Gillick, Roberts, Engel, Eck and Bamman (Google Magenta), CC BY 4.0, https://magenta.tensorflow.org/datasets/groove";
/** Roland TD-11 (the sets' kit) to General MIDI. */
const TD11: Record<number, number> = { 22: CH, 26: OH, 40: S, 58: TL, 59: RIDE, 55: CRASH, 57: CRASH, 52: CRASH, 53: RIDE, 47: TM, 50: TH, 43: TL };


/** Downloads and unpacks Groove MIDI's MIDI files (a few MB) and indexes them; once per computer. */
export async function fetchGroove(): Promise<string> {
  const dir = join(GROOVE_DIR, "groove-midi");
  mkdirSync(dir, { recursive: true });
  const zip = join(dir, "groove.zip");
  const r = await fetch(GMD_URL);
  if (!r.ok) throw new Error(`Groove MIDI download failed (${r.status})`);
  writeFileSync(zip, Buffer.from(await r.arrayBuffer()));
  // The system's own unzip (macOS, Linux) or tar (Windows 10 and later).
  if (process.platform === "win32") execFileSync("tar", ["-xf", zip, "-C", dir]);
  else execFileSync("unzip", ["-q", "-o", zip, "-d", dir]);
  return indexGroove();
}
function indexGroove(): string {
  const root = join(GROOVE_DIR, "groove-midi", "groove");
  const csv = readFileSync(join(root, "info.csv"), "utf8").trim().split(/\r?\n/).slice(1);
  const list: Pattern[] = csv.map((line) => {
    const [drummer, , id, style, bpm, type, sig, midi, , dur] = line.split(",");
    if (sig !== "4-4") return null;
    const bars = Math.max(1, Math.round((Number(dur) * Number(bpm)) / 240));
    return { name: `gmd-${id.replace(/\//g, "-")}`, source: "groove-midi" as const, kind: "drums" as const, style: style.split("/")[0], bpm: Number(bpm), bars,
      fill: type === "fill", tags: [style, type, drummer], file: join(root, midi), credit: GMD_CREDIT, drummer };
  }).filter((x): x is NonNullable<typeof x> => !!x);
  writeFileSync(join(GROOVE_DIR, "groove-midi.json"), JSON.stringify(list));
  const styles = new Map<string, number>();
  for (const p of list) styles.set(p.style, (styles.get(p.style) ?? 0) + 1);
  return `Groove MIDI: ${list.length} takes (${list.filter((p) => !p.fill).length} grooves, ${list.filter((p) => p.fill).length} fills): ${[...styles].sort((a, b) => b[1] - a[1]).map(([s, k]) => `${s} ${k}`).join(", ")}`;
}
export function groovePatterns(): Pattern[] {
  return ["groove-midi", "e-gmd"].flatMap((id) => { const f = join(GROOVE_DIR, `${id}.json`); return existsSync(f) ? (JSON.parse(readFileSync(f, "utf8")) as Pattern[]).map((p) => ({ ...p, source: id })) : []; });
}

/**
 * Expanded Groove MIDI (Leo 2026-11-28, "use expanded as side connector", "no audio just midi"): its MIDI
 * set (107 MB), the same performances replayed on 43 drum kits. Of a take's 43 files only a few differ
 * (each kit family's own note mapping: acoustic, electronic like 808 and 909, layered…), so only the
 * distinct ones are kept and indexed, each tagged with the kits that use it; the rest are deleted.
 */
export async function fetchExpanded(): Promise<string> {
  const dir = join(GROOVE_DIR, "e-gmd");
  mkdirSync(dir, { recursive: true });
  const zip = join(dir, "e-gmd-midi.zip");
  const r = await fetch(EGMD_URL);
  if (!r.ok) throw new Error(`Expanded Groove MIDI download failed (${r.status})`);
  writeFileSync(zip, Buffer.from(await r.arrayBuffer()));
  if (process.platform === "win32") execFileSync("tar", ["-xf", zip, "-C", dir]);
  else execFileSync("unzip", ["-q", "-o", zip, "-d", dir]);
  rmSync(zip, { force: true });
  const root = join(dir, "e-gmd-v1.0.0");
  const rows = readFileSync(join(root, "e-gmd-v1.0.0.csv"), "utf8").trim().split(/\r?\n/).slice(1).map((l) => l.split(","));
  const byHash = new Map<string, { row: string[]; kits: string[] }>();
  for (const row of rows) {
    const [, , , , , , sig, , , midi] = row, kit = row.slice(11).join(",");
    const f = join(root, midi);
    if (sig !== "4-4" || !existsSync(f)) continue;
    const h = createHash("sha1").update(readFileSync(f)).digest("hex");
    const had = byHash.get(h);
    if (had) { had.kits.push(kit); rmSync(f, { force: true }); } else byHash.set(h, { row, kits: [kit] });
  }
  const list: Pattern[] = [...byHash.values()].map(({ row, kits }) => {
    const [drummer, , id, style, bpm, type, , dur, , midi] = row;
    const variant = midi.match(/_(\d+)\.midi$/)?.[1] ?? "1";
    return { name: `egmd-${id.replace(/\//g, "-")}-${variant}`, source: "e-gmd" as const, kind: "drums" as const, style: style.split("/")[0], bpm: Number(bpm),
      bars: Math.max(1, Math.round((Number(dur) * Number(bpm)) / 240)), fill: type === "fill", tags: [style, type, drummer, ...kits.map((k) => `kit ${k}`)],
      file: join(root, midi), credit: EGMD_CREDIT, drummer };
  });
  writeFileSync(join(GROOVE_DIR, "e-gmd.json"), JSON.stringify(list));
  return `Expanded Groove MIDI: ${list.length} distinct takes kept (of ${rows.length}; the rest were the same notes for other kits), tagged with their kits (808 Simple, 909 Simple, Acoustic Kit…)`;
}
/** A Groove MIDI take as General MIDI drum notes, `bars` bars from bar `from` (1-based) of the take, in beats. */
export function grooveNotes(p: Pattern, bars: number, from = 1): NoteIn[] {
  const smf = readSmf(readFileSync(p.file!));
  const s = (from - 1) * 4, e = s + bars * 4;
  return smf.tracks.flatMap((t) => t.notes).filter((x) => x.t >= s && x.t < e)
    .map((x) => ({ pitch: TD11[x.p] ?? x.p, at: Math.round((x.t - s) * 1000) / 1000, length: Math.max(0.05, Math.min(0.5, x.d)), velocity: x.v }));
}
/** A drummer's feel from a take: per 16th of the bar, the median timing (in beats, against the grid) and the mean velocity. */
export function feelOf(p: Pattern): { offset: number[]; velocity: number[] } {
  const smf = readSmf(readFileSync(p.file!));
  const off: number[][] = Array.from({ length: 16 }, () => []), vel: number[][] = Array.from({ length: 16 }, () => []);
  for (const x of smf.tracks.flatMap((t) => t.notes)) {
    const sixteenth = Math.round(x.t * 4), slot = ((sixteenth % 16) + 16) % 16;
    off[slot].push(x.t - sixteenth / 4);
    vel[slot].push(x.v);
  }
  const median = (v: number[]) => (v.length ? [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)] : 0);
  const all = vel.flat(), mean = all.length ? all.reduce((a, b) => a + b, 0) / all.length : 100;
  return { offset: off.map(median), velocity: vel.map((v) => (v.length ? v.reduce((a, b) => a + b, 0) / v.length / mean : 1)) };
}
/** Lays a feel onto notes: each note on a 16th moves by that 16th's timing and its velocity scales by that 16th's weight. */
export function applyFeel(notes: NoteIn[], feel: { offset: number[]; velocity: number[] }, amount = 1): NoteIn[] {
  return notes.map((x) => {
    const s = Math.round(x.at * 4);
    if (Math.abs(x.at * 4 - s) > 0.05) return x;  // off the 16th grid (rolls, triplets): left as written
    const slot = ((s % 16) + 16) % 16;
    return { ...x, at: Math.max(0, x.at + feel.offset[slot] * amount), velocity: Math.max(1, Math.min(127, Math.round((x.velocity ?? 100) * (1 + (feel.velocity[slot] - 1) * amount)))) };
  });
}

// ---------- Repeats ----------

/**
 * A bar's fingerprint: kick, snare and hats (each folded to its role) on the 16th grid, as three
 * 16-character rows; ghost notes (velocity under 40) left out, so a loop played with small
 * variations still reads the same.
 */
export function barPrints(p: Pattern): string[] {
  const smf = readSmf(readFileSync(p.file!));
  const notes = smf.tracks.flatMap((t) => t.notes);
  const end = Math.max(0, ...notes.map((n) => n.t));
  const bars = Math.max(1, Math.ceil((end + 0.01) / 4));
  const rows = Array.from({ length: bars }, () => [Array(16).fill("."), Array(16).fill("."), Array(16).fill(".")]);
  for (const n of notes) {
    if (n.v < 40) continue;
    const g = TD11[n.p] ?? n.p, role = g === K || g === 35 ? 0 : g === S || g === CLAP || g === RIM || g === 40 ? 1 : g === CH || g === OH || g === PH || g === RIDE || g === 53 ? 2 : -1;
    if (role < 0) continue;
    const s16 = Math.round(n.t * 4), b = Math.floor(s16 / 16);
    if (b >= 0 && b < bars) rows[b][role][s16 % 16] = "x";
  }
  return rows.map((r) => r.map((x) => x.join("")).join("|"));
}
/** Marks repeats in the indexed takes, in place: each take's main loop and the groups of takes that share one. Nothing is deleted. */
export function markRepeats(list: Pattern[]): { loops: number; groups: number; inGroups: number } {
  const byKey = new Map<string, Pattern[]>();
  let loops = 0;
  for (const p of list) {
    if (!p.file || !existsSync(p.file)) continue;
    let prints: string[];
    try { prints = barPrints(p); } catch { continue; }
    // The 1- or 2-bar unit that repeats most (2 bars only when it repeats as often as the 1-bar one would cover).
    let best: { bars: number; at: number; repeats: number; key: string } | null = null;
    for (const len of [1, 2]) {
      // Occurrences that don't overlap (a 2-bar loop played 4 times is 4, not 7).
      const count = new Map<string, { n: number; at: number; last: number }>();
      for (let i = 0; i + len <= prints.length; i += 1) {
        const k = prints.slice(i, i + len).join("/");
        if (!/x/.test(k)) continue;
        const c = count.get(k) ?? { n: 0, at: i, last: -len };
        if (i - c.last >= len) { c.n++; c.last = i; }
        count.set(k, c);
      }
      for (const [k, c] of count) {
        const cover = c.n * len;
        if (c.n >= 2 && (!best || cover > best.repeats * best.bars * 1.25)) best = { bars: len, at: c.at + 1, repeats: c.n, key: k };
      }
    }
    if (best) { p.loop = best; loops++; (byKey.get(best.key) ?? byKey.set(best.key, []).get(best.key)!).push(p); }
  }
  let groups = 0, inGroups = 0;
  for (const [key, ps] of byKey) {
    // Only loops with a kick or snare make takes "the same": a bar of ride alone is shared by half of jazz.
    const [kick, snare] = key.split("/")[0].split("|");
    if (ps.length < 2 || (!kick.includes("x") && !snare.includes("x"))) continue;
    groups++; inGroups += ps.length;
    const g = ps[0].name;
    ps.forEach((p, i) => { p.group = g; p.sameAs = ps.length; if (i) p.tags = [...p.tags.filter((t) => t !== "same loop as another take"), "same loop as another take"]; });
  }
  return { loops, groups, inGroups };
}
/** Runs markRepeats over every indexed source and saves the indexes again. */
export function indexRepeats(): string {
  const out: string[] = [];
  for (const n of ["groove-midi.json", "e-gmd.json"]) {
    const f = join(GROOVE_DIR, n);
    if (!existsSync(f)) continue;
    const list = JSON.parse(readFileSync(f, "utf8")) as Pattern[];
    const r = markRepeats(list);
    writeFileSync(f, JSON.stringify(list));
    out.push(`${n.replace(".json", "")}: ${list.length} takes, ${r.loops} with a main loop, ${r.groups} groups of takes sharing a loop (${r.inGroups} takes)`);
  }
  return out.join("\n") || "nothing fetched yet: togeda patterns fetch";
}


/** The fetched loops' bars, by drum, with their styles (one per distinct loop). */
export function loopBars(): LoopBars[] {
  const seen = new Set<string>(), out: LoopBars[] = [];
  for (const p of groovePatterns()) if (p.loop && !p.fill && !seen.has(p.loop.key)) { seen.add(p.loop.key); out.push({ style: p.style, rows: p.loop.key.split("/").map((b) => b.split("|")) }); }
  return out;
}
/** A set's data on disk: removed (togeda patterns clean). */
export function cleanSet(id: "groove-midi" | "e-gmd"): string {
  const dir = join(DATA_DIR, id), idx = join(DATA_DIR, `${id}.json`);
  const had = existsSync(dir) || existsSync(idx);
  rmSync(dir, { recursive: true, force: true });
  rmSync(idx, { force: true });
  return had ? `${id}: removed from this computer` : `${id}: wasn't here`;
}
/** Bytes a set takes on disk. */
export function setSize(id: string): number {
  const walk = (p: string): number => { try { const st = statSync(p); return st.isDirectory() ? readdirSync(p).reduce((a, n) => a + walk(join(p, n)), 0) : st.size; } catch { return 0; } };
  return walk(join(DATA_DIR, id)) + walk(join(DATA_DIR, `${id}.json`));
}

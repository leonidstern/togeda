// Patterns for agents (Leo 2026-11-28, "groove midi plus rules", "yes"): two sources in one search.
//
// - Rules: Togeda's own electronic patterns, written here: drums by genre (house, techno, trance,
//   garage, breakbeat, DnB, dubstep, trap) with fill, build, drop and break variations; basslines
//   (offbeat, rolling, acid, sub, reese) and chords, stabs and arps that follow the project's key.
// - Groove MIDI (Google Magenta, CC BY 4.0): ten drummers' real grooves and fills (rock, funk, jazz,
//   hip-hop, latin…), fetched to this computer when asked (`togeda patterns fetch`), never in the repo,
//   credited where they're used. Its drum notes (a Roland TD-11's) are mapped to General MIDI.
//
// A pattern becomes notes in beats from its start (NoteIn, ../../src/arrange/midiOps.ts); a drummer's
// feel (per-16th timing and velocity from a Groove MIDI take) can be laid onto any pattern.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { readSmf } from "../../src/arrange/smf";
import type { NoteIn } from "../../src/arrange/midiOps";

export const GROOVE_DIR = process.env.TOGEDA_PATTERNS ?? join(homedir(), ".togeda", "patterns");
const GMD_URL = "https://storage.googleapis.com/magentadata/datasets/groove/groove-v1.0.0-midionly.zip";
const EGMD_URL = "https://storage.googleapis.com/magentadata/datasets/e-gmd/v1.0.0/e-gmd-v1.0.0-midi.zip";
export const EGMD_CREDIT = "Expanded Groove MIDI Dataset, Callender, Hawthorne and Engel (Google Magenta), CC BY 4.0, https://magenta.tensorflow.org/datasets/e-gmd";
export const GMD_CREDIT = "Groove MIDI Dataset, Gillick, Roberts, Engel, Eck and Bamman (Google Magenta), CC BY 4.0, https://magenta.tensorflow.org/datasets/groove";

// General MIDI drums.
const K = 36, S = 38, CLAP = 39, RIM = 37, CH = 42, PH = 44, OH = 46, CRASH = 49, RIDE = 51, TL = 41, TM = 45, TH = 48;
/** Roland TD-11 (Groove MIDI's kit) to General MIDI. */
const TD11: Record<number, number> = { 22: CH, 26: OH, 40: S, 58: TL, 59: RIDE, 55: CRASH, 57: CRASH, 52: CRASH, 53: RIDE, 47: TM, 50: TH, 43: TL };

export type Pattern = { name: string; source: "rules" | "groove"; kind: "drums" | "bass" | "chords" | "arp";
  style: string; bpm: number; bars: number; fill?: boolean; tags: string[]; file?: string; credit?: string; drummer?: string;
  /** Repeats (Leo 2026-11-28, "check for repetitive patterns somehow safely"): the take's main loop, its length in
   *  bars and the bar it first plays at, how many times it comes back, and the group of takes sharing it (first is shown). */
  loop?: { bars: number; at: number; repeats: number; key: string }; group?: string; sameAs?: number };

// ---------- Rules ----------

type Grid = { [pitch: number]: string };  // 16 steps a bar: "x" hit, "a" accent, "g" ghost, "." rest
const DRUMS: Record<string, { bpm: number; swing?: number; grid: Grid; tags: string[] }> = {
  house: { bpm: 124, grid: { [K]: "x...x...x...x...", [CLAP]: "....x.......x...", [OH]: "..x...x...x...x.", [CH]: "g.g.g.g.g.g.g.g." }, tags: ["four on the floor", "deep house", "tech house"] },
  techno: { bpm: 130, grid: { [K]: "x...x...x...x...", [RIM]: "....x.......x...", [OH]: "..x...x...x...x.", [RIDE]: "gggggggggggggggg" }, tags: ["four on the floor", "minimal", "peak time"] },
  trance: { bpm: 138, grid: { [K]: "x...x...x...x...", [CLAP]: "....x.......x...", [OH]: "..a...a...a...a.", [CH]: "x.x.x.x.x.x.x.x." }, tags: ["four on the floor", "uplifting", "psy"] },
  garage: { bpm: 132, swing: 0.6, grid: { [K]: "x.........x.....", [S]: "....x.......x...", [CH]: "x.xgx.xgx.xgx.xg", [RIM]: ".......g......g." }, tags: ["2-step", "uk garage", "shuffle"] },
  breakbeat: { bpm: 130, grid: { [K]: "x.........x.....", [S]: "....x..g.g..x...", [CH]: "x.x.x.x.x.x.x.x." }, tags: ["breaks", "big beat"] },
  dnb: { bpm: 174, grid: { [K]: "x.........x.....", [S]: "....x.......x...", [CH]: "x.x.x.x.x.x.x.x.", [OH]: ".............a.." }, tags: ["drum and bass", "jungle", "liquid"] },
  dubstep: { bpm: 140, grid: { [K]: "x.....x.........", [S]: "........x.......", [CH]: "x.x.x.x.x.x.x.x." }, tags: ["half time", "bass music"] },
  trap: { bpm: 140, grid: { [K]: "x......x..x.....", [CLAP]: "........x.......", [CH]: "xxxxxxxxxxxxxxxx" }, tags: ["half time", "808", "hat rolls"] },
  electro: { bpm: 125, grid: { [K]: "x..x..x...x.....", [CLAP]: "....x.......x...", [CH]: "x.x.x.x.x.x.x.x." }, tags: ["electro", "808"] },
};
const BASS: Record<string, { desc: string; tags: string[] }> = {
  offbeat: { desc: "the root on every 8th off the beat", tags: ["house", "trance"] },
  rolling: { desc: "16ths on the root, the octave off the beat", tags: ["techno", "psy", "rolling"] },
  acid: { desc: "a 16th line with accents and slides, 303 style", tags: ["acid", "techno"] },
  sub: { desc: "a held root a bar", tags: ["dnb", "dubstep", "trap", "808"] },
  reese: { desc: "long notes, two a bar", tags: ["dnb", "reese"] },
};
const KEYS: Record<string, { desc: string; tags: string[] }> = {
  pads: { desc: "a chord held each bar", tags: ["pad", "chords"] },
  stabs: { desc: "short chords off the beat", tags: ["stab", "house", "garage"] },
  "arp-up": { desc: "16th arpeggio up the chord", tags: ["arp", "trance"] },
  "arp-updown": { desc: "16th arpeggio up and down", tags: ["arp"] },
  gate: { desc: "a 16th trance gate on the chord", tags: ["gate", "trance"] },
};

export function rulePatterns(): Pattern[] {
  const out: Pattern[] = [];
  for (const [style, d] of Object.entries(DRUMS))
    for (const v of ["", "fill", "build", "drop", "break"]) out.push({ name: v ? `${style}-${v}` : style, source: "rules", kind: "drums", style, bpm: d.bpm, bars: v === "build" ? 4 : 1, fill: v === "fill", tags: [...d.tags, ...(v ? [v] : [])] });
  for (const [k, b] of Object.entries(BASS)) out.push({ name: `bass-${k}`, source: "rules", kind: "bass", style: k, bpm: 0, bars: 1, tags: [b.desc, ...b.tags] });
  for (const [k, b] of Object.entries(KEYS)) out.push({ name: k, source: "rules", kind: k.startsWith("arp") || k === "gate" ? "arp" : "chords", style: k, bpm: 0, bars: 1, tags: [b.desc, ...b.tags] });
  out.push({ name: "algo", source: "rules", kind: "drums", style: "algorithmic", bpm: 0, bars: 4, tags: ["euclidean", "additive", "every n", "deep", "complement", "cellular automata", "turing machine", "probability grid", "markov", "--kick e4 --snare e2+4 --hats n2"] });
  return out;
}

/** A scale's chord roots for a 4-bar progression (minor: i VI III VII; major: I V vi IV), as semitones from the key's root. */
const PROG = { minor: [[0, 3, 7], [8, 12, 15], [3, 7, 10], [10, 14, 17]], major: [[0, 4, 7], [7, 11, 14], [9, 12, 16], [5, 9, 12]] };
export type Key = { root: number; minor: boolean };

/** Notes for `bars` bars of a rule pattern (drums at their GM notes; pitched parts in the key, chords from its 4-bar progression). */
export function ruleNotes(name: string, bars: number, key: Key): NoteIn[] {
  const n: NoteIn[] = [];
  const hit = (p: number, at: number, v: number, len = 0.25) => n.push({ pitch: p, at, length: len, velocity: Math.max(1, Math.min(127, Math.round(v))) });
  const [style, variant] = name.split(/-(fill|build|drop|break)$/);
  const d = DRUMS[style];
  if (d) {
    for (let b = 0; b < bars; b++) {
      const last = b === bars - 1;
      for (const [p, row] of Object.entries(d.grid)) {
        const pitch = Number(p);
        if (variant === "break" && (pitch === K)) continue;
        if (variant === "build" && pitch === K && b >= bars - 1) continue;
        for (let s = 0; s < 16; s++) {
          const c = row[s];
          if (c === ".") continue;
          if (variant === "fill" && last && s >= 12 && pitch !== K) continue;
          const swing = d.swing && s % 2 ? (d.swing - 0.5) * 0.5 : 0;
          hit(pitch, b * 4 + s / 4 + swing, c === "a" ? 115 : c === "g" ? 60 : 95);
        }
      }
      // Trap's hat rolls: 32nds then triplets in the last beat of every other bar.
      if (style === "trap" && b % 2 === 1) for (let k = 0; k < 6; k++) hit(CH, b * 4 + 3 + k / 6, 70 + k * 6, 1 / 6);
      if (variant === "fill" && last) {
        const toms = [TH, TH, TM, TM, TL, TL, S, S];
        for (let k = 0; k < 8; k++) hit(toms[k], b * 4 + 3 + k / 8 - 0.0, 80 + k * 5, 0.125);
      }
    }
    // A build: a snare roll that doubles each bar (quarters, 8ths, 16ths, 32nds), louder as it goes.
    if (variant === "build") for (let b = 0; b < bars; b++) { const per = [1, 2, 4, 8][Math.min(3, Math.round((b / Math.max(1, bars - 1)) * 3))]; for (let k = 0; k < 4 * per; k++) hit(S, b * 4 + k / per, 60 + ((b * 4 * per + k) / (bars * 4 * per)) * 60, 1 / per); }
    // A drop: a crash on its one.
    if (variant === "drop") hit(CRASH, 0, 120, 2);
    return n.sort((x, y) => x.at - y.at);
  }
  const prog = key.minor ? PROG.minor : PROG.major, base = 36 + key.root;  // bass from C2
  const chordAt = (b: number) => prog[b % 4];
  if (name.startsWith("bass-")) {
    const kind = name.slice(5);
    for (let b = 0; b < bars; b++) {
      const r = base + chordAt(b)[0];
      if (kind === "offbeat") for (let q = 0; q < 4; q++) hit(r, b * 4 + q + 0.5, 100, 0.4);
      else if (kind === "rolling") for (let s = 0; s < 16; s++) { if (s % 4 === 0) continue; hit(r + (s % 2 ? 12 : 0), b * 4 + s / 4, s % 2 ? 85 : 100, 0.2); }
      else if (kind === "acid") { const line = [0, 0, 12, 0, 3, 0, 15, 7, 0, 10, 0, 12, 5, 0, 3, 12]; for (let s = 0; s < 16; s++) { if (s % 3 === 2 && s !== 14) continue; hit(r + line[s], b * 4 + s / 4, s % 4 === 0 || line[s] >= 12 ? 120 : 80, s % 5 === 0 ? 0.45 : 0.2); } }
      else if (kind === "sub") hit(r, b * 4, 110, 3.9);
      else if (kind === "reese") { hit(r, b * 4, 100, 1.9); hit(r + (b % 2 ? 3 : 0), b * 4 + 2, 100, 1.9); }
      else throw new Error(`no bass pattern ${kind}`);
    }
    return n;
  }
  for (let b = 0; b < bars; b++) {
    const ch = chordAt(b).map((x) => 60 + key.root + x - (key.root > 6 ? 12 : 0));
    if (name === "pads") for (const p of ch) hit(p, b * 4, 80, 3.95);
    else if (name === "stabs") for (let q = 0; q < 4; q++) for (const p of ch) hit(p, b * 4 + q + 0.5, 100, 0.2);
    else if (name === "gate") { for (let s = 0; s < 16; s++) { if (s % 4 === 3) continue; for (const p of ch) hit(p, b * 4 + s / 4, s % 4 === 0 ? 105 : 85, 0.18); } }
    else if (name === "arp-up" || name === "arp-updown") {
      const seq = name === "arp-up" ? [...ch, ch[0] + 12] : [...ch, ch[0] + 12, ch[2], ch[1]];
      for (let s = 0; s < 16; s++) hit(seq[s % seq.length], b * 4 + s / 4, s % 4 === 0 ? 105 : 85, 0.22);
    } else throw new Error(`no pattern ${name} (togeda patterns lists them)`);
  }
  return n;
}

// ---------- Groove MIDI ----------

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
    return { name: `gmd-${id.replace(/\//g, "-")}`, source: "groove" as const, kind: "drums" as const, style: style.split("/")[0], bpm: Number(bpm), bars,
      fill: type === "fill", tags: [style, type, drummer], file: join(root, midi), credit: GMD_CREDIT, drummer };
  }).filter((x): x is NonNullable<typeof x> => !!x);
  writeFileSync(join(GROOVE_DIR, "groove-midi.json"), JSON.stringify(list));
  const styles = new Map<string, number>();
  for (const p of list) styles.set(p.style, (styles.get(p.style) ?? 0) + 1);
  return `Groove MIDI: ${list.length} takes (${list.filter((p) => !p.fill).length} grooves, ${list.filter((p) => p.fill).length} fills): ${[...styles].sort((a, b) => b[1] - a[1]).map(([s, k]) => `${s} ${k}`).join(", ")}`;
}
export function groovePatterns(): Pattern[] {
  return ["groove-midi.json", "e-gmd.json"].flatMap((n) => { const f = join(GROOVE_DIR, n); return existsSync(f) ? (JSON.parse(readFileSync(f, "utf8")) as Pattern[]) : []; });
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
    return { name: `egmd-${id.replace(/\//g, "-")}-${variant}`, source: "groove" as const, kind: "drums" as const, style: style.split("/")[0], bpm: Number(bpm),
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
function barPrints(p: Pattern): string[] {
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
    if (p.source !== "groove" || !p.file || !existsSync(p.file)) continue;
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

// ---------- Rhythm algorithms (Leo 2026-11-28, "which algos like euclidean", "do recs and all other") ----------
// One drum part a spec, a row of 16 steps per bar (some change bar to bar):
//   e5 / e5+2   Euclidean: 5 hits spread evenly, rotated 2 steps
//   a332 / a3322+1   additive: groups of 3, 3, 2… (repeated to fill 16), a hit at each group's start
//   n3 / n3+1   every 3rd step, from step 1
//   d5          a deep rhythm: 5 hits whose distances each occur a different number of times
//   comp:kick   the gaps of another part (kick, snare, hats)
//   ca30 / ca90 an elementary cellular automaton (rule 30, 90…), one generation a bar from a single cell
//   turing / turing:0.2   a shift-register loop that changes a step with that chance each bar (seeded)
//   grid:funk   each step at the chance the style's loops hit it (Groove MIDI's loops, fetched)
//   markov      beat cells (4 steps) chained as the drummers' loops chain them (fetched)
//   x...x...    the steps themselves
const STEPS = 16;
const rotRow = (s: string, r: number) => { const k = ((r % STEPS) + STEPS) % STEPS; return s.slice(STEPS - k) + s.slice(0, STEPS - k); };
const rowOf = (hits: number[]) => Array.from({ length: STEPS }, (_, i) => (hits.includes(i) ? "x" : ".")).join("");
// Hits where i·k mod 16 < k: evenly spread, the first on step 0 (E(2,16) is steps 0 and 8; +4 makes it a backbeat).
export const euclid = (k: number, rot = 0) => rotRow(Array.from({ length: STEPS }, (_, i) => ((i * Math.min(STEPS, k)) % STEPS < Math.min(STEPS, k) ? "x" : ".")).join(""), rot);
function deepRow(k: number, rand: () => number): string {
  for (let tries = 0; tries < 4000; tries++) {
    const h = new Set<number>([0]);
    while (h.size < k) h.add(Math.floor(rand() * STEPS));
    const hs = [...h].sort((a, b) => a - b), cnt = new Map<number, number>();
    for (let a = 0; a < hs.length; a++) for (let b = a + 1; b < hs.length; b++) { const d = Math.min(hs[b] - hs[a], STEPS - (hs[b] - hs[a])); cnt.set(d, (cnt.get(d) ?? 0) + 1); }
    const v = [...cnt.values()];
    if (new Set(v).size === v.length) return rowOf(hs);
  }
  return euclid(k);
}
function caRows(rule: number, bars: number): string[] {
  let row = "x" + ".".repeat(STEPS - 1);
  const out: string[] = [];
  for (let g = 0; g < bars; g++) {
    out.push(row);
    row = Array.from({ length: STEPS }, (_, i) => ((rule >> ((row[(i + STEPS - 1) % STEPS] === "x" ? 4 : 0) | (row[i] === "x" ? 2 : 0) | (row[(i + 1) % STEPS] === "x" ? 1 : 0))) & 1 ? "x" : ".")).join("");
  }
  return out;
}
/** The fetched loops' bars, by drum (0 kick, 1 snare, 2 hats), with their styles. */
function loopBars(): { style: string; rows: string[][] }[] {
  const seen = new Set<string>(), out: { style: string; rows: string[][] }[] = [];
  for (const p of groovePatterns()) if (p.loop && !p.fill && !seen.has(p.loop.key)) { seen.add(p.loop.key); out.push({ style: p.style, rows: p.loop.key.split("/").map((b) => b.split("|")) }); }
  return out;
}
function seeded(seed: number) { let x = seed >>> 0 || 1; return () => ((x = (x * 1103515245 + 12345) >>> 0) / 2 ** 32); }
/** Rows (one a bar) for a drum from its spec. `other` gives the other parts' rows for complements. */
export function algoRows(spec: string, bars: number, drum: 0 | 1 | 2, seed: number, other: (name: string) => string[]): string[] {
  const rand = seeded(seed + drum * 7919);
  const same = (r: string) => Array(bars).fill(r);
  let m: RegExpExecArray | null;
  if (/^[x.]{16}$/.test(spec)) return same(spec);
  if ((m = /^e(\d+)(?:\+(\d+))?$/.exec(spec))) return same(euclid(Number(m[1]), Number(m[2] ?? 0)));
  if ((m = /^n(\d+)(?:\+(\d+))?$/.exec(spec))) { const n = Math.max(1, Number(m[1])), o = Number(m[2] ?? 0); return same(rowOf(Array.from({ length: STEPS }, (_, i) => i).filter((i) => i >= o && (i - o) % n === 0))); }
  if ((m = /^a([234]+)(?:\+(\d+))?$/.exec(spec))) {
    const parts = [...m[1]].map(Number), hits: number[] = [];
    for (let t = 0, i = 0; t < STEPS; t += parts[i++ % parts.length]) hits.push(t);
    return same(rotRow(rowOf(hits), Number(m[2] ?? 0)));
  }
  if ((m = /^d(\d+)$/.exec(spec))) return same(deepRow(Number(m[1]), rand));
  if ((m = /^comp:(kick|snare|hats)$/.exec(spec))) return other(m[1]).map((r) => [...r].map((c) => (c === "x" ? "." : "x")).join(""));
  if ((m = /^ca(\d+)$/.exec(spec))) return caRows(Number(m[1]) & 255, bars);
  if ((m = /^turing(?::([\d.]+))?$/.exec(spec))) {
    const p = Number(m[1] ?? 0.15);
    let r = rowOf(Array.from({ length: STEPS }, (_, i) => i).filter(() => rand() < 0.35));
    return Array.from({ length: bars }, () => { const cur = r; r = [...r].map((c) => (rand() < p ? (c === "x" ? "." : "x") : c)).join(""); return cur; });
  }
  if ((m = /^grid(?::(\w+))?$/.exec(spec))) {
    const loops = loopBars().filter((l) => !m![1] || l.style === m![1]);
    if (!loops.length) throw new Error(`grid${m[1] ? `:${m[1]}` : ""}: needs Groove MIDI's loops (togeda patterns fetch)${m[1] ? ` with style ${m[1]}` : ""}`);
    const chance = Array(STEPS).fill(0); let n = 0;
    for (const l of loops) for (const b of l.rows) { n++; for (let i = 0; i < STEPS; i++) if (b[drum][i] === "x") chance[i]++; }
    return Array.from({ length: bars }, () => chance.map((c) => (rand() < c / n ? "x" : ".")).join(""));
  }
  if ((m = /^markov(?::(\w+))?$/.exec(spec))) {
    const loops = loopBars().filter((l) => !m![1] || l.style === m![1]);
    if (!loops.length) throw new Error(`markov${m[1] ? `:${m[1]}` : ""}: needs Groove MIDI's loops (togeda patterns fetch)${m[1] ? ` with style ${m[1]}` : ""}`);
    const next = new Map<string, string[]>(), starts: string[] = [];
    for (const l of loops) {
      const cells = l.rows.flatMap((b) => [0, 4, 8, 12].map((o) => b[drum].slice(o, o + 4)));
      starts.push(cells[0]);
      cells.forEach((c, i) => (next.get(c) ?? next.set(c, []).get(c)!).push(cells[(i + 1) % cells.length]));
    }
    let c = starts[Math.floor(rand() * starts.length)];
    return Array.from({ length: bars }, () => { let r = ""; for (let k = 0; k < 4; k++) { r += c; const opts = next.get(c) ?? starts; c = opts[Math.floor(rand() * opts.length)]; } return r; });
  }
  throw new Error(`no rhythm spec ${spec}: e5, e5+2, a332, n3+1, d5, comp:kick, ca30, turing:0.2, grid:funk, markov, or 16 steps like x...x...`);
}
/** Drum notes from one spec per part (kick, snare, hats; "-" or missing: none). */
export function algoNotes(specs: { kick?: string; snare?: string; hats?: string }, bars: number, seed = 1): NoteIn[] {
  const rows: Record<string, string[]> = {};
  const order: ("kick" | "snare" | "hats")[] = ["kick", "snare", "hats"];
  const get = (name: string) => rows[name] ?? Array(bars).fill(".".repeat(STEPS));
  // Complements last, so the parts they follow are made.
  for (const pass of [false, true]) for (const [i, name] of order.entries()) {
    const sp = specs[name];
    if (!sp || sp === "-" || sp.startsWith("comp:") !== pass) continue;
    rows[name] = algoRows(sp, bars, i as 0 | 1 | 2, seed, get);
  }
  const pitch = { kick: K, snare: S, hats: CH }, out: NoteIn[] = [];
  for (const name of order) (rows[name] ?? []).forEach((r, b) => { for (let s = 0; s < STEPS; s++) if (r[s] === "x") out.push({ pitch: pitch[name], at: b * 4 + s / 4, length: 0.25, velocity: s % 4 === 0 ? 105 : 85 }); });
  return out.sort((a, b) => a.at - b.at);
}

/**
 * A style's rhythm rules (Leo 2026-11-28, "for algos are they mapped to style somehow?", "yes"): from the
 * style's loops, per drum, which rule specs make its bars and how often, and how many bars no rule makes.
 * An electronic style Togeda writes itself (house, techno…) is its own rows.
 */
export function styleRules(style: string): { specs: [string, number][]; ruleShare: number; loops: number }[] {
  const d = DRUMS[style];
  if (d) {
    const role = (p: number) => (p === K ? 0 : p === S || p === CLAP || p === RIM ? 1 : p === CH || p === OH || p === RIDE ? 2 : -1);
    const rows = [".".repeat(16), ".".repeat(16), ".".repeat(16)];
    for (const [p, row] of Object.entries(d.grid)) { const r = role(Number(p)); if (r >= 0) rows[r] = [...rows[r]].map((c, i) => (c === "x" || row[i] !== "." ? "x" : ".")).join(""); }
    return rows.map((r) => ({ specs: [[r, 1]] as [string, number][], ruleShare: 1, loops: 0 }));
  }
  const loops = loopBars().filter((l) => l.style === style);
  if (loops.length < 4) throw new Error(`style ${style}: ${loops.length} loops to learn from (togeda patterns fetch; styles: ${[...new Set(loopBars().map((l) => l.style))].join(", ")}, or ${Object.keys(DRUMS).join(", ")})`);
  const specs: string[] = [];
  for (let k = 1; k <= 16; k++) for (let r = 0; r < 16; r++) specs.push(`e${k}+${r}`);
  for (let n = 2; n <= 8; n++) for (let o = 0; o < n; o++) specs.push(`n${n}+${o}`);
  for (const a of ["332", "3322", "3332", "33334", "323", "233", "2332", "3223"]) for (let r = 0; r < 16; r++) specs.push(`a${a}+${r}`);
  const byRow = new Map<string, string>();
  for (const sp of specs) { const r = algoRows(sp, 1, 0, 1, () => [])[0]; if (!byRow.has(r)) byRow.set(r, sp); }
  return [0, 1, 2].map((d2) => {
    const count = new Map<string, number>();
    let made = 0, bars = 0;
    for (const l of loops) for (const b of l.rows) { bars++; const sp = byRow.get(b[d2]) ?? (b[d2].includes("x") ? null : "-"); if (sp) { made++; count.set(sp, (count.get(sp) ?? 0) + 1); } }
    return { specs: [...count].sort((x, y) => y[1] - x[1]).map(([sp, n]) => [sp, n / Math.max(1, made)] as [string, number]), ruleShare: made / Math.max(1, bars), loops: loops.length };
  });
}
/** Per drum, a spec drawn the way the style plays it: one of its rules by their share, else (as often as its bars aren't rule-made) its Markov chain. */
export function styleSpecs(style: string, seed: number): { kick: string; snare: string; hats: string } {
  const rules = styleRules(style), rand = seeded(seed * 31 + 7);
  const pick = (d: number) => {
    const r = rules[d];
    // The style's common rules only (5% or more of its rule-made bars; "no part" only when that's the usual).
    const common = r.specs.filter(([sp, w]) => w >= 0.05 && (sp !== "-" || w >= 0.5));
    const total = common.reduce((a, [, w]) => a + w, 0);
    if (!common.length || (rand() >= Math.min(1, r.ruleShare * 1.3) && r.loops >= 8)) return r.loops >= 8 ? `markov:${style}` : common[0]?.[0] ?? "-";
    let x = rand() * total;
    for (const [sp, w] of common) { if ((x -= w) <= 0) return sp; }
    return common[0][0];
  };
  // Hats left out are mostly quiet ones the fingerprints skip (ghost strokes), not a style with none.
  const hats = pick(2);
  return { kick: pick(0), snare: pick(1), hats: hats === "-" && rules[2].loops >= 8 ? `markov:${style}` : hats };
}

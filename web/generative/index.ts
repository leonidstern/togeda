// Togeda's generative side (Leo 2026-11-28, "add algos and midi patterns too, we need to add it all as
// generative side thing so easy to fill or clean"): one registry of pattern sources. A source is a module
// with its name, licence and credit, what it offers (list), how it makes notes, and, when it has data to
// download, how to fill and clean it. Adding a source is one module and one line in SOURCES below.
import { algoNotes, styleSpecs } from "./algos";
import { applyFeel, cleanSet, EGMD_CREDIT, feelOf, fetchExpanded, fetchGroove, GMD_CREDIT, grooveNotes, groovePatterns, indexRepeats, loopBars, setSize } from "./groove";
import { rulePatterns, ruleNotes } from "./rules";
import { bassFromKick, euclidArp, kickSteps, motifMelody } from "./pitched";
export { arrangeSong, FORMS, parseForm } from "./arrange";
export { vary, type Vary } from "./vary";
import { buildLean, leanPatterns } from "./lean";
import { existsSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import { DATA_DIR } from "./groove";
import { fitTime, TIME_44, timeOf, type Key, type NoteIn, type Pattern, type Time } from "./common";
export { timeOf, type Time };

export type { Key, NoteIn, Pattern };
export type Source = {
  id: string; name: string; licence: string; credit: string | null; what: string;
  /** Whether its data is on this computer (rules and algorithms always are). */
  here(): boolean; size(): number;
  list(): Pattern[];
  fill?(): Promise<string>; clean?(): string;
};
const DRUMMER_SETS = (id: "groove-midi" | "e-gmd"): Pick<Source, "here" | "size" | "list" | "clean"> => ({
  here: () => groovePatterns().some((p) => p.source === id), size: () => setSize(id),
  list: () => groovePatterns().filter((p) => p.source === id), clean: () => cleanSet(id),
});
export const SOURCES: Source[] = [
  { id: "rules", name: "Togeda rules", licence: "Togeda's own", credit: null, what: "electronic drums by genre (fill, build, drop, break), basslines, chords, stabs, arps in the key",
    here: () => true, size: () => 0, list: rulePatterns },
  { id: "algos", name: "Rhythm algorithms", licence: "Togeda's own", credit: null, what: "Euclidean, additive, every n, deep, complement, cellular automata, Turing machine, probability grids, Markov, styles learned from the drummers' loops",
    here: () => true, size: () => 0, list: () => rulePatterns().filter((p) => p.name === "algo") },
  { id: "lean", name: "Lean drummers", licence: "CC BY 4.0", credit: GMD_CREDIT, what: "the drummers' sets distilled: loops no rule makes and distinct fills, notes inside, a few MB; built from groove-midi and e-gmd, kept when they're cleaned",
    here: () => leanPatterns().length > 0, size: () => { try { return statSync(join(DATA_DIR, "lean.json")).size; } catch { return 0; } }, list: leanPatterns,
    fill: async () => buildLean(), clean: () => { const f = join(DATA_DIR, "lean.json"), had = existsSync(f); rmSync(f, { force: true }); return had ? "lean: removed from this computer" : "lean: wasn't here"; } },
  { id: "groove-midi", name: "Groove MIDI", licence: "CC BY 4.0", credit: GMD_CREDIT, what: "10 drummers' real grooves and fills (rock, funk, jazz, hip-hop, latin…), 3 MB",
    ...DRUMMER_SETS("groove-midi"), fill: async () => `${await fetchGroove()}\n${indexRepeats()}` },
  { id: "e-gmd", name: "Expanded Groove MIDI", licence: "CC BY 4.0", credit: EGMD_CREDIT, what: "the same drummers mapped for 43 kits (808, 909, acoustic…), distinct takes only, about 40 MB",
    ...DRUMMER_SETS("e-gmd"), fill: async () => `${await fetchExpanded()}\n${indexRepeats()}` },
];
export const source = (id: string) => SOURCES.find((s) => s.id === id);
/** Every pattern the sources on this computer offer ("algo" once, from rules). */
export function allPatterns(): Pattern[] {
  return SOURCES.filter((s) => s.id !== "algos" && s.here()).flatMap((s) => s.list());
}
export type PlaceOptions = { bars: number; key: Key; time?: Time; from?: number; loop?: boolean; seed?: number; drums?: NoteIn[]; hits?: number; rotate?: number;
  algo?: { kick?: string; snare?: string; hats?: string; style?: string }; feel?: string; amount?: number };
/**
 * A pattern's notes and the credits they need: rules and algorithms make them, the drummers' sets read
 * their takes (a span, or the take's main loop repeated); a feel lays a take's timing and accents on top.
 */
export function makeNotes(p: Pattern, o: PlaceOptions): { notes: NoteIn[]; credits: string[]; chosen?: Record<string, string> } {
  const credits: string[] = p.credit ? [`${p.name}: ${p.credit}`] : [];
  let notes: NoteIn[];
  let chosen: Record<string, string> | undefined;
  if (p.name === "algo") {
    const st = o.algo?.style ? styleSpecs(o.algo.style.toLowerCase(), o.seed ?? 1, loopBars) : null;
    chosen = { kick: o.algo?.kick ?? st?.kick ?? "e4", snare: o.algo?.snare ?? st?.snare ?? "e2+4", hats: o.algo?.hats ?? st?.hats ?? "n2" };
    notes = algoNotes(chosen, o.bars, o.seed ?? 1, loopBars, o.time ?? TIME_44);
    if (st && !rulePatterns().some((r) => r.name === o.algo!.style)) credits.push(`algo --style ${o.algo!.style}: kick ${chosen.kick}, snare ${chosen.snare}, hats ${chosen.hats} (learned from ${GMD_CREDIT.split(",")[0]} loops)`);
  } else if (p.name === "bass-on-kick" || p.name === "bass-in-gaps") {
    if (!o.drums?.length) throw new Error(`${p.name} follows a kick: put drums on the Drums track at those bars, or say --with <genre>`);
    notes = bassFromKick(kickSteps(o.drums, o.bars), o.key, p.name === "bass-on-kick" ? "on" : "gaps");
  } else if (p.name === "arp-euclid") {
    notes = euclidArp(o.bars, o.key, o.hits ?? 5, o.rotate ?? 0);
  } else if (p.name === "melody") {
    notes = motifMelody(o.bars, o.key, o.seed ?? 1);
  } else if (p.notes) {
    // Notes kept inside (lean): its unit played again to fill the bars.
    notes = [];
    for (let b = 0; b < o.bars; b += p.bars) for (const [pitch, at, length, velocity] of p.notes) if (b * 4 + at < o.bars * 4) notes.push({ pitch, at: b * 4 + at, length, velocity });
  } else if (p.file && o.loop) {
    if (!p.loop) throw new Error(`${p.name} has no repeating loop (a fill, or played freely); place it whole`);
    const unit = grooveNotes(p, p.loop.bars, p.loop.at);
    notes = [];
    for (let b = 0; b < o.bars; b += p.loop.bars) for (const x of unit) if (b * 4 + x.at < o.bars * 4) notes.push({ ...x, at: b * 4 + x.at });
  } else notes = p.file ? grooveNotes(p, o.bars, o.from ?? 1) : ruleNotes(p.name, o.bars, o.key);
  // Everything but the algorithms (which make their own steps) is written in 4/4 16ths: fitted to the time.
  if (p.name !== "algo" && o.time) notes = fitTime(notes, o.bars, o.time);
  if (o.feel) {
    const want = o.feel.toLowerCase(), takes = groovePatterns();
    if (!takes.length) throw new Error("--feel needs the drummers' takes: togeda patterns fill groove-midi");
    const take = takes.find((x) => x.name.toLowerCase() === want) ?? takes.find((x) => !x.fill && (x.style === want || x.tags.some((t) => t.toLowerCase().includes(want))));
    if (!take) throw new Error(`no take or style ${o.feel}`);
    notes = applyFeel(notes, feelOf(take), o.amount ?? 1);
    credits.push(`feel of ${take.name}: ${take.credit}`);
  }
  return { notes, credits, chosen };
}
export { indexRepeats };

/**
 * The drummer loop nearest a groove (Leo 2026-11-28, "do recs" 3): rows of 16 steps for kick, snare and hats
 * (as togeda music hears a reference), against every loop here (lean's, then the full sets'): the fewest
 * differing steps, kick and snare counting double. Null with no loops fetched.
 */
export function nearestLoop(rows: [string, string, string]): { pattern: Pattern; distance: number } | null {
  const cand = allPatterns().filter((p) => (p.loop || (p.source === "lean" && !p.fill)) && p.kind === "drums");
  let best: { pattern: Pattern; distance: number } | null = null;
  for (const p of cand) {
    const key = p.loop?.key ?? leanKey(p);
    if (!key) continue;
    const bar = key.split("/")[0].split("|");
    let d = 0;
    for (let k = 0; k < 3; k++) for (let i = 0; i < 16; i++) if ((bar[k]?.[i] === "x") !== (rows[k][i] !== ".")) d += k < 2 ? 2 : 1;
    if (!best || d < best.distance) best = { pattern: p, distance: d };
  }
  return best;
}
/** A lean loop's first bar as rows, from its notes. */
function leanKey(p: Pattern): string | null {
  if (!p.notes) return null;
  const rows = [Array(16).fill("."), Array(16).fill("."), Array(16).fill(".")];
  for (const [pitch, at, , v] of p.notes) {
    if (at >= 4 || v < 40) continue;
    const r = pitch === 36 || pitch === 35 ? 0 : [37, 38, 39, 40].includes(pitch) ? 1 : [42, 44, 46, 51, 53].includes(pitch) ? 2 : -1;
    if (r >= 0) rows[r][Math.round(at * 4) % 16] = "x";
  }
  return rows.map((r) => r.join("")).join("|");
}

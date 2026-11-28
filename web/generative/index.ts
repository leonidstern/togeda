// Togeda's generative side (Leo 2026-11-28, "add algos and midi patterns too, we need to add it all as
// generative side thing so easy to fill or clean"): one registry of pattern sources. A source is a module
// with its name, licence and credit, what it offers (list), how it makes notes, and, when it has data to
// download, how to fill and clean it. Adding a source is one module and one line in SOURCES below.
// Togeda's own generators (rules, algorithms, arrange, arrange --like) were removed (Leo 2026-11-28,
// "generators version suck probably lets deprecate them", "remove recs"): the agent writes the parts (score
// files); what's left is material played by people (the drummers' takes, parts saved by hand) and helpers.
import { existsSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import { fitTime, timeOf, type Key, type NoteIn, type Pattern, type Time } from "./common";
import { applyFeel, cleanSet, DATA_DIR, EGMD_CREDIT, feelFrom, fetchExpanded, fetchGroove, GMD_CREDIT, grooveNotes, groovePatterns, indexRepeats, setSize, takeGm } from "./groove";
import { pieceOf } from "./score";
import { buildLean, leanPatterns } from "./lean";
import { savedNotes, savedPattern, savedPatterns, type Saved } from "./saved";
export { vary, type Vary } from "./vary";
export * as score from "./score";
export { removeSaved, savePart, savedPatterns } from "./saved";
export { timeOf, type Time };

export type { Key, NoteIn, Pattern };
export type Source = {
  id: string; name: string; licence: string; credit: string | null; what: string;
  /** Whether its data is on this computer. */
  here(): boolean; size(): number;
  list(): Pattern[];
  fill?(): Promise<string>; clean?(): string;
};
const DRUMMER_SETS = (id: "groove-midi" | "e-gmd"): Pick<Source, "here" | "size" | "list" | "clean"> => ({
  here: () => groovePatterns().some((p) => p.source === id), size: () => setSize(id),
  list: () => groovePatterns().filter((p) => p.source === id), clean: () => cleanSet(id),
});
export const SOURCES: Source[] = [
  { id: "lean", name: "Lean drummers", licence: "CC BY 4.0", credit: GMD_CREDIT, what: "the drummers' sets distilled: each distinct loop and fill, notes inside, a few MB; built from groove-midi and e-gmd, kept when they're cleaned",
    here: () => leanPatterns().length > 0, size: () => { try { return statSync(join(DATA_DIR, "lean.json")).size; } catch { return 0; } }, list: leanPatterns,
    fill: async () => buildLean(), clean: () => { const f = join(DATA_DIR, "lean.json"), had = existsSync(f); rmSync(f, { force: true }); return had ? "lean: removed from this computer" : "lean: wasn't here"; } },
  { id: "saved", name: "Saved parts", licence: "yours", credit: null, what: "parts you or an agent wrote by hand, kept with togeda groove save: played again (following the chords) or as a --feel",
    here: () => savedPatterns().length > 0, size: () => 0, list: savedPatterns },
  { id: "groove-midi", name: "Groove MIDI", licence: "CC BY 4.0", credit: GMD_CREDIT, what: "10 drummers' real grooves and fills (rock, funk, jazz, hip-hop, latin…), 3 MB",
    ...DRUMMER_SETS("groove-midi"), fill: async () => `${await fetchGroove()}\n${indexRepeats()}` },
  { id: "e-gmd", name: "Expanded Groove MIDI", licence: "CC BY 4.0", credit: EGMD_CREDIT, what: "the same drummers mapped for 43 kits (808, 909, acoustic…), distinct takes only, about 40 MB",
    ...DRUMMER_SETS("e-gmd"), fill: async () => `${await fetchExpanded()}\n${indexRepeats()}` },
];
export const source = (id: string) => SOURCES.find((s) => s.id === id);
/** Every pattern the sources on this computer offer. */
export function allPatterns(): Pattern[] {
  return SOURCES.filter((s) => s.here()).flatMap((s) => s.list());
}
export type PlaceOptions = { bars: number; key: Key; time?: Time; from?: number; loop?: boolean; feel?: string; amount?: number };
/**
 * A pattern's notes and the credits they need: the drummers' sets read their takes (a span, or the take's main
 * loop repeated), lean and saved parts play their notes again (a saved pitched part moves with the chords); a
 * feel lays a take's (or saved part's) timing and accents on top.
 */
export function makeNotes(p: Pattern, o: PlaceOptions): { notes: NoteIn[]; credits: string[] } {
  const credits: string[] = p.credit ? [`${p.name}: ${p.credit}`] : [];
  let notes: NoteIn[];
  if (p.source === "saved") {
    notes = savedNotes(p as Saved, o.bars, o.key);
  } else if (p.notes) {
    // Notes kept inside (lean, or any notes handed in): its unit played again to fill the bars.
    notes = [];
    for (let b = 0; b < o.bars; b += p.bars) for (const [pitch, at, length, velocity] of p.notes) if (b * 4 + at < o.bars * 4) notes.push({ pitch, at: b * 4 + at, length, velocity });
  } else if (p.file && o.loop) {
    if (!p.loop) throw new Error(`${p.name} has no repeating loop (a fill, or played freely); place it whole`);
    const unit = grooveNotes(p, p.loop.bars, p.loop.at);
    notes = [];
    for (let b = 0; b < o.bars; b += p.loop.bars) for (const x of unit) if (b * 4 + x.at < o.bars * 4) notes.push({ ...x, at: b * 4 + x.at });
  } else if (p.file) notes = grooveNotes(p, o.bars, o.from ?? 1);
  else throw new Error(`${p.name}: no notes`);
  // Written in 4/4 16ths: fitted to the project's time.
  if (o.time) notes = fitTime(notes, o.bars, o.time);
  if (o.feel) { const f = withFeel(notes, o.feel, { amount: o.amount }); notes = f.notes; credits.push(...f.credits); }
  return { notes, credits };
}
/** The drum piece a feel is read for: kick, snare (clap, rim), hat (open, ride, shaker), or all. */
export type FeelPiece = "kick" | "snare" | "hat" | "all";
const PIECE_OF: Record<string, FeelPiece> = { kick: "kick", snare: "snare", clap: "snare", rim: "snare", hat: "hat", openhat: "hat", ride: "hat", shaker: "hat" };
const inPiece = (piece: FeelPiece) => (p: number) => piece === "all" || PIECE_OF[pieceOf(p)] === piece;
/**
 * A drummer's (or a saved part's) feel laid on notes someone wrote: each piece of a General MIDI kit takes that
 * piece's feel; a one-sound track (as: kick, snare or hat) takes its piece's; anything else the whole part's.
 * Re-centred on the grid, `amount` of it (0-1). The take is a name (gmd-…, egmd-…, lean-…, a saved part) or a style.
 */
export function withFeel(notes: NoteIn[], take: string, o: { amount?: number; as?: FeelPiece } = {}): { notes: NoteIn[]; credits: string[]; from: string } {
  const want = take.toLowerCase(), saved = savedPattern(take);
  const p: Pattern | undefined = saved ?? allPatterns().find((x) => x.name.toLowerCase() === want) ?? groovePatterns().find((x) => !x.fill && (x.style === want || x.tags.some((t) => t.toLowerCase().includes(want))));
  if (!p) throw new Error(`no take, saved part or style "${take}"${groovePatterns().length ? "" : " (togeda patterns fill groove-midi for the drummers)"}`);
  const source = p.notes ? p.notes.map(([pitch, at, , velocity]) => ({ pitch, at, velocity })) : p.file ? takeGm(p) : [];
  const amount = o.amount ?? 1, cache = new Map<FeelPiece, ReturnType<typeof feelFrom>>();
  const feel = (piece: FeelPiece) => { if (!cache.has(piece)) { const f = feelFrom(source, inPiece(piece)); cache.set(piece, f.notes ? f : feelFrom(source)); } return cache.get(piece)!; };
  const gm = notes.some((n) => [35, 36, 38, 40, 42, 44, 46].includes(Number(n.pitch))) && new Set(notes.map((n) => Number(n.pitch))).size > 1;
  const out = notes.map((n) => {
    const piece: FeelPiece = o.as ?? (gm ? PIECE_OF[pieceOf(Number(n.pitch))] ?? "all" : "all");
    return applyFeel([n], feel(piece), amount)[0];
  });
  return { notes: out, credits: p.credit ? [`feel of ${p.name}: ${p.credit}`] : [], from: p.name };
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

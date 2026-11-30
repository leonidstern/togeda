// The Plan (Leo 2026-11-30, "show me built version" on the Plan row mockup, recs 1-5 after the critics): the
// person's intent for the song in words, kept in the project's meta `scorePlan` beside the score plan agents
// already write (chords, energy, cues; ../../generative/score.ts). The Plan row under the ruler draws it
// (./planEdit.ts) and agents read it (`togeda plan`, `togeda check`):
// - tension: the energy marks, a level 0-10 from a bar on, or a build over some bars (one line you drag)
// - vibes: a few words per section (a section is the project's own marker), keyed by the marker's id
// - marks: what changes at a bar ("hats in"), shown only where written
// - phrase: the phrase length in bars (8, 16 or 32; 4 for short loops): sections, marks and asks snap to it
// - locks: bars agents leave alone ("Locked from Claude"; `togeda` refuses an agent's edit there)
// - heard: what the mix did when an agent last checked (`togeda check`): tension per bar and each mark heard or not
// - examples: bars the person marked "This Is What <word> Means" (Leo 2026-11-30, "do recs" on teaching words):
//   `togeda words` measures them into the person's taste folder and `check` holds sections with that word to it
// The Words list (rec 3) lives in the project's Notes, not here: a "Words" line, then "word: what it means" lines
// (`notesWords`), read before every ask.
// Pure apart from `writePlan`.
import type { Model } from "./model";

// ---------- Energy (tension) ----------

export type EnergyMark = { from: number; to?: number; level: number | "build" };
const LEVEL_WORDS: Record<string, number> = { silent: 0, low: 2, quiet: 2, break: 3, mid: 5, high: 8, drop: 9, peak: 10, full: 10 };
/** "1=2 3=4 5-8=build 9=9 12=8 22=2": a level 0-10 from a bar (until the next), or a build over some bars (low, mid, high, peak work too). */
export function parseEnergy(text: string): EnergyMark[] {
  return text.split(/[\s,]+/).filter(Boolean).map((t) => {
    const m = /^(\d+)(?:-(\d+))?=([a-z]+|\d+(?:\.\d+)?)$/i.exec(t);
    if (!m) throw new Error(`--energy: "${t}" is <bar>=<0-10> or <bar>-<bar>=build`);
    const w = m[3].toLowerCase(), level = w === "build" || w === "rise" ? "build" : /^\d/.test(w) ? Number(w) : LEVEL_WORDS[w];
    if (level === undefined || (typeof level === "number" && (level < 0 || level > 10))) throw new Error(`--energy: "${t}": a level 0-10, build, or ${Object.keys(LEVEL_WORDS).join(", ")}`);
    return { from: Number(m[1]), ...(m[2] ? { to: Number(m[2]) } : {}), level } as EnergyMark;
  }).sort((a, b) => a.from - b.from);
}
/**
 * Each bar's energy (index 0 is bar 1) for `bars` bars: a level holds until the next mark; a build climbs from
 * the level before it to the level after it, its last bar just under where it lands. `build[i]` marks a build's bars.
 */
export function energyBars(marks: EnergyMark[], bars: number): { level: number[]; build: boolean[] } {
  const level: number[] = Array(bars).fill(NaN), build: boolean[] = Array(bars).fill(false);
  let cur = marks.find((m) => m.level !== "build")?.level as number | undefined ?? 5;
  for (let b = 1; b <= bars; b++) {
    const here = [...marks].reverse().find((m) => m.from <= b && (m.to === undefined || m.level !== "build" || b <= m.to));
    if (here && here.level !== "build") { cur = here.level; level[b - 1] = cur; continue; }
    if (here && here.level === "build") {
      const end = here.to ?? here.from, after = marks.find((m) => m.from > end && m.level !== "build")?.level as number | undefined ?? 9;
      const before = [...marks].reverse().find((m) => m.from < here.from && m.level !== "build")?.level as number | undefined ?? Math.min(cur, after - 3);
      const n = end - here.from + 1, i = b - here.from + 1;
      level[b - 1] = Math.round((before + ((after - before) * i) / (n + 1)) * 10) / 10;
      build[b - 1] = true;
      if (b === end) cur = level[b - 1];
      continue;
    }
    level[b - 1] = cur;
  }
  return { level, build };
}
/** The plan's sections: runs of bars at one level (or one build), with their level and kind. */
export function energySections(marks: EnergyMark[], bars: number): { from: number; to: number; level: number; kind: "level" | "build" }[] {
  const { level, build } = energyBars(marks, bars), out: { from: number; to: number; level: number; kind: "level" | "build" }[] = [];
  const starts = new Set(marks.map((m) => m.from));
  for (let b = 1; b <= bars; b++) {
    const last = out[out.length - 1];
    if (last && !starts.has(b) && build[b - 1] === (last.kind === "build")) { last.to = b; if (last.kind === "build") last.level = level[b - 1]; continue; }
    out.push({ from: b, to: b, level: level[b - 1], kind: build[b - 1] ? "build" : "level" });
  }
  return out;
}


// ---------- The page's part ----------

export type PlanMark = { bar: number; text: string };
/** Bars agents leave alone: `from` to `to`, both 1-based and inclusive. */
export type PlanLock = { from: number; to: number };
/** What an agent's `togeda check` heard: tension per bar (index 0 is bar 1; null where silent), marks heard by bar. */
export type PlanHeard = { tension: (number | null)[]; marks: Record<string, boolean>; at: number; kind?: string };
/** Bars that show what a word means to the person (both 1-based, inclusive); the word in lower case. */
export type PlanExample = { word: string; from: number; to: number };
/**
 * What the row's one line means (Leo 2026-11-30, "do recs": rec 7 with 1-4, "what else except tension"): the person
 * picks it per project (Space and Novelty dropped: Leo "can be less?", pick A), 0-10 from the low word to the high one, and `check --mix` hears the same thing. Stored as
 * `line`; the points stay in `energy` (a new kind keeps the shape, only what it means changes).
 */
export const LINES = {
  tension: { label: "Tension", low: "calm", high: "intense", heard: "loudness and hits" },
  density: { label: "Density", low: "sparse", high: "busy", heard: "hits a second" },
  brightness: { label: "Brightness", low: "dark", high: "bright", heard: "brightness" },
} as const;
export type LineKind = keyof typeof LINES;
export const LINE_KINDS = Object.keys(LINES) as LineKind[];
export const lineKind = (v: unknown): LineKind => (typeof v === "string" && v in LINES ? v as LineKind : "tension");
export type PlanExtra = { vibes: Record<string, string>; marks: PlanMark[]; phrase: number; locks: PlanLock[]; heard: PlanHeard | null; examples: PlanExample[]; line: LineKind };
export const PHRASES = [4, 8, 16, 32] as const;
export const DEFAULT_PHRASE = 16;

/** The page's fields of a stored plan (anything unexpected left out). */
export function readExtra(v: unknown): PlanExtra {
  const p = (v && typeof v === "object" ? v : {}) as Record<string, unknown>;
  const vibes: Record<string, string> = {};
  if (p.vibes && typeof p.vibes === "object") for (const [k, w] of Object.entries(p.vibes as Record<string, unknown>)) if (typeof w === "string" && w.trim()) vibes[k] = w.trim().slice(0, 60);
  const marks = Array.isArray(p.marks) ? (p.marks as PlanMark[]).filter((m) => Number.isInteger(m?.bar) && m.bar >= 1 && typeof m.text === "string" && m.text.trim())
    .map((m) => ({ bar: m.bar, text: m.text.trim().slice(0, 60) })).sort((a, b) => a.bar - b.bar) : [];
  const phrase = PHRASES.includes(p.phrase as never) ? (p.phrase as number) : DEFAULT_PHRASE;
  const locks = Array.isArray(p.locks) ? (p.locks as PlanLock[]).filter((l) => Number.isInteger(l?.from) && Number.isInteger(l?.to) && l.from >= 1 && l.to >= l.from)
    .map((l) => ({ from: l.from, to: l.to })).sort((a, b) => a.from - b.from) : [];
  const h = p.heard as Partial<PlanHeard> | undefined;
  const heard = h && Array.isArray(h.tension) && typeof h.at === "number"
    ? { tension: h.tension.map((x) => (typeof x === "number" && Number.isFinite(x) ? x : null)), marks: h.marks && typeof h.marks === "object" ? { ...h.marks } as Record<string, boolean> : {}, at: h.at } : null;
  const examples = Array.isArray(p.examples) ? (p.examples as PlanExample[]).filter((x) => typeof x?.word === "string" && wordOf(x.word) && Number.isInteger(x.from) && Number.isInteger(x.to) && x.from >= 1 && x.to >= x.from)
    .map((x) => ({ word: wordOf(x.word), from: x.from, to: x.to })) : [];
  return { vibes, marks, phrase, locks: mergeLocks(locks), heard, examples, line: lineKind(p.line) };
}

/** A word as kept: trimmed, lower case, at most 40 characters ("Driving " and "driving" are one word). */
export const wordOf = (w: string) => w.trim().toLowerCase().replace(/\s+/g, " ").slice(0, 40);
/** Adds an example of a word (the same bars again replace it). */
export function addExample(list: PlanExample[], word: string, from: number, to: number): PlanExample[] {
  const w = wordOf(word);
  return [...list.filter((x) => !(x.word === w && x.from === from && x.to === to)), { word: w, from, to }].sort((a, b) => a.from - b.from || a.word.localeCompare(b.word));
}

/**
 * The Words list in the project's Notes (rec 3): from a line that is just "Words" (or "Words:", "## Words") to the
 * next blank line, each "word: what it means" (a leading "-" or "•" is fine). What the person means by each word,
 * read by agents before every ask.
 */
export function notesWords(notes: string): { word: string; means: string }[] {
  const lines = notes.split(/\r?\n/), at = lines.findIndex((l) => /^\s*(#+\s*)?words\s*:?\s*$/i.test(l));
  if (at < 0) return [];
  const out: { word: string; means: string }[] = [];
  for (const l of lines.slice(at + 1)) {
    if (!l.trim()) { if (out.length) break; continue; }
    const m = /^\s*(?:[-•*]\s*)?([^:]{1,40}):\s*(.+)$/.exec(l);
    if (m && wordOf(m[1])) out.push({ word: wordOf(m[1]), means: m[2].trim() });
  }
  return out;
}

/** Overlapping or touching locks joined. */
export function mergeLocks(ls: PlanLock[]): PlanLock[] {
  const out: PlanLock[] = [];
  for (const l of [...ls].sort((a, b) => a.from - b.from)) {
    const last = out[out.length - 1];
    if (last && l.from <= last.to + 1) last.to = Math.max(last.to, l.to);
    else out.push({ ...l });
  }
  return out;
}
/** `ls` with bars `from`-`to` locked (on) or unlocked (off). */
export function setLock(ls: PlanLock[], from: number, to: number, on: boolean): PlanLock[] {
  if (on) return mergeLocks([...ls, { from, to }]);
  const out: PlanLock[] = [];
  for (const l of ls) {
    if (l.to < from || l.from > to) { out.push(l); continue; }
    if (l.from < from) out.push({ from: l.from, to: from - 1 });
    if (l.to > to) out.push({ from: to + 1, to: l.to });
  }
  return out;
}
/** The locks that bars `from`-`to` touch. */
export const locksIn = (ls: PlanLock[], from: number, to: number) => ls.filter((l) => l.from <= to && l.to >= from);

/** The plan has nothing in it (no chords, energy, cues or any of the page's fields). */
export function planEmpty(v: unknown): boolean {
  const p = (v && typeof v === "object" ? v : {}) as Record<string, unknown>, x = readExtra(v);
  const any = (k: string) => Array.isArray(p[k]) && (p[k] as unknown[]).length > 0;
  return !any("chords") && !any("energy") && !any("cues") && !Object.keys(x.vibes).length && !x.marks.length && !x.locks.length && !x.examples.length
    && (p.phrase === undefined || x.phrase === DEFAULT_PHRASE) && x.line === "tension";
}

/** The whole stored plan as plain JSON (chords and cues kept as they are). */
export const storedPlan = (m: Model): Record<string, unknown> => {
  const v = m.meta.get("scorePlan");
  return v && typeof v === "object" ? JSON.parse(JSON.stringify(v)) as Record<string, unknown> : {};
};
/** The page's view of the plan: the line's marks (of the kind picked) and its own fields. */
export type PagePlan = PlanExtra & { energy: EnergyMark[] };
/**
 * Each kind keeps its own points (critics' rec 2, Leo 2026-11-30): Tension in `energy` (the score plan's, which
 * `check` reads), the others in `lines.<kind>`. Switching kinds swaps the line; nothing is relabeled.
 */
export function setLinePoints(q: Record<string, unknown>, kind: LineKind, e: EnergyMark[]) {
  if (kind === "tension") { q.energy = e; return; }
  const ls = { ...((q.lines && typeof q.lines === "object" ? q.lines : {}) as Record<string, unknown>) };
  if (e.length) ls[kind] = e; else delete ls[kind];
  if (Object.keys(ls).length) q.lines = ls; else delete q.lines;
}
export function readPagePlan(m: Model): PagePlan {
  const v = storedPlan(m), kind = lineKind(v.line), e = kind === "tension" ? v.energy : ((v.lines ?? {}) as Record<string, unknown>)[kind];
  const energy = Array.isArray(e) ? (e as EnergyMark[]).filter((x) => typeof x?.from === "number" && (x.level === "build" || (typeof x.level === "number" && x.level >= 0 && x.level <= 10))).sort((a, b) => a.from - b.from) : [];
  return { ...readExtra(v), energy };
}
/** Changes the stored plan (one commit); an empty plan is removed. */
export function writePlan(m: Model, change: (p: Record<string, unknown>) => void) {
  const p = storedPlan(m);
  change(p);
  if (planEmpty(p)) { if (m.meta.get("scorePlan") !== undefined) m.meta.delete("scorePlan"); }
  else m.meta.set("scorePlan", JSON.parse(JSON.stringify(p)) as never);
  m.doc.commit();
}

/**
 * Phrase lines counted from each section's start (critics' rec 6, Leo 2026-11-30): a section starting at bar 5
 * with phrases of 8 has lines at 5, 13, … until the next section. `starts` are the sections' first bars.
 */
export function phraseFloorIn(bar: number, starts: number[], phrase: number): number {
  const s0 = Math.max(1, ...starts.filter((s) => s <= bar));
  return s0 + Math.floor((bar - s0) / phrase) * phrase;
}
/** The next phrase line (from sections) at or after `bar`. */
export function phraseCeilIn(bar: number, starts: number[], phrase: number): number {
  const f = phraseFloorIn(bar, starts, phrase);
  if (f === bar) return bar;
  const next = starts.filter((s) => s > bar);
  return Math.min(f + phrase, ...next);
}
/** The next phrase line at or after `bar` (1-based; lines at 1, 1+phrase, …). */
export const phraseCeil = (bar: number, phrase: number) => 1 + Math.ceil((bar - 1) / phrase) * phrase;
export const phraseFloor = (bar: number, phrase: number) => 1 + Math.floor((bar - 1) / phrase) * phrase;

/** Bars where the heard tension sits a level and a half or more under (or over) the plan: runs, for the amber. */
export function misses(levels: number[], heard: PlanHeard | null, min = 1.5): { from: number; to: number; plan: number; heard: number }[] {
  if (!heard) return [];
  const out: { from: number; to: number; plan: number; heard: number }[] = [];
  for (let b = 1; b <= levels.length; b++) {
    const want = levels[b - 1], got = heard.tension[b - 1];
    const off = Number.isFinite(want) && got !== null && got !== undefined && Math.abs(want - got) >= min;
    const last = out[out.length - 1];
    if (!off) continue;
    if (last && last.to === b - 1) { last.to = b; last.plan = Math.max(last.plan, want); last.heard = Math.round(((last.heard * (b - last.from)) + (got as number)) / (b - last.from + 1) * 10) / 10; }
    else out.push({ from: b, to: b, plan: want, heard: got as number });
  }
  return out;
}

/** A lock's ticks: from the start of `from` to the start of the bar after `to`. */
export function lockTicks(m: Model, l: PlanLock): { s: number; e: number } {
  const map = m.tempoMap();
  return { s: map.tickOfBar(l.from - 1), e: map.tickOfBar(l.to) };
}
/**
 * What sits in the locked bars, as one string: the clips that reach into them (all of each clip) and the
 * automation points inside them. Two prints that differ mean something in those bars changed (`togeda` refuses
 * an agent's run that changes one; the person still edits them in the window).
 */
export function lockedPrint(m: Model, locks: PlanLock[]): string {
  if (!locks.length) return "";
  const ranges = locks.map((l) => lockTicks(m, l)), map = m.tempoMap();
  const inside = (s: number, e: number) => ranges.some((r) => s < r.e && e > r.s);
  const clips = m.clips().filter((c) => inside(c.span.s, m.clipEnd(c, map))).map((c) => JSON.stringify(c)).sort();
  const auto = [...m.autoLanes()].map(([k, l]) => `${k}:${l.pts.filter((p) => inside(p.tick, p.tick + 1)).map((p) => `${p.tick}=${p.v}/${p.sub}`).join(",")}`).sort();
  return `${clips.join("\n")}\n${auto.join("\n")}`;
}

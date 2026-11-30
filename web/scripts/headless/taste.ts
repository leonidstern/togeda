// The taste ear (Leo 2026-11-28, "do recs as well"): what an agent should hear before it judges a song.
// togeda-render's `music` (and `ear` on a project's own bars) measures each bar: loudness, brightness and
// hits in 16 steps, onsets a second in three bands, band levels, noise, width, Foote novelty over a
// bar-by-bar self-similarity, runs where nothing changes and stretches that copy earlier bars. This file
// turns that into words: listening notes (`togeda listen`), monotony and surprise, transitions and ear
// candy at each section change, named taste profiles (a label, an album, a playlist: each song's numbers
// and their ranges, ~/.togeda/taste/<name>.json) and a small model learned from Keep and Revert. All of it
// stays on this computer; no models or services from outside.
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";

export type EarBar = { db: number[]; bright: number[]; hit: number[]; steps: string[]; on: number[]; band: number[]; flat: number; level: number; width: number };
import { vibeMeasures, vibeOf, type Vibe } from "./vibe";

export type Ear = {
  bars: EarBar[]; novelty: number[]; novelty2?: number[]; novelty8?: number[]; prev: number[];
  still: { fromBar: number; toBar: number; most: number }[]; copies: { fromBar: number; toBar: number; sameAsBar: number; lag: number }[];
  /** Each band's onsets against the bars' quarters: median ms ahead (-) or behind (+); low, mids, top. */
  feel?: { ms: number; jitter?: number; hits: number }[];
};
export type Note = { pitch: number; at: number; length: number };
export type Music = {
  seconds: number; bpm: number; bars: number; barsAreBeats: boolean; firstBarAt: number; chords: string[];
  sections: { label: string; fromBar: number; toBar: number; start: number; end: number; levelDb: number }[]; key: { fromBar: number; key: string }[];
  swingPercent: number | null; ear: Ear; top?: Note[]; feel?: Record<string, { ms: number; spread: number; hits: number }>;
  groove?: { bar: number; kick: string; snare: string; hats: string }[];
};
/** A song's harmony as numerals (togeda.ts harmonyOf): its loop, chords a bar, chords outside the key. */
export type Harmony = { key: string; barsPerChord: number; distinct: number; loopBars: number | null; loop: string[]; outsideKeyPercent: number } | null;
/** A song as heard: its bars (the project's own, or the ones music found), sections, chords; for a project, what plays in each bar. */
export type Heard = {
  name: string; kind: "file" | "project"; bpm: number; ear: Ear; sections: { name: string; fromBar: number; toBar: number }[]; chords: string[];
  swing: number | null; pitched: boolean;
  /** A project's tracks that sound in each bar (index 0 is bar 1). */
  playing?: string[][];
  /** A project's parts that repeat bar for bar with no change: track, bars, how. */
  repeats?: { track: string; fromBar: number; toBar: number; what: string }[];
  /** Where to point suggested commands (a project folder). */
  project?: string;
  /** A project's clip ids on each track by bar, for commands to try. */
  clipAt?: (track: string, bar: number) => string | null;
  drumTrack?: string | null;
  /** The top line as notes (beats from the first bar), from music. */
  top?: Note[];
  /** music's drum hits: how much each drum's loudness varies. */
  drumFeel?: Record<string, { ms: number; spread: number; hits: number }>;
  /** A project's MIDI tracks: their notes' timing against the grid (ms) and velocity spread; their register by section. */
  tracks?: { name: string; ms: number | null; velSpread: number | null; notes: number }[];
  register?: { section: string; octave: number; tracks: string[] }[];
  /** The key's tonic as a pitch class (0 = C), when known. */
  tonic?: number | null;
  /** A project with audio clips playing (the mix's band feel means something only then; MIDI parts have their own). */
  audioParts?: boolean;
  /** The vibe read (vibe.ts): felt tempo, space, character, layers, texture, harmony colour, words. */
  vibe?: Vibe;
};

const r1 = (x: number) => Math.round(x * 10) / 10;
const mean = (v: number[]) => (v.length ? v.reduce((a, b) => a + b, 0) / v.length : 0);
const median = (v: number[]) => { if (!v.length) return 0; const s = [...v].sort((a, b) => a - b); return s[Math.floor(s.length / 2)]; };
const quant = (v: number[], q: number) => { if (!v.length) return 0; const s = [...v].sort((a, b) => a - b); const i = (s.length - 1) * q, lo = Math.floor(i), hi = Math.ceil(i); return s[lo] + (s[hi] - s[lo]) * (i - lo); };
const bars = (a: number, b: number) => (a === b ? `bar ${a}` : `bars ${a}-${b}`);
const TASTE = () => process.env.TOGEDA_TASTE_DIR ?? join(homedir(), ".togeda", "taste");
export const tasteDir = () => TASTE().replace(homedir(), "~");

// ---------- Reading files ----------

/** A new measure (another field, another threshold) is a new folder: everything is read again. */
const MUSIC_V = 5;
/** togeda-render music for a file, cached by path, size and time (~/.togeda/taste/music-<v>/). About 8 s for a song the first time. */
export async function musicOf(file: string, bin: string): Promise<Music> {
  const st = statSync(file);
  const dir = join(TASTE(), `music-${MUSIC_V}`), key = join(dir, `${createHash("sha1").update(file).digest("hex").slice(0, 20)}.json`);
  if (existsSync(key)) {
    try { const c = JSON.parse(readFileSync(key, "utf8")); if (c.size === st.size && c.mtime === st.mtimeMs) return c.music as Music; } catch { /* read again */ }
  }
  const out = await new Promise<string>((ok, no) => execFile(bin, ["music", file], { encoding: "utf8", maxBuffer: 256 << 20, timeout: 10 * 60_000 }, (e, so) => (e && !so ? no(e) : ok(so))));
  const music = JSON.parse(out) as Music & { error?: string };
  if (music.error) throw new Error(`${basename(file)}: ${music.error}`);
  mkdirSync(dir, { recursive: true });
  writeFileSync(key, JSON.stringify({ file, size: st.size, mtime: st.mtimeMs, music }));
  return music;
}

/**
 * A file's sections as heard: cuts where the ear's novelty peaks (over its mean and spread, the strongest first,
 * 8 bars apart at least), which follow rhythm, bands and harmony; music's own sections (harmony and loudness)
 * only when the ear finds fewer.
 */
function sectionsOf(m: Music): Heard["sections"] {
  const n = m.ear.novelty.length;
  // Novelty at 2, 4 and 8 bars a side, each against its own mean, averaged: short and long changes both count.
  const scales = [m.ear.novelty2, m.ear.novelty, m.ear.novelty8].filter((v): v is number[] => !!v && v.length === n);
  const norm = scales.map((v) => { const mu = mean(v.filter((x) => x > 0)) || 1; return v.map((x) => x / mu); });
  const nov = Array.from({ length: n }, (_, i) => mean(norm.map((v) => v[i])));
  const v = nov.filter((x) => x > 0), mu = mean(v), sd = Math.sqrt(mean(v.map((x) => (x - mu) ** 2)));
  // A cut: a peak (the most within 2 bars) over the mean plus half the spread; moved a bar onto the 4-bar phrase grid
  // when the grid bar is nearly as strong (songs change on phrases); the strongest first, 4 bars apart at least.
  const peaks = nov.map((x, i) => ({ i, x })).filter(({ i, x }) => x >= mu + 0.5 * sd && nov.slice(Math.max(0, i - 2), i + 3).every((y) => y <= x))
    .map(({ i, x }) => { const g = [i - 1, i + 1].find((k) => k >= 0 && k < n && k % 4 === 0 && nov[k] >= 0.75 * x); return { i: i % 4 === 0 || g === undefined ? i : g, x }; })
    .sort((a, b) => b.x - a.x);
  const cuts: number[] = [];
  for (const p of peaks) if (p.i >= 2 && p.i <= n - 2 && cuts.every((c) => Math.abs(c - p.i) >= 4)) cuts.push(p.i);
  cuts.sort((a, b) => a - b);
  if (cuts.length < 2 && m.sections.length > cuts.length + 1) return m.sections.map((s, i) => ({ name: `${s.label}${m.sections.slice(0, i).filter((x) => x.label === s.label).length ? `${m.sections.slice(0, i + 1).filter((x) => x.label === s.label).length}` : ""}`, fromBar: s.fromBar, toBar: s.toBar }));
  const at = [0, ...cuts];
  return at.map((c, k) => ({ name: `part ${k + 1}`, fromBar: c + 1, toBar: k + 1 < at.length ? at[k + 1] : n }));
}
const PCS = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
export const tonicOf = (key?: string) => { if (!key) return null; const i = PCS.indexOf(key.replace(/m$/, "")); return i < 0 ? null : i; };
/** A file heard: music's bars, sections from the ear. */
export function heardFile(name: string, m: Music): Heard {
  const vb = (m.ear as { space?: unknown }).space ? vibeOf(m as never) : undefined;
  return { vibe: vb,
    name, kind: "file", bpm: m.bpm, ear: m.ear, chords: m.chords, swing: m.swingPercent,
    pitched: mean(m.ear.bars.map((b) => b.flat)) < 0.25 && m.chords.filter((c) => c !== "N").length > m.chords.length / 2,
    sections: sectionsOf(m), top: m.top, drumFeel: m.feel, tonic: tonicOf(m.key?.[0]?.key),
  };
}

// ---------- Transitions and ear candy (rec 4) ----------

export type Change = { bar: number; name: string; fill: boolean; riser: boolean; gap: boolean; impact: boolean; reverse: boolean };
const KINDS = ["fill", "riser", "gap", "impact", "reverse"] as const;
/**
 * What happens at each section change, in the bar before and the bar after, each against the section before's
 * own bars: a fill (more drum onsets in the second half of the bar before, mids or all bands), a riser (brightness,
 * or level with noise, climbing quarter by quarter through the last 2 bars), a gap or drop-out (the last beat far
 * under the usual last beat, a quiet bar before a louder one, or the low end gone), an impact (a downbeat that
 * stands out over the bar after more than downbeats usually do), a reverse (a bright swell over the last beat that
 * cuts off at the line).
 */
export function transitions(h: Heard): Change[] {
  const B = h.ear.bars, out: Change[] = [];
  const count = (x: string, a: number, z: number) => [...x.slice(a, z)].filter((c) => c !== ".").length;
  for (let s = 1; s < h.sections.length; s++) {
    const i = h.sections[s].fromBar - 1, p = i - 1;
    if (p < 1 || i >= B.length) continue;
    const sec = h.sections[s - 1];
    const usualIdx = Array.from({ length: Math.max(0, sec.toBar - sec.fromBar) }, (_, k) => sec.fromBar - 1 + k).filter((k) => k < p && B[k].level > -60);
    const U = usualIdx.length >= 2 ? usualIdx.map((k) => B[k]) : B.filter((b) => b.level > -60);
    const before = B[p], after = B[i];
    if (before.level < -60 && after.level < -60) continue;
    const u = (get: (b: EarBar) => number) => median(U.map(get));
    const mid = (b: EarBar) => count(b.steps[1], 8, 16), all = (b: EarBar) => b.steps.reduce((t, x) => t + count(x, 8, 16), 0);
    const fill = before.level > -50 && (mid(before) >= u(mid) + 3 || all(before) >= u(all) + 5);
    // A riser: climbing through the two bars before, every quarter a good part of the whole rise (silent steps left out).
    // Brightness in dB (the share over 4 kHz): a riser in a dark mix climbs from 0.5% to 4%, as much as one from 5% to 40%.
    const bdb = (x: number) => 10 * Math.log10(Math.max(0.1, x));
    const two = [...B[p - 1].bright.map((x, k) => [bdb(x), B[p - 1].db[k]]), ...before.bright.map((x, k) => [bdb(x), before.db[k]])];
    const loud = Math.max(...two.map(([, d]) => d));
    const q = (k: 0 | 1) => [0, 8, 16, 24].map((a) => { const v = two.slice(a, a + 8).filter(([, d]) => d > loud - 30).map((x) => x[k]); return v.length ? mean(v) : NaN; });
    const climbs = (v: number[], least: number) => v.every(Number.isFinite) && v[3] - v[0] >= least && v.every((x, k) => k === 0 || x - v[k - 1] >= 0.15 * (v[3] - v[0]));
    const bq = q(0), dq = q(1);
    // …or a build: drum onsets climbing bar by bar over the last 4 (a snare roll that doubles).
    const dens4 = [p - 3, p - 2, p - 1, p].map((k) => (k >= 0 ? B[k].steps.reduce((t, x) => t + count(x, 0, 16), 0) : NaN));
    const riser = climbs(bq, 6) || (climbs(dq, 4) && before.flat >= 1.3 * u((b) => b.flat)) || (climbs(dens4, 6) && dens4[3] >= 1.5 * dens4[0]);
    const lastBeat = (b: EarBar) => Math.max(...b.db.slice(12, 16));
    const gap = lastBeat(before) <= u(lastBeat) - 10 || (before.level <= u((b) => b.level) - 6 && after.level >= before.level + 3) || before.band[0] <= u((b) => b.band[0]) - 12;
    const down = (b: EarBar) => b.db[0] - b.level;
    // …and louder than the next bars' own downbeats: a one-off hit, not the new groove's usual kick.
    const next = B.slice(i + 1, i + 4).filter((b) => b.level > -60);
    const impact = down(after) >= 4 && down(after) >= u(down) + 3 && after.db[0] >= before.db[15] + 3 && (!next.length || after.db[0] >= median(next.map((b) => b.db[0])) + 3);
    const rb = before.bright.slice(12, 16);
    const reverse = rb[3] >= rb[0] + 20 && rb[3] >= 2 * u((b) => Math.max(...b.bright)) && after.bright[0] <= rb[3] / 2 && !riser;
    out.push({ bar: i + 1, name: h.sections[s].name, fill, riser, gap, impact, reverse });
  }
  return out;
}
const what = (c: Change) => KINDS.filter((k) => c[k]).map((k) => (k === "gap" ? "a gap" : k === "impact" ? "an impact" : `a ${k}`));
export const changeText = (c: Change) => { const w = what(c); return w.length ? w.join(" and ") : "nothing"; };

/** Transitions in words: each change, and how often each kind happens. */
export function transitionSummary(list: Change[]) {
  const n = list.length, none = list.filter((c) => !what(c).length).length;
  const share = Object.fromEntries(KINDS.map((k) => [k, n ? r1(list.filter((c) => c[k]).length / n) : 0])) as Record<(typeof KINDS)[number], number>;
  return { changes: n, nothing: none, share, lines: list.map((c) => `bar ${c.bar} (${c.name}): ${changeText(c)}`) };
}

// ---------- Monotony and surprise (rec 3) ----------

/** Runs of 16 bars or more with no novelty, stretches that copy earlier bars, and (a project) parts repeated with no variation. */
export function monotony(h: Heard) {
  const e = h.ear, n = e.bars.length;
  const still = e.still.filter((s) => s.toBar - s.fromBar + 1 >= 16);
  const copies = e.copies.filter((c) => c.toBar - c.fromBar + 1 >= 4);
  const copied = new Set<number>();
  for (const c of copies) for (let b = c.fromBar; b <= c.toBar; b++) copied.add(b);
  const peaks = e.novelty.map((v, i) => ({ bar: i + 1, v })).filter((x, i, all) => x.v > 0.04 && x.v >= (all[i - 1]?.v ?? 0) && x.v >= (all[i + 1]?.v ?? 0));
  const lines: string[] = [];
  for (const s of still) lines.push(`${bars(s.fromBar, s.toBar)} (${s.toBar - s.fromBar + 1} bars): nothing changes you'd hear`);
  for (const c of copies) lines.push(c.lag === 1 ? `${bars(c.fromBar, c.toBar)} repeat bar ${c.sameAsBar} exactly` : `${bars(c.fromBar, c.toBar)} are an exact copy of ${bars(c.sameAsBar, c.sameAsBar + c.toBar - c.fromBar)}`);
  const byTrack = new Map<string, string[]>();
  for (const r of h.repeats ?? []) byTrack.set(r.track, [...(byTrack.get(r.track) ?? []), `${bars(r.fromBar, r.toBar)} (${r.what.replace(/ with no change$/, "")})`]);
  for (const [t, list] of byTrack) lines.push(`${t} repeats with no change: ${list.join(", ")}`);
  return {
    stillRuns: still, copies, repeats: h.repeats ?? [], copiedShare: n ? r1(copied.size / n) : 0,
    longestStill: Math.max(0, ...e.still.map((s) => s.toBar - s.fromBar + 1)),
    surprises: peaks.sort((a, b) => b.v - a.v).slice(0, 6).map((x) => x.bar).sort((a, b) => a - b), lines,
  };
}

// ---------- Listening notes (rec 2) ----------

/** The chord most of these bars hold (half of them or more), else "": a bar-by-bar chord reading flickers. */
function mainChord(chords: string[]): string {
  const c = new Map<string, number>();
  for (const x of chords) if (x !== "N") c.set(x, (c.get(x) ?? 0) + 1);
  const [best, n] = [...c].sort((a, b) => b[1] - a[1])[0] ?? ["", 0];
  return n >= chords.length / 2 ? best : "";
}

const BAND = ["low end", "mids", "top"];
/**
 * The song as a listener hears it, one line per `every` bars: what comes in and goes out (a project's tracks;
 * a file's bands), what's new, where it lifts or drops, and where nothing has changed for too long.
 */
export function listen(h: Heard, every = 8): string[] {
  const B = h.ear.bars, out: string[] = [];
  const changes = new Map(transitions(h).map((c) => [c.bar, c]));
  const sectionAt = new Map(h.sections.map((s) => [s.fromBar, s.name]));
  let prev: { level: number; bright: number; width: number; band: number[]; dens: number[]; tracks: Set<string>; chords: string } | null = null;
  for (let a = 0; a < B.length; a += every) {
    const z = Math.min(B.length, a + every), w = B.slice(a, z).filter((b) => b.level > -70);
    const words: string[] = [];
    for (let b = a + 1; b <= z; b++) if (sectionAt.has(b)) {
      const c = changes.get(b);
      words.push(`${b === 1 ? "" : `at ${b} `}${sectionAt.get(b)}${c ? `: ${changeText(c)} at the change` : ""}`);
    }
    if (!w.length) { out.push(`${bars(a + 1, z).replace(/^bars? /, "").padEnd(8)} silence${words.length ? ` · ${words.join(" · ")}` : ""}`); prev = null; continue; }
    const cur = {
      level: 10 * Math.log10(mean(w.map((b) => 10 ** (b.level / 10)))), bright: mean(w.map((b) => mean(b.bright))), width: mean(w.map((b) => b.width)),
      band: [0, 1, 2].map((k) => 10 * Math.log10(mean(w.map((b) => 10 ** (b.band[k] / 10))) + 1e-12)), dens: [0, 1, 2].map((k) => mean(w.map((b) => b.on[k]))),
      tracks: new Set((h.playing ?? []).slice(a, z).flat()), chords: mainChord(h.chords.slice(a, z)),
    };
    let moved = false;
    if (!prev) words.push(`starts: ${h.playing ? [...cur.tracks].join(", ") || "nothing playing" : BAND.filter((_, k) => cur.band[k] > cur.level - 18).join(", ") || "quiet"}, ${r1(cur.level)} dB`);
    else {
      if (h.playing) {
        const inn = [...cur.tracks].filter((t) => !prev!.tracks.has(t)), outt = [...prev.tracks].filter((t) => !cur.tracks.has(t));
        if (inn.length) words.push(`in: ${inn.join(", ")}`), moved = true;
        if (outt.length) words.push(`out: ${outt.join(", ")}`), moved = true;
      } else {
        for (let k = 0; k < 3; k++) {
          const d = cur.band[k] - prev.band[k];
          if (d >= 9) words.push(`${BAND[k]} comes in`), moved = true;
          else if (d <= -9) words.push(`${BAND[k]} drops out`), moved = true;
        }
        const dn = cur.dens[1] + cur.dens[2], dp = prev.dens[1] + prev.dens[2];
        if (dn >= dp * 1.4 + 1) words.push("busier"), moved = true;
        else if (dn <= dp / 1.4 - 1) words.push("sparser"), moved = true;
      }
      const d = cur.level - prev.level;
      if (d >= 3) words.push(`lifts ${r1(d)} dB`), moved = true;
      else if (d <= -3) words.push(`drops ${r1(-d)} dB`), moved = true;
      const db = cur.bright - prev.bright;
      if (db >= 3) words.push("brighter"), moved = true; else if (db <= -3) words.push("darker"), moved = true;
      const dw = cur.width - prev.width;
      if (dw >= 12) words.push("wider"), moved = true; else if (dw <= -12) words.push("narrower"), moved = true;
      if (cur.chords && prev.chords && cur.chords !== prev.chords && h.pitched) words.push(`harmony moves to ${cur.chords}`), moved = true;
    }
    const nov = Math.max(0, ...h.ear.novelty.slice(a, z));
    if (prev && nov > 0.06 && !moved) words.push("something new"), moved = true;
    // Nothing new for long: inside one of the ear's still runs (every bar like every other), 16 bars or more so far.
    const run = h.ear.still.find((r) => r.fromBar <= a + 1 && r.toBar >= z);
    if (prev && run && z - run.fromBar + 1 >= 16) words.push(`nothing new for ${z - run.fromBar + 1} bars (since bar ${run.fromBar})`);
    else if (prev && !moved && !words.length) words.push("same as before");
    // A run that copies an earlier bar exactly, said once where it starts.
    for (const c of h.ear.copies) if (c.fromBar > a && c.fromBar <= z && c.toBar - c.fromBar >= 3) words.push(c.lag === 1 ? `bars ${c.fromBar}-${c.toBar} repeat bar ${c.sameAsBar} exactly` : `bars ${c.fromBar}-${c.toBar} copy ${bars(c.sameAsBar, c.sameAsBar + c.toBar - c.fromBar)}`);
    out.push(`${bars(a + 1, z).replace(/^bars? /, "").padEnd(8)} ${words.join(" · ")}`);
    prev = cur;
  }
  return out;
}
/** The song as a whole, in a line each: contrast, hook, tension, register, feel. */
export function overall(h: Heard): string[] {
  return [contrast(h)?.line, hook(h)?.line, tension(h)?.line, crowding(h)?.line, feel(h).line, phrases(h)?.line, breakRoutine(h)?.line, lowTiming(h)?.line].filter((x): x is string => !!x);
}

// ---------- Repetitive electronic music (Leo 2026-11-29, "do recs" 9-12 on the music perception page) ----------
// Repetition is the pleasure there (Garcia 2005, "process pleasure"), but liking still follows an inverted U with
// exposure: a loop lives on change at the right rate, landing on the phrase lines a dancer counts (8, 16, 32 bars).
// The drop is the peak of a track (Solberg and Dibben 2019: skin conductance highest there), and timing is heard in
// the low end (Hove et al. 2014).

const bdb = (x: number) => 10 * Math.log10(Math.max(0.1, x));
/** The bar a song's phrases count from: its first bar with sound (0-based). */
const phraseStart = (B: EarBar[]) => Math.max(0, B.findIndex((b) => b.level > -60));
/** What changed from the bar before (0-based `i`): a layer in or out (a band 6 dB), a filter move (the top 3 dB), a new rhythm (4 hits), a project's parts. */
function barChange(h: Heard, i: number): string[] {
  const B = h.ear.bars, a = B[i - 1], b = B[i], out: string[] = [];
  if (!a || (a.level <= -60 && b.level <= -60)) return out;
  const BANDS = ["low end", "mids", "top"];
  b.band.forEach((x, k) => { const d = x - a.band[k]; if (Math.abs(d) >= 6 && Math.max(x, a.band[k]) > -60) out.push(`${BANDS[k]} ${d > 0 ? "in" : "out"}`); });
  if (Math.abs(bdb(mean(b.bright)) - bdb(mean(a.bright))) >= 3 && !out.some((w) => w.startsWith("top"))) out.push("filter");
  const diff = b.steps.reduce((t, row, k) => t + [...row].filter((c, s) => (c === ".") !== (a.steps[k][s] === ".")).length, 0);
  if (diff >= 4 && !out.length) out.push("rhythm");
  const pa = h.playing?.[i - 1], pb = h.playing?.[i];
  if (pa && pb) { for (const t of pb) if (!pa.includes(t)) out.push(`${t} in`); for (const t of pa) if (!pb.includes(t)) out.push(`${t} out`); }
  return [...new Set(out)];
}

/**
 * (10) Change rate by phrase: each bar that changes from the one before, whether it lands on a phrase line (every 4
 * bars, counted from the first bar with sound; the bar just before an 8-bar line is a lead-in, a fill, and counts
 * for neither: a 4-bar riser into a drop starts on a 4-bar line), how often
 * something changes, and the longest run with no change. A profile's range says too static and too busy alike.
 */
export function phrases(h: Heard) {
  const B = h.ear.bars, n = B.length, o = phraseStart(B);
  if (n - o < 16) return null;
  const changes: { bar: number; what: string[]; on: boolean }[] = [];
  // A change that goes on into the next bar (a sweep, or a change that straddles the bar line when the downbeat is
  // read a beat off) counts once, at its first bar; a lead-in doesn't start one.
  let lead = 0, prev = false;
  // From the third bar: the first is often partial (the music read starts a bar before the first downbeat it hears).
  for (let i = o + 2; i < n; i++) {
    const w = barChange(h, i), pos = (i - o) % 8;
    if (!w.length) { prev = false; continue; }
    if (pos === 7) { lead++; prev = false; continue; }
    if (prev) continue;
    prev = true;
    changes.push({ bar: i + 1, what: w, on: pos % 4 === 0 });
  }
  const on = changes.filter((c) => c.on).length, played = n - o;
  let longest = 0, last = o;
  for (const c of [...changes.map((c) => c.bar - 1), n]) { longest = Math.max(longest, c - last); last = c; }
  const every = changes.length ? r1(played / changes.length) : null, onShare = changes.length ? r1(on / changes.length) : null;
  const off = changes.filter((c) => !c.on).slice(0, 6).map((c) => `${c.bar} (${c.what.join(", ")})`);
  return { changes, every, onPhrase: onShare, leadIns: lead, longestNoChange: longest,
    line: !changes.length ? `phrases: nothing changes in ${played} bars` : `phrases: something changes every ${every} bars, ${Math.round(onShare! * 100)}% of the changes on a 4-bar line${lead ? `, ${lead} lead-in bar${lead === 1 ? "" : "s"} before an 8-bar line` : ""}; longest run with no change ${longest} bars${off.length ? `; off the lines: bar ${off.join(", ")}` : ""}` };
}

/**
 * (11) The break routine (Solberg and Dibben 2019): a breakdown (2 bars or more with the low end 12 dB under its
 * usual level), a build through its last bars (the top, noise, hits or level climbing), and the drop (the low end
 * back within 4 dB) on an 8-bar line. Each drop's contrast is how far the low end and the whole come back, in dB.
 */
export function breakRoutine(h: Heard) {
  const B = h.ear.bars, n = B.length, o = phraseStart(B), loud = B.filter((b) => b.level > -60);
  if (n < 16 || !loud.length) return null;
  const lowMed = median(loud.map((b) => b.band[0]));
  const down = B.map((b) => b.level > -60 && b.band[0] <= lowMed - 12);
  const drops: { bar: number; breakdown: [number, number]; lowDb: number; levelDb: number; built: string[]; onPhrase: boolean }[] = [];
  for (let i = 0; i < n; ) {
    if (!down[i]) { i++; continue; }
    let j = i;
    while (j < n && down[j]) j++;
    const d = B[j];
    if (j - i >= 2 && d && d.band[0] >= lowMed - 4) {
      const run = B.slice(i, j), tail = B.slice(Math.max(i, j - 4), j), half = Math.max(1, Math.floor(tail.length / 2));
      const first = tail.slice(0, half), last = tail.slice(-half), built: string[] = [];
      if (tail.length >= 2) {
        if (mean(last.map((b) => bdb(mean(b.bright)))) - mean(first.map((b) => bdb(mean(b.bright)))) >= 3) built.push("brighter");
        if (mean(last.map((b) => b.flat)) >= 1.3 * mean(first.map((b) => b.flat)) && mean(last.map((b) => b.flat)) > 0) built.push("noisier");
        const hits = (bs: EarBar[]) => mean(bs.map((b) => b.on[0] + b.on[1] + b.on[2]));
        if (hits(last) >= 1.5 * hits(first) && hits(last) - hits(first) >= 1) built.push("busier");
        if (mean(last.map((b) => b.level)) - mean(first.map((b) => b.level)) >= 3) built.push("louder");
      }
      drops.push({ bar: j + 1, breakdown: [i + 1, j], lowDb: r1(d.band[0] - median(run.map((b) => b.band[0]))), levelDb: r1(d.level - median(run.map((b) => b.level))), built, onPhrase: (j - o) % 8 === 0 });
    }
    i = j;
  }
  const line = drops.length
    ? `drops: ${drops.map((x) => `bar ${x.bar} (breakdown ${bars(...x.breakdown)}; low end back +${x.lowDb} dB, the whole ${x.levelDb >= 0 ? "+" : ""}${x.levelDb} dB; ${x.built.length ? `built ${x.built.join(", ")}` : "no build"}${x.onPhrase ? "" : ", off the 8-bar line"})`).join("; ")}`
    : "drops: no breakdown and drop (the low end never leaves for 2 bars and comes back)";
  return { drops, line, lowDb: drops.length ? median(drops.map((x) => x.lowDb)) : null, built: drops.length ? r1(drops.filter((x) => x.built.length).length / drops.length) : null,
    onPhrase: drops.length ? r1(drops.filter((x) => x.onPhrase).length / drops.length) : null };
}

/**
 * (12) Kick and bass timing: the low end's onsets against the bars' quarters, how far each lands from the one on the
 * same beat a bar before (jitter, ms: a sequenced part repeats its offsets, so a slow attack on one beat or a low end
 * that sits later in one part than another isn't loose)
 * next to the top's; flagged when the low end wanders 3 ms or more and 1 ms more than the top. On the grid both read
 * under about 2.6 ms (Leo's two Hypnotic techno mixes 1.4 and 2.6); a kick and bass 12 ms loose read about 4.
 */
export function lowTiming(h: Heard) {
  const f = h.ear.feel;
  if (f?.length !== 3 || f[0].jitter === undefined || f[0].hits < 16) return null;
  const low = f[0].jitter!, top = f[2].hits >= 16 ? f[2].jitter ?? null : null, loose = low >= 3 && (top === null || low >= top + 1);
  const ahead = top === null ? null : r1(f[0].ms - f[2].ms);
  return { lowJitter: low, topJitter: top, lowVsTop: ahead, loose,
    line: `low end timing: wanders ${low} ms from bar to bar${top !== null ? ` (the top ${top} ms)` : ""}${ahead !== null && Math.abs(ahead) >= 4 ? `, ${Math.abs(ahead)} ms ${ahead > 0 ? "behind" : "ahead of"} the top` : ""}${loose ? ": loose, quantize the kick and bass (togeda quantize, or quantize-audio)" : ""}` };
}

// ---------- More of the ear (Leo 2026-11-28, second round rec 6) ----------

const levelOf = (bs: EarBar[]) => (bs.length ? 10 * Math.log10(mean(bs.map((b) => 10 ** (b.level / 10))) + 1e-12) : -80);
const sectionBars = (h: Heard, s: Heard["sections"][number]) => h.ear.bars.slice(s.fromBar - 1, s.toBar).filter((b) => b.level > -60);

/** (a) Contrast: the loudest section against the quietest one between them (not intro or outro): loudness, density, top, width. */
export function contrast(h: Heard) {
  const secs = h.sections.map((s) => ({ s, B: sectionBars(h, s) })).filter((x) => x.B.length >= 2);
  if (secs.length < 2) return null;
  const inner = secs.length >= 4 ? secs.slice(1, -1) : secs;
  const stat = (B: EarBar[]) => ({ db: levelOf(B), busy: mean(B.map((b) => b.on[0] + b.on[1] + b.on[2])), bright: mean(B.map((b) => mean(b.bright))), width: mean(B.map((b) => b.width)) });
  const ranked = inner.map((x) => ({ ...x, st: stat(x.B) })).sort((a, b) => b.st.db - a.st.db);
  const hi = ranked[0], lo = ranked[ranked.length - 1];
  const d = { db: r1(hi.st.db - lo.st.db), busy: r1(hi.st.busy - lo.st.busy), bright: r1(hi.st.bright - lo.st.bright), width: r1(hi.st.width - lo.st.width) };
  const parts = [d.db >= 1 && `${d.db} dB louder`, Math.abs(d.busy) >= 1 && `${Math.abs(d.busy)} hits a second ${d.busy > 0 ? "busier" : "sparser"}`, Math.abs(d.bright) >= 1 && `${Math.abs(d.bright)} points ${d.bright > 0 ? "brighter" : "darker"}`, Math.abs(d.width) >= 8 && `${Math.abs(d.width)} points ${d.width > 0 ? "wider" : "narrower"}`].filter(Boolean);
  return { loud: `${hi.s.name} (${bars(hi.s.fromBar, hi.s.toBar)})`, quiet: `${lo.s.name} (${bars(lo.s.fromBar, lo.s.toBar)})`, ...d,
    line: parts.length && hi !== lo ? `contrast: ${hi.s.name} is ${parts.join(", ")} than ${lo.s.name}` : "contrast: little between the sections (loudness, density, top and width within a step)" };
}

/** (b) The top line's hook: range, steps against leaps, how often a 1- or 2-bar phrase comes back, notes a bar, off-beat share. */
export function hook(h: Heard) {
  const t = (h.top ?? []).filter((n) => n.pitch > 0);
  if (!h.pitched || t.length < 16) return null;
  const ps = t.map((n) => n.pitch), iv = ps.slice(1).map((p, i) => Math.abs(p - ps[i]));
  const nBars = Math.max(1, Math.ceil(Math.max(...t.map((n) => n.at + n.length)) / 4));
  // A phrase: the intervals of a bar's notes (or two bars'); "comes back" when an earlier bar has the same ones.
  // A bar's phrase as its notes' pitch classes in order (octave left out: a transcribed top line jumps octaves); it
  // comes back when an earlier bar shares most of them (two thirds, in order or not: the timing is rough too).
  const phrase = (b: number) => t.filter((n) => n.at >= b * 4 && n.at < (b + 1) * 4).map((n) => ((n.pitch % 12) + 12) % 12);
  const alike = (x: number[], y: number[]) => { if (x.length < 3 || y.length < 3) return false; const ys = [...y]; let k = 0; for (const p of x) { const i = ys.indexOf(p); if (i >= 0) { k++; ys.splice(i, 1); } } return k / Math.max(x.length, y.length) >= 2 / 3; };
  let back = 0, counted = 0;
  const all = Array.from({ length: nBars }, (_, b) => phrase(b));
  for (let b = 0; b < nBars; b++) {
    if (all[b].length < 3) continue;
    counted++;
    if (all.slice(0, b).some((p) => alike(all[b], p))) back++;
  }
  const range = Math.round(quant(ps, 0.9) - quant(ps, 0.1));
  const steps = r1(iv.filter((x) => x <= 2).length / Math.max(1, iv.length)), leaps = r1(iv.filter((x) => x >= 5).length / Math.max(1, iv.length));
  const offbeat = r1(t.filter((n) => Math.abs(n.at * 2 - Math.round(n.at * 2)) > 0.01).length / t.length);
  const comesBack = r1(back / Math.max(1, counted));
  return { range, steps, leaps, comesBack, notesPerBar: r1(t.length / nBars), offbeat,
    line: `hook: the top line spans ${range} semitones, ${Math.round(steps * 100)}% steps and ${Math.round(leaps * 100)}% leaps, ${r1(t.length / nBars)} notes a bar (${Math.round(offbeat * 100)}% off the 8ths); ${Math.round(comesBack * 100)}% of its bars repeat an earlier bar's phrase` };
}

/** (c) Tension and release: a curve from harmony (distance from the tonic), loudness and density; each peak should be built up to and let go. */
export function tension(h: Heard) {
  const B = h.ear.bars, n = B.length;
  if (n < 16) return null;
  const fifth = (pc: number) => { const k = ((pc - (h.tonic ?? 0)) * 7) % 12; const d = ((k % 12) + 12) % 12; return Math.min(d, 12 - d) / 6; };
  const harm = h.chords.slice(0, n).map((c) => { const i = PCS.indexOf(c.replace(/m$/, "")); return i < 0 || h.tonic === null || h.tonic === undefined ? 0 : fifth(i); });
  const lv = B.map((b) => b.level), dn = B.map((b) => b.on[0] + b.on[1] + b.on[2]);
  const norm = (v: number[]) => { const lo = quant(v, 0.05), hi = quant(v, 0.95); return v.map((x) => Math.max(0, Math.min(1, (x - lo) / Math.max(1e-9, hi - lo)))); };
  const L = norm(lv), D = norm(dn);
  const raw = B.map((_, i) => 0.3 * (harm[i] ?? 0) + 0.45 * L[i] + 0.25 * D[i]);
  const curve = raw.map((_, i) => mean(raw.slice(Math.max(0, i - 1), i + 2)));
  const cut = quant(curve, 0.8);
  const peaks: number[] = [];
  curve.forEach((x, i) => { if (x >= cut && curve.slice(Math.max(0, i - 4), i + 5).every((y) => y <= x) && peaks.every((p) => Math.abs(p - i) >= 8)) peaks.push(i); });
  const at = peaks.map((i) => {
    const before = curve[Math.max(0, i - 4)], after = Math.min(...curve.slice(i + 1, i + 5));
    return { bar: i + 1, built: curve[i] - before >= 0.12, released: i + 4 < n ? curve[i] - after >= 0.12 : true };
  });
  const built = at.length ? r1(at.filter((p) => p.built).length / at.length) : null, released = at.length ? r1(at.filter((p) => p.released).length / at.length) : null;
  const words = at.map((p) => `bar ${p.bar}${p.built ? "" : " (no build before it)"}${p.released ? "" : " (no release after it)"}`);
  return { peaks: at, built, released, line: at.length ? `tension peaks at ${words.join(", ")}` : "tension: no clear peak (flat)" };
}

/** (d) Crowding: a project's MIDI tracks in one octave in a section (three or more); a file's share of energy in the mids. */
export function crowding(h: Heard) {
  if (h.register?.length) {
    const lines = [...new Set(h.register.filter((r) => r.tracks.length >= 3).map((r) => `${r.section}: ${r.tracks.join(", ")} all in C${r.octave - 2}-B${r.octave - 2}`))];
    return { crowded: lines.length, line: lines.length ? `crowded: ${lines.join("; ")}` : "register: no section has three parts in one octave" };
  }
  const L = h.ear.bars.filter((b) => b.level > -60);
  if (!L.length) return null;
  const mid = mean(L.map((b) => { const p = b.band.map((x) => 10 ** (x / 10)); return p[1] / (p[0] + p[1] + p[2]); }));
  return { midShare: r1(mid), line: `register: ${Math.round(mid * 100)}% of the energy in the mids (150 Hz-4 kHz)` };
}

/** (f) Feel: a project's MIDI parts against the grid; the mix's bands against the bars' quarters (a detection lag of about 5 ms taken off). */
export function feel(h: Heard) {
  const parts: string[] = [], out: Record<string, number> = {};
  for (const t of h.tracks ?? []) if (t.ms !== null && t.notes >= 16) {
    out[`track:${t.name}`] = t.ms;
    if (Math.abs(t.ms) >= 3) parts.push(`${t.name} ${Math.abs(t.ms)} ms ${t.ms > 0 ? "behind" : "ahead"}`);
    if (t.velSpread !== null && t.velSpread < 0.05) parts.push(`${t.name}: every note the same loudness`);
  }
  const f = h.ear.feel;
  if (f?.length === 3 && h.kind === "project" && h.audioParts) ["low end", "mids", "top"].forEach((name, k) => { if (f[k].hits >= 16) { const ms = r1(f[k].ms + 5); out[name] = ms; if (Math.abs(ms) >= 4) parts.push(`${name} ${Math.abs(ms)} ms ${ms > 0 ? "behind" : "ahead"} in the mix`); } });
  const spread = h.drumFeel ? mean(Object.values(h.drumFeel).map((d) => d.spread)) : null;
  if (spread !== null && spread < 0.1) parts.push("drum hits all at one loudness (machine-flat)");
  return { ...out, accentSpread: spread === null ? null : r1(spread), line: parts.length ? `feel: ${parts.join(", ")}` : `feel: on the grid${spread !== null ? `, drum loudness varies ${Math.round(spread * 100)}%` : ""}` };
}

// ---------- Measures (rec 1): one song in numbers a profile keeps ----------

export type Measures = Record<string, number | null>;
const ARC = 8;
/** One song's numbers for a taste profile: form, energy, groove, harmony, monotony and transitions. */
export function measure(h: Heard, barsPerChord: number | null): Measures {
  const B = h.ear.bars, n = B.length, loud = B.filter((b) => b.level > -60);
  if (!n || !loud.length) return {};
  const top = quant(loud.map((b) => b.level), 0.9);
  const smooth = B.map((b, i) => (i + 1 < n ? 10 * Math.log10((10 ** (b.level / 10) + 10 ** (B[i + 1].level / 10)) / 2) : b.level));
  const fullAt = smooth.findIndex((x) => x >= top - 1.5);
  const arc = (get: (b: EarBar) => number) => Array.from({ length: ARC }, (_, k) => { const s = B.slice(Math.floor((k * n) / ARC), Math.max(Math.floor((k * n) / ARC) + 1, Math.floor(((k + 1) * n) / ARC))); return mean(s.map(get)); });
  const lev = arc((b) => b.level), levTop = Math.max(...lev);
  const lowMed = median(loud.map((b) => b.band[0]));
  const breaks = B.filter((b) => b.level > -60 && b.level <= top - 6).length, drops = B.filter((b) => b.level > top - 6 && b.band[0] <= lowMed - 12).length;
  const m = monotony(h), t = transitionSummary(transitions(h));
  const secs = h.sections.map((s) => s.toBar - s.fromBar + 1);
  const out: Measures = {
    sections: h.sections.length, introBars: secs[0] ?? null, sectionBars: secs.length ? median(secs) : null, bars: n,
    fullEnergyBar: fullAt >= 0 ? fullAt + 1 : null, barsPerChord,
    busyLow: r1(median(loud.map((b) => b.on[0]))), busyMid: r1(median(loud.map((b) => b.on[1]))), busyHigh: r1(median(loud.map((b) => b.on[2]))),
    swing: h.swing, breakShare: r1(breaks / n), dropoutShare: r1(drops / n),
    longestStill: m.longestStill, copiedShare: m.copiedShare,
    changesWithNothing: t.changes ? r1(t.nothing / t.changes) : null, ...Object.fromEntries(KINDS.map((k) => [`${k}Share`, t.changes ? t.share[k] : null])),
  };
  const c = contrast(h), hk = hook(h), tn = tension(h), cr = crowding(h), fl = feel(h);
  Object.assign(out, {
    contrastDb: c?.db ?? null, contrastBusy: c?.busy ?? null, contrastWidth: c?.width ?? null,
    hookRange: hk?.range ?? null, hookSteps: hk?.steps ?? null, hookRepeat: hk?.comesBack ?? null, hookNotes: hk?.notesPerBar ?? null,
    tensionPeaks: tn?.peaks.length ?? null, tensionBuilt: tn?.built ?? null, tensionReleased: tn?.released ?? null,
    midShare: cr && "midShare" in cr ? cr.midShare ?? null : null, accentSpread: fl.accentSpread,
  });
  const ph = phrases(h), br = breakRoutine(h), lt = lowTiming(h);
  Object.assign(out, {
    changeEvery: ph?.every ?? null, onPhrase: ph?.onPhrase ?? null, longestNoChange: ph?.longestNoChange ?? null,
    drops: br ? br.drops.length : null, dropLowDb: br?.lowDb ?? null, dropBuilt: br?.built ?? null, dropOnPhrase: br?.onPhrase ?? null,
    lowJitterMs: lt?.lowJitter ?? null,
  });
  lev.forEach((x, k) => (out[`energy${k + 1}`] = r1(x - levTop)));
  arc((b) => mean(b.bright)).forEach((x, k) => (out[`bright${k + 1}`] = r1(x)));
  arc((b) => b.width).forEach((x, k) => (out[`width${k + 1}`] = r1(x)));
  if (h.vibe) Object.assign(out, vibeMeasures(h.vibe));
  return out;
}


// ---------- Taste profiles (rec 1) ----------

export type Song = { file: string; title: string; measures: Measures; added: string; via: "file" | "link";
  /** The vibe read's words, layers and felt tempo (for `patch --like` and the profile's vibe line). */
  vibe?: Pick<Vibe, "words" | "layers" | "tempo" | "harmony"> & { motion?: Vibe["motion"]; story?: Vibe["story"] } };
export type Profile = { name: string; made: string; songs: Song[] };
export type Range = { median: number; p10: number; p90: number; n: number; values: number[] };
const profileFile = (name: string) => join(TASTE(), `${name.replace(/[^\w .-]+/g, "_").trim()}.json`);
export function loadProfile(name: string): Profile | null {
  const f = profileFile(name);
  return existsSync(f) ? (JSON.parse(readFileSync(f, "utf8")) as Profile) : null;
}
export function saveProfile(p: Profile) { mkdirSync(TASTE(), { recursive: true }); writeFileSync(profileFile(p.name), JSON.stringify(p, null, 1)); }
export function removeProfile(name: string): boolean { const f = profileFile(name); if (!existsSync(f)) return false; rmSync(f); return true; }
export function profiles(): { name: string; songs: number; made: string }[] {
  if (!existsSync(TASTE())) return [];
  return readdirSync(TASTE()).filter((n) => n.endsWith(".json")).flatMap((n) => {
    try { const p = JSON.parse(readFileSync(join(TASTE(), n), "utf8")) as Profile; return p.songs ? [{ name: p.name, songs: p.songs.length, made: p.made }] : []; } catch { return []; }
  });
}
/** Each measure's median and 10-90% range over a profile's songs. */
export function ranges(p: Profile): Record<string, Range> {
  const keys = new Set(p.songs.flatMap((s) => Object.keys(s.measures)));
  const out: Record<string, Range> = {};
  for (const k of keys) {
    const v = p.songs.map((s) => s.measures[k]).filter((x): x is number => typeof x === "number" && Number.isFinite(x));
    if (v.length) out[k] = { median: r1(median(v)), p10: r1(quant(v, 0.1)), p90: r1(quant(v, 0.9)), n: v.length, values: v };
  }
  return out;
}

/** How each measure reads: its words, its unit, and what to say when the song is above or below the range. */
// Each reads as "your <what> <is …>, <more> than 80% of <profile> (theirs: <range>)".
const pc = (x: number) => `${Math.round(x * 100)}%`;
const WORDS: Record<string, { what: string; is: (x: number) => string; range: (x: number) => string; more: string; less: string }> = {
  introBars: { what: "intro", is: (x) => `is ${x} bars`, range: String, more: "longer", less: "shorter" },
  sections: { what: "song", is: (x) => `has ${x} sections`, range: String, more: "more", less: "fewer" },
  sectionBars: { what: "sections", is: (x) => `are ${x} bars long (median)`, range: String, more: "longer", less: "shorter" },
  bars: { what: "song", is: (x) => `is ${x} bars long`, range: String, more: "longer", less: "shorter" },
  fullEnergyBar: { what: "full energy", is: (x) => `arrives at bar ${x}`, range: (x) => `bar ${x}`, more: "later", less: "earlier" },
  barsPerChord: { what: "chords", is: (x) => `change every ${x} bars`, range: String, more: "slower", less: "faster" },
  busyLow: { what: "low end", is: (x) => `has ${x} hits a second (under 150 Hz)`, range: String, more: "busier", less: "sparser" },
  busyMid: { what: "mids", is: (x) => `have ${x} hits a second (150 Hz-4 kHz)`, range: String, more: "busier", less: "sparser" },
  busyHigh: { what: "top", is: (x) => `has ${x} hits a second (over 4 kHz)`, range: String, more: "busier", less: "sparser" },
  swing: { what: "swing", is: (x) => `is ${x}%`, range: (x) => `${x}%`, more: "more", less: "less" },
  feltBpm: { what: "felt tempo", is: (x) => `is ${x} BPM`, range: (x) => `${Math.round(x)} BPM`, more: "faster", less: "slower" },
  decayMs: { what: "sound", is: (x) => `rings ${Math.round(x)} ms after a hit (to 12 dB under)`, range: (x) => `${Math.round(x)} ms`, more: "longer", less: "shorter" },
  wet: { what: "space", is: (x) => `is ${Math.round(x * 100)}% wet (how little it falls between hits)`, range: (x) => `${Math.round(x * 100)}%`, more: "wetter", less: "drier" },
  predelayMs: { what: "reverb", is: (x) => `starts ${Math.round(x)} ms after a hit`, range: (x) => `${Math.round(x)} ms`, more: "later", less: "sooner" },
  earlyDb: { what: "early reflections", is: (x) => `are ${x} dB against the hit`, range: (x) => `${x} dB`, more: "stronger", less: "weaker" },
  widthLow: { what: "low end", is: (x) => `is ${Math.round(x)}% wide`, range: (x) => `${Math.round(x)}%`, more: "wider", less: "narrower" },
  widthMid: { what: "mids", is: (x) => `are ${Math.round(x)}% wide`, range: (x) => `${Math.round(x)}%`, more: "wider", less: "narrower" },
  widthHigh: { what: "top", is: (x) => `is ${Math.round(x)}% wide`, range: (x) => `${Math.round(x)}%`, more: "wider", less: "narrower" },
  attackMs: { what: "attacks", is: (x) => `take ${Math.round(x)} ms`, range: (x) => `${Math.round(x)} ms`, more: "softer", less: "sharper" },
  sustainMs: { what: "notes", is: (x) => `hold ${Math.round(x)} ms (to 6 dB under)`, range: (x) => `${Math.round(x)} ms`, more: "longer", less: "shorter" },
  noisy: { what: "sound", is: (x) => `is ${x} noisy (flatness; tonal is near 0)`, range: String, more: "noisier", less: "more tonal" },
  centroidHz: { what: "tone", is: (x) => `centres at ${Math.round(x)} Hz`, range: (x) => `${Math.round(x)} Hz`, more: "brighter", less: "darker" },
  harsh: { what: "2-5 kHz", is: (x) => `hold ${Math.round(x * 100)}% of the energy`, range: (x) => `${Math.round(x * 100)}%`, more: "harsher", less: "softer" },
  saturation: { what: "harmonics", is: (x) => `fill ${Math.round(x * 100)}% of the spectrum`, range: (x) => `${Math.round(x * 100)}%`, more: "more saturated", less: "cleaner" },
  floorDb: { what: "quiet moments", is: (x) => `sit ${x} dB under the middle`, range: (x) => `${x} dB`, more: "fuller", less: "emptier" },
  hiss: { what: "hiss", is: (x) => `is ${x} dB`, range: (x) => `${x} dB`, more: "more", less: "less" },
  sweeps: { what: "filter sweeps", is: (x) => `come ${x} times in 16 bars`, range: String, more: "more often", less: "less often" },
  swells: { what: "swells", is: (x) => `come ${x} times in 16 bars`, range: String, more: "more often", less: "less often" },
  moving: { what: "motion", is: (x) => `moves in ${Math.round(x * 100)}% of the bars (static under 10%)`, range: (x) => `${Math.round(x * 100)}%`, more: "busier", less: "stiller" },
  lfoHz: { what: "tremolo or wobble", is: (x) => `runs at ${x} Hz`, range: (x) => `${x} Hz`, more: "faster", less: "slower" },
  throws: { what: "throws (one hit sent to a reverb or delay)", is: (x) => `come ${x} times in 16 bars`, range: String, more: "more often", less: "less often" },
  breakShare: { what: "breaks", is: (x) => `take ${pc(x)} of the bars`, range: pc, more: "more", less: "less" },
  dropoutShare: { what: "low end", is: (x) => `drops out in ${pc(x)} of the bars`, range: pc, more: "more", less: "less" },
  longestStill: { what: "longest stretch with nothing new", is: (x) => (x ? `is ${x} bars` : "is under 8 bars"), range: String, more: "longer", less: "shorter" },
  copiedShare: { what: "bars", is: (x) => `copy an earlier bar exactly ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  changesWithNothing: { what: "section changes", is: (x) => `have nothing at the change ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  fillShare: { what: "changes", is: (x) => `have a fill ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  riserShare: { what: "changes", is: (x) => `have a riser ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  gapShare: { what: "changes", is: (x) => `have a gap or drop-out ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  impactShare: { what: "changes", is: (x) => `have an impact ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  reverseShare: { what: "changes", is: (x) => `have a reverse ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  contrastDb: { what: "loudest section", is: (x) => `is ${x} dB over the quietest`, range: (x) => `${x} dB`, more: "more contrast", less: "less contrast" },
  contrastBusy: { what: "loudest section", is: (x) => (x >= 0 ? `has ${x} more hits a second than the quietest` : `has ${-x} fewer hits a second than the quietest`), range: String, more: "more", less: "fewer" },
  contrastWidth: { what: "loudest section", is: (x) => (x >= 0 ? `is ${x} points wider than the quietest` : `is ${-x} points narrower than the quietest`), range: String, more: "more", less: "less" },
  hookRange: { what: "top line", is: (x) => `spans ${x} semitones`, range: String, more: "wider", less: "narrower" },
  hookSteps: { what: "top line", is: (x) => `moves by step ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  hookRepeat: { what: "top line", is: (x) => `repeats an earlier bar's phrase ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  hookNotes: { what: "top line", is: (x) => `has ${x} notes a bar`, range: String, more: "more", less: "fewer" },
  tensionPeaks: { what: "song", is: (x) => `has ${x} tension peaks`, range: String, more: "more", less: "fewer" },
  tensionBuilt: { what: "tension peaks", is: (x) => `are built up to ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  tensionReleased: { what: "tension peaks", is: (x) => `are let go after ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  midShare: { what: "mids", is: (x) => `hold ${pc(x)} of the energy`, range: pc, more: "more", less: "less" },
  accentSpread: { what: "drum loudness", is: (x) => `varies ${pc(x)}`, range: pc, more: "more", less: "less" },
  clubLow: { what: "low end", is: (x) => `is ${pc(x)} of what's heard on a club system`, range: pc, more: "heavier", less: "lighter" },
  subDb: { what: "very low bass (under 36 Hz)", is: (x) => `is ${x} dB against 50-100 Hz`, range: (x) => `${x} dB`, more: "more", less: "less" },
  changeEvery: { what: "changes", is: (x) => `come every ${x} bars`, range: String, more: "rarer (more static)", less: "more often (busier)" },
  onPhrase: { what: "changes", is: (x) => `land on a 4-bar line ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  longestNoChange: { what: "longest run with no change", is: (x) => `is ${x} bars`, range: String, more: "longer", less: "shorter" },
  drops: { what: "song", is: (x) => `has ${x} drops after a breakdown`, range: String, more: "more", less: "fewer" },
  dropLowDb: { what: "drops", is: (x) => `bring the low end back ${x} dB`, range: (x) => `${x} dB`, more: "harder", less: "softer" },
  dropBuilt: { what: "breakdowns", is: (x) => `build into the drop ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  dropOnPhrase: { what: "drops", is: (x) => `land on an 8-bar line ${pc(x)} of the time`, range: pc, more: "more", less: "less" },
  lowJitterMs: { what: "low end", is: (x) => `wanders ${x} ms off its beat`, range: (x) => `${x} ms`, more: "looser", less: "tighter" },
};
const ARCS: Record<string, string> = { energy: "loudness", bright: "brightness", width: "width" };
const PART = ["the start", "the first quarter", "the first third", "before the middle", "after the middle", "the last third", "the last quarter", "the end"];

/** Where a song falls outside a profile's ranges, in words, with commands to try (never run). */
export function check(m: Measures, p: Profile, opts: { project?: string; transitionsOf?: Change[]; monotonyOf?: ReturnType<typeof monotony>; drumTrack?: string | null } = {}) {
  const R = ranges(p), N = p.songs.length, out: string[] = [], suggested: string[] = [], rows: Record<string, { yours: number; median: number; p10: number; p90: number; below: number }> = {};
  const of = (share: number) => (N >= 10 ? `${Math.round(share * 100)}% of ${p.name}` : `${Math.round(share * N)} of the ${N} songs in ${p.name}`);
  for (const [k, w] of Object.entries(WORDS)) {
    const x = m[k], r = R[k];
    if (typeof x !== "number" || !r || r.n < 2) continue;
    const below = r.values.filter((v) => v < x).length / r.n, above = r.values.filter((v) => v > x).length / r.n;
    rows[k] = { yours: x, median: r.median, p10: r.p10, p90: r.p90, below: r1(below) };
    const theirs = `theirs: ${r.p10 === r.p90 ? w.range(r.median) : `${w.range(r.p10)} to ${w.range(r.p90)}`}`;
    if (x > r.p90 && below >= 0.8) out.push(`your ${w.what} ${w.is(x)}, ${w.more} than ${of(below)} (${theirs})`);
    else if (x < r.p10 && above >= 0.8) out.push(`your ${w.what} ${w.is(x)}, ${w.less} than ${of(above)} (${theirs})`);
  }
  // The arcs: the part of the song that differs most from theirs, if it's outside their range.
  for (const [a, word] of Object.entries(ARCS)) {
    let worst: { k: number; d: number; x: number; r: Range } | null = null;
    for (let k = 1; k <= ARC; k++) {
      const x = m[`${a}${k}`], r = R[`${a}${k}`];
      if (typeof x !== "number" || !r || r.n < 3) continue;
      const d = x > r.p90 ? x - r.p90 : x < r.p10 ? x - r.p10 : 0;
      if (Math.abs(d) > Math.abs(worst?.d ?? 0)) worst = { k, d, x, r };
    }
    const big = a === "energy" ? 2 : a === "bright" ? 3 : 10;
    if (worst && Math.abs(worst.d) >= big) out.push(`${PART[worst.k - 1]}: your ${word} is ${worst.d > 0 ? "higher" : "lower"} than theirs (${r1(worst.x)}${a === "energy" ? " dB under your loudest" : a === "bright" ? "% over 4 kHz" : "% side"}, theirs ${worst.r.p10} to ${worst.r.p90})`);
  }
  // The brief's own example: "3 of 5 changes have nothing, theirs have a fill or a gap".
  const tr = opts.transitionsOf;
  if (tr?.length && R.changesWithNothing && typeof m.changesWithNothing === "number" && m.changesWithNothing > R.changesWithNothing.p90) {
    const theirs = (["fill", "gap", "riser", "impact", "reverse"] as const).filter((k) => (R[`${k}Share`]?.median ?? 0) >= 0.3);
    const none = tr.filter((c) => changeText(c) === "nothing");
    out.push(`${none.length} of ${tr.length} changes have nothing${theirs.length ? `, theirs have ${theirs.map((k) => (k === "gap" ? "a gap" : k === "impact" ? "an impact" : `a ${k}`)).join(" or ")}` : ""} (bars ${none.map((c) => c.bar).join(", ")})`);
  }
  const P = opts.project ? JSON.stringify(opts.project) : null;
  if (P) {
    const drums = JSON.stringify(opts.drumTrack ?? "Drums");
    for (const c of (tr ?? []).filter((c) => changeText(c) === "nothing").slice(0, 3)) {
      if ((R.fillShare?.median ?? 0) >= 0.3) suggested.push(`togeda patterns --fill   # then: togeda pattern ${P} <a drummer's fill> --at ${c.bar - 1} --bars 1 --track ${drums} --dry-run, or write a fill into bar ${c.bar - 1} in your score file (a fill into ${c.name})`);
      if ((R.riserShare?.median ?? 0) >= 0.3) suggested.push(`togeda auto ${P} <pad or noise track> vol --shape ramp --from ${Math.max(1, c.bar - 2)} --to ${c.bar} --start -24 --end 0 --dry-run   # a riser into bar ${c.bar}`);
      if ((R.gapShare?.median ?? 0) >= 0.3) suggested.push(`togeda auto ${P} main vol ${c.bar - 1}.4.1=0 ${c.bar - 1}.4.2=-60 ${c.bar - 1}.4.4=-60 ${c.bar}=0 --dry-run   # a gap on the last beat before bar ${c.bar}`);
    }
    const mono = opts.monotonyOf;
    if (mono && R.longestStill && typeof m.longestStill === "number" && m.longestStill > R.longestStill.p90)
      for (const s of mono.stillRuns.slice(0, 2)) suggested.push(`togeda vary ${P} '#<clip in ${bars(s.fromBar, s.toBar)}>' --busier 0.4 --bar ${s.fromBar + 7} --dry-run   # something new in ${bars(s.fromBar, s.toBar)}; or write a change there in your score file`);
    if (typeof m.introBars === "number" && R.introBars && m.introBars > R.introBars.p90)
      suggested.push(`togeda section ${P} list   # then shorten the intro to about ${R.introBars.median} bars (section … delete, or move clips with move)`);
  }
  return { profile: p.name, songs: N, outside: out.length ? out : [`inside ${p.name}'s ranges on every measure`], measures: rows, suggested, ...(N < 3 ? { note: `only ${N} song${N === 1 ? "" : "s"} in ${p.name}: the ranges are rough` } : {}) };
}
/** A profile in words: each measure's median and range. */
export function showProfile(p: Profile): string {
  const R = ranges(p);
  const lines = [`${p.name}: ${p.songs.length} song${p.songs.length === 1 ? "" : "s"} (made ${p.made.slice(0, 10)})`];
  for (const [k, w] of Object.entries(WORDS)) {
    const r = R[k];
    if (!r) continue;
    lines.push(`  ${k.padEnd(20)} ${w.what} ${w.is(r.median)} (10-90%: ${w.range(r.p10)} to ${w.range(r.p90)})`);
  }
  for (const [a, word] of Object.entries(ARCS)) {
    const v = Array.from({ length: ARC }, (_, k) => R[`${a}${k + 1}`]?.median);
    if (v.every((x) => typeof x === "number")) lines.push(`  ${`${word} over the song (eighths)`.padEnd(44)} ${v.join(" ")}`);
  }
  lines.push("", ...p.songs.map((s) => `  ${s.title}${s.via === "link" ? "  (listened)" : ""}`));
  return lines.join("\n");
}

// ---------- Learning from Keep and Revert (rec 5) ----------

/** The features a decision is measured on: what the edit changed, in its bars and in the whole mix. */
export const FEATURES = ["loudness", "brightness", "busy", "lowEnd", "width", "novelty", "copied", "earCandy", "lufs", "notes"] as const;
export type Feature = (typeof FEATURES)[number];
const SAY: Record<Feature, [string, string]> = {
  loudness: ["edits that make their bars louder", "quieter ones"], brightness: ["edits that make it brighter", "darker ones"], busy: ["edits that make it busier", "sparser ones"],
  lowEnd: ["edits that add low end", "ones that take it away"], width: ["edits that make it wider", "narrower ones"], novelty: ["edits that add change from bar to bar", "steadier ones"],
  copied: ["edits that add exact repeats", "ones with fewer"], earCandy: ["edits that add fills, gaps or risers at changes", "ones with fewer"],
  lufs: ["edits that make the mix louder", "quieter ones"], notes: ["bigger edits (more notes)", "smaller ones"],
};
const SHORT: Record<Feature, [string, string]> = {
  loudness: ["louder bars", "quieter bars"], brightness: ["brighter", "darker"], busy: ["busier", "sparser"], lowEnd: ["more low end", "less low end"], width: ["wider", "narrower"],
  novelty: ["more change", "steadier"], copied: ["more exact repeats", "fewer exact repeats"], earCandy: ["more at changes", "less at changes"], lufs: ["louder mix", "quieter mix"], notes: ["more notes changed", "fewer notes changed"],
};
/** One row the model learns from: `kind` keep (y 1) or revert (y 0) of an edit's change; take: the kept take against another. */
export type Decision = { key: string; project: string; kind: "keep" | "revert" | "take"; at: number; by: string; what: string; x: Record<Feature, number>; y: 0 | 1;
  /** The words the person asked with (the ask's comment, "More energy"; words rec 2, Leo 2026-11-30), lower case. */
  words?: string };
export const decisionsFile = () => join(TASTE(), "decisions.jsonl");
/** The logged decisions; `all` keeps the markers that only say a take decision was measured (not learned from). */
export function decisions(all = false): Decision[] {
  const f = decisionsFile();
  if (!existsSync(f)) return [];
  return readFileSync(f, "utf8").split("\n").filter(Boolean).flatMap((l) => { try { const d = JSON.parse(l) as Decision; return all || d.what !== "marker" ? [d] : []; } catch { return []; } });
}
export function logDecision(d: Decision) { mkdirSync(TASTE(), { recursive: true }); appendFileSync(decisionsFile(), `${JSON.stringify(d)}\n`); }

/** A region of a song in the features above (the ear's bars a..z, 1-based), plus the whole mix's loudness. */
export function regionFeatures(ear: Ear, a: number, z: number, lufs: number, notes: number, changes: Change[]): Record<Feature, number> {
  const B = ear.bars.slice(Math.max(0, a - 1), Math.min(ear.bars.length, z)).filter((b) => b.level > -70);
  const copied = ear.copies.reduce((s, c) => s + Math.max(0, Math.min(z, c.toBar) - Math.max(a, c.fromBar) + 1), 0);
  return {
    loudness: B.length ? 10 * Math.log10(mean(B.map((b) => 10 ** (b.level / 10)))) : -80, brightness: mean(B.map((b) => mean(b.bright))), busy: mean(B.map((b) => b.on[0] + b.on[1] + b.on[2])),
    lowEnd: B.length ? 10 * Math.log10(mean(B.map((b) => 10 ** (b.band[0] / 10))) + 1e-12) : -80, width: mean(B.map((b) => b.width)),
    novelty: mean(ear.novelty.slice(Math.max(0, a - 1), z)), copied: copied / Math.max(1, z - a + 1),
    earCandy: changes.filter((c) => c.bar >= a && c.bar <= z + 1).reduce((s, c) => s + what(c).length, 0), lufs, notes: Math.log2(1 + notes),
  };
}

/**
 * A logistic fit over the feature changes (plain gradient steps with a small ridge, features scaled by their
 * spread): keep/revert rows learn w·Δ + b; takes are Bradley-Terry pairs, the kept take against each other one
 * (w·(x_kept - x_other), both ways round, no bias). So one weight per feature says how a change of that kind
 * moves the person to keep it.
 */
export function fit(rows: Decision[]) {
  const n = rows.length, scale = FEATURES.map((f) => Math.sqrt(mean(rows.map((r) => r.x[f] ** 2))) || 1);
  const X = rows.flatMap((r) => (r.kind === "take" ? [{ v: FEATURES.map((f, i) => r.x[f] / scale[i]), y: 1, b: 0 }, { v: FEATURES.map((f, i) => -r.x[f] / scale[i]), y: 0, b: 0 }] : [{ v: FEATURES.map((f, i) => r.x[f] / scale[i]), y: r.y, b: 1 }]));
  const w = FEATURES.map(() => 0);
  let bias = 0;
  const lambda = 1 / Math.max(1, n), rate = 0.5;
  for (let it = 0; it < 2000; it++) {
    const g = w.map(() => 0);
    let gb = 0;
    for (const r of X) {
      const z = r.v.reduce((s, x, i) => s + x * w[i], 0) + bias * r.b, p = 1 / (1 + Math.exp(-z)), e = p - r.y;
      r.v.forEach((x, i) => (g[i] += e * x));
      gb += e * r.b;
    }
    w.forEach((_, i) => (w[i] -= rate * (g[i] / X.length + lambda * w[i])));
    bias -= rate * (gb / X.length);
  }
  const right = X.filter((r) => (r.v.reduce((s, x, i) => s + x * w[i], 0) + bias * r.b > 0 ? 1 : 0) === r.y).length;
  return { weights: Object.fromEntries(FEATURES.map((f, i) => [f, Math.round(w[i] * 100) / 100])) as Record<Feature, number>, scale: Object.fromEntries(FEATURES.map((f, i) => [f, scale[i]])) as Record<Feature, number>, bias: Math.round(bias * 100) / 100, fits: r1(right / Math.max(1, X.length)) };
}
/** Decisions needed before the model is used for anything: below this it only says what it has. */
export const ENOUGH = 10;
export function learnedText(rows: Decision[]): string[] {
  const keeps = rows.filter((r) => r.kind === "keep").length, reverts = rows.filter((r) => r.kind === "revert").length, takes = rows.filter((r) => r.kind === "take").length;
  const head = `learned from ${rows.length} decision${rows.length === 1 ? "" : "s"} (${keeps} kept, ${reverts} reverted, ${takes} take pair${takes === 1 ? "" : "s"})`;
  if (rows.length < ENOUGH) return [head, `too few to learn from: ${ENOUGH} or more first (keep or revert agents' edits, keep takes), so nothing is ranked by it yet`];
  const f = fit(rows);
  const strength = (w: number) => (Math.abs(w) >= 1 ? "strongly" : Math.abs(w) >= 0.4 ? "clearly" : "slightly");
  const said = FEATURES.filter((k) => Math.abs(f.weights[k]) >= 0.15).sort((a, b) => Math.abs(f.weights[b]) - Math.abs(f.weights[a]))
    .map((k) => `${strength(f.weights[k])} ${f.weights[k] > 0 ? "keeps" : "reverts"} ${SAY[k][0]} (and ${f.weights[k] > 0 ? "reverts" : "keeps"} ${SAY[k][1]})`);
  return [head, `fits ${Math.round(f.fits * 100)}% of them; keeps ${Math.round(100 / (1 + Math.exp(-f.bias)))}% of edits when nothing stands out`, ...(said.length ? said : ["no feature stands out yet"])];
}
/** Candidates scored by the fitted weights: higher is more likely kept. */
export function score(rows: Decision[], x: Record<Feature, number>): number | null {
  if (rows.length < ENOUGH) return null;
  const f = fit(rows);
  return Math.round(FEATURES.reduce((s, k) => s + (f.weights[k] * x[k]) / f.scale[k], 0) * 100) / 100;
}
/** A feature change in words (the biggest few), for a candidate or a decision. */
export function deltaText(x: Record<Feature, number>): string {
  const big: Record<Feature, number> = { loudness: 1, brightness: 2, busy: 1, lowEnd: 2, width: 5, novelty: 0.02, copied: 0.15, earCandy: 1, lufs: 0.5, notes: 1 };
  const w = FEATURES.filter((k) => Math.abs(x[k]) >= big[k]).map((k) => `${SHORT[k][x[k] > 0 ? 0 : 1]} (${x[k] > 0 ? "+" : ""}${r1(x[k])})`);
  return w.length ? w.join(", ") : "little change you'd hear";
}

// ---------- Words (Leo 2026-11-30, "do recs" on teaching words) ----------

/** An ask's words as kept: the comment without @names and the bars note, lower case ("@Claude More energy" → "more energy"). */
export function askWords(body: string): string {
  return body.replace(/@[\w.-]+/g, " ").replace(/\(bars? [^)]*\)/gi, " ").replace(/\s+/g, " ").trim().toLowerCase().slice(0, 80);
}
/** Features a word is measured on: the region's own (the whole mix's loudness and the notes changed say nothing about a word). */
const WORD_FEATURES = FEATURES.filter((f) => f !== "lufs" && f !== "notes" && f !== "copied" && f !== "earCandy");
const zeroed = (x: Record<Feature, number>) => Object.fromEntries(FEATURES.map((f) => [f, WORD_FEATURES.includes(f) ? x[f] : 0])) as Record<Feature, number>;

/** Rec 2: per word asked, how many edits were kept and reverted, and what the kept ones changed (against the reverted ones). */
export function wordsLearned(rows: Decision[]): { word: string; asks: number; kept: number; reverted: number; keptChange: string | null; line: string }[] {
  const by = new Map<string, Decision[]>();
  for (const r of rows) if (r.words && r.kind !== "take") by.set(r.words, [...(by.get(r.words) ?? []), r]);
  return [...by].sort((a, b) => b[1].length - a[1].length).map(([word, rs]) => {
    const k = rs.filter((r) => r.y === 1), v = rs.filter((r) => r.y === 0);
    const avg = (xs: Decision[]) => Object.fromEntries(FEATURES.map((f) => [f, mean(xs.map((r) => r.x[f]))])) as Record<Feature, number>;
    const keptChange = k.length ? deltaText(zeroed(avg(k))) : null, revChange = v.length ? deltaText(zeroed(avg(v))) : null;
    const line = `"${word}": ${rs.length} ask${rs.length === 1 ? "" : "s"}, ${k.length} kept, ${v.length} reverted${keptChange ? `; kept edits made it ${keptChange}` : ""}${revChange ? `; reverted ones ${revChange}` : ""}`;
    return { word, asks: rs.length, kept: k.length, reverted: v.length, keptChange, line };
  });
}

/** Rec 1: bars the person marked "This Is What <word> Means", measured (taste folder words.json). */
export type WordExample = { word: string; project: string; from: number; to: number; x: Record<Feature, number>; at: number };
const wordsFile = () => join(TASTE(), "words.json");
export function wordExamples(): WordExample[] {
  try { const v = JSON.parse(readFileSync(wordsFile(), "utf8")); return Array.isArray(v) ? v as WordExample[] : []; } catch { return []; }
}
export function saveWordExamples(list: WordExample[]) { mkdirSync(TASTE(), { recursive: true }); writeFileSync(wordsFile(), JSON.stringify(list, null, 1)); }
/** A word's measured sound: the mean of its examples, or null when it has none. */
export function wordSound(word: string, list = wordExamples()): { x: Record<Feature, number>; n: number } | null {
  const xs = list.filter((e) => e.word === word);
  if (!xs.length) return null;
  return { x: Object.fromEntries(FEATURES.map((f) => [f, mean(xs.map((e) => e.x[f]))])) as Record<Feature, number>, n: xs.length };
}
/** How a region sounds next to what a word means to the person ("darker (-2.1), busier (+1)"), or null when it's close. */
export function againstWord(x: Record<Feature, number>, word: Record<Feature, number>): string | null {
  const d = zeroed(Object.fromEntries(FEATURES.map((f) => [f, x[f] - word[f]])) as Record<Feature, number>), t = deltaText(d);
  return t === "little change you'd hear" ? null : t;
}

// The score plan (Leo 2026-11-28, "do recs" 1 and 4 to "how can we fix it so better be from u and generators
// together"): the decisions a composer makes, written once into the project, and every generator follows them.
// Chords per bar (with their 7ths, 9ths and sus), an energy level from 0 to 10 per stretch of bars (or a build
// between two levels), and cue hits in seconds from the picture. Pure: the command line reads and writes the
// plan (togeda score) and checks a project against it (togeda check).
import { CH, CLAP, CRASH, K, OH, PH, RIDE, RIM, seeded, type NoteIn } from "./common";

// ---------- Chords ----------

/** A chord as the generators use it: its root and bass as pitch classes, its tones as semitones over the root (9ths as 14…). */
export type Harm = { name: string; root: number; tones: number[]; bass: number };
const NOTE: Record<string, number> = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };
const QUALITY: [RegExp, number[]][] = [
  [/^(maj|M|Δ)?$/, [0, 4, 7]], [/^(m|min|-)$/, [0, 3, 7]],
  [/^(maj7|M7|Δ7?)$/, [0, 4, 7, 11]], [/^(maj9|M9|Δ9)$/, [0, 4, 7, 11, 14]], [/^(maj13|M13)$/, [0, 4, 7, 11, 14, 21]],
  [/^7$/, [0, 4, 7, 10]], [/^9$/, [0, 4, 7, 10, 14]], [/^11$/, [0, 7, 10, 14, 17]], [/^13$/, [0, 4, 7, 10, 14, 21]],
  [/^(m7|min7|-7)$/, [0, 3, 7, 10]], [/^(m9|min9|-9)$/, [0, 3, 7, 10, 14]], [/^(m11|min11|-11)$/, [0, 3, 7, 10, 14, 17]],
  [/^(m6|min6)$/, [0, 3, 7, 9]], [/^6$/, [0, 4, 7, 9]], [/^(69|6\/9)$/, [0, 4, 7, 9, 14]], [/^(mmaj7|mM7)$/, [0, 3, 7, 11]],
  [/^sus2$/, [0, 2, 7]], [/^sus4?$/, [0, 5, 7]], [/^7sus4?$/, [0, 5, 7, 10]], [/^9sus4?$/, [0, 5, 7, 10, 14]], [/^(maj7sus2|maj9sus4?)$/, [0, 2, 7, 11]],
  [/^add9$/, [0, 4, 7, 14]], [/^(madd9|m\(add9\))$/, [0, 3, 7, 14]], [/^add11$/, [0, 4, 7, 17]],
  [/^dim$/, [0, 3, 6]], [/^dim7$/, [0, 3, 6, 9]], [/^(m7b5|ø7?)$/, [0, 3, 6, 10]], [/^(aug|\+)$/, [0, 4, 8]], [/^7(#5|\+5)$/, [0, 4, 8, 10]], [/^7b9$/, [0, 4, 7, 10, 13]], [/^7#9$/, [0, 4, 7, 10, 15]], [/^7(b13|#5b9)$/, [0, 4, 7, 10, 20]], [/^7#11$/, [0, 4, 7, 10, 18]],
  [/^(maj7#11|M7#11)$/, [0, 4, 7, 11, 18]], [/^m7b9$/, [0, 3, 7, 10, 13]], [/^13sus4?$/, [0, 5, 7, 10, 14, 21]], [/^(m\/maj9|mM9)$/, [0, 3, 7, 11, 14]],
];
const pc = (n: number) => ((n % 12) + 12) % 12;
function noteOf(s: string): number | null {
  const m = /^([A-Ga-g])([#b♯♭]?)$/.exec(s);
  if (!m) return null;
  return pc(NOTE[m[1].toUpperCase()] + (m[2] === "#" || m[2] === "♯" ? 1 : m[2] === "b" || m[2] === "♭" ? -1 : 0));
}
/** "Fmaj9", "Bb", "Am7", "Gsus4", "C/E", "A7": the chord, or null. */
export function parseChord(name: string): Harm | null {
  const m = /^([A-Ga-g][#b♯♭]?)(.*?)(?:\/([A-Ga-g][#b♯♭]?))?$/.exec(name.trim());
  if (!m) return null;
  const root = noteOf(m[1]);
  const q = QUALITY.find(([re]) => re.test(m[2]));
  if (root === null || !q) return null;
  const bass = m[3] ? noteOf(m[3]) : root;
  if (bass === null) return null;
  return { name: name.trim(), root, tones: q[1], bass };
}
/** The pitch classes a chord sounds. */
export const chordClasses = (h: Harm) => [...new Set([h.bass, ...h.tones.map((t) => pc(h.root + t))])];

/**
 * Chords by bar: "1=Fmaj9 3=Bbmaj9 4=Am7" (each holds until the next), or one a bar from `first`:
 * "F Bb Am Gm C" ("-" or "%" holds the one before, "|" between bars is fine).
 */
export function parseChords(text: string, first = 1): { bar: number; chord: string }[] {
  const toks = text.split(/[\s,|]+/).filter(Boolean), out: { bar: number; chord: string }[] = [];
  let bar = first;
  for (const t of toks) {
    const m = /^(\d+)=(.+)$/.exec(t);
    if (m) { bar = Number(m[1]); if (!parseChord(m[2])) throw new Error(`--chords: "${m[2]}" isn't a chord (Fmaj9, Bb, Am7, Gsus4, C/E…)`); out.push({ bar, chord: m[2] }); bar++; continue; }
    if (t === "-" || t === "%") { bar++; continue; }
    if (!parseChord(t)) throw new Error(`--chords: "${t}" isn't a chord (Fmaj9, Bb, Am7, Gsus4, C/E…)`);
    out.push({ bar, chord: t });
    bar++;
  }
  return out.sort((a, b) => a.bar - b.bar);
}

// ---------- Energy ----------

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

// ---------- Cues ----------

export type Cue = { at: number; label?: string };
/** "1.75s,4.25s", "1.75 4.25", "0:04.25", "1.75s=title": seconds, with an optional name. */
export function parseCues(text: string): Cue[] {
  return text.split(/[\s,]+/).filter(Boolean).map((t) => {
    const [time, label] = t.split("=");
    const m = /^(?:(\d+):)?(\d+(?:\.\d+)?)s?$/.exec(time);
    if (!m) throw new Error(`--cues: "${t}" is seconds (1.75s), m:ss.s, or with a name (1.75s=title)`);
    return { at: Math.round(((m[1] ? Number(m[1]) * 60 : 0) + Number(m[2])) * 1000) / 1000, ...(label ? { label } : {}) };
  }).sort((a, b) => a.at - b.at);
}

export type ScorePlan = { chords: { bar: number; chord: string }[]; energy: EnergyMark[]; cues: Cue[] };
export const emptyPlan = (): ScorePlan => ({ chords: [], energy: [], cues: [] });
/** A stored plan read back (anything unexpected left out). */
export function readPlan(v: unknown): ScorePlan | null {
  const p = v as Partial<ScorePlan> | null;
  if (!p || typeof p !== "object") return null;
  const chords = Array.isArray(p.chords) ? p.chords.filter((c) => typeof c?.bar === "number" && typeof c?.chord === "string" && parseChord(c.chord)) : [];
  const energy = Array.isArray(p.energy) ? p.energy.filter((e) => typeof e?.from === "number" && (e.level === "build" || typeof e.level === "number")) : [];
  const cues = Array.isArray(p.cues) ? p.cues.filter((c) => typeof c?.at === "number") : [];
  return chords.length || energy.length || cues.length ? { chords, energy, cues } : null;
}
/** The chord at a project bar (1-based): the last one at or before it. */
export function chordAtBar(plan: ScorePlan, bar: number): Harm | null {
  const c = [...plan.chords].reverse().find((x) => x.bar <= bar) ?? plan.chords[0];
  return c ? parseChord(c.chord) : null;
}
/** The plan as lines a person reads. */
export function planText(plan: ScorePlan, barOfSecond?: (s: number) => string): string[] {
  const out: string[] = [];
  if (plan.chords.length) out.push(`chords: ${plan.chords.map((c) => `${c.bar}=${c.chord}`).join(" ")}`);
  if (plan.energy.length) out.push(`energy: ${plan.energy.map((e) => `${e.from}${e.to ? `-${e.to}` : ""}=${e.level}`).join(" ")}`);
  if (plan.cues.length) out.push(`cues: ${plan.cues.map((c) => `${c.at}s${c.label ? `=${c.label}` : ""}${barOfSecond ? ` (${barOfSecond(c.at)})` : ""}`).join(", ")}`);
  return out.length ? out : ["no score plan yet"];
}

// ---------- Voicings ----------

/**
 * A chord voiced near a pitch: its tones in close position, at most `max` of them (the 5th goes first, then
 * the root, as a player leaves them out), the inversion that moves least from the chord before (else nearest
 * the centre).
 */
export function voicing(h: Harm, opts: { center?: number; max?: number; prev?: number[] } = {}): number[] {
  const center = opts.center ?? 62, max = opts.max ?? 4;
  let ts = [...new Set(h.tones.map((t) => pc(t)))];
  while (ts.length > max && ts.includes(7) && ts.length > 3) ts = ts.filter((t) => t !== 7);
  while (ts.length > max && ts.includes(0)) ts = ts.filter((t) => t !== 0);
  ts = ts.slice(0, max).sort((a, b) => a - b);
  const pcs = ts.map((t) => pc(h.root + t));
  let best: number[] = [], score = Infinity;
  for (let inv = 0; inv < pcs.length; inv++) {
    for (const lowOct of [-1, 0, 1]) {
      const order = [...pcs.slice(inv), ...pcs.slice(0, inv)];
      let p = center - 6 + lowOct * 12 + pc(order[0] - (center - 6)), out = [p];
      for (const x of order.slice(1)) { p += pc(x - p) || 12; out.push(p); }
      if (out[0] < 40 || out[out.length - 1] > 88) continue;
      const mid = (out[0] + out[out.length - 1]) / 2;
      const s = opts.prev?.length ? out.reduce((a, q) => a + Math.min(...opts.prev!.map((r) => Math.abs(r - q))), 0) + Math.abs(mid - center) * 0.3 : Math.abs(mid - center);
      if (s < score) { score = s; best = out; }
    }
  }
  return best;
}
/** The chord's bass note low (E1 to D#2, C3 being middle C). */
export const bassPitch = (h: Harm) => 40 + pc(h.bass - 4);
/** An interval over the chord's root moved to the chord's nearest tone (keeping its octave): an acid line's 3rd becomes this chord's 3rd. */
export function snapToChord(interval: number, h: Harm): number {
  const oct = Math.floor(interval / 12) * 12, x = pc(interval), tones = [...new Set(h.tones.map(pc))];
  let best = tones[0] ?? 0;
  for (const t of tones) if (Math.abs(t - x) < Math.abs(best - x)) best = t;
  return oct + best;
}

// ---------- Shaping notes by the plan ----------

const DRUM_HATS = new Set([CH, PH, OH, RIDE, 53, 70, 82]);
/**
 * Notes shaped by the energy of each bar (0-10): softer when low; under 6 the hats and comping thin to 8ths, under
 * 5 the ghosts go, under 1 nothing plays; at 8 and over the hats fill to 16ths. `drums` says it's a drum part;
 * `thin` false (a drummer's take, a saved part) only changes loudness, never the notes played.
 */
export function shapeEnergy(notes: NoteIn[], level: (bar: number) => number, beats: number, drums: boolean, thin = true): NoteIn[] {
  const out: NoteIn[] = [];
  const bars = new Map<number, NoteIn[]>();
  for (const n of notes) { const b = Math.floor(n.at / beats + 1e-9); (bars.get(b) ?? bars.set(b, []).get(b)!).push(n); }
  for (const [b, list] of bars) {
    const e = level(b);
    if (!Number.isFinite(e)) { out.push(...list); continue; }
    if (e < 1 && thin) continue;
    const scale = 0.45 + 0.055 * e;
    for (const n of list) {
      const p = Number(n.pitch), pos = n.at - b * beats, v = n.velocity ?? 100;
      const on8th = Math.abs(pos * 2 - Math.round(pos * 2)) < 0.01;
      if (!thin) { out.push({ ...n, velocity: clampV(v * Math.max(0.7, scale)) }); continue; }
      if (drums && e < 6 && DRUM_HATS.has(p) && !on8th) continue;
      if (e < 5 && v < 70 && p !== CRASH) continue;
      // Under 6 the comping thins: no 16ths, and the stabs off beats 2 and 4 drop out.
      if (!drums && e < 6 && n.length < 1 && (!on8th || (Math.abs(pos - Math.round(pos)) > 0.01 && Math.floor(pos) % 2 === 1))) continue;
      out.push({ ...n, velocity: clampV(v * scale) });
    }
    if (drums && thin && e >= 8) {
      const hats = list.filter((n) => Number(n.pitch) === CH);
      if (hats.length && hats.length < beats * 4)
        for (let s = 0; s < beats * 4; s++) { const at = b * beats + s / 4; if (!hats.some((h) => Math.abs(h.at - at) < 0.06)) out.push({ pitch: CH, at, length: 0.12, velocity: clampV(52 * scale) }); }
    }
  }
  return out.sort((a, b) => a.at - b.at);
}
export const clampV = (v: number) => Math.max(1, Math.min(127, Math.round(v)));
export type Part = "drums" | "bass" | "chords" | "arp" | "melody";
/**
 * The cue hits (beats from the part's start): drums put a kick and a crash on each and leave the 8th before
 * it open; chords and arps a full stab of the chord there; the bass its chord's root; a melody moves its
 * nearest note onto it (else adds a chord tone), accented. "open" leaves the cue itself empty instead.
 */
export function hitCues(notes: NoteIn[], part: Part, cues: number[], harmAt: ((beat: number) => Harm | null) | null, mode: "hit" | "open" = "hit", levelAt?: (beat: number) => number): NoteIn[] {
  let out = [...notes];
  for (const c of cues) {
    if (mode === "open") { out = out.filter((n) => n.at < c - 0.5 || n.at > c + 0.25); continue; }
    if (part === "drums") {
      out = out.filter((n) => !(n.at >= c - 0.5 && n.at < c - 0.02) && !(Math.abs(n.at - c) < 0.02 && Number(n.pitch) !== K && Number(n.pitch) !== CRASH));
      out = out.filter((n) => !(Math.abs(n.at - c) < 0.02));
      // A crash only where the music is up (6 and over, or no plan); in the quiet a kick alone marks it.
      const e = levelAt?.(c) ?? NaN;
      if (e < 1 && thin) continue;
      out.push({ pitch: K, at: c, length: 0.25, velocity: e < 6 ? 118 : 124 });
      if (!(e < 6)) out.push({ pitch: CRASH, at: c, length: 2, velocity: 118 });
    } else {
      const h = harmAt?.(c) ?? null;
      if (part === "melody") {
        const near = out.filter((n) => Math.abs(n.at - c) <= 0.5).sort((a, b) => Math.abs(a.at - c) - Math.abs(b.at - c))[0];
        if (near) { near.at = c; near.velocity = 122; continue; }
        if (h) out.push({ pitch: voicing(h, { center: 74, max: 3 })[2] ?? 74, at: c, length: 0.5, velocity: 122 });
        continue;
      }
      out = out.filter((n) => Math.abs(n.at - c) >= 0.12);
      if (!h) continue;
      if (part === "bass") out.push({ pitch: bassPitch(h), at: c, length: 0.5, velocity: 124 });
      else for (const p of voicing(h, { max: part === "arp" ? 3 : 5 })) out.push({ pitch: p, at: c, length: 0.45, velocity: 120 });
    }
  }
  return out.sort((a, b) => a.at - b.at);
}
/**
 * Velocity as a player varies it (on by default; --straight leaves it): the downbeat and beat 3 a little
 * over, the 8th off the beat a little under, the 16ths in between further under, and a small scatter that is
 * the same at the same place in every bar (a loop played the same stays a loop; `vary` and takes change it).
 * Cue hits and crashes (118 and over) stay as they are. A tune takes less of it (`amount`): its quieter notes
 * still have to be heard as the line.
 */
export function humanize(notes: NoteIn[], seed = 1, beats = 4, amount = 1): NoteIn[] {
  return notes.map((n) => {
    const v = n.velocity ?? 100;
    if (v >= 118) return n;
    const pos = ((n.at % beats) + beats) % beats, inBeat = pos - Math.floor(pos + 1e-9);
    const shape = inBeat < 0.02 ? (Math.floor(pos + 1e-9) % 2 === 0 ? 0.08 : 0.03) : Math.abs(inBeat - 0.5) < 0.02 ? -0.05 : -0.13;
    const scatter = seeded(seed * 7919 + Math.round(pos * 48) * 131 + Number(n.pitch) * 17)() - 0.5;
    return { ...n, velocity: clampV(v * (1 + shape * amount) + scatter * 14 * amount) };
  });
}

// ---------- The project's own drums ----------

/** A drum note's piece, by General MIDI. */
export function pieceOf(p: number): string {
  if (p === 35 || p === 36) return "kick";
  if (p === 38 || p === 40) return "snare";
  if (p === CLAP) return "clap";
  if (p === RIM) return "rim";
  if (p === CH || p === PH) return "hat";
  if (p === OH) return "openhat";
  if ([49, 52, 55, 57].includes(p)) return "crash";
  if ([51, 53, 59].includes(p)) return "ride";
  if ([41, 43, 45, 47, 48, 50].includes(p)) return "tom";
  if ([69, 70, 82].includes(p)) return "shaker";
  return "perc";
}
const PIECE_NAMES: [string, RegExp][] = [
  ["openhat", /open/i], ["kick", /kick|\bbd\b|bass ?drum/i], ["snare", /snare|\bsd\b/i], ["clap", /clap/i], ["rim", /rim/i],
  ["crash", /crash|cymbal/i], ["ride", /ride/i], ["tom", /tom/i], ["shaker", /shaker|shake|maraca|tamb/i], ["hat", /hat|\bhh\b/i], ["perc", /perc|conga|bongo/i],
];
/** Which piece a drum track plays, from its name ("Kick", "OpenHat", "Hi-Hat"…), or null. */
export const pieceOfTrack = (name: string) => PIECE_NAMES.find(([, re]) => re.test(name))?.[0] ?? null;
/** What a missing piece plays on instead: a clap on the snare, an open hat or ride on the hat, a tom on the snare. */
const STAND_IN: Record<string, string[]> = { clap: ["snare"], snare: ["clap"], rim: ["snare", "clap"], openhat: ["hat"], ride: ["hat"], tom: ["snare"], shaker: ["hat"], perc: ["rim", "snare"] };
export type Kit = Record<string, { track: string; pitch: number }>;
/**
 * Drum notes split onto the project's own drum tracks (one sound each, as Kick, Snare, Hat…): each piece onto
 * its track at the note that track plays; a piece with no track on its stand-in (toms on the snare), else
 * left out. Says what moved and what was left out.
 */
export function routeDrums(notes: NoteIn[], kit: Kit): { byTrack: Map<string, NoteIn[]>; moved: string[]; dropped: string[] } {
  const byTrack = new Map<string, NoteIn[]>(), moved = new Set<string>(), dropped = new Set<string>();
  for (const n of notes) {
    const piece = pieceOf(Number(n.pitch));
    let to = kit[piece];
    if (!to) { const s = (STAND_IN[piece] ?? []).find((x) => kit[x]); if (s) { to = kit[s]; moved.add(`${piece === "tom" ? "toms" : piece} on ${to.track}`); } }
    if (!to) { dropped.add(piece === "tom" ? "toms" : piece); continue; }
    (byTrack.get(to.track) ?? byTrack.set(to.track, []).get(to.track)!).push({ ...n, pitch: to.pitch, velocity: piece === "tom" ? clampV((n.velocity ?? 100) * 0.85) : n.velocity });
  }
  return { byTrack, moved: [...moved], dropped: [...dropped] };
}

// ---------- Measuring a project against its plan ----------

/** How much a note adds to a bar's energy: loud, long and low pieces more than soft short hats. */
export function noteEnergy(pitch: number, velocity: number, length: number, drums: boolean): number {
  const v = (velocity / 127) ** 2;
  if (drums) { const piece = pieceOf(pitch); return v * ({ kick: 3, snare: 1.6, clap: 1.6, crash: 3, openhat: 0.8, tom: 1.2, rim: 0.6 } as Record<string, number>)[piece] || v * 0.45; }
  return v * Math.min(1.5, 0.4 + length) * (pitch < 48 ? 1.6 : 1);
}

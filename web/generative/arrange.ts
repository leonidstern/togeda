// A whole song from the generative side (Leo 2026-11-28, "do recs" 1): a genre's form (sections and bar
// counts) filled part by part: drums with a fill at each section's end, a build before a drop, the drop's
// crash, a break with the kick out; a bass locked to the kick; pads in the quiet parts, arps in the drops.
// Pure: returns the plan; the command line writes it into the project.
import { CRASH, fitTime, TIME_44, type Key, type NoteIn, type Time } from "./common";
import { DRUMS, progression, ruleNotes } from "./rules";
import { bassFromKick, euclidArp, kickSteps, motifMelody } from "./pitched";
import { energySections, hitCues, humanize, shapeEnergy, type EnergyMark, type Harm, type Part } from "./score";

/**
 * A form from the score plan's energy (Leo 2026-11-28, "do recs" 1): each run of bars at one level a section, named
 * by the section marker it starts in (else by its kind): a build is a build, 3 and under is low at the ends and a
 * break between, the rest full.
 */
export function formFromPlan(energy: EnergyMark[], bars: number, nameAt: (bar: number) => string | null): (Section & { level: number })[] {
  const secs = energySections(energy, bars);
  return secs.map((x, i) => {
    const energy: Section["energy"] = x.kind === "build" ? "build" : x.level <= 3 ? (i === 0 || i === secs.length - 1 ? "low" : "break") : "high";
    const named = nameAt(x.from);
    return { name: named ?? (energy === "build" ? "Build" : energy === "low" ? (i === 0 ? "Intro" : "Outro") : energy === "break" ? "Break" : "Main"), bars: x.to - x.from + 1, energy, level: x.level };
  });
}

export type Section = { name: string; bars: number; energy: "low" | "build" | "high" | "break" };
// The genre's usual tempo is a suggestion (arrange --bpm takes it); patterns play at the project's own.
export const FORMS: Record<string, { bpm: number; form: Section[]; bass: "on" | "gaps" | "rule"; bassRule?: string }> = {
  house: { bpm: 124, bass: "gaps", form: [s("Intro", 16, "low"), s("Build", 8, "build"), s("Drop", 16, "high"), s("Break", 8, "break"), s("Build", 8, "build"), s("Drop", 16, "high"), s("Outro", 16, "low")] },
  techno: { bpm: 130, bass: "rule", bassRule: "bass-rolling", form: [s("Intro", 16, "low"), s("Groove", 16, "high"), s("Break", 8, "break"), s("Build", 8, "build"), s("Peak", 32, "high"), s("Outro", 16, "low")] },
  trance: { bpm: 138, bass: "gaps", form: [s("Intro", 16, "low"), s("Build", 16, "build"), s("Drop", 16, "high"), s("Breakdown", 16, "break"), s("Build", 8, "build"), s("Drop", 16, "high"), s("Outro", 16, "low")] },
  garage: { bpm: 132, bass: "on", form: [s("Intro", 8, "low"), s("Verse", 16, "high"), s("Drop", 16, "high"), s("Break", 8, "break"), s("Drop", 16, "high"), s("Outro", 8, "low")] },
  breakbeat: { bpm: 130, bass: "on", form: [s("Intro", 8, "low"), s("Main", 16, "high"), s("Break", 8, "break"), s("Build", 8, "build"), s("Main", 16, "high"), s("Outro", 8, "low")] },
  dnb: { bpm: 174, bass: "rule", bassRule: "bass-reese", form: [s("Intro", 16, "low"), s("Build", 8, "build"), s("Drop", 32, "high"), s("Break", 16, "break"), s("Build", 8, "build"), s("Drop", 32, "high"), s("Outro", 16, "low")] },
  dubstep: { bpm: 140, bass: "rule", bassRule: "bass-sub", form: [s("Intro", 16, "low"), s("Build", 8, "build"), s("Drop", 16, "high"), s("Break", 8, "break"), s("Build", 8, "build"), s("Drop", 16, "high"), s("Outro", 8, "low")] },
  trap: { bpm: 140, bass: "rule", bassRule: "bass-sub", form: [s("Intro", 8, "low"), s("Hook", 16, "high"), s("Verse", 16, "high"), s("Hook", 16, "high"), s("Bridge", 8, "break"), s("Hook", 16, "high"), s("Outro", 8, "low")] },
  electro: { bpm: 125, bass: "on", form: [s("Intro", 8, "low"), s("Main", 16, "high"), s("Break", 8, "break"), s("Main", 16, "high"), s("Outro", 8, "low")] },
};
function s(name: string, bars: number, energy: Section["energy"]): Section { return { name, bars, energy }; }

export type PartClip = { part: "Drums" | "Bass" | "Chords" | "Arp" | "Melody"; at: number; bars: number; name: string; notes: NoteIn[] };
/**
 * A form written out ("intro 8, build 8, drop 16, break 4, drop 16"): each part's name and bars; its
 * energy from its name (intro, outro: low; build, rise, riser: build; break, bridge, breakdown: break;
 * anything else: full), or said after it ("verse 16 low").
 */
export function parseForm(text: string): Section[] {
  return text.split(/[,;\n]+/).map((x) => x.trim()).filter(Boolean).map((part) => {
    const m = /^(.*?)\s+(\d+)(?:\s+(low|build|high|break))?$/i.exec(part);
    if (!m) throw new Error(`--form: "${part}" is "<name> <bars> [low|build|high|break]"`);
    const name = m[1].trim(), n = m[1].toLowerCase();
    const energy = (m[3]?.toLowerCase() as Section["energy"]) ?? (/intro|outro/.test(n) ? "low" : /build|rise/.test(n) ? "build" : /break|bridge/.test(n) ? "break" : "high");
    return { name: name[0].toUpperCase() + name.slice(1), bars: Math.max(1, Number(m[2])), energy };
  });
}
/** A form stretched or shrunk to about `bars` bars, each part kept to whole multiples of 2 bars (at least 2). */
function fitForm(form: Section[], bars: number): Section[] {
  const total = form.reduce((a, x) => a + x.bars, 0), k = bars / total;
  const out = form.map((x) => ({ ...x, bars: Math.max(2, Math.round((x.bars * k) / 2) * 2) }));
  let diff = bars - out.reduce((a, x) => a + x.bars, 0);
  for (let i = out.length - 1; diff !== 0 && i >= 0; i--) { const step = Math.sign(diff) * Math.min(Math.abs(diff), diff > 0 ? 8 : out[i].bars - 2); out[i].bars += step; diff -= step; }
  return out;
}
/** The plan for a genre: sections (start bar, 0-based) and each part's clips with notes. */
export function arrangeSong(genre: string, key: Key, opts: { melody?: boolean; seed?: number; form?: (Section & { level?: number })[]; bars?: number; time?: Time;
  /** The plan: each bar's energy (0-based from the song's start), cue hits in beats from it, a player's velocities unless straight. */
  energy?: (bar: number) => number; cues?: number[]; straight?: boolean } = {}): { bpm: number; sections: (Section & { at: number; level?: number })[]; clips: PartClip[] } {
  const f = FORMS[genre];
  if (!f) throw new Error(`arrange: a genre of ${Object.keys(FORMS).join(", ")}`);
  if (!DRUMS[genre]) throw new Error(`no drum rule for ${genre}`);
  const time = opts.time ?? TIME_44;
  let form = opts.form ?? f.form;
  if (opts.bars) form = fitForm(form, opts.bars);
  const sections: (Section & { at: number; level?: number })[] = [];
  let at = 0;
  for (const sec of form) { sections.push({ ...sec, at }); at += sec.bars; }
  const clips: PartClip[] = [];
  sections.forEach((sec, i) => {
    const next = sections[i + 1];
    // From the plan: a quiet start or end (2 and under) keeps the drums and bass out; the comping comes in from 4.
    const lvl = sec.level ?? (sec.energy === "high" ? 8 : sec.energy === "build" ? 6 : 3);
    if (opts.energy && lvl <= 2) { clips.push({ part: "Chords", at: sec.at, bars: sec.bars, name: `${sec.name} chords`, notes: ruleNotes("pads", sec.bars, shift(key, sec.at)) }); return; }
    // Drums: the section's body, then its last bar a fill (or the whole build).
    let drums: NoteIn[];
    const k = shift(key, sec.at);
    if (sec.energy === "build") drums = ruleNotes(`${genre}-build`, sec.bars, key);
    else if (sec.energy === "break") drums = ruleNotes(`${genre}-break`, sec.bars, key);
    else {
      // A drop after a build opens on the drop bar, the fullest there is.
      const dropIn = sec.energy === "high" && sections[i - 1]?.energy === "build" && sec.bars >= 2;
      const body = dropIn ? [...ruleNotes(`${genre}-drop`, 1, key), ...ruleNotes(genre, sec.bars - 2, key).map((n) => ({ ...n, at: n.at + 4 }))] : ruleNotes(genre, sec.bars - 1, key), fill = ruleNotes(`${genre}-fill`, 1, key).map((n) => ({ ...n, at: n.at + (sec.bars - 1) * 4 }));
      drums = sec.energy === "low" ? [...body, ...fill].filter((n) => (i === 0 ? n.at >= sec.bars * 2 || Number(n.pitch) !== 36 : true)) : [...body, ...(next ? fill : ruleNotes(genre, 1, key).map((n) => ({ ...n, at: n.at + (sec.bars - 1) * 4 })))];
      // The drop: a crash on its one.
      if (sec.energy === "high" && sections[i - 1]?.energy === "build" && !dropIn) drums.push({ pitch: CRASH, at: 0, length: 2, velocity: 120 });
    }
    clips.push({ part: "Drums", at: sec.at, bars: sec.bars, name: `${sec.name} drums`, notes: drums });
    // Bass: in the full parts, locked to this section's kicks or the genre's own line.
    if (sec.energy === "high" || (sec.energy === "build" && genre !== "trance")) {
      const bass = f.bass === "rule" ? ruleNotes(f.bassRule!, sec.bars, k) : bassFromKick(kickSteps(drums, sec.bars), k, f.bass);
      if (bass.length) clips.push({ part: "Bass", at: sec.at, bars: sec.bars, name: `${sec.name} bass`, notes: bass });
    }
    // Chords: pads in the quiet parts, stabs in the full ones.
    clips.push({ part: "Chords", at: sec.at, bars: sec.bars, name: `${sec.name} chords`, notes: ruleNotes(sec.energy === "high" || (opts.energy && lvl >= 4 && sec.energy !== "break") ? "stabs" : "pads", sec.bars, k) });
    // Arp: a Euclidean arp in the drops and builds.
    if (sec.energy === "high" || sec.energy === "build") clips.push({ part: "Arp", at: sec.at, bars: sec.bars, name: `${sec.name} arp`, notes: euclidArp(sec.bars, k, sec.energy === "high" ? 7 : 5) });
    if (opts.melody && (sec.energy === "high" || sec.energy === "break")) clips.push({ part: "Melody", at: sec.at, bars: sec.bars, name: `${sec.name} melody`, notes: motifMelody(sec.bars, k, opts.seed ?? 1) });
  });
  // Written in 4/4 16ths: fitted to the project's time (a 7/8 song, a triplet grid).
  for (const c of clips) c.notes = fitTime(c.notes, c.bars, time);
  // A player's velocities, then the plan's energy bar by bar and its cue hits.
  const PART: Record<PartClip["part"], Part> = { Drums: "drums", Bass: "bass", Chords: "chords", Arp: "arp", Melody: "melody" };
  for (const c of clips) {
    if (!opts.straight) c.notes = humanize(c.notes, (opts.seed ?? 1) + c.at, time.beats, c.part === "Melody" ? 0.3 : 1);
    if (opts.energy) c.notes = shapeEnergy(c.notes, (b) => opts.energy!(c.at + b), time.beats, c.part === "Drums");
    const cues = (opts.cues ?? []).map((x) => x - c.at * time.beats).filter((x) => x >= 0 && x < c.bars * time.beats);
    if (cues.length) c.notes = hitCues(c.notes, PART[c.part], cues, (beat) => harmOf(key, c.at + Math.floor(beat / time.beats)), "hit", opts.energy ? (beat) => opts.energy!(c.at + Math.floor(beat / time.beats)) : undefined);
  }
  return { bpm: f.bpm, sections, clips };
}

/** The key with its chords read from `at` bars on (a section's own bar 0 is the song's bar `at`). */
const shift = (key: Key, at: number): Key => (key.chordAt ? { ...key, chordAt: (b) => key.chordAt!(at + b) } : key);
function harmOf(key: Key, bar: number): Harm | null {
  const h = key.chordAt?.(bar);
  if (h) return h;
  const c = progression(key)[((bar % 4) + 4) % 4], root = (key.root + c[0]) % 12;
  return { name: "", root, tones: c.map((x) => x - c[0]), bass: root };
}

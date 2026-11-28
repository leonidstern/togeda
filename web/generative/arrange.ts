// A whole song from the generative side (Leo 2026-11-28, "do recs" 1): a genre's form (sections and bar
// counts) filled part by part: drums with a fill at each section's end, a build before a drop, the drop's
// crash, a break with the kick out; a bass locked to the kick; pads in the quiet parts, arps in the drops.
// Pure: returns the plan; the command line writes it into the project.
import { CRASH, fitTime, TIME_44, type Key, type NoteIn, type Time } from "./common";
import { DRUMS, ruleNotes } from "./rules";
import { bassFromKick, euclidArp, kickSteps, motifMelody } from "./pitched";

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

export type PartClip = { part: "Drums" | "Bass" | "Chords" | "Arp" | "Melody" | (string & {}); at: number; bars: number; name: string; notes: NoteIn[] };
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
export function arrangeSong(genre: string, key: Key, opts: { melody?: boolean; seed?: number; form?: Section[]; bars?: number; time?: Time } = {}): { bpm: number; sections: (Section & { at: number })[]; clips: PartClip[] } {
  const f = FORMS[genre];
  if (!f) throw new Error(`arrange: a genre of ${Object.keys(FORMS).join(", ")}`);
  if (!DRUMS[genre]) throw new Error(`no drum rule for ${genre}`);
  const time = opts.time ?? TIME_44;
  let form = opts.form ?? f.form;
  if (opts.bars) form = fitForm(form, opts.bars);
  const sections: (Section & { at: number })[] = [];
  let at = 0;
  for (const sec of form) { sections.push({ ...sec, at }); at += sec.bars; }
  const clips: PartClip[] = [];
  sections.forEach((sec, i) => {
    const next = sections[i + 1];
    // Drums: the section's body, then its last bar a fill (or the whole build).
    let drums: NoteIn[];
    if (sec.energy === "build") drums = ruleNotes(`${genre}-build`, sec.bars, key);
    else if (sec.energy === "break") drums = ruleNotes(`${genre}-break`, sec.bars, key);
    else {
      const body = ruleNotes(genre, sec.bars - 1, key), fill = ruleNotes(`${genre}-fill`, 1, key).map((n) => ({ ...n, at: n.at + (sec.bars - 1) * 4 }));
      drums = sec.energy === "low" ? [...body, ...fill].filter((n) => (i === 0 ? n.at >= sec.bars * 2 || Number(n.pitch) !== 36 : true)) : [...body, ...(next ? fill : ruleNotes(genre, 1, key).map((n) => ({ ...n, at: n.at + (sec.bars - 1) * 4 })))];
      // The drop: a crash on its one.
      if (sec.energy === "high" && sections[i - 1]?.energy === "build") drums.push({ pitch: CRASH, at: 0, length: 2, velocity: 120 });
    }
    clips.push({ part: "Drums", at: sec.at, bars: sec.bars, name: `${sec.name} drums`, notes: drums });
    // Bass: in the full parts, locked to this section's kicks or the genre's own line.
    if (sec.energy === "high" || (sec.energy === "build" && genre !== "trance")) {
      const bass = f.bass === "rule" ? ruleNotes(f.bassRule!, sec.bars, key) : bassFromKick(kickSteps(drums, sec.bars), key, f.bass);
      if (bass.length) clips.push({ part: "Bass", at: sec.at, bars: sec.bars, name: `${sec.name} bass`, notes: bass });
    }
    // Chords: pads in the quiet parts, stabs in the full ones.
    clips.push({ part: "Chords", at: sec.at, bars: sec.bars, name: `${sec.name} chords`, notes: ruleNotes(sec.energy === "high" ? "stabs" : "pads", sec.bars, key) });
    // Arp: a Euclidean arp in the drops and builds.
    if (sec.energy === "high" || sec.energy === "build") clips.push({ part: "Arp", at: sec.at, bars: sec.bars, name: `${sec.name} arp`, notes: euclidArp(sec.bars, key, sec.energy === "high" ? 7 : 5) });
    if (opts.melody && (sec.energy === "high" || sec.energy === "break")) clips.push({ part: "Melody", at: sec.at, bars: sec.bars, name: `${sec.name} melody`, notes: motifMelody(sec.bars, key, opts.seed ?? 1) });
  });
  // Written in 4/4 16ths: fitted to the project's time (a 7/8 song, a triplet grid).
  for (const c of clips) c.notes = fitTime(c.notes, c.bars, time);
  return { bpm: f.bpm, sections, clips };
}

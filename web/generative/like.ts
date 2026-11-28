// A whole draft from a taste profile (Leo 2026-11-28, "arrange --like", "why not drums/melody?"): the form, the
// energy over the song, builds and transitions, the chords' rhythm and a progression, the drums and a top line, each
// drawn from the profile songs' numbers (their shapes, togeda's taste.ts shapeOf), never from their notes: the chords
// are a new loop walked through the numerals the songs move between (and never one song's own loop), the drums are
// each step's chance of a hit across the songs, the top line a new one with their range, steps and leaps, density,
// off-beat share and how often a bar's phrase comes back. Pure: returns the plan; the command line writes it.
import { CH, CRASH, fitTime, K, S, seeded, TIME_44, type Key, type NoteIn, type Time } from "./common";
import type { PartClip, Section } from "./arrange";
import { roleClips, type Role, type Variation } from "./roles";

/** What like.ts needs of a profile song (taste.ts Shape and a few measures). */
export type LikeSong = {
  bpm: number; minor: boolean; sections: { bars: number; db: number }[];
  drums: { kick: number[]; snare: number[]; hats: number[] } | null; swing: number | null; feel: Record<string, number>;
  chords: { loop: string[]; barsPerChord: number; outside: number } | null;
  melody: { range: number; steps: number; leaps: number; notesPerBar: number; offbeat: number; comesBack: number; rising: number } | null;
  fillShare?: number | null; gapShare?: number | null; impactShare?: number | null; tensionBuilt?: number | null; introBars?: number | null;
  contrastDb?: number | null; longestStill?: number | null; fullEnergyBar?: number | null;
  busyLow?: number | null; busyMid?: number | null; busyHigh?: number | null; breakShare?: number | null;
  /** The story's curves (vibe.ts storyOf), 0-1 over the song: energy and density. */
  story?: { energy: number[]; density: number[]; resolves: string | null; atOnce?: boolean } | null;
  /** The harmony's mode as the vibe read heard it (Aeolian, Dorian, Phrygian, Ionian, Mixolydian, Lydian). */
  mode?: string | null;
  /** The vibe read's layers (kick, bass, pad, pluck, drone, percussion) and words, for roles beyond four parts. */
  layers?: { kind: string; score: number }[] | null; words?: string[] | null;
};

const median = (v: number[]) => { const s = v.filter((x) => Number.isFinite(x)).sort((a, b) => a - b); return s.length ? s[Math.floor(s.length / 2)] : NaN; };
const NUM = ["I", "bII", "II", "bIII", "III", "IV", "#IV", "V", "bVI", "VI", "bVII", "VII"];
/** A numeral (as harmonyOf writes them: bVI, iv, V) to semitones over the tonic and minor or not. */
function numeral(n: string): { semis: number; minor: boolean } | null {
  const up = n.replace(/[iv]+/i, (r) => r.toUpperCase()), i = NUM.indexOf(up);
  return i < 0 ? null : { semis: i, minor: n !== up };
}

export function arrangeLike(songs: LikeSong[], key: Key, opts: { bars?: number; seed?: number; time?: Time; roles?: boolean } = {}):
  { bpm: number; minor: boolean; mode: string | null; sections: (Section & { at: number; db: number })[]; clips: PartClip[]; notes: string[]; roles?: Role[]; motif?: Variation[]; phrases?: { at: number; on: string[] }[] } {
  if (!songs.length) throw new Error("arrange --like: the profile has no song shapes yet (taste add again to measure them)");
  const rand = seeded((opts.seed ?? 1) * 7919 + 17), time = opts.time ?? TIME_44, said: string[] = [];
  const med = (get: (s: LikeSong) => number | null | undefined) => median(songs.map(get).filter((x): x is number => typeof x === "number"));
  // ---- The form: sections, each one's bars, the intro's, the total; rounded to 4-bar phrases.
  const four = (x: number) => Math.max(4, Math.round(x / 4) * 4);
  const total = opts.bars ?? four(med((s) => s.sections.reduce((a, x) => a + x.bars, 0)));
  const count = Math.max(2, Math.round(med((s) => s.sections.length)));
  const intro = four(med((s) => s.introBars ?? s.sections[0]?.bars));
  const body = four(med((s) => median(s.sections.slice(1).map((x) => x.bars))));
  // The songs' count of sections exactly: the intro, then the rest of the bars shared out in 4-bar phrases.
  const rest = Math.max(4 * (count - 1), total - intro), each = Math.max(4, Math.floor(rest / (count - 1) / 4) * 4);
  const lens = [intro, ...Array.from({ length: count - 1 }, () => each)];
  lens[lens.length - 1] += Math.max(0, total - lens.reduce((a, x) => a + x, 0));
  void body;
  // ---- Energy along the song: the profile's sections' loudness against their own loudest, at each point in time.
  const dbAt = (x: number) => median(songs.map((s) => { const all = s.sections.reduce((a, y) => a + y.bars, 0); let at = 0; for (const y of s.sections) { if ((at + y.bars) / all >= x) return y.db; at += y.bars; } return s.sections.at(-1)?.db ?? 0; }));
  let at = 0;
  const sections = lens.map((bars, i) => {
    const db = dbAt((at + bars / 2) / lens.reduce((a, x) => a + x, 0));
    const energy: Section["energy"] = db >= -2.5 ? "high" : db <= -7 && i > 0 && i < lens.length - 1 ? "break" : "low";
    const sec = { name: "", bars, energy, at, db: Math.round(db * 10) / 10 };
    at += bars;
    return sec;
  });
  // Full energy where the songs reach it: the sections before that bar are low ones.
  const fullAt = med((s) => s.fullEnergyBar);
  if (Number.isFinite(fullAt)) for (const x of sections) if (x.at + x.bars < fullAt - 1 && x.energy === "high") x.energy = "low";
  // Contrast: when the songs' loudest section stands 1 dB or more over their quietest, the quietest-placed inner
  // section here plays as a low one (fewer parts), so the draft has a dip too.
  if (med((s) => s.contrastDb) >= 1 && sections.length >= 3 && !sections.slice(1, -1).some((x) => x.energy !== "high")) {
    const inner = sections.slice(1, -1).sort((a, b) => a.db - b.db)[0];
    if (inner) inner.energy = "low";
  }
  // Breaks: as many bars as the songs' share (a quiet inner section, pads alone, softer).
  const breakShare = med((s) => s.breakShare);
  if (breakShare >= 0.08 && sections.length >= 3 && !sections.some((x) => x.energy === "break")) {
    const want = breakShare * sections.reduce((a, x) => a + x.bars, 0);
    const pickB = sections.slice(1, -1).filter((x) => x.energy !== "build").sort((a, b) => Math.abs(a.bars - want) - Math.abs(b.bars - want) || a.db - b.db)[0];
    if (pickB) pickB.energy = "break";
  }
  // Builds before peaks when the profile's peaks are built up to (half the time or more): the section before a high
  // one that isn't high itself becomes a build.
  const built = med((s) => s.tensionBuilt);
  if (built >= 0.5) for (let i = 1; i < sections.length; i++) if (sections[i].energy === "high" && sections[i - 1].energy === "low" && i - 1 > 0) sections[i - 1].energy = "build";
  const names: Record<Section["energy"], string> = { low: "Verse", build: "Build", high: "Main", break: "Break" };
  const seen = new Map<string, number>();
  sections.forEach((s, i) => {
    const base = i === 0 ? "Intro" : i === sections.length - 1 && s.energy !== "high" ? "Outro" : names[s.energy];
    const n = (seen.get(base) ?? 0) + 1;
    seen.set(base, n);
    s.name = n > 1 ? `${base} ${n}` : base;
  });
  // ---- Chords: a new loop walked through the numerals the songs move between (first order), at their rhythm.
  const loops = songs.map((s) => s.chords?.loop).filter((l): l is string[] => !!l && l.length > 1);
  const minor = songs.filter((s) => s.minor).length > songs.length / 2;
  const perChord = Math.max(0.5, Math.round(med((s) => s.chords?.barsPerChord) * 2) / 2 || 1);
  const loopLen = Math.max(2, Math.min(8, Math.round(median(loops.map((l) => l.length))) || 4));
  const moves = new Map<string, Map<string, number>>();
  for (const l of loops) for (let i = 0; i < l.length; i++) { const a = l[i], b = l[(i + 1) % l.length]; if (a === b) continue; const m = moves.get(a) ?? new Map(); m.set(b, (m.get(b) ?? 0) + 1); moves.set(a, m); }
  const tonic = minor ? "i" : "I";
  const pick = (m: Map<string, number>) => { const all = [...m]; const sum = all.reduce((a, x) => a + x[1], 0); let r = rand() * sum; for (const [k, w] of all) if ((r -= w) <= 0) return k; return all[0]?.[0]; };
  let prog: string[] = [];
  for (let tries = 0; tries < 12; tries++) {
    prog = [tonic];
    while (prog.length < loopLen) { const m = moves.get(prog.at(-1)!); const nx = m?.size ? pick(m) : (minor ? ["bVI", "bIII", "bVII", "iv"] : ["IV", "V", "vi", "ii"])[Math.floor(rand() * 4)]; prog.push(nx ?? tonic); }
    // Never one profile song's own loop (rotations included).
    const same = loops.some((l) => l.length === prog.length && l.some((_, r) => l.slice(r).concat(l.slice(0, r)).join(" ") === prog.join(" ")));
    if (!same && new Set(prog).size > 1) break;
  }
  // The songs' mode (Leo 2026-11-28: Windhover is Phrygian): its own colour chord in the loop, in place of the last
  // chord that isn't the tonic, when the loop hasn't one (bII in Phrygian, a major IV in Dorian, bVII in
  // Mixolydian, a major II in Lydian); the top line walks the mode's scale.
  const modes = songs.map((x) => x.mode).filter((x): x is string => !!x), mode = modes.length ? [...modes].sort((a, b) => modes.filter((x) => x === b).length - modes.filter((x) => x === a).length)[0] : null;
  const colour: Record<string, string> = { Phrygian: "bII", Dorian: "IV", Mixolydian: "bVII", Lydian: "II" };
  if (mode && colour[mode] && !prog.includes(colour[mode])) {
    const at = [...prog.keys()].reverse().find((i) => i > 0 && prog[i] !== tonic);
    if (at !== undefined) prog[at] = colour[mode];
  }
  const chordAt = (barPos: number) => prog[Math.floor(barPos / perChord) % prog.length];
  const chordNotes = (n: string, octave: number) => {
    const p = numeral(n) ?? { semis: 0, minor };
    const root = octave + key.root + p.semis - (key.root + p.semis >= 12 ? 12 : 0);
    return [root, root + (p.minor ? 3 : 4), root + 7];
  };
  said.push(`chords: ${prog.join(" ")} (${perChord} bar${perChord === 1 ? "" : "s"} each), a new loop from the numerals the songs move between${mode ? `, in ${mode}` : ""}`);
  // ---- Drums: each step's chance of a hit across the songs; swing and each drum's feel against the kick.
  const drumSongs = songs.filter((s) => s.drums);
  const chance = (k: "kick" | "snare" | "hats") => Array.from({ length: 16 }, (_, i) => median(drumSongs.map((s) => s.drums![k][i])));
  const ch = drumSongs.length ? { kick: chance("kick"), snare: chance("snare"), hats: chance("hats") } : null;
  const drumsPlay = !!ch && Math.max(...ch.kick, ...ch.snare) >= 0.3;
  const swing = med((s) => s.swing), bpm = Math.round(med((s) => s.bpm));
  const feelBeats = (k: string) => { const v = med((s) => (s.feel[k] !== undefined && s.feel.kick !== undefined ? s.feel[k] - s.feel.kick : null)); return Number.isFinite(v) ? (v / 1000) * (bpm / 60) : 0; };
  const offset = { kick: 0, snare: feelBeats("snare"), hats: feelBeats("hats") };
  // Swing as music measures it: where the off-beat 8th falls within the beat (50% straight); off-beat 16ths half as much.
  // (The ear hears the swung 16ths on top of the swung 8ths, so they lean half as far.)
  const swingAt = (step: number) => (!Number.isFinite(swing) ? 0 : step % 4 === 2 ? swing / 100 - 0.5 : step % 2 === 1 ? (swing / 100 - 0.5) / 3 : 0);
  // A bar's pattern is drawn once and kept for a stretch as long as the songs' longest without change (8 bars or
  // more), so the draft repeats as they do; a new draw after that.
  const still = Math.max(4, Math.round(med((s) => s.longestStill) || 8));
  let pattern: { rows: NoteIn[]; from: number } | null = null;
  const drumBar = (b: number, energy: Section["energy"], last: boolean, fill: boolean, songBar: number): NoteIn[] => {
    if (!ch) return [];
    if (!pattern || songBar - pattern.from >= still || energy !== (pattern as unknown as { energy?: string }).energy) {
      pattern = { rows: drawBar(energy), from: songBar };
      (pattern as unknown as { energy?: string }).energy = energy;
    }
    const out: NoteIn[] = pattern.rows.map((n) => ({ ...n, at: n.at + b * 4 }));
    if (last && fill) for (let st = 12; st < 16; st++) out.push({ pitch: S, at: b * 4 + st / 4, length: 0.2, velocity: 94 + st });
    return out;
  };
  const drawBar = (energy: Section["energy"]): NoteIn[] => {
    if (!ch) return [];
    const out: NoteIn[] = [];
    const b = 0;
    // The songs keep their density from section to section and change level instead: every drum plays but in a break.
    const rows: [keyof typeof ch, number][] = energy === "break" ? [["kick", K], ["hats", CH]] : [["kick", K], ["snare", S], ["hats", CH]];
    for (const [k, pitch] of rows) for (let st = 0; st < 16; st++) {
      const c = ch[k][st];
      if (c >= 0.5 || (c >= 0.4 && rand() < c / 2)) out.push({ pitch, at: b * 4 + st / 4 + swingAt(st) + offset[k], length: 0.2, velocity: energy === "break" ? 44 : Math.round((c >= 0.5 ? 100 : 92) + (rand() - 0.5) * 8) });
    }
    return out;
  };
  const fills = med((s) => s.fillShare) >= 0.3, gaps = med((s) => s.gapShare) >= 0.3, impacts = med((s) => s.impactShare) >= 0.3;
  said.push(drumsPlay ? `drums: each step's chance across ${drumSongs.length} songs, swing ${Number.isFinite(swing) ? swing : 50}%${fills ? ", fills into changes" : ""}` : "drums: the songs barely have any, so none");
  // ---- The top line: new phrases with the songs' range, steps and leaps, density, off-beat share, comebacks.
  const mel = songs.map((s) => s.melody).filter((m): m is NonNullable<LikeSong["melody"]> => !!m);
  const M = mel.length ? { range: median(mel.map((m) => m.range)), steps: median(mel.map((m) => m.steps)), leaps: median(mel.map((m) => m.leaps)), notes: median(mel.map((m) => m.notesPerBar)), off: median(mel.map((m) => m.offbeat)), back: median(mel.map((m) => m.comesBack)), rising: median(mel.map((m) => m.rising)) } : null;
  const MODE_STEPS: Record<string, number[]> = { Aeolian: [0, 2, 3, 5, 7, 8, 10], Dorian: [0, 2, 3, 5, 7, 9, 10], Phrygian: [0, 1, 3, 5, 7, 8, 10], Ionian: [0, 2, 4, 5, 7, 9, 11], Mixolydian: [0, 2, 4, 5, 7, 9, 10], Lydian: [0, 2, 4, 6, 7, 9, 11] };
  const scale = (mode && MODE_STEPS[mode]) || (minor ? [0, 2, 3, 5, 7, 8, 10] : [0, 2, 4, 5, 7, 9, 11]);
  const center = 72 + key.root - (key.root > 6 ? 12 : 0), halfRange = Math.max(6, (M?.range ?? 12) * 0.9);  // the songs' range is their 10-90%: the walk reaches a bit past it
  const deg = (d: number) => center + Math.floor(d / 7) * 12 + scale[((d % 7) + 7) % 7];
  const motifs: { pos: number[]; degs: number[] }[] = [];
  const newMotif = () => {
    // (A transcribed top line merges notes: the songs' count is low against what plays, so a bit more.)
    const n = Math.max(1, Math.round((M?.notes ?? 4) * 1.5 + (rand() - 0.5)));
    const slots = [...Array(16).keys()].sort(() => rand() - 0.5).filter((s) => (s % 2 === 1 ? rand() < (M?.off ?? 0.3) * 2 : true)).slice(0, n).sort((a, b) => a - b);
    let d = Math.floor(rand() * 5) - 2;
    const degs = slots.map(() => {
      const r = rand(), up = rand() < (M?.rising ?? 0.5) ? 1 : -1;
      // Steps (a scale degree), leaps (a fourth or fifth), else a third or a repeat: the songs' own shares.
      // (Bar lines and the turns at the range's edges add leaps of their own, so the walk itself steps more.)
      const pStep = Math.min(0.9, (M?.steps ?? 0.5) * 1.6), pLeap = (M?.leaps ?? 0.2) * 0.5;
      d += r < pStep ? up : r < pStep + pLeap ? up * (3 + Math.floor(rand() * 2)) : up * 2;
      while (Math.abs(deg(d) - center) > halfRange) d -= Math.sign(deg(d) - center);
      return d;
    });
    return { pos: slots, degs };
  };
  // Phrases as long as the chord loop (or 2 bars): each one again (now and then a step higher) as often as the songs'
  // bars come back, else a new one; so the mix repeats on the loop as theirs does.
  const phraseBars = Math.max(1, Math.min(4, Math.round(loopLen * perChord)));
  let phrase: { start: number; bars: { pos: number[]; degs: number[] }[] } | null = null;
  const phrases: { pos: number[]; degs: number[] }[][] = [];
  const melodyAt = (songBar: number, b: number): NoteIn[] => {
    const k = (songBar - (phrase?.start ?? songBar)) ;
    if (!phrase || k >= phraseBars) {
      const again = phrases.length && rand() < (M?.back ?? 0.5);
      const bars = again ? phrases[Math.floor(rand() * phrases.length)] : Array.from({ length: phraseBars }, () => newMotif());
      if (!again) phrases.push(bars);
      phrase = { start: songBar, bars };
    }
    const mm = phrase.bars[(songBar - phrase.start) % phraseBars];
    return mm.pos.map((p, i) => ({ pitch: deg(mm.degs[i]), at: b * 4 + p / 4, length: Math.max(0.25, Math.min(2, ((mm.pos[i + 1] ?? 16) - p) / 4)), velocity: 96 }));
  };
  const melodyBar = (b: number): NoteIn[] => {
    let m: { pos: number[]; degs: number[] };
    if (motifs.length && rand() < (M?.back ?? 0.5)) { const o = motifs[Math.floor(rand() * motifs.length)], shift = rand() < 0.3 ? (rand() < 0.5 ? 1 : -1) : 0; m = { pos: o.pos, degs: o.degs.map((x) => x + shift) }; }
    else { m = newMotif(); motifs.push(m); }
    return m.pos.map((p, i) => ({ pitch: deg(m.degs[i]), at: b * 4 + p / 4, length: Math.max(0.25, Math.min(2, ((m.pos[i + 1] ?? 16) - p) / 4)), velocity: 96 }));
  };
  if (M) said.push(`top line: about ${Math.round(M.range)} semitones, ${Math.round(M.steps * 100)}% steps, ${Math.round(M.notes * 10) / 10} notes a bar, ${Math.round(M.back * 100)}% of bars a phrase again (new phrases, none of the songs' own)`);
  // ---- Density: hits a second in each band, as the songs have them: the bass's notes a bar (low end) and the chords
  // played as an ostinato (mids), the drums and top line counting too.
  const barSec = (240 / bpm) * (time.beats / 4);
  const perBar = (x: number) => (Number.isFinite(x) ? x * barSec : NaN);
  const lowBar = perBar(med((s) => s.busyLow)), midBar = perBar(med((s) => s.busyMid));
  const drumLow = ch ? ch.kick.filter((c) => c >= 0.5).length : 0, drumMid = ch ? ch.snare.filter((c) => c >= 0.5).length : 0;
  const bassSteps = Math.max(1, Math.min(16, Math.round((Number.isFinite(lowBar) ? lowBar : 4) - drumLow)));
  const ostSteps = Math.max(0, Math.min(16, Math.round((Number.isFinite(midBar) ? midBar : 4) - drumMid - (M?.notes ?? 0))));
  const even = (n: number) => Array.from({ length: n }, (_, i) => Math.round((i * 16) / n));
  if (Number.isFinite(lowBar)) said.push(`density: bass ${bassSteps} notes a bar, chords ${ostSteps ? `an ostinato of ${ostSteps}` : "held"}, for the songs' ${Math.round(lowBar)} low and ${Math.round(midBar)} mid hits a bar`);
  // ---- The parts, section by section.
  const clips: PartClip[] = [];
  // Acts (Leo 2026-11-28, "do recs" on story 2): the parts follow the reference's own arc. Its density curve at
  // each section's middle says how many parts play (chords first, then bass, drums, the top line); its energy curve
  // scales how hard they play. A song that ends at full doesn't thin out; one that thins does, as its curve does.
  const story = songs.find((x) => x.story)?.story ?? null, total2 = sections.reduce((a, x) => a + x.bars, 0);
  const along = (v: number[], pos: number) => v[Math.min(v.length - 1, Math.max(0, Math.floor(pos * v.length)))];
  // (The low end and the beat last: a bass entering is the biggest step in energy, drums the latest layer in ambient and film.)
  const ORDER: PartClip["part"][] = ["Chords", "Melody", "Bass", "Drums"];
  // One layer at a time (Leo 2026-11-28, "v4 opens with everything too soon"): the first section one part, unless the
  // reference itself opens with everything; then never more than one more part than the section before.
  const counts = new Map<number, number>();
  const partsAt = (sec: Section & { at: number }) => {
    if (!story) return new Set(ORDER);
    if (!counts.size) {
      let prev = 0;
      for (const x of sections) {
        const e2 = along(story.energy, (x.at + x.bars / 2) / total2), lo2 = Math.min(...story.energy), hi2 = Math.max(...story.energy);
        let k = Math.max(1, Math.min(4, Math.round(1 + (3 * (e2 - lo2)) / Math.max(0.05, hi2 - lo2))));
        if (!prev && !story.atOnce) k = 1;
        else if (prev) k = Math.min(k, prev + 1);
        counts.set(x.at, k); prev = k;
      }
    }
    // Drums enter where the reference's pulse does (Leo 2026-11-28, "where are drums"): the first window its hits reach
    // 60% of their top, not by the layer count; the other parts take the count.
    const pulseAt = story.density.findIndex((x) => x >= 0.6) / story.density.length;
    if (counts.has(sec.at)) {
      const k = counts.get(sec.at)!, tonal = ORDER.filter((x) => x !== "Drums").slice(0, Math.min(3, k));
      return new Set([...tonal, ...((sec.at + sec.bars / 2) / total2 >= pulseAt ? ["Drums" as const] : [])]);
    }
    // The energy curve within its own range: the lowest window one part, the highest all four.
    const e = along(story.energy, (sec.at + sec.bars / 2) / total2), lo = Math.min(...story.energy), hi = Math.max(...story.energy);
    const n = Math.max(1, Math.min(4, Math.round(1 + (3 * (e - lo)) / Math.max(0.05, hi - lo))));
    return new Set(ORDER.slice(0, n));
  };
  // How hard a section plays: the reference's level for it (dB under its loudest, as the form was measured), so
  // the quiet acts are quiet and the peak is where theirs is, with the energy curve on top.
  const energyAt = (sec: Section & { at: number; db: number }) => {
    if (!story) return 1;
    const lvl = Math.max(0, Math.min(1, (sec.db + 20) / 22)), e = along(story.energy, (sec.at + sec.bars / 2) / total2);
    // The peak where theirs is: the section holding the reference's peak plays fullest, the others a step under it
    // (a full plateau from the first quarter put the measured peak far too early).
    const pk = story.energy.indexOf(Math.max(...story.energy)) / story.energy.length, inPeak = pk >= sec.at / total2 && pk < (sec.at + sec.bars) / total2;
    return (0.15 + 0.65 * lvl + 0.2 * e) * (inPeak ? 1 : 0.8);
  };
  if (story) said.push(`acts: parts enter along the reference's energy (${sections.map((x) => partsAt(x).size).join("-")} of 4 by section), drums from bar ${(sections.find((x) => partsAt(x).has("Drums"))?.at ?? 0) + 1} where its pulse comes in, its energy setting how hard they play`);
  sections.forEach((sec, i) => {
    const next = sections[i + 1], intoPeak = next?.energy === "high" && sec.energy !== "high";
    const drums: NoteIn[] = [], bass: NoteIn[] = [], chords: NoteIn[] = [], melody: NoteIn[] = [];
    for (let b = 0; b < sec.bars; b++) {
      const song = sec.at + b, last = b === sec.bars - 1;
      if (drumsPlay && sec.energy !== "break") drums.push(...drumBar(b, sec.energy, last, fills && intoPeak, song));
      for (let half = 0; half < (perChord < 1 ? 2 : 1); half++) {
        const name = chordAt(song + half * 0.5), len = perChord < 1 ? 2 : 4;
        // Pads hold the chord; full sections play it on the beats too.
        const soft = sec.energy === "break" ? 30 : sec.energy === "high" ? 84 : 70;
        // Voiced up from the root (third, fifth, the root an octave up): the bass has the root, and a close root-position
        // triad low under a reverb clouds 200-500 Hz (Leo 2026-11-28, "chords are dirty").
        // (Only held chords: an ostinato stays close, under the top line, or it becomes the top line between its notes.)
        const [r0, t3, f5] = chordNotes(name, 48), close = [r0, t3, f5], tones = ostSteps > 0 && !story ? close : [t3, f5, r0 + 12];
        if (ostSteps > 0 && !story) {
          // An ostinato on the chord's tones over this chord's part of the bar.
          even(ostSteps).filter((st) => st >= half * 8 && st < half * 8 + len * 4).forEach((st, k) => chords.push({ pitch: tones[[0, 1, 2, 1][k % 4]], at: b * 4 + st / 4, length: Math.max(0.2, 16 / ostSteps / 4 - 0.05), velocity: soft }));
        } else for (const p of tones) chords.push({ pitch: p, at: b * 4 + half * 2, length: len, velocity: soft });
        // The bass in every section (the songs' low end never drops out), at the songs' density; soft in a break.
        { const r = chordNotes(name, 36)[0]; for (const st of even(bassSteps)) if (st >= half * 8 && st < half * 8 + len * 4) bass.push({ pitch: r, at: b * 4 + st / 4, length: Math.max(0.2, 16 / bassSteps / 4 - 0.05), velocity: sec.energy === "break" ? 36 : sec.energy === "high" ? 100 : 84 }); }
      }
      if (M && i > 0) melody.push(...melodyAt(song, b).map((n) => (sec.energy === "break" ? { ...n, velocity: 40 } : n)));
    }
    // A gap on the last beat before a peak; an impact on its one.
    if (gaps && intoPeak) for (const list of [drums, bass, chords, melody]) for (let k = list.length - 1; k >= 0; k--) if (list[k].at >= (sec.bars - 1) * 4 + 3) list.splice(k, 1); else if (list[k].at + list[k].length > (sec.bars - 1) * 4 + 3) list[k].length = Math.max(0.1, (sec.bars - 1) * 4 + 3 - list[k].at);
    if (impacts && sec.energy === "high" && sections[i - 1]?.energy !== "high" && i > 0) drums.push({ pitch: CRASH, at: 0, length: 2, velocity: 104 }, { pitch: K, at: 0, length: 0.5, velocity: 104 });
    const plays = partsAt(sec), hard = energyAt(sec);
    const add = (part: PartClip["part"], notes: NoteIn[]) => { if (!plays.has(part)) return; notes = notes.map((n) => ({ ...n, velocity: Math.max(1, Math.round(n.velocity * hard)) })); if (notes.length) clips.push({ part, at: sec.at, bars: sec.bars, name: `${sec.name} ${part.toLowerCase()}`, notes: notes.map((n) => ({ ...n, at: Math.max(0, Math.round(n.at * 1000) / 1000) })) }); };
    add("Drums", drums); add("Bass", bass); add("Chords", chords); add("Melody", melody);
  });
  // Roles beyond four parts (item 2): with a story and a layer read, the reference's roles take the four parts' place.
  if (opts.roles && story) {
    const layers = songs.find((x) => x.layers?.length)?.layers ?? [], words = [...new Set(songs.flatMap((x) => x.words ?? []))];
    const fs = med((s) => s.fillShare);
    const r = roleClips({ sections, bpm, key, prog, perChord, tonic, mode, chordNotes, scale, M: M && { range: M.range, steps: M.steps, leaps: M.leaps, notes: M.notes, off: M.off, back: M.back, rising: M.rising },
      bassSteps, ch, story, layers, words, fillShare: Number.isFinite(fs) ? fs : 0, impactShare: Number.isFinite(med((s) => s.impactShare)) ? med((s) => s.impactShare) : null, rand, hard: energyAt });
    const keep = said.filter((x) => !/^(acts|drums|top line):/.test(x));
    for (const c of r.clips) c.notes = fitTime(c.notes, c.bars, time);
    return { bpm, minor, mode, sections, clips: r.clips, notes: [...keep, ...r.said], roles: r.roles, motif: r.motif, phrases: r.plan };
  }
  for (const c of clips) c.notes = fitTime(c.notes, c.bars, time);
  return { bpm, minor, mode, sections, clips, notes: said };
}

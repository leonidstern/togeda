// Roles beyond four parts (Leo 2026-11-28, "do other stuff like 2,3,5", item 2) and motif development (item 5).
// arrange --like gives a reference with a story and a layer read more than Chords, Bass, Drums and Melody: up to
// ten tracks (a drone, a pad bed, a texture, a bass and a sub, a sparse motif, impacts, and the drum kit as three
// roles: kick, rim and a shaker on top). Most are silent most of the time: they enter one at a time, a 4-bar phrase
// apart, along the reference's energy curve; everything plays in the section holding its peak; they thin out only
// when the reference thins. The motif is a theme stated, then varied (register, timbre, rhythm, harmonic rhythm)
// and returning changed near the end. Plain rules; pure (no files), as like.ts.
import type { Key, NoteIn } from "./common";
import type { PartClip, Section } from "./arrange";

export type RoleKind = "pad" | "drone" | "texture" | "bass" | "sub" | "motif" | "impact" | "kick" | "rim" | "top";
/** A role: its track's name, the model's track role, its kind (the audition gate) and why it's there. */
export type Role = { name: string; track: "drums" | "bass" | "chords" | "lead" | "pad"; kind: RoleKind; why: string };
type Sec = Section & { at: number; db: number };
export type MotifStats = { range: number; steps: number; leaps: number; notes: number; off: number; back: number; rising: number };
export type RoleCtx = {
  sections: Sec[]; bpm: number; key: Key; prog: string[]; perChord: number; tonic: string; mode: string | null;
  chordNotes: (numeral: string, octave: number) => number[]; scale: number[];
  M: MotifStats | null; bassSteps: number; ch: { kick: number[]; snare: number[]; hats: number[] } | null;
  story: { energy: number[]; density: number[]; resolves: string | null; atOnce?: boolean } | null;
  layers: { kind: string; score: number }[]; words: string[]; fillShare: number; impactShare?: number | null; rand: () => number;
  /** How hard a section plays (like.ts energyAt): its level, the energy curve on top, the peak section fullest. */
  hard: (sec: Sec) => number;
};

/** The roles a reference asks for, in the order they enter (tonal first; the kit from where the pulse comes in). */
export function rolesOf(c: Pick<RoleCtx, "layers" | "words" | "ch" | "M" | "bpm" | "impactShare">): Role[] {
  const has = (k: string, min = 0.5) => c.layers.some((l) => l.kind === k && l.score >= min), w = new Set(c.words);
  const ambient = w.has("Ambient") || w.has("Film") || w.has("Cinematic"), out: Role[] = [];
  out.push({ name: "Pad", track: "chords", kind: "pad", why: has("pad") ? "the reference has a pad layer: the chords held as a bed" : "the chords, held" });
  if (has("drone") || ambient) out.push({ name: "Drone", track: "pad", kind: "drone", why: has("drone") ? "a drone layer heard" : "ambient/film words: a root and fifth held under everything" });
  if (ambient || w.has("Reverberant")) out.push({ name: "Texture", track: "pad", kind: "texture", why: "ambient/reverberant words: a noisy, slow layer for air" });
  out.push({ name: "Bass", track: "bass", kind: "bass", why: has("bass") ? "a bass layer heard" : "the low end" });
  if (c.M || has("pluck")) out.push({ name: "Motif", track: "lead", kind: "motif", why: has("pluck") ? "a pluck layer heard: a sparse motif" : "a top line measured" });
  const drums = !!c.ch && Math.max(...c.ch.kick, ...c.ch.snare, ...c.ch.hats) >= 0.3;
  if (drums || has("kick") || has("percussion")) {
    out.push({ name: "Kick", track: "drums", kind: "kick", why: has("kick") ? "a kick layer heard: the low hits" : "drum steps measured" });
    out.push({ name: "Shaker", track: "drums", kind: "top", why: "the top band's hits (a shaker over the pulse)" });
    out.push({ name: "Rim", track: "drums", kind: "rim", why: c.bpm < 95 ? `a half-time backbeat on beat 3 (felt ${c.bpm} BPM)` : "the backbeat" });
  }
  if (has("bass", 0.9)) out.push({ name: "Sub", track: "bass", kind: "sub", why: "the bass is the strongest layer: a sub under it at the loudest phrases only" });
  // Impacts only when the reference has them (its impact share; film words alone when it wasn't measured).
  if (ambient && (c.impactShare ?? 0.2) >= 0.1) out.push({ name: "Impacts", track: "drums", kind: "impact", why: "film words and impacts measured: a hit with a long tail where a louder section starts" });
  return out;
}

const along = (v: number[], pos: number) => v[Math.min(v.length - 1, Math.max(0, Math.floor(pos * v.length)))];

/** Which roles play in each 4-bar phrase: one more at a time on the way up, all at the peak, thinning only if the reference does. */
export function entries(roles: Role[], c: Pick<RoleCtx, "sections" | "story">): { at: number; bars: number; sec: Sec; on: string[] }[] {
  const total = c.sections.reduce((a, x) => a + x.bars, 0);
  const phrases: { at: number; bars: number; sec: Sec }[] = [];
  for (const s of c.sections) for (let b = 0; b < s.bars; b += 4) phrases.push({ at: s.at + b, bars: Math.min(4, s.bars - b), sec: s });
  const layered = roles.filter((r) => r.kind !== "impact"), N = layered.length;
  if (!c.story) return phrases.map((p) => ({ ...p, on: roles.map((r) => r.name) }));
  const e = c.story.energy, lo = Math.min(...e), hi = Math.max(...e), mid = (p: { at: number; bars: number }) => (p.at + p.bars / 2) / total;
  const pk = e.indexOf(hi) / e.length, peakSec = c.sections.find((s) => pk >= s.at / total && pk < (s.at + s.bars) / total) ?? c.sections.at(-1)!;
  const peakFirst = phrases.findIndex((p) => p.sec === peakSec), thins = /^thins/.test(c.story.resolves ?? "");
  const pulseAt = Math.max(0, c.story.density.findIndex((x) => x >= 0.6)) / c.story.density.length;
  // The count each phrase asks for: the energy within its own range, 1 to N.
  const want = phrases.map((p) => Math.max(1, Math.min(N, Math.round(1 + ((N - 1) * (along(e, mid(p)) - lo)) / Math.max(0.05, hi - lo)))));
  for (let i = peakFirst; i < phrases.length && phrases[i].sec === peakSec; i++) want[i] = N;
  // After the peak, the count holds unless the reference thins (breaks still drop to their own count).
  if (!thins) for (let i = peakFirst; i < phrases.length; i++) if (phrases[i].sec.energy !== "break") want[i] = N;
  // Reachable: one more a phrase on the way to the peak (back from it), one more at a time going forward.
  // (A break adds nobody: it holds what came before, so the climb goes on around it.)
  const brk = (i: number) => phrases[i].sec.energy === "break";
  for (let i = peakFirst - 1; i >= 0; i--) want[i] = Math.max(want[i], want[i + 1] - (brk(i + 1) ? 0 : 1));
  for (let i = 0; i < phrases.length; i++) want[i] = i === 0 ? (c.story.atOnce ? N : 1) : Math.min(want[i], want[i - 1] + (brk(i) ? 0 : 1));
  const on: string[] = [], ever = new Set<string>(), out: { at: number; bars: number; sec: Sec; on: string[] }[] = [];
  phrases.forEach((p, i) => {
    const brk = p.sec.energy === "break", drumsOk = mid(p) >= pulseAt && !brk, k = want[i];
    while (on.length > k) on.pop();
    // One new role a phrase at most; roles that played before come back together (after a thinning).
    let added = false;
    while (on.length < k) {
      const back = layered.find((r) => !on.includes(r.name) && ever.has(r.name) && (r.track !== "drums" || drumsOk));
      const next = back ?? ((added && !(c.story!.atOnce && i === 0)) || brk ? undefined : layered.find((r) => !on.includes(r.name) && (r.track !== "drums" || mid(p) >= pulseAt)));
      if (!next) break;
      if (!back) added = true;
      on.push(next.name); ever.add(next.name);
    }
    // A break: the drums step out and the first three tonal roles hold it (the rest come back after it).
    const tonal = on.filter((n) => layered.find((r) => r.name === n)?.track !== "drums");
    const playing = brk ? tonal.slice(0, 3) : on.filter((n) => drumsOk || layered.find((r) => r.name === n)?.track !== "drums");
    // Impacts: where a louder section starts (3 dB or more over the one before) and at the peak.
    const prev = c.sections[c.sections.indexOf(p.sec) - 1], first = p.at === p.sec.at;
    if (roles.some((r) => r.kind === "impact") && first && prev && (p.sec === peakSec || p.sec.db - prev.db >= 3)) playing.push(roles.find((r) => r.kind === "impact")!.name);
    out.push({ ...p, on: playing });
  });
  return out;
}

/** The motif's plan (item 5): a theme, then each phrase it plays in as one variation of it. */
export type Variation = "statement" | "again" | "octave" | "augmented" | "diminished" | "timbre" | "reharmonized" | "return" | "rest";
export function motifPlan(phrases: { at: number; sec: Sec; on: string[] }[], name: string, peak: Sec | null): Variation[] {
  const idx = phrases.map((p, i) => (p.on.includes(name) ? i : -1)).filter((i) => i >= 0);
  const plan: Variation[] = phrases.map(() => "rest");
  if (!idx.length) return plan;
  const last = idx.at(-1)!, peakFirst = peak ? phrases.findIndex((p) => p.sec === peak) : -1;
  // Middle phrases cycle through the variations with rests between (most of the time it's silent).
  const cycle: Variation[] = ["octave", "rest", "augmented", "rest", "diminished", "rest", "again"];
  let k = 0;
  idx.forEach((i, n) => {
    if (n === 0) plan[i] = "statement";
    else if (n === 1) plan[i] = "again";
    else if (i === last) plan[i] = "return";

    else if (peak && phrases[i].sec === peak && phrases[i].at === peak.at) plan[i] = "diminished";
    else plan[i] = cycle[k++ % cycle.length];
  });
  // Harmonic rhythm: the phrase before the peak, whether the motif plays there or not (the chords carry it).
  if (peakFirst > 0 && peakFirst - 1 !== last && plan[peakFirst - 1] !== "statement") plan[peakFirst - 1] = "reharmonized";
  // Timbre: in a break (or the quietest phrase between the statement and the return) the theme moves to the Pad.
  const brk = phrases.findIndex((p, i) => i > idx[0] && i < last && p.sec.energy === "break");
  if (brk >= 0) plan[brk] = "timbre";
  else { const mids = idx.filter((i) => plan[i] === "rest" || plan[i] === "again").slice(1); if (mids.length) plan[mids[0]] = "timbre"; }
  return plan;
}

/** A theme: 2 bars of the reference's steps, leaps, density and off-beat share (its statistics, never its notes). */
export function themeOf(c: Pick<RoleCtx, "M" | "rand">): { at: number; deg: number; len: number }[] {
  const M = c.M, rand = c.rand, n = Math.max(3, Math.min(10, Math.round((M?.notes ?? 2) * 2 * 1.5)));
  const slots = [...Array(32).keys()].filter((s) => (s % 2 === 1 ? rand() < (M?.off ?? 0.3) : true)).sort(() => rand() - 0.5).slice(0, n).sort((a, b) => a - b);
  if (!slots.includes(0)) slots[0] = 0;
  let d = 0;
  const pStep = Math.min(0.9, (M?.steps ?? 0.5) * 1.6), pLeap = (M?.leaps ?? 0.2) * 0.5, half = Math.max(4, Math.round((M?.range ?? 12) / 2));
  return slots.map((s, i) => {
    if (i > 0) { const r = rand(), up = rand() < (M?.rising ?? 0.5) ? 1 : -1; d += r < pStep ? up : r < pStep + pLeap ? up * 4 : up * 2; while (Math.abs(d) * 1.7 > half) d -= Math.sign(d); }
    return { at: s / 4, deg: d, len: Math.max(0.25, Math.min(2, ((slots[i + 1] ?? 32) - s) / 4)) };
  });
}

/** The theme as notes over a 4-bar phrase, varied. `deg` maps a scale degree (0 the tonic) to a pitch. */
export function vary(theme: { at: number; deg: number; len: number }[], v: Variation, deg: (d: number) => number): NoteIn[] {
  const notes = (t: typeof theme, k = 1, shift = 0, oct = 0, from = 0) => t.map((n) => ({ pitch: deg(n.deg + shift) + oct, at: from + n.at * k, length: n.len * k * 0.95, velocity: 92 }));
  switch (v) {
    case "statement": case "again": case "timbre": case "reharmonized": return notes(theme);
    case "octave": return notes(theme, 1, 0, 12);
    case "augmented": return notes(theme, 2);
    case "diminished": return [...notes(theme, 0.5), ...notes(theme, 0.5, 0, 0, 4), ...notes(theme, 0.5, 2, 0, 8)];
    case "return": {
      // The theme back, changed: down a fourth (degree -3), its last note the tonic, held out to the phrase's end.
      const t = theme.map((n) => ({ ...n, deg: n.deg - 3 }));
      t[t.length - 1] = { ...t[t.length - 1], deg: 0, len: Math.max(2, 16 - t[t.length - 1].at) };
      return notes(t).map((n, i, all) => (i === all.length - 1 ? { ...n, pitch: deg(0), velocity: 84 } : n));
    }
    default: return [];
  }
}

/** Every role's clips, phrase by phrase. */
export function roleClips(c: RoleCtx): { roles: Role[]; clips: PartClip[]; said: string[]; plan: { at: number; on: string[] }[]; motif: Variation[]; theme: { at: number; deg: number; len: number }[] } {
  const roles = rolesOf(c), ph = entries(roles, c), half = c.bpm < 95, said: string[] = [];
  const total = c.sections.reduce((a, x) => a + x.bars, 0), story = c.story;
  const pk = story ? story.energy.indexOf(Math.max(...story.energy)) / story.energy.length : 1;
  const peak = c.sections.find((s) => pk >= s.at / total && pk < (s.at + s.bars) / total) ?? null;
  const motifRole = roles.find((r) => r.kind === "motif");
  const plan = motifRole ? motifPlan(ph, motifRole.name, peak) : ph.map(() => "rest" as Variation);
  // The timbre phrase plays the theme on the Pad, so the Motif steps out there even if it's on.
  const theme = themeOf(c);
  const center = 72 + c.key.root - (c.key.root > 6 ? 12 : 0);
  const deg = (d: number) => center + Math.floor(d / 7) * 12 + c.scale[((d % 7) + 7) % 7];
  const byRole = new Map<string, NoteIn[][]>(roles.map((r) => [r.name, ph.map(() => [])]));
  // Harmonic rhythm (item 5): the phrase before the peak changes chords twice as often, with the tonic's second
  // turn borrowed as bVI (sparing: one phrase).
  const chordAt = (i: number, bar: number, beat: number) => {
    const pos = bar + beat / 4;
    if (plan[i] === "reharmonized") { const n = c.prog[Math.floor(pos / (c.perChord / 2)) % c.prog.length]; return n === c.tonic && Math.floor(pos / (c.perChord / 2)) % 2 === 1 ? "bVI" : n; }
    return c.prog[Math.floor(pos / c.perChord) % c.prog.length];
  };
  const eRange = story ? [Math.min(...story.energy), Math.max(...story.energy)] : [0, 1];
  const e01 = (p: { at: number; bars: number }) => (story ? (along(story.energy, (p.at + p.bars / 2) / total) - eRange[0]) / Math.max(0.05, eRange[1] - eRange[0]) : 1);
  const S = c.ch, sectionEnds = new Set(c.sections.slice(1).map((s) => s.at));
  // Fills at section changes, on the reference's share of them (Windhover: none).
  let fillsLeft = 0;
  ph.forEach((p, i) => {
    const hard = c.hard(p.sec), e = e01(p), lastOfSec = sectionEnds.has(p.at + p.bars);
    for (const name of p.on) {
      const r = roles.find((x) => x.name === name)!, out = byRole.get(name)![i];
      for (let b = 0; b < p.bars; b++) {
        const bar = p.at + b, at0 = b * 4;
        const chord = (beat: number) => chordAt(i, bar, beat);
        if (r.kind === "pad") {
          const steps = plan[i] === "reharmonized" ? [0, 2] : [0];
          for (const bt of steps) { const [r0, t3, f5] = c.chordNotes(chord(bt), 48); for (const pi of [t3, f5, r0 + 12]) out.push({ pitch: pi, at: at0 + bt, length: steps.length > 1 ? 2 : 4, velocity: 72 }); }
        } else if (r.kind === "drone" && b === 0) {
          const root = c.chordNotes(c.tonic, 36)[0];
          out.push({ pitch: root, at: 0, length: p.bars * 4, velocity: 70 }, { pitch: root + 7, at: 0, length: p.bars * 4, velocity: 62 });
        } else if (r.kind === "texture" && b === 0 && i % 2 === 0) {
          // A swell every other phrase: one high note held 4 bars (the patch moves, the note doesn't).
          out.push({ pitch: c.chordNotes(c.tonic, 72)[i % 4 === 0 ? 0 : 2], at: 0, length: p.bars * 4, velocity: 60 });
        } else if (r.kind === "bass") {
          const steps = Array.from({ length: c.bassSteps }, (_, k) => Math.round((k * 16) / c.bassSteps));
          for (const st of steps) out.push({ pitch: c.chordNotes(chord(st / 4), 36)[0], at: at0 + st / 4, length: Math.max(0.2, 16 / c.bassSteps / 4 - 0.05), velocity: p.sec.energy === "break" ? 40 : 84 });
        } else if (r.kind === "sub" && e >= 0.7) {
          out.push({ pitch: c.chordNotes(chord(0), 24)[0], at: at0, length: 3.9, velocity: 96 });
        } else if (r.kind === "motif" && b === 0 && plan[i] !== "timbre" && plan[i] !== "rest") {
          out.push(...vary(theme, plan[i], deg));
        } else if (r.kind === "impact" && b === 0) {
          out.push({ pitch: c.chordNotes(c.tonic, 36)[0], at: 0, length: 8, velocity: 112 });
        } else if (r.kind === "kick") {
          // Half-time under 95 BPM: the one, plus the strongest kick step of the second half off beat 3 (the rim's).
          const steps = half ? [0, ...(S ? [...Array(8).keys()].map((k) => k + 8).filter((k) => k !== 8 && S.kick[k] >= 0.3).sort((x, y) => S.kick[y] - S.kick[x]).slice(0, 1) : [])]
            : S ? [...Array(16).keys()].filter((k) => S.kick[k] >= 0.5) : [0, 8];
          for (const st of steps) out.push({ pitch: 36, at: at0 + st / 4, length: 0.5, velocity: st === 0 ? 110 : 92 });
        } else if (r.kind === "rim") {
          const back = half ? [8] : [4, 12];
          for (const st of back) out.push({ pitch: 60, at: at0 + st / 4, length: 0.25, velocity: 100 });
          // A ghost before the next bar's one at the loudest phrases, where the reference has snare steps there.
          if (S && e >= 0.8 && S.snare[15] >= 0.2) out.push({ pitch: 60, at: at0 + 15 / 4, length: 0.2, velocity: 56 });
          if (lastOfSec && b === p.bars - 1 && fillsLeft > 0) { for (let st = 12; st < 16; st++) out.push({ pitch: 60, at: at0 + st / 4, length: 0.2, velocity: 70 + st * 2 }); }
        } else if (r.kind === "top") {
          // 8ths, 16ths from 60% of the energy range: accents where the reference's hats are likeliest.
          const every = e >= 0.6 ? 1 : 2, peakH = S ? Math.max(...S.hats) : 1;
          for (let st = 0; st < 16; st += every) out.push({ pitch: 72, at: at0 + st / 4, length: 0.2, velocity: Math.round(58 + 50 * ((S ? S.hats[st] : st % 4 === 0 ? 1 : 0.5) / (peakH || 1))) });
        }
      }
      for (const n of out) n.velocity = Math.max(1, Math.min(127, Math.round((n.velocity ?? 90) * (0.55 + 0.45 * hard))));
    }
    if (lastOfSec) fillsLeft += c.fillShare;
    if (fillsLeft >= 1) fillsLeft -= 1;
    // Timbre: the theme on the Pad's patch, augmented, under the Motif's register.
    if (plan[i] === "timbre" && byRole.has("Pad")) byRole.get("Pad")![i].push(...vary(theme, "augmented", (d) => deg(d) - 12).map((n) => ({ ...n, velocity: 70 })));
  });
  const clips: PartClip[] = [];
  for (const r of roles) ph.forEach((p, i) => { const ns = byRole.get(r.name)![i]; if (ns.length) clips.push({ part: r.name, at: p.at, bars: p.bars, name: `${p.sec.name} ${r.name.toLowerCase()}`, notes: ns.map((n) => ({ ...n, at: Math.round(n.at * 1000) / 1000 })) }); });
  // Clips of one role in one section merge into one (fewer clips to read and audition).
  const merged: PartClip[] = [];
  for (const x of clips) {
    const sec = c.sections.find((s) => x.at >= s.at && x.at < s.at + s.bars)!, prev = merged.at(-1);
    if (prev && prev.part === x.part && prev.at + prev.bars === x.at && prev.at >= sec.at) { prev.notes.push(...x.notes.map((n) => ({ ...n, at: n.at + (x.at - prev.at) * 4 }))); prev.bars += x.bars; }
    else merged.push({ ...x, notes: [...x.notes] });
  }
  const enter = roles.map((r) => { const i = ph.findIndex((p) => p.on.includes(r.name)); return i < 0 ? `${r.name} never` : `${r.name} bar ${ph[i].at + 1}`; });
  said.push(`roles: ${roles.length} (${roles.map((r) => r.name).join(", ")}); enter one a phrase: ${enter.join(", ")}`);
  said.push(`kit: ${half ? `half-time (felt ${c.bpm} BPM): kick on the one, rim on beat 3, shaker 8ths then 16ths` : "kick, backbeat rim, shaker"}; fills at ${c.fillShare ? `${Math.round(c.fillShare * 100)}% of` : "none of"} the section changes (the reference's share)`);
  if (motifRole) said.push(`motif: a 2-bar theme of ${theme.length} notes, then ${plan.filter((v) => v !== "rest").join(", ")}`);
  return { roles, clips: merged, said, plan: ph.map((p) => ({ at: p.at, on: p.on })), motif: plan, theme };
}

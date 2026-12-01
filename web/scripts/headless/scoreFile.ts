// The score file (Leo 2026-11-28, "yes" to "the agent is the composer, the generators are helpers"): what an agent
// writes as a composer (take 4's hand-written Python, in a form Togeda reads), rendered into MIDI clips by
// `togeda score <project> --file score.json`. Parts per track, each a bar's pattern (or several taking turns, or
// others for some bars), notes at beats, seconds or the film's named cues, chords voiced by name, swing and
// velocity per part, rests (a breath before a drop); helpers only where asked (a drummer's take or fill, a part
// saved by hand, ghosts and variation so no bars repeat exactly, a drummer's feel). The chords, sections and cues go into the
// project's plan too, so `togeda check` tests against what was meant.
import type { Model } from "../../src/arrange/model";
import { midiClip, midiTrack, pitchOf, type NoteIn } from "../../src/arrange/midiOps";
import { allPatterns, makeNotes, score as S, vary, withFeel, type FeelPiece, type Vary } from "../../generative";
import { getPlan, kitOf, setPlan, tickOfSecond } from "./score";
import { makeGroups, SCORE_TIDY_AT, tidyPlan } from "../../src/arrange/kitTracks";

type Pitch = string | number;
type Pattern = { at: number[]; pitch?: Pitch | Pitch[]; length?: number | number[]; velocity?: number | number[] };
type Note = { at: Pitch | Pitch[]; pitch?: Pitch; length?: number; velocity?: number };
type Generate = { pattern: string; at: Pitch; bars?: number; from?: number; loop?: boolean; feel?: string; amount?: number };
type ScorePart = {
  track?: string; role?: string; swing?: number; velocity?: number;
  /** A group track the part's track goes into (closed; one there of that name is used). */
  group?: string;
  bars?: string; rest?: string[];
  pattern?: Pattern | Pattern[];
  at?: Record<string, Pattern | Pattern[] | null>;
  notes?: Note[];
  generate?: Generate[];
  vary?: (Vary & { bars?: string })[];
  feel?: string; amount?: number; feelAs?: FeelPiece;
  voicing?: string;
};
export type ScoreFile = {
  swing?: number;
  cues?: Record<string, string | number | (string | number)[]>;
  chords?: string | string[];
  voicings?: Record<string, Record<string, (string | number)[]>>;
  sections?: { name: string; bars: string; energy?: number | "build" }[];
  parts: Record<string, ScorePart>;
};

/** Bars like "3-21", "12,18", "9-11,13": the bar numbers (1-based). */
function barList(s: string): number[] {
  return String(s).split(",").flatMap((x) => { const m = /^\s*(\d+)\s*(?:-\s*(\d+))?\s*$/.exec(x); if (!m) throw new Error(`bars "${x}": like 3-21 or 12,18`); const a = Number(m[1]), b = Number(m[2] ?? m[1]); if (b < a) throw new Error(`bars "${x}": like 3-21 or 12,18`); return Array.from({ length: b - a + 1 }, (_, i) => a + i); });
}
const asList = <T,>(v: T | T[] | undefined): T[] => (v === undefined ? [] : Array.isArray(v) ? v : [v]);
const pick = <T,>(v: T | T[] | undefined, i: number, d: T): T => (v === undefined ? d : Array.isArray(v) ? (v.length ? v[i % v.length] : d) : v);

/** Renders a score file into the project: one clip per part over the whole song (what was on those tracks goes). */
export function renderScore(m: Model, f: ScoreFile, opts: { by: string; replace?: boolean; tidy?: boolean }): string[] {
  if (!f || typeof f !== "object" || !f.parts) throw new Error("a score file is JSON with parts (see togeda guide: score files)");
  const map = m.tempoMap(), beatTicks = m.ticksPerBar() / ((m.sig()[0] * 4) / m.sig()[1]), barBeats = m.ticksPerBar() / beatTicks;
  // Cues by name, in beats from the song's start.
  const timeOf = (v: Pitch): number => {
    if (typeof v === "number") return v;
    const s = v.trim();
    if (/^\d+(\.\d+)?s$/.test(s)) return tickOfSecond(m, Number(s.slice(0, -1))) / beatTicks;
    const bb = /^(\d+)\.(\d+(?:\.\d+)?)$/.exec(s);
    if (bb) return map.tickOfBar(Number(bb[1]) - 1) / beatTicks + Number(bb[2]) - 1;
    if (/^\d+(\.\d+)?$/.test(s)) return Number(s);
    throw new Error(`"${v}": beats (16), seconds (4.25s), bar.beat (9.3) or a cue's name`);
  };
  const cues = new Map<string, number[]>();
  for (const [k, v] of Object.entries(f.cues ?? {})) cues.set(k, asList(v).map((x) => timeOf(x)));
  const at = (v: Pitch | Pitch[]): number[] => asList(v).flatMap((x) => (typeof x === "string" && cues.has(x) ? cues.get(x)! : [timeOf(x)]));
  // Chords: "1=Fmaj9 3=Bbmaj9" or one a bar.
  const chords = f.chords === undefined ? [] : S.parseChords(Array.isArray(f.chords) ? f.chords.join(" ") : f.chords);
  const plan0 = getPlan(m) ?? S.emptyPlan(), plan = { ...plan0, ...(chords.length ? { chords } : {}) };
  const chordAt = (beat: number) => S.chordAtBar(plan, Math.floor(beat / barBeats) + 1);
  const chordName = (beat: number) => { const c = [...plan.chords].reverse().find((x) => x.bar <= Math.floor(beat / barBeats) + 1) ?? plan.chords[0]; return c?.chord ?? ""; };
  let lastVoicing: number[] | undefined;
  const voiced = (beat: number, set: string | undefined, low = false): number[] => {
    const name = chordName(beat), given = set ? f.voicings?.[set]?.[name] : undefined;
    if (given) return given.map((p) => { const q = pitchOf(p); if (q === null) throw new Error(`voicings.${set}.${name}: "${p}" isn't a pitch`); return q; });
    const h = chordAt(beat);
    if (!h) throw new Error(`"chord" at beat ${beat}: the score has no chords (chords: "1=Fmaj9 3=Bbmaj9")`);
    return (lastVoicing = S.voicing(h, { max: low ? 3 : 4, center: low ? 48 : 60, prev: lastVoicing }));
  };
  // A pitch token at a beat: a note (C3, 60), or from the chord: root, fifth, third, seventh (the bass's octave), chord (voiced), chord+12.
  const pitches = (p: Pitch, beat: number, set: string | undefined): number[] => {
    if (typeof p === "number") return [p];
    const tok = p.trim(), m2 = /^(chord|root|fifth|third|seventh|ninth)([+-]\d+)?$/.exec(tok);
    if (!m2) { const q = pitchOf(tok); if (q === null) throw new Error(`"${p}" isn't a pitch (C3, 60, root, fifth, third, seventh, chord, chord+12)`); return [q]; }
    const shift = Number(m2[2] ?? 0);
    if (m2[1] === "chord") return voiced(beat, set).map((x) => x + shift);
    const h = chordAt(beat);
    if (!h) throw new Error(`"${tok}": the score has no chords`);
    const iv = { root: 0, third: h.tones.find((t) => t === 3 || t === 4) ?? 4, fifth: h.tones.find((t) => t === 7 || t === 6 || t === 8) ?? 7, seventh: h.tones.find((t) => t === 10 || t === 11) ?? 10, ninth: 14 }[m2[1] as "root"];
    // In the bass's register (E1 to D#2): a fifth or third under the root when it would go over.
    let q = S.bassPitch(m2[1] === "root" ? h : { ...h, bass: h.root }) + (m2[1] === "root" ? 0 : iv);
    while (q >= 52) q -= 12;
    return [q + shift];
  };
  const endBeat = Math.max(barBeats, ...Object.values(f.parts).flatMap((p) => [
    ...(p.bars ? barList(p.bars).map((b) => b * barBeats) : []), ...Object.keys(p.at ?? {}).flatMap((k) => barList(k).map((b) => b * barBeats)),
    ...(p.notes ?? []).flatMap((n) => at(n.at).map((x) => x + (n.length ?? 1))), ...(p.generate ?? []).map((g) => at(g.at)[0] + (g.bars ?? allPatterns().find((x) => x.name.toLowerCase() === String(g.pattern ?? "").toLowerCase())?.bars ?? 1) * barBeats),
  ]), ...plan.chords.map((c) => c.bar * barBeats));
  const songBars = Math.ceil(endBeat / barBeats - 1e-6);
  const said: string[] = [];
  const kit = kitOf(m);
  const extra = new Map<string, NoteIn[]>();
  for (const [name, p] of Object.entries(f.parts)) {
    const swing = (p.swing ?? f.swing ?? 50) / 100, late = (swing - 0.5) * 0.5;
    const sw = (beat: number) => { const q = Math.round((beat % 1) * 4); return Math.abs(beat * 4 - Math.round(beat * 4)) < 1e-6 && (q === 1 || q === 3) ? beat + late : beat; };
    const rests = (p.rest ?? []).map((r) => { const [a, b] = r.split("-"); return [at(a)[0], at(b ?? a)[0]] as [number, number]; });
    const resting = (beat: number) => rests.some(([a, b]) => beat >= a - 1e-6 && beat < b - 1e-6);
    const out: NoteIn[] = [];
    const push = (pitch: number, beat: number, length: number, velocity: number) => { if (beat >= 0 && !resting(beat)) out.push({ pitch, at: Math.round(beat * 1000) / 1000, length: Math.max(0.01, length), velocity: Math.max(1, Math.min(127, Math.round(velocity * (p.velocity ?? 100) / 100))) }); };
    // Patterns bar by bar.
    const over = new Map<number, Pattern | Pattern[] | null>();
    for (const [bars, pat] of Object.entries(p.at ?? {})) for (const b of barList(bars)) over.set(b, pat);
    const playing = new Set([...(p.bars ? barList(p.bars) : p.pattern ? Array.from({ length: songBars }, (_, i) => i + 1) : []), ...over.keys()]);
    const turn = new Map<string, number>();
    for (const bar of [...playing].sort((a, b) => a - b)) {
      const pats = over.has(bar) ? over.get(bar) : p.pattern;
      if (!pats) continue;
      const list = asList(pats), key = JSON.stringify(pats), k = turn.get(key) ?? 0;
      turn.set(key, k + 1);
      const pat = list[k % list.length], b0 = (bar - 1) * barBeats;
      pat.at.forEach((x, i) => {
        const beat = sw(b0 + x);
        for (const q of pitches(pick(pat.pitch, i, "C3"), b0 + x, p.voicing)) push(q, beat, pick(pat.length, i, 0.25), pick(pat.velocity, i, 100));
      });
    }
    // Notes at times (beats, seconds, bar.beat, cue names).
    for (const n of p.notes ?? []) for (const t of at(n.at)) for (const q of pitches(n.pitch ?? "C3", t, p.voicing)) push(q, t, n.length ?? 0.5, n.velocity ?? 100);
    // Helpers: variation bar by bar (so nothing repeats exactly), a drummer's or saved part's feel, generated patterns.
    let notes = out.sort((a, b) => a.at - b.at);
    for (const v of p.vary ?? []) {
      const bars = v.bars ? barList(v.bars) : [...playing];
      for (const [i, bar] of bars.entries()) {
        const b0 = (bar - 1) * barBeats, inBar = notes.filter((n) => n.at >= b0 && n.at < b0 + barBeats).map((n) => ({ ...n, at: n.at - b0 }));
        const changed = vary(inBar, { ...v, seed: (v.seed ?? 1) * 101 + i }, 1).map((n) => ({ ...n, at: n.at + b0 }));
        notes = [...notes.filter((n) => n.at < b0 || n.at >= b0 + barBeats), ...changed];
      }
      notes.sort((a, b) => a.at - b.at);
    }
    if (p.feel) {
      // A drummer's (or saved part's) feel, per piece: a one-sound track takes its own piece's unless feelAs says.
      const piece = S.pieceOfTrack(p.track ?? name), as = p.feelAs ?? (piece === "kick" ? "kick" : piece && ["snare", "clap", "rim"].includes(piece) ? "snare" : piece && ["hat", "openhat", "ride", "shaker"].includes(piece) ? "hat" : undefined);
      const r = withFeel(notes, p.feel, { amount: p.amount, as });
      notes = r.notes;
      said.push(`${name}: feel of ${r.from}${as ? ` (its ${as})` : ""} at ${p.amount ?? 1}`);
    }
    const track = p.track ?? name;
    for (const g of p.generate ?? []) {
      const pat = allPatterns().find((x) => x.name.toLowerCase() === g.pattern.toLowerCase());
      if (!pat) throw new Error(`parts.${name}.generate: no pattern ${g.pattern} (togeda patterns: a drummer's take or fill, lean, or a saved part)`);
      const start = at(g.at)[0], bars = g.bars ?? pat.bars, startBar = Math.floor(start / barBeats);
      const key = { root: m.scale()?.root ?? 0, minor: false, chordAt: (b: number) => S.chordAtBar(plan, startBar + b + 1) };
      const first = makeNotes(pat, { bars, key, from: g.from, loop: g.loop, feel: g.feel, amount: g.amount }).notes.map((n) => ({ ...n, at: n.at + start }));
      if (pat.kind === "drums" && kit) {
        // Onto the kit's tracks: this part's track gets its own piece, the others go beside their parts.
        const r = S.routeDrums(first, kit);
        for (const [t, ns] of r.byTrack) { if (t === track) notes.push(...ns); else (extra.get(t) ?? extra.set(t, []).get(t)!).push(...ns); }
        if (r.moved.length) said.push(`${name}: ${g.pattern} played ${r.moved.join(", ")}`);
        if (r.dropped.length) said.push(`${name}: ${g.pattern} left out ${r.dropped.join(", ")} (no track in the kit)`);
      } else notes.push(...first);
    }
    (extra.get(track) ?? extra.set(track, []).get(track)!).push(...notes);
    if (!m.tracks().some((t) => t.midi && t.name.toLowerCase() === track.toLowerCase())) said.push(`new MIDI track ${track}`);
  }
  // Write: per track, one clip over the song; what was on it goes (with --keep it stays).
  const out: string[] = [];
  for (const [track, notes] of extra) {
    const part = Object.values(f.parts).find((p) => (p.track ?? "") === track) ?? f.parts[track];
    const t = m.tracks().find((x) => x.midi && x.name.toLowerCase() === track.toLowerCase())?.id ?? midiTrack(m, track, { by: opts.by, ...(part?.role ? { role: part.role as never } : {}) });
    if (opts.replace !== false) {
      const old = m.clips().filter((c) => c.span.t === t && !c.lane), held = old.filter((c) => c.nl || c.notes?.some((n) => n.lk));
      // Notes locked for agents (piano roll pick 15) stay, as with delete: the score doesn't write over them.
      if (held.length) throw new Error(`${track}: ${held.map((c) => c.name).join(", ")} has notes locked for agents, so the score leaves it (--keep writes beside it)`);
      if (old.length) m.softDelete(old.map((c) => c.id));
    }
    const id = midiClip(m, t, 0, songBars, notes.sort((a, b) => a.at - b.at), { name: `score: ${track}`, by: opts.by });
    out.push(`${track}: ${notes.length} notes  #${id}`);
  }
  // Groups (Leo 2026-11-30, sound groups recs 1 and 4): the parts' own `group`, else, with many tracks, by name.
  const asked = new Map<string, string[]>();
  for (const [name, p] of Object.entries(f.parts)) {
    if (!p.group) continue;
    const id = m.tracks().find((t) => t.midi && t.name.toLowerCase() === (p.track ?? name).toLowerCase())?.id;
    if (id && !m.track(id)?.parent) (asked.get(p.group) ?? asked.set(p.group, []).get(p.group)!).push(id);
  }
  const grouped: string[] = [];
  if (asked.size) grouped.push(...makeGroups(m, [...asked].map(([name, ids]) => ({ name, ids: [...new Set(ids)] }))));
  else if (opts.tidy !== false) {
    const plan = tidyPlan(m), loose = (plan.kit?.ids.length ?? 0) + plan.groups.reduce((n, g) => n + g.ids.length, 0) + plan.kept.length;
    if (loose >= SCORE_TIDY_AT) {
      grouped.push(...makeGroups(m, plan.groups));
      if (plan.kit) grouped.push(`${plan.kit.ids.map((id) => m.track(id)?.name).join(", ")} sound like one-shots: togeda tidy <project> makes them one kit`);
    }
  }
  // The plan: chords, sections' energy and markers, cues.
  const energy = (f.sections ?? []).filter((s) => s.energy !== undefined).map((s) => { const b = barList(s.bars); return { from: b[0], ...(s.energy === "build" ? { to: b[b.length - 1] } : {}), level: s.energy! } as S.EnergyMark; });
  const cueList = [...cues.entries()].flatMap(([k, v]) => v.map((beat) => ({ at: Math.round((m.ticksToFrames(beat * beatTicks) / 48000) * 1000) / 1000, label: k })));
  // The stored plan's other keys (the Plan row: vibes, marks, locks, line…) stay as they are.
  const raw = m.meta.get("scorePlan"), kept = raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
  setPlan(m, { ...kept, chords: plan.chords, energy: energy.length ? energy : plan.energy, cues: cueList.length ? cueList.sort((a, b) => a.at - b.at) : plan.cues });
  for (const s of f.sections ?? []) { const b = barList(s.bars)[0]; if (!m.markers().some((k) => Math.round(map.barAt(k.tick)) === b - 1)) m.addMarker(map.tickOfBar(b - 1), s.name); }
  return [`${songBars} bars, ${out.length} tracks:`, ...out.map((x) => `  ${x}`), ...said, ...grouped];
}

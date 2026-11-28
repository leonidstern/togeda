// The score plan in a project (Leo 2026-11-28, "do recs" 1 and 4; generative/score.ts holds the music): kept in
// the project's meta `scorePlan`, read by every pattern and arrange, and checked by `togeda check`: each
// section's energy and its direction at the changes, a hit on each cue within 30 ms, the chords bar by bar.
import type { Model } from "../../src/arrange/model";
import { harmony, readBars } from "../../src/arrange/midiOps";
import { score as S, type Key } from "../../generative";

const RATE = 48000;
export type Plan = S.ScorePlan;
export const getPlan = (m: Model): Plan | null => S.readPlan(m.meta.get("scorePlan"));
export function setPlan(m: Model, p: Plan | null) {
  if (!p || (!p.chords.length && !p.energy.length && !p.cues.length)) m.meta.delete("scorePlan");
  else m.meta.set("scorePlan", JSON.parse(JSON.stringify(p)));
  m.doc.commit();
}
const beatTicks = (m: Model) => m.ticksPerBar() / ((m.sig()[0] * 4) / m.sig()[1]);
/** The project's bar (1-based) a tick is in. */
export const barOfTick = (m: Model, t: number) => Math.floor(m.tempoMap().barAt(t) + 1e-9) + 1;
export const secondsOfTick = (m: Model, t: number) => m.ticksToFrames(t) / RATE;
export const tickOfSecond = (m: Model, s: number) => m.framesToTicks(s * RATE);
/** Where a cue falls as bar.beat (the beat with its fraction). */
export function cueBar(m: Model, s: number): string {
  const t = tickOfSecond(m, s), b = barOfTick(m, t), start = m.tempoMap().tickOfBar(b - 1), beat = (t - start) / beatTicks(m) + 1;
  return `${b}.${Math.round(beat * 100) / 100}`;
}

/**
 * What a part placed at `at` for `bars` bars reads from the plan (or from --chords, --energy, --cues given to the
 * command, which win): the chord at each of its bars, its bars' energy, its cues in beats from its start.
 */
export function planFor(m: Model, at: number, bars: number, given: { chords?: string; energy?: string; cues?: string } = {}) {
  const plan = getPlan(m) ?? S.emptyPlan(), first = barOfTick(m, at);
  const chords = given.chords ? S.parseChords(given.chords, first) : plan.chords;
  const energy = given.energy ? S.parseEnergy(given.energy) : plan.energy;
  const cues = given.cues ? S.parseCues(given.cues) : plan.cues;
  const used: string[] = [];
  let chordAt: Key["chordAt"];
  if (chords.length) { const p = { ...plan, chords }; chordAt = (b) => S.chordAtBar(p, first + b); used.push("chords"); }
  let level: ((b: number) => number) | undefined;
  if (energy.length) { const e = S.energyBars(energy, first + bars + 1).level; level = (b) => e[first + b - 1] ?? NaN; used.push("energy"); }
  const bt = beatTicks(m), cueBeats = cues.map((c) => (tickOfSecond(m, c.at) - at) / bt).filter((x) => x >= 0 && x < bars * (bt ? m.ticksPerBar() / bt : 4));
  if (cueBeats.length) used.push(`${cueBeats.length} cue${cueBeats.length === 1 ? "" : "s"}`);
  return { chordAt, energy: level, cues: cueBeats, used };
}

/** The project's own drum tracks (one sound each: Kick, Snare, Hat…) and the note each plays; null with a "Drums" track or fewer than two. */
export function kitOf(m: Model): S.Kit | null {
  const tracks = m.tracks().filter((t) => t.midi);
  if (tracks.some((t) => /^drums?( \d+)?$/i.test(t.name))) return null;
  const kit: S.Kit = {};
  for (const t of tracks) {
    if (t.role && t.role !== "drums") continue;
    const piece = S.pieceOfTrack(t.name);
    if (!piece || kit[piece]) continue;
    if (!t.role && !/kick|snare|hat|clap|crash|ride|tom|shaker|rim/i.test(t.name)) continue;
    const count = new Map<number, number>();
    for (const c of m.clips()) if (c.span.t === t.id && c.notes) for (const n of c.notes) count.set(n.p, (count.get(n.p) ?? 0) + 1);
    const pitch = [...count].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 60;
    kit[piece] = { track: t.name, pitch };
  }
  return Object.keys(kit).length >= 2 ? kit : null;
}
/** The kick's hits from the project's drums (a Drums track, else the kit's Kick), as General MIDI kicks. */
export function kickTrack(m: Model): { id: string; asKick: boolean } | null {
  const dt = m.tracks().find((x) => x.midi && x.name.toLowerCase() === "drums");
  if (dt) return { id: dt.id, asKick: false };
  const k = kitOf(m)?.kick, t = k ? m.tracks().find((x) => x.name === k.track) : null;
  return t ? { id: t.id, asKick: true } : null;
}

// ---------- Checking against the plan ----------

type Heard = { db: number; hits: number; bright: number }[];
/**
 * The project against its plan: chords bar by bar (the heard chord's tones inside the plan's, or the same root),
 * a hit within 30 ms of each cue (a note at least as loud as its track's middle), and each section's energy:
 * the MIDI's (velocity, weight of the part, length) and, with a mix, the sound's (loudness, hits a second,
 * brightness). A change of a level or more must move the same way, a build must climb, and the section planned
 * highest must be the fullest.
 */
export function checkPlan(m: Model, plan: Plan, heard?: Heard): { lines: string[]; broken: string[] } {
  const lines: string[] = [], broken: string[] = [];
  const map = m.tempoMap(), last = Math.max(1, ...m.clips().map((c) => barOfTick(m, m.clipEnd(c) - 1)));
  const n = Math.max(last, ...plan.chords.map((c) => c.bar), ...plan.energy.map((e) => e.to ?? e.from));
  // The notes, once.
  type N = { track: string; drums: boolean; p: number; v: number; len: number; bar: number; sec: number };
  const notes: N[] = [];
  const bt = beatTicks(m);
  for (const t of m.tracks().filter((x) => x.midi && !x.mute)) {
    const drums = t.role === "drums" || !!S.pieceOfTrack(t.name) && /kick|snare|hat|clap|crash|ride|tom|shaker|rim|drum/i.test(t.name);
    for (const x of readBars(m, t.id, `1-${n}`)) {
      if (m.clipById(x.clip)?.mute) continue;
      const tick = map.tickOfBar(0) + x.at * bt;
      notes.push({ track: t.name, drums, p: x.note, v: x.velocity, len: x.length, bar: barOfTick(m, tick), sec: secondsOfTick(m, tick) });
    }
  }
  // 1. Chords.
  if (plan.chords.length) {
    const got = harmony(m).bars, off: string[] = [];
    for (const b of got) {
      const want = S.chordAtBar(plan, b.bar), have = S.parseChord(b.chord);
      if (!want || !have) continue;
      const w = S.chordClasses(want), h = S.chordClasses(have);
      if (!(h.every((x) => w.includes(x)) || have.root === want.root)) off.push(`bar ${b.bar}: ${b.chord}, the plan has ${want.name}`);
    }
    lines.push(`chords: ${got.length - off.length} of ${got.length} bars follow the plan`);
    broken.push(...off);
  }
  // 2. Cues.
  if (plan.cues.length) {
    const med = new Map<string, number>();
    for (const t of new Set(notes.map((x) => x.track))) { const v = notes.filter((x) => x.track === t).map((x) => x.v).sort((a, b) => a - b); med.set(t, v[Math.floor(v.length / 2)] ?? 0); }
    let hit = 0;
    for (const c of plan.cues) {
      const on = notes.filter((x) => Math.abs(x.sec - c.at) <= 0.03 && x.v >= (med.get(x.track) ?? 0));
      if (on.length) hit++;
      else {
        const near = notes.filter((x) => x.v >= (med.get(x.track) ?? 0)).sort((a, b) => Math.abs(a.sec - c.at) - Math.abs(b.sec - c.at))[0];
        broken.push(`cue ${c.at}s${c.label ? ` (${c.label})` : ""} at ${cueBar(m, c.at)}: no hit${near ? `; nearest ${near.track} ${Math.round((near.sec - c.at) * 1000)} ms away` : ""}`);
      }
    }
    lines.push(`cues: ${hit} of ${plan.cues.length} have a hit within 30 ms`);
  }
  // 3. Energy.
  if (plan.energy.length) {
    const bars = Array.from({ length: n }, () => 0);
    // A riser climbs as it holds: its note counts in every bar it spans, more in each.
    const barBeats = m.ticksPerBar() / bt;
    for (const x of notes) {
      if (x.bar < 1 || x.bar > n) continue;
      if (/riser|sweep|uplift|swell/i.test(x.track) && x.len > barBeats) {
        const span = Math.ceil(x.len / barBeats - 1e-6);
        for (let k = 0; k < span && x.bar + k <= n; k++) bars[x.bar - 1 + k] += 2.5 * ((k + 1) / span) * (x.v / 127) ** 2;
        continue;
      }
      bars[x.bar - 1] += S.noteEnergy(x.p, x.v, x.len, x.drums);
    }
    const secs = S.energySections(plan.energy, n);
    const midi = (a: number, b: number) => mean(bars.slice(a - 1, b));
    const ears = heard ? { db: (a: number, b: number) => mean(heard.slice(a - 1, b).map((x) => x.db)), hits: (a: number, b: number) => mean(heard.slice(a - 1, b).map((x) => x.hits)), bright: (a: number, b: number) => mean(heard.slice(a - 1, b).map((x) => x.bright)) } : null;
    lines.push(`energy by section (MIDI scaled to the plan's top${heard ? "; heard from the mix" : ""}):`);
    const top = Math.max(...secs.map((s) => s.level)), most = Math.max(...secs.map((s) => midi(s.from, s.to)), 1e-9);
    for (const s of secs) {
      const e = midi(s.from, s.to);
      lines.push(`  ${s.from === s.to ? `bar ${s.from}` : `bars ${s.from}-${s.to}`}: plan ${s.kind === "build" ? "build" : s.level}, MIDI ${r1((e / most) * top)}${ears ? `, heard ${r1(ears.db(s.from, s.to))} dB, ${r1(ears.hits(s.from, s.to))} hits/s, ${r1(ears.bright(s.from, s.to))}% bright` : ""}`);
      if (s.kind === "build" && s.to > s.from) {
        const a = midi(s.from, s.from), b = midi(s.to, s.to);
        // A riser held into its last bar is a build too, however the rest breathes before the drop.
        const riser = notes.some((x) => /riser|sweep|uplift|swell/i.test(x.track) && x.bar <= s.to && x.bar + x.len / barBeats > s.to - 1 + 0.5);
        if (b <= a * 1.05 && !riser) broken.push(`bars ${s.from}-${s.to}: the build doesn't climb (its last bar ${r1(b)} against its first ${r1(a)}) and has no riser`);
        if (ears && ears.db(s.to, s.to) + 0.3 < ears.db(s.from, s.from) && ears.bright(s.to, s.to) <= ears.bright(s.from, s.from) + 1)
          broken.push(`bars ${s.from}-${s.to}: the build gets quieter and no brighter as heard (${r1(ears.db(s.from, s.from))} → ${r1(ears.db(s.to, s.to))} dB)`);
      }
    }
    for (let i = 1; i < secs.length; i++) {
      const a = secs[i - 1], b = secs[i], want = b.level - a.level;
      // Into a build nothing has to rise yet (the build itself must climb); out of one, the next section must be over its last bar.
      if (b.kind === "build" || (Math.abs(want) < 1 && a.kind !== "build")) continue;
      const up = a.kind === "build" ? true : want > 0;
      const before = a.kind === "build" ? midi(a.to, a.to) : midi(a.from, a.to), after = midi(b.from, b.to);
      const by = Math.abs(want) >= 2 || a.kind === "build" ? 0.05 : 0;
      const ok = up ? after > before * (1 + by) : after < before * (1 - by);
      const where = `bar ${b.from}`;
      if (!ok) broken.push(`${where}: the plan goes ${up ? "up" : "down"} (${a.kind === "build" ? "build" : a.level} → ${b.level}), the MIDI goes ${after >= before ? "up" : "down"} (${r1(before)} → ${r1(after)})`);
      if (ears) {
        const dDb = ears.db(b.from, b.to) - ears.db(a.kind === "build" ? a.to : a.from, a.to), dHits = ears.hits(b.from, b.to) - ears.hits(a.kind === "build" ? a.to : a.from, a.to);
        const heardUp = dDb + dHits * 0.5 > 0;
        if (heardUp !== up && Math.abs(dDb) + Math.abs(dHits) > 0.5) broken.push(`${where}: the plan goes ${up ? "up" : "down"}, the mix goes ${heardUp ? "up" : "down"} (${dDb >= 0 ? "+" : ""}${r1(dDb)} dB, ${dHits >= 0 ? "+" : ""}${r1(dHits)} hits/s)`);
      }
    }
    const peak = secs.filter((s) => s.level === top && s.kind !== "build"), fullest = [...secs].sort((a, b) => midi(b.from, b.to) - midi(a.from, a.to))[0];
    if (peak.length && fullest && !peak.some((s) => s.from === fullest.from) && midi(fullest.from, fullest.to) > Math.max(...peak.map((s) => midi(s.from, s.to))) * 1.05)
      broken.push(`the fullest section is bars ${fullest.from}-${fullest.to}, not the one planned highest (bars ${peak.map((s) => `${s.from}-${s.to}`).join(", ")}, ${top})`);
  }
  return { lines, broken };
}
const mean = (v: number[]) => (v.length ? v.reduce((a, b) => a + b, 0) / v.length : 0);
const r1 = (x: number) => Math.round(x * 10) / 10;

// ---------- Parts, density, lifts, repeats (Leo 2026-11-28, "it sucks" on the rebuilt take 5: check passed it) ----------

type PartNote = { track: string; part: string; p: number; v: number; len: number; bar: number; pos: number; sec: number };
/** What a track plays: a drum piece (kick, snare, hat… by its name, or by each note on a GM drum track), bass, lead, pad or chords. */
function partOfTrack(name: string, role: string | null | undefined): string | null {
  const piece = S.pieceOfTrack(name);
  if (role === "drums" || (piece && /kick|snare|hat|clap|crash|ride|tom|shaker|rim/i.test(name))) return /^drums?\b/i.test(name) ? "drums" : piece ?? "drums";
  if (role === "bass" || /bass/i.test(name)) return "bass";
  if (role === "lead" || /lead|melody|bell|hook|vocal/i.test(name)) return "lead";
  if (role === "pad" || /pad|string/i.test(name)) return "pad";
  if (/riser|sweep|fx|cue/i.test(name)) return null;
  return "chords";
}
/** Every note of the project's unmuted MIDI tracks with its part, bar (1-based) and place in the bar (beats). */
export function partNotes(m: Model): PartNote[] {
  const map = m.tempoMap(), bt = beatTicks(m), out: PartNote[] = [];
  const last = Math.max(1, ...m.clips().map((c) => barOfTick(m, m.clipEnd(c) - 1)));
  for (const t of m.tracks().filter((x) => x.midi && !x.mute)) {
    const part = partOfTrack(t.name, t.role);
    if (!part) continue;
    for (const x of readBars(m, t.id, `1-${last}`)) {
      if (m.clipById(x.clip)?.mute) continue;
      const tick = map.tickOfBar(0) + x.at * bt, bar = barOfTick(m, tick);
      const p = part === "drums" ? S.pieceOf(x.note) : part;
      out.push({ track: t.name, part: p, p: x.note, v: x.velocity, len: x.length, bar, pos: (tick - map.tickOfBar(bar - 1)) / bt, sec: secondsOfTick(m, tick) });
    }
  }
  return out;
}
const PARTS = ["kick", "snare", "clap", "hat", "openhat", "shaker", "crash", "bass", "chords", "pad", "lead"];
/** Notes a bar of each part in bars a..b. */
function density(ns: PartNote[], a: number, b: number): Record<string, number> {
  const out: Record<string, number> = {}, n = b - a + 1;
  for (const x of ns) if (x.bar >= a && x.bar <= b) out[x.part] = (out[x.part] ?? 0) + 1 / n;
  for (const k of Object.keys(out)) out[k] = r1(out[k]);
  return out;
}
/** Swing as a percent (50 straight): how late the 8th off each beat comes, from the parts' notes there. */
export function swingOf(ns: PartNote[]): number | null {
  const d = ns.map((x) => x.pos - Math.floor(x.pos)).filter((f) => f > 0.4 && f < 0.75).map((f) => f - 0.5);
  if (d.length < 8) return null;
  const s = [...d].sort((a, b) => a - b)[Math.floor(d.length / 2)];
  return Math.round(50 + s * 100);
}
/** The register: each pitched part's middle note, and how much of the pitched notes (bass aside) sit in one octave. */
function registerOf(ns: PartNote[]) {
  const pitched = ns.filter((x) => ["chords", "pad", "lead"].includes(x.part));
  const mid = (part: string) => { const v = ns.filter((x) => x.part === part).map((x) => x.p).sort((a, b) => a - b); return v.length ? v[Math.floor(v.length / 2)] : null; };
  let best = 0;
  for (let lo = 24; lo < 108; lo++) best = Math.max(best, pitched.filter((x) => x.p >= lo && x.p < lo + 12).length);
  return { chords: mid("chords"), pad: mid("pad"), lead: mid("lead"), oneOctave: pitched.length ? best / pitched.length : 0 };
}
/** Runs of bars a track plays exactly the same (notes, places, loudness), longest first. */
function repeatsOf(ns: PartNote[], n: number): { track: string; from: number; to: number }[] {
  const out: { track: string; from: number; to: number }[] = [];
  for (const t of new Set(ns.map((x) => x.track))) {
    const prints = new Map<number, string>();
    for (const x of ns.filter((y) => y.track === t)) prints.set(x.bar, `${prints.get(x.bar) ?? ""}${x.p}@${Math.round(x.pos * 48)}:${x.v};`);
    const bars = [...prints.keys()].sort((a, b) => a - b);
    let i = 0;
    while (i < bars.length) {
      let j = i;
      while (j + 1 < bars.length && bars[j + 1] === bars[j] + 1 && prints.get(bars[j + 1]) === prints.get(bars[i])) j++;
      if (bars[j] - bars[i] + 1 >= n) out.push({ track: t, from: bars[i], to: bars[j] });
      i = j + 1;
    }
  }
  return out.sort((a, b) => b.to - b.from - (a.to - a.from));
}
/** What changes from bar b-1 to bar b: parts that come in or go, a crash, the MIDI energy's step. */
function changeAt(ns: PartNote[], b: number, energy: number[]) {
  const before = new Set(ns.filter((x) => x.bar === b - 1).map((x) => x.part)), now = new Set(ns.filter((x) => x.bar === b).map((x) => x.part));
  const inn = [...now].filter((p) => !before.has(p)), out = [...before].filter((p) => !now.has(p));
  const crash = ns.some((x) => x.bar === b && x.part === "crash" && x.pos < 0.1);
  const step = (energy[b - 1] ?? 0) - (energy[b - 2] ?? 0);
  return { inn, out, crash, step, size: inn.length + out.length + (crash ? 1 : 0) + Math.abs(step) / Math.max(1e-9, Math.max(...energy)) * 4 };
}
export function energyPerBar(ns: PartNote[], n: number): number[] {
  const bars = Array(n).fill(0);
  for (const x of ns) if (x.bar >= 1 && x.bar <= n) bars[x.bar - 1] += S.noteEnergy(x.p, x.v, x.len, PIECES.has(x.part));
  return bars;
}
const PIECES = new Set(["kick", "snare", "clap", "hat", "openhat", "shaker", "crash", "ride", "rim", "tom", "perc", "drums"]);

/**
 * How the parts play (Leo 2026-11-28): each section's notes a bar per part, and the swing, register and exact
 * repeats; at each bar the plan marks, what changes there (and the song's biggest change against the plan's
 * biggest rise). With `ref`, a project to match (take 4): each part's density against its, swing and register too.
 */
export function checkParts(m: Model, plan: Plan, ref?: Model, opts: { repeats?: number } = {}): { lines: string[]; broken: string[] } {
  const lines: string[] = [], broken: string[] = [];
  const ns = partNotes(m), n = Math.max(1, ...ns.map((x) => x.bar));
  const rs = ref ? partNotes(ref) : null;
  const secs = plan.energy.length ? S.energySections(plan.energy, n) : [{ from: 1, to: n, level: 5, kind: "level" as const }];
  // Density per section and part.
  lines.push(`notes a bar by section${rs ? " (yours / the reference's)" : ""}:`);
  const flat = new Map<string, number[]>();
  for (const s of secs) {
    const d = density(ns, s.from, s.to), rd = rs ? density(rs, s.from, s.to) : null;
    const parts = PARTS.filter((p) => d[p] || rd?.[p]);
    lines.push(`  ${s.from === s.to ? `bar ${s.from}` : `bars ${s.from}-${s.to}`} (${s.kind === "build" ? "build" : s.level}): ${parts.map((p) => `${p} ${d[p] ?? 0}${rd ? `/${rd[p] ?? 0}` : ""}`).join(", ") || "nothing"}`);
    for (const p of parts) {
      if (rd && (rd[p] ?? 0) >= 1 && (d[p] ?? 0) < rd[p] * 0.6) broken.push(`${s.from === s.to ? `bar ${s.from}` : `bars ${s.from}-${s.to}`}: ${p} plays ${d[p] ?? 0} a bar, the reference ${rd[p]}`);
      if (s.kind !== "build") (flat.get(p) ?? flat.set(p, []).get(p)!).push(d[p] ?? 0);
    }
  }
  // A part that plays as much in the quiet as in the loud doesn't follow the energy (without a reference).
  if (!rs && secs.length > 2) {
    const lv = secs.filter((s) => s.kind !== "build").map((s) => s.level);
    for (const [p, v] of flat) if (v.length === lv.length && v.every((x) => x > 0) && Math.max(...lv) - Math.min(...lv) >= 4 && Math.max(...v) <= Math.min(...v) * 1.15 && ["kick", "hat", "bass", "lead"].includes(p))
      broken.push(`${p} plays about ${v[0]} a bar in every section, whatever its energy`);
  }
  // Swing and register.
  const sw = swingOf(ns.filter((x) => PIECES.has(x.part))), rsw = rs ? swingOf(rs.filter((x) => PIECES.has(x.part))) : null;
  if (sw !== null || rsw !== null) lines.push(`swing: ${sw ?? "-"}%${rs ? ` (reference ${rsw ?? "-"}%)` : ""}`);
  if (sw !== null && rsw !== null && Math.abs(sw - rsw) >= 5) broken.push(`swing ${sw}%, the reference ${rsw}%`);
  const reg = registerOf(ns), rreg = rs ? registerOf(rs) : null;
  const pn = (p: number | null) => (p === null ? "-" : `${["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"][p % 12]}${Math.floor(p / 12) - 2}`);
  lines.push(`register: pad ${pn(reg.pad)}, chords ${pn(reg.chords)}, lead ${pn(reg.lead)}; ${Math.round(reg.oneOctave * 100)}% of the pitched notes in one octave${rreg ? ` (reference ${pn(rreg.pad)}, ${pn(rreg.chords)}, ${pn(rreg.lead)}; ${Math.round(rreg.oneOctave * 100)}%)` : ""}`);
  if (reg.oneOctave > 0.7 && (!rreg || rreg.oneOctave < reg.oneOctave - 0.1)) broken.push(`${Math.round(reg.oneOctave * 100)}% of the pitched notes sit in one octave`);
  // Exact repeats.
  const max = opts.repeats ?? 8, reps = repeatsOf(ns, max);
  for (const r of reps.slice(0, 8)) broken.push(`${r.track} plays bars ${r.from}-${r.to} exactly the same (${r.to - r.from + 1} bars)`);
  // At each bar the plan marks (and the end): something must happen.
  const e = energyPerBar(ns, n), marks = [...new Set(plan.energy.flatMap((x) => [x.from, ...(x.to ? [x.to + 1] : [])]).filter((b) => b > 1 && b <= n))].sort((a, b) => a - b);
  for (const b of marks) {
    const c = changeAt(ns, b, e);
    lines.push(`  bar ${b}: ${[c.inn.length ? `in ${c.inn.join(", ")}` : "", c.out.length ? `out ${c.out.join(", ")}` : "", c.crash ? "a crash" : "", `energy ${c.step >= 0 ? "+" : ""}${r1(c.step)}`].filter(Boolean).join(", ")}`);
    if (!c.inn.length && !c.out.length && !c.crash && Math.abs(c.step) < Math.max(...e) * 0.1) broken.push(`bar ${b}: nothing happens where the plan changes (no part in or out, no crash, energy the same)`);
  }
  if (marks.length) lines.splice(lines.length - marks.length, 0, "at the plan's changes:");
  // The biggest change should be where the plan rises most.
  if (secs.length > 1) {
    let want = secs[1].from, rise = -Infinity;
    for (let i = 1; i < secs.length; i++) { const d = secs[i].level - (secs[i - 1].kind === "build" ? secs[i - 1].level : secs[i - 1].level); if (secs[i].kind !== "build" && d > rise) { rise = d; want = secs[i].from; } }
    let big = 2, size = -1;
    for (let b = 2; b <= n; b++) { const c = changeAt(ns, b, e); if (c.size > size) { size = c.size; big = b; } }
    lines.push(`the biggest change is at bar ${big}; the plan rises most at bar ${want}`);
    if (Math.abs(big - want) >= 1 && changeAt(ns, want, e).size < size * 0.8) broken.push(`the biggest change lands at bar ${big}, not at bar ${want} where the plan rises most`);
  }
  return { lines, broken };
}

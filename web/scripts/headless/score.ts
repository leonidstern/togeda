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

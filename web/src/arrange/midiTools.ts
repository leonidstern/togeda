// The piano roll's note tools (Leo 2026-11-28, "do recs and quantize" on the
// Live ideas: 26 project scale, 28 transformations, Quantize). Pure functions
// on notes (source ticks, model.ts Note), so the piano roll, agents
// (midiOps.ts, the togeda command line) and tests all run the same code. Each
// takes the notes to change and returns the notes to put (same ids where a
// note stays, no id for a new one) and the ids to remove.
//
// Ideas from Live 12's MIDI Transformations and Scale; the code and the names
// of its settings are Togeda's own.

import { PPQ, type Note } from "./model";

// ---------- 26. Scales ----------

/** Intervals from the root, in semitones. */
export const SCALES: Record<string, { label: string; steps: number[] }> = {
  major: { label: "Major", steps: [0, 2, 4, 5, 7, 9, 11] },
  minor: { label: "Minor", steps: [0, 2, 3, 5, 7, 8, 10] },
  dorian: { label: "Dorian", steps: [0, 2, 3, 5, 7, 9, 10] },
  phrygian: { label: "Phrygian", steps: [0, 1, 3, 5, 7, 8, 10] },
  lydian: { label: "Lydian", steps: [0, 2, 4, 6, 7, 9, 11] },
  mixolydian: { label: "Mixolydian", steps: [0, 2, 4, 5, 7, 9, 10] },
  locrian: { label: "Locrian", steps: [0, 1, 3, 5, 6, 8, 10] },
  harmonic: { label: "Harmonic Minor", steps: [0, 2, 3, 5, 7, 8, 11] },
  melodic: { label: "Melodic Minor", steps: [0, 2, 3, 5, 7, 9, 11] },
  "major-pent": { label: "Major Pentatonic", steps: [0, 2, 4, 7, 9] },
  "minor-pent": { label: "Minor Pentatonic", steps: [0, 3, 5, 7, 10] },
  blues: { label: "Blues", steps: [0, 3, 5, 6, 7, 10] },
};
export const ROOTS = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
export type Scale = { root: number; mode: string };

/** "A minor" (also "F# dorian", "Bb major pentatonic", "Am", "Eb"); null when it isn't a scale. */
export function parseScale(s: string): Scale | null {
  // A chord-style key as analysis writes it: "Am" is A minor, "Eb" E♭ major.
  const short = /^\s*([A-G][#♯b♭]?)(m?)\s*$/.exec(s);
  if (short) return parseScale(`${short[1]} ${short[2] ? "minor" : "major"}`);
  const m = /^\s*([A-Ga-g])([#♯b♭]?)\s+(.+?)\s*$/.exec(s);
  if (!m) return null;
  const base = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 }[m[1].toUpperCase() as "C"];
  const root = (base + (m[2] === "#" || m[2] === "♯" ? 1 : m[2] === "b" || m[2] === "♭" ? -1 : 0) + 12) % 12;
  const want = m[3].toLowerCase().replace(/\s+/g, " ");
  const mode = Object.entries(SCALES).find(([k, v]) => k === want || v.label.toLowerCase() === want || (want === "aeolian" && k === "minor") || (want === "ionian" && k === "major"))?.[0];
  return mode ? { root, mode } : null;
}
export const scaleName = (s: Scale) => `${ROOTS[s.root]} ${SCALES[s.mode]?.label ?? s.mode}`;
export const inScale = (s: Scale | null, p: number) => !s || !SCALES[s.mode] || SCALES[s.mode].steps.includes((((p - s.root) % 12) + 12) % 12);
/** The next pitch in the scale above (dir 1) or below (-1); a semitone with no scale. */
export function scaleStep(s: Scale | null, p: number, dir: 1 | -1): number {
  let q = p + dir;
  while (q >= 0 && q <= 127 && !inScale(s, q)) q += dir;
  return Math.max(0, Math.min(127, q));
}
/** The nearest pitch in the scale (down on a tie). */
export function snapToScale(s: Scale | null, p: number): number {
  if (inScale(s, p)) return p;
  for (let k = 1; k < 12; k++) { if (inScale(s, p - k)) return p - k; if (inScale(s, p + k)) return p + k; }
  return p;
}

// ---------- 57. Drum names (General MIDI) ----------

/** Drum names for pitches on a drum track (the General MIDI map, as most drum machines and plug-ins use). */
export const DRUMS: Record<string, number> = {
  kick: 36, "kick 2": 35, rim: 37, snare: 38, clap: 39, "snare 2": 40, "tom 3": 43, "floor tom": 41, hat: 42, "closed hat": 42, "pedal hat": 44,
  "tom 2": 47, "open hat": 46, "tom 1": 50, "high tom": 50, "mid tom": 47, "low tom": 45, crash: 49, ride: 51, china: 52, "ride bell": 53, tambourine: 54,
  splash: 55, cowbell: 56, "crash 2": 57, shaker: 70, "conga high": 62, "conga low": 64,
};
const DRUM_NAME = new Map<number, string>([[35, "kick 2"], [36, "kick"], [37, "rim"], [38, "snare"], [39, "clap"], [40, "snare 2"], [41, "floor tom"], [42, "hat"],
  [43, "tom 3"], [44, "pedal hat"], [45, "low tom"], [46, "open hat"], [47, "tom 2"], [48, "tom 2b"], [49, "crash"], [50, "tom 1"], [51, "ride"], [52, "china"],
  [53, "ride bell"], [54, "tambourine"], [55, "splash"], [56, "cowbell"], [57, "crash 2"], [62, "conga high"], [64, "conga low"], [70, "shaker"]]);
/** A drum's name for a pitch on a drum track, or null. */
export const drumName = (p: number) => DRUM_NAME.get(p) ?? null;

// ---------- 55. Grooves ----------

/**
 * A groove heard in a reference (`togeda music`, bridge/src/tools/togeda-render.cpp): for each 16th of a
 * bar, where its hits land against the straight grid (a fraction of a 16th, below 0 early) and how strong
 * they are (0-1; 0 where nothing hit, which leaves a note's velocity alone).
 */
export type Groove = { name: string; offsets: number[]; accents: number[] };
export function readGroove(v: unknown): Groove | null {
  const g = v as Partial<Groove> | null;
  const ok = (a: unknown) => Array.isArray(a) && a.length === 16 && a.every((x) => typeof x === "number" && Number.isFinite(x));
  return g && typeof g.name === "string" && ok(g.offsets) && ok(g.accents)
    ? { name: g.name, offsets: g.offsets!.map((x) => Math.max(-0.5, Math.min(0.5, x))), accents: g.accents!.map((x) => Math.max(0, Math.min(1, x))) } : null;
}

// ---------- 64. Which loop passes a note plays on (the Notes tab's Plays, `togeda` notes' "plays") ----------

export const PLAYS: { id: string; label: string; oc?: "first" | "later"; rec?: [number, number] }[] = [
  { id: "all", label: "Every Pass" }, { id: "first", label: "First Pass Only", oc: "first" }, { id: "later", label: "Not the First", oc: "later" },
  { id: "1of2", label: "1st of Every 2", rec: [2, 1] }, { id: "2of2", label: "2nd of Every 2", rec: [2, 2] },
  { id: "1of4", label: "1st of Every 4", rec: [4, 1] }, { id: "4of4", label: "4th of Every 4", rec: [4, 8] }, { id: "3of4", label: "3 of Every 4 (Not the 4th)", rec: [4, 7] },
];
export const playsOf = (o: { oc?: string; rec?: [number, number] } | undefined) => PLAYS.find((x) => x.oc === o?.oc && String(x.rec) === String(o?.rec))?.id ?? "all";

// ---------- 28 + Quantize. Transformations ----------

export type Change = { put: (Omit<Note, "id"> & { id?: string })[]; remove: string[] };
export type Tool = "quantize" | "strum" | "arpeggiate" | "ornament" | "connect" | "velocity" | "spread"
  // Pitch and Time (Live's Pitch and Time Utilities, pick 41): one-click, on the Notes tab's buttons.
  | "fit" | "humanize" | "reverse" | "invert" | "stretch" | "length";
/** The one-click Pitch and Time tools (pick 41), as the Notes tab shows them. */
export const UTILITIES: { id: Tool; label: string; set?: ToolSettings }[] = [
  { id: "fit", label: "Fit to Scale" }, { id: "humanize", label: "Humanize" }, { id: "reverse", label: "Reverse" }, { id: "invert", label: "Invert" },
  { id: "stretch", label: "×2", set: { factor: 2 } }, { id: "stretch", label: "÷2", set: { factor: 0.5 } },
];
export const TOOLS: { id: Tool; label: string }[] = [
  { id: "quantize", label: "Quantize" }, { id: "strum", label: "Strum" }, { id: "arpeggiate", label: "Arpeggiate" },
  { id: "ornament", label: "Ornament" }, { id: "connect", label: "Connect" }, { id: "velocity", label: "Velocity Shaper" },
  { id: "spread", label: "Spread" },
];
export type ToolSettings = {
  /** Quantize, Arpeggiate: the grid or rate, ticks. */
  grid?: number;
  /** Quantize: 0-1 of the way to the grid. */
  strength?: number;
  /** Quantize: 0-1, every second grid step pushed late (1: to the triplet). */
  swing?: number;
  /** Quantize: the ends move too. */
  ends?: boolean;
  /** Quantize to a groove (pick 55): its 16ths' timing and accents instead of the straight grid. */
  groove?: Groove | null;
  /** Quantize with a groove: 0-1 of the way to its accents' velocities. */
  feel?: number;
  /** Strum: ticks between a chord's notes; below 0 strums down (top note first). */
  amount?: number;
  /** Arpeggiate: the order. */
  style?: "up" | "down" | "updown" | "random";
  /** Ornament: a flam before each note, or a grace note a scale step above. */
  kind?: "flam" | "grace";
  /** Velocity Shaper: from and to, 1-127, along the notes in time. */
  from?: number; to?: number;
  /** Stretch: times as long, from the first note's start (×2, ÷2, a Note Stretch drag). */
  factor?: number;
  /** Set Length: every note this long, ticks. */
  length?: number;
  /** Spread (pick 70, Bitwig's histogram): which value. */
  of?: "velocity" | "chance";
  /** Spread: % of each value's distance from the notes' middle (100 as they are, 0 all the same, 200 twice as wide). */
  width?: number;
  /** Spread: moved by this much (velocity 1-127, chance in %). */
  shift?: number;
  /** Spread: each note moved up to this far at random (velocity, or chance %), the same each time for the same notes. */
  scatter?: number;
};
export const toolDefaults = (t: Tool): ToolSettings => ({
  quantize: { grid: PPQ / 4, strength: 1, swing: 0, ends: false, groove: null, feel: 0.5 },
  strum: { amount: PPQ / 16 },
  arpeggiate: { grid: PPQ / 4, style: "up" as const },
  ornament: { kind: "flam" as const, amount: PPQ / 32 },
  connect: {},
  velocity: { from: 40, to: 120 },
  spread: { of: "velocity" as const, width: 100, shift: 0, scatter: 0 },
  fit: {}, humanize: { amount: PPQ / 32 }, reverse: {}, invert: {}, stretch: { factor: 2 }, length: { length: PPQ / 4 },
}[t]);

const keep = (n: Note) => ({ ...n });
const clampV = (v: number) => Math.max(1, Math.min(127, Math.round(v)));
/** Notes that start together (within a 64th) make a chord. */
function chords(notes: Note[]): Note[][] {
  const tol = PPQ / 16, out: Note[][] = [];
  for (const n of [...notes].sort((a, b) => a.t - b.t || a.p - b.p)) {
    const last = out.at(-1);
    if (last && n.t - last[0].t <= tol) last.push(n); else out.push([n]);
  }
  return out;
}

/**
 * Runs a tool on these notes. `origin`: the source tick the grid counts from
 * (the clip's bar line), so the grid lines up with the bars.
 */
export function transform(tool: Tool, notes: Note[], set: ToolSettings, scale: Scale | null, origin = 0): Change {
  const s = { ...toolDefaults(tool), ...set };
  if (!notes.length) return { put: [], remove: [] };
  switch (tool) {
    case "quantize": {
      if (s.groove) {
        // To the groove (pick 55): each note goes to its 16th as the reference played it, and its velocity
        // toward that 16th's accent by `feel`. Bars count from `origin`.
        const g16 = PPQ / 4, k = Math.max(0, Math.min(1, s.strength!)), feel = Math.max(0, Math.min(1, s.feel ?? 0));
        const gr = s.groove;
        return { remove: [], put: notes.map((n) => {
          const i = Math.round((n.t - origin) / g16), slot = ((i % 16) + 16) % 16;
          const target = origin + (i + gr.offsets[slot]) * g16;
          const t = Math.max(0, Math.round(n.t + (target - n.t) * k));
          const a = gr.accents[slot];
          return { ...keep(n), t, ...(s.ends ? { d: Math.max(1, n.t + n.d - t) } : {}), v: a > 0 ? clampV(n.v + (30 + 97 * a - n.v) * feel) : n.v };
        }) };
      }
      const g = Math.max(1, s.grid!), k = Math.max(0, Math.min(1, s.strength!)), sw = Math.max(0, Math.min(1, s.swing!));
      const target = (t: number) => {
        const i = Math.round((t - origin) / g);
        // Swing: odd steps late by up to a third of a step (straight 8ths to triplet 8ths at 1).
        return origin + i * g + (i % 2 !== 0 ? (sw * g) / 3 : 0);
      };
      return { remove: [], put: notes.map((n) => {
        const t = Math.max(0, Math.round(n.t + (target(n.t) - n.t) * k));
        const end = s.ends ? Math.round(n.t + n.d + (target(n.t + n.d) - (n.t + n.d)) * k) : t + n.d;
        return { ...keep(n), t, d: Math.max(1, end - t) };
      }) };
    }
    case "strum": {
      const put: Change["put"] = [];
      for (const ch of chords(notes)) {
        const order = s.amount! >= 0 ? ch : [...ch].reverse(), step = Math.abs(s.amount!);
        order.forEach((n, i) => { const t = n.t + i * step; put.push({ ...keep(n), t, d: Math.max(1, n.t + n.d - t) }); });
      }
      return { put, remove: [] };
    }
    case "arpeggiate": {
      // Each chord becomes its pitches one after another, every grid step, for as long as it lasted.
      const put: Change["put"] = [], remove: string[] = [], g = Math.max(1, s.grid!);
      for (const ch of chords(notes)) {
        if (ch.length < 2) continue;
        const ps = [...ch].sort((a, b) => a.p - b.p);
        const seq = s.style === "down" ? [...ps].reverse() : s.style === "updown" ? [...ps, ...ps.slice(1, -1).reverse()] : ps;
        const start = Math.min(...ch.map((n) => n.t)), end = Math.max(...ch.map((n) => n.t + n.d));
        let r = 7;
        for (let t = start, i = 0; t < end && put.length < 20_000; t += g, i++) { // a clip holds 20,000 notes at most
          const n = s.style === "random" ? seq[(r = (r * 1103515245 + 12345) & 0x7fffffff) % seq.length] : seq[i % seq.length];
          put.push({ p: n.p, t, d: Math.min(g, end - t), v: n.v, ...(n.lk ? { lk: true } : {}) });
        }
        remove.push(...ch.map((n) => n.id));
      }
      return { put, remove };
    }
    case "ornament": {
      // A short note just before each one: the same pitch (flam) or a scale step above (grace).
      const a = Math.max(1, Math.abs(s.amount!)), put: Change["put"] = [];
      for (const n of notes) {
        if (n.t - a < 0) continue;
        put.push({ p: s.kind === "grace" ? scaleStep(scale, n.p, 1) : n.p, t: n.t - a, d: a, v: clampV(n.v * 0.6) });
      }
      return { put, remove: [] };
    }
    case "connect": {
      // Legato: each note lasts until the next start (a chord's notes end together).
      const starts = [...new Set(notes.map((n) => n.t))].sort((x, y) => x - y);
      return { remove: [], put: notes.flatMap((n) => {
        const next = starts.find((t) => t > n.t);
        return next === undefined ? [] : [{ ...keep(n), d: next - n.t }];
      }) };
    }
    case "fit": return { remove: [], put: notes.map((n) => ({ ...keep(n), p: snapToScale(scale, n.p) })) };
    case "humanize": {
      // Starts and velocities a little off, the same each time for the same notes (seeded by their ids).
      const a = Math.max(1, s.amount ?? PPQ / 32);
      return { remove: [], put: notes.map((n) => ({ ...keep(n), t: Math.max(0, Math.round(n.t + (roll(1, n.id, 0) * 2 - 1) * a)), v: clampV(n.v + (roll(2, n.id, 0) * 2 - 1) * 8) })) };
    }
    case "reverse": {
      // Last note first: each note's end lands where the mirror of its start was.
      const t0 = Math.min(...notes.map((n) => n.t)), t1 = Math.max(...notes.map((n) => n.t + n.d));
      return { remove: [], put: notes.map((n) => ({ ...keep(n), t: t0 + t1 - (n.t + n.d) })) };
    }
    case "invert": {
      const lo = Math.min(...notes.map((n) => n.p)), hi = Math.max(...notes.map((n) => n.p));
      return { remove: [], put: notes.map((n) => ({ ...keep(n), p: lo + hi - n.p })) };
    }
    case "stretch": {
      const f = Math.max(1 / 64, Math.min(64, s.factor ?? 2)), t0 = s.amount !== undefined ? s.amount : Math.min(...notes.map((n) => n.t));
      return { remove: [], put: notes.map((n) => ({ ...keep(n), t: Math.max(0, Math.round(t0 + (n.t - t0) * f)), d: Math.max(1, Math.round(n.d * f)) })) };
    }
    case "length": return { remove: [], put: notes.map((n) => ({ ...keep(n), d: Math.max(1, Math.round(s.length ?? PPQ / 4)) })) };
    case "spread": {
      // Bitwig 5's value histogram: squeeze or widen the values round their middle, move them, scatter them.
      const ch = s.of === "chance", get = (n: Note) => (ch ? (n.c ?? 1) * 100 : n.v);
      const vs = notes.map(get), mid = (Math.min(...vs) + Math.max(...vs)) / 2, w = (s.width ?? 100) / 100;
      const at = (n: Note) => mid + (get(n) - mid) * w + (s.shift ?? 0) + (roll(3, n.id, 0) * 2 - 1) * (s.scatter ?? 0);
      return { remove: [], put: notes.map((n) => {
        if (!ch) return { ...keep(n), v: clampV(at(n)) };
        const c = Math.max(0, Math.min(100, Math.round(at(n)))) / 100;
        return { ...keep(n), c: c >= 1 ? undefined : c };
      }) };
    }
    case "velocity": {
      const t0 = Math.min(...notes.map((n) => n.t)), t1 = Math.max(...notes.map((n) => n.t));
      return { remove: [], put: notes.map((n) => ({ ...keep(n), v: clampV(s.from! + (s.to! - s.from!) * (t1 > t0 ? (n.t - t0) / (t1 - t0) : 1)) })) };
    }
  }
}

// ---------- 27. Chance and velocity range ----------

/** A seeded roll per note and play (engine.ts): the same seed, the same notes. */
export function roll(seed: number, id: string, k: number): number {
  let h = (seed ^ 0x9e3779b9) >>> 0;
  for (let i = 0; i < id.length; i++) h = Math.imul(h ^ id.charCodeAt(i), 0x85ebca6b) >>> 0;
  h = Math.imul(h ^ (k + 1), 0xc2b2ae35) >>> 0;
  h ^= h >>> 16;
  return (h >>> 0) / 4294967296;
}

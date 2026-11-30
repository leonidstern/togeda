// togeda plan (Leo 2026-11-30, the Plan row): the person's intent for the project as the window's Plan row shows
// it, in lines an agent reads before every ask: key and tempo, the phrase, each section with its vibe words and
// tension, the marks (heard or not, from the last check), bars locked from Claude, the Words list from Notes and
// the bars kept as examples of a word. ../../src/arrange/plan.ts keeps the data.
import type { Model } from "../../src/arrange/model";
import { scaleName } from "../../src/arrange/midiTools";
import { energyBars, LINE_KINDS, LINES, notesWords, readPagePlan, type LineKind, type PlanHeard } from "../../src/arrange/plan";

export type PlanView = {
  key: string | null; bpm: number; phrase: number;
  /** What the line means: its kind and the words at 0 and 10. */
  line: { kind: LineKind; low: string; high: string };
  sections: { name: string; bars: string; vibe: string | null; tension: number | null; phase: Phase | null }[];
  tension: string;
  marks: { bar: number; text: string; heard: boolean | null }[];
  locked: string[];
  words: { word: string; means: string }[];
  examples: { word: string; bars: string }[];
  heard: { at: string; misses: string[] } | null;
};

/**
 * Where a section stands in the plan's tension, so an agent knows what it is for without reading numbers: build
 * (a build runs through it), peak (at the plan's highest), lift or drop (2 or more above or below the section
 * before), low (at the plan's lowest), steady (none of these). Null without tension in the plan.
 */
export type Phase = "build" | "peak" | "lift" | "drop" | "low" | "steady";
export const PHASES: readonly Phase[] = ["build", "peak", "lift", "drop", "low", "steady"];

export function phaseOf(tension: number | null, before: number | null, building: boolean, lo: number, hi: number): Phase | null {
  if (tension === null) return null;
  if (building) return "build";
  if (hi - lo >= 1 && tension >= hi - 0.5) return "peak";
  if (before !== null && tension - before >= 2) return "lift";
  if (before !== null && before - tension >= 2) return "drop";
  if (hi - lo >= 1 && tension <= lo + 0.5) return "low";
  return "steady";
}

const r1 = (x: number) => Math.round(x * 10) / 10;

/** The plan as an agent reads it, over the project's first `bars` bars. */
export function planView(m: Model, bars: number): PlanView {
  const p = readPagePlan(m), map = m.tempoMap(), sc = m.scale();
  const barOf = (t: number) => Math.floor(map.barAt(t) + 1e-9) + 1;
  const n = Math.max(1, bars, ...p.marks.map((x) => x.bar), ...p.locks.map((x) => x.to), ...p.energy.map((x) => x.to ?? x.from));
  const eb = p.energy.length ? energyBars(p.energy, n) : null, lv = eb ? eb.level : null;
  const mean = (a: number, z: number) => { if (!lv) return null; const xs = lv.slice(a - 1, z).filter((x) => Number.isFinite(x)); return xs.length ? r1(xs.reduce((s, x) => s + x, 0) / xs.length) : null; };
  const ms = m.markers();
  const spans = ms.map((x, i) => { const a = barOf(x.tick), z = ms[i + 1] ? barOf(ms[i + 1].tick) - 1 : n; return { x, a, z: Math.max(a, z), t: mean(a, Math.max(a, z)) }; });
  const ts = spans.map((s) => s.t).filter((t): t is number => t !== null), lo = Math.min(...ts), hi = Math.max(...ts);
  const sections = spans.map(({ x, a, z, t }, i) => ({
    name: x.name, bars: `${a}-${z}`, vibe: p.vibes[x.id] ?? null, tension: t,
    phase: phaseOf(t, i ? spans[i - 1].t : null, !!eb && eb.build.slice(a - 1, z).some(Boolean), lo, hi),
  }));
  const heardMark = (bar: number) => (p.heard ? (p.heard.marks[String(bar)] ?? null) : null);
  const tension = p.energy.map((e) => `${e.to !== undefined && e.to !== e.from ? `${e.from}-${e.to}` : e.from}=${e.level}`).join(" ");
  const misses: string[] = [];
  if (p.heard && lv) {
    let run: { a: number; z: number; plan: number; heard: number } | null = null;
    const flush = () => { if (run) misses.push(`bars ${run.a}-${run.z}: planned ${r1(run.plan)}, heard ${r1(run.heard)}`); run = null; };
    for (let b = 1; b <= n; b++) {
      const h = p.heard.tension[b - 1], want = lv[b - 1];
      if (typeof h === "number" && Number.isFinite(want) && Math.abs(h - want) >= 1.5) { if (run && run.z === b - 1) { run.z = b; } else { flush(); run = { a: b, z: b, plan: want, heard: h }; } }
      else flush();
    }
    flush();
  }
  return {
    key: sc ? scaleName(sc) : null, bpm: Math.round(m.bpm()), phrase: p.phrase, line: { kind: p.line, low: LINES[p.line].low, high: LINES[p.line].high }, sections, tension,
    marks: p.marks.map((x) => ({ bar: x.bar, text: x.text, heard: heardMark(x.bar) })),
    locked: p.locks.map((l) => `${l.from}-${l.to}`),
    words: notesWords(m.notes()),
    examples: p.examples.map((x) => ({ word: x.word, bars: `${x.from}-${x.to}` })),
    heard: p.heard ? { at: new Date(p.heard.at).toISOString().slice(0, 16).replace("T", " "), misses } : null,
  };
}

export function planLines(v: PlanView): string[] {
  const empty = !v.sections.some((s) => s.vibe) && !v.tension && !v.marks.length && !v.locked.length && !v.words.length && !v.examples.length;
  const L = LINES[v.line.kind].label.toLowerCase();
  if (empty) return [`no plan yet (${v.key ? `${v.key} · ` : ""}${v.bpm} BPM). The person writes it in the window's Plan row (View › Show Plan); togeda plan --vibe/--mark/--tension write it too.`];
  return [
    `plan: ${v.key ? `${v.key} · ` : ""}${v.bpm} BPM · phrases of ${v.phrase} bars (sections, marks and edits start on phrase lines)`,
    ...(v.sections.length ? ["sections:", ...v.sections.map((s) => `  ${s.name} (bars ${s.bars})${s.vibe ? `: ${s.vibe}` : ""}${s.tension !== null ? ` · ${L} ${s.tension}` : ""}${s.phase ? ` · ${s.phase}` : ""}`)] : []),
    ...(v.tension ? [`${L} by bar (0 ${v.line.low}, 10 ${v.line.high}): ${v.tension}`] : []),
    ...(v.marks.length ? ["what changes where:", ...v.marks.map((x) => `  bar ${x.bar}: ${x.text}${x.heard === false ? " (NOT HEARD in the last check)" : x.heard ? " (heard)" : ""}`)] : []),
    ...(v.locked.length ? [`locked from Claude: bars ${v.locked.join(", ")} (leave them alone: a run that changes them is refused)`] : []),
    ...(v.words.length ? ["what the person's words mean (Notes › Words):", ...v.words.map((w) => `  ${w.word}: ${w.means}`)] : []),
    ...(v.examples.length ? [`bars that show what a word means: ${v.examples.map((x) => `"${x.word}" ${x.bars}`).join(", ")} (togeda words <project> measures them)`] : []),
    ...(v.heard ? [`last check (${v.heard.at} UTC): ${v.heard.misses.length ? `${L} missed in ${v.heard.misses.join("; ")}` : `${L} as planned`}`] : []),
  ];
}

/**
 * What a bounce did, for the Plan row (`check --mix`): each bar's measure for the line's kind (tension: dB + hits/s
 * ÷ 2, as check weighs them; density: hits/s; brightness; space: width; novelty: the change from the bar before in
 * the marks' units) put on the plan's own scale (the lowest bar at the plan's lowest level, the highest at its
 * highest), and each mark heard when its bar changes from the bar before (1.5 dB, 1 hit/s or 3 % brightness).
 * Null without a line in the plan.
 */
export type HeardBar = { db: number; hits: number; bright: number; width: number };
export function lineMeasure(kind: LineKind, bars: HeardBar[]): (number | null)[] {
  return bars.map((b, i) => {
    if (b.db <= -70) return null;
    if (kind === "density") return b.hits;
    if (kind === "brightness") return b.bright;
    if (kind === "space") return b.width;
    if (kind === "novelty") { const a = bars[i - 1]; return a ? Math.abs(b.db - a.db) / 1.5 + Math.abs(b.hits - a.hits) + Math.abs(b.bright - a.bright) / 3 : 0; }
    return b.db + b.hits / 2;
  });
}
export function planHeard(m: Model, bars: HeardBar[]): PlanHeard | null {
  const p = readPagePlan(m);
  if (!p.energy.length || !bars.length) return null;
  const lv = energyBars(p.energy, bars.length).level.filter(Number.isFinite), lo = Math.min(...lv), hi = Math.max(...lv);
  const score = lineMeasure(p.line, bars), xs = score.filter((x): x is number => x !== null);
  const s0 = Math.min(...xs), s1 = Math.max(...xs);
  const tension = score.map((x) => (x === null ? null : Math.round((s1 - s0 < 1e-6 ? (lo + hi) / 2 : lo + ((x - s0) / (s1 - s0)) * (hi - lo)) * 10) / 10));
  const marks: Record<string, boolean> = {};
  for (const k of p.marks) {
    const a = bars[k.bar - 2], b = bars[k.bar - 1];
    if (!b) continue;
    marks[String(k.bar)] = !a || Math.abs(b.db - a.db) >= 1.5 || Math.abs(b.hits - a.hits) >= 1 || Math.abs(b.bright - a.bright) >= 3;
  }
  return { tension, marks, at: Date.now() };
}

const bars = { type: "string", pattern: "^\\d+-\\d+$", description: "first-last bar, 1-based" };
/** JSON Schema of `togeda plan --json`'s result (togeda schema plan). */
export const planSchema = {
  $schema: "https://json-schema.org/draft/2020-12/schema",
  title: "togeda plan",
  type: "object",
  required: ["key", "bpm", "phrase", "line", "sections", "tension", "marks", "locked", "words", "examples", "heard"],
  properties: {
    key: { type: ["string", "null"], description: "the project's scale, as C minor" },
    bpm: { type: "integer" },
    phrase: { enum: [4, 8, 16, 32], description: "bars a phrase; sections, marks and edits start on phrase lines" },
    line: { type: "object", required: ["kind", "low", "high"], description: "what the plan's one line means; tension, phase and heard all follow it",
      properties: { kind: { enum: LINE_KINDS }, low: { type: "string", description: "what 0 means" }, high: { type: "string", description: "what 10 means" } } },
    sections: {
      type: "array",
      items: {
        type: "object", required: ["name", "bars", "vibe", "tension", "phase"],
        properties: {
          name: { type: "string" }, bars,
          vibe: { type: ["string", "null"], description: "the person's words for it" },
          tension: { type: ["number", "null"], minimum: 0, maximum: 10, description: "the line's mean over the section (tension, or what line.kind says)" },
          phase: { enum: [...PHASES, null], description: "build: a build runs through it; peak: at the plan's highest; lift/drop: 2 or more above/below the section before; low: at the plan's lowest; steady: none of these; null without tension" },
        },
      },
    },
    tension: { type: "string", description: "the line's marks as written: bar=level or bars=build, space-separated" },
    marks: { type: "array", items: { type: "object", required: ["bar", "text", "heard"], properties: { bar: { type: "integer", minimum: 1 }, text: { type: "string" }, heard: { type: ["boolean", "null"], description: "whether the last check --mix heard a change there" } } } },
    locked: { type: "array", items: bars, description: "bars locked from Claude: a run that changes them fails with code locked" },
    words: { type: "array", items: { type: "object", required: ["word", "means"], properties: { word: { type: "string" }, means: { type: "string" } } } },
    examples: { type: "array", items: { type: "object", required: ["word", "bars"], properties: { word: { type: "string" }, bars } } },
    heard: { type: ["object", "null"], required: ["at", "misses"], properties: { at: { type: "string", description: "UTC, YYYY-MM-DD HH:MM" }, misses: { type: "array", items: { type: "string" } } } },
  },
} as const;

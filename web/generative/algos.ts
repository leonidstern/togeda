// Rhythm algorithms: one drum part a spec (Euclidean, additive, every n, deep, complement, cellular
// automata, Turing machine, a style's probability grid, Markov beat cells), and styles learned from
// loops (styleRules, styleSpecs). Pure: the loops to learn from are passed in.
import { CH, CLAP, K, OH, RIDE, RIM, S, resample, seeded, TIME_44, type LoopBars, type NoteIn, type Time } from "./common";
import { DRUMS } from "./rules";

// One drum part a spec, a row of 16 steps per bar (some change bar to bar):
//   e5 / e5+2   Euclidean: 5 hits spread evenly, rotated 2 steps
//   a332 / a3322+1   additive: groups of 3, 3, 2… (repeated to fill 16), a hit at each group's start
//   n3 / n3+1   every 3rd step, from step 1
//   d5          a deep rhythm: 5 hits whose distances each occur a different number of times
//   comp:kick   the gaps of another part (kick, snare, hats)
//   ca30 / ca90 an elementary cellular automaton (rule 30, 90…), one generation a bar from a single cell
//   turing / turing:0.2   a shift-register loop that changes a step with that chance each bar (seeded)
//   grid:funk   each step at the chance the style's loops hit it (Groove MIDI's loops, fetched)
//   markov      beat cells (4 steps) chained as the drummers' loops chain them (fetched)
//   x...x...    the steps themselves
// The bar's steps for the call being made (16 unless a time says otherwise; algoRows sets it).
let STEPS = 16;
const rotRow = (s: string, r: number) => { const n = s.length, k = ((r % n) + n) % n; return s.slice(n - k) + s.slice(0, n - k); };
const rowOf = (hits: number[]) => Array.from({ length: STEPS }, (_, i) => (hits.includes(i) ? "x" : ".")).join("");
// Hits where i·k mod n < k: evenly spread, the first on step 0 (E(2,16) is steps 0 and 8; +4 makes it a backbeat).
export const euclid = (k: number, rot = 0, steps = STEPS) => rotRow(Array.from({ length: steps }, (_, i) => ((i * Math.min(steps, k)) % steps < Math.min(steps, k) ? "x" : ".")).join(""), rot);
function deepRow(k: number, rand: () => number): string {
  for (let tries = 0; tries < 4000; tries++) {
    const h = new Set<number>([0]);
    while (h.size < k) h.add(Math.floor(rand() * STEPS));
    const hs = [...h].sort((a, b) => a - b), cnt = new Map<number, number>();
    for (let a = 0; a < hs.length; a++) for (let b = a + 1; b < hs.length; b++) { const d = Math.min(hs[b] - hs[a], STEPS - (hs[b] - hs[a])); cnt.set(d, (cnt.get(d) ?? 0) + 1); }
    const v = [...cnt.values()];
    if (new Set(v).size === v.length) return rowOf(hs);
  }
  return euclid(k);
}
function caRows(rule: number, bars: number): string[] {
  let row = "x" + ".".repeat(STEPS - 1);
  const out: string[] = [];
  for (let g = 0; g < bars; g++) {
    out.push(row);
    row = Array.from({ length: STEPS }, (_, i) => ((rule >> ((row[(i + STEPS - 1) % STEPS] === "x" ? 4 : 0) | (row[i] === "x" ? 2 : 0) | (row[(i + 1) % STEPS] === "x" ? 1 : 0))) & 1 ? "x" : ".")).join("");
  }
  return out;
}
/** Rows (one a bar) for a drum from its spec. `other` gives the other parts' rows for complements. */
export function algoRows(spec: string, bars: number, drum: 0 | 1 | 2, seed: number, other: (name: string) => string[], loopBars: () => LoopBars[] = () => [], steps = 16): string[] {
  const prev = STEPS;
  STEPS = steps;
  try { return rowsFor(spec, bars, drum, seed, other, loopBars); } finally { STEPS = prev; }
}
function rowsFor(spec: string, bars: number, drum: 0 | 1 | 2, seed: number, other: (name: string) => string[], loopBars: () => LoopBars[]): string[] {
  const rand = seeded(seed + drum * 7919);
  const same = (r: string) => Array(bars).fill(r);
  let m: RegExpExecArray | null;
  if (/^[x.]{2,64}$/.test(spec)) return same(resample(spec, STEPS));
  if ((m = /^e(\d+)(?:\+(\d+))?$/.exec(spec))) return same(euclid(Number(m[1]), Number(m[2] ?? 0)));
  if ((m = /^n(\d+)(?:\+(\d+))?$/.exec(spec))) { const n = Math.max(1, Number(m[1])), o = Number(m[2] ?? 0); return same(rowOf(Array.from({ length: STEPS }, (_, i) => i).filter((i) => i >= o && (i - o) % n === 0))); }
  if ((m = /^a([234]+)(?:\+(\d+))?$/.exec(spec))) {
    const parts = [...m[1]].map(Number), hits: number[] = [];
    for (let t = 0, i = 0; t < STEPS; t += parts[i++ % parts.length]) hits.push(t);
    return same(rotRow(rowOf(hits), Number(m[2] ?? 0)));
  }
  if ((m = /^d(\d+)$/.exec(spec))) return same(deepRow(Number(m[1]), rand));
  if ((m = /^comp:(kick|snare|hats)$/.exec(spec))) return other(m[1]).map((r) => [...r].map((c) => (c === "x" ? "." : "x")).join(""));
  if ((m = /^ca(\d+)$/.exec(spec))) return caRows(Number(m[1]) & 255, bars);
  if ((m = /^turing(?::([\d.]+))?$/.exec(spec))) {
    const p = Number(m[1] ?? 0.15);
    let r = rowOf(Array.from({ length: STEPS }, (_, i) => i).filter(() => rand() < 0.35));
    return Array.from({ length: bars }, () => { const cur = r; r = [...r].map((c) => (rand() < p ? (c === "x" ? "." : "x") : c)).join(""); return cur; });
  }
  if ((m = /^grid(?::(\w+))?$/.exec(spec))) {
    const loops = loopBars().filter((l) => !m![1] || l.style === m![1]);
    if (!loops.length) throw new Error(`grid${m[1] ? `:${m[1]}` : ""}: needs drummers' loops (togeda patterns fill groove-midi)${m[1] ? ` with style ${m[1]}` : ""}`);
    const chance = Array(16).fill(0); let n = 0;
    for (const l of loops) for (const b of l.rows) { n++; for (let i = 0; i < 16; i++) if (b[drum][i] === "x") chance[i]++; }
    return Array.from({ length: bars }, () => resample(chance.map((c) => (rand() < c / n ? "x" : ".")).join(""), STEPS));
  }
  if ((m = /^markov(?::(\w+))?$/.exec(spec))) {
    const loops = loopBars().filter((l) => !m![1] || l.style === m![1]);
    if (!loops.length) throw new Error(`markov${m[1] ? `:${m[1]}` : ""}: needs drummers' loops (togeda patterns fill groove-midi)${m[1] ? ` with style ${m[1]}` : ""}`);
    const next = new Map<string, string[]>(), starts: string[] = [];
    for (const l of loops) {
      const cells = l.rows.flatMap((b) => [0, 4, 8, 12].map((o) => b[drum].slice(o, o + 4)));
      starts.push(cells[0]);
      cells.forEach((c, i) => (next.get(c) ?? next.set(c, []).get(c)!).push(cells[(i + 1) % cells.length]));
    }
    let c = starts[Math.floor(rand() * starts.length)];
    // Cells until the bar is full (a 7/8 bar takes three and a half), resampled when the grid isn't 16ths of a beat.
    const cellsPerBar = Math.ceil(STEPS / 4);
    return Array.from({ length: bars }, () => { let r = ""; for (let k = 0; k < cellsPerBar; k++) { r += c; const opts = next.get(c) ?? starts; c = opts[Math.floor(rand() * opts.length)]; } return r.slice(0, STEPS); });
  }
  throw new Error(`no rhythm spec ${spec}: e5, e5+2, a332, n3+1, d5, comp:kick, ca30, turing:0.2, grid:funk, markov, or 16 steps like x...x...`);
}
/** Drum notes from one spec per part (kick, snare, hats; "-" or missing: none). */
export function algoNotes(specs: { kick?: string; snare?: string; hats?: string }, bars: number, seed = 1, loopBars: () => LoopBars[] = () => [], time: Time = TIME_44): NoteIn[] {
  const rows: Record<string, string[]> = {};
  const order: ("kick" | "snare" | "hats")[] = ["kick", "snare", "hats"];
  const get = (name: string) => rows[name] ?? Array(bars).fill(".".repeat(time.steps));
  // Complements last, so the parts they follow are made.
  for (const pass of [false, true]) for (const [i, name] of order.entries()) {
    const sp = specs[name];
    if (!sp || sp === "-" || sp.startsWith("comp:") !== pass) continue;
    rows[name] = algoRows(sp, bars, i as 0 | 1 | 2, seed, get, loopBars, time.steps);
  }
  const pitch = { kick: K, snare: S, hats: CH }, out: NoteIn[] = [];
  const len = time.beats / time.steps, spb = time.steps / time.beats;
  for (const name of order) (rows[name] ?? []).forEach((r, b) => { for (let s = 0; s < time.steps; s++) if (r[s] === "x") out.push({ pitch: pitch[name], at: Math.round((b * time.beats + s * len) * 1000) / 1000, length: len, velocity: Math.abs(s / spb - Math.round(s / spb)) < 1e-6 ? 105 : 85 }); });
  return out.sort((a, b) => a.at - b.at);
}

/**
 * A style's rhythm rules (Leo 2026-11-28, "for algos are they mapped to style somehow?", "yes"): from the
 * style's loops, per drum, which rule specs make its bars and how often, and how many bars no rule makes.
 * An electronic style Togeda writes itself (house, techno…) is its own rows.
 */
export function styleRules(style: string, loopBars: () => LoopBars[]): { specs: [string, number][]; ruleShare: number; loops: number }[] {
  const d = DRUMS[style];
  if (d) {
    const role = (p: number) => (p === K ? 0 : p === S || p === CLAP || p === RIM ? 1 : p === CH || p === OH || p === RIDE ? 2 : -1);
    const rows = [".".repeat(16), ".".repeat(16), ".".repeat(16)];
    for (const [p, row] of Object.entries(d.grid)) { const r = role(Number(p)); if (r >= 0) rows[r] = [...rows[r]].map((c, i) => (c === "x" || row[i] !== "." ? "x" : ".")).join(""); }
    return rows.map((r) => ({ specs: [[r, 1]] as [string, number][], ruleShare: 1, loops: 0 }));
  }
  const loops = loopBars().filter((l) => l.style === style);
  if (loops.length < 4) throw new Error(`style ${style}: ${loops.length} loops to learn from (togeda patterns fill groove-midi; styles: ${[...new Set(loopBars().map((l) => l.style))].join(", ")}, or ${Object.keys(DRUMS).join(", ")})`);
  const specs: string[] = [];
  for (let k = 1; k <= 16; k++) for (let r = 0; r < 16; r++) specs.push(`e${k}+${r}`);
  for (let n = 2; n <= 8; n++) for (let o = 0; o < n; o++) specs.push(`n${n}+${o}`);
  for (const a of ["332", "3322", "3332", "33334", "323", "233", "2332", "3223"]) for (let r = 0; r < 16; r++) specs.push(`a${a}+${r}`);
  const byRow = new Map<string, string>();
  for (const sp of specs) { const r = algoRows(sp, 1, 0, 1, () => [])[0]; if (!byRow.has(r)) byRow.set(r, sp); }
  return [0, 1, 2].map((d2) => {
    const count = new Map<string, number>();
    let made = 0, bars = 0;
    for (const l of loops) for (const b of l.rows) { bars++; const sp = byRow.get(b[d2]) ?? (b[d2].includes("x") ? null : "-"); if (sp) { made++; count.set(sp, (count.get(sp) ?? 0) + 1); } }
    return { specs: [...count].sort((x, y) => y[1] - x[1]).map(([sp, n]) => [sp, n / Math.max(1, made)] as [string, number]), ruleShare: made / Math.max(1, bars), loops: loops.length };
  });
}
/** Per drum, a spec drawn the way the style plays it: one of its rules by their share, else (as often as its bars aren't rule-made) its Markov chain. */
export function styleSpecs(styleIn: string, seed: number, loopBars: () => LoopBars[]): { kick: string; snare: string; hats: string } {
  // Styles mixed ("techno+funk"): each drum takes one of them (seeded), so the blend changes with --seed.
  const styles = styleIn.split("+").map((x) => x.trim()).filter(Boolean);
  if (styles.length > 1) {
    const r = seeded(seed * 17 + 3), each = styles.map((st, i) => styleSpecs(st, seed + i, loopBars));
    return { kick: each[Math.floor(r() * each.length)].kick, snare: each[Math.floor(r() * each.length)].snare, hats: each[Math.floor(r() * each.length)].hats };
  }
  const style = styles[0];
  const rules = styleRules(style, loopBars), rand = seeded(seed * 31 + 7);
  const pick = (d: number) => {
    const r = rules[d];
    // The style's common rules only (5% or more of its rule-made bars; "no part" only when that's the usual).
    const common = r.specs.filter(([sp, w]) => w >= 0.05 && (sp !== "-" || w >= 0.5));
    const total = common.reduce((a, [, w]) => a + w, 0);
    if (!common.length || (rand() >= Math.min(1, r.ruleShare * 1.3) && r.loops >= 8)) return r.loops >= 8 ? `markov:${style}` : common[0]?.[0] ?? "-";
    let x = rand() * total;
    for (const [sp, w] of common) { if ((x -= w) <= 0) return sp; }
    return common[0][0];
  };
  // Hats left out are mostly quiet ones the fingerprints skip (ghost strokes), not a style with none.
  const hats = pick(2);
  return { kick: pick(0), snare: pick(1), hats: hats === "-" && rules[2].loops >= 8 ? `markov:${style}` : hats };
}

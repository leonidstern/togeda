// The lean source (Leo 2026-11-28, "keep lean source as we done here"): the drummers' sets distilled.
// Of every distinct loop (a take's main repeating bar or two), only those no rhythm rule makes on every
// drum (Euclidean, every n, additive, deep, complement); and every distinct fill. Each keeps its notes
// inside (real timing and velocity, from the first take that plays it), so lean stays useful after the
// full sets are cleaned. Built from whichever sets are here; a few MB.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { algoRows } from "./algos";
import { barPrints, DATA_DIR, EGMD_CREDIT, GMD_CREDIT, grooveNotes, groovePatterns } from "./groove";
import type { Pattern } from "./common";

const LEAN = () => join(DATA_DIR, "lean.json");
export const leanPatterns = (): Pattern[] => (existsSync(LEAN()) ? (JSON.parse(readFileSync(LEAN(), "utf8")) as Pattern[]) : []);

/** Every row a rule makes (on one bar of 16 steps): what "rule-made" means here. */
function ruleRows(): Set<string> {
  const rows = new Set<string>();
  const add = (spec: string) => { try { rows.add(algoRows(spec, 1, 0, 1, () => [])[0]); } catch { /* not a spec */ } };
  for (let k = 0; k <= 16; k++) for (let r = 0; r < 16; r++) add(`e${k}+${r}`);
  for (let n = 1; n <= 8; n++) for (let o = 0; o < n; o++) add(`n${n}+${o}`);
  const comps: string[] = [];
  const walk = (left: number, acc: string) => { if (!left) return comps.push(acc); for (const p of [2, 3, 4]) if (p <= left) walk(left - p, acc + p); };
  walk(16, "");
  for (const c of comps) for (let r = 0; r < 16; r++) add(`a${c}+${r}`);
  rows.add(".".repeat(16));
  return rows;
}
const deep = (s: string) => {
  const h = [...s].flatMap((c, i) => (c === "x" ? [i] : []));
  if (h.length < 3) return false;
  const cnt = new Map<number, number>();
  for (let a = 0; a < h.length; a++) for (let b = a + 1; b < h.length; b++) { const d = Math.min(h[b] - h[a], 16 - (h[b] - h[a])); cnt.set(d, (cnt.get(d) ?? 0) + 1); }
  const v = [...cnt.values()];
  return new Set(v).size === v.length;
};

export function buildLean(): string {
  const takes = groovePatterns();
  if (!takes.length) throw new Error("lean is made from the drummers' sets: togeda patterns fill groove-midi (and e-gmd) first");
  const rules = ruleRows();
  const neg = (a: string) => [...a].map((c) => (c === "x" ? "." : "x")).join("");
  const made = (bars: string[][]) => [0, 1, 2].every((d) => bars.every((r) => rules.has(r[d]) || deep(r[d]) || [0, 1, 2].some((o) => o !== d && r[d] === neg(r[o]))));
  const out: Pattern[] = [], seenLoop = new Set<string>(), seenFill = new Set<string>();
  let ruleMade = 0;
  // Numbered per style and kind: lean-funk-1, lean-fill-funk-1…
  const count = new Map<string, number>(), nth = (k: string) => { const n = (count.get(k) ?? 0) + 1; count.set(k, n); return n; };
  const pack = (p: Pattern, bars: number, from: number) => grooveNotes(p, bars, from).map((n) => [Number(n.pitch), n.at, Math.round(n.length * 1000) / 1000, n.velocity ?? 100] as [number, number, number, number]);
  const credit = (p: Pattern) => (p.source === "e-gmd" ? EGMD_CREDIT : GMD_CREDIT);
  for (const p of takes) {
    if (!p.file || !existsSync(p.file)) continue;
    if (p.fill) {
      let key: string;
      try { key = barPrints(p).join("/"); } catch { continue; }
      if (!key.includes("x") || seenFill.has(key)) continue;
      seenFill.add(key);
      out.push({ name: `lean-fill-${p.style}-${nth(`fill-${p.style}`)}`, source: "lean", kind: "drums", style: p.style, bpm: p.bpm, bars: Math.min(2, p.bars), fill: true,
        tags: [p.style, "fill", p.drummer ?? ""], credit: credit(p), drummer: p.drummer, notes: pack(p, Math.min(2, p.bars), 1) });
    } else if (p.loop && !seenLoop.has(p.loop.key)) {
      seenLoop.add(p.loop.key);
      if (made(p.loop.key.split("/").map((b) => b.split("|")))) { ruleMade++; continue; }
      out.push({ name: `lean-${p.style}-${nth(p.style)}`, source: "lean", kind: "drums", style: p.style, bpm: p.bpm, bars: p.loop.bars,
        tags: [p.style, "loop", p.drummer ?? ""], credit: credit(p), drummer: p.drummer, notes: pack(p, p.loop.bars, p.loop.at) });
    }
  }
  writeFileSync(LEAN(), JSON.stringify(out));
  const loops = out.filter((x) => !x.fill).length, fills = out.length - loops;
  return `lean: ${loops} loops no rule makes (${ruleMade} rule-made left to the algorithms) and ${fills} distinct fills, from ${takes.length} takes; ${Math.round(readFileSync(LEAN()).length / 1e5) / 10} MB`;
}

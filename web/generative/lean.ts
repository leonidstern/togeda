// The lean source (Leo 2026-11-28, "keep lean source as we done here"): the drummers' sets distilled.
// Every distinct loop (a take's main repeating bar or two) and every distinct fill. Each keeps its notes
// inside (real timing and velocity, from the first take that plays it), so lean stays useful after the
// full sets are cleaned. Built from whichever sets are here; a few MB.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { barPrints, DATA_DIR, EGMD_CREDIT, GMD_CREDIT, grooveNotes, groovePatterns } from "./groove";
import type { Pattern } from "./common";

const LEAN = () => join(DATA_DIR, "lean.json");
export const leanPatterns = (): Pattern[] => (existsSync(LEAN()) ? (JSON.parse(readFileSync(LEAN(), "utf8")) as Pattern[]) : []);

export function buildLean(): string {
  const takes = groovePatterns();
  if (!takes.length) throw new Error("lean is made from the drummers' sets: togeda patterns fill groove-midi (and e-gmd) first");
  const out: Pattern[] = [], seenLoop = new Set<string>(), seenFill = new Set<string>();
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
      out.push({ name: `lean-${p.style}-${nth(p.style)}`, source: "lean", kind: "drums", style: p.style, bpm: p.bpm, bars: p.loop.bars,
        tags: [p.style, "loop", p.drummer ?? ""], credit: credit(p), drummer: p.drummer, notes: pack(p, p.loop.bars, p.loop.at) });
    }
  }
  writeFileSync(LEAN(), JSON.stringify(out));
  const loops = out.filter((x) => !x.fill).length, fills = out.length - loops;
  return `lean: ${loops} distinct loops and ${fills} distinct fills, from ${takes.length} takes; ${Math.round(readFileSync(LEAN()).length / 1e5) / 10} MB`;
}

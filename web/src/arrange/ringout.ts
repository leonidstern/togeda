// Where printed plug-ins fall silent after the end (an export's Tail
// "Until Silent", Commit Track). No imports, so scripts/ringout-test.mjs
// runs it in Node.

import type { PrintSet } from "./prints";

/** Below this (-80 dBFS) a print has rung out. */
export const SILENT = 1e-4;

/** Frames after `end` until every print in the set has fallen silent (at most the tail printed). */
export function ringOut(set: PrintSet, end: number): number {
  const from = end - set.at, f = set.frames;
  let last = from - 1;
  for (const p of set.prints.values())
    for (let i = f - 1; i > last; i--) if (Math.abs(p[i]) >= SILENT || Math.abs(p[f + i]) >= SILENT) { last = i; break; }
  return Math.max(0, last + 1 - from);
}

// A version counter React re-renders on: the shell bumps it when what the
// panels show has changed (model edits, presence, local state).

import { useSyncExternalStore } from "react";

export type Signal = { bump(): void; subscribe(f: () => void): () => void; get(): number };

export function signal(): Signal {
  let v = 0;
  const subs = new Set<() => void>();
  return {
    bump() { v++; subs.forEach((f) => f()); },
    subscribe(f) { subs.add(f); return () => subs.delete(f); },
    get: () => v,
  };
}

/**
 * The panels' signal. bump() is for this person's own changes; shared() for
 * changes that came through the project doc or other people's presence, which
 * a view that reads only part of the doc can skip (useShared).
 */
export type PanelSignal = Signal & { shared(): void; local(): number };
export function panelSignal(): PanelSignal {
  const s = signal();
  let shared = 0;
  return { ...s, shared() { shared++; s.bump(); }, local: () => s.get() - shared };
}
/** Re-renders on my own changes, and on shared ones only when `part()` (a stamp of what the view reads) changed. */
export function useShared(s: PanelSignal, part: () => string): string {
  return useSyncExternalStore(s.subscribe, () => `${s.local()}|${part()}`);
}

export function useSignal(s: Signal): number {
  return useSyncExternalStore(s.subscribe, s.get);
}

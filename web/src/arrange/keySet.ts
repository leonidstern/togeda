// Which key set the keyboard follows: Pro Tools (the default), Live or Logic
// (Cubase, Studio One and REAPER were removed 2026-11-29; a saved one reads as Pro Tools).
// Saved to the account (user_metadata.togedaKeys) so it follows the user to
// another browser, and in this browser for the first paint and when signed out.

import { appState } from "../appState";

export const KEY_SETS = ["pt", "live", "logic"] as const;
export type KeySet = (typeof KEY_SETS)[number];
const STORE = "togeda.keys";
const valid = (v: unknown): v is KeySet => (KEY_SETS as readonly unknown[]).includes(v);

/** Add Comment: C, or Shift+C in the Logic set, where C is Cycle (Leo 2026-10-28). */
export const commentKey = (set: KeySet) => (set === "logic" ? "Shift+C" : "C");

/** This browser's last choice, known before the account answers. */
export function localKeySet(): KeySet {
  try { const v = appState.getItem(STORE); if (valid(v)) return v; } catch { /* private window */ }
  return "pt";
}


// Which key set the keyboard follows: Pro Tools (the default), Live or Logic.
// Saved to the account (user_metadata.togedaKeys) so it follows the user to
// another browser, and in this browser for the first paint and when signed out.

import { devUser, supabase } from "../account";

export type KeySet = "pt" | "live" | "logic";
const STORE = "togeda.keys";
const valid = (v: unknown): v is KeySet => v === "pt" || v === "live" || v === "logic";

/** Add Comment: C, or Shift+C in the Logic set, where C is Cycle (Leo 2026-10-28). */
export const commentKey = (set: KeySet) => (set === "logic" ? "Shift+C" : "C");

/** This browser's last choice, known before the account answers. */
export function localKeySet(): KeySet {
  try { const v = localStorage.getItem(STORE); if (valid(v)) return v; } catch { /* private window */ }
  return "pt";
}

/** The account's choice, or null when it has none (or no account). */
export async function accountKeySet(): Promise<KeySet | null> {
  const sb = devUser() ? null : supabase();
  if (!sb) return null;
  const { data } = await sb.auth.getUser();
  const v = (data.user?.user_metadata as { togedaKeys?: string } | undefined)?.togedaKeys;
  return valid(v) ? v : null;
}

export function saveKeySet(set: KeySet) {
  try { localStorage.setItem(STORE, set); } catch { /* private window */ }
  const sb = devUser() ? null : supabase();
  if (sb) void sb.auth.updateUser({ data: { togedaKeys: set } });
}

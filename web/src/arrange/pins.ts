// Pinned projects (Pin to Top in the browser panel's Projects, Leo 2026-10-29):
// per person, kept with the account like the key set (keySet.ts), and in this
// browser for the first paint. Never shared.

import { devUser, supabase } from "../account";
import { appState } from "../appState";

const STORE = "togeda.pins";

export function localPins(): string[] {
  try { const v = JSON.parse(appState.getItem(STORE) ?? "[]"); return Array.isArray(v) ? v.filter((x) => typeof x === "string") : []; } catch { return []; }
}

/** The account's pins, or null when it has none (or no account). */
export async function accountPins(): Promise<string[] | null> {
  const sb = devUser() ? null : supabase();
  if (!sb) return null;
  const { data } = await sb.auth.getUser();
  const v = (data.user?.user_metadata as { togedaPins?: unknown } | undefined)?.togedaPins;
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : null;
}

export function savePins(pins: string[]) {
  try { appState.setItem(STORE, JSON.stringify(pins)); } catch { /* private window */ }
  const sb = devUser() ? null : supabase();
  if (sb) void sb.auth.updateUser({ data: { togedaPins: pins } });
}

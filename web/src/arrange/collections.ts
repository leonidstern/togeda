// Plug-in collections, as Live's (Leo 2026-10-28: "ok maybe just add favs",
// then "maybe like live, 5 tag colored folders"): five colored collections,
// the first called Favorites, each one renamable. A plug-in goes in any of
// them from its right-click menu or with keys 1-5 (0 takes it out of all), in
// the Add Plug-in menu and the browser's Plug-ins section; the browser lists
// each collection under the sections.
// A plug-in is known by its maker and name, so it stays in a collection in
// every format (AU, VST3, CLAP) and through rescans and updates. Saved to the
// account (user_metadata.togedaCollections) so they follow the user to
// another computer, and in this browser for the first paint and when signed
// out, as the key set is (keySet.ts).

import { useSyncExternalStore } from "react";
import { devUser, supabase } from "../account";
import { appState } from "../appState";

const STORE = "togeda.collections";
/** The account keeps them in its sign-in token: plenty for collections, small enough not to weigh on every request. */
export const MAX_MEMBERS = 100;
export const COLLECTIONS = [
  { color: "var(--color-danger)", name: "Favorites" },
  { color: "var(--color-track-0)", name: "Orange" },
  { color: "var(--color-warning)", name: "Yellow" },
  { color: "var(--color-level)", name: "Green" },
  { color: "var(--color-accent)", name: "Blue" },
] as const;

type Named = { vendor: string; name: string };
/** n: names the user gave (empty: the default); m: plug-in key -> bit per collection. */
type Saved = { n: string[]; m: Record<string, number> };

/** One key for a plug-in in every format: maker and name, case and spacing aside. */
export const pluginKey = (p: Named) => `${p.vendor.trim().toLowerCase()}\t${p.name.trim().toLowerCase()}`;

const ALL = (1 << COLLECTIONS.length) - 1;
function clean(v: unknown): Saved | null {
  if (!v || typeof v !== "object") return null;
  const o = v as { n?: unknown; m?: unknown };
  const n = COLLECTIONS.map((_, i) => (Array.isArray(o.n) && typeof o.n[i] === "string" ? (o.n[i] as string).trim().slice(0, 24) : ""));
  const m: Record<string, number> = {};
  if (o.m && typeof o.m === "object") {
    for (const [k, bits] of Object.entries(o.m as Record<string, unknown>)) {
      if (Object.keys(m).length >= MAX_MEMBERS) break;
      if (k.includes("\t") && k.length < 300 && typeof bits === "number" && bits & ALL) m[k] = bits & ALL;
    }
  }
  return { n, m };
}

let saved: Saved = (() => {
  try { return clean(JSON.parse(appState.getItem(STORE) ?? "null")) ?? clean({})!; } catch { return clean({})!; }
})();
const listeners = new Set<() => void>();

function apply(next: Saved, toAccount: boolean) {
  saved = next;
  try { appState.setItem(STORE, JSON.stringify(next)); } catch { /* private window */ }
  if (toAccount) {
    const sb = devUser() ? null : supabase();
    if (sb) void sb.auth.updateUser({ data: { togedaCollections: next } });
  }
  for (const l of listeners) l();
}

/** The collections' names, the user's or the default. */
export const collectionName = (i: number) => saved.n[i] || COLLECTIONS[i].name;
/** Which collections a plug-in is in, as indexes. */
export const collectionsOf = (p: Named): number[] => {
  const bits = saved.m[pluginKey(p)] ?? 0;
  return COLLECTIONS.flatMap((_, i) => (bits & (1 << i) ? [i] : []));
};
export const inCollection = (p: Named, i: number) => !!((saved.m[pluginKey(p)] ?? 0) & (1 << i));
export const memberCount = (i: number) => Object.values(saved.m).filter((b) => b & (1 << i)).length;

/** Puts a plug-in in collection i or takes it out; null takes it out of all. False when the collections are full. */
export function toggleCollection(p: Named, i: number | null): boolean {
  const k = pluginKey(p), m = { ...saved.m };
  const bits = i === null ? 0 : (m[k] ?? 0) ^ (1 << i);
  if (!(k in m) && bits && Object.keys(m).length >= MAX_MEMBERS) return false;
  if (bits) m[k] = bits; else delete m[k];
  apply({ ...saved, m }, true);
  return true;
}

export function renameCollection(i: number, name: string) {
  const n = [...saved.n];
  n[i] = name.trim() === COLLECTIONS[i].name ? "" : name.trim().slice(0, 24);
  apply({ ...saved, n }, true);
}

/** Re-renders when a collection changes. */
export function useCollections() {
  useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => saved);
}

/** The account's collections win; a browser with some and an account without gives the account this browser's. */
export async function loadAccountCollections() {
  const sb = devUser() ? null : supabase();
  if (!sb) return;
  const { data } = await sb.auth.getUser();
  if (!data.user) return;
  const theirs = clean((data.user.user_metadata as { togedaCollections?: unknown } | undefined)?.togedaCollections);
  if (theirs) { if (JSON.stringify(theirs) !== JSON.stringify(saved)) apply(theirs, false); }
  else if (Object.keys(saved.m).length || saved.n.some(Boolean)) apply(saved, true);
}

// Links for taste profiles (Leo 2026-11-28: on request only; "remove ytdlp"): a link is only ever played, never
// downloaded, by togeda-listen's hidden muted players (the site's own page player, whole tracks, 1x). What's kept
// is the measurements: each track once ever (by its address, in ~/.togeda/taste/links/links.json) and at most 50
// tracks a day per site.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { Measures, Shape, Song } from "./taste";

const DIR = () => process.env.TOGEDA_TASTE_DIR ?? join(homedir(), ".togeda", "taste");
// In a folder of its own: a profile named "Links" would be links.json too (Mac file names ignore case).
const FILE = () => join(DIR(), "links", "links.json");
export type LinkStore = {
  /** Measurements by a track's address: a track is played once ever. */
  songs: Record<string, { title: string; url: string; measures: Measures; shape?: Shape; vibe?: Song["vibe"]; at: string; via: string }>;
  /** Per site: today's count. */
  sites: Record<string, { day: string; count: number }>;
};
export const loadLinks = (): LinkStore => { try { return JSON.parse(readFileSync(FILE(), "utf8")) as LinkStore; } catch { return { songs: {}, sites: {} }; } };
export const saveLinks = (s: LinkStore) => { mkdirSync(join(DIR(), "links"), { recursive: true }); writeFileSync(FILE(), JSON.stringify(s, null, 1)); };
const today = () => new Date().toISOString().slice(0, 10);
/** A site over today's cap says so (when it continues); else null. */
export function siteGate(store: LinkStore, site: string, cap: number): string | null {
  const s = (store.sites[site] ??= { day: today(), count: 0 });
  if (s.day !== today()) s.day = today(), s.count = 0;
  if (s.count >= cap) return `${cap} tracks from ${site} today (the day's cap; --limit changes it): it continues tomorrow`;
  return null;
}

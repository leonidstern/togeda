// Albums from where you share (Leo 2026-11-09, album sharing A1 and A2).
//
// A2: Send Mix… in an album's window opens that project's Send for Review
// for the album (no reviewers of its own: the album's hear it), and once the
// mix is sent, ‹ Back to <album> opens the album's window again. What's
// pending lives in this tab's sessionStorage, so it survives the page loading
// the other project when it can't switch in place.

import { signal } from "./ui/store";

export type AlbumMix = { album: string; name: string; project: string };

const KEY = "togeda.albumMix";
export const albumMixChanged = signal();

export function albumMix(): AlbumMix | null {
  try {
    const v = JSON.parse(sessionStorage.getItem(KEY) ?? "null") as Partial<AlbumMix> | null;
    return v && typeof v.album === "string" && typeof v.name === "string" && typeof v.project === "string" ? { album: v.album, name: v.name, project: v.project } : null;
  } catch { return null; }
}

export function setAlbumMix(m: AlbumMix | null): void {
  try { if (m) sessionStorage.setItem(KEY, JSON.stringify(m)); else sessionStorage.removeItem(KEY); } catch { /* this tab only */ }
  albumMixChanged.bump();
}

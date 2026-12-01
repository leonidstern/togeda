// What the page keeps between launches: the projects on this computer, the
// sign-in session and each person's settings (lane heights, key set, panels).
//
// In the Togeda window on a Mac the app keeps them (bridge/src/core/AppState.h;
// Leo 2026-12-01, "removing webview"), so the native editor reads and writes
// the same projects and the same sign-in, and nothing is lost when the web
// view goes. The app hands the page all of it before any script runs
// (`window.togedaAppState`, Studio.mm), takes each change (appStateSet), and
// tells the other tabs. The first time, the page copies what it had in
// localStorage over (`MOVED`). Everywhere else, and in an older app, this is
// plain localStorage.
//
// Writes go to localStorage too while the web view exists: an older web build
// opened by the same app still finds them, and a value the app refuses (too
// big) still works here. Reads take the app's value, else localStorage's (a
// test that seeds localStorage before the page loads).

import { inApp, moveToAppState, onAppEvent, tellAppState } from "./app";

/** Set once the page's localStorage was copied to the app. */
const MOVED = "togeda.storageMoved";
/** Kept in the page only: the app writes the window's pairing there itself before each load (Studio.mm). */
const PAGE_ONLY = new Set(["daw.bridge"]);

const given = (globalThis as { togedaAppState?: unknown }).togedaAppState;
const app: Map<string, string> | null = inApp && given && typeof given === "object"
  ? new Map(Object.entries(given as Record<string, unknown>).filter((e): e is [string, string] => typeof e[1] === "string"))
  : null;

function local(): Storage | null {
  try { return typeof localStorage === "undefined" ? null : localStorage; } catch { return null; }
}

/** The app keeps these (the Togeda window on a Mac with an app that does). */
export const appKeeps = app !== null;

if (app) {
  onAppEvent((e) => {
    if (e.t !== "appState") return;
    if (e.value === null) app.delete(e.key);
    else app.set(e.key, e.value);
  });
  if (!app.has(MOVED)) {
    // First launch with an app that keeps them: everything the web view had goes over once.
    const ls = local();
    const values: Record<string, string> = {};
    try {
      for (let i = 0; ls && i < ls.length; i++) {
        const k = ls.key(i);
        if (k === null || PAGE_ONLY.has(k)) continue;
        const v = ls.getItem(k);
        if (v !== null && !app.has(k)) values[k] = v;
      }
    } catch { /* storage blocked: nothing to copy */ }
    values[MOVED] = String(Date.now());
    for (const [k, v] of Object.entries(values)) app.set(k, v);
    moveToAppState(values);
  }
}

export const appState = {
  getItem(key: string): string | null {
    if (app && !PAGE_ONLY.has(key)) {
      const v = app.get(key);
      if (v !== undefined) return v;
    }
    return local()?.getItem(key) ?? null;
  },
  setItem(key: string, value: string): void {
    if (!app || PAGE_ONLY.has(key)) return void local()?.setItem(key, value); // throws when full, as before: callers catch it
    if (app.get(key) !== value) {
      app.set(key, value);
      tellAppState(key, value);
    }
    try { local()?.setItem(key, value); } catch { /* full or blocked: the app has it */ }
  },
  removeItem(key: string): void {
    if (app && !PAGE_ONLY.has(key) && app.has(key)) {
      app.delete(key);
      tellAppState(key, null);
    }
    try { local()?.removeItem(key); } catch { /* blocked */ }
  },
};

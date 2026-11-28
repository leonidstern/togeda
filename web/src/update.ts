// New versions of Togeda (Leo 2026-10-27): when a deploy lands, open pages
// show a bar with Reload (arrange/ui/UpdateBar.tsx). Never a reload on its
// own, as that could cut off playback, an export or a typed name.
//
// - A newer build: /version.json (vite.config.ts) is checked every 5 minutes,
//   when the tab comes back and when the network does. Its build id differs
//   from this page's togeda-build meta: "new".
// - A page the services no longer work with: version.json's protocol differs,
//   the relay closes with 4426, the api answers 426, or a lazy file of this
//   build is gone. "reload".
//
// Reloading first writes every edit to IndexedDB (onBeforeReload), so nothing
// typed is lost: unsent edits go out after the reload, and the project opens
// where it was (saveView in arrange/main.tsx).
//
// In the Togeda window (./app.ts) the page comes with Togeda Bridge, so a new
// version is a Bridge update: Bridge downloads it quietly and says so, and the
// bar's Restart writes every edit to disk, then Bridge installs it and opens
// again. A page the services turned away waits for that update the same way.

import { signal } from "./ui/store";
import { PROTOCOL } from "./protocol";
import { inApp, installUpdate, onAppClose, onAppEvent, pendingUpdate } from "./app";

const BUILD = document.querySelector<HTMLMetaElement>('meta[name="togeda-build"]')?.content ?? "dev";
const CHECK_MS = 5 * 60_000;

export type UpdateState = "new" | "reload" | null;
let state: UpdateState = null;
let latest = "";
export const updates = signal();

/** What the bar shows: a newer build, a page that must reload, or nothing. */
export function updateState(): UpdateState {
  return state;
}

/** The services turned this page away (or its files are gone): only a reload helps. */
export function needReload(): void {
  if (state === "reload") return;
  state = "reload";
  updates.bump();
}

let checking = false;
let lastCheck = 0;
async function check() {
  if (checking || state === "reload" || Date.now() - lastCheck < 30_000) return;
  checking = true;
  lastCheck = Date.now();
  try {
    const res = await fetch("/version.json", { cache: "no-store" });
    if (!res.ok) return;
    const v = await res.json() as { build?: unknown; protocol?: unknown };
    if (typeof v.protocol === "number" && v.protocol !== PROTOCOL) needReload();
    else if (typeof v.build === "string" && v.build !== BUILD && v.build !== latest) {
      latest = v.build;
      state = "new";
      updates.bump();
    }
  } catch { /* offline or mid-deploy: the next check tries again */ } finally { checking = false; }
}

/** Starts the checks; a dev server has no builds to compare. */
export function watchForUpdates(): void {
  addEventListener("vite:preloadError", () => needReload());
  if (inApp) {
    const ready = () => { if (state !== "reload") { state = "new"; updates.bump(); } };
    onAppEvent((e) => { if (e.t === "updateReady") ready(); });
    void pendingUpdate().then((v) => { if (v) ready(); }).catch(() => {});
    onAppClose(flushEdits);
    return;
  }
  if (BUILD === "dev") return;
  setInterval(() => void check(), CHECK_MS);
  addEventListener("focus", () => void check());
  addEventListener("online", () => void check());
  document.addEventListener("visibilitychange", () => { if (!document.hidden) void check(); });
}

const holds = new Map<symbol, string>();
const flushes: (() => Promise<void>)[] = [];

/** Something a reload would stop, such as "An export"; Reload asks first. Returns the release. */
export function holdReload(what: string): () => void {
  const k = Symbol(what);
  holds.set(k, what);
  return () => { holds.delete(k); };
}

/** Run before reloading, e.g. writing pending edits to disk. */
export function onBeforeReload(f: () => Promise<void>): void {
  flushes.push(f);
}

/** What a reload would stop now (holdReload). */
export function reloadWouldStop(): string[] {
  return [...new Set(holds.values())];
}

async function flushEdits(): Promise<void> {
  // Every flush runs to its end; if one failed, the reload stops so the unwritten edits stay on this page.
  const done = await Promise.allSettled(flushes.map((f) => f()));
  const bad = done.find((r): r is PromiseRejectedResult => r.status === "rejected");
  if (bad) { console.warn("before reload:", bad.reason); throw bad.reason; }
}

/** Writes pending edits to disk, then reloads (in the Togeda window: Bridge restarts with its update). */
export async function reload(): Promise<void> {
  await flushEdits();
  if (inApp) installUpdate();
  else location.reload();
}

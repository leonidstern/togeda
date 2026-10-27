// New versions of Togeda (Leo 2026-10-27): when a deploy lands, open pages
// show a bar with Reload (arrange/ui/UpdateBar.tsx). Never a reload on its
// own, as that could cut off playback, an export or a typed name.
//
// - A newer build: /version.json (vite.config.ts) is checked every 5 minutes,
//   when the tab comes back and when the network does. Its build id differs
//   from this page's togeda-build meta: "new", the bar can be put off.
// - A page the services no longer work with: version.json's protocol differs,
//   the relay closes with 4426, the api answers 426, or a lazy file of this
//   build is gone. "reload", the bar stays.
//
// Reloading first writes every edit to IndexedDB (onBeforeReload), so nothing
// typed is lost: unsent edits go out after the reload, and the project opens
// where it was (saveView in arrange/main.tsx).

import { signal } from "./ui/store";
import { PROTOCOL } from "./protocol";

const BUILD = document.querySelector<HTMLMetaElement>('meta[name="togeda-build"]')?.content ?? "dev";
const CHECK_MS = 5 * 60_000;

export type UpdateState = "new" | "reload" | null;
let state: UpdateState = null;
let latest = "";
let putOff = "";
export const updates = signal();

/** What the bar shows: a newer build, a page that must reload, or nothing. */
export function updateState(): UpdateState {
  return state === "new" && putOff === latest ? null : state;
}

/** The services turned this page away (or its files are gone): only a reload helps. */
export function needReload(): void {
  if (state === "reload") return;
  state = "reload";
  updates.bump();
}

/** Later: hides the bar until a build newer than this one. */
export function putOffUpdate(): void {
  putOff = latest;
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

/** Writes pending edits to disk, then reloads. */
export async function reload(): Promise<void> {
  await Promise.all(flushes.map((f) => f().catch((e) => console.warn("before reload:", e))));
  location.reload();
}

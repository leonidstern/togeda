// Togeda in its own window inside Togeda Bridge (Leo 2026-11-08: the offline
// main DAW is a window in Bridge on Apple's web view, not Electron). Bridge
// serves this build from http://127.0.0.1:47801 (bridge/src/core/AppServer.h)
// and talks to the page through a WebKit message handler; the page answers
// through window.togedaApp. Everywhere else (studio.togeda.app, dev) inApp is
// false and nothing here does anything.

type Native = { postMessage(msg: unknown): void };
type Reply = { id: number; error?: string } & Record<string, unknown>;
type AppEvent = { t: "updateReady"; version: string };

const native = (globalThis as { webkit?: { messageHandlers?: { togeda?: Native } } }).webkit?.messageHandlers?.togeda;

/** This page runs in the Togeda window of Togeda Bridge. */
export const inApp = native !== undefined;

/** Where people open shared projects and review links: never the window's own local address. */
// Node (the dawproject and other script tests import this through bridge/name.ts) has no location.
export const WEB_ORIGIN = inApp || typeof location === "undefined" ? "https://studio.togeda.app" : location.origin;

let nextId = 1;
const waiting = new Map<number, (r: Reply) => void>();
const listeners: ((e: AppEvent) => void)[] = [];
const flushes: (() => Promise<void>)[] = [];

// Bridge calls these with evaluateJavaScript (bridge/src/mac/Studio.mm).
if (inApp) {
  (globalThis as { togedaApp?: unknown }).togedaApp = {
    reply(r: Reply) { waiting.get(r.id)?.(r); waiting.delete(r.id); },
    event(e: AppEvent) { for (const f of listeners) f(e); },
    /** Before the window closes or Bridge quits: every edit on disk. */
    async flush() { await Promise.all(flushes.map((f) => f().catch(() => {}))); },
  };
}

/** Asks Bridge for something and waits for its answer. */
function ask(msg: Record<string, unknown>): Promise<Reply> {
  if (!native) return Promise.reject(new Error("Not in the Togeda window"));
  const id = nextId++;
  return new Promise((ok) => { waiting.set(id, ok); native.postMessage({ ...msg, id }); });
}

/** Tells Bridge something; no answer. */
function tell(msg: Record<string, unknown>): void {
  native?.postMessage(msg);
}

export function onAppEvent(f: (e: AppEvent) => void): void {
  listeners.push(f);
}

/** Runs before the window closes (edits to disk). */
export function onAppClose(f: () => Promise<void>): void {
  flushes.push(f);
}

/**
 * Google sign-in for the window: Google refuses sign-in inside app web views,
 * so Bridge opens Apple's sign-in sheet (ASWebAuthenticationSession, with
 * Safari's Google sign-in) on `url` and hands back the togeda://auth address
 * it ends on. Null when the person closed the sheet.
 */
export async function signInSheet(url: string): Promise<string | null> {
  const r = await ask({ t: "signIn", url });
  if (r.error === "canceled") return null;
  if (r.error) throw new Error(r.error);
  return typeof r.url === "string" ? r.url : null;
}

/** Opens a web address in the person's browser (guide, links to other sites). */
export function openOutside(url: string): void {
  tell({ t: "open", url });
}

/** Bridge installs the downloaded update and opens again (the update bar's Restart). */
export function installUpdate(): void {
  tell({ t: "installUpdate" });
}

/** Bridge looks for a newer version now (Sparkle's own window says what it finds). */
export function checkForUpdates(): void {
  tell({ t: "checkUpdates" });
}

/** An update Bridge already downloaded before this page opened. */
export async function pendingUpdate(): Promise<string | null> {
  if (!inApp) return null;
  const r = await ask({ t: "hello" });
  return typeof r.update === "string" && r.update ? r.update : null;
}

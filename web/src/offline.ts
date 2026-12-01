// Keeping the app and its audio on this computer (product-ux offline notes):
// a service worker serves the app and engine from a local cache, and the
// browser is asked not to evict stored audio (OPFS) and project logs (IndexedDB).

import { inApp } from "./app";
import { appState } from "./appState";

/** Registers /sw.js in production builds (vite.config.ts writes it). */
export function registerServiceWorker(): void {
  // The Togeda window's page comes from Togeda Bridge on this computer: nothing to keep.
  if (!import.meta.env.PROD || !("serviceWorker" in navigator) || inApp) return;
  navigator.serviceWorker.register("/sw.js").catch((e) => console.warn("service worker:", e));
}

/**
 * registerServiceWorker once the page has loaded and is idle: the project page's own loading (the doc, the
 * WebAssembly, the first audio) goes first, then the worker fetches what it keeps.
 */
export function registerServiceWorkerLater(): void {
  const go = () => { if (typeof requestIdleCallback === "function") requestIdleCallback(registerServiceWorker, { timeout: 10_000 }); else setTimeout(registerServiceWorker, 3000); };
  if (document.readyState === "complete") go(); else addEventListener("load", go, { once: true });
}

const PERSIST_KEY = "daw.persistAsked";
const WEEK = 7 * 24 * 3600 * 1000;

/**
 * Asks the browser to keep this site's storage (Safari otherwise clears it after
 * 7 days without a visit; Chrome when the disk runs low). Chrome and Safari
 * answer silently; Firefox asks the person, so it's asked at most once a week.
 */
export async function keepStorage(): Promise<void> {
  try {
    if (!navigator.storage?.persist || (await navigator.storage.persisted())) return;
    const last = Number(appState.getItem(PERSIST_KEY)) || 0;
    if (Date.now() - last < WEEK) return;
    appState.setItem(PERSIST_KEY, String(Date.now()));
    await navigator.storage.persist();
  } catch { /* private window or storage blocked: nothing to keep */ }
}

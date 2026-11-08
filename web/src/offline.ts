// Keeping the app and its audio on this computer (product-ux offline notes):
// a service worker serves the app and engine from a local cache, and the
// browser is asked not to evict stored audio (OPFS) and project logs (IndexedDB).

import { inApp } from "./app";

/** Registers /sw.js in production builds (vite.config.ts writes it). */
export function registerServiceWorker(): void {
  // The Togeda window's page comes from Togeda Bridge on this computer: nothing to keep.
  if (!import.meta.env.PROD || !("serviceWorker" in navigator) || inApp) return;
  navigator.serviceWorker.register("/sw.js").catch((e) => console.warn("service worker:", e));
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
    const last = Number(localStorage.getItem(PERSIST_KEY)) || 0;
    if (Date.now() - last < WEEK) return;
    localStorage.setItem(PERSIST_KEY, String(Date.now()));
    await navigator.storage.persist();
  } catch { /* private window or storage blocked: nothing to keep */ }
}

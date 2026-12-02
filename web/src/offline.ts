// Keeping the app and its audio on this computer (product-ux offline notes):
// a service worker serves the pages from a local cache.

/** Registers /sw.js in production builds (vite.config.ts writes it). */
export function registerServiceWorker(): void {
  if (!import.meta.env.PROD || !("serviceWorker" in navigator)) return;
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


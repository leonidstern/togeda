// A service worker that only removes itself. Togeda's pages used to be kept for offline use by a worker here (the
// web editor needed it); browsers that still have that worker pick this file up at their next update check, and
// this one deletes the old `daw-*` caches and unregisters. Nothing registers a worker any more, so once it has run
// there is none, and every page and file comes from the network.

self.addEventListener("install", () => { void self.skipWaiting(); });

self.addEventListener("activate", (event) => {
  event.waitUntil((async () => {
    try {
      const keys = (await caches.keys()).filter((k) => k.startsWith("daw-"));
      await Promise.allSettled(keys.map((k) => caches.delete(k)));
    } finally {
      await self.registration.unregister();
    }
  })());
});

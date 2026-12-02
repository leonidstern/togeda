// A service worker that only removes itself. Togeda's pages used to be kept for offline use by a worker here (the
// web editor needed it); browsers that still have that worker pick this file up at their next update check, and
// this one deletes the old `daw-*` caches and unregisters. Nothing registers a worker any more, so once it has run
// there is none, and every page and file comes from the network.

self.addEventListener("install", () => { void self.skipWaiting(); });

self.addEventListener("activate", (event) => {
  event.waitUntil((async () => {
    for (const key of await caches.keys()) if (key.startsWith("daw-")) await caches.delete(key);
    await self.registration.unregister();
  })());
});

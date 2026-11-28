// Service worker: opens the app without refetching it, and offline.
// vite.config.ts fills in VERSION and FILES at build time and writes this
// file to dist/sw.js.
//
// Everything a page loads has a unique URL per build (hashed /assets/*, the
// engine under /engine/<hash>/), so those are served from the cache and
// never revalidated. Pages (HTML) go to the network first, so a deploy shows
// up on the next open, and come from the cache when offline. Cached
// responses keep their COOP/COEP headers, so pages stay cross-origin
// isolated (the engine needs SharedArrayBuffer).

const VERSION = "__VERSION__";
const FILES = __FILES__;
const CACHE = `daw-${VERSION}`;

// The page file each clean URL is served from (public/_redirects).
// Keep in step with PAGES in vite.config.ts and public/_redirects: /p/<id> is the arranger, /r/<token> and /a/<album>/<code> the review page.
const PAGES = { "/": "/index.html", "/arrange": "/arrange.html", "/check": "/check.html", "/sync": "/sync.html", "/media": "/media.html", "/review": "/review.html", "/connect": "/connect.html", "/waitlist": "/waitlist.html" };
const pageFor = (path) => (path.startsWith("/p/") ? "/arrange.html" : path.startsWith("/r/") || path.startsWith("/a/") ? "/review.html" : PAGES[path] ?? (path.endsWith(".html") ? path : null));

self.addEventListener("install", (event) => {
  event.waitUntil((async () => {
    const cache = await caches.open(CACHE);
    // Everything but the fonts is needed to reload offline: if one fails, the install fails, the old worker and
    // its cache stay, and the browser tries again at the next update check. Fonts are best effort.
    try {
      await Promise.all(FILES.map((f) => cache.add(f).catch((e) => { if (!f.startsWith("/fonts/")) throw e; })));
    } catch (e) {
      await caches.delete(CACHE);
      throw e;
    }
    await self.skipWaiting();
  })());
});

self.addEventListener("activate", (event) => {
  event.waitUntil((async () => {
    for (const key of await caches.keys()) if (key.startsWith("daw-") && key !== CACHE) await caches.delete(key);
    await self.clients.claim();
  })());
});

const keep = (res) => res.ok && res.type === "basic" && !res.redirected;

self.addEventListener("fetch", (event) => {
  const req = event.request;
  const url = new URL(req.url);
  if (req.method !== "GET" || url.origin !== location.origin) return;

  if (req.mode === "navigate") {
    const page = pageFor(url.pathname);
    if (!page) return;
    event.respondWith((async () => {
      try {
        const res = await fetch(req);
        if (keep(res)) {
          const copy = res.clone();
          event.waitUntil(caches.open(CACHE).then((c) => c.put(page, copy)));
        }
        return res;
      } catch (e) {
        const hit = await caches.match(page);
        if (hit) return hit;
        throw e;
      }
    })());
    return;
  }

  if (url.pathname.startsWith("/assets/") || url.pathname.startsWith("/fonts/") || /^\/engine\/[0-9a-f]+\//.test(url.pathname)) {
    event.respondWith((async () => {
      const hit = await caches.match(req);
      if (hit) return hit;
      const res = await fetch(req);
      if (keep(res)) {
        const copy = res.clone();
        event.waitUntil(caches.open(CACHE).then((c) => c.put(req, copy)));
      }
      return res;
    })());
  }
});

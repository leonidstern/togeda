import { defineConfig, type Connect, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// The engine needs SharedArrayBuffer, so every response must be
// cross-origin isolated (CD-93). Production gets the same headers
// from public/_headers on Cloudflare Pages.
const isolation = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
};

// Pages are linked without ".html", and a project is /p/<id>: Cloudflare
// Pages serves them that way (public/_redirects); the dev and preview
// servers map the same paths to the files.
const PAGES = ["check", "sync", "media", "arrange", "connect"];
const cleanUrls: Connect.NextHandleFunction = (req, _res, next) => {
  const [path, query] = (req.url ?? "").split("?", 2);
  const page = path.startsWith("/p/") ? "arrange" : PAGES.includes(path.slice(1)) ? path.slice(1) : null;
  if (page) req.url = `/${page}.html${query === undefined ? "" : `?${query}`}`;
  next();
};
const cleanUrlsPlugin: Plugin = {
  name: "clean-urls",
  configureServer: (server) => { server.middlewares.use(cleanUrls); },
  configurePreviewServer: (server) => { server.middlewares.use(cleanUrls); },
};

export default defineConfig({
  plugins: [react(), tailwindcss(), cleanUrlsPlugin],
  server: { headers: isolation },
  preview: { headers: isolation },
  build: {
    target: "es2022",
    rollupOptions: { input: { main: "index.html", ...Object.fromEntries(PAGES.map((p) => [p, `${p}.html`])) } },
  },
  // loro-crdt loads its own .wasm; keep it out of dependency pre-bundling.
  optimizeDeps: { exclude: ["loro-crdt", "canvaskit-wasm"] },
  // The media worker imports /engine/daw_media.js at run time.
  worker: { format: "es" },
});

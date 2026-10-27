import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// The engine needs SharedArrayBuffer, so every response must be
// cross-origin isolated (CD-93). Production gets the same headers
// from public/_headers on Cloudflare Pages.
const isolation = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
};

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: { headers: isolation },
  preview: { headers: isolation },
  build: {
    target: "es2022",
    rollupOptions: { input: { main: "index.html", check: "check.html", sync: "sync.html", media: "media.html", arrange: "arrange.html" } },
  },
  // loro-crdt loads its own .wasm; keep it out of dependency pre-bundling.
  optimizeDeps: { exclude: ["loro-crdt", "canvaskit-wasm"] },
  // The media worker imports /engine/daw_media.js at run time.
  worker: { format: "es" },
});

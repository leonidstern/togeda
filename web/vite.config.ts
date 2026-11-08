import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { defineConfig, loadEnv, type Connect, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { PROTOCOL } from "./src/protocol";

// The engine needs SharedArrayBuffer, so every response must be
// cross-origin isolated (CD-93). Production gets the same headers
// from public/_headers on Cloudflare Pages.
const isolation = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
};

// Pages are linked without ".html", a project is /p/<id> and a reviewer's link /r/<token>: Cloudflare
// Pages serves them that way (public/_redirects); the dev and preview
// servers map the same paths to the files.
const PAGES = ["check", "sync", "media", "arrange", "connect", "waitlist", "review"];
const cleanUrls: Connect.NextHandleFunction = (req, _res, next) => {
  const [path, query] = (req.url ?? "").split("?", 2);
  const page = path.startsWith("/p/") ? "arrange" : path.startsWith("/r/") || path.startsWith("/a/") ? "review" : PAGES.includes(path.slice(1)) ? path.slice(1) : null;
  if (page) req.url = `/${page}.html${query === undefined ? "" : `?${query}`}`;
  next();
};
const cleanUrlsPlugin: Plugin = {
  name: "clean-urls",
  configureServer: (server) => { server.middlewares.use(cleanUrls); },
  configurePreviewServer: (server) => { server.middlewares.use(cleanUrls); },
};

// A build serves the engine from /engine/<hash of its files>/, so a cached
// page never loads another build's engine, and writes the service worker
// (sw/sw.js) with the list of files to keep for offline use. The same hash
// of that list is the build's id: written into the pages' togeda-build meta
// and into /version.json, which open pages check for a newer deploy
// (src/update.ts). /version.json also names the api, for the Pages
// Functions that fill in a link's preview tags (edge/pages/cards.ts).
const ENGINE_FILES = ["engine", "media", "arrange"].flatMap((n) => [`daw_${n}.js`, `daw_${n}.wasm`]);
const engineDir = new URL("public/engine/", import.meta.url);
function engineHash(): string | null {
  const files = ENGINE_FILES.map((f) => new URL(f, engineDir)).filter((u) => existsSync(u));
  if (files.length === 0) return null;
  const h = createHash("sha256");
  for (const u of files) h.update(readFileSync(u));
  return h.digest("hex").slice(0, 12);
}
const hash = process.argv.includes("build") ? engineHash() : null;
const offlinePlugin: Plugin = {
  name: "offline",
  apply: "build",
  writeBundle(opts, bundle) {
    const out = opts.dir!;
    const files = ["/", "/arrange.html", ...Object.keys(bundle).filter((f) => f.startsWith("assets/")).map((f) => `/${f}`)];
    if (hash) {
      mkdirSync(`${out}/engine/${hash}`, { recursive: true });
      for (const f of ENGINE_FILES) {
        if (!existsSync(new URL(f, engineDir))) continue;
        copyFileSync(new URL(f, engineDir), `${out}/engine/${hash}/${f}`);
        files.push(`/engine/${hash}/${f}`);
      }
    }
    if (existsSync(`${out}/fonts`)) files.push(...readdirSync(`${out}/fonts`).map((f) => `/fonts/${f}`));
    const version = createHash("sha256").update(files.join("\n")).digest("hex").slice(0, 12);
    const sw = readFileSync(new URL("sw/sw.js", import.meta.url), "utf8")
      .replace("__VERSION__", version)
      .replace("__FILES__", JSON.stringify(files));
    writeFileSync(`${out}/sw.js`, sw);
    const api = process.env.VITE_API_URL ?? loadEnv("production", process.cwd(), "VITE_").VITE_API_URL ?? null;
    writeFileSync(`${out}/version.json`, JSON.stringify({ build: version, protocol: PROTOCOL, api }));
    for (const f of readdirSync(out).filter((f) => f.endsWith(".html"))) {
      const html = readFileSync(`${out}/${f}`, "utf8");
      writeFileSync(`${out}/${f}`, html.replace('<meta name="togeda-build" content="dev" />', `<meta name="togeda-build" content="${version}" />`));
    }
  },
};

// The Togeda window in the Mac app (bridge/src/mac/WebUpdate.mm) keeps its
// Togeda up to date from studio.togeda.app: /app-files.json lists every file
// of the build with its size and SHA-256, so the app downloads only what
// changed and checks each file. `time` orders builds (the app's own copy
// against a downloaded one). Written last, once the public files are there.
let appFilesOut = new URL("dist/", import.meta.url).pathname;
const appFilesPlugin: Plugin = {
  name: "app-files",
  apply: "build",
  // Wherever this build writes (`vite build --outDir …` too).
  configResolved(c) { appFilesOut = `${c.build.outDir.startsWith("/") ? c.build.outDir : `${c.root}/${c.build.outDir}`}/`; },
  closeBundle() {
    const out = appFilesOut;
    const files: { p: string; n: number; h: string }[] = [];
    const walk = (dir: string) => {
      for (const name of readdirSync(out + dir)) {
        const rel = dir + name;
        if (statSync(out + rel).isDirectory()) walk(rel + "/");
        else if (rel !== "app-files.json") {
          const data = readFileSync(out + rel);
          files.push({ p: rel, n: data.length, h: createHash("sha256").update(data).digest("hex") });
        }
      }
    };
    walk("");
    const { build } = JSON.parse(readFileSync(out + "version.json", "utf8")) as { build: string };
    writeFileSync(out + "app-files.json", JSON.stringify({ build, time: new Date().toISOString(), protocol: PROTOCOL, files }));
  },
};

export default defineConfig({
  plugins: [react(), tailwindcss(), cleanUrlsPlugin, offlinePlugin, appFilesPlugin],
  define: { __ENGINE__: JSON.stringify(hash ? `/engine/${hash}/` : "/engine/") },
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

import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { defineConfig, type Connect, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { PROTOCOL } from "./src/protocol";

// Pages keep to their own window group (sign-in is a redirect, never a pop-up). They are no longer cross-origin
// isolated: only the Wasm engine needed SharedArrayBuffer, and it is gone (Leo 2026-12-01, "recs").
// Production gets the same header from public/_headers on Cloudflare Pages.
const pageHeaders = {
  "Cross-Origin-Opener-Policy": "same-origin",
};

// Pages are linked without ".html", a project is /p/<id> and a reviewer's link /r/<token>: Cloudflare
// Pages serves them that way (public/_redirects); the dev and preview
// servers map the same paths to the files.
const PAGES = ["check", "sync", "arrange", "connect", "waitlist", "review", "signed-in"];
const cleanUrls: Connect.NextHandleFunction = (req, res, next) => {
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

// A build writes the service worker (sw/sw.js) with the list of files to
// keep for offline use. The same hash of that list is the build's id: written
// into the pages' togeda-build meta and into /version.json, which open pages
// check for a newer deploy (src/update.ts). /version.json also names the api,
// for the Pages Functions that fill in a link's preview tags
// (edge/pages/cards.ts).
let buildEnv: Record<string, string | undefined> = {}; // the env of the mode being built (vite build --mode staging reads .env.staging)
const offlinePlugin: Plugin = {
  name: "offline",
  apply: "build",
  configResolved(c) { buildEnv = c.env as Record<string, string | undefined>; },
  writeBundle(opts, bundle) {
    const out = opts.dir!;
    const files = ["/", "/arrange.html", ...Object.keys(bundle).filter((f) => f.startsWith("assets/")).map((f) => `/${f}`)];
    if (existsSync(`${out}/fonts`)) files.push(...readdirSync(`${out}/fonts`).map((f) => `/fonts/${f}`));
    // The build's id covers the cached files' names and contents, and every page's: a deploy that changes only a
    // page or a font under an unchanged name is a new build. Taken before the id is written into the pages.
    const idHash = createHash("sha256").update(files.join("\n"));
    const pages = readdirSync(out).filter((f) => f.endsWith(".html")).sort();
    const listed = new Set(files.map((f) => (f === "/" ? "/index.html" : f)));
    for (const f of [...files.map((f) => (f === "/" ? "/index.html" : f)), ...pages.map((f) => `/${f}`).filter((f) => !listed.has(f))]) {
      if (existsSync(`${out}${f}`)) idHash.update("\0").update(f).update("\0").update(readFileSync(`${out}${f}`));
    }
    const version = idHash.digest("hex").slice(0, 12);
    const sw = readFileSync(new URL("sw/sw.js", import.meta.url), "utf8")
      .replace("__VERSION__", version)
      .replace("__FILES__", JSON.stringify(files));
    writeFileSync(`${out}/sw.js`, sw);
    const api = buildEnv.VITE_API_URL ?? process.env.VITE_API_URL ?? null;
    writeFileSync(`${out}/version.json`, JSON.stringify({ build: version, protocol: PROTOCOL, api }));
    for (const f of readdirSync(out).filter((f) => f.endsWith(".html"))) {
      const html = readFileSync(`${out}/${f}`, "utf8");
      writeFileSync(`${out}/${f}`, html.replace('<meta name="togeda-build" content="dev" />', `<meta name="togeda-build" content="${version}" />`));
    }
  },
};

// CI's size report (.github/optimize/): with TOGEDA_SIZES=<file> a build also
// writes how many bytes each source file adds to each chunk (workers too), so
// the PR comment can say which files made a chunk grow. Off otherwise.
const sizesFile = process.env.TOGEDA_SIZES;
const moduleBytes = new Map<string, number>();
const sizesPlugin: Plugin = {
  name: "sizes",
  apply: "build",
  generateBundle(_opts, bundle) {
    if (!sizesFile) return;
    const web = new URL(".", import.meta.url).pathname;
    for (const chunk of Object.values(bundle)) {
      if (chunk.type !== "chunk") continue;
      for (const [id, m] of Object.entries(chunk.modules)) {
        const clean = id.replace(/\0/g, "").replace(/\?.*$/, "");
        const pkg = clean.match(/node_modules\/(?:\.pnpm\/[^/]+\/node_modules\/)?((?:@[^/]+\/)?[^/]+)/);
        const name = pkg ? `npm:${pkg[1]}` : clean.startsWith(web) ? clean.slice(web.length) : clean;
        moduleBytes.set(name, (moduleBytes.get(name) ?? 0) + m.renderedLength);
      }
    }
    writeFileSync(sizesFile, JSON.stringify(Object.fromEntries([...moduleBytes].sort((a, b) => b[1] - a[1]))));
  },
};

export default defineConfig({
  plugins: [react(), tailwindcss(), cleanUrlsPlugin, offlinePlugin, sizesPlugin],
  server: { headers: pageHeaders },
  preview: { headers: pageHeaders },
  build: {
    target: "es2022",
    rollupOptions: { input: { main: "index.html", ...Object.fromEntries(PAGES.map((p) => [p, `${p}.html`])) } },
  },
  // loro-crdt loads its own .wasm; keep it out of dependency pre-bundling.
  optimizeDeps: { exclude: ["loro-crdt"] },
  worker: { format: "es", plugins: () => [sizesPlugin] },
});

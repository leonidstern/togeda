import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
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
  // The picture's code frame is sandboxed (another origin): its script may be read there, as public/_headers says.
  if (path === "/picture-frame.js") res.setHeader("Cross-Origin-Resource-Policy", "cross-origin");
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
    // A browser keeps the listen page and the other pages for offline use, not the editor (Leo 2026-11-30: the browser
    // only listens): the editor's chunk and what only it loads (CanvasKit's WebAssembly) stay out of the list. They are
    // still cached when a page does load them (the worker's fetch handler), the review page's own editor use included.
    const editor = Object.values(bundle).find((o) => o.type === "chunk" && o.facadeModuleId?.replaceAll("\\", "/").endsWith("/src/arrange/main.tsx"));
    const reach = (starts: string[], skip?: string) => {
      const seen = new Set<string>();
      const visit = (name: string) => {
        const o = bundle[name];
        if (!o || seen.has(name) || name === skip) return;
        seen.add(name);
        if (o.type !== "chunk") return;
        for (const n of [...o.imports, ...o.dynamicImports]) visit(n);
        const meta = (o as { viteMetadata?: { importedAssets: Set<string>; importedCss: Set<string> } }).viteMetadata;
        for (const n of [...(meta?.importedAssets ?? []), ...(meta?.importedCss ?? [])]) visit(n);
      };
      starts.forEach(visit);
      return seen;
    };
    const others = reach(Object.values(bundle).filter((o) => o.type === "chunk" && (o.isEntry || o.isDynamicEntry) && o !== editor).map((o) => o.fileName), editor?.fileName);
    const editorOnly = editor ? new Set([...reach([editor.fileName])].filter((n) => !others.has(n))) : new Set<string>();
    const files = ["/", "/arrange.html", ...Object.keys(bundle).filter((f) => f.startsWith("assets/") && !editorOnly.has(f)).map((f) => `/${f}`)];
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

// The Togeda window in the Mac app (native/old_app/mac/WebUpdate.mm) keeps its
// Togeda up to date from studio.togeda.app: /app-files.json lists every file
// of the build with its size and SHA-256, so the app downloads only what
// changed and checks each file. `time` orders builds (the app's own copy
// against a downloaded one). Written last, once the public files are there.
let appFilesOut = new URL("dist/", import.meta.url).pathname;
let appEnv: Record<string, string | undefined> = {};
// The Togeda window's Content-Security-Policy (native/old_app/core/AppServer.cpp
// sends it with every page; Leo 2026-11-08, "best practices"): only this
// build's own files and the services it was built for. CanvasKit and Loro compile
// Wasm; workers and worklets from blob: URLs; styles use inline
// attributes; Togeda Bridge listens on the loopback (its port is the test
// driver's choice, so any port).
function appCsp(env: Record<string, string | undefined>): string {
  const origin = (u?: string) => { try { return u ? new URL(u).origin : ""; } catch { return ""; } };
  const ws = (o: string) => o.replace(/^http/, "ws");
  const api = origin(env.VITE_API_URL), relay = origin(env.VITE_RELAY_URL), media = origin(env.VITE_MEDIA_URL), supa = origin(env.VITE_SUPABASE_URL);
  const connect = ["'self'", api, relay, media, supa, supa && ws(supa), "ws://127.0.0.1:*", "wss://127.0.0.1:*", "ws://localhost:*", "wss://localhost:*", "blob:", "data:"];
  return [
    "default-src 'self'",
    "script-src 'self' 'wasm-unsafe-eval' blob:",
    "worker-src 'self' blob:",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data: blob:",
    `media-src 'self' data: blob: ${media}`.trim(),
    "font-src 'self' data:",
    `connect-src ${connect.filter(Boolean).join(" ")}`,
    "object-src 'none'",
    "frame-src 'none'",
    "base-uri 'self'",
    "form-action 'none'",
  ].join("; ");
}
const appFilesPlugin: Plugin = {
  name: "app-files",
  apply: "build",
  // Wherever this build writes (`vite build --outDir …` too).
  configResolved(c) {
    appFilesOut = `${c.build.outDir.startsWith("/") ? c.build.outDir : `${c.root}/${c.build.outDir}`}/`;
    appEnv = c.env as Record<string, string | undefined>;
  },
  closeBundle() {
    const out = appFilesOut;
    writeFileSync(out + "app-csp.txt", appCsp(appEnv));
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
  plugins: [react(), tailwindcss(), cleanUrlsPlugin, offlinePlugin, appFilesPlugin, sizesPlugin],
  server: { headers: pageHeaders },
  preview: { headers: pageHeaders },
  build: {
    target: "es2022",
    rollupOptions: { input: { main: "index.html", ...Object.fromEntries(PAGES.map((p) => [p, `${p}.html`])) } },
  },
  // loro-crdt loads its own .wasm; keep it out of dependency pre-bundling.
  optimizeDeps: { exclude: ["loro-crdt", "canvaskit-wasm"] },
  worker: { format: "es", plugins: () => [sizesPlugin] },
});

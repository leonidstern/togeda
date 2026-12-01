// Loads the page's own project code (web/src/arrange) in Node, as web/scripts/song-file-test.mjs does:
// vite's SSR loader runs the TypeScript, loro-crdt's Wasm is started by hand. Used by dump-ts.mjs (the
// parity dump) and make-projects.mjs (the feature projects). Needs `pnpm install` at the repo root.
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
export const WEB = join(HERE, "../../../web");
const req = createRequire(join(WEB, "package.json"));

export async function load() {
  const loro = await import(pathToFileURL(req.resolve("loro-crdt/web")).href);
  loro.initSync({ module: readFileSync(join(WEB, "node_modules/loro-crdt/web/loro_wasm_bg.wasm")) });
  const { createServer } = req("vite");
  const vite = await createServer({
    root: WEB, configFile: false, appType: "custom", logLevel: "error",
    server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] },
  });
  const m = (p) => vite.ssrLoadModule(`/src/arrange/${p}`);
  const [model, session, peer, songFile, localVersions, tempomap, undoMod] = await Promise.all([
    m("model.ts"), m("session.ts"), m("peer.ts"), m("songFile.ts"), m("localVersions.ts"), m("tempomap.ts"), m("undo.ts"),
  ]);
  return { loro, vite, ...model, ...session, peer, songFile, localVersions, tempomap, Undo: undoMod.Undo, close: () => vite.close() };
}

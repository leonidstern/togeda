// Loro's WebAssembly, fetched and compiled once: main.tsx starts it at the page's start, beside the project's own
// loading, and the docs (./docs.ts) wait for it. (Two inits at once would make two instances.)

import init from "loro-crdt/web/loro_wasm.js";
import wasmUrl from "loro-crdt/web/loro_wasm_bg.wasm?url";

let loroInit: Promise<unknown> | null = null;

export function loroReady(): Promise<unknown> {
  return (loroInit ??= init({ module_or_path: wasmUrl }).catch((e: unknown) => { loroInit = null; throw e; }));
}

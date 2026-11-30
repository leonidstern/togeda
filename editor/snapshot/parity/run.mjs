#!/usr/bin/env node
// Writes editor/snapshot/parity/out/<scenario>.{bin,json}: the TypeScript's ESN1 bytes and the same project's
// SnapshotInput. The Rust test (cargo test, tests/parity.rs) builds the bytes from the JSON and compares.
// Needs web/node_modules (pnpm install). Usage: node editor/snapshot/parity/run.mjs
import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";

const HERE = dirname(fileURLToPath(import.meta.url));
const WEB = join(HERE, "../../../web");
const out = join(HERE, ".build", "gen.mjs");
const esbuild = createRequire(createRequire(join(WEB, "package.json")).resolve("vite"))("esbuild");
mkdirSync(dirname(out), { recursive: true });
await esbuild.build({
  entryPoints: [join(HERE, "gen.ts")], bundle: true, platform: "node", format: "esm", outfile: out, absWorkingDir: WEB,
  alias: { "loro-crdt/web": "loro-crdt" }, external: ["loro-crdt"], logLevel: "warning", target: "node20",
  banner: { js: [
    "import { createRequire as __cr } from 'node:module'; const require = __cr(import.meta.url);",
    "globalThis.location ??= { search: '', pathname: '/', hash: '', href: 'http://localhost/', origin: 'http://localhost', host: 'localhost' };",
    "globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {}, key: () => null, length: 0 };",
  ].join("\n") },
});
// loro-crdt resolves from web/node_modules: the bundle sits beside it so Node finds it.
const dest = join(WEB, "scripts", ".snapshot-parity.mjs");
(await import("node:fs")).copyFileSync(out, dest);
try { execFileSync(process.execPath, [dest, join(HERE, "out")], { stdio: "inherit" }); }
finally { (await import("node:fs")).rmSync(dest, { force: true }); }

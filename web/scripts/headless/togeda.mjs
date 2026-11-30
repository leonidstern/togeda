#!/usr/bin/env node
// togeda: the headless command line (./togeda.ts). Bundles it with the
// project code once (esbuild, about 25 ms), kept until a source changes.
import { createRequire, enableCompileCache } from "node:module";
import { existsSync, mkdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const WEB = join(HERE, "../..");
const out = join(HERE, ".build", "togeda.mjs");
const meta = join(HERE, ".build", "inputs.json");
// V8's compiled code for the bundle and loro-crdt kept on disk (Node 22.1+; checked against the source, so
// a new bundle compiles again): about 7 ms off each command's start.
enableCompileCache?.(join(HERE, ".build", "cache"));

// Where the person is (now.mjs: now, wait, hooks, hook): plain Node, no bundle and no serve, so Claude Code's
// hooks and a waiting agent start in milliseconds.
if (["now", "wait", "hooks", "hook"].includes(process.argv[2])) {
  const { main } = await import("./now.mjs");
  try {
    const out = await main(process.argv.slice(2));
    if (out) process.stdout.write(out + "\n");
  } catch (e) { process.stderr.write(`${e?.message ?? e}\n`); process.exitCode = 1; }
  process.exit(process.exitCode ?? 0);
}

async function fresh() {
  if (!existsSync(out) || !existsSync(meta)) return false;
  const { inputs } = JSON.parse((await import("node:fs")).readFileSync(meta, "utf8"));
  const built = statSync(out).mtimeMs;
  return Object.keys(inputs).every((f) => existsSync(join(WEB, f)) && statSync(join(WEB, f)).mtimeMs <= built);
}

if (!(await fresh())) {
  const esbuild = createRequire(createRequire(join(WEB, "package.json")).resolve("vite"))("esbuild");
  mkdirSync(dirname(out), { recursive: true });
  const r = await esbuild.build({
    entryPoints: [join(HERE, "togeda.ts")], bundle: true, platform: "node", format: "esm", outfile: out, absWorkingDir: WEB,
    alias: { "loro-crdt/web": "loro-crdt" }, external: ["loro-crdt"], metafile: true, logLevel: "warning",
    // Small (rec 8): minified, code nothing reaches left out; dev builds (TOGEDA_DEV=1) stay readable.
    minify: !process.env.TOGEDA_DEV, treeShaking: true, legalComments: "none", target: "node20",
    // The page's modules read a few browser globals at load (feature flags, saved settings): plain stand-ins.
    banner: { js: [
      "import { createRequire as __cr } from 'node:module'; const require = __cr(import.meta.url);",
      "globalThis.location ??= { search: '', pathname: '/', hash: '', href: 'http://localhost/', origin: 'http://localhost', host: 'localhost' };",
      "globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {}, key: () => null, length: 0 };",
    ].join("\n") },
  });
  (await import("node:fs")).writeFileSync(meta, JSON.stringify({ inputs: r.metafile.inputs }));
}
// The command `togeda` for agents the Togeda app starts (Ask Agent): ~/.togeda/bin/togeda runs this file
// with this Node, kept up to date by every run (a moved checkout or a new Node writes it again).
{
  const fs = await import("node:fs"), os = await import("node:os");
  const bin = join(os.homedir(), ".togeda", "bin"), shim = join(bin, "togeda");
  const text = `#!/bin/sh\nexec ${JSON.stringify(process.execPath)} ${JSON.stringify(fileURLToPath(import.meta.url))} "$@"\n`;
  // Written only when missing or pointing at a checkout that's gone (or with TOGEDA_SHIM=1): every checkout and
  // scratch copy that ran togeda used to take it over (Fable's audit), so Ask Agent ran whichever ran last.
  try {
    const now = existsSync(shim) ? fs.readFileSync(shim, "utf8") : "";
    const target = /"([^"]+togeda\.mjs)"/.exec(now)?.[1];
    if (now !== text && (!now || !target || !existsSync(target) || process.env.TOGEDA_SHIM === "1")) { mkdirSync(bin, { recursive: true }); fs.writeFileSync(shim, text, { mode: 0o755 }); }
  } catch { /* read-only home: Ask Agent says so */ }
}
// Exit once stdout and stderr have drained: process.exit right after a write cut piped output at 64 KB (a pipe's
// buffer; files and terminals write at once).
const drained = (code) => {
  let left = 2;
  const done = () => { if (--left === 0) process.exit(code); };
  process.stdout.write("", done);
  process.stderr.write("", done);
};
// A running `togeda serve` on this same bundle takes the command: no start, projects already open (client.mjs).
{
  const { viaServe, startServe } = await import("./client.mjs");
  const r = await viaServe(process.argv.slice(2), out);
  // (--json errors are JSON on stdout, as when the command runs here.)
  if (r) { (r.code && !process.argv.includes("--json") ? process.stderr : process.stdout).write(r.out); drained(r.code); await new Promise(() => {}); }
  // None yet: one starts in the background for the next commands, this one runs here.
  await startServe(process.argv.slice(2), out, fileURLToPath(import.meta.url));
}
// loro-crdt resolves from web/node_modules: the bundle sits under web/.
const { main } = await import(pathToFileURL(out).href);
try {
  await main(process.argv.slice(2));
  // Done (serve and watch never return): timers left by a plug-in host's socket don't hold the command up.
  drained(process.exitCode ?? 0);
} catch (e) { process.stderr.write(`${e?.message ?? e}\n`); drained(1); }

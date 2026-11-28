#!/usr/bin/env node
// The npm package `togeda` (Leo 2026-11-28, "github and npm for headless togeda"; picks: a public repo with the
// built package only, labit's licence): the CLI as one bundle, loro-crdt as its one dependency, and the native
// tools (togeda-render, the headless plug-in host, togeda-picture on the Mac) per platform in bin/. About 8 MB instead of
// a checkout with its dev packages. The public repo leonidstern/togeda-cli holds what this writes.
//
//   node web/scripts/headless/pack.mjs <version> [--out <dir>] [--bin <platform>=<dir with its built tools>]…
//
// Platforms: darwin (universal: CMAKE_OSX_ARCHITECTURES="arm64;x86_64"), linux-x64, linux-arm64 (Leo
// 2026-11-28, "linux build for ci machines or claude cloud"): each goes to bin/<platform>/. Without --bin,
// darwin=build-bridge/ (this Mac's build).
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const WEB = join(HERE, "../.."), ROOT = join(WEB, "..");
const args = process.argv.slice(2);
const flag = (k, d) => { const i = args.indexOf(`--${k}`); return i >= 0 ? args[i + 1] : d; };
const version = args.find((a) => /^\d+\.\d+\.\d+(-[\w.]+)?$/.test(a));
if (!version) throw new Error("usage: pack.mjs <version, e.g. 0.1.0> [--out dir] [--bin dir]");
const out = resolve(flag("out", join(ROOT, "build", "togeda-cli")));
const bins = args.flatMap((a, i) => (args[i - 1] === "--bin" ? [a] : [])).map((x) => { const [p, d] = x.split("="); return [p, resolve(d)]; });
if (!bins.length) bins.push(["darwin", join(ROOT, "build-bridge")]);
for (const [p] of bins) if (!["darwin", "linux-x64", "linux-arm64"].includes(p)) throw new Error(`--bin ${p}: darwin, linux-x64 or linux-arm64`);

rmSync(out, { recursive: true, force: true });


// The bundle: as togeda.mjs builds it for the checkout, with the package's paths (TOGEDA_PACKAGED).
const esbuild = createRequire(createRequire(join(WEB, "package.json")).resolve("vite"))("esbuild");
await esbuild.build({
  entryPoints: [join(HERE, "togeda.ts")], bundle: true, platform: "node", format: "esm", outfile: join(out, "togeda-main.mjs"), absWorkingDir: WEB,
  alias: { "loro-crdt/web": "loro-crdt" }, external: ["loro-crdt"], minify: true, treeShaking: true, legalComments: "none", target: "node20",
  define: { "process.env.TOGEDA_PACKAGED": '"1"' }, logLevel: "warning",
  banner: { js: [
    "import { createRequire as __cr } from 'node:module'; const require = __cr(import.meta.url);",
    "globalThis.location ??= { search: '', pathname: '/', hash: '', href: 'http://localhost/', origin: 'http://localhost', host: 'localhost' };",
    "globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {}, key: () => null, length: 0 };",
  ].join("\n") },
});
// The command: V8's compiled code kept between runs, then main, as the checkout's launcher does.
writeFileSync(join(out, "togeda.mjs"), `#!/usr/bin/env node
// togeda: Togeda's headless command line (https://github.com/leonidstern/togeda-cli).
import { enableCompileCache } from "node:module";
import { homedir } from "node:os";
import { join } from "node:path";
try { enableCompileCache?.(join(homedir(), ".togeda", "cache", "v8")); } catch { /* an older Node */ }
const { main } = await import("./togeda-main.mjs");
try {
  await main(process.argv.slice(2));
  process.exit(process.exitCode ?? 0);
} catch (e) { process.stderr.write(\`\${e?.message ?? e}\\n\`); process.exit(1); }
`);
chmodSync(join(out, "togeda.mjs"), 0o755);

// The native tools per platform: togeda-render is needed; the plug-in host and togeda-picture (Mac) when built.
for (const [platform, dir] of bins) {
  mkdirSync(join(out, "bin", platform), { recursive: true });
  for (const [name, need] of [["togeda-render", true], ["daw-bridge-headless", false], ["togeda-picture", false]]) {
    const from = join(dir, name);
    if (!existsSync(from)) { if (need) throw new Error(`no ${from}: cmake --build <build dir> --target ${name}`); if (platform === "darwin" || name !== "togeda-picture") console.warn(`${platform}: left out ${name} (not built)`); continue; }
    copyFileSync(from, join(out, "bin", platform, name));
    chmodSync(join(out, "bin", platform, name), 0o755);
  }
}

const loro = JSON.parse(readFileSync(join(WEB, "package.json"), "utf8")).dependencies["loro-crdt"];
writeFileSync(join(out, "package.json"), `${JSON.stringify({
  name: "@leonidstern/togeda", version,
  description: "Togeda's headless command line: make, edit, mix and bounce Togeda projects from a terminal or an AI agent, no app or window",
  type: "module", bin: { togeda: "togeda.mjs" },
  files: ["togeda.mjs", "togeda-main.mjs", "bin/", "SKILL.md", "README.md", "LICENSE"],
  dependencies: { "loro-crdt": loro },
  os: [...new Set(bins.map(([p]) => p.split("-")[0]))], engines: { node: ">=20" },
  keywords: ["togeda", "daw", "music", "audio", "agent", "cli", "headless", "mix", "midi"],
  repository: { type: "git", url: "git+https://github.com/leonidstern/togeda-cli.git" },
  homepage: "https://togeda.app", bugs: "https://github.com/leonidstern/togeda-cli/issues",
  author: "leonidstern (https://github.com/LeonidStern)", license: "PolyForm-Small-Business-1.0.0",
  publishConfig: { access: "public" },
}, null, 2)}\n`);

copyFileSync(join(ROOT, ".claude", "skills", "togeda", "SKILL.md"), join(out, "SKILL.md"));
copyFileSync(join(HERE, "package", "README.md"), join(out, "README.md"));
copyFileSync(join(HERE, "package", "LICENSE"), join(out, "LICENSE"));
// The public repo's issue forms (not in the npm package: `files` leaves .github out).
mkdirSync(join(out, ".github", "ISSUE_TEMPLATE"), { recursive: true });
for (const f of ["bug.yml", "idea.yml", "config.yml"]) copyFileSync(join(HERE, "package", "ISSUE_TEMPLATE", f), join(out, ".github", "ISSUE_TEMPLATE", f));
console.log(`togeda ${version} in ${out}`);

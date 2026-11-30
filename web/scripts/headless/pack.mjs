#!/usr/bin/env node
// The npm package `togeda` (Leo 2026-11-28, "github and npm for headless togeda"; picks: a public repo with the
// built package only, labit's licence): the CLI as one bundle with loro-crdt's Node build in vendor/ (no dependencies), and the native
// tools (togeda-render, the headless plug-in host, togeda-picture on the Mac) per platform in bin/. About 8 MB instead of
// a checkout with its dev packages. The public repo leonidstern/togeda-cli holds what this writes.
//
//   node web/scripts/headless/pack.mjs <version> [--out <dir>] [--bin <platform>=<dir with its built tools>]…
//
// Platforms: darwin-arm64 (Apple Silicon only, Leo "no need intel"), linux-x64, linux-arm64 (Leo
// 2026-11-28, "linux build for ci machines or claude cloud"): each goes to bin/<platform>/. Without --bin,
// darwin-arm64=build-bridge/ (this Mac's build).
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
if (!bins.length) bins.push(["darwin-arm64", join(ROOT, "build-bridge")]);
for (const [p] of bins) if (!["darwin-arm64", "linux-x64", "linux-arm64"].includes(p)) throw new Error(`--bin ${p}: darwin-arm64, linux-x64 or linux-arm64`);

rmSync(out, { recursive: true, force: true });


// The bundle: as togeda.mjs builds it for the checkout, with the package's paths (TOGEDA_PACKAGED).
const esbuild = createRequire(createRequire(join(WEB, "package.json")).resolve("vite"))("esbuild");
await esbuild.build({
  entryPoints: [join(HERE, "togeda.ts")], bundle: true, platform: "node", format: "esm", outfile: join(out, "togeda-main.mjs"), absWorkingDir: WEB,
  // loro-crdt from the package's own vendor/ copy of its Node build (Leo 2026-11-28, "ok" on rec 1): npm would
  // install all five of its builds (21 MB) for the one the CLI uses (4 MB).
  plugins: [{ name: "loro-vendor", setup(b) { b.onResolve({ filter: /^loro-crdt(\/web)?$/ }, () => ({ path: "./vendor/loro-crdt/index.js", external: true })); } }],
  minify: true, treeShaking: true, legalComments: "none", target: "node20",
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
import { fileURLToPath } from "node:url";
try { enableCompileCache?.(join(homedir(), ".togeda", "cache", "v8")); } catch { /* an older Node */ }
// Where the person is (now.mjs): no bundle, no serve.
if (["now", "wait", "hooks", "hook"].includes(process.argv[2])) {
  const { main } = await import("./now.mjs");
  try { const out = await main(process.argv.slice(2)); if (out) process.stdout.write(out + "\\n"); }
  catch (e) { process.stderr.write(\`\${e?.message ?? e}\\n\`); process.exitCode = 1; }
  process.exit(process.exitCode ?? 0);
}
// A running \`togeda serve\` of this same package takes the command (client.mjs): no start, projects already open.
{
  const { viaServe, startServe } = await import("./client.mjs");
  const main = fileURLToPath(new URL("./togeda-main.mjs", import.meta.url));
  const r = await viaServe(process.argv.slice(2), main);
  if (r) { (r.code ? process.stderr : process.stdout).write(r.out); process.exit(r.code); }
  // None yet: one starts in the background for the next commands (client.mjs), this one runs here.
  await startServe(process.argv.slice(2), main, fileURLToPath(import.meta.url));
}
const { main } = await import("./togeda-main.mjs");
try {
  await main(process.argv.slice(2));
  process.exit(process.exitCode ?? 0);
} catch (e) { process.stderr.write(\`\${e?.message ?? e}\\n\`); process.exit(1); }
`);
chmodSync(join(out, "togeda.mjs"), 0o755);

// The native tools: a package per platform (as esbuild's; Leo "go"): @leonidstern/togeda-<platform> with its os
// and cpu, so npm installs only this computer's (optionalDependencies of the main package). togeda-render is
// needed; the plug-in host, and togeda-picture on the Mac, when built. Written beside the main one, in
// <out>-platforms/<platform>.
const LIC = readFileSync(join(HERE, "package", "LICENSE"), "utf8");
const platformsOut = `${out}-platforms`;
rmSync(platformsOut, { recursive: true, force: true });
const CPU = { "darwin-arm64": ["arm64"], "linux-x64": ["x64"], "linux-arm64": ["arm64"] };
for (const [platform, dir] of bins) {
  const pkg = join(platformsOut, platform);
  mkdirSync(join(pkg, "bin"), { recursive: true });
  for (const [name, need] of [["togeda-render", true], ["daw-bridge-headless", false], ["togeda-picture", false]]) {
    const from = join(dir, name);
    if (!existsSync(from)) { if (need) throw new Error(`no ${from}: cmake --build <build dir> --target ${name}`); if (platform.startsWith("darwin") || name !== "togeda-picture") console.warn(`${platform}: left out ${name} (not built)`); continue; }
    copyFileSync(from, join(pkg, "bin", name));
    chmodSync(join(pkg, "bin", name), 0o755);
  }
  writeFileSync(join(pkg, "package.json"), `${JSON.stringify({
    name: `@leonidstern/togeda-${platform}`, version, description: `togeda's native tools for ${platform} (installed by @leonidstern/togeda)`,
    files: ["bin/", "LICENSE", "README.md"], os: [platform.split("-")[0]], cpu: CPU[platform],
    repository: { type: "git", url: "git+https://github.com/leonidstern/togeda-cli.git" }, license: "PolyForm-Small-Business-1.0.0",
    publishConfig: { access: "public" },
  }, null, 2)}\n`);
  writeFileSync(join(pkg, "README.md"), `# @leonidstern/togeda-${platform}\n\nThe native tools of [togeda](https://github.com/leonidstern/togeda-cli) for ${platform}. Install \`@leonidstern/togeda\`, not this.\n`);
  writeFileSync(join(pkg, "LICENSE"), LIC);
}

// loro-crdt's Node build (CommonJS, its wasm beside it) and its MIT licence, in vendor/loro-crdt.
const loroDir = dirname(createRequire(join(WEB, "package.json")).resolve("loro-crdt/package.json"));
const loro = JSON.parse(readFileSync(join(loroDir, "package.json"), "utf8")).version;
cpSync(join(loroDir, "nodejs"), join(out, "vendor", "loro-crdt"), { recursive: true, filter: (f) => !f.endsWith(".map") && !f.endsWith(".d.ts") });
copyFileSync(join(loroDir, "LICENSE"), join(out, "vendor", "loro-crdt", "LICENSE"));
writeFileSync(join(out, "vendor", "loro-crdt", "package.json"), `${JSON.stringify({ name: "loro-crdt", version: loro, type: "commonjs", license: "MIT" })}\n`);
writeFileSync(join(out, "package.json"), `${JSON.stringify({
  name: "@leonidstern/togeda", version,
  description: "Togeda's headless command line: make, edit, mix and bounce Togeda projects from a terminal or an AI agent, no app or window",
  type: "module", bin: { togeda: "togeda.mjs" },
  files: ["togeda.mjs", "togeda-main.mjs", "client.mjs", "now.mjs", "vendor/", "SKILL.md", "README.md", "LICENSE"],
  optionalDependencies: Object.fromEntries(bins.map(([p]) => [`@leonidstern/togeda-${p}`, version])),
  os: [...new Set(bins.map(([p]) => p.split("-")[0]))], engines: { node: ">=20" },
  keywords: ["togeda", "daw", "music", "audio", "agent", "cli", "headless", "mix", "midi"],
  repository: { type: "git", url: "git+https://github.com/leonidstern/togeda-cli.git" },
  homepage: "https://togeda.app", bugs: "https://github.com/leonidstern/togeda-cli/issues",
  author: "leonidstern (https://github.com/LeonidStern)", license: "PolyForm-Small-Business-1.0.0",
  publishConfig: { access: "public" },
}, null, 2)}\n`);

copyFileSync(join(ROOT, ".claude", "skills", "togeda", "SKILL.md"), join(out, "SKILL.md"));
copyFileSync(join(HERE, "client.mjs"), join(out, "client.mjs"));
copyFileSync(join(HERE, "now.mjs"), join(out, "now.mjs"));
copyFileSync(join(HERE, "package", "README.md"), join(out, "README.md"));
copyFileSync(join(HERE, "package", "LICENSE"), join(out, "LICENSE"));
// The public repo's issue forms (not in the npm package: `files` leaves .github out).
mkdirSync(join(out, ".github", "ISSUE_TEMPLATE"), { recursive: true });
for (const f of ["bug.yml", "idea.yml", "config.yml"]) copyFileSync(join(HERE, "package", "ISSUE_TEMPLATE", f), join(out, ".github", "ISSUE_TEMPLATE", f));
console.log(`togeda ${version} in ${out}, its tools in ${platformsOut}/${bins.map(([p]) => p).join(",")}`);

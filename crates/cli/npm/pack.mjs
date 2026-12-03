#!/usr/bin/env node
// The npm package `@leonidstern/togeda`, command `togeda` (Leo 2026-11-28, "github and npm for headless togeda":
// a public repo with the built package only, labit's licence; 2026-12-02, "Both": the Rust build, for Linux and
// for Macs without the Togeda app). The main package is only a launcher; the command itself (crates/cli) and its
// native tools (togeda-render, the headless plug-in host, togeda-picture on the Mac) are a package per platform,
// @leonidstern/togeda-<platform>, so npm installs only this computer's. The public repo leonidstern/togeda-cli
// holds what this writes. Plain Node, no packages: it runs without an install.
//
//   node crates/cli/npm/pack.mjs <version> [--out <dir>] --bin <platform>=<dir with its built programs>…
//
// Platforms: darwin-arm64 (Apple Silicon only, Leo "no need intel"), linux-x64, linux-arm64. A --bin folder holds
// `togeda` (cargo build --release -p togeda-cli) and togeda-render; the plug-in host and togeda-picture when built,
// and on a Mac the live player togeda-play with the engine library beside it (Leo 2026-12-03, "add it").
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "../../..");
const args = process.argv.slice(2);
const flag = (k, d) => { const i = args.indexOf(`--${k}`); return i >= 0 ? args[i + 1] : d; };
const version = args.find((a) => /^\d+\.\d+\.\d+(-[\w.]+)?$/.test(a));
const bins = args.flatMap((a, i) => (args[i - 1] === "--bin" ? [a] : [])).map((x) => { const [p, d] = x.split("="); return [p, resolve(d ?? "")]; });
if (!version || !bins.length) throw new Error("usage: pack.mjs <version, e.g. 0.2.0> [--out dir] --bin <platform>=<dir>…");
const CPU = { "darwin-arm64": ["arm64"], "linux-x64": ["x64"], "linux-arm64": ["arm64"] };
for (const [p] of bins) if (!CPU[p]) throw new Error(`--bin ${p}: darwin-arm64, linux-x64 or linux-arm64`);
const out = resolve(flag("out", join(ROOT, "build", "togeda-cli")));
const platformsOut = `${out}-platforms`;
rmSync(out, { recursive: true, force: true });
rmSync(platformsOut, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const LIC = readFileSync(join(HERE, "LICENSE"), "utf8");
const repository = { type: "git", url: "git+https://github.com/leonidstern/togeda-cli.git" };
const license = "PolyForm-Small-Business-1.0.0";

// The libraries built into the command, with their licences (all permissive: deny.toml).
const crates = execFileSync("cargo", ["tree", "-p", "togeda-cli", "-e", "normal", "--prefix", "none", "--format", "{p}|{l}"], { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 26 })
  .split("\n").map((l) => l.replace(/ \(\*\)$/, "").trim()).filter((l) => l && !/\(\/|\(proc-macro\)/.test(l.split("|")[0]));
const notices = [...new Set(crates)].sort().map((l) => { const [p, lic] = l.split("|"); return `- ${p.replace(/ v/, " ")}: ${lic || "see its repository"}`; });
const THIRD = `# Third-party libraries\n\n\`togeda\` is built with these open-source Rust libraries, each under its own licence\n(their texts are at crates.io under each name):\n\n${notices.join("\n")}\n`;

for (const [platform, dir] of bins) {
  const pkg = join(platformsOut, platform);
  mkdirSync(join(pkg, "bin"), { recursive: true });
  const mac = platform.startsWith("darwin");
  const macOnly = ["togeda-picture", "togeda-play", "libtogeda_engine.dylib"];
  const names = [["togeda", true], ["togeda-render", true], ["daw-bridge-headless", false], ["togeda-picture", false], ...(mac ? [["togeda-play", false], ["libtogeda_engine.dylib", false]] : [])];
  if (mac && existsSync(join(dir, "togeda-play")) !== existsSync(join(dir, "libtogeda_engine.dylib"))) throw new Error(`${platform}: togeda-play and libtogeda_engine.dylib go together`);
  for (const [name, need] of names) {
    const from = join(dir, name);
    if (!existsSync(from)) {
      if (need) throw new Error(`no ${from}`);
      if (mac || !macOnly.includes(name)) console.warn(`${platform}: left out ${name} (not built)`);
      continue;
    }
    copyFileSync(from, join(pkg, "bin", name));
    chmodSync(join(pkg, "bin", name), 0o755);
  }
  writeFileSync(join(pkg, "package.json"), `${JSON.stringify({
    name: `@leonidstern/togeda-${platform}`, version, description: `togeda for ${platform} (installed by @leonidstern/togeda)`,
    files: ["bin/", "LICENSE", "README.md", "THIRD-PARTY.md"], os: [platform.split("-")[0]], cpu: CPU[platform],
    repository, license, publishConfig: { access: "public" },
  }, null, 2)}\n`);
  writeFileSync(join(pkg, "README.md"), `# @leonidstern/togeda-${platform}\n\n[togeda](https://github.com/leonidstern/togeda-cli) and its native tools for ${platform}. Install \`@leonidstern/togeda\`, not this.\n`);
  writeFileSync(join(pkg, "LICENSE"), LIC);
  writeFileSync(join(pkg, "THIRD-PARTY.md"), THIRD);
}

// The launcher: finds this computer's package and runs its `togeda` with the same arguments, screen and exit code.
writeFileSync(join(out, "togeda.js"), `#!/usr/bin/env node
// togeda: Togeda's headless command line (https://github.com/leonidstern/togeda-cli).
"use strict";
const { spawnSync } = require("node:child_process");
const name = "@leonidstern/togeda-" + process.platform + "-" + process.arch;
let exe;
try { exe = require.resolve(name + "/bin/togeda"); } catch {
  process.stderr.write("togeda: no build for this computer (" + process.platform + " " + process.arch + "). It runs on Macs with Apple Silicon and on Linux x64 and arm64; if this is one, install again without --no-optional (it needs " + name + ").\\n");
  process.exit(1);
}
const r = spawnSync(exe, process.argv.slice(2), { stdio: "inherit" });
if (r.error) { process.stderr.write("togeda: " + r.error.message + "\\n"); process.exit(1); }
if (r.signal) process.kill(process.pid, r.signal);
process.exit(r.status === null ? 1 : r.status);
`);
chmodSync(join(out, "togeda.js"), 0o755);

writeFileSync(join(out, "package.json"), `${JSON.stringify({
  name: "@leonidstern/togeda", version,
  description: "Togeda's headless command line: make, edit, mix and bounce Togeda projects from a terminal or an AI agent, no app or window",
  bin: { togeda: "togeda.js" },
  files: ["togeda.js", "SKILL.md", "README.md", "LICENSE", "THIRD-PARTY.md"],
  optionalDependencies: Object.fromEntries(bins.map(([p]) => [`@leonidstern/togeda-${p}`, version])),
  os: [...new Set(bins.map(([p]) => p.split("-")[0]))], engines: { node: ">=18" },
  keywords: ["togeda", "daw", "music", "audio", "agent", "cli", "headless", "mix", "midi"],
  repository, homepage: "https://togeda.app", bugs: "https://github.com/leonidstern/togeda-cli/issues",
  author: "leonidstern (https://github.com/LeonidStern)", license, publishConfig: { access: "public" },
}, null, 2)}\n`);
copyFileSync(join(ROOT, ".claude", "skills", "togeda", "SKILL.md"), join(out, "SKILL.md"));
copyFileSync(join(HERE, "README.md"), join(out, "README.md"));
writeFileSync(join(out, "LICENSE"), LIC);
writeFileSync(join(out, "THIRD-PARTY.md"), THIRD);
// The public repo's issue forms (not in the npm package: `files` leaves .github out).
mkdirSync(join(out, ".github", "ISSUE_TEMPLATE"), { recursive: true });
for (const f of ["bug.yml", "idea.yml", "config.yml"]) copyFileSync(join(HERE, "ISSUE_TEMPLATE", f), join(out, ".github", "ISSUE_TEMPLATE", f));
console.log(`togeda ${version} in ${out}, its programs in ${platformsOut}/${bins.map(([p]) => p).join(",")}`);

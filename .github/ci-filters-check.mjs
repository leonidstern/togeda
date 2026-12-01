// Checks ci.yml's path filters (the changes job) against the code: when a
// job's code reads a file in another folder (a web test reading the engine's
// fixture, sqlx compiling db/migrations into the services), that file must be
// in the job's filter, or a change to it would skip the job. Run by the
// changes job; locally: node .github/ci-filters-check.mjs
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

// Which code each filtered job runs, and how a path in that code is read.
const JOBS = {
  web: { files: ["web/src", "web/scripts/*-test.mjs", "web/vite.config.ts", "edge"], ext: /\.(m?[jt]sx?)$/, refs: jsRefs, bases: (f) => [dirname(f)] },
  editor: { files: ["crates"], ext: /\.rs$/, refs: rustRefs, bases: (f) => [dirname(f), crateOf(f)] },
  services: { files: ["services"], ext: /\.rs$/, refs: rustRefs, bases: (f) => [dirname(f), crateOf(f)] },
};

// String literals that start with ./ or ../ (imports, new URL(..., import.meta.url), file reads).
function jsRefs(text) {
  return [...text.matchAll(/["'`](\.{1,2}\/[^"'`\s$]*)["'`]/g)].map((m) => m[1]);
}
// include_str!, include_bytes! (relative to the file) and sqlx::migrate! (relative to the crate).
function rustRefs(text) {
  return [...text.matchAll(/(?:include_str|include_bytes|migrate)!\(\s*"([^"]+)"/g)].map((m) => m[1]);
}

// The filters block of ci.yml: `name:` keys with `- pattern` and `- *anchor` items.
function filters() {
  const yml = readFileSync(join(root, ".github/workflows/ci.yml"), "utf8");
  const block = yml.split(/filters: \|\n/)[1].split(/\n(?! {12}| *$)/)[0];
  const out = {};
  const anchors = {};
  let key;
  for (const line of block.split("\n")) {
    const k = line.match(/^ {12}([\w-]+):(?: &([\w-]+))?\s*$/);
    if (k) {
      key = k[1];
      out[key] = [];
      if (k[2]) anchors[k[2]] = key;
      continue;
    }
    const item = line.match(/^ {14}- (.+?)\s*$/);
    if (!item || !key) continue;
    if (item[1].startsWith("*")) out[key].push(...out[anchors[item[1].slice(1)]]);
    else out[key].push(item[1]);
  }
  return out;
}

const covered = (path, patterns) =>
  patterns.some((p) => (p.endsWith("/**") ? path === p.slice(0, -3) || path.startsWith(p.slice(0, -2)) : path === p));

const crateOf = (file) => {
  for (let d = dirname(file); d.startsWith(root); d = dirname(d)) if (existsSync(join(d, "Cargo.toml"))) return d;
  return root;
};

const all = filters();
const problems = [];
for (const [job, { files, ext, refs, bases }] of Object.entries(JOBS)) {
  if (!all[job]) {
    problems.push(`ci.yml has no "${job}" filter`);
    continue;
  }
  const list = execFileSync("git", ["ls-files", "--", ...files], { cwd: root, encoding: "utf8" }).split("\n").filter((f) => ext.test(f));
  for (const f of list) {
    const file = join(root, f);
    for (const ref of refs(readFileSync(file, "utf8"))) {
      for (const base of bases(file)) {
        const target = resolve(base, ref.split(/[?#]/)[0]);
        if (!target.startsWith(root + "/") || !existsSync(target)) continue;
        const path = relative(root, target);
        if (!covered(path, all[job])) problems.push(`${f} reads ${path}, which the "${job}" filter in ci.yml doesn't list`);
        break;
      }
    }
  }
}
if (problems.length) {
  console.error([...new Set(problems)].join("\n"));
  console.error("\nAdd those paths to the filters in .github/workflows/ci.yml (the changes job).");
  process.exit(1);
}
console.log(`ci.yml filters cover what the ${Object.keys(JOBS).join(" and ")} jobs read`);

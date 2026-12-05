// The guide becomes the test suite (option 3 of the agentic UI testing page, Leo 2026-12-04 "ok do all"): every use
// case the docs promise is a script in crates/app/scenarios/guide, or is listed in guide/not-offscreen.txt with why
// the offscreen editor can't do it (a network, a device, a plug-in window). Use cases are the guide's "To …" tasks
// (docs/guide/*.md, a line starting "To ") and the editor spec's rules (docs/specs/editor.md, EDT-<area>-<n>).
// A script says what it covers in a comment line:
//   # covers: EDT-CLIP-5
//   # covers: 05-arrangement "To build a comp"
// A spec rule with no script but a Rust test naming its id (`// EDT-MIX-1`, as the spec asks) counts apart, as
// "unit-tested only": its logic is checked, its clicks aren't.
// Prints one "Guide:" line (covered, listed, left), the ones left with LIST=1, and fails (exit 1) when a script or a
// listed line names a use case the docs no longer have: the guide and the app disagree, so the script is made again.
//
//   node crates/app/scenarios/guide-coverage.mjs

import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "../../..");
const GUIDE = join(ROOT, "docs/guide"), SPEC = join(ROOT, "docs/specs/editor.md"), DIR = join(HERE, "guide");

// The use cases, by key: `EDT-CLIP-5`, or `05-arrangement "To build a comp"` (the task's words up to its colon or comma).
const cases = new Map();
for (const f of readdirSync(GUIDE).filter((f) => /^\d\d-.*\.md$/.test(f)).sort()) {
  const ch = f.replace(/\.md$/, "");
  readFileSync(join(GUIDE, f), "utf8").split("\n").forEach((line, i) => {
    const m = line.match(/^To ([^:,.]+)[:,]/);
    if (m) cases.set(`${ch} "To ${m[1].trim()}"`, `docs/guide/${f}:${i + 1}`);
  });
}
readFileSync(SPEC, "utf8").split("\n").forEach((line, i) => {
  const m = line.match(/^- \*\*([A-Z]+-\d+)\*\*/);
  if (m) cases.set(`EDT-${m[1]}`, `docs/specs/editor.md:${i + 1}`);
});

// What the scripts cover, and what is listed as not doable offscreen.
const covered = new Map(), bad = [];
const scripts = existsSync(DIR) ? readdirSync(DIR).filter((f) => f.endsWith(".test")) : [];
for (const s of scripts) {
  const lines = readFileSync(join(DIR, s), "utf8").split("\n").filter((l) => l.startsWith("# covers:"));
  if (!lines.length) bad.push(`${s} says nothing it covers (# covers: …)`);
  for (const l of lines) {
    const key = l.replace(/^# covers:\s*/, "").trim();
    if (!cases.has(key)) bad.push(`${s} covers ${key}, which the docs no longer have`);
    else covered.set(key, [...(covered.get(key) ?? []), s]);
  }
}
const listed = new Map();
const skipFile = join(DIR, "not-offscreen.txt");
if (existsSync(skipFile))
  for (const l of readFileSync(skipFile, "utf8").split("\n")) {
    if (!l.trim() || l.startsWith("#")) continue;
    const [key, why] = l.split(" — ");
    if (!cases.has(key.trim())) bad.push(`not-offscreen.txt lists ${key.trim()}, which the docs no longer have`);
    else if (!why?.trim()) bad.push(`not-offscreen.txt lists ${key.trim()} with no reason`);
    else listed.set(key.trim(), why.trim());
  }

// Rust tests that name a spec id: the rule's logic is checked even where no script clicks through it.
const unit = new Set();
// Files that are test modules as a whole (`#[cfg(test)] mod view_tests;` in their parent): <dir>/<name>.rs.
const testFiles = new Set();
const findTestMods = (d) => {
  for (const e of readdirSync(d, { withFileTypes: true })) {
    if (e.name === "target" || e.name.startsWith(".")) continue;
    const p = join(d, e.name);
    if (e.isDirectory()) findTestMods(p);
    else if (e.name.endsWith(".rs")) {
      const here = /^(mod|lib|main)\.rs$/.test(e.name) ? d : join(d, e.name.replace(/\.rs$/, ""));
      for (const m of readFileSync(p, "utf8").matchAll(/#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/g)) testFiles.add(join(here, `${m[1]}.rs`));
    }
  }
};
findTestMods(join(ROOT, "crates"));
// Spec ids in test code only: a file under a tests/ folder or a test module's own file, or inside a #[cfg(test)]
// module (to the end of its braces); an id in a production comment says nothing about a test.
const testIds = (p) => {
  const text = readFileSync(p, "utf8");
  const ids = (s) => [...s.matchAll(/EDT-[A-Z]+-\d+/g)].map((m) => m[0]);
  if (/[\\/]tests[\\/]/.test(p) || testFiles.has(p)) return ids(text);
  const out = [];
  for (const m of text.matchAll(/#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/g)) {
    let depth = 1, i = m.index + m[0].length;
    for (; i < text.length && depth > 0; i++) { if (text[i] === "{") depth++; else if (text[i] === "}") depth--; }
    out.push(...ids(text.slice(m.index, i)));
  }
  return out;
};
const walk = (d) => {
  for (const e of readdirSync(d, { withFileTypes: true })) {
    if (e.name === "target" || e.name.startsWith(".")) continue;
    const p = join(d, e.name);
    if (e.isDirectory()) walk(p);
    else if (e.name.endsWith(".rs")) for (const id of testIds(p)) unit.add(id);
  }
};
walk(join(ROOT, "crates"));
const unitOnly = [...cases.keys()].filter((k) => !covered.has(k) && !listed.has(k) && unit.has(k));
const left = [...cases.keys()].filter((k) => !covered.has(k) && !listed.has(k) && !unit.has(k));
console.log(`Guide: ${covered.size} of ${cases.size} use cases have a script (${scripts.length} scripts), ${unitOnly.length} more unit-tested only, ${listed.size} can't run offscreen, ${left.length} left`);
if (process.env.LIST) for (const k of unitOnly) console.log(`  unit only: ${k}  (${cases.get(k)})`);
if (process.env.LIST) for (const k of left) console.log(`  left: ${k}  (${cases.get(k)})`);
for (const b of bad) console.log(`FAIL guide-coverage: ${b}`);
process.exit(bad.length ? 1 : 0);

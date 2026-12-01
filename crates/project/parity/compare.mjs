// Parity check: the TypeScript model's dump against the Rust reader's, for each .togeda given.
// Usage: node compare.mjs file.togeda [more.togeda ...]   (cargo build --release first)
// Numbers match within 1e-9 (relative); everything else exactly. Prints the first differences per file.
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "./lib.mjs";
import { dumpTs } from "./dump-ts.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const BIN = join(HERE, "../../../target/release/dump");
export const MAX_SHOWN = 12;

const same = (a, b) => (typeof a === "number" && typeof b === "number" ? Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a), Math.abs(b)) : a === b);
export function diff(a, b, path = "$", out = []) {
  if (out.length >= 500) return out;
  if (a === null || b === null || typeof a !== "object" || typeof b !== "object") { if (!same(a, b)) out.push([path, a, b]); return out; }
  if (Array.isArray(a) !== Array.isArray(b)) { out.push([path, a, b]); return out; }
  if (Array.isArray(a)) {
    if (a.length !== b.length) out.push([`${path}.length`, a.length, b.length]);
    for (let i = 0; i < Math.min(a.length, b.length); i++) diff(a[i], b[i], `${path}[${i}]`, out);
    return out;
  }
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    if (!(k in a)) out.push([`${path}.${k}`, "(missing)", b[k]]);
    else if (!(k in b)) out.push([`${path}.${k}`, a[k], "(missing)"]);
    else diff(a[k], b[k], `${path}.${k}`, out);
  }
  return out;
}
const short = (v) => { const s = JSON.stringify(v); return s === undefined ? String(v) : s.length > 160 ? `${s.slice(0, 160)}…` : s; };

/** Rust's dump of a file, parsed. */
export function dumpRust(path) {
  return JSON.parse(execFileSync(BIN, [path], { maxBuffer: 1 << 30 }).toString());
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const files = process.argv.slice(2);
  if (!files.length) { console.error("usage: node compare.mjs file.togeda ..."); process.exit(2); }
  if (!existsSync(BIN)) { console.error(`no ${BIN}: cargo build --release in crates/project first`); process.exit(2); }
  const lib = await load();
  let bad = 0;
  for (const f of files) {
    const ts = await dumpTs(f, lib), rs = dumpRust(f);
    const d = diff(JSON.parse(JSON.stringify(ts)), rs);
    const counts = `${ts.tracks.length} tracks, ${ts.returns.length} returns, ${ts.clips.length} clips, ${ts.autoLanes.length} lanes, ${ts.session.clips.length} session clips, ${ts.comments.length} comments`;
    if (!d.length) console.log(`PASS ${f}  (${counts})`);
    else {
      bad++;
      console.log(`FAIL ${f}  (${d.length}${d.length >= 500 ? "+" : ""} differences; ${counts})`);
      for (const [p, a, b] of d.slice(0, MAX_SHOWN)) console.log(`  ${p}\n    ts:   ${short(a)}\n    rust: ${short(b)}`);
    }
  }
  await lib.close();
  process.exit(bad ? 1 : 0);
}

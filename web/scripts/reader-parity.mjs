// The two project readers agree (code map finding, Leo 2026-12-06 "do recs"): the page's Model
// (web/src/arrange/model.ts, what the listen view and comment export read) and the Rust reader
// (crates/project, what the app, the CLI and the engine read). Each project in crates/fixtures/parity is read by both,
// and every field both have is compared: the song's tempo, rate and signature, tracks, returns, clips, markers and
// sections. Numbers match within 1e-9 (relative), the rest exactly. A field only one side reads is left out.
//
//   node web/scripts/reader-parity.mjs        (builds the Rust `dump` first; needs `pnpm install` in web)
//
// Runs model.ts in Node as it is: hooks compile the page's .ts with the TypeScript it builds with, add the ".ts" its
// imports leave out, and give Loro's Node build for "loro-crdt/web".
import { registerHooks, createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { inflateRawSync } from "node:zlib";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const WEB = join(ROOT, "web");
const ts = createRequire(join(WEB, "package.json"))("typescript");

registerHooks({
  resolve(spec, ctx, next) {
    if (spec === "loro-crdt/web") return next("loro-crdt", ctx);
    if ((spec.startsWith("./") || spec.startsWith("../")) && ctx.parentURL?.endsWith(".ts") && !/\.[a-z]+$/.test(spec)) {
      const url = new URL(spec + ".ts", ctx.parentURL);
      if (existsSync(fileURLToPath(url))) return { url: url.href, shortCircuit: true };
    }
    return next(spec, ctx);
  },
  load(url, ctx, next) {
    if (!url.endsWith(".ts")) return next(url, ctx);
    const src = readFileSync(fileURLToPath(url), "utf8");
    const out = ts.transpileModule(src, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022, verbatimModuleSyntax: false }, fileName: url });
    return { format: "module", source: out.outputText, shortCircuit: true };
  },
});
const { Model } = await import(pathToFileURL(join(WEB, "src/arrange/model.ts")).href);
const { LoroDoc } = await import(pathToFileURL(join(WEB, "node_modules/loro-crdt/nodejs/index.js")).href);

/** A file from a zip (stored or deflated), or null. */
function unzip(buf, name) {
  let e = buf.length - 22;
  while (e >= 0 && buf.readUInt32LE(e) !== 0x06054b50) e--;
  if (e < 0) return null;
  let p = buf.readUInt32LE(e + 16);
  for (let i = 0, n = buf.readUInt16LE(e + 10); i < n; i++) {
    const method = buf.readUInt16LE(p + 10), size = buf.readUInt32LE(p + 20);
    const nl = buf.readUInt16LE(p + 28), xl = buf.readUInt16LE(p + 30), cl = buf.readUInt16LE(p + 32), at = buf.readUInt32LE(p + 42);
    if (buf.toString("utf8", p + 46, p + 46 + nl) === name) {
      const start = at + 30 + buf.readUInt16LE(at + 26) + buf.readUInt16LE(at + 28);
      const data = buf.subarray(start, start + size);
      return method === 0 ? data : inflateRawSync(data);
    }
    p += 46 + nl + xl + cl;
  }
  return null;
}

/** The song's Loro bytes: song.loro in the zip, or the whole file for a bare first-version snapshot. */
function songBytes(file) {
  const buf = readFileSync(file);
  return buf.readUInt32LE(0) === 0x04034b50 ? unzip(buf, "song.loro") : buf;
}

const plain = (v) => JSON.parse(JSON.stringify(v ?? null));

/** Differences between what the page read (a) and what Rust read (b), on the keys both have. */
function diff(a, b, path, out) {
  if (out.length >= 12) return;
  if (typeof a === "number" && typeof b === "number") {
    if (Math.abs(a - b) > 1e-9 * Math.max(1, Math.abs(a), Math.abs(b))) out.push(`${path}: ${a} vs ${b}`);
  } else if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) out.push(`${path}.length: ${a.length} vs ${b.length}`);
    a.forEach((x, i) => i < b.length && diff(x, b[i], `${path}[${i}]`, out));
  } else if (a && b && typeof a === "object" && typeof b === "object") {
    for (const k of Object.keys(a)) if (k in b) diff(a[k], b[k], `${path}.${k}`, out);
  } else if (JSON.stringify(a) !== JSON.stringify(b)) out.push(`${path}: ${JSON.stringify(a)} vs ${JSON.stringify(b)}`);
}

const DIR = join(ROOT, "crates/fixtures/parity");
execFileSync("cargo", ["build", "-q", "-p", "togeda-project", "--bin", "dump"], { cwd: ROOT, stdio: "inherit" });
const dump = join(ROOT, "target/debug/dump");
let bad = 0, compared = 0;
for (const name of readdirSync(DIR).filter((f) => f.endsWith(".togeda")).sort()) {
  const file = join(DIR, name);
  const doc = new LoroDoc();
  doc.import(songBytes(file));
  const m = new Model(doc, "u1");
  const page = plain({
    bpm: m.bpm(), rate: m.rate(), sig: m.sig(), masterId: m.masterId(),
    tracks: m.tracks(), returns: m.returns(), clips: m.clips(), markers: m.markers(), sections: m.sections(),
  });
  const rust = JSON.parse(execFileSync(dump, [file], { maxBuffer: 1 << 28 }).toString());
  const out = [];
  diff(page, rust, "$", out);
  compared++;
  if (out.length) { bad++; console.log(`✗ ${name}\n  ${out.join("\n  ")}`); }
  else console.log(`✓ ${name}: ${page.tracks.length} tracks, ${page.clips.length} clips, ${page.markers.length} markers`);
}
console.log(bad ? `${bad} of ${compared} projects read differently` : `all ${compared} projects read the same`);
process.exit(bad ? 1 : 0);

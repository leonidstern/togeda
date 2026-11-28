#!/usr/bin/env node
// "Could this PR be lighter?" (Leo 2026-11-28, "do recs" on the PR optimize
// check page): measures one part of the repo, compares it with main's last
// run of the same part and writes that part's section of one PR comment,
// edited on every push. Advice only: CI never fails on it.
//
//   node .github/optimize/optimize.mjs web <out.json>       web/dist sizes (after TOGEDA_SIZES=… pnpm build), the togeda CLI bundle
//   node .github/optimize/optimize.mjs unused <out.json>    unused files, exports and packages in TypeScript (knip, knip.json)
//   node .github/optimize/optimize.mjs rust <out.json>      unused Rust crates (cargo machete, in services/)
//   node .github/optimize/optimize.mjs native <out.json> <togeda-render>
//                                                           togeda-render's size and the headless togeda's instruction counts (valgrind)
//   node .github/optimize/optimize.mjs cpp <out.json>      C++ functions in engine/ and bridge/ that no Linux build links (Linux only)
//   node .github/optimize/optimize.mjs tidy <out.json>     clang-tidy's bug, speed and threading checks on engine/ and bridge/ (Linux)
//   node .github/optimize/optimize.mjs baseline <part> <out.json>   main's last <part>.json (artifact optimize-<part>), if any
//   node .github/optimize/optimize.mjs report <part> <pr.json> [<main.json>]
//                                                           the part's section: the run's summary, and the PR comment on a pull request
//
// Locally: run a part, then `report` without GITHUB_TOKEN prints the section.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync, appendFileSync, copyFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const MARK = "<!-- togeda-optimize -->";
// Sections in the comment, in this order.
const PARTS = { web: "Web app size", native: "togeda-render and headless speed", unused: "Unused TypeScript", rust: "Unused Rust crates", cpp: "Unused C++", tidy: "C++ bug and speed checks (clang-tidy)" };
// What counts as worth a line: sizes from 1 KB (and 0.5%), instruction counts from 1%; over 2% is flagged.
const MIN_BYTES = 1024;
const MIN_SHARE = 0.005;
const MIN_INSTR = 0.01;
const FLAG_INSTR = 0.02;

const [cmd, ...args] = process.argv.slice(2);
const sha = (process.env.GITHUB_SHA ?? git("rev-parse", "HEAD")).slice(0, 7);

function git(...a) {
  try { return execFileSync("git", a, { cwd: ROOT, encoding: "utf8" }).trim(); } catch { return "local"; }
}
const write = (file, data) => { mkdirSync(dirname(resolve(file)), { recursive: true }); writeFileSync(file, JSON.stringify(data, null, 1) + "\n"); };
const kb = (n) => (Math.abs(n) >= 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(2)} MB` : `${(n / 1024).toFixed(Math.abs(n) < 10240 ? 1 : 0)} KB`);
const sizeOf = (p) => (statSync(p).isDirectory() ? readdirSync(p).reduce((s, f) => s + sizeOf(join(p, f)), 0) : statSync(p).size);
const walk = (dir) => readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)]));

// ---------- web: web/dist and the togeda CLI bundle ----------

// A built file's name without Vite's content hash (main-BExnRMK0.js → main.js), so main and the PR line up.
const unhash = (f) => f.replace(/-[A-Za-z0-9_-]{8}(\.[a-z0-9]+)$/, "$1").replace(/\/engine\/[0-9a-f]{12}\//, "/engine/");
function groupOf(f) {
  if (f.endsWith(".wasm")) return "wasm";
  if (/\.(woff2?|ttf|otf)$/.test(f)) return "fonts";
  if (f.endsWith(".css")) return "css";
  if (/\.m?js$/.test(f)) return /worker|worklet/i.test(f) ? "workers" : "js";
  return "other";
}
const GROUPS = { js: "JavaScript", workers: "Workers", wasm: "Wasm", css: "CSS", fonts: "Fonts", other: "Other files" };

function web(out) {
  const dist = join(ROOT, "web/dist");
  if (!existsSync(dist)) throw new Error("no web/dist: run pnpm build in web/ first");
  const files = {};
  for (const p of walk(dist)) {
    const f = relative(dist, p);
    if (f.endsWith(".map")) continue;
    const buf = readFileSync(p);
    const gz = /\.(png|jpe?g|webp|woff2|mp4|zip)$/.test(f) ? buf.length : gzipSync(buf, { level: 9 }).length;
    // Two chunks can share a name (main.js for index.html's entry and for arrange's main.tsx): add them up.
    const k = unhash(f), had = files[k];
    files[k] = { raw: buf.length + (had?.raw ?? 0), gz: gz + (had?.gz ?? 0), group: groupOf(f) };
  }
  const rows = [];
  for (const g of Object.keys(GROUPS)) {
    const list = Object.values(files).filter((x) => x.group === g);
    if (list.length) rows.push({ key: `group:${g}`, label: `${GROUPS[g]} (gzip)`, value: list.reduce((s, x) => s + x.gz, 0), unit: "bytes", main: true });
  }
  rows.push({ key: "total", label: "Whole build (gzip)", value: Object.values(files).reduce((s, x) => s + x.gz, 0), unit: "bytes", main: true });
  for (const [f, x] of Object.entries(files)) rows.push({ key: `file:${f}`, label: f, value: x.gz, unit: "bytes" });

  // The headless togeda CLI: its bundle (built as togeda.mjs builds it) and the Loro it loads in Node.
  const cli = join(ROOT, "web/scripts/headless");
  if (existsSync(join(cli, "togeda.mjs"))) {
    spawnSync(process.execPath, [join(cli, "togeda.mjs"), "help"], { cwd: ROOT, stdio: "ignore" });
    const bundle = join(cli, ".build/togeda.mjs");
    if (existsSync(bundle)) rows.push({ key: "cli:bundle", label: "togeda CLI bundle", value: statSync(bundle).size, unit: "bytes", main: true });
    try {
      const loro = join(dirname(execFileSync(process.execPath, ["-p", "require.resolve('loro-crdt/package.json')"], { cwd: join(ROOT, "web"), encoding: "utf8" }).trim()), "nodejs");
      if (existsSync(loro)) rows.push({ key: "cli:loro", label: "togeda CLI: Loro for Node", value: sizeOf(loro), unit: "bytes", main: true });
    } catch {}
  }
  // Which source files make the chunks (TOGEDA_SIZES from web/vite.config.ts), before minifying.
  const modules = process.env.TOGEDA_SIZES && existsSync(process.env.TOGEDA_SIZES) ? JSON.parse(readFileSync(process.env.TOGEDA_SIZES, "utf8")) : {};
  write(out, { part: "web", sha, rows, modules });
}

// ---------- unused: knip over the workspace ----------

function unused(out) {
  const r = spawnSync("pnpm", ["dlx", "knip@5.88.1", "--no-progress", "--reporter", "json"], { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
  let j;
  try { j = JSON.parse(r.stdout); } catch { throw new Error(`knip gave no report:\n${r.stderr.slice(-2000)}`); }
  const KIND = { dependencies: "package nobody imports", devDependencies: "dev package nobody uses", optionalPeerDependencies: "optional peer nobody uses", unlisted: "package used but not in package.json", binaries: "command not in any package", unresolved: "import that doesn't resolve", exports: "export nobody uses", nsExports: "export nobody uses", types: "type nobody uses", nsTypes: "type nobody uses", enumMembers: "enum member nobody uses", classMembers: "class member nobody uses", duplicates: "exported twice" };
  const items = (j.files ?? []).map((f) => ({ key: `file:${f}`, where: f, what: "file nothing imports" }));
  for (const i of j.issues ?? []) {
    for (const [k, v] of Object.entries(i)) {
      if (!KIND[k]) continue;
      const list = Array.isArray(v) ? v : Object.values(v ?? {}).flat();
      for (const x of list) {
        const name = Array.isArray(x) ? x.map((y) => y.name).join(" = ") : x.name;
        items.push({ key: `${k}:${i.file}:${name}`, where: `${i.file} · ${name}`, what: KIND[k] });
      }
    }
  }
  write(out, { part: "unused", sha, items });
}

// ---------- rust: cargo machete in services/ ----------

function rust(out) {
  const r = spawnSync("cargo", ["machete"], { cwd: join(ROOT, "services"), encoding: "utf8" });
  if (r.error) throw new Error(`cargo machete didn't run: ${r.error.message}`);
  // "<crate> -- <path>/Cargo.toml:" then one indented line per unused crate.
  const items = [];
  let crate = null;
  for (const line of (r.stdout ?? "").split("\n")) {
    const head = line.match(/^(\S+) -- (.+Cargo\.toml):?$/);
    if (head) { crate = relative(ROOT, resolve(join(ROOT, "services"), head[2])).replace(/\/Cargo\.toml$/, "") || head[1]; continue; }
    const dep = line.match(/^\t(\S+)\s*$/);
    if (crate && dep) items.push({ key: `${crate}:${dep[1]}`, where: `${crate} · ${dep[1]}`, what: "dependency never used" });
  }
  write(out, { part: "rust", sha, items });
}

// ---------- native: togeda-render's size, the headless togeda counted ----------

// Instructions a run takes, under valgrind (no cache model): the same on every run within about 0.01%,
// where a shared runner's time varies 10 to 20%.
function counted(bin, argv, env = {}) {
  const outFile = join(tmpdir(), `cg-${process.pid}-${Math.random().toString(36).slice(2)}`);
  const r = spawnSync("valgrind", ["--tool=cachegrind", "--cache-sim=no", "--smc-check=all-non-file", `--cachegrind-out-file=${outFile}`, bin, ...argv], { encoding: "utf8", env: { ...process.env, ...env }, maxBuffer: 64 << 20 });
  if (r.status !== 0) throw new Error(`${basename(bin)} ${argv.join(" ")} failed under valgrind:\n${(r.stderr ?? "").slice(-3000)}`);
  const summary = readFileSync(outFile, "utf8").match(/^summary:\s+(\d+)/m);
  rmSync(outFile, { force: true });
  if (!summary) throw new Error("no cachegrind summary");
  return { instr: Number(summary[1]), stdout: r.stdout };
}

// A WAV of seeded noise under a slow sine: the same bytes on every run.
function wav(path, seconds, seed) {
  const rate = 48000, n = rate * seconds, data = Buffer.alloc(n * 4);
  let s = seed >>> 0;
  for (let i = 0; i < n; i++) {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    const v = Math.round(((s / 2 ** 32 - 0.5) * 0.2 + 0.4 * Math.sin((2 * Math.PI * (110 + seed * 7) * i) / rate)) * 32767);
    data.writeInt16LE(v, i * 4), data.writeInt16LE(v, i * 4 + 2);
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0), h.writeUInt32LE(36 + data.length, 4), h.write("WAVEfmt ", 8), h.writeUInt32LE(16, 16), h.writeUInt16LE(1, 20), h.writeUInt16LE(2, 22);
  h.writeUInt32LE(rate, 24), h.writeUInt32LE(rate * 4, 28), h.writeUInt16LE(4, 32), h.writeUInt16LE(16, 34), h.write("data", 36), h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

function native(out, renderBin) {
  const render = resolve(renderBin ?? join(ROOT, "build-bridge/togeda-render"));
  if (!existsSync(render)) throw new Error(`no togeda-render at ${render}`);
  const rows = [];
  const stripped = join(tmpdir(), `togeda-render-stripped-${process.pid}`);
  copyFileSync(render, stripped);
  spawnSync("strip", [stripped]);
  rows.push({ key: "size:togeda-render", label: "togeda-render (stripped)", value: statSync(stripped).size, unit: "bytes", main: true });
  // Functions by size (nm), for which ones grew.
  const symbols = {};
  const nm = spawnSync("nm", ["-C", "-S", "--size-sort", render], { encoding: "utf8", maxBuffer: 256 << 20 });
  for (const line of (nm.stdout ?? "").split("\n")) {
    const m = line.match(/^[0-9a-f]+ ([0-9a-f]+) [tTwW] (.+)$/);
    // The function's name without its parameters ("(anonymous namespace)" kept out of the way).
    const name = m && m[2].replace(/\(anonymous namespace\)/g, "{anon}").replace(/\(.*$/, "");
    if (m) symbols[name] = (symbols[name] ?? 0) + parseInt(m[1], 16);
  }
  rmSync(stripped, { force: true });

  // The headless togeda on a fixed project: 8 tracks × 20 s, then a few edits and a bounce, each counted.
  const togeda = join(ROOT, "web/scripts/headless/togeda.mjs");
  if (existsSync(togeda)) {
    const work = mkdtempSync(join(tmpdir(), "togeda-bench-"));
    const proj = join(work, "Bench");
    const sounds = [];
    for (let i = 0; i < 8; i++) { const f = join(work, `track ${i + 1}.wav`); wav(f, 20, i + 1); sounds.push(f); }
    const run = (a) => execFileSync(process.execPath, [togeda, ...a], { cwd: ROOT, encoding: "utf8", env: { ...process.env, TOGEDA_RENDER: render } });
    run(["help"]); // bundles once, outside the counts
    run(["new", proj, "--name", "Bench"]);
    run(["import", proj, ...sounds]);
    const clips = [...run(["info", proj]).matchAll(/#(\S+)/g)].map((m) => `#${m[1]}`);
    // V8 in predictable mode (one thread, fixed seeds): without it, background compiling and GC make
    // a run's count vary by up to 8%; with it, by under 0.001%.
    const node = process.execPath;
    const v8 = ["--predictable", "--random-seed=1", "--hash-seed=1"];
    const steps = [
      ["info", "togeda info (8 tracks)", ["info", proj]],
      ["mix", "togeda mix", ["mix", proj, "2", "--volume", "-4", "--pan", "0.2"]],
      ["split", "togeda split 8 clips", ["split", proj, ...clips, "--at", "3"]],
      ["fade", "togeda fade", ["fade", proj, clips[0], "--in", "0.5", "--out", "1"]],
    ];
    // Starting Node and loading the bundle is most of each run (about 1 G): counted once on its own,
    // and each command without it, so a slower edit shows as its own change.
    const start = counted(node, [...v8, togeda, "help"]).instr;
    rows.push({ key: "instr:start", label: "togeda start (Node + bundle load)", value: start, unit: "instr", main: true });
    for (const [key, label, a] of steps) rows.push({ key: `instr:${key}`, label: `${label}, after start`, value: counted(node, [...v8, togeda, ...a], { TOGEDA_RENDER: render }).instr - start, unit: "instr", main: true });
    // The bounce: togeda-render itself counted (the Node side is the same as info's), through a stand-in that runs it under valgrind.
    const wrap = join(work, "render-counted.sh");
    const countFile = join(work, "render.count");
    writeFileSync(wrap, `#!/bin/sh\nexec valgrind --tool=cachegrind --cache-sim=no --cachegrind-out-file="${countFile}" "${render}" "$@" 2>/dev/null\n`, { mode: 0o755 });
    execFileSync(process.execPath, [togeda, "bounce", proj], { cwd: ROOT, encoding: "utf8", env: { ...process.env, TOGEDA_RENDER: wrap } });
    const bounceInstr = Number(readFileSync(countFile, "utf8").match(/^summary:\s+(\d+)/m)?.[1]);
    if (bounceInstr) rows.push({ key: "instr:bounce", label: "togeda-render: bounce 8 tracks × 20 s", value: bounceInstr, unit: "instr", main: true });
    rmSync(work, { recursive: true, force: true });
  }
  write(out, { part: "native", sha, rows, symbols });
}

// ---------- cpp: functions in engine/ and bridge/ nothing links ----------

// Every function in its own section (-ffunction-sections, -O0 so nothing is inlined away), each link
// drops the sections nothing reaches (--gc-sections) and prints its map (-M): a function of ours that
// no executable of the engine's or the app's Linux build keeps is unused. Tests count as users. Code
// that only the Wasm, Mac or Windows builds call isn't built here, so a function whose name is
// written more than twice in engine/ or bridge/ is left out (it may be called from there).
function cpp(out) {
  const work = join(ROOT, "build-unused");
  const flags = "-O0 -ffunction-sections -fdata-sections";
  const builds = [["engine", join(work, "engine")], ["bridge", join(work, "bridge")]];
  const used = new Set();
  const objects = new Map(); // object path → { source, dir }
  for (const [part, dir] of builds) {
    execFileSync("cmake", ["-S", join(ROOT, part), "-B", dir, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=", `-DCMAKE_CXX_FLAGS=${flags}`, `-DCMAKE_C_FLAGS=${flags}`, "-DCMAKE_EXE_LINKER_FLAGS=-Wl,--gc-sections -Wl,-M", "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON"], { stdio: "ignore" });
    // Each link prints its map; read the kept input sections out of the build's output.
    const log = join(work, `${part}.log`);
    spawnSync("sh", ["-c", `cmake --build "${dir}" > "${log}" 2>&1`]);
    const text = readFileSync(log, "utf8");
    let inMap = false, pending = null;
    for (const line of text.split("\n")) {
      if (line.startsWith("Discarded input sections")) { inMap = false; continue; }
      if (line.startsWith("Linker script and memory map")) { inMap = true; continue; }
      if (!inMap) continue;
      const one = line.match(/^ (\.text\.\S+)\s+0x[0-9a-f]+\s+0x[0-9a-f]+\s+(\S.*)$/);
      if (one) { used.add(`${one[2]}|${one[1]}`); pending = null; continue; }
      const head = line.match(/^ (\.text\.\S+)$/);
      if (head) { pending = head[1]; continue; }
      const tail = pending && line.match(/^\s+0x[0-9a-f]+\s+0x[0-9a-f]+\s+(\S.*)$/);
      if (tail) used.add(`${tail[1]}|${pending}`);
      pending = null;
    }
    // Our own objects (not fetched libraries, not tests): engine/src, bridge/src and tools.
    for (const o of walk(dir).filter((f) => f.endsWith(".o") && f.includes("/CMakeFiles/") && !f.includes("/_deps/"))) {
      const rel = relative(dir, o);
      const m = rel.match(/^(?:(engine)\/)?CMakeFiles\/([^/]+)\.dir\/(.+)\.o$/);
      if (!m) continue;
      const source = `${m[1] ? "engine" : part}/${m[3]}`;
      if (!/\/(src|tools)\//.test(source) || /\/tests?\//.test(source)) continue;
      objects.set(o, { source, rel, lib: m[2], base: basename(rel) });
    }
  }
  // A map names an archive's member as lib<target>.a(<file>.o), and an executable's own object by path.
  const keyOf = (o) => [`${o.rel}`, `lib${o.lib}.a(${o.base})`, `engine/lib${o.lib}.a(${o.base})`];
  const usedBy = (o, section) => keyOf(o).some((k) => used.has(`${k}|${section}`)) || [...used].some((u) => u.endsWith(`|${section}`) && u.includes(o.base));
  const byName = new Map();
  for (const [file, o] of objects) {
    const r = spawnSync("readelf", ["-SW", file], { encoding: "utf8", maxBuffer: 64 << 20 });
    // Only functions of our own: templates and inline functions sit in COMDAT groups (flag G), one copy
    // kept for the whole link from whichever object came first, so their other copies aren't "unused".
    for (const m of (r.stdout ?? "").matchAll(/\] (\.text\.\S+)\s+PROGBITS\s+\S+\s+\S+\s+\S+\s+\S+\s+([A-Z]*)\s/g)) {
      const section = m[1];
      if (m[2].includes("G")) continue;
      if (/^\.text\.(unlikely|startup|hot|exit)\b/.test(section) || usedBy(o, section)) continue;
      byName.set(section.slice(6), o.source);
    }
  }
  const mangled = [...byName.keys()];
  const names = mangled.length ? execFileSync("c++filt", { input: mangled.join("\n"), encoding: "utf8", maxBuffer: 64 << 20 }).trim().split("\n") : [];
  // Every text file of engine/ and bridge/ but fetched code, once, for the name check.
  const texts = ["engine", "bridge"].flatMap((d) => walk(join(ROOT, d)).filter((f) => /\.(c|cc|cpp|h|hpp|mm|m|js|mjs|ts)$/.test(f))).map((f) => [relative(ROOT, f), readFileSync(f, "utf8")]);
  const items = [];
  mangled.forEach((sym, i) => {
    const full = names[i].replace(/\(anonymous namespace\)/g, "{anon}");
    const short = full.replace(/\(.*$/, "").split("::").pop().replace(/[<\[].*$/, "");
    const source = byName.get(sym);
    if (/\b(std|__gnu_cxx|nlohmann)::/.test(full)) return; // library templates made for our types
    if (!short || /^(operator|~|_)/.test(short) || /\[(clone|abi)/.test(full) || /^(typeinfo|vtable|non-virtual thunk|guard variable)/.test(full)) return;
    // Its name written more than twice (its definition and one declaration) anywhere in engine/ or
    // bridge/ means something may call it: a build this one doesn't make, or another overload.
    const word = new RegExp(`\\b${short.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`, "g");
    let seen = 0;
    for (const [f, t] of texts) {
      const n = (t.match(word) ?? []).length;
      if (n && f.includes("/third_party/")) return; // a vendored library's (dr_libs in decode.cpp): not ours to trim
      if ((seen += n) > 2) return;
    }
    items.push({ key: `${source}:${full.replace(/\(.*$/, "")}`, where: `${source} · ${full.replace(/\(.*$/, "")}`, what: "function nothing calls" });
  });
  const seen = new Set();
  write(out, { part: "cpp", sha, items: items.filter((i) => !seen.has(i.key) && seen.add(i.key)).sort((a, b) => a.key.localeCompare(b.key)) });
}

// ---------- tidy: clang-tidy on our own C++ ----------

// Bug, speed and threading checks only, never style (Leo 2026-11-28, C++ check 2). Left out:
// checks that flag code on purpose here (swappable parameters, narrowing in DSP math, switch
// defaults, enum sizes). Lines aren't in the key, so moving code doesn't make it "new".
const TIDY_CHECKS = [
  "-*", "bugprone-*", "performance-*", "concurrency-*",
  "-bugprone-easily-swappable-parameters", "-bugprone-narrowing-conversions", "-bugprone-implicit-widening-of-multiplication-result",
  "-bugprone-switch-missing-default-case", "-performance-enum-size", "-bugprone-branch-clone", "-bugprone-integer-division",
  "-performance-avoid-endl", "-concurrency-mt-unsafe",
].join(",");

async function tidy(out) {
  const work = join(ROOT, "build-unused");
  const dbs = [];
  for (const part of ["engine", "bridge"]) {
    const dir = join(work, part);
    if (!existsSync(join(dir, "compile_commands.json")))
      execFileSync("cmake", ["-S", join(ROOT, part), "-B", dir, "-G", "Ninja", "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON"], { stdio: "ignore" });
    dbs.push([dir, JSON.parse(readFileSync(join(dir, "compile_commands.json"), "utf8"))]);
  }
  // Our own sources, each once (the bridge's build has the engine's too): no tests, vendored or fetched code.
  const files = new Map();
  for (const [dir, db] of dbs)
    for (const e of db) {
      const f = relative(ROOT, resolve(e.directory, e.file));
      if (/^(engine|bridge)\/(src|tools)\//.test(f) && !/third_party|_deps|\/tests?\//.test(f) && !files.has(f)) files.set(f, dir);
    }
  const items = [];
  const queue = [...files];
  const run = async () => {
    for (let next; (next = queue.shift()); ) {
      const [f, dir] = next;
      const r = await new Promise((ok) => {
        const p = spawn("clang-tidy", ["-p", dir, `--checks=${TIDY_CHECKS}`, "--quiet", join(ROOT, f)], { stdio: ["ignore", "pipe", "ignore"] });
        let o = "";
        p.stdout.on("data", (d) => (o += d));
        p.on("close", () => ok(o));
      });
      for (const m of r.matchAll(/^(\S+?):(\d+):\d+: warning: (.+?) \[([\w.,-]+)\]$/gm)) {
        const where = relative(ROOT, m[1]);
        if (!/^(engine|bridge)\//.test(where) || /third_party|_deps/.test(where)) continue;
        const text = m[3].replace(/'/g, "`");
        items.push({ key: `${where}:${m[4]}:${text}`, where: `${where}:${m[2]}`, what: `${m[4]}: ${text}` });
      }
    }
  };
  await Promise.all(Array.from({ length: Math.max(2, (await import("node:os")).cpus().length) }, run));
  const seen = new Set();
  write(out, { part: "tidy", sha, items: items.filter((i) => !seen.has(i.key) && seen.add(i.key)).sort((a, b) => a.key.localeCompare(b.key)) });
}

// ---------- baseline: main's last run of a part ----------

// The newest successful run on main that kept optimize-<part> (artifacts stay 90 days). A job runs on
// main only when its part changed, so that is main's latest build of the part.
function baseline(part, out) {
  const repo = process.env.GITHUB_REPOSITORY;
  if (!repo || !process.env.GH_TOKEN) return console.log("no GITHUB_REPOSITORY/GH_TOKEN: no main numbers");
  const gh = (...a) => execFileSync("gh", a, { encoding: "utf8" });
  const list = JSON.parse(gh("api", `repos/${repo}/actions/artifacts?name=optimize-${part}&per_page=30`)).artifacts ?? [];
  const onMain = list.filter((a) => !a.expired && a.workflow_run?.head_branch === "main").sort((a, b) => b.created_at.localeCompare(a.created_at));
  for (const a of onMain) {
    const dir = mkdtempSync(join(tmpdir(), "optimize-base-"));
    const r = spawnSync("gh", ["run", "download", String(a.workflow_run.id), "-R", repo, "-n", `optimize-${part}`, "-D", dir], { encoding: "utf8" });
    const f = join(dir, `${part}.json`);
    if (r.status === 0 && existsSync(f)) {
      mkdirSync(dirname(resolve(out)), { recursive: true });
      copyFileSync(f, out);
      for (const extra of readdirSync(dir)) if (extra !== `${part}.json`) copyFileSync(join(dir, extra), join(dirname(resolve(out)), extra));
      return console.log(`main's ${part} from run ${a.workflow_run.id}`);
    }
  }
  console.log(`no main run kept optimize-${part} yet`);
}

// ---------- report: one section of the PR comment ----------

const pct = (a, b) => (b ? (a - b) / b : 0);
function changeText(r, base) {
  const d = r.value - base;
  if (r.unit === "bytes") return `${d > 0 ? "+" : "−"}${kb(Math.abs(d))}`;
  const p = pct(r.value, base) * 100;
  return `${p > 0 ? "+" : "−"}${Math.abs(p).toFixed(1)}%`;
}
const valueText = (r, v) => (r.unit === "bytes" ? kb(v) : `${(v / 1e9).toFixed(v < 1e9 ? 3 : 2)} G`);
const worth = (r, base) => (r.unit === "bytes" ? Math.abs(r.value - base) >= MIN_BYTES && Math.abs(pct(r.value, base)) >= MIN_SHARE : Math.abs(pct(r.value, base)) >= MIN_INSTR);
const mark = (r, base) => (r.value > base ? (r.unit === "instr" && pct(r.value, base) >= FLAG_INSTR ? " ⚠️" : "") : r.value < base ? " ✓" : "");

function growth(now = {}, before = {}, label, min = MIN_BYTES) {
  const d = Object.keys({ ...now, ...before }).map((k) => [k, (now[k] ?? 0) - (before[k] ?? 0)]).filter(([, v]) => Math.abs(v) >= min).sort((a, b) => b[1] - a[1]);
  const up = d.filter(([, v]) => v > 0).slice(0, 5), down = d.filter(([, v]) => v < 0).slice(-3).reverse();
  if (!up.length && !down.length) return "";
  const f = ([k, v]) => `\`${k}\` ${v > 0 ? "+" : "−"}${kb(Math.abs(v))}`;
  return `\n${label}: ${[...up, ...down].map(f).join(", ")}.\n`;
}

function section(part, pr, base) {
  const title = PARTS[part];
  if (pr.error) return `**${title}**: couldn't measure (${pr.error.split("\n")[0]}).`;
  if (!base) return `**${title}**: no main numbers yet (main keeps them from its next run of this part).${pr.items ? ` Today: ${pr.items.length} found.` : ""}`;
  if (pr.items) {
    const had = new Set(base.items.map((i) => i.key)), has = new Set(pr.items.map((i) => i.key));
    const added = pr.items.filter((i) => !had.has(i.key)), gone = base.items.filter((i) => !has.has(i.key));
    if (!added.length) return `**${title}**: nothing new${gone.length ? `, ${gone.length} removed ✓` : ""} (${pr.items.length} in all).`;
    return [`**${title}**: ${added.length} new in this PR${gone.length ? `, ${gone.length} removed` : ""}.`, "", "| Where | What |", "|---|---|", ...added.slice(0, 30).map((i) => `| \`${i.where}\` | ${i.what} |`), added.length > 30 ? `\n…and ${added.length - 30} more.` : ""].join("\n");
  }
  const before = new Map(base.rows.map((r) => [r.key, r.value]));
  const changed = pr.rows.filter((r) => before.has(r.key) && worth(r, before.get(r.key)));
  const fresh = pr.rows.filter((r) => !before.has(r.key) && r.main);
  const mains = changed.filter((r) => r.main), files = changed.filter((r) => !r.main);
  if (!changed.length && !fresh.length) return `**${title}**: no change worth a line (sizes ${kb(MIN_BYTES)}, counts ${MIN_INSTR * 100}%).`;
  const lines = [`**${title}**`, "", "| | main | this PR | change |", "|---|--:|--:|--:|"];
  for (const r of mains) lines.push(`| ${r.label} | ${valueText(r, before.get(r.key))} | ${valueText(r, r.value)} | ${changeText(r, before.get(r.key))}${mark(r, before.get(r.key))} |`);
  for (const r of fresh) lines.push(`| ${r.label} | | ${valueText(r, r.value)} | new |`);
  if (files.length) {
    lines.push("", `<details><summary>${files.length} built file${files.length > 1 ? "s" : ""} changed</summary>`, "", "| File | main | this PR | change |", "|---|--:|--:|--:|");
    for (const r of files.sort((a, b) => Math.abs(b.value - before.get(b.key)) - Math.abs(a.value - before.get(a.key))).slice(0, 25))
      lines.push(`| \`${r.label}\` | ${kb(before.get(r.key))} | ${kb(r.value)} | ${changeText(r, before.get(r.key))} |`);
    lines.push("", "</details>");
  }
  const gone = base.rows.filter((r) => !pr.rows.some((x) => x.key === r.key) && !r.key.startsWith("file:"));
  for (const r of gone) lines.push(`| ${r.label} | ${valueText(r, r.value)} | | gone |`);
  if (pr.modules) lines.push(growth(pr.modules, base.modules, "Source files that changed most (before minifying)"));
  if (pr.symbols) lines.push(growth(pr.symbols, base.symbols, "togeda-render functions that changed most", 256));
  return lines.join("\n");
}

async function report(part, prFile, baseFile) {
  if (!PARTS[part]) throw new Error(`unknown part ${part}`);
  const pr = existsSync(prFile) ? JSON.parse(readFileSync(prFile, "utf8")) : { error: `no ${basename(prFile)}: the measuring step failed` };
  const base = baseFile && existsSync(baseFile) ? JSON.parse(readFileSync(baseFile, "utf8")) : null;
  const body = section(part, pr, base).trim();
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${body}\n`);
  const event = process.env.GITHUB_EVENT_PATH && existsSync(process.env.GITHUB_EVENT_PATH) ? JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, "utf8")) : {};
  const number = event.pull_request?.number;
  if (!number || !process.env.GITHUB_TOKEN) return console.log(body);
  await upsert(number, part, body, base?.sha);
}

// One comment for every part: each job edits only its own section. Jobs ending at the same time can
// each read the old comment or each make one, so the oldest marked comment is the one kept: a job
// folds every newer one into it, deletes those, and checks its own section stuck before it stops.
async function upsert(number, part, body, mainSha) {
  const api = `${process.env.GITHUB_API_URL ?? "https://api.github.com"}/repos/${process.env.GITHUB_REPOSITORY}`;
  const headers = { authorization: `Bearer ${process.env.GITHUB_TOKEN}`, accept: "application/vnd.github+json", "content-type": "application/json" };
  const call = async (url, init) => {
    const r = await fetch(url, { headers, ...init });
    const text = await r.text();
    if (!r.ok) throw new Error(`${init?.method ?? "GET"} ${url}: ${r.status} ${text}`);
    return text ? JSON.parse(text) : {};
  };
  const marked = async () => {
    const all = [];
    for (let page = 1; page < 20; page++) {
      const got = await call(`${api}/issues/${number}/comments?per_page=100&page=${page}`);
      all.push(...got);
      if (got.length < 100) break;
    }
    return all.filter((c) => c.body?.startsWith(MARK)).sort((a, b) => a.id - b.id);
  };
  const sections = (text) => Object.fromEntries([...(text ?? "").matchAll(/<!-- part:(\w+) -->\n[\s\S]*?\n<!-- \/part:\1 -->/g)].map((m) => [m[1], m[0]]));
  const block = `<!-- part:${part} -->\n${body}\n<!-- /part:${part} -->`;
  const head = `${MARK}\n### Could this PR be lighter?\nEach part against main's last build of it${mainSha ? ` (latest ${mainSha})` : ""}. Advice only: CI doesn't fail on it. Updated on every push.\n`;
  const pause = () => new Promise((r) => setTimeout(r, 1000 + Math.random() * 2500));
  for (let attempt = 0; attempt < 6; attempt++) {
    try {
      const list = await marked();
      if (!list.length) {
        await call(`${api}/issues/${number}/comments`, { method: "POST", body: JSON.stringify({ body: `${head}\n\n${block}` }) });
        await pause();
        continue;
      }
      const [keep, ...newer] = list;
      const parts = sections(keep.body);
      for (const c of newer) for (const [k, v] of Object.entries(sections(c.body))) parts[k] ??= v;
      if (keep.body.includes(block) && !newer.length) return console.log(`PR comment ${keep.html_url ?? keep.id}`);
      parts[part] = block;
      const text = [head, ...Object.keys(PARTS).filter((p) => parts[p]).map((p) => parts[p])].join("\n\n");
      await call(`${api}/issues/comments/${keep.id}`, { method: "PATCH", body: JSON.stringify({ body: text }) });
      for (const c of newer) await fetch(`${api}/issues/comments/${c.id}`, { method: "DELETE", headers });
      await pause();
    } catch (e) {
      console.log(`PR comment, try ${attempt + 1}: ${e?.message ?? e}`);
      await pause();
    }
  }
  console.log("the PR comment kept changing under this job; the run's summary has the section");
}

// ---------- main ----------

const PART_CMDS = { web, unused, rust, native, cpp, tidy };
try {
  if (PART_CMDS[cmd]) {
    try { await PART_CMDS[cmd](...args); } catch (e) { write(args[0], { part: cmd, sha, error: String(e?.message ?? e) }); throw e; }
  } else if (cmd === "baseline") baseline(...args);
  else if (cmd === "report") await report(...args);
  else { console.log(readFileSync(fileURLToPath(import.meta.url), "utf8").split("\n").slice(1, 18).map((l) => l.replace(/^\/\/ ?/, "")).join("\n")); process.exit(cmd ? 1 : 0); }
} catch (e) {
  // Advice only: say what went wrong, never fail the job.
  console.log(`optimize ${cmd}: ${e?.message ?? e}`);
}

// Before `pnpm dev`: is web/public/engine built from the engine as it is
// now? A hash of the engine's sources is kept next to the build
// (public/engine/.engine-hash). When they changed (new commits on main, an
// engine edit) the Wasm is rebuilt with Emscripten if it is here; without
// Emscripten it warns, since an old engine gives "_daw_* is not a function".
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = execFileSync("git", ["rev-parse", "--show-toplevel"], { encoding: "utf8" }).trim();
const out = join(root, "web/public/engine");
const stamp = join(out, ".engine-hash");
const sources = execFileSync("git", ["ls-files", "--", "CMakeLists.txt", "include", "src", "third_party"], { cwd: join(root, "engine"), encoding: "utf8" })
  .split("\n").filter(Boolean);
const hash = createHash("sha256");
for (const f of sources) if (existsSync(join(root, "engine", f))) hash.update(f).update(readFileSync(join(root, "engine", f)));
const now = hash.digest("hex");
const built = existsSync(join(out, "daw_engine.wasm"));
if (built && existsSync(stamp) && readFileSync(stamp, "utf8") === now) process.exit(0);

// `emcc --version` exits 0 when the SDK works (`emcmake --version` prints its usage and exits 1); the build step reports any emcmake failure.
let emcmake = true;
try { execFileSync("emcc", ["--version"], { stdio: "ignore" }); } catch { emcmake = false; }
if (!emcmake) {
  if (!built) {
    console.error("No engine in web/public/engine and no Emscripten to build it: install emsdk 4.0.10, or use pnpm dev:staging (staging's engine).");
    process.exit(1);
  }
  console.warn("warning: the engine changed since web/public/engine was built (or isn't known); without Emscripten it can't be rebuilt here. If the page says \"_daw_* is not a function\", install emsdk 4.0.10 or run node scripts/engine-from-staging.mjs --force.");
  process.exit(0);
}
console.log("engine: sources changed, rebuilding the Wasm (build-wasm)");
const run = (...args) => execFileSync(args[0], args.slice(1), { cwd: root, stdio: "inherit" });
run("emcmake", "cmake", "-S", "engine", "-B", "build-wasm", "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release");
run("cmake", "--build", "build-wasm");
mkdirSync(out, { recursive: true });
for (const n of ["engine", "media", "arrange"]) for (const ext of ["js", "wasm"]) copyFileSync(join(root, `build-wasm/daw_${n}.${ext}`), join(out, `daw_${n}.${ext}`));
writeFileSync(stamp, now);

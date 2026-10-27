// Copies the built engine (WebAssembly) from staging into public/engine, so
// the frontend runs locally without Emscripten. Skips files already there;
// pass --force to refresh them after an engine change lands on staging.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";

const ORIGIN = process.env.STAGING_WEB_ORIGIN ?? "https://browser-daw-staging.pages.dev";
const DIR = new URL("../public/engine/", import.meta.url);
const force = process.argv.includes("--force");
mkdirSync(DIR, { recursive: true });
for (const name of ["engine", "media", "arrange"].flatMap((n) => [`daw_${n}.js`, `daw_${n}.wasm`])) {
  const file = new URL(name, DIR);
  if (existsSync(file) && !force) continue;
  const res = await fetch(`${ORIGIN}/engine/${name}`);
  if (!res.ok) throw new Error(`${name}: ${res.status} from ${ORIGIN}`);
  writeFileSync(file, Buffer.from(await res.arrayBuffer()));
  console.log(`engine: ${name} from staging`);
}

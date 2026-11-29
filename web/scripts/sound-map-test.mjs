// The sound map's kept chains (Leo 2026-11-29, "speed up"): 8 Omnisphere copies stay open on the one plug-in host and
// only their patch changes. The same 16 patches mapped with kept chains and with a new copy each print (--fresh)
// must read alike (tone within a quarter octave, level within 1 dB for 90% of them), and the kept run is faster.
// Mac with Omnisphere only (local-tests); skipped elsewhere. About 3 minutes. Don't run it while a map runs (one host).
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const CLI = fileURLToPath(new URL("./headless/togeda.mjs", import.meta.url));
const LIBS = join(homedir(), ".togeda", "libraries");
const omni = existsSync(join(homedir(), "Library/Application Support/Spectrasonics/STEAM/Omnisphere")) || existsSync("/Library/Application Support/Spectrasonics/STEAM/Omnisphere");
const lib = existsSync(LIBS) ? readdirSync(LIBS).find((f) => f.endsWith(".json") && JSON.parse(readFileSync(join(LIBS, f), "utf8")).name === "Omnisphere") : null;
if (process.platform !== "darwin" || !omni || !lib) { console.log("skip sound-map-test: needs a Mac with Omnisphere and togeda library map Omnisphere"); process.exit(0); }
let failed = 0;
const ok = (c, what) => { console.log(`${c ? "ok  " : "FAIL"} ${what}`); if (!c) failed++; };
const tmp = mkdtempSync(join(tmpdir(), "togeda-soundmap-test-"));
const read = (dir) => Object.fromEntries(readFileSync(join(dir, "sound-map.jsonl"), "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)).filter((r) => !r.error && !r.copyOf).map((r) => [`${r.folder}|${r.name}`, r]));
const map = (name, extra) => {
  const dir = join(tmp, name);
  mkdirSync(dir, { recursive: true }); copyFileSync(join(LIBS, lib), join(dir, lib));
  const t0 = Date.now();
  execFileSync(process.execPath, [CLI, "library", "sound-map", "Omnisphere", "--only", "bowed colors", "--max", "16", ...extra], { encoding: "utf8", env: { ...process.env, TOGEDA_LIBRARIES: dir, TOGEDA_AGENT: "test" } });
  return { rows: read(dir), s: (Date.now() - t0) / 1000 };
};
try {
  const fresh = map("fresh", ["--fresh"]), kept = map("kept", []);
  const keys = Object.keys(fresh.rows).filter((k) => kept.rows[k]);
  ok(keys.length >= 14, `both runs measured the patches (${keys.length} of 16)`);
  const close = (f, d) => keys.filter((k) => typeof fresh.rows[k][f] === "number" && typeof kept.rows[k][f] === "number" && d(fresh.rows[k][f], kept.rows[k][f])).length / keys.length;
  const tone = close("cen", (a, b) => Math.abs(Math.log2(Math.max(1, b) / Math.max(1, a))) <= 0.25), level = close("lufs", (a, b) => Math.abs(a - b) <= 1);
  ok(tone >= 0.9, `kept chains read the tone as a new copy does (${Math.round(tone * 100)}% within a quarter octave)`);
  ok(level >= 0.9, `and the level (${Math.round(level * 100)}% within 1 dB)`);
  ok(kept.s < fresh.s, `kept chains are faster (${kept.s.toFixed(1)} s vs ${fresh.s.toFixed(1)} s for 16)`);
  // The long take (Leo 2026-11-29, "long/atmo presets"): 8 of them again with --long, kept and fresh, read alike.
  const longRun = (name, extra) => { execFileSync(process.execPath, [CLI, "library", "sound-map", "Omnisphere", "--only", "bowed colors", "--long", "--max", "8", ...extra], { encoding: "utf8", env: { ...process.env, TOGEDA_LIBRARIES: join(tmp, name), TOGEDA_AGENT: "test" } }); return read(join(tmp, name)); };
  const lk = longRun("kept", []), lf = longRun("fresh", ["--fresh"]);
  const both = Object.keys(lk).filter((k) => lk[k].long && lf[k]?.long && !lk[k].long.error);
  ok(both.length >= 6, `the long take measured the slow sounds (${both.length} of 8)`);
  const same = both.filter((k) => lk[k].long.evolution === lf[k].long.evolution && Math.abs(lk[k].long.thirds.lv[2] - lf[k].long.thirds.lv[2]) <= 3).length;
  ok(same >= both.length - 1, `kept and fresh long takes agree (${same} of ${both.length}: the same word, the last third within 3 dB)`);
  ok(both.every((k) => Array.isArray(lk[k].long.thirds.cen) && lk[k].long.thirds.cen.length === 3 && typeof lk[k].long.tailMs === "number"), "each long take keeps its thirds and its tail");
  ok(both.every((k) => lk[k].long.every2s?.cen?.length === 10 && lk[k].long.bands?.length === 3 && lk[k].long.tailShape?.shape && lk[k].long.rhythm?.kind), "and its curves every 2 s, bands by third, rhythm and tail shape");
  // The extra pass (Leo 2026-11-29, "add there more data"): every patch's velocity tone, poly, pitch, release, mod wheel, tempo, mono, cost.
  execFileSync(process.execPath, [CLI, "library", "sound-map", "Omnisphere", "--only", "bowed colors", "--extra", "--max", "16"], { encoding: "utf8", env: { ...process.env, TOGEDA_LIBRARIES: join(tmp, "kept"), TOGEDA_AGENT: "test" } });
  const ex = Object.values(read(join(tmp, "kept"))).filter((r) => r.extra && !r.extra.error);
  ok(ex.length >= 14, `the extra pass measured them (${ex.length} of 16)`);
  ok(ex.every((r) => ["poly", "mono"].includes(r.extra.poly.word) && typeof r.extra.releaseMs === "number" && typeof r.extra.monoLossDb === "number" && r.extra.modWheel.word && r.extra.tempo.word), "each has poly, release, mono loss, mod wheel and tempo");
  ok(ex.filter((r) => r.extra.cost?.loadMs > 0 && r.extra.cost?.renderMs > 0).length >= ex.length / 2, "and its cost: load and render time");
} finally { rmSync(tmp, { recursive: true, force: true }); }
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

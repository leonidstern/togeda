// Techno bench (Leo 2026-11-29, "do recs" 9-12 on the music perception page): repetitive electronic tracks with a
// known answer, synthesized here (no plug-ins), read by togeda-render's music and headless/taste.ts:
//  - phrases: changes on the 4- and 8-bar lines read as on them, changes between the lines as off; a loop that never
//    changes has no changes and one long run.
//  - break routine: a breakdown with a riser into a drop on bar 41 is found there, built, on the line, with the low
//    end back by 12 dB or more; the same drop on bar 44 is off the line; a song with no breakdown has no drop.
//  - low end timing: a kick and bass 12 ms loose against tight hats is flagged; the tight one isn't, nor one that
//    sits 25 ms later after the drop (another kick, a sidechained bass).
//  - club level and very low bass (headless/hearing.ts): a 30 Hz sub reads as very low bass, a 70 Hz bass alone
//    doesn't; on a club system the low end weighs more than at 80 dB.
//   node web/scripts/techno-bench.mjs      (SHOW=1 prints each case's lines)
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";
const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..", "..");
const BIN = process.env.TOGEDA_RENDER ?? ["build-bridge", "build", "build/Release"].map((d) => join(ROOT, d, "togeda-render")).find((p) => existsSync(p));
const DIR = mkdtempSync(join(tmpdir(), "techno-bench-"));
const { build } = createRequire(createRequire(join(ROOT, "web/package.json")).resolve("vite"))("esbuild");
const load = async (src, name) => { const out = join(DIR, `${name}.mjs`); await build({ entryPoints: [join(ROOT, src)], bundle: true, format: "esm", platform: "node", outfile: out, logLevel: "error" }); return import(pathToFileURL(out).href); };
const T = await load("web/scripts/headless/taste.ts", "taste"), H = await load("web/scripts/headless/hearing.ts", "hearing"), S = await load("web/scripts/headless/spectrum.ts", "spectrum");

let failed = 0;
const ok = (what, cond, got) => { console.log(`${cond ? "ok  " : "FAIL"} ${what}${got !== undefined ? `  (${got})` : ""}`); if (!cond) failed++; };
const R = 48000, BPM = 128, BEAT = 60 / BPM, BAR = 4 * BEAT;
let seed = 5; const rnd = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 2 ** 32) * 2 - 1;
// Half a second of silence first, so the first kick is heard as the first downbeat.
const at = (bar, beat = 0, ms = 0) => Math.round((0.5 + (bar - 1) * BAR + beat * BEAT + ms / 1000) * R);
function kick(o, i, amp = 0.8) { const n = Math.min(o.length - i, R * 0.3); for (let k = 0; k < n; k++) { const t = k / R, f = 45 + 110 * Math.exp(-t * 35); o[i + k] += Math.sin(2 * Math.PI * f * t) * Math.exp(-t * 9) * amp; } }
function bass(o, i, hz = 55, amp = 0.25, len = BEAT * 0.4) { const n = Math.min(o.length - i, Math.round((len + 0.05) * R)); for (let k = 0; k < n; k++) { const t = k / R, e = Math.min(1, t / 0.003) * (t < len ? 1 : Math.exp(-(t - len) * 60)); o[i + k] += (Math.sin(2 * Math.PI * hz * t) + 0.3 * Math.sin(4 * Math.PI * hz * t)) * e * amp; } }
function noise(o, i, amp, decay, len = 0.2) { const n = Math.min(o.length - i, Math.round(len * R)); let p = 0, h = 0; for (let k = 0; k < n; k++) { const x = rnd(); h = 0.9 * (h + x - p); p = x; o[i + k] += h * amp * Math.exp(-(k / R) * decay); } }
function pad(o, i, len, amp = 0.04) { const n = Math.min(o.length - i, Math.round(len * R)); for (let k = 0; k < n; k++) { const t = k / R; let v = 0; for (const hz of [220, 261.6, 329.6]) for (let h = 1; h <= 6; h++) v += Math.sin(2 * Math.PI * hz * h * t) / h; o[i + k] += v * amp * Math.min(1, t / 0.3); } }
function wav(path, x) {
  const n = x.length, b = Buffer.alloc(44 + n * 8);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 8, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(3, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(R, 24); b.writeUInt32LE(R * 8, 28); b.writeUInt16LE(8, 32); b.writeUInt16LE(32, 34); b.write("data", 36); b.writeUInt32LE(n * 8, 40);
  for (let i = 0; i < n; i++) { const v = Math.max(-1, Math.min(1, x[i])); b.writeFloatLE(v, 44 + i * 8); b.writeFloatLE(v, 48 + i * 8); }
  writeFileSync(path, b);
}

/**
 * A 64-bar track at 128 BPM. `plan` says from which bar each part plays (an 8-bar grid by default), the breakdown's
 * bars (kick and bass out, a noise riser through its last 4 bars) and how loose the kick and bass are (ms).
 */
function track({ hats = 9, bassAt = 17, clap = 25, breakdown = [33, 40], hatsOut = 57, loose = 0, still = false, bars = 64, later = 0 }) {
  const o = new Float32Array(at(bars + 1) + R);
  for (let b = 1; b <= bars; b++) {
    // `later`: from the drop on, the kick and bass sit that many ms late (another kick, a sidechained bass): not loose.
    const jit = () => (loose ? rnd() * loose : 0) + (b > (breakdown?.[1] ?? bars) ? later : 0);
    const down = !still && breakdown && b >= breakdown[0] && b <= breakdown[1];
    if (b >= 1 && !down) for (let q = 0; q < 4; q++) kick(o, at(b, q, jit()));
    if ((still || b >= bassAt) && !down) for (let q = 0; q < 4; q++) bass(o, at(b, q + 0.5, jit()));
    if ((still || (b >= hats && b < hatsOut))) for (let q = 0; q < 8; q++) noise(o, at(b, q / 2), q % 2 ? 0.08 : 0.05, 70, 0.05);
    if (!still && b >= clap && !down) for (const q of [1, 3]) noise(o, at(b, q), 0.25, 25);
    if (down) {
      pad(o, at(b), BAR);
      const k = b - (breakdown[1] - 3);
      if (k >= 0) for (let q = 0; q < 16; q++) noise(o, at(b, q / 4), 0.03 * 2 ** (k + q / 16), 4, BEAT / 4);  // a riser: noise doubling each bar
    }
  }
  return o;
}
const read = (name, x) => {
  const f = join(DIR, `${name}.wav`); wav(f, x);
  const m = JSON.parse(execFileSync(BIN, ["music", f], { encoding: "utf8", maxBuffer: 256 << 20 }));
  const h = T.heardFile(name, m), out = { m, h, ph: T.phrases(h), br: T.breakRoutine(h), lt: T.lowTiming(h) };
  if (process.env.SHOW) console.log(`  ${name}: ${m.bpm} BPM, ${m.bars} bars, first bar at ${m.firstBarAt}s\n    ${out.ph?.line}\n    ${out.br?.line}\n    ${out.lt?.line}`);
  return out;
};

// ---- Club level and very low bass: no togeda-render needed.
const spec = (x) => S.average(S.thirdsPerSecond(x, R));
const sig = (sec, f) => Float32Array.from({ length: Math.round(sec * R) }, (_, i) => f(i / R));
const withSub = H.heardOf(spec(sig(4, (t) => 0.3 * Math.sin(2 * Math.PI * 30 * t) + 0.3 * Math.sin(2 * Math.PI * 70 * t) + 0.05 * Math.sin(2 * Math.PI * 1000 * t))));
const noSub = H.heardOf(spec(sig(4, (t) => 0.3 * Math.sin(2 * Math.PI * 70 * t) + 0.05 * Math.sin(2 * Math.PI * 1000 * t))));
ok("a 30 Hz sub reads as very low bass", withSub.subDb !== null && withSub.subDb > -3, withSub.subDb);
ok("a 70 Hz bass alone has none", noSub.subDb !== null && noSub.subDb < -30, noSub.subDb);
ok("no bass at all: nothing to compare", H.heardOf(spec(sig(4, (t) => 0.1 * Math.sin(2 * Math.PI * 1000 * t)))).subDb === null);
ok("on a club system the low end weighs more", noSub.clubLow > noSub.low + 0.05, `${noSub.clubLow} vs ${noSub.low}`);

if (!BIN) { console.log("skip the rest: no togeda-render (cmake --build build-bridge --target togeda-render)"); process.exit(failed ? 1 : 0); }

// ---- Phrases, the break routine and the low end's timing.
const A = read("on-the-lines", track({}));
ok("changes on the phrase lines read as on them", (A.ph?.onPhrase ?? 0) >= 0.75, A.ph?.onPhrase);
ok("a drop is found on bar 41", A.br?.drops.some((d) => Math.abs(d.bar - 41) <= 1), A.br?.drops.map((d) => d.bar).join(", "));
const d41 = A.br?.drops.find((d) => Math.abs(d.bar - 41) <= 1);
ok("that drop is built up to and on the line", !!d41?.built.length && d41?.onPhrase, d41 && `${d41.built.join(", ")}; on the line ${d41.onPhrase}`);
ok("its low end comes back 12 dB or more", (d41?.lowDb ?? 0) >= 12, d41?.lowDb);
ok("a tight kick and bass aren't flagged", A.lt && !A.lt.loose, A.lt && `${A.lt.lowJitter} ms, top ${A.lt.topJitter}`);

const B = read("off-the-lines", track({ hats: 11, bassAt: 19, clap: 30, breakdown: [36, 43], hatsOut: 59 }));
ok("changes between the lines read as off them", (B.ph?.onPhrase ?? 1) <= 0.4, B.ph?.onPhrase);
const d44 = B.br?.drops.find((d) => Math.abs(d.bar - 44) <= 1);
ok("a drop on bar 44 is off the line", d44 && !d44.onPhrase, d44 && `bar ${d44.bar}`);

const C = read("still", track({ still: true }));
ok("a loop that never changes: no changes, one long run", (C.ph?.changes.length ?? 9) <= 2 && (C.ph?.longestNoChange ?? 0) >= 48, C.ph && `${C.ph.changes.length} changes, longest ${C.ph.longestNoChange}`);
ok("…and no drop", (C.br?.drops.length ?? 0) === 0);

const D = read("loose", track({ loose: 12 }));
ok("a kick and bass 12 ms loose are flagged", D.lt?.loose === true, D.lt && `${D.lt.lowJitter} ms, top ${D.lt.topJitter}`);
const E = read("later-after-the-drop", track({ later: 25 }));
ok("a low end 25 ms later after the drop isn't loose", E.lt && !E.lt.loose, E.lt && `${E.lt.lowJitter} ms, top ${E.lt.topJitter}`);

if (process.env.KEEP) console.log(`kept ${DIR}`); else rmSync(DIR, { recursive: true, force: true });
console.log(failed ? `\n${failed} failed` : "\nall passed");
process.exit(failed ? 1 : 0);

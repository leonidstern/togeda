// Plug-in render torture (Leo 2026-11-28, "heavy on plugins"; VST3 round: "yes"): projects
// made with the agents' `togeda` command line, loaded with real plug-ins
// (the Mac's Apple AUs, always there, plus any of Valhalla's and Michael
// Norris' free ones that are installed) and bounced headless: togeda-render
// for the notes, the headless plug-in host (daw-bridge-headless) for every
// chain. Each WAV is read back: finite, sound where it should be, the tail
// rung out, the same file twice, bypass the same as no plug-ins, automation
// heard, ranges and stems exact, random parameters that don't blow up, and
// several bounces at once.
// Usage: node web/scripts/plugin-torture-test.mjs [--keep]
//   needs build-bridge/togeda-render and build-bridge/daw-bridge-headless, on a Mac

import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const run = promisify(execFile);
const CLI = fileURLToPath(new URL("./headless/togeda.mjs", import.meta.url));
const need = ["togeda-render", "daw-bridge-headless"].map((n) => fileURLToPath(new URL(`../../build-bridge/${n}`, import.meta.url)));
if (process.platform !== "darwin" || need.some((p) => !existsSync(p))) { console.log("needs a Mac with build-bridge/togeda-render and daw-bridge-headless: skipped"); process.exit(0); }
const KEEP = process.argv.includes("--keep");
const ROOT = mkdtempSync(join(tmpdir(), "togeda-plugin-torture-"));

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
const tg = async (...a) => (await run(process.execPath, [CLI, ...a], { maxBuffer: 256 << 20, timeout: 900_000 })).stdout.trim();
const json = async (...a) => {
  const out = JSON.parse(await tg(...a, "--json"));
  if (!out.ok) throw Object.assign(new Error(out.error ?? JSON.stringify(out)), { stderr: out.error ?? JSON.stringify(out) });
  return out.result;
};
let n = 0;
const file = (name, data) => { const p = join(ROOT, `${++n}-${name}.json`); writeFileSync(p, JSON.stringify(data)); return p; };
const project = async (name) => { const p = join(ROOT, name); await tg("new", p); return p; };
const timed = async (f) => { const t0 = performance.now(); const r = await f(); return [r, Math.round(performance.now() - t0)]; };
const errOf = (e) => String(e.stderr ?? e.message).split("\n")[0];

function readWav(path) {
  const b = readFileSync(path);
  let i = 12, fmt = null, data = null;
  while (i + 8 <= b.length) {
    const id = b.toString("ascii", i, i + 4), size = b.readUInt32LE(i + 4);
    if (id === "fmt ") fmt = { format: b.readUInt16LE(i + 8), ch: b.readUInt16LE(i + 10), rate: b.readUInt32LE(i + 12), bits: b.readUInt16LE(i + 22) };
    if (id === "data") data = b.subarray(i + 8, i + 8 + size);
    i += 8 + size + (size & 1);
  }
  const bytes = fmt.bits / 8, frames = Math.floor(data.length / (bytes * fmt.ch)), s = new Float32Array(frames * fmt.ch);
  for (let k = 0; k < frames * fmt.ch; k++) s[k] = fmt.format === 3 ? data.readFloatLE(k * bytes) : fmt.bits === 24 ? data.readIntLE(k * bytes, 3) / 8388608 : data.readInt16LE(k * bytes) / 32768;
  return { ...fmt, frames, s };
}
function level(w, a = 0, b = Infinity) {
  const f0 = Math.max(0, Math.floor(a * w.rate)), f1 = Math.min(w.frames, Math.floor(b * w.rate));
  let peak = 0, sum = 0, bad = 0;
  for (let f = f0; f < f1; f++) for (let c = 0; c < w.ch; c++) {
    const v = w.s[f * w.ch + c];
    if (!Number.isFinite(v)) { bad++; continue; }
    peak = Math.max(peak, Math.abs(v)); sum += v * v;
  }
  return { peak: +peak.toFixed(5), rms: +Math.sqrt(sum / Math.max(1, (f1 - f0) * w.ch)).toFixed(5), bad };
}
const sha = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");
const loud = (l) => l.rms > 1e-4;
// A 24-bit file holds ±1 at most: a chain that blew up shows as a full-scale square, so "sane" is
// finite and not pinned at full scale for long.
function pinned(w) { let k = 0; for (const v of w.s) if (Math.abs(v) > 0.9999) k++; return k / w.s.length; }

// The Apple AUs every Mac has (no network, no licence, no window), and some free ones if they're installed.
const installed = (await tg("plugins")).split("\n");
const has = (name) => installed.some((l) => l.startsWith(`${name}  `));
const APPLE = ["AUDelay", "AUReverb2", "AUDistortion", "AUDynamicsProcessor", "AUMultibandCompressor", "AUNBandEQ", "AUParametricEQ", "AULowpass",
  "AUHipass", "AUBandpass", "AUHighShelfFilter", "AULowShelfFilter", "AUGraphicEQ", "AUPeakLimiter", "AUMatrixReverb", "AUFilter", "AUNewPitch", "AUPitch", "AUSampleDelay"].filter(has);
const FREE = ["ValhallaRoom", "Chorus", "Spectral Freezing", "Spectral Shimmer", "Super Filterbank"].filter(has);
console.log(`  (plug-ins: ${APPLE.length} Apple AUs${FREE.length ? `, ${FREE.join(", ")}` : ""})`);
const ALL = [...APPLE, ...FREE];

const chord = (bars) => file(`chord${bars}`, Array.from({ length: bars }, (_, b) => [57, 60, 64].map((p) => ({ pitch: p, at: b * 4, length: 2, velocity: 100 }))).flat());

try {
  // ---------- 1. Deep: one track through 32 plug-ins ----------
  {
    const p = await project("Deep");
    await tg("midi-track", p, "Keys");
    await tg("midi", p, "Keys", "--at", "1", "--bars", "2", "--file", chord(2));
    for (let i = 0; i < 32; i++) await tg("fx", p, "Keys", "add", ALL[i % ALL.length]);
    const [r, ms] = await timed(() => json("bounce", p, join(ROOT, "deep.wav")));
    const w = readWav(join(ROOT, "deep.wav")), l = level(w);
    ok(`32 plug-ins on one track bounce (${ms} ms), all printed, every sample finite`, r.printed?.length === 32 && l.bad === 0, `${r.printed?.length} printed, ${JSON.stringify(l)}`);
    ok("…with sound, and not pinned at full scale", loud(l) && pinned(w) < 0.01, `${JSON.stringify(l)}, ${(pinned(w) * 100).toFixed(2)}% pinned`);
    const end = level(w, w.frames / w.rate - 0.05);
    ok(`…the tail rings out to near silence (${(w.frames / w.rate).toFixed(1)} s, up to 10 s after 4 s of song)`, w.frames / w.rate <= 4 + 10.05 && end.peak < 0.01, JSON.stringify(end));
  }

  // ---------- 2. Wide: 32 tracks with 4 plug-ins each, and 4 on Main ----------
  {
    const p = await project("Wide");
    const T = 32;
    for (let t = 0; t < T; t++) {
      await tg("midi-track", p, `T${t}`);
      await tg("midi", p, `T${t}`, "--at", String(1 + (t % 4)), "--bars", "1", "--file", file(`w${t}`, [{ pitch: 40 + t, at: 0, length: 2 }]));
      for (let k = 0; k < 4; k++) await tg("fx", p, `T${t}`, "add", ALL[(t * 4 + k) % ALL.length]);
    }
    for (let k = 0; k < 4; k++) await tg("fx", p, "main", "add", ["AUParametricEQ", "AUMultibandCompressor", "AUReverb2", "AUPeakLimiter"].filter(has)[k] ?? APPLE[k]);
    const [r, ms] = await timed(() => json("bounce", p, join(ROOT, "wide.wav")));
    const w = readWav(join(ROOT, "wide.wav")), l = level(w);
    ok(`${T * 4 + 4} plug-ins on ${T} tracks and Main bounce (${ms} ms), finite, with sound`, l.bad === 0 && loud(l) && r.printed?.length === T * 4 + 4, `${r.printed?.length} printed, ${JSON.stringify(l)}`);
    // Every track's stem through its own chain.
    const sdir = join(ROOT, "wide-stems");
    const [, ms2] = await timed(() => json("bounce", p, sdir, "--stems"));
    const stems = readdirSync(sdir).filter((f) => / - T\d+\.wav$/.test(f));
    // A low note through a high-pass, band-pass and shelves can come out very quiet; never exactly nothing.
    const dead = stems.filter((f) => level(readWav(join(sdir, f))).peak === 0);
    ok(`…and as ${stems.length} stems through their chains (${ms2} ms), none empty`, stems.length === T && dead.length === 0, dead.slice(0, 5).join(", "));
  }

  // ---------- 3. Bypass: every plug-in bypassed bounces the same as none ----------
  {
    const dry = await project("Dry"), byp = await project("Bypassed");
    for (const p of [dry, byp]) { await tg("midi-track", p, "Keys"); await tg("midi", p, "Keys", "--at", "1", "--bars", "2", "--file", chord(2)); }
    for (let i = 0; i < 8; i++) { await tg("fx", byp, "Keys", "add", ALL[i % ALL.length]); await tg("fx", byp, "Keys", "bypass", String(i + 1), "on"); }
    await json("bounce", dry, join(ROOT, "dry.wav"), "--tail", "1");
    await json("bounce", byp, join(ROOT, "byp.wav"), "--tail", "1");
    ok("8 bypassed plug-ins bounce to the same file as no plug-ins", sha(join(ROOT, "dry.wav")) === sha(join(ROOT, "byp.wav")));
  }

  // ---------- 4. The same project twice: the same file ----------
  // Apple's AUs (and ValhallaRoom) render the same every time; some free ones (Michael Norris') don't, by design.
  {
    const p = await project("Repeat");
    await tg("midi-track", p, "Keys");
    await tg("midi", p, "Keys", "--at", "1", "--bars", "2", "--file", chord(2));
    const steady = [...APPLE, ...(has("ValhallaRoom") ? ["ValhallaRoom"] : [])];
    for (let i = 0; i < 32; i++) await tg("fx", p, "Keys", "add", steady[i % steady.length]);
    await json("bounce", p, join(ROOT, "rep1.wav"));
    await json("bounce", p, join(ROOT, "rep2.wav"));
    ok("32 of Apple's AUs (and ValhallaRoom) in one chain bounce to the same file twice", sha(join(ROOT, "rep1.wav")) === sha(join(ROOT, "rep2.wav")));
  }

  // ---------- 5. Plug-in automation is heard ----------
  if (has("AULowpass")) {
    const p = await project("Auto");
    await tg("midi-track", p, "Bright");
    await tg("midi", p, "Bright", "--at", "1", "--bars", "4", "--file", file("bright", [{ pitch: "A5", at: 0, length: 16 }, { pitch: "E6", at: 0, length: 16 }]));
    await tg("fx", p, "Bright", "add", "AULowpass");
    // Closed for bars 1-2, open from bar 3 (the cutoff's range is linear in Hz, so a slow ramp opens it almost at once).
    await tg("auto", p, "Bright", "1/0", "1=0", "2.4.4=0", "3=1");
    await json("bounce", p, join(ROOT, "auto.wav"), "--tail", "0");
    const w = readWav(join(ROOT, "auto.wav")), early = level(w, 0.2, 1.8), late = level(w, 6.2, 7.8);
    ok("a lowpass cutoff automated from closed to open: quiet in bar 1, loud in bar 4", late.rms > 3 * early.rms, `bar 1 ${early.rms}, bar 4 ${late.rms}`);
  }

  // ---------- 6. Random parameters on every plug-in: nothing blows up ----------
  {
    let worst = "";
    const clips = [];
    for (let round = 0; round < 6 && !worst; round++) {
      const p = await project(`Rand${round}`);
      await tg("midi-track", p, "Keys");
      await tg("midi", p, "Keys", "--at", "1", "--bars", "2", "--file", chord(2));
      const chain = Array.from({ length: 8 }, (_, i) => ALL[(round * 5 + i * 3) % ALL.length]);
      for (const [i, name] of chain.entries()) {
        await tg("fx", p, "Keys", "add", name);
        for (let k = 0; k < 6; k++) await tg("fx", p, "Keys", "param", String(i + 1), String(k), String(Math.round(Math.random() * 100) / 100)).catch(() => null);
      }
      let r, err = "";
      try { r = await json("bounce", p, join(ROOT, `rand${round}.wav`)); } catch (e) { err = errOf(e); }
      if (err) { worst = `round ${round} (${chain.join(", ")}): ${err}`; break; }
      if (!existsSync(join(ROOT, `rand${round}.wav`))) { worst = `round ${round} (${chain.join(", ")}): no file, though the bounce said ${JSON.stringify(r).slice(0, 200)}`; break; }
      const w = readWav(join(ROOT, `rand${round}.wav`)), l = level(w);
      if (l.bad) worst = `round ${round}: ${l.bad} samples not finite`;
      // Random gains can drive a chain into full scale: that's the file clipping (no limiter on Main, by design), so
      // it's reported, not failed.
      clips.push(`${(pinned(w) * 100).toFixed(0)}%`);
      void r;
    }
    ok(`6 chains of 8 plug-ins with random parameters: every bounce finishes, finite (at full scale: ${clips.join(", ")})`, !worst, worst);
  }

  // ---------- 7. Ranges through plug-ins ----------
  {
    const p = join(ROOT, "Wide");
    let bad = "";
    for (const [a, b] of [[1, 2], [2, 4], [3, 5], [1, 5]]) {
      const out = join(ROOT, `wr${a}-${b}.wav`);
      try { await json("bounce", p, out, "--from", String(a), "--to", String(b)); } catch (e) { bad = `bars ${a}-${b}: ${errOf(e)}`; break; }
      const w = readWav(out), want = (b - a) * 2;
      if (Math.abs(w.frames / w.rate - want) > 0.01) { bad = `bars ${a}-${b}: ${(w.frames / w.rate).toFixed(3)} s, not ${want}`; break; }
      if (level(w).bad) { bad = `bars ${a}-${b}: not finite`; break; }
    }
    ok("ranges through 132 plug-ins: exact lengths (a set --to cuts the tail), finite", !bad, bad);
  }

  // ---------- 8. Four bounces with plug-ins at once ----------
  {
    const ps = await Promise.all(["A", "B", "C", "D"].map(async (x) => {
      const p = await project(`Par${x}`);
      await tg("midi-track", p, "Keys");
      await tg("midi", p, "Keys", "--at", "1", "--bars", "2", "--file", chord(2));
      for (let i = 0; i < 6; i++) await tg("fx", p, "Keys", "add", ALL[(i * 7 + x.charCodeAt(0)) % ALL.length]);
      return p;
    }));
    const [res, ms] = await timed(() => Promise.allSettled(ps.map((p, i) => json("bounce", p, join(ROOT, `par${i}.wav`)))));
    const bad = res.map((r, i) => (r.status === "rejected" ? `${i}: ${errOf(r.reason)}` : !loud(level(readWav(join(ROOT, `par${i}.wav`)))) ? `${i}: silent` : "")).filter(Boolean);
    ok(`4 plug-in bounces at once all finish (${ms} ms) with sound`, bad.length === 0, bad.join("; "));
  }

  // ---------- 9. VST3: whichever of these are installed (Leo 2026-11-28, "yes" to a VST3 round) ----------
  {
    const vst3 = (name) => installed.find((l) => l.startsWith(`${name}  `) && l.includes("  VST3  "))?.split("  ").pop();
    // Plug-ins that render the same every time, and Timeless 3, whose modulation doesn't (heard in the mix, not in the repeat check).
    const STEADY = ["Pro-Q 3", "Pro-C 2", "Saturn 2", "Pro-MB", "MJUC", "KClip Zero"].map((n) => [n, vst3(n)]).filter(([, id]) => id);
    const MOVING = ["Timeless 3"].map((n) => [n, vst3(n)]).filter(([, id]) => id);
    const LIMIT = vst3("Pro-L 2");
    if (!STEADY.length) console.log("  (no VST3 from the list installed: the VST3 round is skipped)");
    else {
      console.log(`  (VST3: ${[...STEADY, ...MOVING].map(([n]) => n).join(", ")}${LIMIT ? ", Pro-L 2 on Main" : ""})`);
      const p = await project("Vst3");
      const T = 8, chain = [...STEADY, ...MOVING];
      for (let t = 0; t < T; t++) {
        await tg("midi-track", p, `V${t}`);
        await tg("midi", p, `V${t}`, "--at", String(1 + (t % 2)), "--bars", "2", "--file", file(`v${t}`, [{ pitch: 40 + t * 3, at: 0, length: 4 }, { pitch: 52 + t * 3, at: 2, length: 2 }]));
        for (const [, id] of chain) await tg("fx", p, `V${t}`, "add", id);
      }
      if (LIMIT) await tg("fx", p, "main", "add", LIMIT);
      const want = T * chain.length + (LIMIT ? 1 : 0);
      const [r, ms] = await timed(() => json("bounce", p, join(ROOT, "vst3.wav")));
      const w = readWav(join(ROOT, "vst3.wav")), l = level(w);
      ok(`${want} VST3 plug-ins on ${T} tracks${LIMIT ? " and Main" : ""} bounce (${ms} ms), all printed, finite, with sound`, r.printed?.length === want && l.bad === 0 && loud(l), `${r.printed?.length} printed, ${JSON.stringify(l)}`);
      const sdir = join(ROOT, "vst3-stems");
      const [, ms2] = await timed(() => json("bounce", p, sdir, "--stems"));
      const empty = readdirSync(sdir).filter((f) => / - V\d+\.wav$/.test(f) && level(readWav(join(sdir, f))).peak === 0);
      ok(`…and as stems (${ms2} ms), none empty`, empty.length === 0, empty.join(", "));
      // The steady ones, twice: the same file.
      const q = await project("Vst3Repeat");
      await tg("midi-track", q, "Keys");
      await tg("midi", q, "Keys", "--at", "1", "--bars", "2", "--file", chord(2));
      for (const [, id] of STEADY) await tg("fx", q, "Keys", "add", id);
      await json("bounce", q, join(ROOT, "v3a.wav"));
      await json("bounce", q, join(ROOT, "v3b.wav"));
      ok(`${STEADY.map(([n]) => n).join(", ")} in one chain bounce to the same file twice`, sha(join(ROOT, "v3a.wav")) === sha(join(ROOT, "v3b.wav")));
      // AU and VST3 in one chain, side by side with others.
      const mx = await project("Mixed");
      for (let t = 0; t < 4; t++) {
        await tg("midi-track", mx, `M${t}`);
        await tg("midi", mx, `M${t}`, "--at", "1", "--bars", "2", "--file", chord(2));
        for (let k = 0; k < 4; k++) await tg("fx", mx, `M${t}`, "add", k % 2 ? STEADY[(t + k) % STEADY.length][1] : APPLE[(t * 4 + k) % APPLE.length]);
      }
      const [rm, ms3] = await timed(() => json("bounce", mx, join(ROOT, "mixed.wav")));
      const lm = level(readWav(join(ROOT, "mixed.wav")));
      ok(`AU and VST3 mixed in 4 chains of 4 bounce (${ms3} ms), all printed, finite, with sound`, rm.printed?.length === 16 && lm.bad === 0 && loud(lm), `${rm.printed?.length} printed, ${JSON.stringify(lm)}`);
    }
  }

  // ---------- 10. Instruments: Apple's DLS synth on MIDI tracks (Leo 2026-11-28) ----------
  if (installed.some((l) => l.startsWith("DLSMusicDevice  "))) {
    const p = await project("Synths");
    for (let t = 0; t < 8; t++) {
      await tg("midi-track", p, `S${t}`);
      await tg("midi", p, `S${t}`, "--at", "1", "--bars", "2", "--file", file(`s${t}`, Array.from({ length: 8 }, (_, i) => ({ pitch: 48 + t * 2 + (i % 4) * 3, at: i, length: 0.5, velocity: 60 + i * 8 }))));
      await tg("fx", p, `S${t}`, "add", "DLSMusicDevice");
      await tg("fx", p, `S${t}`, "add", APPLE[t % APPLE.length]);
    }
    const [r, ms] = await timed(() => json("bounce", p, join(ROOT, "synths.wav"), "--tail", "1"));
    const w = readWav(join(ROOT, "synths.wav")), l = level(w);
    ok(`8 MIDI tracks through Apple's DLS synth and an effect bounce (${ms} ms), finite, with sound`, r.printed?.length === 16 && l.bad === 0 && loud(l), `${r.printed?.length} printed, ${JSON.stringify(l)}`);
    // Each of 8 beats has a note: every beat sounds; the 2 s after the last note ring out to quiet.
    const beats = Array.from({ length: 8 }, (_, i) => loud(level(w, i * 0.5 + 0.02, i * 0.5 + 0.2)) ? 1 : 0).join("");
    ok("…every beat with notes sounds", beats === "11111111", beats);
    await json("bounce", p, join(ROOT, "synths2.wav"), "--tail", "1");
    ok("…and bounces to the same file twice", sha(join(ROOT, "synths.wav")) === sha(join(ROOT, "synths2.wav")));
    // An instrument goes on MIDI tracks only.
    const a = await project("NoSynth");
    await tg("track", a, "Audio").catch(() => null);
    let refused = "";
    try { await tg("fx", a, "Audio 1", "add", "DLSMusicDevice"); } catch (e) { refused = errOf(e); }
    ok("an instrument on an audio track is refused with a message", /instrument/.test(refused), refused);
  }

} finally {
  if (KEEP) console.log(`kept: ${ROOT}`); else rmSync(ROOT, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

// Vibe bench (Leo 2026-11-28, "how vague the measures could be"): songs with a known answer for every vibe measure
// (headless/vibe.ts over togeda-render's ear): the same notes dry and wet, with and without pre-delay; pads, plucks
// and percussion alone; slow and fast tempos with drums, soft drums and none; added hiss; Dorian, Aeolian and
// Ionian progressions, a pedal bass and a moving one. Synthesized here (no plug-ins); with Omnisphere installed and
// OMNI=1, the same notes also go through it dry and through its Majestic Hall rack, and through a pad, a pluck and a
// percussion patch. Prints each measure's hit rate and fails under the floors.
//   node web/scripts/vibe-bench.mjs      (SHOW=1 prints every case's read)
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";
const ROOT = join(fileURLToPath(new URL(".", import.meta.url)), "..", "..");
const BIN = ["build-bridge", "build", "build/Release"].map((d) => join(ROOT, d, "togeda-render")).find((p) => existsSync(p));
if (!BIN) { console.log("skip: no togeda-render (cmake --build build-bridge --target togeda-render)"); process.exit(0); }
const DIR = mkdtempSync(join(tmpdir(), "vibe-bench-"));
// vibe.ts imports hearing.ts: bundled once with the esbuild vite brings, as togeda.mjs does.
const { build } = createRequire(createRequire(join(ROOT, "web/package.json")).resolve("vite"))("esbuild");
await build({ entryPoints: [join(ROOT, "web/scripts/headless/vibe.ts")], bundle: true, format: "esm", platform: "node", outfile: join(DIR, "vibe.mjs"), logLevel: "error" });
const V = await import(pathToFileURL(join(DIR, "vibe.mjs")).href);
const R = 48000;
let seed = 11; const rnd = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 2 ** 32) * 2 - 1;

// ---- Sounds (mono into L and R; the reverb and hiss make the stereo).
const env = (t, a, d, s, len) => (t < a ? t / a : t < a + d ? 1 - (1 - s) * ((t - a) / d) : t < len ? s : s * Math.exp(-(t - len) * 12));
function tone(o, at, hz, len, { a = 0.005, d = 0.2, s = 0.6, amp = 0.15, saw = false, bright = 0 } = {}) {
  const n = Math.min(o.length - at, Math.round((len + 0.4) * R));
  for (let i = 0; i < n; i++) {
    const t = i / R, e = env(t, a, d, s, len) * amp;
    let v = 0;
    if (saw) for (let k = 1; k <= 12; k++) v += Math.sin(2 * Math.PI * hz * k * t) / k * (1 + (bright && hz * k > 2000 && hz * k < 5000 ? bright : 0));
    else v = Math.sin(2 * Math.PI * hz * t) + 0.2 * Math.sin(4 * Math.PI * hz * t);
    o[at + i] += v * e;
  }
}
function kick(o, at, amp = 0.9) { const n = Math.min(o.length - at, R * 0.35); for (let i = 0; i < n; i++) { const t = i / R, f = 50 + 100 * Math.exp(-t * 30); o[at + i] += Math.sin(2 * Math.PI * f * t) * Math.exp(-t * 8) * amp; } }
function noiseHit(o, at, amp, decay, hp = 0.9) { const n = Math.min(o.length - at, R * 0.25); let prev = 0, h = 0; for (let i = 0; i < n; i++) { const x = rnd(); h = hp * (h + x - prev); prev = x; o[at + i] += h * amp * Math.exp(-(i / R) * decay); } }
// A Schroeder reverb (4 combs, 2 allpasses) per side with different lengths: wet in stereo, after `pre` ms.
function reverb(x, mix, t60 = 2.2, pre = 0) {
  const side = (off) => {
    const combs = [1557, 1617, 1491, 1422].map((l) => l + off), out = new Float32Array(x.length);
    for (const L of combs) { const g = 10 ** (-3 * L / R / t60), buf = new Float32Array(L); let k = 0; for (let i = 0; i < x.length; i++) { const y = buf[k]; buf[k] = x[i] + y * g; k = (k + 1) % L; out[i] += y / 4; } }
    for (const L of [225 + off, 556 + off]) { const buf = new Float32Array(L); let k = 0; for (let i = 0; i < x.length; i++) { const b = buf[k], y = -out[i] + b; buf[k] = out[i] + b * 0.5; out[i] = y; k = (k + 1) % L; } }
    const d = Math.round((pre / 1000) * R), w = new Float32Array(x.length);
    for (let i = d; i < x.length; i++) w[i] = out[i - d];
    return w;
  };
  const wl = side(0), wr = side(23);
  return [Float32Array.from(x, (v, i) => v * (1 - mix * 0.5) + wl[i] * mix * 3), Float32Array.from(x, (v, i) => v * (1 - mix * 0.5) + wr[i] * mix * 3)];
}
function wav(path, L, Rr) {
  const n = L.length, b = Buffer.alloc(44 + n * 8);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 8, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(3, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(R, 24); b.writeUInt32LE(R * 8, 28); b.writeUInt16LE(8, 32); b.writeUInt16LE(32, 34); b.write("data", 36); b.writeUInt32LE(n * 8, 40);
  for (let i = 0; i < n; i++) { b.writeFloatLE(Math.max(-1, Math.min(1, L[i])), 44 + i * 8); b.writeFloatLE(Math.max(-1, Math.min(1, Rr[i])), 48 + i * 8); }
  writeFileSync(path, b);
}

// ---- Songs.
const hz = (n) => 440 * 2 ** ((n - 69) / 12);
const PROG = { aeolian: [[57, 60, 64], [53, 57, 60], [55, 59, 62], [57, 60, 64]], dorian: [[57, 60, 64], [62, 66, 69], [57, 60, 64], [62, 66, 69]], ionian: [[60, 64, 67], [65, 69, 72], [67, 71, 74], [60, 64, 67]] };
function song({ bpm = 90, bars = 16, drums = "full", parts = ["chords", "bass"], prog = "aeolian", pad = false, pluck = false, perc = false, bright = 0, pedal = false }) {
  const beat = 60 / bpm, len = Math.round(bars * 4 * beat * R) + R, o = new Float32Array(len);
  for (let b = 0; b < bars; b++) {
    const t0 = b * 4 * beat, ch = PROG[prog][b % 4];
    if (parts.includes("chords")) for (const p of ch) pad ? tone(o, Math.round(t0 * R), hz(p), 4 * beat, { a: 0.4, d: 0.5, s: 0.8, amp: 0.06, saw: true }) : tone(o, Math.round(t0 * R), hz(p), 4 * beat * 0.9, { a: 0.01, d: 0.3, s: 0.5, amp: 0.06, saw: !!bright, bright });
    if (parts.includes("bass")) for (let q = 0; q < 4; q++) tone(o, Math.round((t0 + q * beat) * R), hz((pedal ? 45 : ch[0] - 24)), beat * 0.8, { a: 0.005, d: 0.1, s: 0.7, amp: 0.2 });
    if (pluck) for (let q = 0; q < 8; q++) tone(o, Math.round((t0 + q * beat / 2) * R), hz(ch[q % 3] + 12), 0.12, { a: 0.002, d: 0.15, s: 0.0, amp: 0.12 });
    if (perc) for (let q = 0; q < 8; q++) noiseHit(o, Math.round((t0 + q * beat / 2) * R), 0.4, 40);
    if (drums !== "none") for (let q = 0; q < 4; q++) {
      const amp = drums === "soft" ? 0.3 : 0.9;
      kick(o, Math.round((t0 + q * beat) * R), amp);
      if (q % 2) noiseHit(o, Math.round((t0 + q * beat) * R), amp * 0.5, 18, 0.7);
      noiseHit(o, Math.round((t0 + (q + 0.5) * beat) * R), amp * 0.12, 70);
    }
  }
  return o;
}
const cases = [];
const add = (name, make, expect) => cases.push({ name, make, expect });
const mono = (o) => [o, Float32Array.from(o)];
const hiss = ([l, r], db) => { const a = 10 ** (db / 20); return [Float32Array.from(l, (v) => v + rnd() * a), Float32Array.from(r, (v) => v + rnd() * a)]; };
// Tempo: drums at a known tempo; soft drums; none (pads: the tempo only from the chords).
for (const bpm of [60, 75, 90, 110, 128, 140]) add(`tempo ${bpm}`, () => mono(song({ bpm })), { tempo: bpm });
add("tempo 80, soft drums", () => mono(song({ bpm: 80, drums: "soft" })), { tempo: 80 });
add("tempo 100, soft drums", () => mono(song({ bpm: 100, drums: "soft" })), { tempo: 100 });
// Space: the same plucks dry, wet, wet with pre-delay.
const pl = () => song({ bpm: 90, drums: "none", parts: ["bass"], pluck: true });
add("plucks dry", () => mono(pl()), { wet: "low", layers: ["pluck"], no: ["pad"] });
add("plucks wet", () => reverb(pl(), 0.6), { wet: "high", wider: "plucks dry", longer: "plucks dry", layers: ["pluck"] });
add("plucks wet, 60 ms pre-delay", () => reverb(pl(), 0.6, 2.2, 60), { predelay: [30, 120] });
// Layers and character.
add("pads alone", () => reverb(song({ bpm: 70, drums: "none", parts: ["chords"], pad: true }), 0.4), { layers: ["pad"], no: ["kick", "percussion"], softer: "plucks dry", words: ["Dark"], notWords: ["Aggresive"] });
add("percussion alone", () => mono(song({ bpm: 110, drums: "none", parts: [], perc: true })), { layers: ["percussion"], no: ["pad", "bass"], noisier: "pads alone" });
add("kick and bass", () => mono(song({ bpm: 120, drums: "full", parts: ["bass"] })), { layers: ["kick", "bass"], no: ["pad"] });
add("bright saw chords", () => mono(song({ bpm: 120, drums: "full", bright: 3 })), { harsher: "tempo 128", words: ["Aggresive"], notWords: ["Dark"] });
// Harshness as the ear hears it (hearing.ts): the same bright chords with soft drums read as harsh, not harsher
// because the kick got quieter (the old 2-5 kHz share did).
add("bright saw chords, soft drums", () => mono(song({ bpm: 120, drums: "soft", bright: 3 })), { sameHarsh: "bright saw chords", harsher: "tempo 128" });
// Texture.
add("pads with hiss", () => hiss(reverb(song({ bpm: 70, drums: "none", parts: ["chords"], pad: true }), 0.4), -42), { hissier: "pads alone" });
// Harmony.
add("Aeolian", () => mono(song({ bpm: 90, prog: "aeolian" })), { mode: "Aeolian" });
add("Dorian", () => mono(song({ bpm: 90, prog: "dorian" })), { mode: "Dorian" });
add("Ionian", () => mono(song({ bpm: 90, prog: "ionian" })), { mode: "Ionian" });
add("pedal bass", () => mono(song({ bpm: 90, pedal: true })), { drone: true });
add("moving bass", () => mono(song({ bpm: 90 })), { drone: false });

// Motion (rec 6): a held pad with a filter opening and closing, swelling and fading, a 4 Hz tremolo, a slow pan,
// plucks with one hit in eight bars thrown to a reverb; and the same pad held still.
const padHeld = (bars = 32, bpm = 80) => { const beat = 60 / bpm, o = new Float32Array(Math.round(bars * 4 * beat * R) + R); for (let b = 0; b < bars; b++) for (const p of PROG.aeolian[b % 4]) tone(o, Math.round(b * 4 * beat * R), hz(p), 4 * beat, { a: 0.05, d: 0.2, s: 0.8, amp: 0.06, saw: true }); return o; };
const shapeIt = (o, f) => Float32Array.from(o, (v, i) => v * f(i / R));
const lowpass = (o, cutAt) => { const out = new Float32Array(o.length); let y = 0; for (let i = 0; i < o.length; i++) { const c = cutAt(i / R), a = 1 - Math.exp(-2 * Math.PI * c / R); y += a * (o[i] - y); out[i] = y; } return out; };
const barS = (60 / 80) * 4;
add("pad held still", () => mono(padHeld()), { kind: "static", noWords: ["Evolving", "Pulsing"] });
add("pad filter sweeps", () => mono(lowpass(padHeld(), (t) => 300 + 6000 * (0.5 - 0.5 * Math.cos((2 * Math.PI * t) / (barS * 8))))), { sweeps: 1, words: ["Evolving"] });
add("pad swells", () => mono(shapeIt(padHeld(), (t) => 0.1 + 0.9 * ((t % (barS * 4)) / (barS * 4)) ** 2)), { swells: 1 });
add("pad tremolo 4 Hz", () => mono(shapeIt(padHeld(), (t) => 0.55 + 0.45 * Math.sin(2 * Math.PI * 4 * t))), { lfoHz: 4, words: ["Pulsing"] });
add("pad slow pan", () => { const o = padHeld(); return [shapeIt(o, (t) => Math.cos((Math.PI / 4) * (1 + Math.sin((2 * Math.PI * t) / (barS * 4))))), shapeIt(o, (t) => Math.sin((Math.PI / 4) * (1 + Math.sin((2 * Math.PI * t) / (barS * 4)))))]; }, { pan: 1 });
add("plucks with throws", () => { const dry = song({ bpm: 90, bars: 32, drums: "none", parts: [], pluck: true }); const one = new Float32Array(dry.length), beat = 60 / 90; for (let b = 3; b < 32; b += 8) tone(one, Math.round((b * 4 + 3) * beat * R), hz(76), 0.12, { a: 0.002, d: 0.15, s: 0, amp: 0.3 }); const [wl] = reverb(one, 1, 3.5); return mono(Float32Array.from(dry, (v, i) => v + wl[i] - one[i] * 0.5)); }, { throws: 1 });

// The same moves written with `togeda auto` on a held test-tone chord (as agents write them): volume ramps (swells),
// a volume sine every 8th at 90 BPM (3 Hz tremolo), a pan sine over 4 bars.
const autoCases = [];
{
  const T = (...a) => execFileSync(process.execPath, [join(ROOT, "web/scripts/headless/togeda.mjs"), ...a, "--agent", "bench"], { encoding: "utf8", maxBuffer: 64 << 20 });
  const held = JSON.stringify(Array.from({ length: 32 }, (_, b) => [57, 60, 64].map((p) => ({ pitch: p, at: b * 4, length: 4, velocity: 90 }))).flat());
  const make = (name, autos) => {
    const p = join(DIR, `auto-${name.replace(/[^\w]+/g, "-")}`);
    T("new", p, "--name", name); T("tempo", p, "90"); T("midi-track", p, "Keys");
    T("midi", p, "Keys", "--at", "1", "--bars", "32", "--notes", held);
    for (const a of autos) T("auto", p, "Keys", ...a);
    const out = join(p, "mix.wav");
    T("bounce", p, out, "--dry");
    return out;
  };
  autoCases.push(["auto still", make("still", []), { kind: "static" }]);
  autoCases.push(["auto swells", make("swells", [0, 4, 8, 12, 16, 20, 24, 28].map((b) => ["vol", "--shape", "ramp", "--from", String(b + 1), "--to", String(b + 5), "--low", "-24", "--high", "0"])), { swells: 1 }]);
  autoCases.push(["auto tremolo", make("tremolo", [["vol", "--shape", "sine", "--from", "1", "--to", "33", "--every", "1/8", "--low", "-18", "--high", "0"]]), { lfoHz: 3, words: ["Pulsing"] }]);
  autoCases.push(["auto pan", make("pan", [["pan", "--shape", "sine", "--from", "1", "--to", "33", "--every", "4", "--low", "-0.9", "--high", "0.9"]]), { pan: 1 }]);
}

// Windhover (Leo 2026-11-28: it feels like 85 BPM): from its kept numbers on this Mac (no audio), when they're here.
const kept = [];
{
  const f = join(process.env.HOME ?? "", ".togeda/taste/links/music"), { readdirSync, readFileSync } = await import("node:fs");
  if (existsSync(f)) for (const n of readdirSync(f)) { try { const m = JSON.parse(readFileSync(join(f, n), "utf8")); if (Math.abs(m.seconds - 236) < 30 && m.bars > 100) kept.push(["Windhover (kept numbers)", m, { tempo: 85 }]); } catch { /* not one */ } }
}

// Story (Leo 2026-11-28, story 1 and 6): arcs with a known shape, built from sections of the parts above.
const arc = (plan) => {
  const bpm = 90, beat = 60 / bpm, barLen = Math.round(4 * beat * R), total = plan.length * 8;
  const o = new Float32Array(total * barLen + R);
  plan.forEach((sec, k) => {
    const part = song({ bpm, bars: 8, drums: sec.drums ? "full" : "none", parts: [...(sec.chords ? ["chords"] : []), ...(sec.bass ? ["bass"] : [])], pad: true, pluck: !!sec.pluck });
    for (let i = 0; i < 8 * barLen && i < part.length; i++) o[k * 8 * barLen + i] += part[i] * (sec.gain ?? 1);
  });
  return mono(o);
};
add("arc: builds to the end", () => arc([{ chords: 1, gain: 0.5 }, { chords: 1, bass: 1, gain: 0.7 }, { chords: 1, bass: 1, pluck: 1, gain: 0.85 }, { chords: 1, bass: 1, pluck: 1, drums: 1, gain: 1 }]), { peakAfter: 0.6, notAtOnce: true });
add("arc: early peak, then thins", () => arc([{ chords: 1, bass: 1, pluck: 1, drums: 1, gain: 1 }, { chords: 1, bass: 1, pluck: 1, gain: 0.7 }, { chords: 1, bass: 1, gain: 0.5 }, { chords: 1, gain: 0.3 }]), { peakBefore: 0.4, thins: true });
// Repeatability: one arc made twice with different noise and a little level wobble (as two renders of one project
// differ), read within ±5% of the song for the peak, and the same ending.
const wobbly = () => { const [l, r2] = arc([{ chords: 1, gain: 0.5 }, { chords: 1, bass: 1, gain: 0.8 }, { chords: 1, bass: 1, pluck: 1, gain: 1 }, { chords: 1, bass: 1, pluck: 1, drums: 1, gain: 1 }, { chords: 1, bass: 1, pluck: 1, drums: 1, gain: 0.95 }]); const w = 1 + rnd() * 0.05; return hiss([Float32Array.from(l, (v, i) => v * (w + 0.03 * Math.sin(i / R + rnd()))), r2], -60); };
add("arc: render A", wobbly, {});
add("arc: render B", wobbly, { sameStoryAs: "arc: render A" });
add("arc: the opening returns", () => arc([{ chords: 1, gain: 0.5 }, { chords: 1, bass: 1, pluck: 1, drums: 1, gain: 1 }, { chords: 1, bass: 1, pluck: 1, drums: 1, gain: 1 }, { chords: 1, gain: 0.5 }]), { returns: true });

// ---- Omnisphere (OMNI=1, Mac with Omnisphere and its mapped library): the same notes through it, as agents use it.
const omni = [];
if (process.env.OMNI) {
  const T = (...a) => execFileSync(process.execPath, [join(ROOT, "web/scripts/headless/togeda.mjs"), ...a, "--agent", "bench"], { encoding: "utf8", maxBuffer: 64 << 20 });
  const notes = (kind) => JSON.stringify(Array.from({ length: 16 }, (_, b) => (kind === "pad" ? [57, 60, 64].map((p) => ({ pitch: p, at: b * 4, length: 4, velocity: 90 }))
    : kind === "perc" ? Array.from({ length: 8 }, (_, q) => ({ pitch: 60, at: b * 4 + q / 2, length: 0.25, velocity: 110 }))
    : Array.from({ length: 8 }, (_, q) => ({ pitch: [69, 72, 76][q % 3], at: b * 4 + q / 2, length: 0.25, velocity: 100 })))).flat());
  const make = (name, kind, patch, rack) => {
    const p = join(DIR, `omni-${name.replace(/[^\w]+/g, "-")}`);
    T("new", p, "--name", name); T("tempo", p, "90"); T("midi-track", p, "Keys");
    T("midi", p, "Keys", "--at", "1", "--bars", "16", "--notes", notes(kind));
    T("fx", p, "Keys", "add", "AU:aumu:Ambr:GOSW"); T("fx", p, "Keys", "patch", "1", patch);
    if (rack) T("fx", p, "Keys", "fxrack", "1", rack, "--to", "master");
    const out = join(p, "mix.wav");
    T("bounce", p, out);
    return out;
  };
  for (const [name, kind, patch, rack, expect] of [
    ["omni pluck dry", "pluck", "Clicky Dulcimer Mosaic", "00. Empty Rack", { tempo: 90, layers: ["pluck"], no: ["pad"] }],
    ["omni pluck hall", "pluck", "Clicky Dulcimer Mosaic", "Majestic Hall", { tempo: 90, wetter: "omni pluck dry", longer: "omni pluck dry", wider: "omni pluck dry" }],
    ["omni pad", "pad", "IC │ Bow Flow Strings", null, { layers: ["pad"], no: ["kick", "percussion"], softer: "omni pluck dry" }],
    ["omni percussion", "perc", "IC │ Taikos Strike", null, { tempo: 90, layers: ["kick"], no: ["pad"] }],
  ]) omni.push({ name, file: make(name, kind, patch, rack), expect });
}

// ---- Read every case.
const read = new Map();
for (const c of cases) {
  const f = join(DIR, `${c.name.replace(/[^\w]+/g, "-")}.wav`);
  const [l, r] = c.make();
  wav(f, l, r);
  const m = JSON.parse(execFileSync(BIN, ["music", f], { encoding: "utf8", maxBuffer: 256 << 20 }));
  const vb = V.vibeOf(m);
  read.set(c.name, vb);
  if (process.env.SHOW) show(c.name, vb);
}
for (const [name, m, expect] of kept.slice(0, 1)) { const vb = V.vibeOf(m); read.set(name, vb); cases.push({ name, expect }); if (process.env.SHOW) show(name, vb); }
for (const [name, file, expect] of autoCases) {
  const m = JSON.parse(execFileSync(BIN, ["music", file], { encoding: "utf8", maxBuffer: 256 << 20 }));
  const vb = V.vibeOf(m);
  read.set(name, vb);
  cases.push({ name, expect });
  if (process.env.SHOW) show(name, vb);
}
for (const c of omni) {
  const m = JSON.parse(execFileSync(BIN, ["music", c.file], { encoding: "utf8", maxBuffer: 256 << 20 }));
  const vb = V.vibeOf(m);
  read.set(c.name, vb);
  cases.push({ name: c.name, expect: c.expect });
  if (process.env.SHOW) show(c.name, vb);
}
function show(name, vb) {
  if (process.env.SHOW === "hear") { console.log(name.padEnd(30), "| harsh", vb.character.harsh?.v, "harshDb", vb.character.harshDb?.v, "heard", vb.character.heardHarsh?.v, "tilt", vb.character.tilt?.v, "mudDb", vb.character.mudDb?.v); return; }
  console.log(name.padEnd(30), "|", V.vibeLine(vb.words), "| tempo", vb.tempo.felt, `(${vb.tempo.candidates.map((x) => x.bpm).join("/")})`, "| wet", vb.space.wet?.v, "decay", vb.space.decayMs?.v, "pre", vb.space.predelayMs?.v, "| attack", vb.character.attackMs?.v, "noisy", vb.character.noisy?.v, "harsh", vb.character.harsh?.v, "| hiss", vb.texture.hiss?.v, "floor", vb.texture.floorDb?.v, "| layers", vb.layers.map((x) => x.kind).join(","), "| mode", vb.harmony.mode?.v, "drone", vb.harmony.drone?.v ?? "-", "| width", vb.space.width?.v?.join("/"));
}
const val = (x) => (x ? x.v : null);
const score = new Map();
const hit = (k, okk, why) => { const s = score.get(k) ?? { n: 0, ok: 0, miss: [] }; s.n++; if (okk) s.ok++; else s.miss.push(why); score.set(k, s); };
for (const c of cases) {
  const vb = read.get(c.name), e = c.expect;
  if (e.tempo) hit("felt tempo", Math.abs(vb.tempo.felt - e.tempo) / e.tempo < 0.04, `${c.name}: ${vb.tempo.felt}`);
  if (e.wet === "low") hit("wet", (val(vb.space.wet) ?? 1) < 0.5, `${c.name}: ${val(vb.space.wet)}`);
  if (e.wetter) hit("wet", (val(vb.space.wet) ?? 0) > (val(read.get(e.wetter).space.wet) ?? 1) + 0.05, `${c.name}: ${val(vb.space.wet)} vs ${val(read.get(e.wetter).space.wet)}`);
  if (e.wet === "high") hit("wet", (val(vb.space.wet) ?? 0) > (val(read.get("plucks dry").space.wet) ?? 1) + 0.1, `${c.name}: ${val(vb.space.wet)}`);
  if (e.longer) hit("decay", (val(vb.space.decayMs) ?? 0) > (val(read.get(e.longer).space.decayMs) ?? 1e9), `${c.name}: ${val(vb.space.decayMs)} vs ${val(read.get(e.longer).space.decayMs)}`);
  if (e.wider) hit("width", (vb.space.width?.v?.[1] ?? 0) > (read.get(e.wider).space.width?.v?.[1] ?? 1e9) + 10, `${c.name}: ${vb.space.width?.v} vs ${read.get(e.wider).space.width?.v}`);
  if (e.predelay) hit("pre-delay", (val(vb.space.predelayMs) ?? -1) >= e.predelay[0] && (val(vb.space.predelayMs) ?? 1e9) <= e.predelay[1], `${c.name}: ${val(vb.space.predelayMs)}`);
  for (const l of e.layers ?? []) hit("layers", vb.layers.some((x) => x.kind === l), `${c.name}: no ${l} (${vb.layers.map((x) => x.kind)})`);
  for (const l of e.no ?? []) hit("layers", !vb.layers.some((x) => x.kind === l), `${c.name}: ${l} heard`);
  if (e.softer) hit("attack", (val(vb.character.attackMs) ?? 0) > (val(read.get(e.softer).character.attackMs) ?? 1e9), `${c.name}: ${val(vb.character.attackMs)} vs ${val(read.get(e.softer).character.attackMs)}`);
  if (e.noisier) hit("noisy", (val(vb.character.noisy) ?? 0) > (val(read.get(e.noisier).character.noisy) ?? 1e9), `${c.name}: ${val(vb.character.noisy)}`);
  if (e.harsher) hit("harsh heard", (val(vb.character.heardHarsh) ?? -1) > (val(read.get(e.harsher).character.heardHarsh) ?? 9) + 0.05 && (val(vb.character.harshDb) ?? -99) >= V.HARSH.db, `${c.name}: ${val(vb.character.heardHarsh)} vs ${val(read.get(e.harsher).character.heardHarsh)} (${val(vb.character.harshDb)} dB)`);
  if (e.sameHarsh) hit("harsh, any kick", Math.abs((val(vb.character.heardHarsh) ?? 9) - (val(read.get(e.sameHarsh).character.heardHarsh) ?? -9)) < 0.05, `${c.name}: ${val(vb.character.heardHarsh)} vs ${val(read.get(e.sameHarsh).character.heardHarsh)}`);
  if (e.harsher) hit("harsh", (val(vb.character.harsh) ?? 0) > (val(read.get(e.harsher).character.harsh) ?? 1e9), `${c.name}: ${val(vb.character.harsh)} vs ${val(read.get(e.harsher).character.harsh)}`);
  if (e.hissier) hit("hiss", (val(vb.texture.hiss) ?? 0) > (val(read.get(e.hissier).texture.hiss) ?? 1e9) || (val(vb.texture.floorDb) ?? -1e9) > (val(read.get(e.hissier).texture.floorDb) ?? 1e9) + 3, `${c.name}: hiss ${val(vb.texture.hiss)} floor ${val(vb.texture.floorDb)}`);
  if (e.mode) hit("mode", val(vb.harmony.mode) === e.mode, `${c.name}: ${val(vb.harmony.mode)}`);
  if (e.drone !== undefined) hit("drone", !!val(vb.harmony.drone) === e.drone && (!e.drone || (vb.harmony.drone?.sure ?? 0) >= 0.5), `${c.name}: ${val(vb.harmony.drone)}`);
  const st = vb.story;
  if (e.peakAfter !== undefined) hit("story", !!st && st.peakAt >= e.peakAfter, `${c.name}: peak at ${st?.peakAt}`);
  if (e.peakBefore !== undefined) hit("story", !!st && st.peakAt <= e.peakBefore, `${c.name}: peak at ${st?.peakAt}`);
  if (e.notAtOnce) hit("story", !!st && !/everything in at once/.test(st.line), `${c.name}: ${st?.line}`);
  if (e.thins) hit("story", !!st && /^thins/.test(st.resolves?.v ?? ""), `${c.name}: ${st?.resolves?.v}`);
  if (e.sameStoryAs) { const o2 = read.get(e.sameStoryAs).story; hit("story repeat", !!st && !!o2 && Math.abs(st.peakAt - o2.peakAt) <= 0.05 + 1e-9 && st.resolves?.v === o2.resolves?.v, `${c.name}: peak ${st?.peakAt} vs ${o2?.peakAt}, ${st?.resolves?.v} vs ${o2?.resolves?.v}`); }
  if (e.returns) hit("story", !!st && (st.returns?.v ?? 0) >= 0.5, `${c.name}: returns ${st?.returns?.v}`);
  const mo = vb.motion;
  if (e.kind) hit("motion", mo.kind === e.kind, `${c.name}: ${mo.kind} (${val(mo.moving)})`);
  if (e.sweeps) hit("motion", (val(mo.sweeps) ?? 0) >= e.sweeps, `${c.name}: sweeps ${val(mo.sweeps)}`);
  if (e.swells) hit("motion", (val(mo.swells) ?? 0) >= e.swells, `${c.name}: swells ${val(mo.swells)}`);
  if (e.lfoHz) hit("motion", !!mo.lfo && Math.abs(mo.lfo.v.hz - e.lfoHz) / e.lfoHz < 0.25, `${c.name}: lfo ${JSON.stringify(mo.lfo?.v)}`);
  if (e.pan) hit("motion", (val(mo.panMoves) ?? 0) >= e.pan, `${c.name}: pan ${val(mo.panMoves)}`);
  if (e.throws) hit("motion", (val(mo.throws) ?? 0) >= e.throws, `${c.name}: throws ${val(mo.throws)}`);
  for (const w of e.noWords ?? []) hit("vibe words", ![...vb.words.mood, ...vb.words.timbre, ...vb.words.genre].includes(w), `${c.name}: ${w} (${V.vibeLine(vb.words)})`);
  for (const w of e.words ?? []) hit("vibe words", [...vb.words.mood, ...vb.words.timbre, ...vb.words.genre].includes(w), `${c.name}: no ${w} (${V.vibeLine(vb.words)})`);
  for (const w of e.notWords ?? []) hit("vibe words", ![...vb.words.mood, ...vb.words.timbre, ...vb.words.genre].includes(w), `${c.name}: ${w} (${V.vibeLine(vb.words)})`);
}
if (!process.env.KEEP) rmSync(DIR, { recursive: true, force: true }); else console.log("kept", DIR);
// Floors (2026-11-28, first run): what each measure reached; a change that drops one fails.
const FLOOR = { "story repeat": 1, story: 0.5, motion: 0.5, "felt tempo": 0.6, wet: 0.5, decay: 0.5, width: 0.5, "pre-delay": 0, layers: 0.6, attack: 0.5, noisy: 0.5, harsh: 0.5, "harsh heard": 0.5, "harsh, any kick": 1, hiss: 0.5, mode: 0.5, drone: 0.5, "vibe words": 0.5 };
let bad = 0;
for (const [k, s] of score) {
  const rate = s.ok / s.n, low = rate < (FLOOR[k] ?? 0);
  if (low) bad++;
  console.log(`${low ? "FAIL" : "ok  "} ${k.padEnd(11)} ${s.ok}/${s.n} (${Math.round(rate * 100)}%)${s.miss.length ? `  missed: ${s.miss.slice(0, 4).join("; ")}` : ""}`);
}
process.exit(bad ? 1 : 0);

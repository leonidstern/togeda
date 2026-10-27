// Plug-in pictures (src/arrange/ui/pluginPicture.ts): which picture a
// plug-in gets from its tags, name and parameters, and the values read from
// the plug-in's own text. Parameter lists are shaped like real plug-ins'.
// Usage: node web/scripts/plugin-picture-test.mjs

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { transformWithEsbuild } from "vite";

const src = readFileSync(new URL("../src/arrange/ui/pluginPicture.ts", import.meta.url), "utf8");
const { code } = await transformWithEsbuild(src, "pluginPicture.ts", { loader: "ts", format: "esm" });
const tmp = new URL("./.plugin-picture.tmp.mjs", import.meta.url);
writeFileSync(tmp, code);
const { kindOf, parse, picture, eqAt, filterAt, shortName } = await import(tmp.href);
rmSync(tmp);

let failed = 0;
const ok = (name, cond, detail = "") => {
  if (!cond) failed++;
  console.log(`${cond ? "PASS" : "FAIL"} ${name}${detail ? `: ${detail}` : ""}`);
};
let n = 0;
const P = (name, text, v = 0.5, extra = {}) => ({ i: n, id: String(n++), name, unit: "", text, v, steps: 0, ...extra });
const near = (a, b, e = 0.01) => Math.abs(a - b) <= e * Math.max(1, Math.abs(b));

ok("reads kHz", near(parse("1.2 kHz").x, 1200) && parse("1.2 kHz").u === "hz");
ok("reads dB with a minus sign", parse("−12.0 dB").x === -12 && parse("−12.0 dB").u === "db");
ok("reads ms as seconds", near(parse("250 ms").x, 0.25) && parse("250 ms").u === "s");
ok("uses the parameter's unit when the text has none", parse("440", "Hz").u === "hz");

ok("VST3 sub-category says EQ", kindOf("Fx|EQ", "Anything") === "eq");
ok("AU tag says EQ", kindOf("Equalizer", "AUNBandEQ") === "eq");
ok("CLAP feature says reverb", kindOf("audio-effect|reverb|stereo", "X") === "reverb");
ok("name says compressor", kindOf("", "Bus Comp") === "dyn");
ok("nothing says", kindOf("Fx", "Grit Box") === null);

// A Pro-Q-like EQ: numbered bands, a shape menu, an output level.
const proq = [P("Band 1 Used", "Used", 1, { steps: 2 }), P("Band 1 Frequency", "80.0 Hz"), P("Band 1 Gain", "0.0 dB"), P("Band 1 Q", "0.71"),
  P("Band 1 Shape", "Low Cut"), P("Band 2 Used", "Used", 1, { steps: 2 }), P("Band 2 Frequency", "1.20 kHz"), P("Band 2 Gain", "+4.0 dB"),
  P("Band 2 Q", "1.00"), P("Band 2 Shape", "Bell"), P("Band 3 Used", "Not Used", 0, { steps: 2 }), P("Band 3 Frequency", "8.00 kHz"),
  P("Band 3 Gain", "0.0 dB"), P("Band 3 Shape", "High Shelf"), P("Output Level", "0.0 dB")];
const q = picture("eq", proq, "Pro-Q 3");
ok("EQ: one band per number", q?.kind === "eq" && q.bands.length === 3, JSON.stringify(q?.bands.map((b) => [b.label, b.f, b.g, b.shape, b.on])));
ok("EQ: shapes from the shape menu", q?.bands[0].shape === "lcut" && q?.bands[1].shape === "bell" && q?.bands[2].shape === "hshelf");
ok("EQ: an unused band is off", q?.bands[2].on === false);
ok("EQ: the curve peaks at the bell", near(eqAt(q.bands, 1200), 4, 0.05), eqAt(q.bands, 1200).toFixed(2));
ok("EQ: output level is the fourth knob", q?.out?.name === "Output Level");
ok("EQ: a band's knobs are its own", q?.bands[1].knobs.map((p) => p.name).join() === "Band 2 Frequency,Band 2 Gain,Band 2 Q,Band 2 Shape");

// Apple's N-band EQ: numbers last, bandwidth in octaves.
const nband = [P("Frequency 1", "100 Hz"), P("Gain 1", "-6 dB"), P("Bandwidth 1", "1 oct"), P("Filter Type 1", "Parametric"),
  P("Frequency 2", "5000 Hz"), P("Gain 2", "3 dB"), P("Bandwidth 2", "2 oct"), P("Filter Type 2", "2nd Order Butterworth Low Pass")];
const nb = picture(kindOf("Equalizer", "AUNBandEQ"), nband, "AUNBandEQ");
ok("N-band EQ: bands and shapes", nb?.bands.length === 2 && nb.bands[0].shape === "bell" && nb.bands[1].shape === "hcut",
  JSON.stringify(nb?.bands.map((b) => [b.f, b.shape, b.q.toFixed(2)])));
ok("N-band EQ: 1 octave is Q 1.41", near(nb?.bands[0].q, 1.41, 0.02));
// A plain low-pass: a filter picture, the name gives the type.
const lp = picture(kindOf("Filter", "AULowpass"), [P("Cutoff Frequency", "6900 Hz"), P("Resonance", "0 dB")], "AULowpass");
ok("low-pass from its name", lp?.kind === "filter" && lp.type === "lp" && lp.f === 6900 && near(lp.q, 0.71), JSON.stringify(lp));
ok("low-pass: 3 dB down at the cutoff, 24 dB down two octaves up", near(filterAt(lp, 6900), -3, 0.05) && near(filterAt(lp, 27600), -24, 0.05),
  `${filterAt(lp, 6900).toFixed(1)} ${filterAt(lp, 27600).toFixed(1)}`);
const hp = picture(kindOf("Fx|Filter", "Some Filter"), [P("Cutoff", "200 Hz"), P("Resonance", "50 %"), P("Mode", "HP 24")], "Some Filter");
ok("filter: type and slope from its mode, resonance peak", hp?.type === "hp" && hp.slope === 24 && filterAt(hp, 200) > 0 && filterAt(hp, 50) < -40,
  JSON.stringify([hp?.type, hp?.slope, hp && filterAt(hp, 200).toFixed(1)]));
const satp = picture(kindOf("Fx|Distortion", "Decapitator"), [P("Drive", "6.5 dB"), P("Style", "A"), P("Output", "-3 dB"), P("Mix", "100 %")], "Decapitator");
ok("saturation: drive in dB, soft, its knobs", satp?.kind === "sat" && satp.drive === 6.5 && !satp.hard && satp.knobs.length === 4, JSON.stringify(satp?.knobs.map((p) => p.name)));
ok("saturation: % drive, hard from the name", picture("sat", [P("Drive", "50 %")], "Hard Clipper")?.drive === 12 && picture("sat", [P("Drive", "50 %")], "Hard Clipper")?.hard);
const ch = picture(kindOf("", "Chorus"), [P("Rate", "0.50 Hz"), P("Depth", "70 %"), P("Feedback", "35 %"), P("Mix", "50 %")], "Chorus");
ok("chorus: an LFO at its rate and depth", ch?.kind === "lfo" && ch.what === "mod" && ch.hz === 0.5 && near(ch.depth, 0.7) && !ch.approx);
const pan = picture(kindOf("", "PanMan Auto-Pan"), [P("Rate", "1/8"), P("Depth", "80 %")], "PanMan Auto-Pan");
ok("auto-pan: synced rate in beats", pan?.kind === "lfo" && pan.what === "pan" && pan.beats === 0.5 && pan.hz === null, JSON.stringify(pan));
ok("tremolo is a tremolo", picture(kindOf("", "Tremolo"), [P("Speed", "4.0 Hz"), P("Depth", "50 %")], "Tremolo")?.what === "trem");
const cr = picture(kindOf("", "Bitcrusher"), [P("Bits", "3"), P("Downsample", "3400 Hz"), P("Mix", "60 %")], "Bitcrusher");
ok("bitcrusher: bits and rate", cr?.kind === "crush" && cr.bits === 3 && cr.hz === 3400, JSON.stringify(cr));
const wd = picture(kindOf("", "Stereo Imager"), [P("Width", "140 %"), P("Bass Mono", "120 Hz")], "Stereo Imager");
ok("width: from %", wd?.kind === "width" && near(wd.width, 1.4) && !wd.approx, JSON.stringify(wd));
ok("CLAP's stereo feature isn't a width plug-in", kindOf("audio-effect|stereo", "Grit Box") === null);

const comp = picture(kindOf("", "Bus Comp"), [P("Threshold", "-20.0 dB"), P("Ratio", "4.0:1"), P("Attack", "10 ms"), P("Release", "100 ms"), P("Makeup", "3.0 dB")]);
ok("compressor: threshold and ratio", comp?.kind === "dyn" && comp.th === -20 && comp.ratio === 4 && !comp.approx);
ok("compressor: four main knobs", comp?.knobs.map((p) => p.name).join() === "Threshold,Ratio,Attack,Release");
const noRatio = picture("dyn", [P("Threshold", "-30 dB"), P("Head Room", "5 dB"), P("Master Gain", "0 dB")]);
ok("no ratio: a sketch, marked approx.", noRatio?.approx === true && noRatio.ratio === 4);
ok("compressor: its makeup, so out minus in can tell the squash apart", comp?.mk === 3 && comp.gate === false);
const gate = picture(kindOf("", "Noise Gate"), [P("Threshold", "-40 dB"), P("Attack", "0.5 ms"), P("Hold", "20 ms"), P("Release", "120 ms")], "Noise Gate");
ok("gate: no ratio, hold on its knobs, not marked approx.", gate?.kind === "dyn" && gate.gate && !gate.approx && gate.knobs.map((p) => p.name).join() === "Threshold,Attack,Hold,Release",
  JSON.stringify(gate?.knobs.map((p) => p.name)));
ok("a threshold and attack say compressor without a name", picture(null, [P("Threshold", "-10 dB"), P("Attack", "5 ms")])?.kind === "dyn");

const clap = picture(kindOf("audio-effect|delay|stereo", "Test CLAP Delay"), [P("Delay", "1.000 s")]);
ok("delay in seconds", clap?.kind === "delay" && clap.seconds === 1 && clap.beats === null);
const sync = picture("delay", [P("Sync", "On", 1, { steps: 2 }), P("Time", "1/8 D"), P("Feedback", "45 %"), P("Mix", "30 %")]);
ok("synced delay in beats", sync?.beats === 0.75 && near(sync.fb, 0.45) && near(sync.mix, 0.3), JSON.stringify(sync));

const verb = picture(kindOf("Reverb", "AUMatrixReverb"), [P("Dry/Wet Mix", "30 %"), P("Small Size", "0.05 s"), P("Pre-Delay", "25 ms"),
  P("Decay Time at 0 Hz", "2.5 s")]);
ok("reverb decay and pre-delay", verb?.kind === "reverb" && verb.decay === 2.5 && near(verb.pre, 0.025) && verb.approx, JSON.stringify(verb));

ok("an unknown plug-in gets knobs only", picture(kindOf("Fx", "Grit Box"), [P("Drive", "40 %"), P("Tone", "55 %")], "Grit Box") === null);
ok("an EQ without frequencies gets knobs only", picture("eq", [P("Low", "+2 dB"), P("High", "-1 dB")]) === null);

const shorts = ["Band 2 Frequency", "Band 2 Gain", "Band 2 Q", "Threshold", "Dry/Wet Mix", "Decay Time at 0 Hz", "Output Level"].map(shortName);
ok("short knob labels, without the band", shorts.join() === "Freq,Gain,Q,Thresh,Mix,Decay,Output", shorts.join());

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

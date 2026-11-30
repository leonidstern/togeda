// Drum kits' AUSampler state (Leo 2026-11-30, sample cutting pick 5; web/src/arrange/sampler.ts, plist.ts): the XML
// is AUSampler's own default (read on a Mac) with one zone a pad, files kept as togeda-audio:<sha256>, each made
// this computer's path only when sent, and the plist reader and writer giving back what they read. No Mac needed
// (the sound itself: a bounce through AUSampler on a Mac, cutting-test's kit and docs/dev/bridge.md).
//
//   node web/scripts/sampler-test.mjs
import { rmSync } from "node:fs";
import { createRequire } from "node:module";

// esbuild as vite carries it (as headless/togeda.mjs finds it).
const req = createRequire(new URL("../package.json", import.meta.url));
const { build } = createRequire(req.resolve("vite"))("esbuild");

const out = new URL("./.sampler-test.mjs", import.meta.url);
await build({
  stdin: { contents: `export * from "./src/arrange/sampler.ts"; export * from "./src/arrange/plist.ts";`, resolveDir: new URL("..", import.meta.url).pathname, loader: "ts" },
  bundle: true, format: "esm", platform: "node", outfile: out.pathname, logLevel: "error",
});
const S = await import(out.href);
rmSync(out);

let failed = 0;
const ok = (c, what) => { console.log(`${c ? "ok  " : "FAIL"} ${what}`); if (!c) failed++; };
const h = (n) => n.toString(16).padStart(2, "0").repeat(32);

const state = S.kitState([{ key: 36, hash: h(1) }, { key: 38, hash: h(2) }, { key: 42, hash: h(3), gainDb: 3 }]);
const xml = S.b64ToText(state), p = S.parsePlist(xml);
const layer = p.Instrument.Layers[0];
const back = S.kitZones(state);
ok(back.length === 3 && back.map((z) => `${z.key}:${z.hash.slice(0, 2)}:${z.gainDb}`).join() === "36:01:0,38:02:0,42:03:3", `kitZones reads keys, files and levels back (${back.map((z) => `${z.key}/${z.gainDb}`).join(" ")})`);
ok(S.kitZones(null).length === 0 && S.kitZones("bm90IGEga2l0").length === 0, "kitZones of no kit or not a kit is empty");
ok(p.type === 1635085685 && p.subtype === 1935764848 && p.manufacturer === 1634758764, "it is AUSampler's (aumu samp appl)");
ok(layer.Zones.length === 3 && layer.Zones.map((z) => z["root key"]).join() === "36,38,42" && layer.Zones.every((z) => z["min key"] === z["root key"] && z["max key"] === z["root key"] && z["loop enabled"] === false), "a zone a pad, on its own key, no loop");
ok(layer.Zones.map((z) => z.waveform).join() === "268435457,268435458,268435459" && p["file-references"]["Sample:268435459"] === `togeda-audio:${h(3)}`, "each zone's waveform is its file-references entry");
ok(layer.Envelopes[0].Stages.find((s) => s.stage === 5).time.real === 60, "the release is 60 s, so a slice plays to its end");
ok(!/\/(Users|home|tmp)\//.test(xml), "no paths of any computer in what the project keeps");
ok(layer.Zones[0].gain.real === S.KIT_GAIN_DB && layer.Zones[2].gain.real === S.KIT_GAIN_DB + 3, `each pad gets AUSampler's ${S.KIT_GAIN_DB} dB back, plus its own`);
ok(S.kitFiles(xml).join() === [h(1), h(2), h(3)].join(), "kitFiles names its 3 files");

const here = S.localKit(state, (x) => (x === h(2) ? null : `/Users/a b/Music/Togeda/Kit & Co/Audio Files/${x.slice(0, 4)}.wav`));
const local = S.b64ToText(here.state);
ok(here.missing.join() === h(2), "a file not on this computer is named, not given to AUSampler");
ok(local.includes("<string>/Users/a b/Music/Togeda/Kit &amp; Co/Audio Files/0101.wav</string>") && local.includes(`togeda-audio:${h(2)}`), "the others get this computer's path, escaped");
ok(S.parsePlist(local)["file-references"]["Sample:268435457"] === "/Users/a b/Music/Togeda/Kit & Co/Audio Files/0101.wav", "and read back as the path");

// The writer gives back what the reader read (AUSampler's own default as the Mac wrote it, data and reals too).
const again = S.plistXml(S.parsePlist(xml));
ok(again === xml, "plist written, read and written again is the same text");

const pw = Buffer.from(S.padWav([Float32Array.from([0, 0.5, -1, 1]), Float32Array.from([0.25, -0.5, 0, 0])]));
ok(pw.readUInt16LE(20) === 1 && pw.readUInt16LE(34) === 24 && pw.readUInt16LE(22) === 2 && pw.readUInt32LE(40) === 4 * 2 * 3, "a pad is a 24-bit PCM WAV (AUSampler streams float ones with gaps)");
ok(pw.readIntLE(44 + 3 * 2, 3) === Math.round(0.5 * 0x7fffff) && pw.readIntLE(44 + 3 * 4, 3) === -0x800000 && pw.readIntLE(44 + 3 * 7, 3) === 0, "its samples, interleaved, full scale both ways");

let threw = 0;
for (const bad of [[], [{ key: 121, hash: h(1) }], [{ key: 36, hash: h(1) }, { key: 36, hash: h(2) }], [{ key: 36, hash: "x" }]]) try { S.kitState(bad); } catch { threw++; }
ok(threw === 4, "no pads, a key over 120, two on one key and a file that isn't a project's are refused");
ok((() => { try { S.kitState(Array.from({ length: S.KIT_MAX }, (_, i) => ({ key: 36 + i, hash: h(i % 200) }))); return true; } catch { return false; } })(), `${S.KIT_MAX} pads (keys 36-120) fit`);

console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

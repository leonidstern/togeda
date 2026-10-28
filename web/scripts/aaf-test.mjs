// AAF reader and import tests (web/src/arrange/aaf/). The fixtures are built
// by aaf-fixtures.mjs the way Premiere Pro and Media Composer write a
// sequence with its audio embedded: a timecode track, clips through master
// clips to file source mobs, filler, a crossfade, fades, clip gain and gain
// keyframes, a stereo clip kept as two mono files, a muted clip, track gain,
// markers, and audio embedded as a WAV file or as bare PCM.
// Usage (from web/): node scripts/aaf-test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createServer } from "vite";
import { buildAaf, wav } from "./aaf-fixtures.mjs";

// model.ts imports loro-crdt's web build, which Node loads once its Wasm is in.
const loro = await import("loro-crdt/web");
loro.initSync({ module: readFileSync(new URL("../node_modules/loro-crdt/web/loro_wasm_bg.wasm", import.meta.url)) });
const vite = await createServer({
  root: new URL("..", import.meta.url).pathname, configFile: false, appType: "custom", logLevel: "error",
  server: { middlewareMode: true }, optimizeDeps: { noDiscovery: true, include: [] },
});
const { readAaf } = await vite.ssrLoadModule("/src/arrange/aaf/read.ts");

const near = (a, b, eps, what) => assert.ok(Math.abs(a - b) <= eps, `${what}: ${a} is not within ${eps} of ${b}`);
const tests = [];
const test = (name, fn) => tests.push([name, fn]);

// A 25 fps sequence starting at 10:00:00:00 (edit units are frames).
const TC = 10 * 3600 * 25;
const sequence = () => new Blob([buildAaf({
  app: ["Adobe", "Premiere Pro"], name: "Reel 1", rate: [25, 1], tc: { start: TC, fps: 25, drop: false },
  sources: {
    dlg: { name: "Dialog 01.wav", wav: wav({ frames: 48000 * 12, hz: [220] }) },
    musL: { name: "Score.L", wav: wav({ frames: 48000 * 5, hz: [330] }) },
    musR: { name: "Score.R", wav: wav({ frames: 48000 * 5, hz: [440] }) },
    fx: { name: "Door", wav: wav({ frames: 48000 * 2, bits: 24, hz: [0] }), raw: true },
  },
  tracks: [
    { name: "Dialog", items: [
      { filler: 25 },
      { clip: "dlg", start: 50, len: 100, gainDb: -6 },
      { transition: 25, cut: 12 },
      { clip: "dlg", start: 200, len: 75, gainPts: [[0, 0], [1, -12]] },
      { transition: 10, lin: true },
      { filler: 50 },
    ] },
    { name: "Music", items: [{ clip: ["musL", "musR"], start: 0, len: 100 }] },
    { name: "FX", items: [{ filler: 50 }, { clip: "fx", start: 0, len: 25, mute: true }] },
  ],
  trackGainDb: [0, -3],
  markers: [{ pos: 50, text: "Scene 2" }, { pos: 125, text: "Cut" }],
})]);

test("a Premiere-style sequence: tracks, clips, timecode and markers", async () => {
  const plan = await readAaf(sequence());
  assert.equal(plan.app, "Adobe Premiere Pro");
  assert.equal(plan.name, "Reel 1");
  assert.equal(plan.tc, TC);
  assert.equal(plan.fps, 25);
  assert.equal(plan.df, false);
  assert.deepEqual(plan.tracks.map((t) => [t.name, t.clips.length]), [["Dialog", 2], ["Music", 1], ["FX", 1]]);
  assert.deepEqual(plan.markers, [{ sec: 2, name: "Scene 2" }, { sec: 5, name: "Cut" }]);
  assert.deepEqual(plan.skipped, []);
});

test("crossfade, fades, clip gain and gain keyframes", async () => {
  const [dialog] = (await readAaf(sequence())).tracks;
  const [a, b] = dialog.clips;
  assert.equal(a.name, "Dialog 01.wav");
  near(a.start, 1, 1e-9, "first clip starts after a second of filler");
  // The crossfade's cut point is 12 frames into the 25-frame transition that starts at 4 s.
  near(a.length, 3.48, 1e-9, "first clip ends at the cut");
  near(a.parts[0].offset, 2, 1e-9, "first clip plays from 2 s into the file");
  near(a.gainDb, -6, 1e-6, "clip gain");
  assert.equal(a.fadeOut, 0);
  near(b.start, 4.48, 1e-9, "second clip starts at the cut");
  near(b.parts[0].offset, 8.48, 1e-9, "second clip plays from the cut in its audio");
  near(b.length, 2.52, 1e-9, "second clip runs to its end");
  near(b.xf, 0.48, 1e-9, "the crossfade starts at the transition");
  near(b.fadeIn, 0.52, 1e-9, "and runs on past the cut");
  near(b.fadeOut, 0.4, 1e-9, "a fade-out where the clip meets filler");
  assert.equal(b.fadeOutLin, true);
  assert.equal(b.fadeInLin, false);
  assert.deepEqual(b.gain.map(([t, d]) => [t, +d.toFixed(3)]), [[0, 0], [1, -12]], "gain keyframes");
  assert.equal(b.gainDb, 0);
});

test("a stereo clip from two mono files, track gain, a muted clip of bare PCM", async () => {
  const plan = await readAaf(sequence());
  const [, music, fx] = plan.tracks;
  near(music.volumeDb, -3, 1e-6, "track gain");
  const [m] = music.clips;
  assert.equal(m.parts.length, 2, "one part per channel");
  assert.deepEqual(m.parts.map((p) => plan.sources.get(p.source).name), ["Score.L", "Score.R"]);
  const [door] = fx.clips;
  assert.equal(door.mute, true, "muted in the editor");
  near(door.start, 2, 1e-9, "after two seconds of filler");
  const src = plan.sources.get(door.parts[0].source);
  assert.deepEqual([src.channels, src.rate, src.bits], [1, 48000, 24]);
  const head = new Uint8Array(await src.blob.slice(0, 44).arrayBuffer());
  assert.equal(String.fromCharCode(...head.subarray(0, 4)), "RIFF", "bare PCM gets a WAV header");
  assert.equal(src.blob.size, 44 + 48000 * 2 * 3);
  // The embedded WAV comes back as the same bytes.
  const dlg = plan.sources.get(plan.tracks[0].clips[0].parts[0].source);
  assert.equal(dlg.blob.size, 44 + 48000 * 12 * 2);
});

test("joining two mono files into one stereo WAV", async () => {
  const { interleave, pcmOf } = await vite.ssrLoadModule("/src/arrange/aaf/pcm.ts");
  const l = wav({ frames: 70000, hz: [0] }), r = wav({ frames: 70000, hz: [0] });
  // Right channel negated so the two can be told apart.
  const rv = new DataView(r.buffer);
  for (let f = 0; f < 70000; f++) rv.setInt16(44 + f * 2, -rv.getInt16(44 + f * 2, true), true);
  const out = await interleave([new Blob([l]), new Blob([r])]);
  const p = await pcmOf(out);
  assert.deepEqual([p.channels, p.rate, p.bits, p.bytes], [2, 48000, 16, 70000 * 4]);
  const v = new DataView(await out.arrayBuffer());
  for (const f of [0, 1, 65535, 65536, 69999]) {
    assert.equal(v.getInt16(44 + f * 4, true), f % 32768, `left at ${f}`);
    assert.equal(v.getInt16(44 + f * 4 + 2, true), -(f % 32768) || 0, `right at ${f}`);
  }
  assert.equal(await interleave([new Blob([l]), new Blob([wav({ frames: 10, bits: 24, hz: [0] })])]), null, "formats must match");
});

test("importing into a project lines the sequence up with the picture by timecode", async () => {
  const { Model, PPQ } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const { importAaf } = await vite.ssrLoadModule("/src/arrange/aaf/apply.ts");
  const { nearestRate } = await vite.ssrLoadModule("/src/arrange/timecode.ts");
  const m = new Model(new loro.LoroDoc(), "anna");
  const rate = m.rate(), bpm = m.bpm();
  const files = new Map();
  const media = {
    importFile: async (f) => {
      const h = new DataView(await f.slice(0, 44).arrayBuffer());
      const channels = h.getUint16(22, true), bits = h.getUint16(34, true);
      files.set(f.name, channels);
      return { hash: `h:${f.name}`, name: f.name, rate, channels, frames: Math.floor((f.size - 44) / (channels * bits / 8)) };
    },
  };
  // The picture's first frame is 09:59:58:00, two seconds before the sequence, and plays at 1 s.
  const picture = { rate: nearestRate(25, false), tc: TC - 50, at: 1, offset: 0 };
  const report = await importAaf(new File([sequence()], "reel1.aaf"), { model: m, media, user: "anna", picture, group: (w) => w(), progress: () => {} });
  assert.deepEqual([...files], [["Dialog 01.wav", 1], ["Score.wav", 2], ["Door.wav", 1]], "the score's two files join into one stereo file");
  const sec = (tick) => tick / PPQ / (bpm / 60);
  const tracks = m.tracks();
  assert.deepEqual(tracks.map((t) => t.name), ["Dialog", "Music", "FX"]);
  near(tracks[1].volumeDb, -3, 1e-6, "track gain is the track's volume");
  const byTrack = (id) => m.clips().filter((c) => c.span.t === id).sort((a, b) => a.span.s - b.span.s);
  const [a, b] = byTrack(tracks[0].id);
  near(sec(a.span.s), 3 + 1, 1e-6, "sequence start at 3 s; clip a second in");
  assert.equal(a.span.o, 2 * rate);
  assert.equal(a.span.n, Math.round((sec(b.span.s) - sec(a.span.s)) * rate), "the first clip ends where the second starts");
  near(a.span.n, 3.48 * rate, sec(1) * rate, "at the cut");
  near(a.gainDb, -6, 1e-6, "clip gain");
  assert.equal(a.spot, true, "spotted to the picture");
  near(sec(b.span.s), 3 + 4.48, sec(0.5), "second clip at the cut, on the nearest tick");
  assert.equal(m.crossfades(m.clips(), () => Infinity).length, 1, "the two clips meet, so the crossfade finds both");
  assert.equal(b.xf, Math.round(0.48 * rate), "crossfade");
  assert.deepEqual(b.fades, [Math.round(0.52 * rate), Math.round(0.4 * rate), "eqp", "lin"]);
  assert.deepEqual(b.gp.map(([f, d]) => [f, +d.toFixed(3)]), [[b.span.o, 0], [b.span.o + b.span.n, -12]], "gain keyframes in source frames");
  const [music] = byTrack(tracks[1].id);
  assert.equal(music.blob, "h:Score.wav");
  assert.equal(music.ch, null);
  const [door] = byTrack(tracks[2].id);
  assert.equal(door.mute, true);
  near(sec(door.span.s), 3 + 2, 1e-6, "muted clip in place");
  assert.deepEqual(m.markers().map((x) => [+sec(x.tick).toFixed(6), x.name]), [[5, "Scene 2"], [8, "Cut"]]);
  assert.ok(report.imported[0].startsWith("3 audio tracks, 4 clips, 2 markers from the sequence Reel 1"), report.imported.join("\n"));
  assert.ok(report.changed.some((l) => l.includes("10:00:00:00")), report.changed.join("\n"));
});

test("without a picture the sequence plays from the song's start", async () => {
  const { Model } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const { importAaf } = await vite.ssrLoadModule("/src/arrange/aaf/apply.ts");
  const m = new Model(new loro.LoroDoc(), "anna");
  const media = { importFile: async (f) => ({ hash: `h:${f.name}`, name: f.name, rate: m.rate(), channels: 1, frames: 48000 * 12 }) };
  const report = await importAaf(new File([sequence()], "reel1.aaf"), { model: m, media, user: "anna", picture: null, group: (w) => w(), progress: () => {} });
  const { PPQ } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const dialog = m.tracks()[0].id;
  const first = m.clips().filter((c) => c.span.t === dialog).sort((a, b) => a.span.s - b.span.s)[0];
  near(first.span.s / PPQ / (m.bpm() / 60), 1, 1e-6, "the first clip a second after the song's start");
  assert.ok(report.changed.some((l) => l.includes("Add Video")), report.changed.join("\n"));
});

test("not an AAF file", async () => {
  await assert.rejects(readAaf(new Blob(["hello, this is not a compound file at all".repeat(20)])), /not a compound file/);
});

let failed = 0;
for (const [name, fn] of tests) {
  try {
    await fn();
    console.log(`ok   ${name}`);
  } catch (e) {
    failed++;
    console.log(`FAIL ${name}\n     ${e.message.split("\n").join("\n     ")}`);
  }
}
await vite.close();
console.log(failed ? `${failed} failed` : "aaf tests passed");
process.exit(failed ? 1 : 0);

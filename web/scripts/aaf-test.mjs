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
  assert.deepEqual(b.gain.map(([t, d]) => [t, +d.toFixed(3)]), [[0, -1.92], [1, -12]], "gain keyframes keep their times in the audio: the cut starts 0.48 s into a 0 to -12 dB line");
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
  assert.deepEqual(b.gp.map(([f, d]) => [f, +d.toFixed(3)]), [[b.span.o, -1.921], [b.span.o + b.span.n, -12]], "gain keyframes in source frames");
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

// ---------- Writing (./write.ts, ./sequence.ts) ----------

/** A mono 24-bit WAV of `frames` samples, as the export embeds them. */
const mono24 = (frames, hz) => wav({ frames, bits: 24, hz: [hz] });
const R = 48000;
const written = () => {
  const { writeAaf } = written.mod;
  const part = (source, ch, offset) => ({ source, ch, offset });
  const clip = (c) => ({ gainDb: 0, gain: [], fadeIn: 0, fadeOut: 0, fadeInLin: true, fadeOutLin: true, xf: null, mute: false, ...c });
  return writeAaf({
    name: "Song for Pro Tools", rate: R, tc: { start: 90000, fps: 25, df: false },
    sources: [
      { key: "vox", name: "Vox", frames: R * 10, channels: [mono24(R * 10, 220)] },
      { key: "gtr", name: "Guitar", frames: R * 6, channels: [mono24(R * 6, 330), mono24(R * 6, 440)] },
    ],
    tracks: [
      { name: "Vox", volumeDb: -4, pan: 0, clips: [
        clip({ name: "Verse", start: R, length: 2 * R, parts: [part("vox", 0, R / 2)], gainDb: -6, fadeIn: 4800, fadeOut: 9600, fadeOutLin: false }),
        clip({ name: "Chorus", start: 3 * R, length: 2 * R, parts: [part("vox", 0, 4 * R)], xf: 2400, fadeIn: 2400, xfLin: false,
          gain: [[0, 0], [R, -12], [2 * R, -12]] }),
        clip({ name: "Ad lib", start: 6 * R, length: R, parts: [part("vox", 0, 8 * R)], mute: true }),
      ] },
      { name: "Guitar", volumeDb: 0, pan: -0.5, clips: [clip({ name: "Riff", start: 0, length: 4 * R, parts: [part("gtr", 0, 0), part("gtr", 1, 0)] })],
        volume: [[0, 0], [2 * R, -6]] },
    ],
    markers: [{ at: R, name: "Verse" }, { at: 3 * R, name: "Chorus" }],
    random: (() => { let x = 1; return () => ((x = (x * 16807) % 2147483647) / 2147483647); })(), now: new Date(Date.UTC(2026, 9, 28)),
  });
};

test("an exported sequence reads back: tracks, clips, stereo, gain, fades, crossfade, mute, timecode, markers", async () => {
  written.mod = await vite.ssrLoadModule("/src/arrange/aaf/write.ts");
  const blob = written();
  if (process.env.AAF_OUT) (await import("node:fs")).writeFileSync(process.env.AAF_OUT, new Uint8Array(await blob.arrayBuffer()));
  const plan = await readAaf(blob);
  assert.equal(plan.app, "Togeda");
  assert.equal(plan.name, "Song for Pro Tools");
  assert.deepEqual([plan.tc, plan.fps, plan.df], [90000, 25, false]);
  assert.deepEqual(plan.markers, [{ sec: 1, name: "Verse" }, { sec: 3, name: "Chorus" }]);
  assert.deepEqual(plan.tracks.map((t) => [t.name, t.clips.length]), [["Vox", 3], ["Guitar", 1]]);
  near(plan.tracks[0].volumeDb, -4, 1e-6, "track volume");
  const [verse, chorus, adlib] = plan.tracks[0].clips;
  near(verse.start, 1, 1e-9, "verse start"); near(verse.length, 2, 1e-9, "verse length, to the crossfade's cut");
  near(verse.parts[0].offset, 0.5, 1e-9, "verse offset");
  near(verse.gainDb, -6, 1e-6, "clip gain");
  near(verse.fadeIn, 0.1, 1e-9, "fade-in"); assert.equal(verse.fadeInLin, true);
  near(chorus.start, 3, 1e-9, "chorus at the edit"); near(chorus.length, 2, 1e-9, "chorus length");
  near(chorus.parts[0].offset, 4, 1e-9, "chorus offset");
  near(chorus.xf, 0.05, 1e-9, "crossfade before the edit"); near(chorus.fadeIn, 0.05, 1e-9, "and after");
  assert.equal(chorus.fadeInLin, false, "an equal-power crossfade");
  near(chorus.gain[0][1], 0, 1e-6, "gain line start"); near(chorus.gain.at(-1)[1], -12, 1e-6, "gain line end");
  assert.ok(chorus.gain.length > 3, "the line in dB has points between, so it stays straight in dB");
  assert.equal(adlib.mute, true); near(adlib.start, 6, 1e-9, "muted clip in place");
  const riff = plan.tracks[1].clips[0];
  assert.deepEqual(riff.parts.map((p) => plan.sources.get(p.source).name), ["Guitar.L", "Guitar.R"], "stereo as two mono files");
  for (const s of plan.sources.values()) assert.deepEqual([s.channels, s.rate, s.bits], [1, R, 24], s.name);
  const vox = plan.sources.get(verse.parts[0].source);
  assert.equal(vox.blob.size, 44 + R * 10 * 3, "the WAV is in the file");
  assert.ok(plan.changed.some((l) => l.includes("automation")), "volume automation is noted on import");
});

test("the file's definitions are the ones Pro Tools and Premiere write", async () => {
  const { AafFile, P } = await vite.ssrLoadModule("/src/arrange/aaf/objects.ts");
  const f = await AafFile.open(written());
  assert.equal(f.header.u16(0x3b01), 0x4949, "little-endian");
  const content = await f.header.ref(P.HeaderContent);
  const mobs = await content.list(P.Mobs);
  assert.deepEqual(["CompositionMob", "MasterMob", "SourceMob"].map((c) => mobs.filter((m) => m.is(c)).length), [1, 2, 3]);
  assert.equal((await content.list(P.EssenceData)).length, 3, "one embedded file per channel");
});

test("a project goes out as AAF and comes back the same: clips, takes' sound, gain lines, fades, crossfade, stereo, mute", async () => {
  const { Model, PPQ } = await vite.ssrLoadModule("/src/arrange/model.ts");
  const { aafSequence } = await vite.ssrLoadModule("/src/arrange/aaf/sequence.ts");
  const { writeAaf } = await vite.ssrLoadModule("/src/arrange/aaf/write.ts");
  const { importAaf } = await vite.ssrLoadModule("/src/arrange/aaf/apply.ts");
  const m = new Model(new loro.LoroDoc(), "anna");
  const rate = m.rate(), bar = m.ticksPerBar(), tick = (sec) => sec * (m.bpm() / 60) * PPQ;
  const tone = (frames, hz) => Float32Array.from({ length: frames }, (_, i) => Math.sin((2 * Math.PI * hz * i) / rate) * 0.5);
  const pcm = { vox: { channels: [tone(rate * 20, 220)], frames: rate * 20 }, gtr: { channels: [tone(rate * 8, 330), tone(rate * 8, 440)], frames: rate * 8 } };
  const track = (name, clips, more = {}) => ({ kind: "audio", name, color: 0, volumeDb: 0, pan: 0, mute: false, fx: [], sends: [], out: null, auto: [], clips, ...more });
  m.importProject({ bpm: null, sig: null, clearEmpty: true, master: null, markers: [{ tick: bar, name: "Verse" }], tracks: [
    track("Vox", [
      { tick: bar, blob: "vox", frames: rate * 2, offset: rate, name: "Verse", fades: [4800, 0, "lin", "lin"], gainDb: -3 },
      { tick: bar + tick(2), blob: "vox", frames: rate * 2, offset: rate * 6, name: "Chorus", fades: [2400, 9600, "eqp", "eqp"], xf: 2400,
        gp: [[rate * 6, 0], [rate * 8, -6]] },
    ], { volumeDb: -2, pan: 0.25 }),
    track("Gtr", [{ tick: 0, blob: "gtr", frames: rate * 4, offset: 0, name: "Riff", fades: null, mute: true }]),
  ] });
  const media = { get: (h) => pcm[h], name: (h) => ({ vox: "Vox take.wav", gtr: "Guitar.wav" })[h] };
  const seq = aafSequence(m, media, { warps: { live: () => null }, picture: null, title: "Out and back" });
  assert.deepEqual(seq.missing, []);
  const blob = writeAaf(seq.out);

  const back = new Model(new loro.LoroDoc(), "ben");
  const files = [];
  const report = await importAaf(new File([blob], "out.aaf"), { model: back, user: "ben", picture: null, group: (w) => w(), progress: () => {},
    media: { importFile: async (f) => { files.push(f.name); const h = new DataView(await f.slice(0, 44).arrayBuffer());
      return { hash: f.name, name: f.name, rate, channels: h.getUint16(22, true), frames: (f.size - 44) / (3 * h.getUint16(22, true)) }; } } });
  assert.deepEqual(files.sort(), ["Guitar.wav", "Vox take.wav"], "the guitar's two files join again");
  const tracks = back.tracks();
  assert.deepEqual(tracks.map((t) => [t.name, +t.volumeDb.toFixed(6)]), [["Vox", -2], ["Gtr", 0]]);
  const clipsOf = (t) => back.clips().filter((c) => c.span.t === t.id).sort((a, b) => a.span.s - b.span.s);
  const [verse, chorus] = clipsOf(tracks[0]);
  near(verse.span.s, bar, 0.5, "verse on its bar"); assert.equal(verse.span.o, rate); assert.equal(verse.span.n, rate * 2);
  near(verse.gainDb, -3, 1e-6, "clip gain"); assert.deepEqual(verse.fades.slice(0, 1), [4800]);
  near(chorus.span.s, bar + tick(2), 0.5, "chorus at the edit"); assert.equal(chorus.span.o, rate * 6); assert.equal(chorus.span.n, rate * 2);
  assert.equal(chorus.xf, 2400, "the crossfade starts as long before the edit");
  assert.deepEqual(chorus.fades, [2400, 9600, "eqp", "eqp"], "fades and shapes");
  near(chorus.gp[0][1], 0, 1e-3, "gain line start"); near(chorus.gp.at(-1)[1], -6, 1e-3, "gain line end");
  assert.equal(back.crossfades(back.clips(), () => Infinity).length, 1);
  const [riff] = clipsOf(tracks[1]);
  assert.deepEqual([riff.blob, riff.ch, riff.mute], ["Guitar.wav", null, true]);
  near(back.markers()[0].tick, bar, 0.5, "marker");
  assert.equal(report.skipped.length, 0, report.skipped.join("\n"));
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

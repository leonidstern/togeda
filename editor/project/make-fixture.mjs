// Writes a big .togeda the way the page does (web/src/arrange/songFile.ts layout, model.ts keys):
// song.loro = Loro snapshot with tree "structure", map "clips", map "meta".
// Usage: node make-fixture.mjs [out.togeda] [tracks=100] [clips=5000] [ops=50000]
import { createRequire } from "node:module";
import { writeFileSync, mkdirSync } from "node:fs";
import { createHash, randomBytes } from "node:crypto";
import { crc32 } from "node:zlib";
const require = createRequire(new URL("./package.json", import.meta.url));
const { LoroDoc, LoroMap } = require("loro-crdt");

const out = process.argv[2] ?? new URL("../fixtures/big.togeda", import.meta.url).pathname;
const TRACKS = Number(process.argv[3] ?? 100), CLIPS = Number(process.argv[4] ?? 5000), OPS = Number(process.argv[5] ?? 50000);
const PPQ = 960, RATE = 48000, BPM = 124;
let seed = 12345;
const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32);
const newId = () => randomBytes(12).toString("base64url");
const sha = (s) => createHash("sha256").update(s).digest("hex");

const doc = new LoroDoc();
doc.setPeerId(1n);
const tree = doc.getTree("structure"), clipMap = doc.getMap("clips"), meta = doc.getMap("meta");
meta.set("bpm", BPM); meta.set("rate", RATE);
const tracks = [];
for (let i = 0; i < TRACKS; i++) {
  const n = tree.createNode();
  n.data.set("id", n.id); n.data.set("kind", "audio"); n.data.set("name", `Track ${i + 1}`);
  n.data.set("color", i % 12); n.data.set("volumeDb", 0); n.data.set("pan", 0); n.data.set("mute", false);
  if (i % 10 === 9) n.data.set("midi", true);
  tracks.push({ id: n.id, midi: i % 10 === 9 });
}
doc.commit();
const blobs = Array.from({ length: 300 }, (_, i) => sha(`audio-${i}`));
const clipIds = [];
for (let i = 0; i < CLIPS; i++) {
  const t = tracks[i % TRACKS], id = newId();
  const m = clipMap.setContainer(id, new LoroMap());
  const beats = t.midi ? 4 : 2 + Math.floor(rnd() * 14);
  const start = Math.floor(i / TRACKS) * 16 * PPQ + Math.floor(rnd() * 4) * PPQ;
  const frames = Math.round(beats * 60 / (t.midi ? 120 : BPM) * RATE);
  m.set("kind", "audio");
  m.set("span", { t: t.id, s: start, o: 0, n: frames });
  m.set("name", t.midi ? `MIDI ${i}` : `Clip ${i}`);
  m.set("blob", t.midi ? null : blobs[i % blobs.length]);
  m.set("gainDb", 0); m.set("ct", i); m.set("deleted", null);
  if (t.midi) {
    m.set("midi", true); m.set("wb", 120);
    for (let k = 0; k < 16; k++) m.set(`n:${newId()}`, [48 + Math.floor(rnd() * 24), k * (PPQ / 2) * 1, PPQ / 2, 100]);
  }
  clipIds.push({ id, t, start, frames });
  if (i % 200 === 199) doc.commit();
}
doc.commit();
// History: edits over time (moves, renames, gain), committed in small groups.
for (let k = 0; k < OPS; k++) {
  const c = clipIds[Math.floor(rnd() * clipIds.length)], m = clipMap.get(c.id);
  const r = k % 3;
  if (r === 0) { c.start += PPQ; m.set("span", { t: c.t.id, s: c.start, o: 0, n: c.frames }); }
  else if (r === 1) m.set("name", `Clip ${k}`);
  else m.set("gainDb", Math.round(rnd() * 12 - 6));
  if (k % 50 === 49) doc.commit();
}
doc.commit();

// Stored zip (as zipwrite.ts).
const le = (n, b) => { const x = Buffer.alloc(b); x.writeUIntLE(n, 0, b); return x; };
function zip(entries) {
  const parts = [], cen = []; let off = 0;
  for (const [name, data] of entries) {
    const nm = Buffer.from(name), crc = crc32(data) >>> 0;
    const lh = Buffer.concat([le(0x04034b50, 4), le(20, 2), le(0, 2), le(0, 2), le(0, 2), le(0x21, 2), le(crc, 4), le(data.length, 4), le(data.length, 4), le(nm.length, 2), le(0, 2), nm]);
    cen.push(Buffer.concat([le(0x02014b50, 4), le(20, 2), le(20, 2), le(0, 2), le(0, 2), le(0, 2), le(0x21, 2), le(crc, 4), le(data.length, 4), le(data.length, 4), le(nm.length, 2), le(0, 2), le(0, 2), le(0, 2), le(0, 2), le(0, 4), le(off, 4), nm]));
    parts.push(lh, Buffer.from(data)); off += lh.length + data.length;
  }
  const cd = Buffer.concat(cen);
  return Buffer.concat([...parts, cd, le(0x06054b50, 4), le(0, 2), le(0, 2), le(entries.length, 2), le(entries.length, 2), le(cd.length, 4), le(off, 4), le(0, 2)]);
}
const snap = doc.export({ mode: "snapshot" });
const info = Buffer.from(JSON.stringify({ format: 1, project: "00000000-0000-4000-8000-000000000001", name: "Big Fixture", at: Date.now() }));
mkdirSync(new URL(".", `file://${out}`).pathname, { recursive: true });
writeFileSync(out, zip([["togeda.json", info], ["song.loro", snap]]));

// A few PKS1 peaks files (bridge/src/core/MediaStore.cpp layout) for the first blobs.
const media = out.replace(/[^/]*$/, "media/cache"); mkdirSync(media, { recursive: true });
for (const h of blobs.slice(0, 8)) {
  const frames = RATE * 4, levels = [64, 512, 4096, 32768], ch = 2;
  const counts = levels.map((l) => Math.ceil(frames / l));
  const head = Buffer.concat([Buffer.from("PKS1"), le(RATE, 4), le(ch, 4), le(frames, 6), le(0, 2), le(4, 4), ...levels.flatMap((l, i) => [le(l, 4), le(counts[i], 4)])]);
  const body = Buffer.alloc(counts.reduce((a, c) => a + c * ch * 2, 0));
  for (let i = 0; i < body.length; i += 2) { const a = Math.floor(rnd() * 100); body.writeInt8(-a, i); body.writeInt8(a, i + 1); }
  writeFileSync(`${media}/${h}.peaks-v1`, Buffer.concat([head, body]));
}
console.log(`wrote ${out}: ${snap.length} byte snapshot, ${doc.opCount()} ops, ${tracks.length} tracks, ${clipIds.length} clips`);

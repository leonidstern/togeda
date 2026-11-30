// Same open as the Rust bench, with loro-crdt Wasm (the page's engine): unzip, import snapshot, read
// tracks (tree order), clips, notes, bpm. Usage: node bench-js.mjs [file.togeda] [runs=5]
// Each run is in-process, so only run 1 is cold; memory is the process's peak RSS (VmHWM).
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { inflateRawSync } from "node:zlib";
const require = createRequire(new URL("./package.json", import.meta.url));
const { LoroDoc } = require("loro-crdt");
const path = process.argv[2] ?? new URL("../fixtures/big.togeda", import.meta.url).pathname;
const runs = Number(process.argv[3] ?? 5);
const rss = () => Number(readFileSync("/proc/self/status", "utf8").match(/VmHWM:\s+(\d+)/)[1]) / 1024;

function entry(buf, want) { // minimal zip reader (central directory)
  const eocd = buf.lastIndexOf(Buffer.from([0x50, 0x4b, 5, 6]));
  let p = buf.readUInt32LE(eocd + 16);
  for (let i = 0, n = buf.readUInt16LE(eocd + 10); i < n; i++) {
    const method = buf.readUInt16LE(p + 10), csize = buf.readUInt32LE(p + 20), nl = buf.readUInt16LE(p + 28), el = buf.readUInt16LE(p + 30), cl = buf.readUInt16LE(p + 32), lh = buf.readUInt32LE(p + 42);
    const name = buf.toString("utf8", p + 46, p + 46 + nl);
    if (name === want) { const start = lh + 30 + buf.readUInt16LE(lh + 26) + buf.readUInt16LE(lh + 28); const d = buf.subarray(start, start + csize); return method ? inflateRawSync(d) : d; }
    p += 46 + nl + el + cl;
  }
  return null;
}
function open() {
  const buf = readFileSync(path);
  const doc = new LoroDoc();
  doc.import(new Uint8Array(entry(buf, "song.loro")));
  const meta = doc.getMap("meta").toJSON();
  const bpm = meta.bpm ?? 120, rate = meta.rate ?? 48000;
  const tracks = [], index = new Map();
  const walk = (nodes, depth) => { for (const n of nodes) {
    const d = n.data; if (d.get("deleted")) continue;
    if (d.get("group") === true) { if (depth < 8) walk(n.children() ?? [], depth + 1); continue; }
    if (d.get("kind") !== "audio") continue;
    index.set(n.id, tracks.length);
    tracks.push({ id: n.id, name: d.get("name") ?? "Track", color: d.get("color") ?? 0, midi: d.get("midi") === true, clips: [] });
  } };
  walk(doc.getTree("structure").roots(), 0);
  const all = doc.getMap("clips").toJSON();
  const rows = Object.entries(all).filter(([, c]) => c.kind === "audio" && !c.deleted).sort((a, b) => (a[1].ct ?? 0) - (b[1].ct ?? 0) || (a[0] < b[0] ? -1 : 1));
  for (const [id, c] of rows) {
    const ti = index.get(c.span?.t); if (ti === undefined) continue;
    const midi = c.midi === true, wb = midi ? 120 : (c.warp !== undefined && c.wb) || bpm;
    const notes = [];
    if (midi) for (const k in c) if (k.startsWith("n:")) { const v = c[k]; if (v[2] > 0) notes.push([v[0], v[1] / 960, v[2] / 960]); }
    tracks[ti].clips.push({ id, name: c.name ?? "", start: c.span.s / 960, len: c.span.n / (60 / wb * rate), hash: c.blob ?? null, notes });
  }
  return { bpm, tracks };
}
const times = []; let p;
for (let i = 0; i < runs; i++) { const t = performance.now(); p = open(); times.push(performance.now() - t); console.log(`run ${i + 1}: ${times[i].toFixed(1)} ms${i ? "" : " (cold)"}`); }
const s = [...times].sort((a, b) => a - b);
console.log(`node+wasm: tracks=${p.tracks.length} clips=${p.tracks.reduce((a, t) => a + t.clips.length, 0)} cold_ms=${times[0].toFixed(1)} median_ms=${s[s.length >> 1].toFixed(1)} peak_rss_mb=${rss().toFixed(1)}`);

#!/usr/bin/env node
// User-flow parity: the OLD app (web/src/arrange TypeScript model, the Node `togeda`, the page's snapshot writer)
// against the NEW native app (the Rust Editor under crates/app and crates/editor_core, the Rust snapshot writer),
// both ending in the same C++ engine (togeda-render). Each flow runs the same user steps on two copies of one project,
// then compares
//   * the project each side holds (names, levels, clips' places, fades, warp, automation, tempo, sections: ids
//     masked, since each side makes its own), and
//   * where the engine can render (TOGEDA_RENDER set): the mix and every track's stem WAV, sample by sample
//     (bit-identical, or a null of -100 dB or lower).
//
// What "old" and "new" are in each flow:
//   old  = the Node CLI (togeda.mjs) on its copy, bouncing through the page's own snapshot (Engine.fill) and togeda-render;
//          gesture and record flows run the page's model through apply-ts.mjs with the values the page's code writes.
//   new  = the Rust CLI (crates/cli, the same project::edit::Editor the GPUI editor calls), or `flow_tool` (crates/
//          editor_core/examples/flow_tool.rs: EditDoc gestures, record, clean copy, Share's plan) and the snapshot the
//          app hands the engine (editor_core::session::build_snapshot), rendered by togeda-render.
//
//   cargo build --release -p togeda-cli -p togeda-project --bins -p togeda-editor-core --examples
//   TOGEDA_RENDER=<togeda-render> node crates/project/parity/flows.mjs [--only <flow>] [--report <file>] [--keep]
// Without TOGEDA_RENDER the render checks are SKIPPED (the model checks still run). Exit 1 when a check fails.
import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "./lib.mjs";
import { dumpTs } from "./dump-ts.mjs";
import { diff, dumpRust } from "./compare.mjs";
import { applyFile } from "./apply-ts.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../../..");
const NODE_CLI = process.env.TOGEDA_NODE ?? join(ROOT, "web/scripts/headless/togeda.mjs");
const first = (...c) => c.find((p) => p && existsSync(p));
const target = process.env.CARGO_TARGET_DIR ?? join(ROOT, "target");
const RS = process.env.TOGEDA_RS ?? first(join(target, "release/togeda"));
const FLOW = process.env.TOGEDA_FLOW_TOOL ?? first(join(target, "release/examples/flow_tool"));
const HOST = process.env.TOGEDA_HOST && existsSync(process.env.TOGEDA_HOST) ? process.env.TOGEDA_HOST : null;
const RENDER = process.env.TOGEDA_RENDER && existsSync(process.env.TOGEDA_RENDER) ? process.env.TOGEDA_RENDER : null;
const argv = process.argv.slice(2);
const arg = (n) => (argv.includes(n) ? argv[argv.indexOf(n) + 1] : null);
const only = arg("--only"), reportFile = arg("--report"), keep = argv.includes("--keep");
for (const [what, p] of [["the Rust CLI (cargo build --release -p togeda-cli)", RS], ["flow_tool (cargo build --release -p togeda-editor-core --examples)", FLOW]]) {
  if (!p) { console.error(`missing ${what}`); process.exit(2); }
}

const env = { ...process.env, TOGEDA_NO_WINDOW: "1", TOGEDA_AUTOSERVE: "0", TOGEDA_NO_WARM: "1" };
delete env.TOGEDA_AGENT; delete env.TOGEDA_THREAD; delete env.TOGEDA_GUARD;
if (RENDER) env.TOGEDA_RENDER = RENDER;
if (HOST) env.TOGEDA_PLUGIN_HOST = HOST;
const sh = (bin, args, extra = {}) => { const r = spawnSync(bin, args, { encoding: "utf8", env: { ...env, ...extra }, maxBuffer: 256 << 20 }); return { code: r.status ?? -1, out: r.stdout ?? "", err: r.stderr ?? "" }; };
const node = (args) => sh(process.execPath, [NODE_CLI, ...args]);
const rust = (args) => sh(RS, args);
const tool = (args) => sh(FLOW, args);

// ---------- reporting ----------
const lines = [];
let pass = 0, fail = 0, skip = 0;
const say = (s) => { lines.push(s); console.log(s); };
const ok = (flow, what, detail = "") => { pass++; say(`PASS ${flow}: ${what}${detail ? `  (${detail})` : ""}`); };
const bad = (flow, what, detail) => { fail++; say(`FAIL ${flow}: ${what}`); for (const l of String(detail).split("\n").slice(0, 25)) say(`    ${l}`); };
const skipped = (flow, what, why) => { skip++; say(`SKIP ${flow}: ${what}  (${why})`); };

// ---------- WAV ----------
/** A WAV's samples as one Float64Array (interleaved), its channel count and rate. PCM 16/24/32 and float 32. */
function readWav(path) {
  const b = readFileSync(path);
  let at = 12, fmt = null, data = null;
  while (at + 8 <= b.length) {
    const id = b.toString("ascii", at, at + 4), size = b.readUInt32LE(at + 4);
    if (id === "fmt ") { fmt = { tag: b.readUInt16LE(at + 8), ch: b.readUInt16LE(at + 10), rate: b.readUInt32LE(at + 12), bits: b.readUInt16LE(at + 22) }; if (fmt.tag === 0xfffe) fmt.tag = b.readUInt16LE(at + 32); }
    if (id === "data") { data = b.subarray(at + 8, Math.min(b.length, at + 8 + size)); break; }
    at += 8 + size + (size & 1);
  }
  if (!fmt || !data) throw new Error(`${path}: not a WAV`);
  const bytes = fmt.bits / 8, n = Math.floor(data.length / bytes), out = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    const o = i * bytes;
    out[i] = fmt.tag === 3 ? data.readFloatLE(o) : bytes === 2 ? data.readInt16LE(o) / 32768 : bytes === 3 ? data.readIntLE(o, 3) / 8388608 : data.readInt32LE(o) / 2147483648;
  }
  return { ...fmt, samples: out };
}
/** The null of two renders: the level of their difference under the first, in dB (-Infinity: identical). */
function nullOf(a, b) {
  if (a.ch !== b.ch || a.rate !== b.rate) return { err: `format differs (${a.ch} ch ${a.rate} Hz vs ${b.ch} ch ${b.rate} Hz)` };
  if (a.samples.length !== b.samples.length) return { err: `length differs (${a.samples.length / a.ch} vs ${b.samples.length / b.ch} frames)` };
  let d = 0, s = 0, peak = 0, same = 0;
  for (let i = 0; i < a.samples.length; i++) { const e = a.samples[i] - b.samples[i]; d += e * e; s += a.samples[i] * a.samples[i]; peak = Math.max(peak, Math.abs(a.samples[i])); if (e === 0) same++; }
  const db = d === 0 ? -Infinity : s === 0 ? Infinity : 10 * Math.log10(d / s);
  return { db, identical: d === 0, peak, frames: a.samples.length / a.ch, silent: peak === 0 };
}

// ---------- the model each side holds, as one comparable shape ----------
const r3 = (x) => (typeof x === "number" ? Math.round(x * 1000) / 1000 : x);
/** A dump without ids: tracks, clips, mix, automation, tempo and sections by their names and places. */
function shape(d) {
  const name = new Map([...d.tracks, ...d.returns, ...(d.main ? [d.main] : [])].map((t) => [t.id, t.name]));
  const nm = (id) => name.get(id) ?? (id === null ? null : "?");
  const track = (t) => ({
    name: t.name, volumeDb: r3(t.volumeDb), pan: r3(t.pan), mute: !!t.mute, midi: !!t.midi, group: !!t.group, vca: !!t.vca, off: !!t.off, safe: !!t.safe,
    out: nm(t.out), sends: Object.entries(t.sends ?? {}).map(([r, v]) => [nm(r), r3(v.db ?? v[0]), !!(v.pre ?? v[1])]).sort(), parent: nm(t.parent),
    fx: t.fx.map((f) => [f.plugin, f.name, f.bypass]), lanes: (t.lanes ?? []).map((l) => [l.name, l.by, l.src]),
    comps: (t.comps ?? []).map((c) => [c.s, c.e, (t.lanes.find((l) => l.id === c.lane) ?? {}).name ?? ""]).sort(),
  });
  const laneName = (c) => { const t = [...d.tracks, ...d.returns].find((x) => x.id === c.span.t); return c.lane ? (t?.lanes.find((l) => l.id === c.lane)?.name ?? "?") : null; };
  const clips = d.clips.filter((c) => !c.deleted).map((c) => ({
    track: nm(c.span.t), name: c.name, s: c.span.s, o: r3(c.span.o), n: r3(c.span.n), blob: c.blob, gainDb: r3(c.gainDb), fades: c.fades, xf: c.xf,
    warp: c.warp, wb: c.wb, wm: c.wm, mute: c.mute, lane: laneName(c), ch: c.ch,
  })).sort((a, b) => JSON.stringify(a) < JSON.stringify(b) ? -1 : 1);
  return {
    bpm: d.bpm, sig: d.sig, tempoPoints: d.tempoPoints.map((p) => [p.tick, p.bpm, p.ramp]), sigChanges: d.sigChanges.map((s) => [s.bar, s.n, s.d]),
    tracks: d.tracks.map(track), returns: d.returns.map(track), main: d.main ? { volumeDb: r3(d.main.volumeDb) } : null, clips,
    autoLanes: d.autoLanes.map((l) => ({ node: nm(l.node), target: l.target, read: l.read, pts: l.pts.map((p) => [p.tick, r3(p.v ?? p.value), p.hold ?? p.jump ?? null]) }))
      .sort((a, b) => JSON.stringify(a) < JSON.stringify(b) ? -1 : 1),
    markers: d.markers.map((m) => [m.tick, m.name]).sort(),
  };
}
const plain = (x) => JSON.parse(JSON.stringify(x));

// ---------- the start project: made by the old app's CLI, with real audio ----------
const work = mkdtempSync(join(tmpdir(), "togeda-flows-"));
function wav(path, hz, secs, { amp = 8000, ch = 1 } = {}) {
  const n = Math.round(48000 * secs), b = Buffer.alloc(44 + n * 2 * ch);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2 * ch, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(ch, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(96000 * ch, 28); b.writeUInt16LE(2 * ch, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2 * ch, 40);
  for (let i = 0; i < n; i++) for (let c = 0; c < ch; c++) b.writeInt16LE(Math.round(Math.sin((2 * Math.PI * hz * i * (1 + c * 0.01)) / 48000) * amp * (1 - 0.5 * (i / n))), 44 + (i * ch + c) * 2);
  writeFileSync(path, b);
}
const audio = join(work, "audio");
mkdirSync(audio);
wav(join(audio, "kick.wav"), 60, 1.5); wav(join(audio, "snare.wav"), 220, 0.9); wav(join(audio, "bass.wav"), 55, 6);
wav(join(audio, "pad.wav"), 330, 3.25, { ch: 2 }); wav(join(audio, "hat.wav"), 3000, 0.5, { amp: 4000 }); wav(join(audio, "take.wav"), 440, 4, { amp: 6000 });

const base = join(work, "base", "Flows");
const setup = [
  ["new", base], ["import", base, join(audio, "kick.wav"), "--at", "1"], ["import", base, join(audio, "snare.wav"), "--at", "2"],
  ["import", base, join(audio, "bass.wav"), "--at", "1"], ["import", base, join(audio, "pad.wav"), "--at", "3"],
  ["import", base, join(audio, "hat.wav"), "--track", "kick", "--at", "3"], ["mix", base, "kick", "--volume", "-3"],
  ["return", base], ["section", base, "1", "Intro"], ["section", base, "3", "Verse"],
];
for (const s of setup) { const r = node(s); if (r.code) { console.error(`fixture step failed: ${s.join(" ")}\n${r.err}${r.out}`); process.exit(2); } }
const fileOf = (dir) => join(dir, "Flows.togeda");
const startDump = plain(dumpRust(fileOf(base)));
const clipId = (n) => startDump.clips.find((c) => c.name === n)?.id;
const trackId = (n) => startDump.tracks.find((t) => t.name === n)?.id;
const IDS = Object.fromEntries(["kick", "snare", "bass", "pad", "hat"].map((n) => [n, clipId(n)]));

/** Two copies of the start project for one flow. */
function copies(flow) {
  const o = join(work, flow, "old", "Flows"), n = join(work, flow, "new", "Flows");
  cpSync(base, o, { recursive: true }); cpSync(base, n, { recursive: true });
  return { old: o, neu: n };
}
const fill = (args, P) => args.map((a) => a.replaceAll("{P}", P).replace(/\{(\w+)\}/g, (_, k) => IDS[k] ?? `{${k}}`));

// ---------- checks ----------
let lib;
async function modelCheck(flow, oldFile, newFile, what = "the project reads the same") {
  const a = shape(plain(await dumpTs(oldFile, lib))), b = shape(plain(dumpRust(newFile)));
  const d = diff(a, b);
  if (!d.length) return ok(flow, what, `${a.tracks.length} tracks, ${a.clips.length} clips, ${a.autoLanes.length} lanes`);
  bad(flow, `${what}: ${d.length} differences`, d.slice(0, 12).map(([p, x, y]) => `${p}\n  old: ${JSON.stringify(x)?.slice(0, 150)}\n  new: ${JSON.stringify(y)?.slice(0, 150)}`).join("\n"));
}
/** The mix and every track's stem from both sides: the old app's bounce, the new app's snapshot, the same engine. */
function renderCheck(flow, oldDir, newDir, { stems = true, viaApp = false } = {}) {
  if (!RENDER) return skipped(flow, "mix and stems render the same", "no TOGEDA_RENDER (togeda-render)");
  if (viaApp && !HOST) return skipped(flow, "mix and stems render the same", "no TOGEDA_HOST (daw-bridge-headless)");
  const out = join(work, flow, "wav");
  mkdirSync(join(out, "old", "stems"), { recursive: true }); mkdirSync(join(out, "new", "stems"), { recursive: true });
  const o = node(["bounce", oldDir, join(out, "old", "mix.wav"), "--tail", "0", "--json"]);
  if (o.code) return bad(flow, "the old app's bounce failed", o.err + o.out);
  const frames = JSON.parse(o.out)?.result?.frames ?? JSON.parse(o.out)?.frames;
  // New: the snapshot the app hands the engine, rendered offline; or (plug-ins) the app's own export through its engine.
  const n = viaApp ? tool(["export", newDir, join(out, "new", "app-mix")]) : tool(["render", newDir, join(out, "new", "mix.wav"), ...(frames ? ["--frames", String(frames)] : []), ...(stems ? ["--stems", join(out, "new", "stems")] : [])]);
  if (n.code) return bad(flow, "the new app's render failed", n.err + n.out);
  const own = JSON.parse(n.out.trim().split("\n").pop()).frames;
  if (viaApp) cpSync(join(out, "new", "app-mix", "flow.wav"), join(out, "new", "mix.wav"));
  // The song's length is part of the answer: the old app's end and the new app's end must agree (checked below).
  const cmp = nullOf(readWav(join(out, "old", "mix.wav")), readWav(join(out, "new", "mix.wav")));
  const verdict = (c, what) => c.err ? bad(flow, `${what}: ${c.err}`, "") : c.silent ? bad(flow, `${what}: both are silent (the flow proves nothing)`, "")
    : c.identical || c.db <= -100 ? ok(flow, what, c.identical ? `bit-identical, ${c.frames} frames` : `null ${c.db.toFixed(1)} dB, ${c.frames} frames`)
      : bad(flow, `${what}: null only ${c.db.toFixed(1)} dB`, `peak ${c.peak.toFixed(3)}, ${c.frames} frames`);
  verdict(cmp, "the mix renders the same");
  if (frames && Math.abs(own - frames) > 0) bad(flow, "the song's end differs", `old ${frames} frames, new ${own}`);
  if (!stems) return;
  const so = node(["bounce", oldDir, join(out, "old", "stems"), "--stems", "--tail", "0", "--json"]);
  if (so.code) return bad(flow, "the old app's stems failed", so.err + so.out);
  if (viaApp) {
    const ns = tool(["export", newDir, join(out, "new", "app-stems"), "--stems"]);
    if (ns.code) return bad(flow, "the new app's stems failed", ns.err + ns.out);
    for (const f of readdirSync(join(out, "new", "app-stems"))) if (!f.startsWith("00 ")) cpSync(join(out, "new", "app-stems", f), join(out, "new", "stems", f));
  }
  const names = (d) => readdirSync(d).filter((f) => f.endsWith(".wav")).map((f) => [f.replace(/^.* - /, "").replace(/^\d+ /, ""), join(d, f)]);
  const oldStems = new Map(names(join(out, "old", "stems"))), newStems = new Map(names(join(out, "new", "stems")));
  const rows = [];
  for (const [nm, p] of newStems) {
    const q = oldStems.get(nm);
    if (!q) { bad(flow, `stem ${nm}: the old app made none`, [...oldStems.keys()].join(", ")); continue; }
    const c = nullOf(readWav(q), readWav(p));
    // A silent track is a fine stem (a muted one); only a difference fails.
    if (c.err) bad(flow, `stem ${nm}: ${c.err}`, "");
    else if (c.identical || c.db <= -100) rows.push(`${nm} ${c.identical ? "identical" : `${c.db.toFixed(0)} dB`}`);
    else bad(flow, `stem ${nm}: null only ${c.db.toFixed(1)} dB`, `${c.frames} frames`);
  }
  for (const nm of oldStems.keys()) if (!newStems.has(nm)) bad(flow, `stem ${nm}: the new app made none`, [...newStems.keys()].join(", "));
  if (rows.length) ok(flow, "every stem renders the same", rows.join(", "));
}

// ---------- the flows ----------
// A "steps" flow runs the same CLI words on both sides (old: Node CLI, new: Rust CLI).
const STEPS = {
  open: [],
  mix: [
    ["mix", "{P}", "kick", "--volume", "-6.5", "--pan", "-0.4"], ["mix", "{P}", "snare", "--mute", "on"], ["mix", "{P}", "pad", "--volume", "-2", "--pan", "0.6"],
    ["mix", "{P}", "bass", "--volume", "-9"], ["mix", "{P}", "main", "--volume", "-1.5"], ["send", "{P}", "bass", "A", "-6"], ["send", "{P}", "pad", "A", "-9", "--pre"],
    ["mix", "{P}", "snare", "--mute", "off"],
  ],
  edit: [
    ["split", "{P}", "#{bass}", "--at", "2.2"], ["move", "{P}", "#{hat}", "--at", "4.3"], ["trim", "{P}", "#{pad}", "--start", "3.3", "--end", "4.2"],
    ["gain", "{P}", "#{snare}", "-4.5"], ["copy", "{P}", "#{kick}", "--at", "6", "--track", "snare"], ["trim", "{P}", "#{bass}", "--slip", "-50"],
  ],
  fades: [
    ["fade", "{P}", "#{kick}", "--in", "0.1", "--out", "0.2", "--shape", "eqp"], ["fade", "{P}", "#{snare}", "--in", "0.05", "--in-shape", "lin"],
  ],
  warp: [
    ["warp", "{P}", "#{bass}", "on", "--bpm", "100"], ["warp", "{P}", "#{pad}", "on", "--mode", "repitch", "--bpm", "100", "--transpose", "2"],
    ["warp", "{P}", "#{kick}", "on", "--mode", "beats", "--bpm", "110"],
  ],
  automation: [
    ["auto", "{P}", "kick", "vol", "1=0", "2=-12", "3.3=-3"], ["auto", "{P}", "pad", "pan", "1=-1", "2=1", "4=0"], ["auto", "{P}", "main", "vol", "1=0", "5=-6!"],
    ["auto", "{P}", "bass", "vol", "1=-3", "4=-3", "--clear", "--from", "2", "--to", "3"],
  ],
  tempo: [["tempo", "{P}", "1=120", "2=~140", "3=100", "--sig", "4=3/4"], ["section", "{P}", "4", "Bridge"]],
};
const TITLES = {
  open: "open a project and play it (offline render of its mix and stems)",
  mix: "mix: volume, pan, mute, sends and returns, Main",
  edit: "edit: split, move, trim, clip gain, copy, slip",
  fades: "fades: in and out lengths and shapes",
  warp: "warp: Complex, Re-Pitch and Beats clips",
  automation: "automation: volume, pan and Main lanes, holds, clearing a range",
  tempo: "tempo map, signature change and a section",
};

async function stepsFlow(flow) {
  const { old, neu } = copies(flow);
  for (const s of STEPS[flow]) {
    const a = node(fill(s, old)), b = rust(fill(s, neu));
    if (a.code !== b.code) { bad(flow, `${s[0]}: exit codes differ (old ${a.code}, new ${b.code})`, `${a.err}${a.out}\n---\n${b.err}${b.out}`); }
    else if (a.code) bad(flow, `${s.slice(2).join(" ")} (${s[0]}): failed on both sides`, a.err + a.out);
  }
  if (flow === "open") {
    const d = diff(plain(await dumpTs(fileOf(old), lib)), plain(dumpRust(fileOf(neu))));
    if (d.length) bad(flow, `the two readers disagree on the opened project: ${d.length} differences`, d.slice(0, 8).map(([p, x, y]) => `${p} old ${JSON.stringify(x)?.slice(0, 80)} new ${JSON.stringify(y)?.slice(0, 80)}`).join("\n"));
    else ok(flow, "both readers give the same project (full dump)");
  }
  await modelCheck(flow, fileOf(old), fileOf(neu));
  renderCheck(flow, old, neu);
}

/** Gestures: the new app's EditDoc (what the timeline calls) against the page's model with the values its code writes. */
async function gestures() {
  const flow = "gestures";
  const { old, neu } = copies(flow);
  const c = (n) => startDump.clips.find((x) => x.name === n);
  const span = (n, f) => ({ ...c(n).span, ...f });
  const moved = c("kick"), hat = c("hat"), snare = c("snare");
  // 120 BPM, 48 kHz: a beat is 24,000 frames and 960 ticks.
  const script = [
    { op: "tx", name: "Move Clips", ops: [{ op: "placeClips", moves: [{ id: moved.id, span: span("kick", { s: moved.span.s + 2 * 960 }) }] }] },
    { op: "tx", name: "Trim Clip", ops: [{ op: "setSpan", id: c("bass").id, span: span("bass", { s: 6 * 960, o: 6 * 24000, n: c("bass").span.n - 6 * 24000 }) }] },
    { op: "tx", name: "Trim Clip", ops: [{ op: "setSpan", id: c("pad").id, span: span("pad", { n: 2 * 24000 }) }] },
    { op: "tx", name: "Split Clips", ops: [{ op: "split", ids: [snare.id], tick: snare.span.s + 480 }] },
    { op: "tx", name: "Copy Clips", ops: [{ op: "placeClips", copy: true, moves: [{ id: hat.id, span: { ...hat.span, s: hat.span.s + 4 * 960 } }] }] },
    { op: "tx", name: "Delete Clips", ops: [{ op: "softDelete", ids: [hat.id] }] },
    { op: "undo" },
  ];
  await applyFile(lib, fileOf(old), script, fileOf(old));
  const r = tool(["edit", neu, "move:kick:2:0", "trim:bass:L:6", "trim:pad:R:10", `split:snare:${(snare.span.s + 480) / 960}`, "copy:hat:4:0", "delete:hat", "undo"]);
  if (r.code) return bad(flow, "EditDoc gestures failed", r.err + r.out);
  await modelCheck(flow, fileOf(old), fileOf(neu), "move, trim, split, copy, delete and Undo give the same project");
  renderCheck(flow, old, neu);
}

/** Record: a take (with a loop: two passes) placed by the editor's own code against the page's stopRecording. */
async function record() {
  const flow = "record";
  const { old, neu } = copies(flow);
  for (const d of [old, neu]) cpSync(join(audio, "take.wav"), join(d, "Audio Files", "take.wav"));
  const hash = createHash("sha256").update(readFileSync(join(audio, "take.wav"))).digest("hex");
  const track = trackId("snare"), start = 16 * 24000, total = 4 * 48000, loop = [start, start + 96000];
  // main.tsx stopRecording: one lane and clip per pass, the newest whole pass copied to Main.
  const passes = [{ frame: start, offset: 0, frames: 96000 }, { frame: loop[0], offset: 96000, frames: 96000 }];
  const tick = (f) => Math.round((f / 24000) * 960);
  const steps = [{ op: "addFile", hash, name: "take.wav", frames: total }];
  passes.forEach((p, i) => {
    steps.push({ op: "addLane", track, name: `Take ${i + 1}`, by: "u1", src: `Scratch take, loop pass ${i + 1}`, as: `l${i}` });
    steps.push({ op: "addClip", track, tick: tick(p.frame), blob: hash, frames: p.frames, offset: p.offset, name: `snare take ${i + 1}`, lane: `$l${i}` });
  });
  steps.push({ op: "copyToMain", track, s: tick(start), e: tick(start) + 2 * 960 * 2, lane: "$l1" });
  await applyFile(lib, fileOf(old), steps, fileOf(old));
  const r = tool(["record", neu, "snare", join(neu, "Audio Files", "take.wav"), String(start), String(total), String(loop[0]), String(loop[1])]);
  if (r.code) return bad(flow, "recording a take failed", r.err + r.out);
  await modelCheck(flow, fileOf(old), fileOf(neu), "a two-pass loop take lands the same (lanes, clips, comp)");
  renderCheck(flow, old, neu);
}

/** Share: what can run with no server: the clean copy Put Online builds and the plan of what goes up. */
async function share() {
  const flow = "share";
  const { old, neu } = copies(flow);
  // Something to carry along: the project after a few edits, a return and a send, an automation lane.
  for (const s of [["mix", "{P}", "kick", "--pan", "0.3"], ["return", "{P}"], ["send", "{P}", "kick", "A", "-7"], ["auto", "{P}", "kick", "vol", "1=0", "3=-9"], ["section", "{P}", "5", "Out"]]) {
    node(fill(s, old)); rust(fill(s, neu));
  }
  const parts = await lib.songFile.readSongFile(new Uint8Array(readFileSync(fileOf(old))));
  const src = new lib.loro.LoroDoc(); src.import(parts.song);
  const { cleanSong } = await lib.vite.ssrLoadModule("/src/arrange/cleanCopy.ts");
  const copy = cleanSong(src, () => true);
  const tsFile = join(work, flow, "ts-clean.togeda");
  const blob = lib.songFile.songFileBlob({ project: "00000000-0000-4000-8000-0000000000c1", name: "Flows", song: copy.doc.export({ mode: "snapshot" }), comments: null, plugins: new Map() });
  writeFileSync(tsFile, new Uint8Array(await blob.arrayBuffer()));
  const rsFile = join(work, flow, "rs-clean.togeda");
  const r = tool(["clean", fileOf(neu), rsFile]);
  if (r.code) return bad(flow, "the new app's clean copy failed", r.err + r.out);
  const a = shape(plain(await dumpTs(tsFile, lib))), b = shape(plain(dumpRust(rsFile)));
  const strip = (s) => ({ ...s, tracks: s.tracks, markers: s.markers });
  const d = diff(strip(a), strip(b));
  if (d.length) bad(flow, `the clean copy differs: ${d.length} differences`, d.slice(0, 12).map(([p, x, y]) => `${p}\n  old: ${JSON.stringify(x)?.slice(0, 150)}\n  new: ${JSON.stringify(y)?.slice(0, 150)}`).join("\n"));
  else ok(flow, "Put Online's clean copy holds the same project", `${a.tracks.length} tracks, ${a.clips.length} clips, ${a.autoLanes.length} lanes`);
  // The clean copy plays what the project played: render both.
  if (RENDER) {
    const dirOld = join(work, flow, "clean-old", "Flows"), dirNew = join(work, flow, "clean-new", "Flows");
    for (const [dir, file] of [[dirOld, tsFile], [dirNew, rsFile]]) { cpSync(old, dir, { recursive: true }); cpSync(file, fileOf(dir)); }
    renderCheck(flow, dirOld, dirNew, { stems: false });
  }
  const plan = JSON.parse(tool(["plan", fileOf(neu)]).out);
  const used = plan.used.slice().sort().join(","), want = [...new Set(startDump.clips.map((c) => startDump.files?.find((f) => f.hash === c.blob)?.name).filter(Boolean))].sort().join(",");
  if (plan.missing === 0 && plan.unused.length === 0) ok(flow, "Share's plan sends every sound the project plays, none missing", `${plan.used.length} files${used === want ? "" : " (names differ from the file list: " + used + ")"}`);
  else bad(flow, "Share's plan", JSON.stringify(plan));
}

/** Plug-ins: added by the old app's CLI (the Rust CLI has no `fx` yet), read by both readers, printed by the engine: the
 *  old app through its headless host, the new app through its own export (print copies, `Live::export`).
 *  FLOW_PLUGINS names two effects ("AUDelay,AULowpass" on a Mac with DAW_BRIDGE_FORMATS=au,test). */
async function plugins() {
  const flow = "plugins";
  if (!HOST) return skipped(flow, "plug-ins in the chain print the same", "no TOGEDA_HOST (daw-bridge-headless)");
  const [a, b] = (process.env.FLOW_PLUGINS ?? "Test:Bridge:Delay:1,Test:Bridge:Gain:1").split(",");
  const { old, neu } = copies(flow);
  for (const [t, p] of [["kick", a], ["snare", b], ["main", b]]) {
    const r = node(["fx", old, t, "add", p]);
    if (r.code) return bad(flow, `fx add ${p} on ${t} failed on the old side`, r.err + r.out);
  }
  cpSync(fileOf(old), fileOf(neu));
  await modelCheck(flow, fileOf(old), fileOf(neu), "the plug-in chains read the same (slots, names, settings)");
  const d = plain(dumpRust(fileOf(neu)));
  if (d.tracks.find((t) => t.name === "kick")?.fx.length !== 1) bad(flow, "the new reader lost the plug-in", "kick has no insert");
  renderCheck(flow, old, neu, { viaApp: true });
}

async function main() {
  lib = await load();
  try {
    const all = [...Object.keys(STEPS), "gestures", "record", "share", "plugins"];
    for (const f of all) {
      if (only && only !== f) continue;
      say(`# ${f}: ${TITLES[f] ?? { gestures: "edit gestures through the editor's EditDoc: move, trim, split, copy, delete, Undo", record: "record: a two-pass loop take", share: "share: Put Online's clean copy and the plan of what goes up", plugins: "plug-ins: inserts printed through the engine (the app's export)" }[f]}`);
      try { if (STEPS[f]) await stepsFlow(f); else await { gestures, record, share, plugins }[f](); }
      catch (e) { bad(f, "the flow threw", e.stack ?? String(e)); }
    }
  } finally { await lib.close(); }
  say(`\n${pass} passed, ${fail} failed, ${skip} skipped${RENDER ? "" : " (no togeda-render: renders skipped)"}`);
  if (reportFile) writeFileSync(reportFile, lines.join("\n") + "\n");
  if (!keep) rmSync(work, { recursive: true, force: true }); else console.log(`kept ${work}`);
  process.exit(fail ? 1 : 0);
}
await main();
void execFileSync;

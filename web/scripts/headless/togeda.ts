// togeda: Togeda with no app, no window and no web view (Leo 2026-11-28,
// "trully headless fast access"). It opens a project's .togeda file with the
// same project code the page uses (src/arrange/model.ts on Loro), edits it,
// and writes it back into the project folder. Runs in Node in tens of ms,
// any number at once, on any computer. Docs: docs/dev/agents.md.
//
// Started by ./togeda.mjs (bundles this file first).
import { createHash, randomUUID } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, extname, join, resolve } from "node:path";
import { LoroDoc } from "loro-crdt";
import { Model, type Track } from "../../src/arrange/model";
import { readSongFile, songFileBlob, type SongParts } from "../../src/arrange/songFile";
import { dbToGain, Engine } from "../../src/arrange/engine";
import { SnapshotWriter } from "../../src/arrange/snapshot";
import { Warps } from "../../src/arrange/warp";

const RATE = 48000;
const BACKUP_EVERY_MS = 5 * 60_000;
const AGENT_BACKUPS = 20;
const ROOT = resolve(dirname(process.argv[1]), "../../..");

// ---------- Projects on disk ----------

type Open = { file: string; dir: string; parts: SongParts; doc: LoroDoc; model: Model; project: string; name: string; agent?: string; what?: string };

/** The .togeda of a project: the file itself, or the one in a project folder. */
function songFileOf(path: string): string {
  const p = resolve(path);
  if (p.endsWith(".togeda")) return p;
  if (existsSync(p) && statSync(p).isDirectory()) {
    const f = readdirSync(p).filter((n) => n.endsWith(".togeda") && !n.startsWith("."));
    const own = f.find((n) => n === `${basename(p)}.togeda`) ?? f[0];
    if (own) return join(p, own);
  }
  throw new Error(`no project at ${path} (a project folder or a .togeda file)`);
}

async function open(path: string): Promise<Open> {
  const file = songFileOf(path);
  const parts = await readSongFile(new Uint8Array(readFileSync(file)));
  const doc = new LoroDoc();
  doc.import(parts.song);
  const model = new Model(doc as never, "agent");
  const name = (model.meta.get("name") as string) || parts.name || basename(file, ".togeda");
  return { file, dir: dirname(file), parts, doc, model, project: parts.project ?? randomUUID(), name };
}

/** Writes the project back: a backup of what was there first (Backups/, the newest 10), then the new file in one move. */
async function save(o: Open) {
  // Before each agent run, the file as it was (Backups/Agents, the newest 20; Leo 2026-11-28 "backups with
  // agent edits too"). Backups/ itself stays the app's: at most one every 5 minutes, the newest 10.
  if (existsSync(o.file)) {
    const stamp = new Date().toISOString().replace(/[:T]/g, "-").replace(/\..*/, "");
    const label = `${o.agent ?? "agent"} ${o.what ?? ""}`.replace(/[\/\\:*?"<>|\n]/g, " ").replace(/\s+/g, " ").trim().slice(0, 60);
    const agents = join(o.dir, "Backups", "Agents");
    mkdirSync(agents, { recursive: true });
    copyFileSync(o.file, join(agents, `${basename(o.file, ".togeda")} ${stamp} before ${label}.togeda`));
    const old = readdirSync(agents).filter((n) => n.endsWith(".togeda")).map((n) => ({ n, t: statSync(join(agents, n)).mtimeMs })).sort((x, y) => y.t - x.t);
    for (const { n } of old.slice(AGENT_BACKUPS)) rmSync(join(agents, n));
    const backups = join(o.dir, "Backups");
    const newest = Math.max(0, ...readdirSync(backups).filter((n) => n.endsWith(".togeda")).map((n) => statSync(join(backups, n)).mtimeMs));
    if (Date.now() - newest >= BACKUP_EVERY_MS) {
      copyFileSync(o.file, join(backups, `${basename(o.file, ".togeda")} ${stamp}.togeda`));
      const all = readdirSync(backups).filter((n) => n.endsWith(".togeda")).map((n) => ({ n, t: statSync(join(backups, n)).mtimeMs })).sort((x, y) => y.t - x.t);
      for (const { n } of all.slice(10)) rmSync(join(backups, n));
    }
  }
  const blob = songFileBlob({ project: o.project, name: o.name, song: o.doc.export({ mode: "snapshot" }), comments: o.parts.comments, plugins: o.parts.plugins });
  const tmp = `${o.file}.part`;
  writeFileSync(tmp, new Uint8Array(await blob.arrayBuffer()));
  renameSync(tmp, o.file);
}

/** The empty project, as the relay and the window make one (localProjects.ts startSong). */
function genesis(doc: LoroDoc, name: string) {
  const meta = doc.getMap("meta");
  meta.set("schema", 1); meta.set("ppq", 960); meta.set("rate", RATE); meta.set("bpm", 120); meta.set("sig", [4, 4]);
  const tree = doc.getTree("structure");
  const master = tree.createNode();
  master.data.set("kind", "master"); master.data.set("name", "Master");
  meta.set("masterId", master.id);
  const track = tree.createNode();
  track.data.set("kind", "audio"); track.data.set("name", "Audio 1"); track.data.set("color", 0);
  track.data.set("volumeDb", 0); track.data.set("pan", 0); track.data.set("mute", false);
  doc.setNextCommitOrigin("sys:genesis");
  doc.commit();
  meta.set("name", name);
  doc.commit();
}

// ---------- Audio files ----------

/** A plain WAV's (or BWF's, RF64 aside) frames from its header: no decode needed. */
function wavInfo(b: Uint8Array): { frames: number; channels: number; rate: number } | null {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength), tag = (o: number) => String.fromCharCode(b[o], b[o + 1], b[o + 2], b[o + 3]);
  if (b.length < 12 || tag(0) !== "RIFF" || tag(8) !== "WAVE") return null;
  let channels = 0, rate = 0, align = 0;
  for (let o = 12; o + 8 <= b.length;) {
    const id = tag(o), size = v.getUint32(o + 4, true);
    if (id === "fmt ") { channels = v.getUint16(o + 10, true); rate = v.getUint32(o + 12, true); align = v.getUint16(o + 20, true); }
    if (id === "data") return channels && rate && align ? { frames: Math.floor(Math.min(size, b.length - o - 8) / align), channels, rate } : null;
    o += 8 + size + (size & 1);
  }
  return null;
}

/** togeda-render (bridge/src/tools): bounce, and the format of files that aren't plain WAV. */
function renderBin(): string {
  const bin = process.env.TOGEDA_RENDER ?? join(ROOT, "build-bridge/togeda-render");
  if (!existsSync(bin)) throw new Error(`no togeda-render at ${bin}: cmake --build build-bridge --target togeda-render (docs/dev/agents.md)`);
  return bin;
}

/** Frames at 48 kHz and channels of an audio file: a WAV's header here, any other file's through togeda-render. */
function probe(path: string, bytes?: Uint8Array): { frames: number; channels: number; rate: number } {
  const wav = bytes && wavInfo(bytes);
  if (wav) return { ...wav, frames: Math.round((wav.frames * RATE) / wav.rate) };
  // Other formats: their header, read by togeda-render with the engine's own decoders (no decode).
  let out = "";
  try { out = execFileSync(renderBin(), ["probe", path], { encoding: "utf8" }); } catch (e) { out = String((e as { stdout?: string }).stdout ?? ""); }
  const j = JSON.parse(out.trim().split("\n").pop() || "{}");
  if (j.error || !(j.frames > 0)) throw new Error(`${basename(path)}: ${j.error ?? "not audio"}`);
  return { frames: Math.round((j.frames * RATE) / j.rate), channels: j.channels, rate: j.rate };
}

/** Puts a file in the project's Audio Files (by content: the same sound once) and in its file list. */
function addAudio(o: Open, path: string): { hash: string; name: string; frames: number } {
  const bytes = readFileSync(path);
  const hash = createHash("sha256").update(bytes).digest("hex");
  const dir = join(o.dir, "Audio Files");
  mkdirSync(dir, { recursive: true });
  const have = o.model.files().find((f) => f.hash === hash && !f.deleted);
  const name = basename(path, extname(path));
  const { frames } = probe(path, bytes);
  let target = join(dir, basename(path));
  // A file of that name already there: the same sound (same size and hash) is kept, another gets "name 2".
  const same = (p: string) => statSync(p).size === bytes.length && createHash("sha256").update(readFileSync(p)).digest("hex") === hash;
  for (let i = 2; existsSync(target) && !same(target); i++) target = join(dir, `${name} ${i}${extname(path)}`);
  if (!existsSync(target)) copyFileSync(path, target);
  if (!have) o.model.addFile(hash, name, frames);
  return { hash, name: have?.name ?? name, frames };
}

// ---------- Rendering ----------

/** The project's Audio Files by SHA-256 (hashed once per run). */
function audioFiles(o: Open): Map<string, string> {
  const dir = join(o.dir, "Audio Files"), out = new Map<string, string>();
  if (!existsSync(dir)) return out;
  // Hashes kept by name, size and time (Bounced Files/.render/hashes.json): a 1 GB folder isn't read again for each bounce.
  const keep = join(o.dir, "Bounced Files", ".render", "hashes.json");
  let known: Record<string, { size: number; mtime: number; hash: string }> = {};
  try { known = JSON.parse(readFileSync(keep, "utf8")); } catch { /* none yet */ }
  const now: typeof known = {};
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    const st = statSync(p);
    if (n.startsWith(".") || !st.isFile()) continue;
    const k = known[n];
    const hash = k && k.size === st.size && k.mtime === st.mtimeMs ? k.hash : createHash("sha256").update(readFileSync(p)).digest("hex");
    now[n] = { size: st.size, mtime: st.mtimeMs, hash };
    out.set(hash, p);
  }
  mkdirSync(dirname(keep), { recursive: true });
  writeFileSync(keep, JSON.stringify(now));
  return out;
}

/**
 * The ESN1 snapshot the page would send the engine (arrange/engine.ts fill,
 * the same code: an Engine with no audio, only its snapshot writer), and
 * which engine source id is which file.
 */
function snapshot(o: Open): { bytes: Uint8Array; sources: [number, string][] } {
  const m = o.model;
  const frames = new Map(m.files().map((f) => [f.hash, f.frames]));
  const ids = new Map<string, number>();
  const eng = Object.create(Engine.prototype) as Record<string, unknown>;
  Object.assign(eng, {
    writer: new SnapshotWriter(), warps: new Warps(), trackIndex: new Map(), returnIndex: new Map(), pagedIds: new Set(), exportSpans: [], diskSpans: [],
    source: (_media: unknown, key: string | null) => { if (!key || !frames.get(key)) return -1; if (!ids.has(key)) ids.set(key, ids.size); return ids.get(key)!; },
    release: () => {},
  });
  const media = { get: (h: string) => (frames.has(h) ? { frames: frames.get(h)!, version: 1 } : undefined), keep: () => {} };
  const fill = (Engine.prototype as unknown as { fill: (...a: unknown[]) => SnapshotWriter }).fill;
  const w = m.reading(() => fill.call(eng, null, m, media, { solo: new Set(), audition: null }, (t: Track) => dbToGain(t.volumeDb), new Map()));
  w.master(dbToGain(m.master().volumeDb));
  return { bytes: w.bytes().slice(), sources: [...ids].map(([h, i]) => [i, h]) };
}

/** The mix to a WAV through the native engine (bridge tools/togeda-render): no plug-ins yet, no warped clips. */
function bounce(o: Open, out: string | undefined, tail: number) {
  const bin = renderBin();
  const { bytes, sources } = snapshot(o);
  const files = audioFiles(o);
  const tmp = join(o.dir, "Bounced Files", ".render");
  mkdirSync(tmp, { recursive: true });
  writeFileSync(join(tmp, "song.esn1"), bytes);
  writeFileSync(join(tmp, "sources.tsv"), sources.map(([i, h]) => `${i}\t${h}\t${files.get(h) ?? ""}`).join("\n") + "\n");
  const end = Math.max(0, ...o.model.clips().filter((c) => !c.mute && !c.lane).map((c) => o.model.ticksToFrames(o.model.clipEnd(c))));
  const target = resolve(out ?? join(o.dir, "Bounced Files", `${o.name} - mix.wav`));
  mkdirSync(dirname(target), { recursive: true });
  const r = JSON.parse(execFileSync(bin, [join(tmp, "song.esn1"), join(tmp, "sources.tsv"), String(Math.round(end + tail * RATE)), target], { encoding: "utf8" }).trim());
  (o.model.clips().some((c) => c.warp?.on)) && (r.note = "warped clips played unwarped");
  (o.model.tracks().some((t) => t.fx.length)) && (r.plugins = "left out (dry): plug-ins come later");
  return { file: target, ...r, missing: r.missing.map((h: string) => o.model.files().find((f) => f.hash === h)?.name ?? h) };
}

// ---------- Reading ----------

const bar = (o: Open, t: number) => o.model.barsText(t);
const tick = (o: Open, s: string) => {
  const t = o.model.parseBarsText(String(s));
  if (t === null) throw new Error(`"${s}" isn't a bar position (bar.beat.sixteenth, like 5 or 5.1.1)`);
  return t;
};
function track(o: Open, ref: string): Track {
  const all = [...o.model.tracks(), ...o.model.returns()];
  const t = all.find((x) => x.id === ref) ?? all.find((x) => x.name === ref) ?? (/^\d+$/.test(ref) ? o.model.tracks()[Number(ref) - 1] : undefined);
  if (!t) throw new Error(`no track "${ref}"; tracks: ${all.map((x, i) => `${i + 1} ${x.name}`).join(", ")}`);
  return t;
}
function clip(o: Open, ref: string) {
  const c = o.model.clipById(ref) ?? o.model.clips().find((x) => x.name === ref);
  if (!c) throw new Error(`no clip "${ref}"`);
  return c;
}

function data(o: Open) {
  const m = o.model;
  const trk = (t: Track) => ({
    id: t.id, name: t.name, kind: t.kind, volumeDb: t.volumeDb, pan: t.pan, mute: t.mute, out: t.out,
    plugins: t.fx.map((f) => ({ name: f.name, vendor: f.vendor, format: f.format, bypass: f.bypass })),
    clips: m.clips().filter((c) => c.span.t === t.id).map((c) => ({ id: c.id, name: c.name, at: bar(o, c.span.s), to: bar(o, m.clipEnd(c)), seconds: +(c.span.n / RATE).toFixed(3), gainDb: c.gainDb, ...(c.mute ? { muted: true } : {}), ...(c.lane ? { take: c.lane } : {}) })),
  });
  return {
    project: o.project, name: o.name, file: o.file, bpm: m.bpm(), sig: m.sig(),
    end: bar(o, m.songEndTick()), sections: m.markers().map((k) => ({ at: bar(o, k.tick), name: k.name })),
    tracks: m.tracks().map(trk), returns: m.returns().map(trk), main: { volumeDb: m.masterTrack()?.volumeDb ?? 0 },
    files: m.files().filter((f) => !f.deleted).map((f) => ({ hash: f.hash, name: f.name, seconds: +(f.frames / RATE).toFixed(3) })),
  };
}

function info(o: Open): string {
  const d = data(o);
  const lines = [`${d.name}  ${d.bpm} BPM ${d.sig.join("/")}  ends ${d.end}  ${o.file}`];
  if (d.sections.length) lines.push(`sections: ${d.sections.map((s) => `${s.at} ${s.name}`).join(" · ")}`);
  d.tracks.forEach((t, i) => {
    lines.push(`${i + 1} ${t.name}  ${t.volumeDb.toFixed(1)} dB  pan ${t.pan}${t.mute ? "  muted" : ""}${t.plugins.length ? `  [${t.plugins.map((p) => p.name).join(", ")}]` : ""}`);
    for (const c of t.clips) lines.push(`    ${c.at}-${c.to}  ${c.name}  ${c.seconds}s${c.gainDb ? `  ${c.gainDb} dB` : ""}${c.muted ? "  muted" : ""}  #${c.id}`);
  });
  for (const r of d.returns) lines.push(`return ${r.name}  ${r.volumeDb.toFixed(1)} dB`);
  return lines.join("\n");
}

// ---------- Ops ----------

type Args = { pos: string[]; flags: Record<string, string | true> };
type Op = { help: string; usage: string; write?: boolean; run: (o: Open, a: Args) => unknown };

const num = (v: unknown, what: string) => { const n = Number(v); if (!Number.isFinite(n)) throw new Error(`${what}: a number, not "${v}"`); return n; };

export const OPS: Record<string, Op> = {
  info: { usage: "info <project>", help: "the project as lines: tracks, clips (#id), sections", run: (o) => info(o) },
  json: { usage: "json <project>", help: "the project as JSON", run: (o) => data(o) },
  import: {
    usage: "import <project> <files…> [--track <name|n|new>] [--at <bar>]", write: true,
    help: "audio into Audio Files and onto a track (default: a new track per file, at bar 1)",
    run: (o, a) => {
      const at = a.flags.at ? tick(o, String(a.flags.at)) : 0;
      const out = [];
      for (const f of a.pos) {
        const file = addAudio(o, resolve(f));
        const t = a.flags.track && a.flags.track !== "new" ? track(o, String(a.flags.track)).id : o.model.addTrack(file.name);
        const id = o.model.addClip({ track: t, tick: at, blob: file.hash, frames: file.frames, name: file.name });
        out.push(`${file.name} → ${o.model.track(t)?.name} at ${bar(o, at)}  #${id}`);
      }
      return out.join("\n");
    },
  },
  track: {
    usage: "track <project> <name> [--after <track>]", write: true, help: "a new audio track",
    run: (o, a) => { const id = o.model.addTrack(a.pos.join(" ") || "Audio", undefined, a.flags.after ? track(o, String(a.flags.after)).id : null); return `track ${o.model.track(id)?.name}  ${id}`; },
  },
  return: { usage: "return <project>", write: true, help: "a new return track (up to 4)", run: (o) => { o.model.addReturn(); return "return added"; } },
  rename: {
    usage: "rename <project> <track|#clip> <new name>", write: true, help: "renames a track, a clip (#id) or, with --project, the project",
    run: (o, a) => {
      const [what, ...rest] = a.pos, to = rest.join(" ");
      if (a.flags.project) { o.model.meta.set("name", what); o.doc.commit(); o.name = what; return `project ${what}`; }
      if (what.startsWith("#")) { o.model.setClip(clip(o, what.slice(1)).id, { name: to }); return `clip ${to}`; }
      o.model.setTrack(track(o, what).id, { name: to }); return `track ${to}`;
    },
  },
  delete: {
    usage: "delete <project> <track|#clip…>", write: true, help: "deletes a track or clips (#id)",
    run: (o, a) => {
      const clips = a.pos.filter((p) => p.startsWith("#")).map((p) => clip(o, p.slice(1)).id);
      if (clips.length) { o.model.softDelete(clips); return `${clips.length} clip(s) deleted`; }
      const t = track(o, a.pos.join(" ")); o.model.deleteTrack(t.id); return `track ${t.name} deleted`;
    },
  },
  mix: {
    usage: "mix <project> <track|main> [--volume dB] [--pan -1..1] [--mute on|off]", write: true, help: "a track's (or Main's) fader, pan and mute",
    run: (o, a) => {
      const name = a.pos.join(" ");
      if (name.toLowerCase() === "main") { if (a.flags.volume !== undefined) o.model.setMasterVolume(num(a.flags.volume, "volume")); return `Main ${o.model.masterTrack()?.volumeDb} dB`; }
      const t = track(o, name), f: Partial<Pick<Track, "volumeDb" | "pan" | "mute">> = {};
      if (a.flags.volume !== undefined) f.volumeDb = num(a.flags.volume, "volume");
      if (a.flags.pan !== undefined) f.pan = Math.max(-1, Math.min(1, num(a.flags.pan, "pan")));
      if (a.flags.mute !== undefined) f.mute = a.flags.mute === true || a.flags.mute === "on";
      o.model.setTrack(t.id, f);
      const n = o.model.track(t.id)!;
      return `${n.name}  ${n.volumeDb} dB  pan ${n.pan}${n.mute ? "  muted" : ""}`;
    },
  },
  move: {
    usage: "move <project> <#clip…> [--at <bar>] [--track <track>]", write: true, help: "moves clips to a bar and/or another track",
    run: (o, a) => {
      const out = [];
      for (const ref of a.pos) {
        const c = clip(o, ref.replace(/^#/, ""));
        const span = { ...c.span, ...(a.flags.at ? { s: tick(o, String(a.flags.at)) } : {}), ...(a.flags.track ? { t: track(o, String(a.flags.track)).id } : {}) };
        o.model.setSpan(c.id, span);
        out.push(`${c.name} → ${o.model.track(span.t)?.name} at ${bar(o, span.s)}`);
      }
      return out.join("\n");
    },
  },
  copy: {
    usage: "copy <project> <#clip> --at <bar> [--track <track>]", write: true, help: "a copy of a clip at a bar (and track)",
    run: (o, a) => {
      const c = clip(o, a.pos[0].replace(/^#/, ""));
      const t = a.flags.track ? track(o, String(a.flags.track)).id : c.span.t;
      const id = o.model.addClip({ track: t, tick: tick(o, String(a.flags.at)), blob: c.blob, frames: c.span.n, name: c.name, offset: c.span.o, ch: c.ch });
      if (c.gainDb) o.model.setClip(id, { gainDb: c.gainDb });
      return `${c.name} copied to ${o.model.track(t)?.name} at ${a.flags.at}  #${id}`;
    },
  },
  split: {
    usage: "split <project> <#clip…> --at <bar>", write: true, help: "splits clips at a bar",
    run: (o, a) => { const ids = o.model.split(a.pos.map((p) => clip(o, p.replace(/^#/, "")).id), tick(o, String(a.flags.at))); return `new clips: ${ids.map((i) => `#${i}`).join(" ")}`; },
  },
  gain: {
    usage: "gain <project> <#clip…> <dB>", write: true, help: "clip gain",
    run: (o, a) => { const db = num(a.pos.pop(), "dB"); for (const p of a.pos) o.model.setClip(clip(o, p.replace(/^#/, "")).id, { gainDb: db }); return `${a.pos.length} clip(s) at ${db} dB`; },
  },
  fade: {
    usage: "fade <project> <#clip…> [--in seconds] [--out seconds]", write: true, help: "fade in and out lengths",
    run: (o, a) => {
      const edits = a.pos.map((p) => {
        const c = clip(o, p.replace(/^#/, ""));
        const old = c.fades ?? [0, 0, "eqp", "eqp"];
        const fin = a.flags.in !== undefined ? Math.round(num(a.flags.in, "in") * RATE) : old[0];
        const fout = a.flags.out !== undefined ? Math.round(num(a.flags.out, "out") * RATE) : old[1];
        return { id: c.id, fades: [fin, fout, old[2], old[3]] as typeof old, xf: null };
      });
      o.model.setFades(edits);
      return `${edits.length} clip(s) faded`;
    },
  },
  history: {
    usage: "history <project> [--all]", help: "the named edits, newest first (agents' runs: \"<agent>: <what>\"); --all adds the window's own",
    run: (o, a) => {
      const rows: { t: number; msg: string; peer: string }[] = [];
      for (const [peer, list] of o.doc.getAllChanges()) for (const c of list) if (c.message || a.flags.all) rows.push({ t: c.timestamp, msg: c.message ?? "(edit)", peer: String(peer) });
      rows.sort((x, y) => y.t - x.t);
      const seen = new Set<string>();
      return rows.filter((r) => { const k = `${r.t}|${r.msg}`; if (seen.has(k)) return false; seen.add(k); return true; })
        .slice(0, 50).map((r) => `${r.t ? new Date(r.t * 1000).toISOString().replace("T", " ").slice(0, 19) : "(no time)          "}  ${r.msg}`).join("\n") || "no named edits";
    },
  },
  bounce: {
    usage: "bounce <project> [<out.wav>] [--tail seconds]", help: "the mix as a 24-bit WAV (Bounced Files/), with LUFS and true peak",
    run: (o, a) => bounce(o, a.pos[0], a.flags.tail ? num(a.flags.tail, "tail") : 0),
  },
  tempo: { usage: "tempo <project> <bpm>", write: true, help: "the project's tempo", run: (o, a) => { o.model.setTempo(num(a.pos[0], "bpm")); return `${o.model.bpm()} BPM`; } },
  section: {
    usage: "section <project> <bar> <name>", write: true, help: "a section (marker) at a bar",
    run: (o, a) => { const [at, ...n] = a.pos; o.model.addMarker(tick(o, at), n.join(" ") || "Section"); return `section ${n.join(" ")} at ${at}`; },
  },
};

// ---------- The command line ----------

/** A line's words, as a shell splits them: spaces, "double" and 'single' quotes, backslash escapes. */
function words(line: string): string[] {
  const out: string[] = [];
  let cur = "", q: string | null = null, any = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (q) { if (ch === q) q = null; else if (ch === "\\" && q === '"' && i + 1 < line.length) cur += line[++i]; else cur += ch; continue; }
    if (ch === '"' || ch === "'") { q = ch; any = true; continue; }
    if (ch === "\\" && i + 1 < line.length) { cur += line[++i]; any = true; continue; }
    if (/\s/.test(ch)) { if (cur || any) out.push(cur); cur = ""; any = false; continue; }
    cur += ch;
  }
  if (cur || any) out.push(cur);
  return out;
}

function parse(argv: string[]): Args {
  const pos: string[] = [], flags: Record<string, string | true> = {};
  for (let i = 0; i < argv.length; i++) {
    const s = argv[i];
    if (s.startsWith("--")) { const k = s.slice(2); flags[k] = argv[i + 1] !== undefined && !argv[i + 1].startsWith("--") ? argv[++i] : true; } else pos.push(s);
  }
  return { pos, flags };
}

/**
 * Names every commit of this run "<agent>: <what>" (Leo 2026-11-28, "versioning, smart undo"):
 * the window's version before it brings them in and Edit's Revert Agent Edit read it.
 */
function nameCommits(o: Open, agent: string, what: string) {
  const msg = `${agent}: ${what}`.slice(0, 300);
  o.doc.setRecordTimestamp(true); // when, for history and the window's versions
  o.doc.subscribePreCommit((e) => { e.modifier.setMessage(msg); });
}

export async function main(argv: string[]) {
  // --agent <name> (or TOGEDA_AGENT): who's editing, in every commit's name and backup.
  const ai = argv.indexOf("--agent");
  const agent = String((ai >= 0 ? argv.splice(ai, 2)[1] : undefined) ?? process.env.TOGEDA_AGENT ?? "agent").replace(/[:\n]/g, " ").trim() || "agent";
  const [cmd, ...rest] = argv;
  const out = (v: unknown) => process.stdout.write((typeof v === "string" ? v : JSON.stringify(v, null, 2)) + "\n");
  if (!cmd || cmd === "help") {
    out(["togeda new <folder> [--name <name>]   a new project folder (Audio 1, 120 BPM)",
      "togeda batch <project> [<file> | -]   many commands in one open and save: lines of \"<command> <args…>\" without the project", ...Object.values(OPS).map((o) => `togeda ${o.usage.padEnd(62)} ${o.help}`),
      "", "<project> is a project folder or its .togeda; edits save at once (the old file goes to Backups/)."].join("\n"));
    return;
  }
  if (cmd === "new") {
    const a = parse(rest);
    const dir = resolve(a.pos[0] ?? "");
    const name = String(a.flags.name ?? basename(dir));
    if (existsSync(dir) && readdirSync(dir).some((n) => n.endsWith(".togeda"))) throw new Error(`${dir} already has a project`);
    for (const sub of ["Audio Files", "Bounced Files", "Backups"]) mkdirSync(join(dir, sub), { recursive: true });
    const doc = new LoroDoc();
    genesis(doc, name);
    const o: Open = { file: join(dir, `${basename(dir)}.togeda`), dir, parts: { project: null, name, song: new Uint8Array(), comments: null, plugins: new Map() }, doc, model: new Model(doc as never, "agent"), project: randomUUID(), name };
    await save(o);
    out(info(o));
    return;
  }
  if (cmd === "batch") {
    // Many commands, one open and one save: lines of "<command> <args…>" without the project, from a file or stdin ("-").
    const a = parse(rest);
    const path = a.pos.shift();
    const from = a.pos.shift() ?? "-";
    if (!path) throw new Error("usage: togeda batch <project> [<file> | -]");
    const text = readFileSync(from === "-" ? 0 : resolve(from), "utf8");
    const o = await open(path);
    o.agent = agent;
    const lines = text.split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
    // One name for the whole batch: Revert takes it back as one.
    nameCommits(o, agent, lines.length === 1 ? lines[0] : `batch of ${lines.length}: ${lines.slice(0, 3).join("; ")}${lines.length > 3 ? "; …" : ""}`);
    o.what = lines.length === 1 ? lines[0] : `batch of ${lines.length}`;
    const before = o.doc.oplogVersion();
    const results: string[] = [];
    let n = 0;
    for (const raw of text.split("\n")) {
      const line = raw.trim();
      if (!line || line.startsWith("#")) continue;
      n++;
      const [c, ...args] = words(line);
      const op2 = OPS[c];
      if (!op2 || c === "batch") throw new Error(`line ${n}: no command "${c}" (nothing saved)`);
      try {
        const r = op2.run(o, parse(args));
        results.push(typeof r === "string" ? r : JSON.stringify(r));
      } catch (e) { throw new Error(`line ${n} (${line}): ${e instanceof Error ? e.message : e} (nothing saved)`); }
    }
    if (o.doc.oplogVersion().compare(before) !== 0) await save(o);
    out(results.join("\n"));
    return;
  }
  const op = OPS[cmd];
  if (!op) throw new Error(`no command "${cmd}": togeda help`);
  const a = parse(rest);
  const path = a.pos.shift();
  if (!path) throw new Error(`usage: togeda ${op.usage}`);
  const o = await open(path);
  o.agent = agent;
  o.what = [cmd, ...rest.filter((x) => x !== path)].join(" ");
  if (op.write) nameCommits(o, agent, o.what);
  const before = o.doc.oplogVersion();
  const r = op.run(o, a);
  if (op.write) {
    if (o.doc.oplogVersion().compare(before) === 0) throw new Error("nothing changed (a protected track, or the same value)");
    await save(o);
  }
  out(r);
}

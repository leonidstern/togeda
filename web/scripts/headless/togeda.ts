// togeda: Togeda with no app, no window and no web view (Leo 2026-11-28,
// "trully headless fast access"). It opens a project's .togeda file with the
// same project code the page uses (src/arrange/model.ts on Loro), edits it,
// and writes it back into the project folder. Runs in Node in tens of ms,
// any number at once, on any computer. Docs: docs/dev/agents.md.
//
// Started by ./togeda.mjs (bundles this file first).
import { createHash, randomUUID } from "node:crypto";
import { execFile, execFileSync, spawn } from "node:child_process";
import { appendFileSync, chmodSync, closeSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, readSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, tmpdir, totalmem } from "node:os";
import { createServer } from "node:net";
import { basename, dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";
import { LoroDoc, VersionVector } from "loro-crdt";
import { presetName } from "../../src/arrange/presetName";
import { DEFAULT_FADE_FRAMES, fxOff, isWarped, macroValue, MAX_FX_STATE, Model, procAt, type ClipProc, type ProcStep, PPQ, returnLetter, SEND_OFF_DB, TRACK_ROLES, type Clip, type FadeShape, type Fades, type FxParamInfo, type FxSlot, type Takes, type Track, type TrackRole, type WarpMode } from "../../src/arrange/model";
import { readSongFile, songFileBlob, type SongParts } from "../../src/arrange/songFile";
import { dbToGain, Engine } from "../../src/arrange/engine";
import { bextChunk } from "../../src/arrange/bwf";
import { canHold, fxAutomation, fxTarget, isHeld, lanePts, parseFxTarget, toggleHold } from "../../src/arrange/automation";
import { ringOut } from "../../src/arrange/ringout";
import { connect as bridgeConnect } from "../../../bridge/tests/ws.mjs";
import { pairedHost, printChain } from "./printChain.mjs";
import { SnapshotWriter } from "../../src/arrange/snapshot";
import { framesToTc, nearestRate } from "../../src/arrange/timecode";
import { findLoops, LOOPS_VERSION, type LoopFound } from "../../src/arrange/loops";
import { kitPlan, placeKit, type KitPiece } from "../../src/arrange/kitMake";
import { isKit, KIT_FIRST_KEY, localKit } from "../../src/arrange/sampler";
import { isCodeName, readCode } from "../../src/arrange/codeInfo";
import { alikeIn, bestLoops, placeLoop } from "../../src/arrange/loopPlace";
import { cuts, DEFAULT_QUANTIZE, hitDb, moves as quantMoves, type Hit as QuantHit, type QuantizeSettings } from "../../src/arrange/quantize";
import { editHits, gridLines, normalGains, peakDb, piecesAt, PRE_HIT, reversedPlace } from "../../src/arrange/cutting";
import { levels, loudParts, separateParts, STRIP_BLOCK, STRIP_DEFAULTS, type StripSettings } from "../../src/arrange/strip";
import { applyConform, compareCuts, unchanged } from "../../src/arrange/conform";
import type { Prints } from "../../src/arrange/video-worker";
import { Warps, type RenderSpec } from "../../src/arrange/warp";
import { checkBrief, copyBars, matchReference, editBars, exportMid, gridOf, gridText, harmony, importMid, midiClip, midiTrack, pitchOf, readBars, readNotes, readCc, setCc, setNotes, setProjectScale, transformNotes, type NoteIn } from "../../src/arrange/midiOps";
import { parseScale, readGroove, scaleName, type Tool } from "../../src/arrange/midiTools";
import { addComment, exportComments, heardAt, listComments, progressOn, replyTo } from "./comments";
import { facets, LIBRARY_READERS, libFacetValues, libFind, spectrasonicsFx, spectrasonicsPatch, type LibEntry } from "./libraries";
import { tui } from "./tui";
import { othersWant, releaseTurn, takesTurns, takeTurn } from "./hostQueue";
import { envKey as serveEnvKey, servePaths } from "./client.mjs";
import { agentEdits, decisionsOf, editPlaces, noteDecision, revertEdit, type AgentDecision } from "../../src/arrange/agentEdits";
import { audioUnder, featuresFor, rank, type By } from "./similar";
import { loadLinks, saveLinks, siteGate } from "./links";
import { folderOfLink, parseAgentLink } from "./projectLink";
import { overall, tonicOf, contrast, hook, tension } from "./taste";
import { changeText, check, tasteDir, decisions, deltaText, ENOUGH, FEATURES, heardFile, learnedText, listen, loadProfile, logDecision, measure, monotony, musicOf, profiles, regionFeatures, removeProfile, saveProfile, score, showProfile, transitions, transitionSummary, type Decision, type Ear, type Feature, type Heard, type Measures, type Music, type Song } from "./taste";
import { Session } from "../../src/arrange/session";
import { renderScore, type ScoreFile } from "./scoreFile";
import { planFor, kitOf, getPlan, setPlan, checkPlan, checkParts, cueBar, tickOfSecond } from "./score";
import { allPatterns, score as SC, savePart, savedPatterns, removeSaved, indexRepeats, makeNotes, nearestLoop, source as genSource, SOURCES, timeOf, vary, withFeel, type FeelPiece } from "../../generative";

const RATE = 48000;
/** --json was given (score and check answer with objects then). */
let jsonOut = false;
const BACKUP_EVERY_MS = 5 * 60_000;
const AGENT_BACKUPS = 20;
// The npm package (pack.mjs, `npm i -g togeda`) builds with TOGEDA_PACKAGED=1: its files sit beside the bundle
// (bin/ for the native tools, SKILL.md for the guide); from the repo they are found from the checkout.
const PACKAGED = process.env.TOGEDA_PACKAGED === "1";
const ROOT = PACKAGED ? dirname(fileURLToPath(import.meta.url)) : resolve(dirname(process.argv[1]), "../../..");
/** What togeda keeps on this computer (plug-in host data, libraries, Freesound, serve.json). */
const KEEP = join(homedir(), ".togeda");

/** A path as typed: a leading ~ is the home folder. */
const home = (p: string) => resolve(p.replace(/^~(?=\/|$)/, homedir()));
/** One decimal, as the numbers in reports. */
const r1 = (x: number) => Math.round(x * 10) / 10;
const round = (x: number, d: number) => Math.round(x * 10 ** d) / 10 ** d;
/** Hz as words: 250 Hz, 2 kHz. */
const hzText = (x: number) => (x >= 1000 ? `${x / 1000} kHz` : `${x} Hz`);
/** A slot key, as the page makes ids (16 url-safe characters). */
const newKey = () => randomUUID().replace(/-/g, "").slice(0, 16);

type Scale = NonNullable<ReturnType<typeof parseScale>>;
/** Modes that sound minor: a minor loop goes to a major key's relative minor. */
const isMinorMode = (mode: string) => ["minor", "dorian", "phrygian", "harmonic", "melodic", "minor-pent", "blues"].includes(mode);
/** The fewest semitones (-6 to 5) that move a loop in `from` into the key `to` (the relative minor or major when one is minor). */
function keyShift(from: Scale, to: Scale): number {
  const target = isMinorMode(from.mode) === isMinorMode(to.mode) ? to.root : isMinorMode(from.mode) ? (to.root + 9) % 12 : (to.root + 3) % 12;
  return ((((target - from.root) % 12) + 18) % 12) - 6;
}

// ---------- Projects on disk ----------

// readOnly: the run only read (nothing to save); commentsChanged: comments.ts wrote the comments doc; read: the file as this run read it (save merges what changed since).
type Open = { readOnly?: boolean; commentsChanged?: boolean; read?: { mtime: number; size: number }; file: string; dir: string; parts: SongParts; doc: LoroDoc; model: Model; project: string; name: string; agent?: string; what?: string };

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

// ---------- The open window (Leo 2026-11-28, "do recs" 2 and 3 on syncing headless with the app) ----------
// While the Togeda window has a project open, its folder has a heartbeat (.togeda-window: the app's process and
// the time, renewed every second; bridge/src/core/SongFolders.h). Then `togeda` asks the window through
// .togeda-inbox/: "<id>.flush" before reading (the window writes the song now, unsaved edits and plug-in settings
// included) and "<id>.togeda" instead of writing the song file (the window brings the edits in and writes it, so
// it stays the file's one writer). The window answers "<id>.done". TOGEDA_NO_WINDOW=1 skips it (tests).
/** The window has the project open: "inbox" (it takes asks), "old" (an older page: it can't), or null. */
function windowState(dir: string): "inbox" | "old" | null {
  try {
    const { pid, at, inbox } = JSON.parse(readFileSync(join(dir, ".togeda-window"), "utf8")) as { pid: number; at: number; inbox?: boolean };
    if (Date.now() / 1000 - at > 4) return null;
    try { process.kill(pid, 0); } catch (e) { if ((e as NodeJS.ErrnoException).code === "ESRCH") return null; }
    // Togeda 0.1.313 wrote no "inbox": its page may or may not take asks, so the first flush finds out (`probed`).
    return inbox === false ? "old" : inbox === true ? "inbox" : (probed.get(dir) ?? "inbox");
  } catch { return null; }
}
const probed = new Map<string, "inbox" | "old">();
const windowHas = (dir: string) => !process.env.TOGEDA_NO_WINDOW && windowState(dir) === "inbox";
let warnedOld = false;
/** Said once a run, loudly (Leo 2026-11-28, "wtf its not what in project"): what's read isn't what the window has. */
function warnOldWindow(dir: string) {
  if (warnedOld || windowState(dir) !== "old") return;
  warnedOld = true;
  process.stderr.write("WARNING: Togeda has this project open but its window runs an older page, so its unsaved edits and plug-in changes aren't in the file this reads. In Togeda, click Restart on the \"New version is ready\" bar (or quit and reopen it), then run this again.\n");
}
async function askWindow(dir: string, ask: { flush: true } | { song: Uint8Array } | { ask: Record<string, unknown> }, waitMs: number): Promise<string | null> {
  const box = join(dir, ".togeda-inbox");
  mkdirSync(box, { recursive: true });
  const id = randomUUID().replace(/-/g, "");
  const file = join(box, `${id}.${"flush" in ask ? "flush" : "ask" in ask ? "ask" : "togeda"}`), done = join(box, `${id}.done`);
  const tmp = join(box, `${id}.part`);
  writeFileSync(tmp, "flush" in ask ? "" : "ask" in ask ? JSON.stringify(ask.ask) : ask.song);
  renameSync(tmp, file);
  const until = Date.now() + waitMs;
  while (Date.now() < until) {
    if (existsSync(done)) { const a = readFileSync(done, "utf8"); rmSync(done, { force: true }); return a; }
    if (!windowHas(dir)) break; // the window closed meanwhile
    await new Promise((r) => setTimeout(r, 40));
  }
  rmSync(file, { force: true });
  return null;
}
/** A question for the open window (selection, show): its JSON answer, or why not. */
async function windowAsk(o: Open, body: Record<string, unknown>): Promise<any> {
  const st = windowState(o.dir);
  if (st === "old") throw new Error("Togeda's window runs an older page: click Restart on its \"New version is ready\" bar, then try again");
  if (!windowHas(o.dir)) throw new Error("the project isn't open in the Togeda app here: open it there first");
  const answer = await askWindow(o.dir, { ask: body }, 10_000);
  if (answer === null) throw new Error("the Togeda window didn't answer (10 s)");
  if (!answer.startsWith("{")) throw new Error(`the Togeda window: ${answer}`);
  return JSON.parse(answer);
}

/** The window writes the song now when it has it open, so this run reads the person's latest. */
async function freshen(file: string): Promise<void> {
  const dir = dirname(file);
  // Nothing unsaved in the window (its heartbeat says so, rec 2): the file is what it has, no need to ask.
  if (windowHas(dir) && heartbeatDirty(dir) !== false) {
    const answer = await askWindow(dir, { flush: true }, 3000).catch(() => null);
    // No answer from a heartbeat without "inbox" (Togeda 0.1.313 with the window's older page): write as before.
    if (answer === null && !heartbeatSays(dir)) probed.set(dir, "old");
  }
  warnOldWindow(dir);
}
const heartbeatDirty = (dir: string): boolean | undefined => { try { return JSON.parse(readFileSync(join(dir, ".togeda-window"), "utf8")).dirty; } catch { return undefined; } };
const heartbeatSays = (dir: string) => { try { return "inbox" in JSON.parse(readFileSync(join(dir, ".togeda-window"), "utf8")); } catch { return false; } };

async function open(path: string, fresh = false): Promise<Open> {
  const file = songFileOf(path);
  if (!fresh) await freshen(file);
  const parts = await readSongFile(new Uint8Array(readFileSync(file)));
  const doc = new LoroDoc();
  doc.import(parts.song);
  const model = new Model(doc as never, "agent");
  const name = (model.meta.get("name") as string) || parts.name || basename(file, ".togeda");
  // A backup (Backups/ or Backups/Agents/) reads its project's Audio Files.
  let dir = dirname(file);
  if (basename(dir) === "Agents" && basename(dirname(dir)) === "Backups") dir = dirname(dirname(dir));
  else if (basename(dir) === "Backups") dir = dirname(dir);
  return { file, dir, parts, doc, model, project: parts.project ?? randomUUID(), name, read: stamp(file) };
}

/**
 * One writer at a time (torture test, 2026-11-28: 16 agents writing one project at once kept 2 of 16 notes): a lock
 * file next to the project, made with O_EXCL; one older than 60 s is a crashed run's and is taken over.
 */
async function withLock<T>(file: string, f: () => Promise<T>): Promise<T> {
  const lock = `${file}.lock`, until = Date.now() + 30_000;
  for (;;) {
    try { closeSync(openSync(lock, "wx")); break; } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
      try { if (Date.now() - statSync(lock).mtimeMs > 60_000) { rmSync(lock, { force: true }); continue; } } catch { continue; }
      if (Date.now() > until) throw new Error(`${basename(file)} is being written by another run (${basename(lock)}); try again`);
      await new Promise((r) => setTimeout(r, 15 + Math.random() * 30));
    }
  }
  try { return await f(); } finally { rmSync(lock, { force: true }); }
}

/** A folder's .togeda files, newest first. */
const backupsIn = (dir: string) => readdirSync(dir).filter((n) => n.endsWith(".togeda")).map((n) => ({ n, t: statSync(join(dir, n)).mtimeMs })).sort((x, y) => y.t - x.t);
const keepNewest = (dir: string, n: number) => { for (const x of backupsIn(dir).slice(n)) rmSync(join(dir, x.n)); };

let backupSeq = 0;

/** Writes the project back: a backup of what was there first (Backups/, the newest 10), then the new file in one move. */
async function save(o: Open) { await withLock(o.file, () => saveLocked(o)); }
async function saveLocked(o: Open) {
  // Someone wrote the file since this run read it (another agent, the window): their edits merge in (it's a CRDT),
  // so neither run's edits are lost.
  if (existsSync(o.file) && o.read && (() => { const now = stamp(o.file); return now.mtime !== o.read.mtime || now.size !== o.read.size; })()) {
    const disk = await readSongFile(new Uint8Array(readFileSync(o.file)));
    o.doc.import(disk.song);
    if (disk.comments && o.parts.comments && disk.comments !== o.parts.comments) {
      const c = new LoroDoc(); c.import(o.parts.comments); c.import(disk.comments);
      o.parts = { ...o.parts, comments: c.export({ mode: "snapshot" }) };
    } else if (disk.comments && !o.parts.comments) o.parts = { ...o.parts, comments: disk.comments };
    for (const [k, v] of disk.plugins) if (!o.parts.plugins.has(k)) o.parts.plugins.set(k, v);
  }
  // Before each agent run, the file as it was (Backups/Agents, the newest 20; Leo 2026-11-28 "backups with
  // agent edits too"). Backups/ itself stays the app's: at most one every 5 minutes, the newest 10.
  if (existsSync(o.file)) {
    // Milliseconds and a counter: two saves in one second keep two backups (the name sorts by time).
    const stampNow = new Date().toISOString().replace(/[:T]/g, "-").replace(/\./, "-").replace(/Z$/, "");
    const stampText = `${stampNow}${(backupSeq++ % 1000).toString().padStart(3, "0")}`;
    const label = `${o.agent ?? "agent"} ${o.what ?? ""}`.replace(/[\/\\:*?"<>|\n]/g, " ").replace(/\s+/g, " ").trim().slice(0, 60);
    const agents = join(o.dir, "Backups", "Agents");
    mkdirSync(agents, { recursive: true });
    copyFileSync(o.file, join(agents, `${basename(o.file, ".togeda")} ${stampText} before ${label}.togeda`));
    keepNewest(agents, AGENT_BACKUPS);
    const backups = join(o.dir, "Backups");
    if (Date.now() - Math.max(0, ...backupsIn(backups).map((x) => x.t)) >= BACKUP_EVERY_MS) {
      copyFileSync(o.file, join(backups, `${basename(o.file, ".togeda")} ${stampText}.togeda`));
      keepNewest(backups, 10);
    }
  }
  const blob = songFileBlob({ project: o.project, name: o.name, song: o.doc.export({ mode: "snapshot" }), comments: o.parts.comments, plugins: o.parts.plugins });
  // The window has the project open: it brings the edits in and writes the file (one writer).
  if (windowHas(o.dir) && basename(dirname(o.file)) !== "Backups" && basename(dirname(o.file)) !== "Agents") {
    const answer = await askWindow(o.dir, { song: new Uint8Array(await blob.arrayBuffer()) }, 60_000);
    if (answer === "ok") { o.read = stamp(o.file); return; }
    throw new Error(answer === null ? "Togeda has this project open and didn't take the edit (waited 60 s): nothing was saved" : `Togeda has this project open and didn't take the edit: ${answer}`);
  }
  const tmp = `${o.file}.${process.pid}.part`;
  writeFileSync(tmp, new Uint8Array(await blob.arrayBuffer()));
  renameSync(tmp, o.file);
  o.read = stamp(o.file);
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

/** A 32-bit float WAV with a chunk (bext) before its data. */
function floatWav(chs: Float32Array[], chunk: Uint8Array): Buffer {
  const k = chs.length, n = chs[0].length, data = n * 4 * k, b = Buffer.alloc(12 + 24 + chunk.length + 8 + data);
  b.write("RIFF", 0); b.writeUInt32LE(b.length - 8, 4); b.write("WAVE", 8);
  b.write("fmt ", 12); b.writeUInt32LE(16, 16); b.writeUInt16LE(3, 20); b.writeUInt16LE(k, 22); b.writeUInt32LE(RATE, 24); b.writeUInt32LE(RATE * 4 * k, 28); b.writeUInt16LE(4 * k, 32); b.writeUInt16LE(32, 34);
  Buffer.from(chunk).copy(b, 36);
  const d = 36 + chunk.length;
  b.write("data", d); b.writeUInt32LE(data, d + 4);
  for (let i = 0, q = d + 8; i < n; i++) for (let c = 0; c < k; c++, q += 4) b.writeFloatLE(chs[c][i], q);
  return b;
}
/** The fades the engine plays (ui/ClipEditor.tsx fadesOf): saved ones, else a 4 ms declick on edges that cut into the source. */
const fadesOf = (c: Clip, frames: number | undefined): Fades =>
  c.fades ?? [c.span.o > 0 ? DEFAULT_FADE_FRAMES : 0, frames !== undefined && c.span.o + c.span.n < frames ? DEFAULT_FADE_FRAMES : 0, "lin", "lin"];

/** A plain WAV's (or BWF's, RF64 aside) frames from its header: no decode needed. */
function wavInfo(b: Uint8Array, total = b.length): { frames: number; channels: number; rate: number } | null {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength), tag = (o: number) => String.fromCharCode(b[o], b[o + 1], b[o + 2], b[o + 3]);
  if (b.length < 12 || tag(0) !== "RIFF" || tag(8) !== "WAVE") return null;
  let channels = 0, rate = 0, align = 0;
  for (let o = 12; o + 8 <= b.length;) {
    const id = tag(o), size = v.getUint32(o + 4, true);
    if (id === "fmt ") {
      // Only formats with one frame per block: PCM (1), IEEE float (3), or WAVE_FORMAT_EXTENSIBLE (0xFFFE) of those.
      // ADPCM and other compressed ones count blocks, not frames: togeda-render's probe reads those.
      if (size < 16 || o + 8 + size > b.length) return null;
      let tagFmt = v.getUint16(o + 8, true);
      if (tagFmt === 0xfffe) { if (size < 40) return null; tagFmt = v.getUint16(o + 32, true); }
      const bits = v.getUint16(o + 22, true);
      channels = v.getUint16(o + 10, true); rate = v.getUint32(o + 12, true); align = v.getUint16(o + 20, true);
      if ((tagFmt !== 1 && tagFmt !== 3) || !bits || align !== channels * Math.ceil(bits / 8)) return null;
    }
    if (id === "data") return channels && rate && align ? { frames: Math.floor(Math.min(size, total - o - 8) / align), channels, rate } : null;
    o += 8 + size + (size & 1);
  }
  return null;
}

/** A tool built from bridge/: build-bridge/ on a Mac (docs/dev/agents.md), build/ as CI and Linux build it; .exe on Windows (Release/ with Visual Studio). */
const exeName = (name: string) => (process.platform === "win32" ? `${name}.exe` : name);
// In the package each platform has its tools in bin/<platform>: darwin (universal), linux-x64, linux-arm64.
// In the package the native tools come in a package per platform (as esbuild's, Leo "go"): npm installs only the
// one for this computer (optionalDependencies with os and cpu), @leonidstern/togeda-<platform>/bin.
const PLATFORM = `${process.platform}-${process.arch}`; // darwin-arm64 (Apple Silicon only, Leo "no need intel"), linux-x64, linux-arm64
const binDir = () => {
  try { return join(dirname(createRequire(import.meta.url).resolve(`@leonidstern/togeda-${PLATFORM}/package.json`)), "bin"); } catch {
    return join(ROOT, "bin", PLATFORM); // a package packed with its tools inside (local tries)
  }
};
const builtTool = (name: string) => {
  const found = (PACKAGED ? [join(binDir(), exeName(name))] : [join(ROOT, "build-bridge", exeName(name)), join(ROOT, "build", exeName(name)), join(ROOT, "build", "Release", exeName(name))]).find((p) => existsSync(p));
  // 0.1.0's tools came without their execute bit (the build artifact's download drops it): put it back once.
  if (found && PACKAGED && process.platform !== "win32") { try { if (!(statSync(found).mode & 0o111)) chmodSync(found, 0o755); } catch { /* read-only install */ } }
  return found;
};

/** togeda-render (bridge/src/tools): bounce, and the format of files that aren't plain WAV. */
function renderBin(): string {
  const bin = process.env.TOGEDA_RENDER ?? builtTool("togeda-render") ?? join(ROOT, "build-bridge", exeName("togeda-render"));
  if (!existsSync(bin)) throw new Error(`no togeda-render at ${bin}: cmake --build build-bridge --target togeda-render (docs/dev/agents.md)`);
  return bin;
}
/**
 * A togeda-render command's JSON answer (one JSON value on stdout). Reading a file (music, features, analyze-wav,
 * beats, probe) is kept by the file's path, size and time and togeda-render's own (headless speed rec 4), in
 * ~/.togeda/cache/analysis: a reference read twice costs nothing. Files in temp folders and bounces aren't kept.
 */
const READS = new Set(["music", "features", "analyze-wav", "beats", "probe", "onsets"]);
/** Where a read's answer is kept, or null when it isn't kept. */
function keptRead(args: string[], bin: string): string | null {
  const file = args[1];
  if (!READS.has(args[0]) || !file || resolve(file).startsWith(resolve(tmpdir())) || /\/(Bounced Files|\.render)\//.test(resolve(file))) return null;
  try {
    const st = statSync(file), bs = statSync(bin);
    return join(KEEP, "cache", "analysis", `${createHash("sha1").update(JSON.stringify([args, resolve(file), st.size, st.mtimeMs, bs.size, bs.mtimeMs])).digest("hex")}.json`);
  } catch { return null; }
}
function keepRead(keep: string | null, out: string) {
  if (!keep) return;
  try {
    mkdirSync(dirname(keep), { recursive: true });
    writeFileSync(keep, out);
    // Now and then, only the newest 2,000 answers stay.
    if (Math.random() < 0.02) {
      const d = dirname(keep), all = readdirSync(d).map((f) => ({ f, t: statSync(join(d, f)).mtimeMs })).sort((x, y) => y.t - x.t);
      for (const x of all.slice(2000)) rmSync(join(d, x.f), { force: true });
    }
  } catch { /* a full disk: just not kept */ }
}
function renderJson<T = any>(args: string[], maxBuffer?: number): T {
  const bin = renderBin(), keep = keptRead(args, bin);
  if (keep) { try { return JSON.parse(readFileSync(keep, "utf8")); } catch { /* not kept yet */ } }
  const out = execFileSync(bin, args, { encoding: "utf8", ...(maxBuffer ? { maxBuffer } : {}) });
  const j = JSON.parse(out);
  keepRead(keep, out);
  return j;
}
/** renderJson without waiting: several reads run side by side (compare --deep, Fable's audit). */
function renderJsonAsync<T = any>(args: string[], maxBuffer?: number): Promise<T> {
  const bin = renderBin(), keep = keptRead(args, bin);
  if (keep) { try { return Promise.resolve(JSON.parse(readFileSync(keep, "utf8"))); } catch { /* not kept yet */ } }
  return new Promise((ok, no) => execFile(bin, args, { encoding: "utf8", maxBuffer: maxBuffer ?? 16 << 20 }, (err, out) => {
    if (err) return no(err);
    try { const j = JSON.parse(out); keepRead(keep, out); ok(j); } catch (e) { no(e); }
  }));
}
/** A file's samples through togeda-render decode (planar float32 in `out`), a view per channel. */
/** A whole file, also past readFileSync's 2 GiB (a 2 h 15 min take; Mac test 2026-11-29): read in 1 GiB parts. */
function readBig(path: string): Buffer {
  const size = statSync(path).size;
  if (size < 2 ** 31 - 1) return readFileSync(path);
  const b = Buffer.allocUnsafe(size), fd = openSync(path, "r");
  try { for (let at = 0; at < size;) { const n = readSync(fd, b, at, Math.min(2 ** 30, size - at), at); if (n <= 0) break; at += n; } } finally { closeSync(fd); }
  return b;
}
function decodeF32(file: string, out: string): { frames: number; channels: Float32Array[] } {
  const info = renderJson<{ frames: number; channels: number }>(["decode", file, out]);
  const buf = readBig(out), all = new Float32Array(buf.buffer, buf.byteOffset, buf.byteLength / 4);
  return { frames: info.frames, channels: Array.from({ length: info.channels }, (_, c) => all.subarray(c * info.frames, (c + 1) * info.frames)) };
}
/**
 * A clip's audio as 48 kHz float channels: a 48 kHz WAV read here (16, 24 or 32-bit, or float), anything else
 * decoded by togeda-render. Kept per file for the run.
 */
const pcmKept = new Map<string, Float32Array[]>();
function clipPcm(o: Open, c: Clip): Float32Array[] {
  const path = c.blob ? audioFiles(o).get(c.blob) : undefined;
  if (!path) throw new Error(`${c.name}: its audio isn't in Audio Files`);
  return pcmOf(path);
}
/** A file's audio as 48 kHz float channels (see clipPcm), kept per file for the run. */
function pcmOf(path: string): Float32Array[] {
  const had = pcmKept.get(path);
  if (had) return had;
  const b = readBig(path), v = new DataView(b.buffer, b.byteOffset, b.byteLength), tag = (at: number) => b.toString("ascii", at, at + 4);
  let out: Float32Array[] | null = null;
  if (b.length > 12 && tag(0) === "RIFF" && tag(8) === "WAVE") {
    let fmt = 0, ch = 0, rate = 0, bits = 0;
    for (let at = 12; at + 8 <= b.length;) {
      const id = tag(at), size = v.getUint32(at + 4, true);
      if (id === "fmt ") { fmt = v.getUint16(at + 8, true); if (fmt === 0xfffe) fmt = v.getUint16(at + 32, true); ch = v.getUint16(at + 10, true); rate = v.getUint32(at + 12, true); bits = v.getUint16(at + 22, true); }
      if (id === "data" && rate === RATE && ch && ((fmt === 1 && [16, 24, 32].includes(bits)) || (fmt === 3 && bits === 32))) {
        const bytes = bits / 8, frames = Math.floor(Math.min(size, b.length - at - 8) / (bytes * ch));
        out = Array.from({ length: ch }, () => new Float32Array(frames));
        // 16-bit and float as typed arrays (a DataView read a sample was most of a long take's read).
        const start = b.byteOffset + at + 8;
        if ((fmt === 1 && bits === 16 && start % 2 === 0) || (fmt === 3 && start % 4 === 0)) {
          const src = fmt === 3 ? new Float32Array(b.buffer, start, frames * ch) : new Int16Array(b.buffer, start, frames * ch), k = fmt === 3 ? 1 : 1 / 32768;
          for (let c = 0; c < ch; c++) { const d = out[c]; for (let f = 0, q = c; f < frames; f++, q += ch) d[f] = src[q] * k; }
          break;
        }
        for (let f = 0, q = at + 8; f < frames; f++) for (let k = 0; k < ch; k++, q += bytes)
          out[k][f] = fmt === 3 ? v.getFloat32(q, true) : bits === 16 ? v.getInt16(q, true) / 32768 : bits === 24 ? ((b[q] | (b[q + 1] << 8) | (b[q + 2] << 16)) << 8 >> 8) / 8388608 : v.getInt32(q, true) / 2147483648;
        break;
      }
      at += 8 + size + (size & 1);
    }
  }
  if (!out) {
    const tmp = mkdtempSync(join(tmpdir(), "togeda-pcm-"));
    try { out = decodeF32(path, join(tmp, "a.f32")).channels.map((x) => new Float32Array(x)); } finally { rmSync(tmp, { recursive: true, force: true }); }
  }
  pcmKept.set(path, out);
  return out;
}

/** findBeats' stretches (togeda-render music and beats): where a tempo holds, how sure (0..1) and the next best. */
type Stretch = { at: number; bpm: number; sure: number; rival: number };
/** Under this a stretch is "unsure" (tempo recs round 2, Leo 2026-11-30; tempo-bench's made-up takes read 0.36 or more). */
const UNSURE = 0.2;
const minSec = (sec: number) => `${Math.floor(sec / 60)}:${String(Math.floor(sec % 60)).padStart(2, "0")}`;
/** A tempo in words: "136 BPM", "136 BPM (unsure: 87 fits almost as well)", the stretches when it changes, or free time. */
function tempoWords(bpm: number | null, stretches: Stretch[] = []): string {
  if (!bpm) return "free time (no steady beat)";
  const one = (x: Stretch) => `${r1(x.bpm)} BPM${x.sure < UNSURE ? ` (unsure: ${r1(x.rival)} fits almost as well)` : ""}`;
  // Stretches under 12 s are the joins between two tempos: left out of the words, kept in the JSON.
  const long = stretches.filter((x, i) => (stretches[i + 1]?.at ?? Infinity) - x.at >= 12 || i === stretches.length - 1);
  if (long.length <= 1) return long[0] ? one({ ...long[0], bpm }) : `${bpm} BPM`;
  return long.map((x) => `${one(x)} from ${minSec(x.at)}`).join(", ");
}

/** A file's tempo from its audio (Auto-Warp's beat finder, togeda-render beats), when it's sure enough. */
function measuredBpm(path: string): number | null {
  try { const j = renderJson(["beats", path]); if (j.bpm > 0 && j.confidence > 2) return r1(j.bpm); } catch { /* none */ }
  return null;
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
function snapshot(o: Open): { bytes: Uint8Array; sources: [number, string][]; renders: RenderSpec[] } {
  const m = o.model;
  const frames = new Map(m.files().map((f) => [f.hash, f.frames]));
  const renderFrames = new Map<string, number>(); // warped clips' renders (warp.ts), by key
  let ids = new Map<string, number>();
  const warps = new Warps() as unknown as { ready: Map<string, unknown>; request: (media: unknown, job: { key: string }) => void; renderSpec: (media: unknown, key: string) => RenderSpec | null };
  // A render asked for is made by togeda-render (as the app's engine makes it): here it counts as ready at once.
  warps.request = (_media, job) => { warps.ready.set(job.key, job); };
  const eng = Object.create(Engine.prototype) as Record<string, unknown>;
  Object.assign(eng, {
    writer: new SnapshotWriter(), warps, trackIndex: new Map(), returnIndex: new Map(), pagedIds: new Set(), exportSpans: [], diskSpans: [],
    source: (_media: unknown, key: string | null) => {
      if (!key || !(frames.get(key) || renderFrames.get(key))) return -1;
      if (!ids.has(key)) ids.set(key, ids.size);
      return ids.get(key)!;
    },
    release: () => {},
  });
  const media = {
    get: (h: string) => (frames.has(h) ? { frames: frames.get(h)!, version: 1 } : renderFrames.has(h) ? { frames: renderFrames.get(h)!, version: 1 } : undefined),
    keep: () => {}, dropRender: () => {},
  };
  const fill = (Engine.prototype as unknown as { fill: (...a: unknown[]) => SnapshotWriter }).fill;
  const pass = () => m.reading(() => fill.call(eng, null, m, media, { solo: new Set(), audition: null }, (t: Track) => dbToGain(t.volumeDb), new Map()));
  let w = pass();
  // Warped clips: the first pass asked for their renders; their lengths known, the second plays them.
  const renders = [...warps.ready.keys()].map((k) => warps.renderSpec(media, k)).filter((r): r is RenderSpec => !!r);
  if (renders.length) {
    for (const r of renders) renderFrames.set(r.key, Math.round(r.map[r.map.length - 2] - r.map[0]));
    ids = new Map();
    w = pass();
  }
  w.master(dbToGain(m.master().volumeDb));
  return { bytes: w.bytes().slice(), sources: [...ids].map(([h, i]) => [i, h]), renders };
}

type BounceOpts = { out?: string; tail: number; tailGiven?: boolean; from?: string; to?: string; fromTick?: number; toTick?: number; track?: string; stems?: boolean; heard?: boolean; dry?: boolean; app?: boolean };

/** Plug-ins that play (not bypassed) on a track, a return or Main: then a bounce prints them as the app does. */
function playingPlugins(o: Open): string[] {
  return o.model.fxTracks().flatMap((t) => t.fx.filter((f) => !f.bypass && !t.off).map((f) => `${f.name} on ${t.name}`));
}

/**
 * A bounce with plug-ins (Leo 2026-11-28, rec 1): the Togeda app itself, with
 * no window (togeda-agent, DAW_HEADLESS), opens the file and exports it with
 * every plug-in printed, as Export does, on your AU, VST3 and CLAP. Its first
 * use starts that app (about 10 s); it stays for the next bounce, which
 * brings the file's new edits into its copy (about 1 s), and quits after 20
 * minutes unused (`togeda-agent quit --name togeda-bounce` ends it now).
 */
function bounceInApp(o: Open, b: BounceOpts) {
  if (PACKAGED) throw new Error("bounce --app drives the Togeda app from Togeda's repo; from npm, bounce prints plug-ins with the headless plug-in host (no --app)");
  const cli = join(ROOT, "web/scripts/agent/togeda-agent.mjs");
  const agent = (args: string[], timeout = 15 * 60_000) => execFileSync(process.execPath, [cli, ...args, "--name", "togeda-bounce"], { encoding: "utf8", timeout });
  const live = (() => { try { return JSON.parse(readFileSync(join(homedir(), ".togeda-agents", "togeda-bounce", "agent.json"), "utf8")); } catch { return null; } })();
  let running = false;
  if (live) { try { process.kill(live.pid, 0); running = true; } catch { /* gone */ } }
  if (!running) agent(["start", "--plugins", "au,vst3,clap", "--idle", "20"], 120_000);
  // The first bounce opens the file there; later ones bring its new edits into that copy (about a second).
  agent(["sync", o.file], 600_000);
  const fromBar = b.from ? Math.floor(Number(String(b.from).split(".")[0])) : undefined;
  // The Export window takes whole bars, the last one in: to 17 (17.1.1) is up to bar 16, to 17.3 takes bar 17.
  const toBar = b.to ? (() => { const [n, beat = "1", six = "1"] = String(b.to).split("."); return Math.max(1, beat === "1" && six === "1" ? Number(n) - 1 : Number(n)); })() : undefined;
  const stems = !!(b.stems || b.track);
  const tmp = mkdtempSync(join(tmpdir(), "togeda-bounce-"));
  const r = JSON.parse(agent(["bounce", `${tmp}/`, "--kind", stems ? "stems" : "mix", ...(fromBar ? ["--firstBar", String(fromBar)] : []), ...(toBar ? ["--lastBar", String(toBar)] : [])]));
  const loud = (t: string) => { const x = t.match(/Integrated\n(−?[\d.]+) LUFS[\s\S]*?True peak\n(−?[\d.]+) dBTP/); return x ? { lufs: Number(x[1].replace("−", "-")), truePeak: Number(x[2].replace("−", "-")) } : {}; };
  const range = b.from || b.to ? ` ${b.from ?? 1}-${b.to ?? "end"}` : "";
  if (!stems) {
    const to = resolve(b.out ?? join(o.dir, "Bounced Files", `${o.name}${range} - mix.wav`));
    mkdirSync(dirname(to), { recursive: true });
    copyFileSync(r.file, to);
    rmSync(tmp, { recursive: true, force: true });
    return { file: to, ...loud(r.report), plugins: "printed by the Togeda app", printed: playingPlugins(o) };
  }
  const dir = b.out && !b.track ? resolve(b.out) : join(o.dir, "Bounced Files", `${o.name}${range} stems`);
  mkdirSync(dir, { recursive: true });
  execFileSync("unzip", ["-o", "-q", r.file, "-d", dir]);
  rmSync(tmp, { recursive: true, force: true });
  const files = readdirSync(dir).filter((n) => n.endsWith(".wav"));
  if (b.track) {
    const t = track(o, b.track);
    const hit = files.find((n) => n.replace(/^\d+ /, "").replace(/\.wav$/, "") === t.name);
    if (!hit) throw new Error(`no stem for ${t.name} in the export (${files.join(", ")})`);
    const to = resolve(b.out ?? join(o.dir, "Bounced Files", `${o.name} - ${t.name}.wav`));
    copyFileSync(join(dir, hit), to);
    return { track: t.name, file: to, plugins: "printed by the Togeda app" };
  }
  return { files: files.map((n) => join(dir, n)), ...loud(r.report), plugins: "printed by the Togeda app" };
}

/**
 * Where togeda-render keeps each file's decoded samples and warp renders between runs (Fable's audit: a printed
 * bounce decoded every file three or four times). Out of the project's folder (no synced copies of it), the newest
 * 4 GB, checked now and then.
 */
const DECODED = join(KEEP, "cache", "decoded");
// The settings as given, before this file adds its own: a serve's key for launchers (client.mjs envKey).
const givenEnv = { ...process.env };
process.env.TOGEDA_DECODED_DIR ??= DECODED;
function pruneDecoded() {
  if (Math.random() > 0.05) return;
  try {
    const all = readdirSync(DECODED).map((f) => { const st = statSync(join(DECODED, f)); return { f, t: st.mtimeMs, b: st.size }; }).sort((x, y) => y.t - x.t);
    let sum = 0;
    for (const x of all) { sum += x.b; if (sum > 4 * 1024 ** 3) rmSync(join(DECODED, x.f), { force: true }); }
  } catch { /* none yet */ }
}
// Scratch folders prepRender made: a serve that stops mid-print (a warm-up) removes what's left of them.
const liveScratch = new Set<string>();
function prepRender(o: Open): string {
  pruneDecoded();
  for (const d of liveScratch) if (!existsSync(d)) liveScratch.delete(d);
  const { bytes, sources, renders } = snapshot(o);
  const files = audioFiles(o);
  const recipe = new Map(renders.map((r) => [r.key, r]));
  const base = join(o.dir, "Bounced Files", ".render");
  mkdirSync(base, { recursive: true });
  const tmp = mkdtempSync(join(base, "run-"));
  liveScratch.add(tmp);
  writeFileSync(join(tmp, "song.esn1"), bytes);
  writeFileSync(join(tmp, "sources.tsv"), sources.map(([i, h]) => {
    // A warped clip's render: its file, then how to make it (mode, transpose, formants, the map's [out, src] pairs).
    const r = recipe.get(h);
    return r ? `${i}\t${h}\t${files.get(r.blob) ?? ""}\trender\t${r.mode}\t${r.transpose}\t${r.formants ? 1 : 0}\t${r.map.join(",")}` : `${i}\t${h}\t${files.get(h) ?? ""}`;
  }).join("\n") + "\n");
  return tmp;
}
const songEnd = (o: Open) => Math.max(0, ...o.model.clips().filter((c) => !c.mute && !c.lane).map((c) => o.model.ticksToFrames(o.model.clipEnd(c))));

type Analysis = {
  from: number; frames: number; seconds: number; lufs: number | null; range: number | null; truePeak: number | null; samplePeak: number | null; clippedSamples: number;
  balance: { lowPercent: number; midPercent: number; highPercent: number }; mono: { correlation: number; lufs: number | null; dropLu: number | null };
  silent: [number, number][]; sections: { name: string; start: number; end: number; lufs: number | null; peak: number | null }[];
  tracks: { track: number; lufs: number | null; peak: number | null; energyPercent: number }[];
  bands: { hz: number; db: number | null }[]; dynamics: { crestDb: number | null; punchDb: number | null; transientsPerSecond: number };
  tempo: { bpm: number; confidence: number }; key: { name: string; confidence: number };
};

/**
 * What an agent can't hear, in numbers (Leo 2026-11-28, idea 1): the mix's
 * loudness and each section's, peaks and clipped samples, low/mid/high
 * balance, silent stretches, mono compatibility, each track's share of the
 * mix. With plug-ins playing, the mix's numbers come from the app's printed
 * bounce; track shares are without plug-ins then.
 */
async function analyze(o: Open, b: { from?: string; to?: string }) {
  const m = o.model, bin = renderBin(); // here first: no tool, no files written
  const end = songEnd(o);
  const from = b.from ? m.ticksToFrames(tick(o, b.from)) : 0, to = b.to ? m.ticksToFrames(tick(o, b.to)) : end;
  if (to <= from) throw new Error("nothing to analyze: the range is empty");
  const marks = m.markers().map((k) => ({ name: k.name, start: m.ticksToFrames(k.tick) })).sort((x, y) => x.start - y.start);
  const sections = marks.map((k, i) => ({ ...k, end: i + 1 < marks.length ? marks[i + 1].start : end })).filter((x) => x.end > x.start);
  const secArgs = (list: { name: string; start: number; end: number }[]) => list.flatMap((x) => ["--section", `${Math.round(x.start)}:${Math.round(x.end)}:${x.name.replace(/:/g, " ")}`]);
  const tmp = prepRender(o);
  let dry: Analysis;
  try {
    dry = JSON.parse(execFileSync(bin, [join(tmp, "song.esn1"), join(tmp, "sources.tsv"), String(Math.round(to - from)), "-", "--from", String(Math.round(from)), "--analyze", ...secArgs(sections)], { encoding: "utf8" }));
  } finally { rmSync(tmp, { recursive: true, force: true }); }
  let a = dry, printed = false;
  if (playingPlugins(o).length) {
    const out = join(o.dir, "Bounced Files", ".render", "analyze.wav");
    const r = (await bounce(o, { out, tail: 0, from: b.from, to: b.to })) as { file: string };
    // The print starts at `from`: its sections counted from there, then put back on the project's time.
    a = { ...renderJson<Analysis>(["analyze-wav", r.file, ...secArgs(sections.map((x) => ({ ...x, start: x.start - from, end: x.end - from })))]), tracks: dry.tracks };
    a.sections = a.sections.map((x) => ({ ...x, start: x.start + from, end: x.end + from }));
    a.silent = a.silent.map(([x, y]) => [x + from, y + from]);
    printed = true;
  }
  const names = [...m.tracks(), ...m.returns()].map((t) => t.name);
  const at = (f: number) => bar(o, m.framesToTicks(f));
  return lookOf(a, {
    range: `${at(from)}-${at(to)}`, project: { bpm: m.bpm() },
    plugins: printed ? "printed (the mix's numbers); track shares without them" : playingPlugins(o).length ? "left out" : "none",
    silent: a.silent.map(([x, y]) => `${at(x)}-${at(y)}`),
    sections: a.sections.map((x) => ({ name: x.name, range: `${at(x.start)}-${at(x.end)}`, lufs: x.lufs, peak: x.peak })),
    tracks: dry.tracks.map((t) => ({ name: names[t.track], lufs: t.lufs, peak: t.peak, sharePercent: t.energyPercent })).sort((x, y) => y.sharePercent - x.sharePercent),
  });
}

/**
 * What changed between two analyses, in words an agent can act on (Leo 2026-11-29, speed recs 6 and 7): loudness,
 * peaks, dynamics, low/mid/high, the tone (each band against the overall change), width, each section and each
 * track; only changes past a small threshold, biggest first within a kind.
 */
function heardDiff(a: Look, b: Look): string[] {
  const out: string[] = [];
  const d = (x: number | null | undefined, y: number | null | undefined) => (x == null || y == null ? null : r1(y - x));
  const sign = (v: number) => `${v > 0 ? "+" : ""}${v}`;
  const lu = d(a.lufs, b.lufs);
  if (lu !== null && Math.abs(lu) >= 0.3) out.push(`loudness ${sign(lu)} LU (${a.lufs} → ${b.lufs} LUFS)`);
  const tp = d(a.truePeak, b.truePeak);
  if (tp !== null && Math.abs(tp) >= 0.3) out.push(`true peak ${sign(tp)} dB (${a.truePeak} → ${b.truePeak} dBTP)`);
  const lra = d(a.loudnessRange, b.loudnessRange);
  if (lra !== null && Math.abs(lra) >= 0.5) out.push(`loudness range ${sign(lra)} LU`);
  const crest = d(a.dynamics.crestDb, b.dynamics.crestDb);
  if (crest !== null && Math.abs(crest) >= 0.5) out.push(`crest ${sign(crest)} dB (${crest < 0 ? "more compressed, less peaky" : "more open, peakier"})`);
  const punch = d(a.dynamics.punchDb, b.dynamics.punchDb);
  if (punch !== null && Math.abs(punch) >= 0.5) out.push(`punch ${sign(punch)} dB`);
  for (const k of ["lowPercent", "midPercent", "highPercent"] as const) {
    const v = d(a.balance[k], b.balance[k]);
    if (v !== null && Math.abs(v) >= 2) out.push(`${k.replace("Percent", "")} share ${sign(v)} points (${a.balance[k]} → ${b.balance[k]} %)`);
  }
  // Tone: togeda-render gives each band in dB against the whole, so a louder mix doesn't read as "more of
  // everything" (subtracting the loudness change again made a plain gain read as +6 dB in every band).
  const tone = b.bands.map((x, i) => ({ hz: x.hz, v: d(a.bands[i]?.db, x.db) })).filter((x): x is { hz: number; v: number } => x.v !== null && Number.isFinite(x.v))
    .filter((x) => Math.abs(x.v) >= 1.5).sort((x, y) => Math.abs(y.v) - Math.abs(x.v)).slice(0, 6);
  for (const x of tone) out.push(`${x.v > 0 ? "more" : "less"} around ${x.hz >= 1000 ? `${r1(x.hz / 1000)} kHz` : `${Math.round(x.hz)} Hz`}: ${sign(x.v)} dB against the rest`);
  const corr = a.mono.correlation != null && b.mono.correlation != null ? Math.round((b.mono.correlation - a.mono.correlation) * 100) / 100 : null;
  if (corr !== null && Math.abs(corr) >= 0.05) out.push(`${corr < 0 ? "wider" : "narrower"}: L/R correlation ${a.mono.correlation} → ${b.mono.correlation}`);
  const drop = d(a.mono.dropLu, b.mono.dropLu);
  if (drop !== null && Math.abs(drop) >= 0.5) out.push(`in mono it loses ${b.mono.dropLu} LU (was ${a.mono.dropLu})`);
  for (const x of b.sections) {
    const w = a.sections.find((y) => y.name === x.name), v = d(w?.lufs, x.lufs);
    if (v !== null && Math.abs(v) >= 0.5) out.push(`section ${x.name} ${sign(v)} LU`);
  }
  for (const x of b.tracks) {
    const w = a.tracks.find((y) => y.name === x.name);
    if (!w) { out.push(`track ${x.name} is new (${x.sharePercent} % of the mix)`); continue; }
    const v = d(w.lufs, x.lufs), sh = r1(x.sharePercent - w.sharePercent);
    if ((v !== null && Math.abs(v) >= 0.5) || Math.abs(sh) >= 2) out.push(`track ${x.name}${v !== null ? ` ${sign(v)} LU` : ""}, ${sign(sh)} points of the mix (${w.sharePercent} → ${x.sharePercent} %)`);
  }
  for (const w of a.tracks) if (!b.tracks.some((x) => x.name === w.name)) out.push(`track ${w.name} is gone (was ${w.sharePercent} %)`);
  return out;
}

/** analyze --vs: the project now against an earlier state (the last run, n runs, an age, or a backup file). */
async function analyzeVs(o: Open, vs: string | true, b: { from?: string; to?: string }) {
  const v = vs === true ? "last" : vs;
  const was = v === "last" ? before(o, { runs: 1 }) : /^\d+$/.test(v) ? before(o, { runs: Number(v) })
    : /^\d+(?:\.\d+)?\s*(s|m|h)$/.test(v) || /^\d{4}-\d\d-\d\d/.test(v) ? before(o, { since: v })
    : existsSync(home(v)) ? await open(home(v)) : null;
  if (!was) throw new Error(`--vs ${v}: last, a number of runs (2), an age (10m, 2h), a time (2026-11-29T09:00) or a backup .togeda`);
  const then = await analyze(was, b), now = await analyze(o, b);
  const edits = changes(data(was), data(o)).map(changeLine);
  const heard = heardDiff(then, now);
  return { vs: v, range: now.range, heard: heard.length ? heard : ["no audible change past the thresholds (0.3 LU, 0.5 dB crest, 2 points of balance, 1.5 dB of tone)"],
    edits: edits.length > 12 ? [...edits.slice(0, 12), `… and ${edits.length - 12} more (togeda diff)`] : edits, then: { lufs: then.lufs, truePeak: then.truePeak }, now: { lufs: now.lufs, truePeak: now.truePeak } };
}

/**
 * analyze --at <track>/<plug-in> (speed rec 6): what one plug-in does to this song. The track's input as it plays
 * here (with the prints that feed a bus or Main), through the chain up to the plug-in and up to and with it (the
 * ones after it left out), both read as analyze reads the mix, and the difference said in words.
 */
async function analyzeAt(o: Open, spec: string, b: { from?: string; to?: string }) {
  const cut = spec.lastIndexOf("/");
  if (cut <= 0) throw new Error(`--at ${spec}: <track>/<plug-in>, like Vocals/2 or "Vocals/Pro-Q 3"`);
  const m = o.model, bin = renderBin();
  if (!hostBin()) throw new Error(NO_HOST);
  const mainT = m.masterTrack();
  const name = spec.slice(0, cut), t = /^main$/i.test(name) && mainT ? mainT : track(o, name), s = slot(t, spec.slice(cut + 1)), k = t.fx.indexOf(s);
  const all = [...m.tracks(), ...m.returns()], idx = t.id === mainT?.id ? -1 : all.indexOf(t);
  const end = songEnd(o);
  const from = b.from ? m.ticksToFrames(tick(o, b.from)) : 0, to = b.to ? m.ticksToFrames(tick(o, b.to)) : end;
  if (to <= from) throw new Error("nothing to analyze: the range is empty");
  const at = Math.max(0, from - PREROLL), frames = Math.round(to - at), skip = Math.round(from - at);
  const tmp = prepRender(o);
  let pr: Awaited<ReturnType<typeof printPlugins>> | null = null;
  const ws: { h: Awaited<ReturnType<typeof openHost>> | null } = { h: null };
  try {
    const { levels } = JSON.parse(execFileSync(bin, [join(tmp, "song.esn1"), join(tmp, "sources.tsv"), "0", "-", "--order"], { encoding: "utf8" }).trim()) as { levels?: number[] };
    // A bus or Main hears the prints of what plays into it (print cache); a track on the first level hears only its clips.
    const needs = idx < 0 || (levels?.[idx] ?? 0) > 0;
    if (needs) pr = await printPlugins(o, from, to, false);
    const dir = pr?.dir ?? join(tmp, "prints"), base = pr?.scratch ?? tmp;
    mkdirSync(dir, { recursive: true });
    const input = join(dir, idx < 0 ? "tap-main.f32" : `in${idx}.f32`);
    const args = [join(base, "song.esn1"), join(base, "sources.tsv"), String(frames), "-", "--from", String(at), "--prints", dir, "--prints-at", String(at)];
    if (idx < 0) execFileSync(bin, [...args, "--print-input", "-1", input]);
    else execFileSync(bin, [...args, "--print-inputs", String(idx), dir]);
    const bpm = m.bpmAt(m.framesToTicks(at)), [sigNum, sigDen] = m.sigAt(m.framesToTicks(at));
    const auto = fxAutomation(m, t.id);
    const through = async (upto: number, out: string) => {
      ws.h ??= await openHost(undefined, { turn: t.fx.some(takesTurns) });
      const slots = t.fx.map((sl, i) => ({ key: sl.key, plugin: sl.plugin, bypass: i > upto || (i < upto ? fxOff(t, sl) : false), by: sl.by, params: sl.params, auto: auto[sl.key] ?? {}, state: slotState(o, sl) }));
      // printChain deletes its input and events when done: each pass gets its own copies (the input is read again
      // as "before" for the first plug-in, and twice for a later one).
      const ev = join(dir, `ev${idx}.bin`), inCopy = join(dir, `tap-in-${upto}.f32`), evCopy = join(dir, `tap-ev-${upto}.bin`);
      copyFileSync(input, inCopy);
      const hasEv = idx >= 0 && existsSync(ev);
      if (hasEv) copyFileSync(ev, evCopy);
      await printChain(ws.h.ws, { id: `render:tap:${randomUUID().slice(0, 8)}`, name: t.name, trackName: `${t.name} (analyze)`, project: o.project, projectName: o.name, slots,
        input: inCopy, output: out, ...(hasEv ? { events: evCopy } : {}), frames, at, bpm, sigNum, sigDen });
      return out;
    };
    const look = (f32: string, wav: string) => {
      const buf = readFileSync(f32), x = new Float32Array(buf.buffer, buf.byteOffset, frames * 2);
      wav24(wav, x.subarray(skip, frames), x.subarray(frames + skip, frames * 2));
      return lookOf(renderJson<Analysis>(["analyze-wav", wav]), { range: "", project: { bpm: 0 }, plugins: "", silent: [], sections: [], tracks: [] });
    };
    // Before: the chain up to the plug-in (the input itself for the first one); after: with it.
    const pre = k > 0 ? await through(k - 1, join(dir, "tap-before.f32")) : input;
    const post = await through(k, join(dir, "tap-after.f32"));
    const a1 = look(pre, join(dir, "tap-before.wav")), a2 = look(post, join(dir, "tap-after.wav"));
    const barAt = (f: number) => bar(o, m.framesToTicks(f));
    const brief = (l: Look) => ({ lufs: l.lufs, truePeak: l.truePeak, loudnessRange: l.loudnessRange, crestDb: l.dynamics.crestDb, punchDb: l.dynamics.punchDb, balance: l.balance, correlation: l.mono.correlation });
    const heard = heardDiff(a1, a2);
    return { at: `${t.name} / ${k + 1} ${s.name}${fxOff(t, s) ? " (off in the project: heard as if on)" : ""}`, range: `${barAt(from)}-${barAt(to)}`,
      heard: heard.length ? heard : ["no audible change past the thresholds (0.3 LU, 0.5 dB crest, 2 points of balance, 1.5 dB of tone)"],
      before: brief(a1), after: brief(a2), later: t.fx.slice(k + 1).map((x) => x.name) };
  } finally {
    await ws.h?.close().catch(() => {});
    rmSync(tmp, { recursive: true, force: true });
    if (pr) rmSync(pr.scratch, { recursive: true, force: true });
  }
}

/** analyze's answer from togeda-render's numbers, with the parts that need the project (bars, names) given. */
function lookOf(a: Analysis, p: { range: string; project: { bpm: number }; plugins: string; silent: string[];
  sections: { name: string; range: string; lufs: number | null; peak: number | null }[]; tracks: { name: string; lufs: number | null; peak: number | null; sharePercent: number }[] }) {
  return {
    range: p.range, seconds: a.seconds, lufs: a.lufs, loudnessRange: a.range, truePeak: a.truePeak, samplePeak: a.samplePeak, clippedSamples: a.clippedSamples,
    bands: a.bands, dynamics: { plrDb: a.truePeak !== null && a.lufs !== null ? r1(a.truePeak - a.lufs) : null, ...a.dynamics },
    tempo: a.tempo.confidence > 2 ? a.tempo.bpm : null, key: a.key.confidence > 0.5 ? a.key.name : null, project: p.project,
    balance: a.balance, mono: a.mono, plugins: p.plugins, silent: p.silent, sections: p.sections, tracks: p.tracks,
  };
}
type Look = ReturnType<typeof lookOf>;

/** A reference file in the same numbers as analyze (togeda-render analyze-wav). */
const lookAtFile = (file: string): Look => lookOf(renderJson<Analysis>(["analyze-wav", file]), { range: "", project: { bpm: 0 }, plugins: "", silent: [], sections: [], tracks: [] });

/**
 * How streaming services would play the mix (idea 6): the gain each applies to
 * reach its loudness, and whether a true peak over -1 dBTP may clip after
 * their lossy encoding. Spotify (normal, -14 LUFS) raises only while the peak
 * stays under -1 dBTP; Apple Music (Sound Check, -16) and YouTube (-14, only
 * turns down) as they document it.
 */
function streaming(l: Look) {
  if (l.lufs === null || l.truePeak === null) return null;
  const spotify = Math.min(-14 - l.lufs, Math.max(0, -1 - l.truePeak));
  const apple = -16 - l.lufs, youtube = Math.min(0, -14 - l.lufs);
  const clip = l.truePeak > -1;
  return {
    spotify: { gainDb: r1(-14 - l.lufs > 0 ? spotify : -14 - l.lufs), plays: r1(l.lufs + (-14 - l.lufs > 0 ? spotify : -14 - l.lufs)) },
    appleMusic: { gainDb: r1(apple), plays: r1(l.lufs + apple) }, youtube: { gainDb: r1(youtube), plays: r1(l.lufs + youtube) },
    clipRisk: clip ? `true peak ${l.truePeak} dBTP: may clip after encoding (keep it under -1)` : null,
  };
}

/**
 * The mix next to a reference (Leo 2026-11-28, compare and "do recs and
 * 6,7,8,9"): one or more reference files (averaged), or the project itself
 * before the last run (--before, --runs n, --since 10m) or another project
 * file (--with: a backup, another version). Loudness, dynamics, ten bands,
 * width, tempo and key side by side, what differs in words, how streaming
 * services would play it, and suggested commands (not run: try them with
 * --dry-run).
 */
async function compare(o: Open, refs: string[], b: { from?: string; to?: string; before?: boolean; runs?: number; since?: string; with?: string; deep?: boolean; taste?: string }) {
  // --taste <profile> (taste ear 1): where the project falls outside a taste profile's ranges, alone or with references.
  const tasted = b.taste ? (await tasteCheck(o.dir, b.taste))[0] as ReturnType<typeof check> : null;
  if (tasted && !refs.length && !b.before && !b.runs && !b.since && !b.with) return { comparedWith: `taste ${tasted.profile}`, summary: tasted.outside, taste: tasted, suggested: tasted.suggested };
  const mine = await analyze(o, b);
  const deep = b.deep && refs.length ? await compareDeep(o, home(refs[0])) : null;
  let theirs: Look[] = [], label: string;
  if (b.before || b.runs || b.since) {
    theirs = [await analyze(before(o, { runs: b.runs ?? 1, since: b.since }), b)];
    label = b.since ? `the project ${b.since} ago` : `before the last ${b.runs && b.runs > 1 ? `${b.runs} runs` : "run"}`;
  } else if (b.with) {
    const other = await open(b.with);
    theirs = [await analyze(other, b)];
    label = basename(other.file);
  } else {
    if (!refs.length) throw new Error("compare: a reference file (or several), or --before / --with <project>");
    theirs = refs.map((f) => {
      const file = home(f);
      if (!existsSync(file)) throw new Error(`no reference file ${f}`);
      return lookAtFile(file);
    });
    label = theirs.length === 1 ? basename(refs[0]) : `the average of ${theirs.length} references`;
  }
  const avg = (get: (l: Look) => number | null) => { const v = theirs.map(get).filter((x): x is number => x !== null && Number.isFinite(x)); return v.length ? r1(v.reduce((a2, c) => a2 + c, 0) / v.length) : null; };
  const row = (get: (l: Look) => number | null) => { const x = get(mine), y = avg(get); return [x, y, x === null || y === null ? null : r1(x - y)] as const; };
  const rows = {
    lufs: row((l) => l.lufs), loudnessRange: row((l) => l.loudnessRange), truePeak: row((l) => l.truePeak), plrDb: row((l) => l.dynamics.plrDb),
    crestDb: row((l) => l.dynamics.crestDb), punchDb: row((l) => l.dynamics.punchDb), transientsPerSecond: row((l) => l.dynamics.transientsPerSecond),
    correlation: row((l) => l.mono.correlation), lowPercent: row((l) => l.balance.lowPercent), midPercent: row((l) => l.balance.midPercent), highPercent: row((l) => l.balance.highPercent),
  };
  const bands = mine.bands.map((bd, i) => ({ hz: bd.hz, mix: bd.db, reference: avg((l) => l.bands[i]?.db ?? null), difference: bd.db === null ? null : r1(bd.db - (avg((l) => l.bands[i]?.db ?? null) ?? bd.db)) }));
  const say: string[] = [];
  const lu = rows.lufs[2];
  if (lu !== null && Math.abs(lu) >= 1) say.push(`${Math.abs(lu)} LU ${lu < 0 ? "quieter" : "louder"} than ${label}`);
  for (const bd of [...bands].filter((x) => x.difference !== null && Math.abs(x.difference) >= 2).sort((x, y) => Math.abs(y.difference!) - Math.abs(x.difference!)).slice(0, 3))
    say.push(`${Math.abs(bd.difference!)} dB ${bd.difference! > 0 ? "more" : "less"} around ${hzText(bd.hz)}`);
  const plr = rows.plrDb[2];
  if (plr !== null && Math.abs(plr) >= 2) say.push(plr > 0 ? `more open: ${plr} dB more peak over loudness` : `more squashed: ${-plr} dB less peak over loudness`);
  const w = rows.correlation[2];
  if (w !== null && Math.abs(w) >= 0.1) say.push(w > 0 ? "narrower (more mono)" : "wider");
  // Suggested moves (idea 9): commands to try, never run here.
  const moves: string[] = [];
  const P = JSON.stringify(o.dir);
  if (lu !== null && lu <= -1 && mine.truePeak !== null) {
    const room = -1 - mine.truePeak;
    if (room >= 0.5) moves.push(`togeda mix ${P} main --volume ${r1(Math.min(-lu, room) + (o.model.masterTrack()?.volumeDb ?? 0))} --dry-run   # louder by ${r1(Math.min(-lu, room))} dB, keeping the true peak under -1 dBTP`);
    if (-lu > room + 0.5) {
      const lim = firstPlugin("Pro-L 2", "AUPeakLimiter");
      if (lim) moves.push(`togeda fx ${P} main add ${JSON.stringify(lim)} --dry-run   # the rest (${r1(-lu - Math.max(0, room))} dB) needs a limiter on Main`);
    }
  }
  const big = bands.filter((x) => x.difference !== null && Math.abs(x.difference) >= 3).sort((x, y) => Math.abs(y.difference!) - Math.abs(x.difference!));
  if (big.length) {
    const eq = firstPlugin("Pro-Q 3", "Pro-Q 4", "AUNBandEQ");
    if (eq) moves.push(`togeda fx ${P} main add ${JSON.stringify(eq)} --dry-run   # then ${big.slice(0, 3).map((x) => `${x.difference! > 0 ? "cut" : "boost"} ~${Math.min(6, Math.abs(Math.round(x.difference! / 2)))} dB at ${hzText(x.hz)}`).join(", ")}`);
  }
  const tempos = theirs.map((l) => l.tempo).filter((x): x is number => !!x);
  if (refs.length && tempos.length && mine.project.bpm && Math.abs(tempos[0] - mine.project.bpm) > 1) moves.push(`togeda tempo ${P} ${Math.round(tempos[0])} --dry-run   # the reference's tempo`);
  return {
    comparedWith: label, columns: ["mix", "reference", "difference"], ...rows, bands,
    tempo: { project: mine.project.bpm, mix: mine.tempo, reference: theirs.map((l) => l.tempo) }, key: { mix: mine.key, reference: theirs.map((l) => l.key) },
    summary: say.length ? say : [`close to ${label}`], streaming: streaming(mine), suggested: [...moves, ...(deep?.suggested ?? []), ...(tasted?.suggested ?? [])], plugins: mine.plugins,
    ...(deep ? { deep: deep.report } : {}), ...(tasted ? { taste: tasted } : {}),
  };
}

/**
 * compare --deep (Leo 2026-11-28, compare recs 1-4): the mix (bounced dry) and the first reference read as
 * music (sections, energy by bar, groove by bar, swing) and fingerprinted (low end): section by section,
 * the arrangement's shape, the groove, the low end, each difference with a command to try.
 */
async function compareDeep(o: Open, ref: string) {
  if (!existsSync(ref)) throw new Error(`no reference file ${ref}`);
  const dir = mkdtempSync(join(tmpdir(), "togeda-deep-")), mix = join(dir, "mix.wav");
  type M = { bpm: number; sections: { label: string; fromBar: number; toBar: number; levelDb: number }[]; energy: { bar: number; db: number; bright: number; width: number; low: number }[];
    groove: { bar: number; kick: string; snare: string; hats: string }[]; swingPercent: number | null; chords: string[]; key: { fromBar: number; key: string }[] };
  const music = (f: string) => renderJsonAsync<M>(["music", f], 64 << 20);
  const feat = (f: string) => renderJsonAsync<{ lowSidePercent: number; duckDb: number; bands: number[]; flatness: number }>(["features", f]);
  // The reference's reads start now and run while the mix bounces; the mix's two side by side after (Fable's audit:
  // seven calls in a row, 3.2 s).
  const theirs = Promise.all([music(ref), feat(ref)]);
  theirs.catch(() => {}); // awaited below
  await bounce(o, { out: mix, tail: 0, tailGiven: false, stems: false, heard: false, dry: true, app: false });
  const [[mm, mf], [rm, rf]] = await Promise.all([Promise.all([music(mix), feat(mix)]), theirs]);
  rmSync(dir, { recursive: true, force: true });
  const P = JSON.stringify(o.dir), suggested: string[] = [], say: string[] = [];
  // 1. Section by section, in order (the last ones paired from the end when the counts differ).
  const avgIn = (m: M, a: number, z: number, k: "db" | "bright" | "width" | "low") => { const v = m.energy.filter((e) => e.bar >= a && e.bar <= z).map((e) => e[k]); return v.length ? r1(v.reduce((x, y) => x + y, 0) / v.length) : null; };
  const n = Math.min(mm.sections.length, rm.sections.length);
  const sections = Array.from({ length: n }, (_, i) => {
    const a = mm.sections[i], c = rm.sections[i];
    const row = (k: "db" | "bright" | "width" | "low") => { const x = avgIn(mm, a.fromBar, a.toBar, k), y = avgIn(rm, c.fromBar, c.toBar, k); return { mix: x, reference: y, difference: x === null || y === null ? null : r1(x - y) }; };
    const out = { mix: `${a.label} bars ${a.fromBar}-${a.toBar}`, reference: `${c.label} bars ${c.fromBar}-${c.toBar}`, loudnessDb: row("db"), brightPercent: row("bright"), widthPercent: row("width"), lowPercent: row("low") };
    const d = out.loudnessDb.difference, lowD = out.lowPercent.difference;
    if (d !== null && Math.abs(d) >= 3) say.push(`section ${i + 1} (${out.mix}) is ${Math.abs(d)} dB ${d > 0 ? "louder" : "quieter"} than theirs (${out.reference}) against the rest of the song`);
    if (lowD !== null && Math.abs(lowD) >= 10) say.push(`section ${i + 1} has ${Math.abs(lowD)} points ${lowD > 0 ? "more" : "less"} low end than theirs`);
    return out;
  });
  // 2. The arrangement: sections, length, where full energy first arrives (within 1.5 dB of the loudest bar).
  const full = (m: M) => { const top = Math.max(...m.energy.map((e) => e.db)); return m.energy.find((e) => e.db >= top - 1.5)?.bar ?? null; };
  const arrangement = { sections: [mm.sections.length, rm.sections.length], bars: [mm.energy.length, rm.energy.length], fullEnergyAtBar: [full(mm), full(rm)] };
  if (arrangement.fullEnergyAtBar[0] && arrangement.fullEnergyAtBar[1] && Math.abs(arrangement.fullEnergyAtBar[0] - arrangement.fullEnergyAtBar[1]) >= 8)
    say.push(`your track reaches full energy at bar ${arrangement.fullEnergyAtBar[0]}, theirs at bar ${arrangement.fullEnergyAtBar[1]}`);
  // 3. The groove: each drum's most common bar, steps that differ, swing.
  const usual = (m: M, k: "kick" | "snare" | "hats") => { const c = new Map<string, number>(); for (const g of m.groove) if (/[KSH]/.test(g[k])) c.set(g[k], (c.get(g[k]) ?? 0) + 1); return [...c].sort((x, y) => y[1] - x[1])[0]?.[0] ?? ".".repeat(16); };
  const groove = (["kick", "snare", "hats"] as const).map((k) => { const a = usual(mm, k), c = usual(rm, k); return { drum: k, mix: a, reference: c, differentSteps: [...a].filter((x, i) => (x !== ".") !== (c[i] !== ".")).length }; });
  const swing = { mix: mm.swingPercent, reference: rm.swingPercent };
  const off = groove.filter((g) => g.differentSteps >= 3);
  if (off.length) {
    say.push(`the groove differs on ${off.map((g) => `${g.drum} (${g.differentSteps} steps)`).join(", ")}`);
    // Their groove as beats in the bar, to write into the score file's drum parts.
    const beats = (row: string) => JSON.stringify([...row].flatMap((x, i) => (x === "." ? [] : [i / 4])));
    suggested.push(`togeda score ${P} --file score.json   # their groove in your drum parts: Kick at ${beats(groove[0].reference)}, Snare at ${beats(groove[1].reference)}, Hat at ${beats(groove[2].reference)}`);
  }
  if (swing.mix !== null && swing.reference !== null && Math.abs(swing.mix - swing.reference) >= 4)
    say.push(`swing: yours ${swing.mix}%, theirs ${swing.reference}%`), suggested.push(`togeda vary ${P} '#<drums clip>' --swing ${r1(swing.reference / 100)} --dry-run   # their swing`);
  // 4. The low end: mono under 120 Hz, and the mids ducking after each beat (sidechain).
  const low = { sidePercentUnder120Hz: { mix: r1(mf.lowSidePercent), reference: r1(rf.lowSidePercent) }, duckAfterBeatDb: { mix: r1(mf.duckDb), reference: r1(rf.duckDb) } };
  if (mf.lowSidePercent - rf.lowSidePercent >= 5) say.push(`your low end is wider: ${r1(mf.lowSidePercent)}% side under 120 Hz, theirs ${r1(rf.lowSidePercent)}% (keep bass mono)`);
  if (rf.duckDb - mf.duckDb <= -2) {
    say.push(`theirs pumps: the mids dip ${r1(mf.duckDb - rf.duckDb)} dB more after each beat than yours (sidechain)`);
    suggested.push(`togeda auto ${P} <pad or bass track> vol --shape duck --from 1 --to 9 --depth ${Math.min(10, Math.round(mf.duckDb - rf.duckDb + 2))} --dry-run   # a pump like theirs`);
  }
  // 5. Harmony (compare 7): chord rhythm, how many chords, the loop they repeat, chords outside the key; only
  // between two files that have notes (flatness as in similar), in numerals so any key compares.
  const pitched = mf.flatness < 0.25 && rf.flatness < 0.25;
  const harmony = pitched ? (() => {
    const a = harmonyOf(mm), c = harmonyOf(rm);
    if (!a || !c) return null;
    if (Math.abs(a.barsPerChord - c.barsPerChord) >= 1) say.push(`chord rhythm: yours changes chord every ${a.barsPerChord} bars, theirs every ${c.barsPerChord}`);
    if (Math.abs(a.distinct - c.distinct) >= 3) say.push(`${a.distinct} different chords in yours, ${c.distinct} in theirs`);
    if (a.asMajor.join(" ") === c.asMajor.join(" ")) say.push(`the same progression as theirs (${c.loopChords.join(" ")} in their key)`);
    else if (a.loopBars && c.loopBars && a.loopBars !== c.loopBars) say.push(`your chords repeat every ${a.loopBars} bars, theirs every ${c.loopBars}`);
    if (Math.abs(a.outsideKeyPercent - c.outsideKeyPercent) >= 20) say.push(`${a.outsideKeyPercent}% of your bars have a chord outside the key, ${c.outsideKeyPercent}% of theirs`);
    return { mix: a, reference: c };
  })() : null;
  // 6. The ear (taste ear 2-4): how yours goes as heard, its monotony and its transitions, next to theirs.
  const mine = await hearProject(o, true, mm as unknown as Music), theirsH = heardFile(basename(ref), rm as unknown as Music);
  const mt = transitionSummary(transitions(mine)), rt = transitionSummary(transitions(theirsH));
  const mMono = monotony(mine), rMono = monotony(theirsH);
  const kinds = (t: typeof rt) => (["fill", "gap", "riser", "impact", "reverse"] as const).filter((k) => t.share[k] >= 0.3).map((k) => (k === "gap" ? "a gap" : k === "impact" ? "an impact" : `a ${k}`));
  if (mt.changes && mt.nothing / mt.changes > rt.nothing / Math.max(1, rt.changes) + 0.2)
    say.push(`${mt.nothing} of ${mt.changes} changes have nothing${kinds(rt).length ? `, theirs have ${kinds(rt).join(" or ")}` : `; ${rt.nothing} of ${rt.changes} of theirs`}`);
  if (mMono.longestStill >= 16 && mMono.longestStill > rMono.longestStill + 4) {
    say.push(`nothing changes for ${mMono.longestStill} bars at a stretch in yours (${mMono.stillRuns.map((x) => `bars ${x.fromBar}-${x.toBar}`).join(", ")}), at most ${rMono.longestStill} in theirs`);
    for (const st of mMono.stillRuns.slice(0, 2)) {
      const clipId = mine.drumTrack ? mine.clipAt?.(mine.drumTrack, st.fromBar + 7) : null;
      suggested.push(clipId ? `togeda vary ${P} '#${clipId}' --busier 0.4 --bar ${st.fromBar + 7 - (o.model.clipById(clipId) ? Math.floor(o.model.tempoMap().barAt(o.model.clipById(clipId)!.span.s) + 1e-9) : 0)} --dry-run   # something new in bars ${st.fromBar}-${st.toBar}`
        : `togeda score ${P} --file score.json   # a fill in bar ${st.fromBar + 7} to break bars ${st.fromBar}-${st.toBar} (write it, or a drummer's: togeda patterns --fill)`);
    }
  }
  // A fill into each change of yours that has nothing, where theirs mostly have one (written, or a drummer's).
  if (rt.share.fill >= 0.3) for (const c of transitions(mine).filter((x) => changeText(x) === "nothing").slice(0, 3))
    suggested.push(`togeda patterns --fill   # then: togeda pattern ${P} <a drummer's fill> --at ${c.bar - 1} --bars 1 --track ${JSON.stringify(mine.drumTrack ?? "Drums")} --dry-run, or write a fill into bar ${c.bar - 1} in your score file (into ${c.name})`);
  if (rt.share.gap >= 0.3) for (const c of transitions(mine).filter((x) => changeText(x) === "nothing").slice(0, 2))
    suggested.push(`togeda auto ${P} main vol ${c.bar - 1}.4.1=0 ${c.bar - 1}.4.2=-60 ${c.bar - 1}.4.4=-60 ${c.bar}=0 --dry-run   # a gap on the last beat before ${c.name}`);
  // Contrast, hook and tension next to theirs (second round rec 6).
  const cM = contrast(mine), cR = contrast(theirsH);
  if (cM && cR && cR.db - cM.db >= 3) say.push(`less contrast than theirs: your loudest section is ${cM.db} dB over your quietest, theirs ${cR.db} dB`);
  const hM = hook(mine), hR = hook(theirsH);
  if (hM && hR && hR.comesBack - hM.comesBack >= 0.25) say.push(`your top line repeats its phrases ${Math.round(hM.comesBack * 100)}% of the time, theirs ${Math.round(hR.comesBack * 100)}% (a hook comes back)`);
  const tM = tension(mine), tR = tension(theirsH);
  if (tM?.built !== null && tR?.built !== null && tM && tR && (tR.built ?? 0) - (tM.built ?? 0) >= 0.4) say.push(`your tension peaks are built up to ${Math.round((tM.built ?? 0) * 100)}% of the time, theirs ${Math.round((tR.built ?? 0) * 100)}%`);
  const ear = { overall: { mix: overall(mine), reference: overall(theirsH) }, listen: listen(mine, 8), monotony: { mix: mMono.lines, reference: rMono.lines }, transitions: { mix: mt.lines, reference: rt.lines } };
  return { report: { sections, arrangement, groove, swing, lowEnd: low, harmony: harmony ?? (pitched ? "no chords found" : "left out: one of them has no notes (drums or noise)"), ear, summary: say }, suggested };
}

const PCS = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
const NUMERALS = ["I", "bII", "II", "bIII", "III", "IV", "#IV", "V", "bVI", "VI", "bVII", "VII"];
/**
 * A file's harmony from togeda-render's chords by bar: numerals against its first key (lower case = minor),
 * bars per chord, chords used, the shortest loop (1-8 bars) that 80% of bars repeat, chords outside the key.
 */
function harmonyOf(m: { chords: string[]; key: { key: string }[] }) {
  const bars = m.chords.filter((c) => c !== "N");
  if (bars.length < 2 || !m.key.length) return null;
  const key = m.key[0].key, tonic = PCS.indexOf(key.replace(/m$/, "")), minor = key.endsWith("m");
  const num = (ch: string) => { const r = PCS.indexOf(ch.replace(/m$/, "")); if (r < 0 || tonic < 0) return ch; const n = NUMERALS[(r - tonic + 12) % 12]; return ch.endsWith("m") ? n.replace(/[IV]+/, (r2) => r2.toLowerCase()) : n; };
  const seq = m.chords.map((c) => (c === "N" ? "-" : num(c)));
  const runs: string[] = [];
  for (const x of seq) if (x !== "-" && runs[runs.length - 1] !== x) runs.push(x);
  let loopBars = 0;
  for (let p = 1; p <= 8 && !loopBars; p++) {
    let same = 0, all = 0;
    for (let i = p; i < seq.length; i++) if (seq[i] !== "-") { all++; if (seq[i] === seq[i - p]) same++; }
    if (all >= p && same / all >= 0.8) loopBars = p;
  }
  const loopNums: string[] = [];
  for (const x of (loopBars ? seq.slice(seq.findIndex((y) => y !== "-")).slice(0, loopBars) : runs.slice(0, 8))) if (x !== "-" && loopNums[loopNums.length - 1] !== x) loopNums.push(x);
  // Numerals count from the tonic's major scale, so a minor key's own III, VI and VII are bIII, bVI and bVII.
  const inKey = minor ? ["i", "ii", "bIII", "iv", "v", "V", "bVI", "bVII"] : ["I", "ii", "iii", "IV", "V", "vi"];
  const named = (n: string) => { const up = n.replace(/[iv]+/, (r2) => r2.toUpperCase()), i = NUMERALS.indexOf(up); if (i < 0 || tonic < 0) return n; return PCS[(tonic + i) % 12] + (n === up ? "" : "m"); };
  return {
    key, barsPerChord: r1(bars.length / Math.max(1, runs.length)), distinct: new Set(bars).size,
    loopBars: loopBars || null, loop: loopNums, loopChords: loopNums.map(named),
    // The loop counted from the relative major, so Am F C G in A minor and in C major (one key read two ways) match.
    asMajor: loopNums.map((n) => { const c2 = named(n), r = PCS.indexOf(c2.replace(/m$/, "")), t = (tonic + (minor ? 3 : 0)) % 12; const x = NUMERALS[(r - t + 12) % 12]; return c2.endsWith("m") ? x.replace(/[IV]+/, (r2) => r2.toLowerCase()) : x; }),
    outsideKeyPercent: Math.round((100 * seq.filter((x) => x !== "-" && !inKey.includes(x)).length) / bars.length),
  };
}

// ---------- The taste ear (Leo 2026-11-28, "do recs as well"; taste.ts) ----------

/** Bar lines of the project (frames at 48 kHz), from bar 1 to the bar after the last clip ends. */
function barLines(o: Open, end: number): number[] {
  const map = o.model.tempoMap(), out: number[] = [];
  for (let b = 0; b < 2000; b++) {
    const f = o.model.ticksToFrames(map.tickOfBar(b));
    out.push(Math.round(f));
    if (f >= end) break;
  }
  return out;
}
/**
 * A project as heard (taste ear 2-4): its mix bounced dry, the ear on the project's own bars (togeda-render
 * ear --bars), music for chords and swing; sections from its markers (else the ones music finds, at their
 * time); which tracks sound in each bar; parts that repeat bar for bar with no change.
 */
async function hearProject(o: Open, full = true, given?: Music): Promise<Heard & { lufs: number | null; music: Music | null }> {
  const m = o.model, end = songEnd(o);
  if (end <= 0) throw new Error("nothing to hear: the project has no clips");
  const dir = mkdtempSync(join(tmpdir(), "togeda-ear-")), mix = join(dir, "mix.wav");
  try {
    // Dry (fast) unless an instrument plays a MIDI track: then its sound is the music, so the plug-ins are printed.
    const instruments = o.model.tracks().some((t) => !t.mute && t.fx.some((f) => !fxOff(t, f) && f.inst));
    const b = (await bounce(o, { out: mix, tail: 0, tailGiven: true, stems: false, heard: false, dry: !instruments, app: false })) as { lufs?: number | null };
    const lines = barLines(o, end);
    const ear = JSON.parse(execFileSync(renderBin(), ["ear", mix, "--bars", lines.join(",")], { encoding: "utf8", maxBuffer: 64 << 20 })) as Ear;
    // music (about 8 s for a song) for chords, swing and, without markers, sections; left out when only the ear counts (taste learn).
    const mu = given ?? (full ? JSON.parse(execFileSync(renderBin(), ["music", mix], { encoding: "utf8", maxBuffer: 256 << 20 })) as Music
      : { chords: [], sections: [], swingPercent: null, firstBarAt: 0, bpm: m.bpm() } as unknown as Music);
    const map = m.tempoMap(), barOf = (t: number) => Math.floor(map.barAt(t) + 1e-9) + 1, n = ear.bars.length;
    let marks = m.markers().map((k) => ({ name: k.name, bar: barOf(k.tick) })).filter((k) => k.bar <= n).sort((x, y) => x.bar - y.bar);
    marks = marks.filter((k, i) => i === 0 || k.bar !== marks[i - 1].bar);
    let sections: Heard["sections"];
    if (marks.length >= 2) {
      if (marks[0].bar > 1) marks.unshift({ name: "Start", bar: 1 });
      sections = marks.map((k, i) => ({ name: k.name, fromBar: k.bar, toBar: i + 1 < marks.length ? marks[i + 1].bar - 1 : n }));
    } else {
      // The ear is on the project's own bars, so its cuts are project bars (music's own sections aren't: left out).
      sections = heardFile(o.name, { ...mu, ear, sections: [] }).sections;
      sections = sections.filter((s) => s.toBar >= s.fromBar);
    }
    // What plays in each bar, and each track's bars as fingerprints (notes, or the audio and where in it).
    const playing: string[][] = Array.from({ length: n }, () => []);
    const prints = new Map<string, string[]>();
    const clipAt = new Map<string, string>();
    for (const t of m.tracks()) {
      if (t.mute || t.group) continue;
      const fp: string[] = Array(n).fill("");
      for (const c of m.clips().filter((c) => c.span.t === t.id && !c.mute && !c.lane)) {
        const a = barOf(c.span.s), z = barOf(Math.max(c.span.s, m.clipEnd(c) - 1));
        for (let bi = a; bi <= Math.min(n, z); bi++) {
          const s0 = map.tickOfBar(bi - 1), s1 = map.tickOfBar(bi);
          let sound = !c.notes;
          let key = c.notes ? "" : `${c.blob}@${Math.round(m.ticksToFrames(s0) - m.ticksToFrames(c.span.s) + c.span.o)}`;
          if (c.notes) {
            const inBar = c.notes.filter((x) => !x.off).map((x) => ({ x, at: m.midiTickOnTimeline(c, x.t) })).filter(({ at }) => at >= s0 && at < s1);
            sound = inBar.length > 0;
            key = inBar.map(({ x, at }) => `${x.p}:${Math.round(at - s0)}:${x.d}:${x.v}`).sort().join(",");
          }
          if (!sound) continue;
          if (!playing[bi - 1].includes(t.name)) playing[bi - 1].push(t.name);
          fp[bi - 1] += key;
          clipAt.set(`${t.name}|${bi}`, c.id);
        }
      }
      prints.set(t.name, fp);
    }
    // Repeats: a track playing the same bar (or the same 2 or 4 bars) 8 bars or more in a row, note for note.
    const repeats: Heard["repeats"] = [];
    for (const [name, fp] of prints) {
      let i = 0;
      while (i < n) {
        let found: { period: number; to: number } | null = null;
        for (const p of [1, 2, 4]) {
          if (!fp[i] || i + p >= n) continue;
          let j = i + p;
          while (j < n && fp[j] && fp[j] === fp[j - p]) j++;
          if (j - i >= Math.max(8, 2 * p) && (!found || j > found.to)) found = { period: p, to: j };
        }
        if (found) {
          repeats.push({ track: name, fromBar: i + 1, toBar: found.to, what: `the same ${found.period === 1 ? "bar" : `${found.period} bars`} ${Math.round((found.to - i) / found.period)} times with no change` });
          i = found.to;
        } else i++;
      }
    }
    const drumTrack = m.tracks().find((t) => /drum|beat|kit|perc/i.test(t.name))?.name ?? null;
    // Each MIDI track's feel (its notes against the nearest 16th, in ms; velocity spread) and register by section.
    const tracks: NonNullable<Heard["tracks"]> = [], register: NonNullable<Heard["register"]> = [];
    const sixteenth = (PPQ * 4) / 16;
    const notesOf = (t: Track) => m.clips().filter((c) => c.span.t === t.id && !c.mute && !c.lane && c.notes).flatMap((c) => c.notes!.filter((x) => !x.off).map((x) => ({ x, at: m.midiTickOnTimeline(c, x.t) })));
    for (const t of m.tracks()) {
      const ns = notesOf(t);
      if (!ns.length) continue;
      const ms = ns.map(({ at }) => { const g = Math.round(at / sixteenth) * sixteenth; return (m.ticksToFrames(at) - m.ticksToFrames(g)) / RATE * 1000; }).sort((p, q) => p - q);
      const v = ns.map(({ x }) => x.v), vm = mean0(v), vs = Math.sqrt(mean0(v.map((y) => (y - vm) ** 2)));
      tracks.push({ name: t.name, ms: Math.round(ms[Math.floor(ms.length / 2)] * 10) / 10, velSpread: vm ? Math.round((vs / vm) * 100) / 100 : null, notes: ns.length });
    }
    for (const s of sections) {
      const a = map.tickOfBar(s.fromBar - 1), z = map.tickOfBar(s.toBar), by = new Map<number, string[]>();
      for (const t of m.tracks()) {
        if (/drum|beat|kit|perc/i.test(t.name)) continue;
        const ps = notesOf(t).filter(({ at }) => at >= a && at < z).map(({ x }) => x.p).sort((p, q) => p - q);
        if (ps.length < 4) continue;
        const oct = Math.floor(ps[Math.floor(ps.length / 2)] / 12);
        by.set(oct, [...(by.get(oct) ?? []), t.name]);
      }
      for (const [octave, names] of by) register.push({ section: s.name, octave, tracks: names });
    }
    const hp: Heard = {
      name: o.name, kind: "project", bpm: m.bpm(), ear, sections, chords: Array.from({ length: n }, (_, i) => mu.chords[Math.max(0, Math.min(mu.chords.length - 1, Math.round(((lines[i] / RATE - mu.firstBarAt) * mu.bpm) / 240)))] ?? "N"),
      swing: mu.swingPercent, pitched: mean0(ear.bars.map((x) => x.flat)) < 0.25, playing, repeats, project: o.dir, drumTrack,
      clipAt: (tr, bi) => clipAt.get(`${tr}|${bi}`) ?? null, tracks, register, audioParts: m.clips().some((c) => !c.notes && !c.mute && !c.lane),
      top: full ? mu.top?.map((nt) => ({ ...nt, at: nt.at + (mu.firstBarAt * mu.bpm) / 60 })) : undefined, drumFeel: full ? mu.feel : undefined, tonic: full ? tonicOf(mu.key?.[0]?.key) : null,
    };
    return { ...hp, lufs: b.lufs ?? null, music: full ? mu : null };
  } finally { rmSync(dir, { recursive: true, force: true }); }
}
const mean0 = (v: number[]) => (v.length ? v.reduce((a, b) => a + b, 0) / v.length : 0);
/** A file or a project as heard, with its harmony's bars per chord (for taste measures). */
async function hearAny(path: string): Promise<{ heard: Heard; barsPerChord: number | null; lufs: number | null; open?: Open }> {
  const p = resolve(path.replace(/^~(?=\/|$)/, homedir()));
  if (existsSync(p) && (p.endsWith(".togeda") || (statSync(p).isDirectory() && readdirSync(p).some((n) => n.endsWith(".togeda"))))) {
    const o = await openKept(p);
    const h = await hearProject(o);
    return { heard: h, barsPerChord: h.pitched ? harmonyOf({ chords: h.chords, key: [{ key: guessKey(h.chords) }] })?.barsPerChord ?? null : null, lufs: h.lufs, open: o };
  }
  if (!existsSync(p)) throw new Error(`no file or project at ${path}`);
  const mu = await musicOf(p, renderBin());
  const h = heardFile(basename(p).replace(/\.[^.]+$/, ""), mu);
  return { heard: h, barsPerChord: h.pitched ? harmonyOf(mu)?.barsPerChord ?? null : null, lufs: null };
}
/** The commonest chord's root, as a key for numerals (a project's bars have no key reading of their own). */
function guessKey(chords: string[]): string {
  const c = new Map<string, number>();
  for (const x of chords) if (x !== "N") c.set(x, (c.get(x) ?? 0) + 1);
  return [...c].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "C";
}
/**
 * (e) Stock sounds (second round rec 6): each audio track of a project, bounced alone (dry), against the sound
 * library (`similar`'s places, cached), flagged when it all but matches a short file there (a loop or one-shot as it
 * came). MIDI tracks are left out (their sound is the instrument's).
 */
async function stockSounds(o: Open, say: (w: string) => void): Promise<{ track: string; file: string; distance: number }[]> {
  const audio = o.model.tracks().filter((t) => !t.mute && o.model.clips().some((c) => c.span.t === t.id && !c.notes && !c.mute && !c.lane));
  if (!audio.length) return [];
  const dir = mkdtempSync(join(tmpdir(), "togeda-stock-"));
  try {
    const out: { track: string; file: string; distance: number }[] = [];
    const lib = audioUnder([...soundRoots(), join(KEEP, "freesound")].filter((d) => existsSync(d)), AUDIO_EXT);
    say(`stock sounds: ${audio.length} audio track${audio.length === 1 ? "" : "s"} against ${lib.length} library files`);
    for (const t of audio) {
      const stem = join(dir, `${t.id}.wav`);
      // Only where it plays (a stem padded with silence to the song's end reads as another sound).
      const cs = o.model.clips().filter((c) => c.span.t === t.id && !c.notes && !c.mute && !c.lane);
      const from = Math.min(...cs.map((c) => c.span.s)), to = Math.max(...cs.map((c) => o.model.clipEnd(c)));
      await bounce(o, { out: stem, track: t.name, from: bar(o, from), to: bar(o, to), tail: 0, tailGiven: true, stems: false, heard: false, dry: true, app: false });
      const feats = await featuresFor([stem, ...lib], renderBin());
      const me = feats.get(stem);
      if (!me) continue;
      feats.delete(stem);
      const best = rank(me, feats, "all")[0];
      const short = best && (feats.get(best.file)?.seconds ?? 99) <= 30;
      if (best && best.distance <= 0.12 && short) out.push({ track: t.name, file: best.file, distance: best.distance });
    }
    return out;
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

/** Listening notes, monotony and transitions for a file or a project, as text or JSON. */
async function listenText(path: string, every: number, asJson: boolean, stock = false): Promise<string> {
  const { heard, open: o } = await hearAny(path);
  const stocks = stock && o ? await stockSounds(o, (w) => process.stderr.write(`${w}\n`)) : [];
  const stockLines = stocks.map((x) => `stock sound: ${x.track} all but matches ${x.file.replace(homedir(), "~")} (distance ${x.distance}): as it came from the library?`);
  const notes = listen(heard, every), mono = monotony(heard), tr = transitionSummary(transitions(heard));
  if (asJson) return JSON.stringify({ ok: true, command: "listen", result: { name: heard.name, every, bars: heard.ear.bars.length, sections: heard.sections, notes, overall: overall(heard), stock: stocks, monotony: { ...mono, lines: undefined, said: mono.lines }, transitions: tr } });
  return [`${heard.name}: ${heard.ear.bars.length} bars, ${heard.sections.length} sections (${heard.kind === "project" ? "the project's bars and sections" : "bars and sections as heard"}), one line per ${every} bars`, "",
    ...notes, "", "the song as a whole:", ...[...overall(heard), ...stockLines].map((l) => `  ${l}`), "", "monotony and surprise:", ...(mono.lines.length ? mono.lines.map((l) => `  ${l}`) : ["  no run of 16 bars without change, no exact copies"]),
    ...(mono.surprises.length ? [`  biggest changes at bars ${mono.surprises.join(", ")}`] : []),
    "", `transitions (${tr.changes} change${tr.changes === 1 ? "" : "s"}, ${tr.nothing} with nothing):`, ...tr.lines.map((l) => `  ${l}`)].join("\n");
}

// ---------- Taste profiles, decisions, ranking (taste.ts) ----------

const LINK = /^https?:\/\//i;
/**
 * A link played silently (taste 1b): togeda-listen (bridge/src/tools/togeda-listen.mm,
 * Mac) opens it in a hidden WKWebView and takes only that web view's sound through a muted Core Audio process tap
 * (macOS 14.2+; nothing reaches the speakers), at 1x, into a temp file read here
 * and deleted at once. TOGEDA_LISTEN_OFF=1 turns it off (tests).
 */
const listenBin = () => process.env.TOGEDA_LISTEN_BIN ?? [join(ROOT, "build-bridge", "togeda-listen"), join(ROOT, "build", "togeda-listen")].find((p) => existsSync(p));
const STOPPED = "stopped";
/**
 * One track played by a player (slot of of): the whole track, muted, at 1x; `early` gets the growing file after 30 s
 * of it (a first reading), `live` the process (to stop it). Rejects with "closed" when the person closed the player.
 */
async function listenToLink(url: string, maxSeconds: number, say: (w: string) => void, o: { slot?: number; of?: number; early?: (file: string) => void; live?: (p: import("node:child_process").ChildProcess) => void } = {}):
  Promise<{ title: string; music: Music; speed: number }> {
  if (process.env.TOGEDA_LISTEN_OFF) throw new Error("silent playback is off (TOGEDA_LISTEN_OFF)");
  const exe = listenBin();
  if (!exe) throw new Error("listening to links needs togeda-listen (Mac): cmake --build build-bridge --target togeda-listen");
  const dir = mkdtempSync(join(tmpdir(), "togeda-listen-")), out = join(dir, "heard.wav");
  try {
    const r = await new Promise<{ code: number; json: string }>((ok) => {
      const p = spawn(exe, [url, "--out", out, "--max", String(maxSeconds), "--slot", String(o.slot ?? 0), "--of", String(o.of ?? 1)], { stdio: ["ignore", "pipe", "pipe"] });
      o.live?.(p);
      let so = "";
      p.stdout.on("data", (d) => (so += d));
      p.stderr.on("data", (d) => String(d).split("\n").filter(Boolean).forEach((l) => { if (/togeda-listen: early/.test(l)) o.early?.(out); else if (process.env.TOGEDA_LISTEN_VERBOSE) say(l); }));
      p.on("close", (code) => ok({ code: code ?? 1, json: so }));
    });
    const j = (() => { try { return JSON.parse(r.json.trim().split("\n").pop() ?? "{}"); } catch { return {}; } })() as { title?: string; seconds?: number; error?: string; speed?: number };
    if (j.error === "closed") throw new Error("closed");
    if (r.code === 4 || r.code === 143) throw new Error(STOPPED);
    if (r.code !== 0 || j.error || !existsSync(out)) throw new Error(`${url}: ${j.error ?? "nothing heard"}`);
    const music = JSON.parse(execFileSync(renderBin(), ["music", out], { encoding: "utf8", maxBuffer: 256 << 20 })) as Music;
    // A page's title as the song's: Bandcamp's "▶︎ " while playing and " | Album | Artist" after it, YouTube's " - YouTube".
    const title = (j.title || url).replace(/^[\s▶︎►]+/u, "").replace(/ - YouTube$/, "").replace(/^(.+?) \| (.+?) \| (.+)$/, "$3 - $1");
    return { title, music, speed: j.speed ?? 1 };
  } finally { rmSync(dir, { recursive: true, force: true }); }
}
/** An album's, set's or playlist's own track list, read from its page by a player that plays nothing. */
async function listTracks(url: string): Promise<{ url: string; title: string }[]> {
  if (!/bandcamp\.com\/album\/|soundcloud\.com\/[^/]+\/sets\/|[?&]list=|youtube\.com\/playlist/.test(url)) return [{ url, title: "" }];
  const exe = listenBin();
  if (!exe) return [{ url, title: "" }];
  const r = await new Promise<string>((ok) => execFile(exe, [url, "--list"], { encoding: "utf8", timeout: 60_000 }, (_e, so) => ok(so)));
  try { const t = (JSON.parse(r.trim().split("\n").pop() ?? "{}") as { tracks?: { url: string; title: string }[] }).tracks ?? []; return t.length ? t : [{ url, title: "" }]; } catch { return [{ url, title: "" }]; }
}
/** A provisional reading of a track still playing: the growing file's sound (tempo, brightness, busyness). */
function earlyReading(file: string): string {
  try {
    const f = JSON.parse(execFileSync(renderBin(), ["features", file], { encoding: "utf8", timeout: 30_000 })) as { bpm: number; onsetsPerSecond: number; bands: number[] };
    return `about ${Math.round(f.bpm)} BPM, ${f.onsetsPerSecond.toFixed(1)} hits a second`;
  } catch { return "too little yet"; }
}

/**
 * Links played silently, whole tracks, by up to 5 muted players at once (5 per site at most; Leo 2026-11-28, "muted
 * players, 5 at once at 2x"): an album's, set's or playlist's tracks from its page, each track once ever and 50 a day
 * per site; a first reading after 30 s of each, the final one when it has played to its end (only finished tracks
 * count). Closing a player's window stops the run; what finished is kept.
 */
async function playQueue(links: { url: string; why: string }[], store: ReturnType<typeof loadLinks>, o: { players: number; cap: number; max: number; refresh: boolean },
  say: (w: string) => void, put: (s: { url: string; title: string; measures: Measures }) => void, how: string[], failed: string[]) {
  const tracks: { url: string; title: string; site: string; key: string }[] = [];
  for (const l of links) {
    if (l.why) say(`${l.url}: played silently (${l.why})`);
    for (const t of await listTracks(l.url)) {
      const site = (() => { try { return new URL(t.url).hostname.replace(/^(www|m)\./, "").replace(/^.*\.bandcamp\.com$/, "bandcamp.com"); } catch { return "other"; } })();
      const key = `played:${t.url.replace(/^https?:\/\//, "").replace(/[?#].*$/, (q) => (/[?&]v=/.test(q) ? q.match(/[?&]v=[\w-]+/)![0] : ""))}`;
      if (tracks.some((x) => x.key === key)) continue;
      const kept = store.songs[key];
      if (kept && !o.refresh) { put({ url: t.url, title: kept.title, measures: kept.measures }); how.push(`${kept.title}: measured before (${kept.at.slice(0, 10)}), not played again`); continue; }
      tracks.push({ url: t.url, title: t.title || t.url, site, key });
    }
  }
  if (!tracks.length) return;
  const players = Math.max(1, Math.min(5, Math.round(o.players)));
  say(`playing ${tracks.length} track${tracks.length === 1 ? "" : "s"} silently, whole, ${Math.min(players, tracks.length)} at a time (muted players at 1x; Ctrl+C stops)`);
  const running = new Set<import("node:child_process").ChildProcess>(), perSite = new Map<string, number>();
  let next = 0, stopped = false;
  const onInt = () => { stopped = true; for (const p of running) p.kill("SIGTERM"); };
  process.once("SIGINT", onInt);
  const worker = async (slot: number) => {
    while (!stopped) {
      const i = tracks.findIndex((t, k) => k >= next && (perSite.get(t.site) ?? 0) < 5);
      if (i < 0 || next >= tracks.length) return;
      const [t] = tracks.splice(i, 1);
      const gate = siteGate(store, t.site, o.cap);
      if (gate) { failed.push(`${t.title}: ${gate}`); continue; }
      store.sites[t.site].count++;
      perSite.set(t.site, (perSite.get(t.site) ?? 0) + 1);
      let child: import("node:child_process").ChildProcess | null = null;
      try {
        const r = await listenToLink(t.url, o.max, say, { slot, of: players, live: (p) => { child = p; running.add(p); }, early: (f) => say(`${t.title}: sound (early): ${earlyReading(f)}`) });
        const h = heardFile(r.title, r.music), harm = h.pitched ? harmonyOf(r.music) : null, measures = measure(h, harm?.barsPerChord ?? null);
        store.songs[t.key] = { title: r.title, url: t.url, measures, at: new Date().toISOString(), via: "played" };
        saveLinks(store);
        put({ url: t.url, title: r.title, measures });
        how.push(`${r.title}: played silently, whole`);
        say(`${r.title}: sound ✓ form ✓`);
      } catch (e) {
        store.sites[t.site].count--;
        const m = (e as Error).message;
        if (m === "closed") { if (!stopped) say("a player was closed: stopping; finished tracks are kept"); onInt(); }
        else if (m !== STOPPED) failed.push(`${t.title}: ${m}`);
      } finally {
        if (child) running.delete(child);
        perSite.set(t.site, (perSite.get(t.site) ?? 1) - 1);
        saveLinks(store);
      }
    }
  };
  await Promise.all(Array.from({ length: Math.min(players, tracks.length) }, (_, k) => worker(k)));
  process.removeListener("SIGINT", onInt);
  if (stopped && tracks.length) failed.push(`${tracks.length} track${tracks.length === 1 ? "" : "s"} not played (stopped)`);
}


/** `togeda taste …`: profiles (add, list, show, remove, check), decisions (decide, learn) and rank. */
async function taste(a: Args, asJson: boolean, agent: string): Promise<string> {
  const [sub, ...pos] = a.pos;
  const say = (w: string) => process.stderr.write(`${w}\n`);
  const out = (v: unknown, text: string) => (asJson ? JSON.stringify({ ok: true, command: `taste ${sub}`, result: v }) : text);
  if (!sub || sub === "list") {
    const list = profiles();
    return out(list, list.length ? list.map((p) => `${p.name}  ${p.songs} song${p.songs === 1 ? "" : "s"}  (made ${p.made.slice(0, 10)})`).join("\n") : "no taste profiles yet: togeda taste add <name> <files, folders or links>");
  }
  if (sub === "add") {
    const [name, ...inputs] = pos;
    if (!name || !inputs.length) throw new Error("taste add <name> <files | folders | links…>");
    const p = loadProfile(name) ?? { name, made: new Date().toISOString(), songs: [] };
    const files: string[] = [], links: string[] = [];
    for (const x of inputs) {
      if (LINK.test(x)) { links.push(x); continue; }
      const f = resolve(x.replace(/^~(?=\/|$)/, homedir()));
      if (!existsSync(f)) throw new Error(`no file or folder ${x}`);
      if (statSync(f).isDirectory()) files.push(...audioUnder([f], /\.(wav|wave|aif|aiff|flac|mp3|m4a)$/i, 5000).sort());
      else files.push(f);
    }
    const added: string[] = [], failed: string[] = [], how: string[] = [];
    const put = (s: (typeof p.songs)[number]) => { p.songs = [...p.songs.filter((x) => x.file !== s.file), s]; added.push(s.title); };
    let done = 0;
    // Several files at once (TOGEDA_TASTE_JOBS, default 6; togeda-render uses more than one core itself), kept in order.
    const jobs = Math.max(1, Number(process.env.TOGEDA_TASTE_JOBS ?? 6)), measured = new Map<string, Song | string>();
    let next = 0;
    await Promise.all(Array.from({ length: Math.min(jobs, files.length) }, async () => {
      while (next < files.length) {
        const f = files[next++];
        try {
          const mu = await musicOf(f, renderBin()), h = heardFile(basename(f).replace(/\.[^.]+$/, ""), mu);
          measured.set(f, mu.ear.bars.length < 8 ? `${basename(f)}: under 8 bars, not a song`
            : (() => { const harm = h.pitched ? harmonyOf(mu) : null; return { file: f, title: h.name, measures: measure(h, harm?.barsPerChord ?? null), added: new Date().toISOString(), via: "file" as const }; })());
        } catch (e) { measured.set(f, `${basename(f)}: ${(e as Error).message}`); }
        say(`taste add: ${++done} of ${files.length} files read`);
      }
    }));
    for (const f of files) { const r = measured.get(f); if (typeof r === "string") failed.push(r); else if (r) put(r); }
    // Links (Leo 2026-11-28, "remove ytdlp"): only ever played, by the hidden muted players, whole tracks at 1x; and
    // only on request ("need on request for yt, bandcamp soundcloud etc"): an agent takes a link only when the person
    // asked for it, and --on-request says they did.
    if (links.length && !a.flags["on-request"]) throw new Error(`links are played only when the person asks for them: add --on-request once they have (${links.length} link${links.length === 1 ? "" : "s"}; files and folders work without it)`);
    if (links.length) {
      const store = loadLinks(), cap = a.flags.limit ? num(a.flags.limit, "limit") : 50;
      await playQueue(links.map((url) => ({ url, why: "" })), store, { players: a.flags.players ? num(a.flags.players, "players") : 5, cap, max: a.flags.max ? num(a.flags.max, "max") : 1800, refresh: !!a.flags.refresh },
        say, (song) => { put({ file: song.url, title: song.title, measures: song.measures, added: new Date().toISOString(), via: "link" }); }, how, failed);
    }
    saveProfile(p);
    return out({ profile: name, added, links: how, failed, songs: p.songs.length }, [`${name}: ${added.length} added, ${p.songs.length} song${p.songs.length === 1 ? "" : "s"} in all (${tasteDir()}/${name}.json; measurements only, no audio)`,
      ...how.map((h) => `  ${h}`), ...failed.map((f) => `  not added: ${f}`)].join("\n"));
  }
  if (sub === "show") {
    const p = loadProfile(pos[0] ?? "");
    if (!p) throw new Error(`no taste profile "${pos[0] ?? ""}" (taste list)`);
    return asJson ? JSON.stringify({ ok: true, command: "taste show", result: p }) : showProfile(p);
  }
  if (sub === "remove") {
    const [name, ...which] = pos;
    if (!which.length) { if (!removeProfile(name ?? "")) throw new Error(`no taste profile "${name}"`); return out({ removed: name }, `${name} removed`); }
    const p = loadProfile(name);
    if (!p) throw new Error(`no taste profile "${name}"`);
    const before = p.songs.length;
    p.songs = p.songs.filter((s) => !which.some((w) => s.file === resolve(w) || s.file === w || s.title === w));
    saveProfile(p);
    return out({ profile: name, removed: before - p.songs.length }, `${before - p.songs.length} removed from ${name}, ${p.songs.length} left`);
  }
  if (sub === "check") {
    const [target, name] = pos;
    if (!target || !name) throw new Error("taste check <project | file> <profile>");
    return out(...(await tasteCheck(target, name)));
  }
  if (sub === "decide") return tasteDecide(pos, asJson, agent);
  if (sub === "learn") {
    const got = await learnDecisions(pos, say);
    const rows = decisions();
    return out({ measuredNow: got, decisions: rows.length, enough: rows.length >= ENOUGH, words: learnedText(rows) }, [...(got ? [`${got} new decision${got === 1 ? "" : "s"} measured`] : []), ...learnedText(rows)].join("\n"));
  }
  if (sub === "rank") return tasteRank(pos, a, asJson);
  throw new Error("taste add <name> <files|folders|links…> | list | show <name> | remove <name> [<song>…] | check <project|file> <name> | decide <project> keep|revert [<edit>] | learn [<project>…] | rank <project> <comment id | #clip --a … --b … | other projects…>");
}

/** taste check, and compare --taste: the project's measures against a profile. */
async function tasteCheck(target: string, name: string): Promise<[unknown, string]> {
  const p = loadProfile(name);
  if (!p) throw new Error(`no taste profile "${name}" (taste list; taste add ${name} <files>)`);
  if (!p.songs.length) throw new Error(`${name} has no songs yet`);
  const { heard, barsPerChord } = await hearAny(target);
  const ms = measure(heard, barsPerChord), tr = transitions(heard), mono = monotony(heard);
  const r = check(ms, p, { project: heard.project, transitionsOf: tr, monotonyOf: mono, drumTrack: heard.drumTrack });
  return [r, [`${heard.name} against ${p.name} (${p.songs.length} song${p.songs.length === 1 ? "" : "s"}):`, ...(r.note ? [`  (${r.note})`] : []), ...r.outside.map((l) => `  ${l}`),
    ...(r.suggested.length ? ["", "to try (not run):", ...r.suggested.map((l) => `  ${l}`)] : [])].join("\n")];
}

/** Decisions kept in a project (the window's Keep, Revert and Keep Take; `taste decide`), agentEdits.ts. */
type Kept = AgentDecision;
async function tasteDecide(pos: string[], asJson: boolean, agent: string): Promise<string> {
  const [path, kind, ref] = pos;
  if (!path || (kind !== "keep" && kind !== "revert")) throw new Error("taste decide <project> keep|revert [<edit id> | last]");
  const o = await openKept(path);
  const done = new Set(decisionsOf(o.doc).map((d) => d.edit));
  const edits = agentEdits(o.doc);
  const e = !ref || ref === "last" ? edits.find((x) => !done.has(x.id)) : edits.find((x) => x.id === ref);
  if (!e) throw new Error(ref && ref !== "last" ? `no agent edit ${ref} (togeda history)` : "no agent edit left to decide on");
  let said = "";
  if (kind === "revert") { const r = revertEdit(o.doc, e); said = ` (${r.put} put back${r.kept ? `, ${r.kept} newer kept` : ""})`; }
  noteDecision(o.doc, { kind, edit: e.id, by: e.by, what: e.what, at: Date.now() });
  o.doc.commit();
  await saveKept(o);
  void agent;
  return asJson ? JSON.stringify({ ok: true, command: "taste decide", result: { kind, edit: e.id, by: e.by, what: e.what } }) : `${kind === "keep" ? "kept" : "reverted"} ${e.by}: ${e.what}${said}`;
}

/** A state of the project in the learned features over bars a..z (dry bounce, the ear on its bars). */
async function featuresAt(o: Open, a: number, z: number, notes: number) {
  // Nothing in the project yet (before an agent's first edit): silence.
  if (songEnd(o) <= 0) return regionFeatures({ bars: [], novelty: [], prev: [], still: [], copies: [] }, a, z, -70, notes, []);
  const h = await hearProject(o, false);
  return regionFeatures(h.ear, a, z, h.lufs ?? -70, notes, transitions(h));
}
const sub = (x: Record<Feature, number>, y: Record<Feature, number>) => Object.fromEntries(FEATURES.map((k) => [k, Math.round((x[k] - y[k]) * 1000) / 1000])) as Record<Feature, number>;
const forkOpen = (o: Open, doc: LoroDoc): Open => ({ ...o, doc, model: new Model(doc as never, "agent") });
/** How many notes differ between two states, over all MIDI clips. */
function notesChanged(x: Model, y: Model): number {
  const set = (m: Model) => new Set(m.clips().flatMap((c) => (c.notes ?? []).map((n) => `${c.id}:${n.p}:${n.t}:${n.d}:${n.v}`)));
  const a = set(x), b = set(y);
  let d = 0;
  for (const k of a) if (!b.has(k)) d++;
  for (const k of b) if (!a.has(k)) d++;
  return d;
}

/**
 * taste learn: every decision kept in the projects (the window's folder, or those named) not measured yet is
 * measured: the edit's bars before and after, bounced dry and
 * heard, and logged in ~/.togeda/taste/decisions.jsonl with the feature change. Returns how many were new.
 */
async function learnDecisions(paths: string[], say: (w: string) => void): Promise<number> {
  const dirs = paths.length ? paths : (() => { const root = join(homedir(), "Music", "Togeda"); try { return readdirSync(root).map((n) => join(root, n)).filter((d) => statSync(d).isDirectory()); } catch { return []; } })();
  const seen = new Set(decisions(true).map((d) => d.key));
  let n = 0;
  for (const d of dirs) {
    let o: Open;
    try { o = await openKept(d); } catch { continue; }
    const list = decisionsOf(o.doc);
    if (!list.length) continue;
    const map = o.model.tempoMap(), barOf = (t: number) => Math.floor(map.barAt(t) + 1e-9) + 1;
    for (const k of list) {
      const key = `${o.project}|${k.kind}|${k.edit ?? k.reply}`;
      if (seen.has(key)) continue;
      try {
        // Keep Take (A/B/C takes on replies, removed 2026-11-29): older ones are skipped.
        if (k.kind === "take") continue;
        const e = agentEdits(o.doc).find((x) => x.id === k.edit);
        if (!e) continue;
        const first = [...e.changes].sort((x, y) => x.counter - y.counter)[0], last = [...e.changes].sort((x, y) => y.counter - x.counter)[0];
        const before = forkOpen(o, o.doc.forkAt(first.deps)), after = forkOpen(o, o.doc.forkAt([{ peer: last.peer, counter: last.counter + last.length - 1 }]));
        const places = editPlaces(o.doc, o.model, e);
        const za = places.length ? barOf(Math.min(...places.map((x) => x.s))) : 1, zz = places.length ? barOf(Math.max(...places.map((x) => x.e)) - 1) : 8;
        say(`taste learn: ${basename(d)}: ${k.kind} ${e.by}: ${e.what} (bars ${za}-${zz})`);
        const x = sub(await featuresAt(after, Math.max(1, za - 1), zz + 1, notesChanged(before.model, after.model)), await featuresAt(before, Math.max(1, za - 1), zz + 1, 0));
        logDecision({ key, project: o.project, kind: k.kind, at: k.at, by: e.by, what: e.what, x, y: k.kind === "keep" ? 1 : 0 }), n++;
      } catch (e) { say(`taste learn: ${basename(d)}: ${(e as Error).message}`); }
      seen.add(key);
    }
  }
  return n;
}
/**
 * taste rank: agent ideas ranked by what the person kept and reverted before (taste learn's fit), before they
 * hear them: versions of some bars not written yet (#clip --a … --b …), or other versions of the project
 * (.togeda files). Below 10 decisions they stay in the order given, with what each changes.
 */
async function tasteRank(pos: string[], a: Args, asJson: boolean): Promise<string> {
  const [path, ...refs] = pos;
  if (!path || (!refs.length && a.flags.a === undefined)) throw new Error("taste rank <project> <#clip> --a <notes> --b <notes> … | <other .togeda…>");
  const o = await openKept(path);
  const map = o.model.tempoMap(), barOf = (t: number) => Math.floor(map.barAt(t) + 1e-9) + 1;
  const rows = decisions();
  type Cand = { label: string; open: Open; a: number; z: number };
  const cands: Cand[] = [];
  let region: [number, number] = [1, 8];
  const fromTakes = (tk: Takes, base: LoroDoc) => {
    const c = o.model.clipById(tk.clip);
    region = c ? [barOf(o.model.midiTickOnTimeline(c, tk.s)), barOf(o.model.midiTickOnTimeline(c, tk.e) - 1)] : region;
    tk.list.forEach((t, i) => { const f = base.fork(); new Model(f as never, "agent").keepTake(tk, i); f.commit(); cands.push({ label: t.label, open: forkOpen(o, f), a: region[0], z: region[1] }); });
  };
  if (refs[0]?.startsWith("#")) {
    const c = clip(o, refs[0].slice(1));
    const list: NoteIn[][] = [];
    for (const k of "abcdef") { if (a.flags[k] === undefined) break; list.push(notesArg(a, k)); }
    const tk = takesFromNotes(o, c.id, list);
    fromTakes(tk, o.doc);
  } else {
    const end = songEnd(o);
    region = [1, barLines(o, end).length - 1];
    for (const r of refs) cands.push({ label: basename(r), open: await open(r), a: region[0], z: region[1] });
  }
  const now = await featuresAt(o, Math.max(1, region[0] - 1), region[1] + 1, 0);
  const scored = [];
  for (const c of cands) {
    const x = sub(await featuresAt(c.open, Math.max(1, c.a - 1), c.z + 1, notesChanged(o.model, c.open.model)), now);
    scored.push({ label: c.label, score: score(rows, x), change: deltaText(x), x });
  }
  const ranked = rows.length >= ENOUGH ? [...scored].sort((x, y) => (y.score ?? 0) - (x.score ?? 0)) : scored;
  const head = rows.length >= ENOUGH ? `ranked by ${rows.length} decisions (taste learn): most likely kept first` : `${rows.length} decision${rows.length === 1 ? "" : "s"} learned: too few to rank (${ENOUGH} first); in the order given, with what each changes`;
  return asJson ? JSON.stringify({ ok: true, command: "taste rank", result: { decisions: rows.length, ranked: rows.length >= ENOUGH, list: ranked } })
    : [head, ...ranked.map((c, i) => `${i + 1}. ${c.label}${c.score !== null ? `  ${c.score > 0 ? "+" : ""}${c.score}` : ""}  ${c.change}`)].join("\n");
}
/** Versions of some bars of a MIDI clip (model.ts Takes), for taste rank before an agent writes one. */
function takesFromNotes(o: Open, clipId: string, list: NoteIn[][]): Takes {
  const m = o.model, c = m.clipById(clipId);
  if (!c?.notes) throw new Error("rank: takes go on a MIDI clip");
  if (list.length < 2) throw new Error("rank: 2 takes or more (--a, --b …)");
  const o0 = c.span.o / m.midiFramesPerTick(), bar = m.ticksPerBar();
  const takes = list.map((ns, i) => ({ label: String.fromCharCode(65 + i), notes: ns.map((n) => [pitchOf(n.pitch) ?? 60, Math.round(o0 + n.at * PPQ), Math.max(1, Math.round(n.length * PPQ)), Math.max(1, Math.min(127, Math.round(n.velocity ?? 100)))] as [number, number, number, number]) }));
  const all = takes.flatMap((x) => x.notes);
  return { clip: clipId, s: Math.floor((Math.min(...all.map((n) => n[1])) - o0) / bar) * bar + o0, e: Math.ceil((Math.max(...all.map((n) => n[1] + n[2])) - o0) / bar) * bar + o0, list: takes };
}

/**
 * Gain staging (idea 3): each track's fader set so the track plays at
 * `target` LUFS in the mix (As Heard), a starting balance. Tracks with volume
 * automation, silent ones and Main are left alone. One run, one Revert.
 */
async function level(o: Open, b: { target: number; only?: string[] }) {
  const a = await analyze(o, {});
  const m = o.model, out: string[] = [];
  for (const t of a.tracks) {
    const tr = [...m.tracks(), ...m.returns()].find((x) => x.name === t.name);
    if (!tr || (b.only && !b.only.some((n) => n.toLowerCase() === tr.name.toLowerCase()))) continue;
    if (t.lufs === null) { out.push(`${tr.name}: silent, left`); continue; }
    if (m.autoLane(tr.id, "vol")?.pts.length) { out.push(`${tr.name}: has volume automation, left`); continue; }
    const next = Math.max(-60, Math.min(6, r1(tr.volumeDb + (b.target - t.lufs))));
    if (Math.abs(next - tr.volumeDb) < 0.1) { out.push(`${tr.name}: ${tr.volumeDb} dB (already there)`); continue; }
    m.setTrack(tr.id, { volumeDb: next });
    out.push(`${tr.name}: ${tr.volumeDb} → ${next} dB (was ${t.lufs} LUFS)`);
  }
  return out.join("\n");
}

// ---------- Plug-ins printed directly (rec 7: no app) ----------

const PREROLL = 2 * RATE; // as the page's prints.ts: reverbs and compressors already going

/** The headless plug-in host (bridge daw-bridge-headless), built beside togeda-render. */
const hostBin = (): string | null => process.env.TOGEDA_PLUGIN_HOST ?? builtTool("daw-bridge-headless") ?? null;
const NO_HOST = "no plug-in host: cmake --build build-bridge --target daw-bridge-headless (docs/dev/agents.md)";
/** A slot's saved settings: inline, or stored in the file by hash. */
/** A slot's settings as the project keeps them (a drum kit's with its togeda-audio: sounds). */
const storedState = (o: Open, s: FxSlot) => s.state ?? (s.stateHash ? o.parts.plugins.get(s.stateHash) ?? null : null);
/** The settings a plug-in gets on this computer. */
const slotState = (o: Open, s: FxSlot) => {
  const st = storedState(o, s);
  if (!st || !isKit(s)) return st;
  // A drum kit's sounds from this project folder's Audio Files (as the app does with its own folder: Bridge::localKit).
  const files = audioFiles(o), r = localKit(st, (h) => files.get(h) ?? null);
  if (r.missing.length) throw new Error(`${s.name}: ${r.missing.length} of its sounds aren't in ${join(o.dir, "Audio Files")}`);
  return r.state;
};

/**
 * The headless plug-in host (daw-bridge-headless), started and paired: this
 * Mac's plug-in scan (the app's caches copied in, so it doesn't scan again).
 * `close` ends it.
 */
/** Hosts of this process that have the Spectrasonics turn (hostQueue.ts): the turn goes back when the last closes. */
let turnHosts = 0;
/**
 * `turn`: the host will load a Spectrasonics plug-in, so it waits for its turn first (one Omnisphere host on this
 * computer at a time, hostQueue.ts). A host opened without it takes the turn later with `claim()` (a warm host whose
 * next print has Omnisphere).
 */
async function openHost(dbg: (w: string) => void = () => {}, opts: { turn?: boolean } = {}) {
  const bin = hostBin();
  if (!bin) throw new Error(NO_HOST);
  let turned = false;
  const claim = async (wait = true) => {
    if (turned) return true;
    if (!(await takeTurn({ wait }))) return false;
    turned = true; turnHosts++;
    return true;
  };
  const unclaim = () => { if (turned) { turned = false; if (--turnHosts <= 0) { turnHosts = 0; releaseTurn(); } } };
  // Under serve the warm host may have Omnisphere loaded: a second host with it would clash, so the warm one goes.
  if (opts.turn && serving && warmHost?.turned()) { const h = warmHost; warmHost = null; keptChains.clear(); await h.close(true); }
  if (opts.turn) await claim();
  const data = join(KEEP, "plugin-host");
  mkdirSync(data, { recursive: true });
  // The app's scan only when it is newer than the host's own: copying an older one over it every run made the
  // host open again every plug-in updated since, and iLok asked for a licence each time (Leo 2026-11-28).
  for (const f of ["vst3-cache.json", "clap-cache.json"]) {
    const src = join(appData(), f), to = join(data, f);
    if (existsSync(src) && (!existsSync(to) || statSync(src).mtimeMs > statSync(to).mtimeMs)) copyFileSync(src, to);
  }
  // Each host start pairs again and the host keeps every pairing: only the newest 8 of ours stay (Fable's audit:
  // 2,832 entries, 586 KB read at every start).
  try {
    const file = join(data, "pairings.json"), list = JSON.parse(readFileSync(file, "utf8")) as { origin?: string; created?: number }[];
    const ours = list.filter((x) => x.origin === "http://togeda-agent").sort((x, y) => (y.created ?? 0) - (x.created ?? 0));
    if (Array.isArray(list) && ours.length > 8) {
      const drop = new Set(ours.slice(8));
      writeFileSync(file, JSON.stringify(list.filter((x) => !drop.has(x))));
    }
  } catch { /* none yet */ }
  // A port nobody has (the system picks it), so two hosts one after the other never meet on one.
  const port = await new Promise<number>((ok, no) => { const sv = createServer(); sv.on("error", no); sv.listen(0, "127.0.0.1", () => { const p = (sv.address() as { port: number }).port; sv.close(() => ok(p)); }); });
  const code = "735193", origin = "http://togeda-agent";
  // Offline: no real-time priority, low priority instead (Leo 2026-11-28), so an agent's print never takes the
  // real-time cores from what's playing on this computer (TOGEDA_PRINT_RT=1 gives it back, for timing tests).
  const host = spawn(bin, [], { env: { ...process.env, DAW_BRIDGE_RT: process.env.TOGEDA_PRINT_RT === "1" ? "1" : "background", DAW_BRIDGE_DATA: data, DAW_BRIDGE_PORT: String(port), DAW_BRIDGE_CODE: code, DAW_BRIDGE_ORIGINS: origin,
    DAW_BRIDGE_FORMATS: process.env.TOGEDA_PLUGIN_FORMATS ?? (process.platform === "darwin" ? "au,vst3,clap,test" : "vst3,clap,test") }, stdio: ["ignore", "pipe", "pipe"] });
  liveHosts.add(host);
  host.once("exit", () => liveHosts.delete(host));
  let log = "";
  // Ready the moment it says so (speed option 7: polling every 50 ms waited ~50 ms a bounce for a host up in 7).
  let ready: () => void = () => {};
  const up = new Promise<void>((r) => { ready = r; });
  const hear = (d: Buffer) => { log += d; if (process.env.TOGEDA_HOST_LOG) process.stderr.write(`[host] ${d}`); if (log.includes("listening")) ready(); };
  host.stdout.on("data", hear);
  host.stderr.on("data", hear);
  host.once("exit", () => ready());
  try {
    await Promise.race([up, new Promise((r) => setTimeout(r, 10_000))]);
    if (!log.includes("listening")) throw new Error(`the plug-in host didn't start: ${log.slice(-300)}`);
    dbg("host listening");
    // Plain WebSocket on loopback, no TLS, and a zero mask (speed option 6): the audio is all local.
    const hostInfo = { port, data, origin, code };
    const ws = await pairedHost(bridgeConnect, hostInfo);
    dbg("paired");
    // Closing ends the host. It takes about 300 ms to go (its accept loop looks every 300 ms), and nothing here
    // needs that: the next host gets a port of its own and the host ends its plug-in helpers itself (#312). So a
    // command doesn't wait (Fable's audit: 130-180 ms a printed bounce), and the process keeps running only until
    // the host has gone (its exit is still heard). `wait` waits, for `serve` ending.
    // The turn goes back once the host has gone (its plug-ins with it), or at once when not waiting for it.
    const close = (wait = false) => new Promise<void>((done) => {
      try { ws.close(); } catch { /* gone */ }
      if (host.exitCode !== null) { unclaim(); return done(); }
      host.once("exit", unclaim);
      host.kill();
      // A host with Omnisphere is waited for (the next one mustn't meet it); others aren't.
      if (!wait && !turned) return done();
      host.once("exit", () => done());
      setTimeout(done, 3000);
    });
    return { ws, close, claim, turned: () => turned, pid: host.pid ?? 0 };
  } catch (e) {
    host.kill();
    unclaim();
    throw e;
  }
}

/**
 * Plug-ins the project has no parameter names for (added here, never loaded
 * by the app): loaded once in the headless plug-in host, their settings and
 * parameters saved into the project as the app saves them, so `fx show`,
 * `auto` and the app's lane names have them. Quietly nothing without a host.
 */
async function learnParams(o: Open, t: Track, keys?: string[], read?: Map<string, { id: string; text: string; v: number }[]>): Promise<number> {
  const want = t.fx.filter((s) => (keys ? keys.includes(s.key) : !s.info?.length) && !s.plugin.startsWith("Hardware:"));
  if (!want.length || !hostBin()) return 0;
  const { ws, close } = await openHost(undefined, { turn: want.some(takesTurns) });
  let n = 0;
  try {
    const id = `learn:${t.id}`;
    ws.send({ t: "chain", track: id, trackName: `${t.name} (parameters)`, project: o.project, projectName: o.name, rate: 48000,
      slots: want.map((s) => ({ key: s.key, plugin: s.plugin, bypass: true, by: s.by, params: s.params, state: slotState(o, s) })) });
    let chain;
    for (;;) {
      chain = await ws.next((x: { t: string; track?: string }) => (x.t === "chain" && x.track === id) || x.t === "error", false, 120_000);
      if (chain.t === "error" || chain.slots?.every((x: { status: string }) => x.status !== "loading")) break;
    }
    for (const s of want) {
      if (chain.slots?.find((x: { key: string }) => x.key === s.key)?.status !== "ok") continue;
      ws.send({ t: "state", track: id, key: s.key });
      const st = await ws.next((x: { t: string; key?: string; track?: string }) => x.t === "state" && x.track === id && x.key === s.key, false, 30_000);
      // `read`: only what the plug-in shows now, nothing saved (fx show).
      if (st.params?.length) { if (read) read.set(s.key, st.params); else o.model.setFxState(t.id, s.key, s.plugin, st.data, st.params); n++; }
    }
    ws.send({ t: "unchain", track: id });
  } finally {
    await close();
  }
  return n;
}

/** A number and its unit from a plug-in's text or a value typed in its units ("-16 dB", "4:1", "1.2 kHz", "30ms"). */
function unitValue(text: string): { n: number; unit: string } | null {
  const t = text.trim().replace(/,/g, ".");
  if (/^-?\s*inf/i.test(t) || /^-\s*∞/.test(t)) return { n: -Infinity, unit: t.replace(/^-?\s*(inf(inity)?|∞)\s*/i, "").toLowerCase() };
  // An exponent too: AUs show 23500 Hz as "2.35e+04 Hz" (8000Hz on AUNBandEQ landed on 10 Hz).
  const m = /(-?\d+(?:\.\d+)?(?:e[+-]?\d+)?)\s*(k(?=hz)|k(?![a-z]))?\s*(:\s*1|[a-z%°]+)?/i.exec(t);
  if (!m) return null;
  let n = Number(m[1]), unit = (m[3] ?? "").toLowerCase().replace(/\s/g, "");
  if (m[2]) n *= 1000;
  if (unit === "s" || unit === "sec" || unit === "secs") { n *= 1000; unit = "ms"; }
  if (unit === "khz") { n *= 1000; unit = "hz"; }
  return { n, unit };
}

/** A value typed in the plug-in's own units (has a unit, a ratio or a word), not a plain 0-1 number. */
const inUnits = (v: string) => !/^-?\d*\.?\d+$/.test(v.trim());

/**
 * A parameter set through the headless plug-in host, so its own text comes back (Leo 2026-11-28, from mastering
 * a score: "Threshold 0.6 dB" said nothing about the 0-1 value set). A plain number is the 0-1 value; a value in
 * the plug-in's units ("-16dB", "4:1", "30 ms", "on") is found on the plug-in's own scale: 21 points across,
 * then halving between the two around it, kept as the closest the plug-in shows. The settings and texts are
 * saved into the project, as the app saves them.
 */
async function setParamShown(o: Open, t: Track, s: FxSlot, want: string, value: string): Promise<{ id: string; name: string; v: number; text: string; asked?: string } | null> {
  if (!hostBin() || s.plugin.startsWith("Hardware:")) return null;
  const { ws, close } = await openHost(undefined, { turn: takesTurns(s) });
  try {
    const id = `param:${t.id}`;
    ws.send({ t: "chain", track: id, trackName: `${t.name} (parameters)`, project: o.project, projectName: o.name, rate: 48000,
      slots: [{ key: s.key, plugin: s.plugin, bypass: true, by: s.by, params: s.params, state: slotState(o, s) }] });
    for (;;) {
      const c = await ws.next((x: { t: string; track?: string }) => (x.t === "chain" && x.track === id) || x.t === "error", false, 120_000);
      if (c.t === "error") throw new Error(`${s.name} didn't load in the plug-in host`);
      const st = c.slots?.find((x: { key: string }) => x.key === s.key)?.status;
      if (st === "ok") break;
      if (st !== "loading") throw new Error(`${s.name} didn't load in the plug-in host (${st})`);
    }
    ws.send({ t: "params", track: id, key: s.key });
    const { list } = await ws.next((x: { t: string; track?: string }) => x.t === "params" && x.track === id, false, 30_000) as { list: { i: number; id: string; name: string; unit: string; v: number; text: string; steps: number }[] };
    const w = want.toLowerCase();
    const par = list.find((x) => x.id === want) ?? list.find((x) => x.name.toLowerCase() === w) ?? list.find((x) => String(x.i) === want) ?? list.find((x) => x.name.toLowerCase().includes(w));
    if (!par) throw new Error(`${s.name} has no parameter "${want}": togeda fx <project> ${t.name} show <n> lists them`);
    const set = async (v: number) => {
      ws.send({ t: "set", track: id, key: s.key, id: par.id, v });
      const r = await ws.next((x: { t: string; track?: string; id?: string }) => x.t === "param" && x.track === id && x.id === par.id, false, 10_000) as { v: number; text: string };
      return { v: r.v, text: r.text };
    };
    let best: { v: number; text: string };
    if (!inUnits(value)) best = await set(Math.max(0, Math.min(1, num(value, "value (0-1)"))));
    else {
      const goal = unitValue(value), word = value.trim().toLowerCase();
      const tried: { v: number; text: string; n: number | null }[] = [];
      const at = async (v: number) => { const r = await set(v); const u = unitValue(r.text); tried.push({ ...r, n: u ? u.n : null }); return tried[tried.length - 1]; };
      for (let i = 0; i <= 20; i++) await at(i / 20);
      // A word ("on", "Opto", "Hard"): the first point whose text is it.
      const named = tried.find((x) => x.text.trim().toLowerCase() === word) ?? tried.find((x) => x.text.toLowerCase().includes(word));
      if (!goal || (named && !/\d/.test(word))) {
        if (!named) throw new Error(`${par.name} never shows "${value}" (it goes ${tried[0].text} to ${tried[tried.length - 1].text})`);
        best = await set(named.v);
      } else {
        const g = goal.n, dist = (x: { n: number | null }) => (x.n === null ? Infinity : x.n === g ? 0 : Math.abs(x.n - g));
        const num0 = tried.filter((x) => x.n !== null && Number.isFinite(x.n));
        if (!num0.length) throw new Error(`${par.name} shows no numbers (${tried[0].text}): give a 0-1 value`);
        // Two neighbours either side of the value: halve between them.
        let lo: number | null = null;
        for (let i = 0; i + 1 < tried.length; i++) {
          const a = tried[i].n, b = tried[i + 1].n;
          if (a !== null && b !== null && (a - g) * (b - g) <= 0 && a !== b) { lo = i; break; }
        }
        if (lo !== null) {
          let a = tried[lo], b = tried[lo + 1];
          for (let k = 0; k < 16; k++) {
            const mid = await at((a.v + b.v) / 2);
            if (mid.n === null) break;
            if ((a.n! - g) * (mid.n - g) <= 0) b = mid; else a = mid;
            if (Math.abs(b.v - a.v) < 1e-5) break;
          }
        }
        const pick = tried.reduce((x, y) => (dist(y) < dist(x) ? y : x));
        best = { ...(await set(pick.v)) };
        if (lo === null) (best as { asked?: string }).asked = `${value} is past its range (${num0[0].text} to ${num0[num0.length - 1].text})`;
        else if (dist(pick) > Math.max(0.05, Math.abs(g) * 0.01)) (best as { asked?: string }).asked = `${value} isn't one of its steps`;
      }
    }
    // The plug-in's settings and every parameter's text now, into the project.
    ws.send({ t: "state", track: id, key: s.key });
    const st = await ws.next((x: { t: string; key?: string; track?: string }) => x.t === "state" && x.track === id && x.key === s.key, false, 30_000);
    o.model.setFxParam(t.id, s.key, par.id, best.v);
    if (st.params?.length) o.model.setFxState(t.id, s.key, s.plugin, st.data, st.params);
    ws.send({ t: "unchain", track: id });
    return { id: par.id, name: par.name, v: best.v, text: best.text, asked: (best as { asked?: string }).asked };
  } finally {
    await close();
  }
}

/**
 * Every chain that plays, printed through the headless plug-in host in the
 * order the audio flows, as the page's Export prints them (prints.ts): each
 * chain's input from togeda-render (with the prints made before it), out
 * through the plug-ins, kept as a print. Returns the folder of prints and
 * the frame they start at, for togeda-render's export.
 */
// Every plug-in host this process started and that hasn't gone: none outlives the process (a serve ending in the
// middle of a warm-up used to leave its print's host behind).
const liveHosts = new Set<ReturnType<typeof spawn>>();
process.once("exit", () => { for (const h of liveHosts) { try { h.kill(); } catch { /* gone */ } } });
/** A warm-up (serve) that found the Omnisphere host taken by someone else: it stops, nothing printed. */
class HostTaken extends Error {}
// One print at a time in this process: under serve a warm-up prints beside the commands, and a bounce that comes
// meanwhile waits for it (then finds its chains loaded and printed).
let printing: Promise<unknown> = Promise.resolve();
function printPlugins(o: Open, from: number, to: number, main: boolean, opts: { warmUp?: boolean } = {}): Promise<{ dir: string; at: number; host: number; scratch: string }> {
  const go = printing.then(() => printPluginsNow(o, from, to, main, opts));
  printing = go.catch(() => {});
  return go;
}
async function printPluginsNow(o: Open, from: number, to: number, main: boolean, opts: { warmUp?: boolean }): Promise<{ dir: string; at: number; host: number; scratch: string }> {
  if (!hostBin()) throw new Error(NO_HOST);
  const t0 = Date.now();
  const dbg = (w: string) => { if (process.env.TOGEDA_DEBUG) process.stderr.write(`[print ${Date.now() - t0} ms] ${w}\n`); };
  const m = o.model, render = renderBin(), tmp = prepRender(o);
  const all = [...m.tracks(), ...m.returns()];
  const mainT = m.masterTrack();
  const plays = (t: Track) => t.fx.some((s) => !fxOff(t, s));
  const at = Math.max(0, from - PREROLL), frames = Math.round(to - at);
  const dir = join(tmp, "prints");
  mkdirSync(dir, { recursive: true });
  const { order, levels } = JSON.parse(execFileSync(render, [join(tmp, "song.esn1"), join(tmp, "sources.tsv"), "0", "-", "--order"], { encoding: "utf8" }).trim()) as { order: number[]; levels?: number[] };
  const jobs: [number, Track][] = order.filter((i) => all[i] && plays(all[i])).map((i) => [i, all[i]]);
  if (main && mainT && plays(mainT)) jobs.push([-1, mainT]);

  // The plug-in host only when a chain isn't in the print cache; under `serve` it stays up between bounces
  // (headless speed rec 2), its plug-in list and pairing kept.
  let opened: Awaited<ReturnType<typeof openHost>> | null = null;
  // `turn`: these chains have a Spectrasonics plug-in, so the host takes its turn first (hostQueue.ts); a warm-up
  // doesn't wait for it.
  const hostWs = async (turn: boolean) => {
    if (!opened) { dbg(serving ? (warmHost ? "warm host" : "starting the warm host") : "starting the host"); opened = serving ? (warmHost ??= await openHost(dbg)) : await openHost(dbg); }
    if (turn && !(await opened.claim(!opts.warmUp))) throw new HostTaken("the Omnisphere host is taken");
    return opened.ws;
  };
  // The print cache (rec 3): a chain's print kept by its input's samples and everything about the chain (plug-ins,
  // their settings and state, automation, bypass, the time it starts and its tempo), so after an edit only the
  // chains whose input or plug-ins changed print again. TOGEDA_FRESH_PRINTS=1 prints every chain.
  const cache = join(o.dir, "Bounced Files", ".render", "print-cache");
  const fresh = !!process.env.TOGEDA_FRESH_PRINTS;
  // A chain's MIDI events (an instrument's notes, ev<i>.bin) are part of what it plays: in the key too.
  const keyOf = (j: { slots: unknown; frames: number; at: number; bpm: number; sigNum: number; sigDen: number; input: string; events?: string }) => {
    const h = createHash("sha256").update(JSON.stringify([j.slots, j.frames, j.at, j.bpm, j.sigNum, j.sigDen])).update(readFileSync(j.input));
    if (j.events && existsSync(j.events)) h.update("events").update(readFileSync(j.events));
    return h.digest("hex");
  };
  let hits = 0;
  const run = randomUUID().slice(0, 8);
  try {
    const bpm = m.bpmAt(m.framesToTicks(at)), [sigNum, sigDen] = m.sigAt(m.framesToTicks(at));
    const jobOf = (n: number, index: number, t: Track) => {
      const auto = fxAutomation(m, t.id);
      // The chain as the page sends it for a render (bridge render chains: every block processed).
      const slots = t.fx.map((sl) => ({ key: sl.key, plugin: sl.plugin, bypass: fxOff(t, sl), by: sl.by, params: sl.params, auto: auto[sl.key] ?? {}, state: slotState(o, sl) }));
      // Under `serve` the chain stays loaded for the next bounce (headless speed rec 4): one id per track, and each
      // plug-in's key carries its settings and values, so an unchanged plug-in is the same one, still loaded, and a
      // changed one loads afresh (the host keeps a slot whose key and plug-in match). Otherwise each bounce's own
      // ids: on a warm host's connection a reply for an earlier bounce's chain never matches.
      if (serving && keepBudget() > 0) {
        const id = `render:keep:${o.project}:${t.id}`;
        const was = keptChains.get(id);
        keptChains.set(id, { used: Date.now(), epoch: (was?.epoch ?? 0) + 1 });
        for (const sl of slots) sl.key = `${sl.key}.${createHash("sha1").update(JSON.stringify([sl.plugin, sl.state, sl.params])).digest("hex").slice(0, 10)}`;
        return { id, keep: true, epoch: keptChains.get(id)!.epoch, name: t.name, trackName: `${t.name} (render)`, project: o.project, projectName: o.name, slots,
          input: join(dir, index < 0 ? "input.f32" : `in${index}.f32`), output: join(dir, index < 0 ? "main.f32" : `t${index}.f32`),
          ...(index >= 0 ? { events: join(dir, `ev${index}.bin`) } : {}), frames, at, bpm, sigNum, sigDen };
      }
      return { id: `render:${run}:${n}:${t.id}`, name: t.name, trackName: `${t.name} (render)`, project: o.project, projectName: o.name, slots,
        input: join(dir, index < 0 ? "input.f32" : `in${index}.f32`), output: join(dir, index < 0 ? "main.f32" : `t${index}.f32`),
        ...(index >= 0 ? { events: join(dir, `ev${index}.bin`) } : {}), frames, at, bpm, sigNum, sigDen };
    };
    // Speed rec 2 (2026-11-28): chains that don't feed each other (one level of the routing) print side by side,
    // up to 8 at a time and 192 plug-ins in all; their inputs come from one togeda-render call a level
    // (--print-inputs). 132 plug-ins on 32 tracks: 15 s → about 1 s with rec 1.
    const levelOf = (index: number) => (index < 0 ? Infinity : levels?.[index] ?? 0);
    let n = 0;
    for (const lv of [...new Set(jobs.map(([i]) => levelOf(i)))].sort((x, y) => x - y)) {
      const group = jobs.filter(([i]) => levelOf(i) === lv);
      const base = [join(tmp, "song.esn1"), join(tmp, "sources.tsv"), String(frames), "-", "--from", String(at), "--prints", dir, "--prints-at", String(at)];
      if (group[0][0] < 0) execFileSync(render, [...base, "--print-input", "-1", join(dir, "input.f32")]);
      else execFileSync(render, [...base, "--print-inputs", group.map(([i]) => i).join(","), dir]);
      // Side by side on this connection, within the budget: a chain waits while the ones printing hold too
      // many plug-ins (the host takes 256 a connection). Workers with a connection each were tried (option 6):
      // slower here, 7.2 → 9.7 s on 32 chains, so not used.
      const list = group.map(([index, t]) => jobOf(n++, index, t));
      const turnOf = new Map(list.map((j, k) => [j, group[k][1].fx.some((sl) => !fxOff(group[k][1], sl) && takesTurns(sl))] as const));
      const keys = new Map(list.map((j) => [j, fresh ? null : keyOf(j)] as const));
      const queue = list.filter((j) => {
        const k = keys.get(j), hit = k && join(cache, `${k}.f32`);
        if (!hit || !existsSync(hit)) return true;
        copyFileSync(hit, j.output);
        hits++;
        return false;
      });
      const ws = queue.length ? await hostWs(queue.some((j) => turnOf.get(j))) : null;
      const MAX_CHAINS = 8, MAX_PLUGINS = 192;
      await new Promise<void>((done, fail) => {
        let running = 0, busy = 0, failed = false;
        const pump = () => {
          if (failed) return;
          if (!queue.length && !running) return done();
          while (queue.length && running < MAX_CHAINS && (running === 0 || busy + queue[0].slots.length <= MAX_PLUGINS)) {
            const j = queue.shift()!, size = Math.max(1, j.slots.length);
            running++; busy += size;
            printChain(ws, j).then(() => {
              const k = keys.get(j);
              if (k) { try { mkdirSync(cache, { recursive: true }); copyFileSync(j.output, join(cache, `${k}.f32`)); } catch { /* not kept */ } }
              running--; busy -= size; pump();
            }, (e) => { if (j.keep) { keptChains.delete(j.id); try { ws.send({ t: "unchain", track: j.id }); } catch { /* gone */ } } failed = true; fail(e); });
          }
        };
        pump();
      });
      dbg(`printed level ${lv}: ${list.length} chains`);
    }
    rmSync(join(dir, "input.f32"), { force: true });
    if (hits) dbg(`${hits} chains from the print cache`);
    if (serving && opened) await trimKept(opened, dbg);
    // The cache keeps its newest prints up to 2 GB.
    try {
      const all = readdirSync(cache).map((f) => { const st = statSync(join(cache, f)); return { f, t: st.mtimeMs, b: st.size }; }).sort((x, y) => y.t - x.t);
      let sum = 0;
      for (const x of all) { sum += x.b; if (sum > 2 * 1024 ** 3) rmSync(join(cache, x.f), { force: true }); }
    } catch { /* none yet */ }
  } catch (e) {
    // A warm host that went away (a crash, a quit): the next bounce starts a new one.
    dbg(`print failed: ${(e as Error)?.message}`);
    if (serving && opened && !(e instanceof HostTaken)) { const h = warmHost; warmHost = null; keptChains.clear(); await h?.close().catch(() => {}); }
    throw e;
  } finally {
    if (opened && !serving) await opened.close();
  }
  return { dir, at, host: Date.now() - t0, scratch: tmp };
}

/**
 * The mix (or stems) to WAVs through the engine (bridge tools/togeda-render): the
 * whole project, or bars `from`–`to`; one track's stem (`track`) or every
 * track's (`stems`, For Mixing as the app's Export, or As Heard). Warped clips
 * play their renders, made by togeda-render as the app makes them.
 */
async function bounce(o: Open, b: BounceOpts) {
  // Plug-ins that play are printed: by the headless plug-in host (rec 7, fast), or with --app by the Togeda
  // app itself with no window (also when the host isn't built). --dry leaves them out.
  const usePrints = !b.dry && playingPlugins(o).length > 0;
  if (usePrints && (b.app || !hostBin())) return bounceInApp(o, b);
  const bin = renderBin();
  const m = o.model;
  const tmp = prepRender(o);
  let pr: Awaited<ReturnType<typeof printPlugins>> | null = null;
  try {
  const end = songEnd(o);
  const from = b.fromTick !== undefined ? m.ticksToFrames(b.fromTick) : b.from ? m.ticksToFrames(tick(o, b.from)) : 0;
  let to = b.toTick !== undefined ? m.ticksToFrames(b.toTick) : b.to ? m.ticksToFrames(tick(o, b.to)) : end + b.tail * RATE;
  if (to <= from) throw new Error(`nothing to bounce: ${b.to ?? "the end"} isn't after ${b.from ?? "bar 1"}`);
  const range = b.from || b.to ? ` ${bar(o, m.framesToTicks(from))}-${bar(o, m.framesToTicks(to))}` : "";
  const all = [...m.tracks(), ...m.returns()]; // the snapshot's track order (arrange/engine.ts fill)
  const picked = b.stems ? all : b.track ? [track(o, b.track)] : [];
  const stemDir = b.out && picked.length > 1 ? resolve(b.out) : join(o.dir, "Bounced Files", `${o.name}${range} stems`);
  const safe = (n: string) => n.replace(/[\/\\:*?"<>|]/g, " ").trim() || "Track";
  const stemArgs = picked.flatMap((t) => {
    const file = picked.length === 1 && b.out ? resolve(b.out) : join(stemDir, `${o.name} - ${safe(t.name)}.wav`);
    mkdirSync(dirname(file), { recursive: true });
    return ["--stem", `${all.indexOf(t)}=${file}`];
  });
  const mix = picked.length ? "-" : resolve(b.out ?? join(o.dir, "Bounced Files", `${o.name}${range} - mix.wav`));
  if (mix !== "-") mkdirSync(dirname(mix), { recursive: true });
  // Plug-ins printed, with Export's default Tail, Until Silent (prints.ts ringOut, up to 10 s), unless --tail says.
  pr = usePrints ? await printPlugins(o, from, to + (b.tailGiven ? 0 : 10 * RATE), !picked.length) : null;
  if (pr && !b.tailGiven) {
    const prints = new Map<number, Float32Array>();
    for (const f of readdirSync(pr.dir).filter((n) => n.endsWith(".f32"))) {
      const buf = readFileSync(join(pr.dir, f));
      prints.set(f === "main.f32" ? -1 : Number(f.slice(1, -4)), new Float32Array(buf.buffer, buf.byteOffset, buf.length / 4));
    }
    const frames = (prints.values().next().value?.length ?? 0) / 2;
    to += ringOut({ at: pr.at, frames, prints }, to);
  }
  let raw = "";
  try {
    raw = execFileSync(bin, [join(tmp, "song.esn1"), join(tmp, "sources.tsv"), String(Math.round(to - from)), mix, "--from", String(Math.round(from)),
      ...(pr ? ["--prints", pr.dir, "--prints-at", String(pr.at)] : []),
      ...stemArgs, ...(b.heard ? ["--heard"] : [])], { encoding: "utf8" });
  } catch (e) { raw = String((e as { stdout?: string }).stdout ?? ""); if (!raw.trim()) throw e; }
  const rows = raw.trim().split("\n").map((l) => JSON.parse(l));
  const named = rows.map(({ track: i, missing, ...r }) => ({
    ...(i >= 0 ? { track: all[i]?.name } : {}), ...r,
    ...(missing?.length ? { missing: missing.map((h: string) => m.files().find((f) => f.hash === h)?.name ?? h) } : {}),
  }));
  const notes = [b.dry && playingPlugins(o).length && "plug-ins left out (--dry)"].filter(Boolean);
  const how = pr ? { plugins: "printed (plug-in host)", printed: playingPlugins(o) } : {};
  return named.length === 1 ? { ...named[0], ...how, ...(notes.length ? { notes } : {}) } : { files: named, ...how, ...(notes.length ? { notes } : {}) };
  } finally {
    // This bounce's own inputs and prints: the renderer has exited.
    rmSync(tmp, { recursive: true, force: true });
    if (pr) rmSync(pr.scratch, { recursive: true, force: true });
  }
}

// ---------- Loops from recordings (Leo 2026-11-29, "yes") ----------

/**
 * The loops in an audio file (or in frames [from, to) of it, a clip's span), best first: the beat finder's bars
 * (togeda-render music, along its tempo per stretch), snapped onto the hits (onsets), each 1, 2, 4 and 8 bar
 * run judged at its seam (web/src/arrange/loops.ts).
 */
type LoopsRead = { loops: LoopFound[]; bpm: number; stretches: Stretch[]; keyAt: (frame: number) => string | null };
/**
 * The loops in a file, with music, onsets and the audio read side by side; what's found is kept by the file's path,
 * size and time and the options (~/.togeda/cache/loops), so a list and the --pick after it read once.
 */
async function loopsIn(path: string, o: { from?: number; to?: number; lengths?: number[]; xfMs?: number; beatsPerBar?: number }): Promise<LoopsRead> {
  type Mu = { barsAreBeats: boolean; barStarts?: number[]; beatStarts?: number[]; downbeat?: number; bpm: number; stretches?: Stretch[]; sections: { fromBar: number }[]; key?: { fromBar: number; key: string }[] };
  const [mu, on] = await Promise.all([renderJsonAsync<Mu>(["music", path], 64 << 20), renderJsonAsync<{ onsets: number[] }>(["onsets", path], 64 << 20)]);
  if (!mu.barStarts) throw new Error("loop: this togeda-render is older than togeda: cmake --build build-bridge --target togeda-render (docs/dev/agents.md)");
  if (!mu.barsAreBeats || mu.barStarts.length < 2) throw new Error(`${basename(path)}: free time (no steady beat found in it), so no bars to loop`);
  const bars = mu.barStarts, keys = mu.key ?? [];
  const keyAt = (f: number) => { let k: string | null = null; for (const x of keys) if ((bars[x.fromBar - 1] ?? Infinity) <= f) k = x.key; return k; };
  let kept: string | null = null;
  try {
    const st = statSync(path);
    if (!resolve(path).startsWith(resolve(tmpdir()))) kept = join(KEEP, "cache", "loops", `${createHash("sha1").update(JSON.stringify([LOOPS_VERSION, resolve(path), st.size, st.mtimeMs, o])).digest("hex")}.json`);
  } catch { /* not kept */ }
  if (kept) { try { return { loops: JSON.parse(readFileSync(kept, "utf8")), bpm: mu.bpm, stretches: mu.stretches ?? [], keyAt }; } catch { /* not yet */ } }
  const loops = findLoops({ ch: pcmOf(path), rate: RATE, bars, beats: mu.beatStarts, downbeat: mu.downbeat, beatsPerBar: o.beatsPerBar, onsets: on.onsets,
    from: o.from, to: o.to, lengths: o.lengths, sections: mu.sections.map((x) => bars[x.fromBar - 1]).filter((f) => f !== undefined && f > 0), xfMs: o.xfMs });
  if (kept) { try { mkdirSync(dirname(kept), { recursive: true }); writeFileSync(kept, JSON.stringify(loops)); } catch { /* a full disk */ } }
  return { loops, bpm: mu.bpm, stretches: mu.stretches ?? [], keyAt };
}
/** Beats to a bar: --beats, else the project's signature (6/8 is 3 beats of dotted quarters... as quarter beats: n * 4 / d), else 4. */
const beatsOf = (a: Args, sig?: [number, number]) => {
  if (a.flags.beats !== undefined) { const b = num(a.flags.beats, "beats"); if (!(b >= 2 && b <= 12 && Number.isInteger(b))) throw new Error("--beats: whole beats a bar, 2 to 12"); return b; }
  return sig ? Math.max(2, Math.round((sig[0] * 4) / sig[1])) : 4;
};
const clock = (frames: number) => { const t = frames / RATE, m = Math.floor(t / 60); return `${m}:${(t - m * 60).toFixed(2).padStart(5, "0")}`; };
/** One candidate as a line: its bars in the recording, its time, tempo, score and what's wrong at its seam. */
function loopLine(x: LoopFound, n: number, where?: string): string {
  const s = x.seam;
  return `${n}  ${x.bars === 1 ? `bar ${x.bar + 1}` : `bars ${x.bar + 1}-${x.bar + x.bars}`} (${x.bars} bar${x.bars === 1 ? "" : "s"})  ${clock(x.s)}-${clock(x.e)}  ${x.bpm} BPM  score ${x.score}  repeats ${x.repeats}${where ? `  ${where}` : ""}${x.also?.length ? `  also at bar${x.also.length === 1 ? "" : "s"} ${x.also.map((b) => b + 1).join(", ")}` : ""}\n` +
    `   seam${x.shift ? ` (end moved ${r1((x.shift / RATE) * 1000)} ms to line up, ${Math.round(x.match * 100)}% alike)` : ""}: tail ${s.cutTailDb} dB, carry-in ${s.carryInDb} dB, level ${s.levelDb > 0 ? "+" : ""}${s.levelDb} dB, tone ${s.toneDb} dB, drift ${x.driftMs} ms  ${x.notes.length ? x.notes.join("; ") : "clean"}`;
}
/** A warning when most loops' bar lines miss the playing (the tempo found is wrong, or it changes). */
const offGridWarning = (loops: LoopFound[]) => {
  const off = loops.filter((x) => x.notes.some((n) => n.startsWith("its kicks drift"))).length;
  return off > loops.length / 3 ? [`WARNING: ${off} of ${loops.length} loops have kicks drifting across their beats: the tempo found may be wrong for this take, or it changes. Look at a steady part (a clip of it, or --bars), or check the tempo.`] : [];
};
/** A loop as JSON, its bars counted from 1 as the text says them. */
const loopJson = (x: LoopFound, n: number, more: Record<string, unknown> = {}) => ({ n, ...x, bar: x.bar + 1, ...(x.also ? { also: x.also.map((b) => b + 1) } : {}), ...more });
const loopLengths = (a: Args) => a.flags.bars !== undefined ? String(a.flags.bars).split(",").map((x) => { const n = num(x, "bars"); if (!(n >= 1 && n <= 64 && Number.isInteger(n))) throw new Error(`--bars ${x}: whole bars, 1 to 64`); return n; }) : undefined;

// ---------- Sounds (idea 5) ----------

const AUDIO_EXT = /\.(wav|wave|aif|aiff|flac|mp3|m4a|ogg|caf)$/i;
type Sound = { path: string; name: string; seconds: number | null; bpm: number | null; key: string | null };

/** Where sounds are looked for: the app's Places (Togeda Settings › Places), ~/Music and ~/Splice, or --in. */
function soundRoots(extra?: string): string[] {
  if (extra) return [home(extra)];
  const data = appData();
  let places: string[] = [];
  try { places = (JSON.parse(readFileSync(join(data, "settings.json"), "utf8")).places ?? []).map((p: { path?: string } | string) => (typeof p === "string" ? p : p.path ?? "")).filter(Boolean); } catch { /* none */ }
  return [...places, join(homedir(), "Music"), join(homedir(), "Splice")].filter((d) => existsSync(d));
}

/** Tempo and key a sound's name says ("Kick_124bpm", "Pad Amin 90 BPM", "loop_C#m"). */
function fromName(name: string): { bpm: number | null; key: string | null } {
  // "124bpm" first; else the first separate number of 50-220 ("TM_124_…", "…_Seq_B_134").
  const said = /(?:^|[^\d.])(\d{2,3}(?:\.\d+)?)\s*-?\s*bpm/i.exec(name);
  const loose = [...` ${name} `.matchAll(/[_\s-](\d{2,3})(?=[_\s-])/g)].map((x) => Number(x[1])).find((n) => n >= 50 && n <= 220);
  const key = /(?:^|[\s_-])([A-G](?:#|b)?)\s*(maj|major|min|minor|m)?(?=[\s_.-]|$)/.exec(name);
  const b = said ? Number(said[1]) : loose ?? NaN;
  return { bpm: b >= 50 && b <= 220 ? b : null, key: key ? `${key[1]}${key[2] ? (/^m(in|inor)?$/i.test(key[2]) ? "m" : "") : ""}` : null };
}

/**
 * A sound's tempo as heard: the beat finder's, else its name's. A loop is whole bars, so the tempo is the one its
 * length makes for 1, 2, 4, 8 or 16 bars of 4 nearest that (exact: the warped loop is exactly its bars). A name
 * that says half or double what's heard keeps its own octave (the beat finder's usual slip); one that says another
 * tempo altogether is wrong (Loopcloud's exports, Leo 2026-11-29). A loop too short for the beat finder whose name
 * makes no whole bars takes the whole-bar tempo nearest its name.
 */
function soundTempo(x: Sound): number | null {
  // Its length to the frame (the list's seconds are rounded).
  let secs = x.seconds;
  try { secs = probe(x.path).frames / RATE; } catch { /* the list's */ }
  const loop = !!secs && secs >= 1 && secs <= 40;
  // The whole-bar tempo (1-16 bars of 4) within 2% of a tempo, for a loop: a loop is whole bars.
  const whole = (b: number) => loop ? [1, 2, 3, 4, 6, 8, 12, 16].map((bars) => (bars * 4 * 60) / secs!).find((w) => Math.abs(w - b) <= b * 0.02) ?? null : null;
  // Two ears: music's (its kick-and-snare check catches the beat finder's 2/3 and 3/4 slips: weloop2 read 92 for 138)
  // and the beat finder's. A loop takes the first that makes whole bars of it (music heard 4/3 on a busy 8 bar loop).
  let mu: number | null = null;
  try { const j = renderJson<{ bpm: number; beatConfidence: number }>(["music", x.path], 64 << 20); if (j.bpm > 0 && j.beatConfidence > 2) mu = r1(j.bpm); } catch { /* none */ }
  const beats = measuredBpm(x.path), ears = [mu, beats].filter((b): b is number => b !== null);
  const heard = ears.find((b) => whole(b) !== null) ?? ears[0] ?? null, named = x.bpm;
  let bpm = heard ?? named;
  // A name half or double what's heard keeps its own octave.
  if (heard !== null && named !== null) for (const k of [1, 0.5, 2]) if (Math.abs(heard * k - named) <= Math.max(1.5, named * 0.02)) { bpm = named; break; }
  if (bpm === null) return null;
  const w = whole(bpm);
  if (w !== null) return round(w, 2);
  // Too short for either ear and a name that makes no whole bars: the whole-bar tempo nearest it, 60 to 200.
  if (heard === null && loop) {
    const all = [1, 2, 4, 8, 16].map((bars) => (bars * 4 * 60) / secs!).filter((b) => b >= 60 && b <= 200);
    if (all.length) return round(all.sort((p, q) => Math.abs(p - bpm!) - Math.abs(q - bpm!))[0], 2);
  }
  return r1(bpm);
}
/** A sound's key as heard (analyze-wav, when sure), else its name's. */
const keyHeard = new Map<string, string | null>();
function soundKey(x: Sound): string | null {
  if (!keyHeard.has(x.path)) {
    let k: string | null = null;
    try { const j = renderJson(["analyze-wav", x.path]); if (j.key?.confidence > 0.6) k = j.key.name; } catch { /* none */ }
    keyHeard.set(x.path, k);
  }
  const k = keyHeard.get(x.path) ?? null;
  // The same key in other words (Am and A minor) is the name's.
  const same = k && x.key && parseScale(k) && parseScale(x.key) && JSON.stringify(parseScale(k)) === JSON.stringify(parseScale(x.key));
  return same ? x.key : k ?? x.key;
}

/** Sound files under the roots whose path has every word (case-insensitive), up to `limit`, shortest name first. */
function findSounds(words: string[], o: { in?: string; limit: number; min?: number; max?: number; bpm?: number; key?: string }): Sound[] {
  const want = words.map((w) => w.toLowerCase());
  const hits: Sound[] = [];
  const walk = (dir: string, depth: number) => {
    if (depth > 12) return;
    let names: string[] = [];
    try { names = readdirSync(dir); } catch { return; }
    for (const n of names) {
      if (n.startsWith(".") || n === "Backups" || n === "Bounced Files" || n.endsWith(".app") || n.endsWith(".photoslibrary") || n.endsWith(".musiclibrary")) continue;
      const p = join(dir, n);
      let st;
      try { st = statSync(p); } catch { continue; }
      if (st.isDirectory()) {
        // A project's own copies (its Audio Files, Bounced Files) aren't sounds to find: importing one put a copy
        // there, and it shifted the list's numbers so the next --pick took another file (Leo 2026-11-29).
        if (n === "Audio Files" && (() => { try { return readdirSync(dir).some((f) => f.endsWith(".togeda")); } catch { return false; } })()) continue;
        walk(p, depth + 1); continue;
      }
      if (!AUDIO_EXT.test(n)) continue;
      const hay = p.toLowerCase();
      if (!want.every((w) => hay.includes(w))) continue;
      const meta = fromName(basename(n, extname(n)));
      if (o.bpm && meta.bpm !== null && Math.abs(meta.bpm - o.bpm) > 1) continue;
      if (o.key && (meta.key ?? "").toLowerCase() !== o.key.toLowerCase()) continue;
      hits.push({ path: p, name: basename(n, extname(n)), seconds: null, ...meta });
    }
  };
  for (const r of soundRoots(o.in)) walk(r, 0);
  hits.sort((x, y) => x.name.length - y.name.length || x.name.localeCompare(y.name) || x.path.localeCompare(y.path));
  // Lengths for the ones shown (a WAV's header here; others through togeda-render probe).
  const out: Sound[] = [];
  for (const h of hits) {
    if (out.length >= o.limit) break;
    try {
      // The header only (the first 64 KB), with the file's real size.
      const fd = openSync(h.path, "r"), head = new Uint8Array(1 << 16), got = readSync(fd, head, 0, head.length, 0);
      closeSync(fd);
      const w = wavInfo(head.subarray(0, got), statSync(h.path).size);
      const len = w ? w.frames / w.rate : (() => { const j = renderJson(["probe", h.path]); return j.frames / j.rate; })();
      h.seconds = Math.round(len * 100) / 100;
    } catch { /* unreadable: left out */ continue; }
    if (o.min !== undefined && h.seconds! < o.min) continue;
    if (o.max !== undefined && h.seconds! > o.max) continue;
    out.push(h);
  }
  return out;
}

// ---------- Plug-ins ----------

/** The Togeda app's data folder: its plug-in scan and settings (TOGEDA_APP_DATA to point elsewhere). */
function appData(): string {
  if (process.env.TOGEDA_APP_DATA) return process.env.TOGEDA_APP_DATA;
  if (process.platform === "win32") return join(process.env.LOCALAPPDATA ?? join(homedir(), "AppData", "Local"), "Togeda Bridge");
  if (process.platform === "darwin") return join(homedir(), "Library", "Application Support", "DAW Bridge");
  return join(process.env.XDG_DATA_HOME ?? join(homedir(), ".local", "share"), "daw-bridge");
}

type PluginInfo = { id: string; format: string; name: string; vendor: string; category?: string };

/**
 * The plug-ins on this Mac, as the Togeda app lists them: Audio Units from
 * the system (togeda-render au), VST3 and CLAP from the app's own scan
 * (vst3-cache.json, clap-cache.json in its data folder; TOGEDA_APP_DATA).
 */
function installedPlugins(): PluginInfo[] {
  const out: PluginInfo[] = [];
  try {
    for (const line of execFileSync(renderBin(), ["au"], { encoding: "utf8" }).split("\n")) if (line.trim()) out.push(JSON.parse(line));
  } catch { /* not a Mac, or no tool */ }
  const data = appData();
  const read = (f: string) => { try { return JSON.parse(readFileSync(join(data, f), "utf8")); } catch { return null; } };
  for (const b of Object.values((read("vst3-cache.json")?.bundles ?? {}) as Record<string, { classes?: { uid: string; name: string; vendor: string; sub?: string }[] }>))
    for (const c of b.classes ?? []) out.push({ id: `VST3:${c.uid}`, format: "VST3", name: c.name, vendor: c.vendor, category: c.sub });
  for (const f of Object.values((read("clap-cache.json")?.files ?? {}) as Record<string, { plugins?: { id: string; name: string; vendor: string; features?: string }[] }>))
    for (const c of f.plugins ?? []) out.push({ id: `CLAP:${c.id}`, format: "CLAP", name: c.name, vendor: c.vendor, category: c.features });
  return out;
}

/** An instrument: Apple's music devices, VST3 "Instrument" classes that aren't also "Fx", CLAP "instrument". */
function isInstrument(p: PluginInfo): boolean {
  const c = p.category ?? "";
  return c === "Instrument" || (p.format === "VST3" && /(^|\|)Instrument(\||$)/.test(c) && !/(^|\|)Fx/.test(c)) || (p.format === "CLAP" && /(^|\|)instrument(\||$)/.test(c));
}

/** A plug-in by id, or by name ("Pro-Q 3", "FabFilter Pro-Q 3", "Pro-Q 3 VST3"): AU first, as the app's picker. */
function findPlugin(q: string): PluginInfo {
  const all = installedPlugins();
  const exact = all.find((p) => p.id === q);
  if (exact) return exact;
  // The plug-in host's built-in test plug-ins (Test:Bridge:Gain:1, for tests), by id.
  const test = /^Test:Bridge:(\w+):\d+$/.exec(q);
  if (test) return { id: q, format: "Test", name: `Test ${test[1]}`, vendor: "DAW Bridge" };
  const want = q.toLowerCase(), fmt = all.find((p) => want.endsWith(` ${p.format.toLowerCase()}`))?.format;
  const base = fmt ? want.slice(0, -(fmt.length + 1)) : want;
  const hit = (p: PluginInfo) => p.name.toLowerCase() === base || `${p.vendor} ${p.name}`.toLowerCase() === base;
  // The formats the person shows in the app first (Togeda Settings › Plug-ins hides some: hiddenFormats), AU, VST3, CLAP.
  let hidden: string[] = [];
  try { hidden = JSON.parse(readFileSync(join(appData(), "settings.json"), "utf8")).hiddenFormats ?? []; } catch { /* none */ }
  const order = ["AU", "VST3", "CLAP"].sort((x, y) => Number(hidden.includes(x)) - Number(hidden.includes(y)));
  const found = all.filter((p) => hit(p) && (!fmt || p.format === fmt)).sort((a, b) => order.indexOf(a.format) - order.indexOf(b.format))[0];
  if (found) return found;
  const near = all.filter((p) => `${p.vendor} ${p.name}`.toLowerCase().includes(base)).slice(0, 8).map((p) => `${p.name} (${p.vendor}, ${p.format})`);
  throw new Error(`no plug-in "${q}"${near.length ? `; close: ${near.join(", ")}` : ": togeda plugins lists them"}`);
}
/** The name of the first of these plug-ins this Mac has, or null. */
function firstPlugin(...names: string[]): string | null {
  for (const n of names) { try { return findPlugin(n).name; } catch { /* next */ } }
  return null;
}

/** A slot on a track by its number in the chain (1 = first), its key or its name. */
const findSlot = (t: Track, ref: string) => (/^\d+$/.test(ref) ? t.fx[Number(ref) - 1] : t.fx.find((f) => f.key === ref || f.name.toLowerCase() === ref.toLowerCase()));
function slot(t: Track, ref: string) {
  const s = findSlot(t, ref);
  if (!s) throw new Error(`no plug-in ${ref} on ${t.name}; it has: ${t.fx.map((f, i) => `${i + 1} ${f.name}`).join(", ") || "none"}`);
  return s;
}

// ---------- Plug-in libraries (Leo 2026-11-28, "1 map on user request", "make it as a feature") ----------
// `togeda library map <plug-in>` maps a plug-in's sounds when asked: what the plug-in lists to the host
// (its factory presets and preset files: these load by name with `fx … preset`), and, where a plug-in keeps
// its library in readable files on this computer, those too (names, folders, tags, descriptions; picked in
// the plug-in's own browser; the readers are in ./libraries.ts). Kept per plug-in in ~/.togeda/libraries/.
// Nothing leaves the computer.
type Library = { plugin: string; name: string; vendor: string; mappedAt: string; entries: LibEntry[] };
const LIB_DIR = process.env.TOGEDA_LIBRARIES ?? join(KEEP, "libraries");
const libFile = (id: string) => join(LIB_DIR, `${id.replace(/[^\w.-]+/g, "_")}.json`);

/** Filter flags (--category Strings --mood Dark,Tense): every flag but the command's own, values split at commas. */
const NOT_FILTERS = new Set(["max", "list", "json", "plugin", "agent", "part", "search", "filter", "dry-run", "dryRun"]);
const filterFlags = (a: Args) => Object.fromEntries(Object.entries(a.flags).filter(([k, v]) => !NOT_FILTERS.has(k) && typeof v === "string").map(([k, v]) => [k, String(v).split(",").map((x) => x.trim()).filter(Boolean)]));
/** A plug-in's mapped library, by its name or id (togeda library map). */
function mappedLibrary(name: string): Library | null {
  if (!existsSync(LIB_DIR)) return null;
  const n = name.toLowerCase();
  for (const f of readdirSync(LIB_DIR).filter((x) => x.endsWith(".json"))) {
    const l = JSON.parse(readFileSync(join(LIB_DIR, f), "utf8")) as Library;
    if (l.name.toLowerCase() === n || l.plugin.toLowerCase() === n) return l;
  }
  return null;
}
const entryLine = (e: LibEntry) => {
  const f = facets(e), pick = (k: string) => (f[k] ?? []).slice(0, 3).join(", ");
  const bits = [["type", pick("type")], ["mood", pick("mood")], ["genre", pick("genre")], ["timbre", pick("timbre")]].filter(([, v]) => v).map(([k, v]) => `${k} ${v}`);
  return `${e.name}  [${e.folder}]${e.kind === "multi" ? " (multi)" : ""}${bits.length ? `  ${bits.join(" · ")}` : ""}`;
};

async function library(a: Args, asJson: boolean, agent = "agent"): Promise<string> {
  const [op, ...words] = a.pos;
  mkdirSync(LIB_DIR, { recursive: true });
  const all = (): Library[] => readdirSync(LIB_DIR).filter((f) => f.endsWith(".json")).map((f) => JSON.parse(readFileSync(join(LIB_DIR, f), "utf8")) as Library);
  if (!op) {
    const libs = all();
    return asJson ? JSON.stringify(libs.map((l) => ({ plugin: l.plugin, name: l.name, entries: l.entries.length, mappedAt: l.mappedAt })), null, 2)
      : libs.map((l) => `${l.name} (${l.vendor})  ${l.entries.length} sounds  mapped ${l.mappedAt.slice(0, 10)}`).join("\n") || "no libraries mapped yet: togeda library map <plug-in>";
  }
  if (op === "map") {
    const q = words.join(" ");
    if (!q) throw new Error("library map <plug-in>");
    let info: PluginInfo | null = null;
    try { info = findPlugin(q); } catch { /* an instrument or a plug-in the host doesn't list: its files may still be readable */ }
    const name = info?.name ?? q, vendor = info?.vendor ?? "";
    const entries: LibEntry[] = [];
    if (info && hostBin()) {
      // What it lists to the host: loaded once, its presets asked for.
      const { ws, close } = await openHost(undefined, { turn: takesTurns({ plugin: info.id, name, vendor }) });
      try {
        ws.send({ t: "chain", track: "map", trackName: "map", project: "library", projectName: "library", rate: 48000, slots: [{ key: "m", plugin: info.id, bypass: true }] });
        let ok = false;
        for (;;) {
          const c = await ws.next((x: { t: string; track?: string }) => (x.t === "chain" && x.track === "map") || x.t === "error", false, 120_000);
          const st = c.slots?.[0]?.status;
          if (c.t === "error" || (st && st !== "loading")) { ok = st === "ok"; break; }
        }
        if (ok) {
          ws.send({ t: "presets", track: "map", key: "m" });
          const list = (await ws.next((x: { t: string; track?: string }) => x.t === "presets" && x.track === "map", false, 60_000)).list ?? [];
          for (const p of list as { name: string; folder?: string }[]) entries.push({ name: p.name, folder: p.folder ?? "", source: "host" });
        }
      } finally { await close(); }
    }
    // A host list that is one name over and over ("ProgramChan", "Default") is a placeholder, not presets.
    // So is a list of numbers ("0" to "127", "Program 12"): empty program slots.
    const counts = new Map<string, number>();
    for (const e of entries) counts.set(e.name, (counts.get(e.name) ?? 0) + 1);
    const numbered = entries.length > 8 && entries.filter((e) => /^(program\s*)?\d+$/i.test(e.name.trim())).length > entries.length / 2;
    for (let i = entries.length - 1; i >= 0; i--) if ((counts.get(entries[i].name) ?? 0) > 3 || (numbered && /^(program\s*)?\d+$/i.test(entries[i].name.trim()))) entries.splice(i, 1);
    for (const r of LIBRARY_READERS) {
      const product = r.match(vendor, name);
      if (!product) continue;
      const hostNames = new Set(entries.map((e) => e.name.toLowerCase()));
      // A library sound the plug-in also lists to the host loads by name: kept once, as the host's.
      for (const e of r.read(product)) {
        const same = hostNames.has(e.name.toLowerCase()) ? entries.find((x) => x.source === "host" && x.name.toLowerCase() === e.name.toLowerCase()) : undefined;
        if (same) Object.assign(same, { folder: e.folder || same.folder, tags: e.tags, description: e.description });
        else entries.push(e);
      }
    }
    if (!entries.length) throw new Error(`${name}: nothing to map (it lists no presets to the host, and Togeda can't read its library files)`);
    const lib: Library = { plugin: info?.id ?? name, name, vendor: vendor || (LIBRARY_READERS[0].match(vendor, name) ? "Spectrasonics" : LIBRARY_READERS[1].match(vendor, name) ? "Arturia" : ""), mappedAt: new Date().toISOString(), entries };
    writeFileSync(libFile(lib.plugin), JSON.stringify(lib));
    const byFolder = new Map<string, number>();
    for (const e of entries) { const top = e.folder.split("/")[0] || "(presets)"; byFolder.set(top, (byFolder.get(top) ?? 0) + 1); }
    const host = entries.filter((e) => e.source === "host").length;
    return asJson ? JSON.stringify({ plugin: lib.plugin, name, entries: entries.length, loadableByName: host, folders: Object.fromEntries(byFolder) })
      : [`${name}: ${entries.length} sounds mapped (${host} load by name with fx … preset; ${entries.length - host} from its library files, ${lib.vendor === "Spectrasonics" ? "loaded with fx … patch, fxrack or effect" : "picked in its own browser"})`,
        ...[...byFolder].sort((x, y) => y[1] - x[1]).slice(0, 30).map(([f, n]) => `  ${String(n).padStart(5)}  ${f}`)].join("\n");
  }
  if (op === "search") {
    const w = words.map((x) => x.toLowerCase()), only = a.flags.plugin ? String(a.flags.plugin).toLowerCase() : null, limit = a.flags.max ? num(a.flags.max, "max") : 40;
    const hits: (LibEntry & { plugin: string })[] = [];
    for (const l of all()) {
      if (only && !l.name.toLowerCase().includes(only)) continue;
      for (const e of l.entries) {
        const hay = `${e.name} ${e.folder} ${JSON.stringify(e.tags ?? {})} ${e.description ?? ""}`.toLowerCase();
        if (w.every((x) => hay.includes(x))) hits.push({ ...e, plugin: l.name });
      }
    }
    if (asJson) return JSON.stringify({ found: hits.length, sounds: hits.slice(0, limit) });
    return [...hits.slice(0, limit).map((e) => `${e.plugin}: ${e.name}  [${e.folder}]${e.source === "host" ? "  (loads by name)" : ""}${e.description ? `  ${e.description.slice(0, 100)}` : ""}`), `${hits.length} found`].join("\n");
  }
  if (op === "find" || op === "filters") {
    // library find <plug-in> [words] [--category … --mood … …] [--max n] | library filters <plug-in> [--filter mood]
    const lib = mappedLibrary(words[0] ?? "");
    if (!lib) throw new Error(`no mapped library "${words[0] ?? ""}": togeda library map <plug-in> first`);
    if (op === "filters") {
      const vals = libFacetValues(lib.entries), only = a.flags.filter ? String(a.flags.filter).toLowerCase() : null;
      const keys = [...vals.keys()].filter((k) => !only || k === only);
      if (asJson) return JSON.stringify(Object.fromEntries(keys.map((k) => [k, Object.fromEntries([...vals.get(k)!].sort((x, y) => y[1] - x[1]))])));
      const max = a.flags.max ? num(a.flags.max, "max") : only ? 10_000 : 12;
      return [`${lib.name}: ${lib.entries.length} sounds; filters (values, most used first):`, ...keys.map((k) => { const m = [...vals.get(k)!].sort((x, y) => y[1] - x[1]); return `  --${k} (${m.length}): ${m.slice(0, max).map(([v, n]) => `${v} ${n}`).join(" · ")}${m.length > max ? " …" : ""}`; })].join("\n");
    }
    const hits = libFind(lib.entries, filterFlags(a), words.slice(1)), max = a.flags.max ? num(a.flags.max, "max") : 40;
    if (asJson) return JSON.stringify({ found: hits.length, sounds: hits.slice(0, max) });
    return [...hits.slice(0, max).map((e, i) => `${i + 1} ${entryLine(e)}`), `${hits.length} found`].join("\n");
  }
  if (op === "freesound") return freesound(words, a, asJson, agent);
  if (op === "forget") { const f = all().find((l) => l.name.toLowerCase() === words.join(" ").toLowerCase()); if (!f) throw new Error("no such library"); rmSync(libFile(f.plugin)); return `forgot ${f.name}`; }
  throw new Error("library [map <plug-in> | search <words> [--plugin p] [--max n] | find <plug-in> [words] [--category … --mood … --genre … …] [--max n] | filters <plug-in> [--filter <name>] | forget <plug-in> | freesound <words> [--bpm n] [--key \"C minor\"] [--loop] [--cc0] [--max n] [--import <project> --pick 1,2] | freesound --key <api key>]");
}

// ---------- Freesound (Leo 2026-11-28, "use freesound for now") ----------
// Creative Commons sounds from freesound.org through its open API (v2), with the person's own API key
// (freesound.org/apiv2/apply), kept in ~/.togeda/freesound.json or FREESOUND_API_KEY and sent only in the
// Authorization header. Search: text, tags, bpm, tonality, loopable, license. Import: the HQ preview
// (MP3, ~128 kbps; the original file needs Freesound's OAuth sign-in, not built), into Audio Files, at the
// project's tempo and key as `sounds --import`, and each sound's credit in the project's Notes and in
// "Credits.txt" in its folder: name, author, license, link (Attribution licenses require it).
const FS_KEY_FILE = join(KEEP, "freesound.json");
type FsSound = { id: number; name: string; tags: string[]; description: string; license: string; username: string; duration: number; url: string;
  previews: Record<string, string>; bpm?: number; tonality?: string; loopable?: boolean };
// Licenses come as Creative Commons links (…/publicdomain/zero/1.0/, …/licenses/by/4.0/, …/licenses/by-nc/4.0/) or names.
const fsLicense = (l: string) => (/publicdomain\/zero|Creative Commons 0/i.test(l) ? "CC0 (no credit needed)" : /by-nc|NonCommercial/i.test(l) ? "CC BY-NC (credit; not for commercial use)"
  : /licenses\/by\b|Attribution/i.test(l) ? "CC BY (credit required)" : /sampling\+/i.test(l) ? "Sampling+ (credit; old license, check its terms)" : l);
async function freesound(words: string[], a: Args, asJson: boolean, agent: string): Promise<string> {
  if (typeof a.flags.key === "string" && !words.length) {
    mkdirSync(dirname(FS_KEY_FILE), { recursive: true });
    writeFileSync(FS_KEY_FILE, JSON.stringify({ key: a.flags.key }), { mode: 0o600 });
    return "Freesound key saved (only this computer has it)";
  }
  const key = process.env.FREESOUND_API_KEY ?? (existsSync(FS_KEY_FILE) ? (JSON.parse(readFileSync(FS_KEY_FILE, "utf8")) as { key?: string }).key : undefined);
  if (!key) throw new Error("no Freesound API key: get one at https://freesound.org/apiv2/apply, then togeda library freesound --key <key>");
  if (!words.length) throw new Error("library freesound <words> [--bpm n] [--key \"C minor\"] [--loop] [--cc0] [--max n] [--import <project> --pick 1,2]");
  const filters: string[] = [];
  if (a.flags.bpm !== undefined) { const b = num(a.flags.bpm, "bpm"); filters.push(`bpm:[${Math.floor(b - 2)} TO ${Math.ceil(b + 2)}]`); }
  // A key in the project's spelling ("Am", "E minor") as Freesound writes tonality ("A minor").
  if (typeof a.flags.key === "string") { const sc = parseScale(a.flags.key); if (sc) filters.push(`tonality:"${["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][sc.root]} ${/minor|aeolian|dorian|phrygian/.test(sc.mode) ? "minor" : "major"}"`); }
  if (a.flags.loop) filters.push("loopable:true");
  if (a.flags.cc0) filters.push('license:"Creative Commons 0"');
  const max = a.flags.max !== undefined ? Math.min(150, num(a.flags.max, "max")) : 15;
  const q = new URLSearchParams({ query: words.join(" "), fields: "id,name,tags,description,license,username,duration,url,previews,bpm,tonality,loopable", page_size: String(max) });
  if (filters.length) q.set("filter", filters.join(" "));
  const res = await fetch(`https://freesound.org/apiv2/search/?${q}`, { headers: { Authorization: `Token ${key}` } });
  if (!res.ok) throw new Error(`Freesound answered ${res.status}${res.status === 401 ? " (the API key isn't accepted)" : res.status === 429 ? " (too many searches for now: try again later)" : ""}`);
  const found = ((await res.json()) as { results: FsSound[]; count: number });
  const list = found.results ?? [];
  if (a.flags.import) {
    const pick = a.flags.pick ? String(a.flags.pick).split(",").map((x) => num(x, "pick") - 1) : [0];
    const dir = join(KEEP, "freesound");
    mkdirSync(dir, { recursive: true });
    const lines: string[] = [];
    for (const i of pick) {
      const x = list[i];
      if (!x) throw new Error(`no sound ${i + 1} in the results`);
      const url = x.previews?.["preview-hq-mp3"];
      if (!url) throw new Error(`${x.name}: no preview to download`);
      const r = await fetch(url, { headers: { Authorization: `Token ${key}` } });
      if (!r.ok) throw new Error(`${x.name}: download failed (${r.status})`);
      const file = join(dir, `${x.id} ${x.name.replace(/[\\/:*?"<>|]+/g, "_").replace(/\.(wav|aiff?|flac|mp3|ogg)$/i, "")}.mp3`);
      writeFileSync(file, Buffer.from(await r.arrayBuffer()));
      const project = String(a.flags.import);
      const done = await run(["import", project, file, ...(a.flags.track ? ["--track", String(a.flags.track)] : []), ...(a.flags.at ? ["--at", String(a.flags.at)] : []), "--agent", agent]);
      lines.push(done);
      // Its tempo and key from Freesound's own analysis: Warp to the project's tempo, and into its key (as sounds --import).
      const id = /#([\w-]+)/.exec(done)?.[1], pm = (await openKept(project)).model, proj = pm.bpm(), sc = pm.scale();
      if (id && !a.flags["no-warp"] && x.duration >= 1) {
        const tempoOff = !!x.bpm && Math.abs(x.bpm - proj) >= 0.5 && (x.loopable || x.duration >= 4);
        let shift = 0;
        const ls = x.tonality ? parseScale(x.tonality) : null;
        if (sc && ls && !a.flags["no-key"]) shift = keyShift(ls, sc);
        if (tempoOff || shift) lines.push(await run(["warp", project, `#${id}`, "on", "--bpm", String(tempoOff ? x.bpm : proj), ...(shift ? ["--transpose", String(shift)] : []), "--agent", agent]));
      }
      const credit = `Freesound: "${x.name}" by ${x.username}, ${x.license} (${fsLicense(x.license)}), ${x.url}`;
      await run(["brief", project, "--add", credit, "--agent", agent]);
      const o = await openKept(project);
      appendFileSync(join(o.dir, "Credits.txt"), `${credit}\n`);
      lines.push(`credit kept in the project's Notes and Credits.txt: ${credit}`);
    }
    return lines.join("\n");
  }
  if (asJson) return JSON.stringify({ count: found.count, sounds: list.map((x, i) => ({ n: i + 1, ...x, licenseInWords: fsLicense(x.license) })) }, null, 2);
  return [...list.map((x, i) => `${i + 1} ${x.name}  ${x.duration?.toFixed(1)} s${x.bpm ? `  ${x.bpm} BPM` : ""}${x.tonality ? `  ${x.tonality}` : ""}${x.loopable ? "  loop" : ""}  by ${x.username}  ${fsLicense(x.license)}  ${x.url}`),
    `${list.length} of ${found.count} (Freesound; --import <project> --pick n brings one in with its credit)`].join("\n");
}

/**
 * A plug-in's own presets (Leo 2026-11-28, rec 6): listed (`want` null; `words` narrow it) or one loaded
 * by its name or number, its settings then saved into the project as the app's Load Preset does.
 */
async function pluginPresets(o: Open, t: Track, s: FxSlot, want: string | null, words: string): Promise<string> {
  if (!hostBin()) throw new Error("no plug-in host: cmake --build build-bridge --target daw-bridge-headless");
  const { ws, close } = await openHost(undefined, { turn: takesTurns(s) });
  try {
    const id = `presets:${t.id}`;
    ws.send({ t: "chain", track: id, trackName: `${t.name} (presets)`, project: o.project, projectName: o.name, rate: 48000,
      slots: [{ key: s.key, plugin: s.plugin, bypass: true, by: s.by, params: s.params, state: slotState(o, s) }] });
    for (;;) {
      const c = await ws.next((x: { t: string; track?: string }) => (x.t === "chain" && x.track === id) || x.t === "error", false, 120_000);
      if (c.t === "error") throw new Error(`${s.name}: ${c.message ?? c.code}`);
      const st = c.slots?.[0]?.status;
      if (st === "ok") break;
      if (st && st !== "loading") throw new Error(`${s.name} didn't load here (${st})`);
    }
    ws.send({ t: "presets", track: id, key: s.key });
    const list: { name: string; folder?: string }[] = (await ws.next((x: { t: string; track?: string }) => x.t === "presets" && x.track === id, false, 30_000)).list ?? [];
    const label = (p: { name: string; folder?: string }) => (p.folder ? `${p.folder}/${p.name}` : p.name);
    if (want === null) {
      const w = words.toLowerCase().split(/\s+/).filter(Boolean);
      const shown = list.map((p, i) => ({ p, i })).filter(({ p }) => w.every((x) => label(p).toLowerCase().includes(x)));
      o.readOnly = true;
      return shown.slice(0, 200).map(({ p, i }) => `${i + 1} ${label(p)}`).join("\n") || `${s.name} lists no presets${w.length ? " with those words" : ""}`;
    }
    const i = /^\d+$/.test(want) ? Number(want) - 1 : list.findIndex((p) => p.name.toLowerCase() === want.toLowerCase() || label(p).toLowerCase() === want.toLowerCase());
    const j = i >= 0 ? i : list.findIndex((p) => label(p).toLowerCase().includes(want.toLowerCase()));
    if (j < 0 || !list[j]) {
      // A sound from its mapped library files (togeda library map): only its own browser loads those.
      const lib = existsSync(libFile(s.plugin)) ? (JSON.parse(readFileSync(libFile(s.plugin), "utf8")) as Library) : null;
      const hit = lib?.entries.find((e) => e.source === "files" && e.name.toLowerCase().includes(want.toLowerCase()));
      if (hit) throw new Error(/spectrasonics/i.test(s.vendor) ? `"${hit.name}" is in ${s.name}'s library files: fx … patch ${t.fx.indexOf(s) + 1} "${hit.name}" loads it` : `${s.name} loads "${hit.name}" only from its own browser (${hit.folder}): ask the person to pick it there`);
      throw new Error(`${s.name} has no preset "${want}" (fx … presets ${t.fx.indexOf(s) + 1} lists them)`);
    }
    ws.send({ t: "loadPreset", track: id, key: s.key, i: j });
    const r = await ws.next((x: { t: string; track?: string }) => (x.t === "presetLoaded" && x.track === id) || x.t === "error", false, 30_000);
    if (r.t === "error") throw new Error(r.message ?? `${s.name} didn't load that preset`);
    o.model.setFxState(t.id, s.key, s.plugin, r.data, r.params ?? []);
    for (const pr of (r.params ?? []) as { id: string; v: number }[]) if (typeof pr.v === "number") o.model.setFxParam(t.id, s.key, pr.id, pr.v);
    ws.send({ t: "unchain", track: id });
    return `${s.name}: preset ${label(list[j])} loaded`;
  } finally {
    await close();
  }
}

/** A slot's saved settings now: the project's, else the plug-in's own default read through the host. */
async function currentState(o: Open, t: Track, s: FxSlot): Promise<{ data: string; params: (FxParamInfo & { v: number })[] }> {
  const have = slotState(o, s);
  if (have) return { data: have, params: (s.info ?? []).map((p) => ({ ...p, v: s.params[p.id] ?? 0 })) };
  if (!hostBin()) throw new Error(NO_HOST);
  const { ws, close } = await openHost(undefined, { turn: takesTurns(s) });
  try {
    const id = `state:${t.id}`;
    ws.send({ t: "chain", track: id, trackName: `${t.name} (settings)`, project: o.project, projectName: o.name, rate: 48000, slots: [{ key: s.key, plugin: s.plugin, bypass: true, by: s.by, params: s.params, state: null }] });
    for (;;) {
      const c = await ws.next((x: { t: string; track?: string }) => (x.t === "chain" && x.track === id) || x.t === "error", false, 120_000);
      if (c.t === "error") throw new Error(`${s.name}: ${c.message ?? c.code}`);
      const st = c.slots?.[0]?.status;
      if (st === "ok") break;
      if (st && st !== "loading") throw new Error(`${s.name} didn't load here (${st})`);
    }
    ws.send({ t: "state", track: id, key: s.key });
    const st = await ws.next((x: { t: string; key?: string; track?: string }) => x.t === "state" && x.track === id && x.key === s.key, false, 30_000);
    ws.send({ t: "unchain", track: id });
    return { data: st.data, params: st.params ?? [] };
  } finally { await close(); }
}

/**
 * A Spectrasonics plug-in's saved settings (an AU's ClassInfo: a property list whose data0 is the plug-in's own
 * XML) with one element changed: `edit` gets the XML and gives it back. Through plutil, so Mac only, as the
 * plug-ins are. Kept by hash in the project when large, as the app keeps them.
 */
function editSpectrasonicsState(o: Open, t: Track, s: FxSlot, state: { data: string; params: (FxParamInfo & { v: number })[] }, edit: (xml: string) => string) {
  const dir = mkdtempSync(join(tmpdir(), "togeda-state-")), bin = join(dir, "s.plist");
  try {
    writeFileSync(bin, Buffer.from(state.data, "base64"));
    const xmlPlist = execFileSync("plutil", ["-convert", "xml1", "-o", "-", bin], { encoding: "utf8", maxBuffer: 64 << 20 });
    const m = /(<key>data0<\/key>\s*<data>)([\s\S]*?)(<\/data>)/.exec(xmlPlist);
    if (!m) throw new Error(`${s.name}: its saved settings aren't the kind Togeda can change (no data0)`);
    const xml = Buffer.from(m[2].replace(/\s+/g, ""), "base64").toString("utf8");
    const next = edit(xml);
    writeFileSync(join(dir, "x.plist"), xmlPlist.slice(0, m.index) + m[1] + Buffer.from(next, "utf8").toString("base64") + m[3] + xmlPlist.slice(m.index + m[0].length));
    execFileSync("plutil", ["-convert", "binary1", "-o", bin, join(dir, "x.plist")]);
    const bytes = readFileSync(bin), b64 = bytes.toString("base64");
    if (b64.length <= MAX_FX_STATE) o.model.setFxState(t.id, s.key, s.plugin, b64, state.params);
    else { const hash = createHash("sha256").update(bytes).digest("hex"); o.parts.plugins.set(hash, b64); o.model.setFxStateHash(t.id, s.key, s.plugin, hash, state.params); }
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

/**
 * `fx <p> <track> patch <n> [<name>] [--search words] [--category … --mood … …] [--list n] [--part 1-8]`: a
 * Spectrasonics patch (Omnisphere, Keyscape, Trilian) from the person's own library files on this Mac into that
 * insert's part (1 by default; a multi's other parts as they were): by its name, else the best match of the
 * filters and words in the mapped library (togeda library map <plug-in>); --list shows the first n instead.
 * Leo 2026-11-28, "load from your Omnisphere library", "load all patches", "by category and filters too?".
 */
async function spectrasonicsLoad(o: Open, t: Track, s: FxSlot, name: string, a: Args): Promise<string> {
  const product = ["Omnisphere", "Keyscape", "Trilian"].find((p) => s.name.toLowerCase().includes(p.toLowerCase()));
  if (!product || !/spectrasonics/i.test(s.vendor)) throw new Error(`${s.name}: patches load only into Spectrasonics plug-ins (Omnisphere, Keyscape, Trilian)`);
  const filters = filterFlags(a), search = typeof a.flags.search === "string" ? a.flags.search.split(/\s+/) : [];
  let pick = name;
  if (!name || Object.keys(filters).length || search.length || a.flags.list) {
    const lib = mappedLibrary(product);
    if (!lib) throw new Error(`togeda library map ${product} first (filters and search use the map)`);
    const hits = libFind(lib.entries.filter((e) => e.kind !== "multi"), filters, [...(name ? name.split(/\s+/) : []), ...search]);
    if (a.flags.list !== undefined) { o.readOnly = true; const n = a.flags.list === true ? 20 : num(a.flags.list, "list"); return [...hits.slice(0, n).map((e, i) => `${i + 1} ${entryLine(e)}`), `${hits.length} found`].join("\n"); }
    if (!hits.length) throw new Error(`no ${product} patch with those filters and words (library find ${product} … shows what there is)`);
    pick = hits[0].name;
  }
  const patch = spectrasonicsPatch(product, pick);
  if (!patch) throw new Error(`no ${product} patch "${pick}" in this Mac's library files`);
  const part = a.flags.part !== undefined ? Math.round(num(a.flags.part, "part")) : 1;
  if (part < 1 || part > 8) throw new Error("--part is 1 to 8");
  const state = await currentState(o, t, s);
  editSpectrasonicsState(o, t, s, state, (xml) => {
    // The multi's parts are its <SynthEngine> elements in order; part n's is swapped for the patch's.
    let at = -1;
    for (let k = 0; k < part; k++) { at = xml.indexOf("<SynthEngine", at + 1); if (at < 0) throw new Error(`${s.name}'s settings have no part ${part}`); }
    const end = xml.indexOf("</SynthEngine>", at);
    return xml.slice(0, at) + patch.engine + xml.slice(end + "</SynthEngine>".length);
  });
  return `${s.name} part ${part}: ${patch.name}  [${patch.folder}]`;
}

/** Omnisphere's values as its files keep them: a 32-bit float's bits in hex ("3f800000" is 1), "0" for 0. */
const omniHex = (v: number) => { if (v === 0) return "0"; const b = Buffer.alloc(4); b.writeFloatBE(v); return b.toString("hex").replace(/^0+(?=.)/, ""); };

/**
 * Where an Omnisphere effects rack sits in its saved XML: a part's own rack (`part`, the default), one of its
 * four layers' (`layer:a`-`layer:d`), an Aux's (`aux:1`-`aux:4`) or the Master's. Gives the rack's inside's
 * start and end.
 */
function omniRack(xml: string, to: string, part: number): { a: number; b: number } {
  const inner = (open: string, close: string, from = 0, until = xml.length) => {
    const i = xml.indexOf(open, from);
    if (i < 0 || i > until) throw new Error(`no ${to} effects rack in these settings`);
    const a = xml.indexOf(">", i) + 1, b = xml.indexOf(close, a);
    return { a, b };
  };
  const t = to.toLowerCase();
  if (t === "master") return inner("<MEffRack", "</MEffRack>");
  const aux = /^aux:?([1-4])$/.exec(t);
  if (aux) return inner(`<AEffRack${Number(aux[1]) - 1}`, `</AEffRack${Number(aux[1]) - 1}>`);
  let at = -1;
  for (let k = 0; k < part; k++) { at = xml.indexOf("<SynthEngine", at + 1); if (at < 0) throw new Error(`no part ${part}`); }
  const end = xml.indexOf("</SynthEngine>", at);
  const layer = /^layer:?([a-d])$/.exec(t);
  if (layer) {
    let v = at;
    for (let k = 0; k <= "abcd".indexOf(layer[1]); k++) { v = xml.indexOf("<VOICE", v + 1); if (v < 0 || v > end) throw new Error(`part ${part} has no layer ${layer[1].toUpperCase()}`); }
    return inner("<EFFRACK", "</EFFRACK>", v, xml.indexOf("</VOICE>", v));
  }
  if (t !== "part") throw new Error("--to part | layer:a-d | aux:1-4 | master");
  return inner("<EFFRACK", "</EFFRACK>", xml.lastIndexOf("</VOICE>", end), end);
}

/**
 * `fx <p> <track> fxrack <n> <rack preset> [--to …] [--part n]`: one of Omnisphere's FX rack presets (its library's
 * Racks) onto a part, layer, Aux or the Master; `fx … effect <n> <effect> [--preset <name>] [--slot 1-4] [--to …]
 * [--part n] [--set P3=0.4,P5=0.2] [--off]`: one unit (PRO-Verb, Vintage British Desk…) into a slot, from its own
 * preset or its default, with settings by number (0-1): the library files don't name them; --off empties the slot.
 * Read from the person's own library files and written into the saved state, as patches are.
 */
async function omnisphereFx(o: Open, t: Track, s: FxSlot, action: "fxrack" | "effect", name: string, a: Args): Promise<string> {
  if (!/omnisphere/i.test(s.name) || !/spectrasonics/i.test(s.vendor)) throw new Error(`${s.name}: Omnisphere's effects only go into Omnisphere`);
  const to = typeof a.flags.to === "string" ? a.flags.to : "part", part = a.flags.part !== undefined ? Math.round(num(a.flags.part, "part")) : 1;
  let mods: string[] = [], said = "";
  if (action === "fxrack") {
    if (!name) throw new Error("fx … fxrack <n> <rack preset name> (library find Omnisphere --kind rack lists them)");
    const r = spectrasonicsFx("Omnisphere", "rack", name);
    if (!r) throw new Error(`no Omnisphere FX rack "${name}" in this Mac's library files`);
    mods = r.modules; said = `rack ${r.name} [${r.folder}]`;
  } else if (!a.flags.off) {
    if (!name) throw new Error("fx … effect <n> <effect name> [--preset …] (library filters Omnisphere --filter library lists the effects)");
    const r = spectrasonicsFx("Omnisphere", "effect", typeof a.flags.preset === "string" ? a.flags.preset : "Default Preset", name) ?? spectrasonicsFx("Omnisphere", "effect", "", name);
    if (!r) throw new Error(`no Omnisphere effect "${name}" in this Mac's library files`);
    mods = r.modules.slice(0, 1); said = `${r.folder} ${r.name}`;
  }
  const sets = typeof a.flags.set === "string" ? a.flags.set.split(",").map((x) => x.split("=")).map(([k, v]) => [k.trim().toUpperCase(), Math.max(0, Math.min(1, Number(v)))] as const) : [];
  if (sets.some(([k, v]) => !/^P\d+$/.test(k) || !Number.isFinite(v))) throw new Error("--set P<n>=<0-1>, for example --set P3=0.4");
  const state = await currentState(o, t, s);
  let before: string[] = [];
  editSpectrasonicsState(o, t, s, state, (xml) => {
    const r = omniRack(xml, to, part);
    const have = [...xml.slice(r.a, r.b).matchAll(/<EFFMODULE\b[\s\S]*?<\/EFFMODULE>/g)].map((x) => x[0]);
    before = have.map((x) => /Type="([^"]*)"/.exec(x)?.[1] ?? "?");
    const empty = (have[0] ?? "").replace(/Type="[^"]*"/, 'Type="No Effect"').replace(/ P(\d+)="[^"]*"/g, ' P$1="0"').replace(/Active="[^"]*"/, 'Active="0"');
    let next: string[];
    if (action === "fxrack") next = have.map((_, i) => mods[i] ?? empty);
    else {
      const slot = a.flags.slot !== undefined ? Math.round(num(a.flags.slot, "slot")) - 1 : Math.max(0, before.indexOf("No Effect"));
      if (slot < 0 || slot >= have.length) throw new Error(`--slot is 1 to ${have.length}`);
      let unit = a.flags.off ? empty : mods[0] ?? have[slot];
      if (!a.flags.off && !mods.length) unit = have[slot];
      for (const [k, v] of sets) unit = new RegExp(` ${k}="`).test(unit) ? unit.replace(new RegExp(` ${k}="[^"]*"`), ` ${k}="${omniHex(v)}"`) : unit;
      next = have.map((x, i) => (i === slot ? unit : x));
      said = `${said || "slot"} in slot ${slot + 1}${sets.length ? ` (${sets.map(([k, v]) => `${k}=${v}`).join(", ")})` : ""}`;
    }
    return xml.slice(0, r.a) + next.join(" ") + xml.slice(r.b);
  });
  return `${s.name} ${to === "part" ? `part ${part}` : to}: ${action === "effect" && a.flags.off ? "slot emptied" : said} (was: ${before.join(", ")})`;
}

/** A section's time, as the app has it: the last one ends at the project's end, on a whole bar. */
function sectionSpan(o: Open, key: string) {
  const m = o.model, sec = m.sections().find((x) => x.key === key), mk = m.markers().find((x) => x.id === key);
  if (!sec || !mk) return null;
  const e = Number.isFinite(sec.end) ? sec.end : m.tempoMap().tickOfBar(Math.ceil(m.tempoMap().barAt(Math.max(m.songEndTick(), sec.start + 1)) - 1e-9));
  return e > sec.start ? { s: sec.start, e, m: mk } : null;
}

/**
 * EQ match (Leo 2026-11-28, compare 5): the octave bands where the mix differs from the reference by 2 dB or
 * more (62 Hz to 8 kHz; the sub and air left to taste), each moved half the way, at most 6 dB, on an
 * AUNBandEQ (its parameters: Bypass 1000+n, Type 2000+n, Frequency 3000+n 10-23,520 Hz, Gain 4000+n -96 to
 * 24 dB, Bandwidth 5000+n 0.05-5 octaves, all linear 0-1; types 0 bell, 7 low shelf, 8 high shelf).
 */
async function eqMatch(o: Open, a: Args): Promise<string> {
  if (process.platform !== "darwin") throw new Error("match uses Apple's AUNBandEQ: a Mac only for now");
  const ref = a.pos[0];
  if (!ref) throw new Error("match <project> <reference.wav>");
  const c = await compare(o, [ref], rangeOf(a));
  const moves = c.bands.filter((b) => b.difference !== null && Math.abs(b.difference) >= 2 && b.hz >= 60 && b.hz <= 8500)
    .sort((x, y) => Math.abs(y.difference!) - Math.abs(x.difference!)).slice(0, 6).sort((x, y) => x.hz - y.hz)
    .map((b) => ({ hz: b.hz, gain: Math.max(-6, Math.min(6, r1(-b.difference! / 2))) }));
  if (!moves.length) return `already within 2 dB of ${basename(ref)} in every band from 62 Hz to 8 kHz: no EQ added`;
  const m = o.model, target = typeof a.flags.track === "string" && a.flags.track.toLowerCase() !== "main" ? track(o, a.flags.track) : m.masterTrack();
  if (!target) throw new Error("no Main to put it on");
  const eq = findPlugin("AU:aufx:nbeq:appl"), key = newKey();
  m.addFx(target.id, { key, plugin: eq.id, name: eq.name, vendor: eq.vendor, format: eq.format }, true);
  const lin = (v: number, lo: number, hi: number) => Math.max(0, Math.min(1, (v - lo) / (hi - lo)));
  moves.forEach((mv, i) => {
    const shelf = mv.hz < 70 ? 7 : mv.hz >= 8000 ? 8 : 0;
    m.setFxParam(target.id, key, String(1000 + i), 0);
    m.setFxParam(target.id, key, String(2000 + i), shelf / 10);
    m.setFxParam(target.id, key, String(3000 + i), lin(mv.hz, 10, 23520));
    m.setFxParam(target.id, key, String(4000 + i), lin(mv.gain, -96, 24));
    m.setFxParam(target.id, key, String(5000 + i), lin(1, 0.05, 5));
  });
  // The bands not used stay off.
  for (let i = moves.length; i < 16; i++) m.setFxParam(target.id, key, String(1000 + i), 1);
  return [`EQ match to ${basename(ref)} on ${target.name} (AUNBandEQ):`, ...moves.map((mv) => `  ${mv.gain > 0 ? "+" : ""}${mv.gain} dB ${mv.hz < 70 ? "low shelf" : mv.hz >= 8000 ? "high shelf" : "bell, 1 octave"} at ${hzText(mv.hz)}`),
    `then: togeda compare ${JSON.stringify(o.dir)} ${JSON.stringify(ref)} (or compare --before) to see it closer; Revert takes it out`].join("\n");
}

/** A WAV (24-bit stereo, 48 kHz) from planar samples. */
function wav24(path: string, l: Float32Array, r: Float32Array) {
  const n = l.length, b = Buffer.alloc(44 + n * 6);
  b.write("RIFF", 0); b.writeUInt32LE(36 + n * 6, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(2, 22);
  b.writeUInt32LE(48000, 24); b.writeUInt32LE(48000 * 6, 28); b.writeUInt16LE(6, 32); b.writeUInt16LE(24, 34); b.write("data", 36); b.writeUInt32LE(n * 6, 40);
  for (let i = 0; i < n; i++) for (const [c, x] of [[0, l[i]], [1, r[i]]] as const) b.writeIntLE(Math.round(Math.max(-1, Math.min(1, x)) * 8388607), 44 + i * 6 + c * 3, 3);
  writeFileSync(path, b);
}
/**
 * Level-matched A/B (Leo 2026-11-28, compare 6): the mix's stretch (the bars given, else its loudest
 * --seconds) and the reference's loudest stretch of the same length, each brought to -16 LUFS, then
 * A, B, A, B with half a second between, as one WAV, plus A and B apart.
 */
async function abClips(o: Open, a: Args): Promise<string> {
  const ref = a.pos[0] ? home(a.pos[0]) : "";
  if (!ref || !existsSync(ref)) throw new Error("ab <project> <reference.wav>");
  const dir = mkdtempSync(join(tmpdir(), "togeda-ab-")), mix = join(dir, "mix.wav");
  const ranged = !!(a.flags.from || a.flags.to);
  await bounce(o, { out: mix, tail: 0, tailGiven: ranged, ...rangeOf(a), stems: false, heard: false, dry: false, app: false });
  const read = (f: string) => { const { channels: [l, r = l] } = decodeF32(f, join(dir, `${basename(f)}.f32`)); return { l, r }; };
  const A0 = read(mix), B0 = read(ref);
  const secs = a.flags.seconds ? num(a.flags.seconds, "seconds") : 10, n = ranged ? A0.l.length : Math.min(A0.l.length, Math.round(secs * 48000));
  // The loudest stretch: the window of n frames with the most energy (in 0.1 s steps).
  const loudest = (x: { l: Float32Array; r: Float32Array }, len: number) => {
    const step = 4800, e: number[] = [];
    for (let i = 0; i + step <= x.l.length; i += step) { let s2 = 0; for (let k = i; k < i + step; k++) s2 += x.l[k] * x.l[k] + x.r[k] * x.r[k]; e.push(s2); }
    const w = Math.max(1, Math.floor(len / step));
    let best = 0, bestE = -1, run2 = e.slice(0, w).reduce((p, q) => p + q, 0);
    for (let i = 0; i + w <= e.length; i++) { if (i) run2 += e[i + w - 1] - e[i - 1]; if (run2 > bestE) bestE = run2, best = i; }
    const at = best * step;
    return { l: x.l.slice(at, at + len), r: x.r.slice(at, at + len) };
  };
  const A = ranged ? { l: A0.l.slice(0, n), r: A0.r.slice(0, n) } : loudest(A0, n), B = loudest(B0, Math.min(n, B0.l.length));
  // Each to -16 LUFS (its integrated loudness from togeda-render).
  const lufsOf = (x: { l: Float32Array; r: Float32Array }, name: string) => { const f = join(dir, name); wav24(f, x.l, x.r); return renderJson<{ lufs: number }>(["analyze-wav", f]).lufs; };
  const la = lufsOf(A, "a.wav"), lb = lufsOf(B, "b.wav"), ga = 10 ** ((-16 - la) / 20), gb = 10 ** ((-16 - lb) / 20);
  const scale = (x: { l: Float32Array; r: Float32Array }, g: number) => ({ l: x.l.map((v) => v * g), r: x.r.map((v) => v * g) });
  const As = scale(A, ga), Bs = scale(B, gb), gap = new Float32Array(24000);
  const seq = [As, Bs, As, Bs], total = seq.reduce((t, x) => t + x.l.length + gap.length, 0), L = new Float32Array(total), R = new Float32Array(total);
  let at = 0;
  for (const x of seq) { L.set(x.l, at); R.set(x.r, at); at += x.l.length + gap.length; }
  const outDir = join(o.dir, "Bounced Files");
  mkdirSync(outDir, { recursive: true });
  const out = a.flags.out ? resolve(String(a.flags.out)) : join(outDir, `${o.name} - AB with ${basename(ref).replace(/\.[^.]+$/, "")}.wav`);
  wav24(out, L, R);
  wav24(out.replace(/\.wav$/, " - A.wav"), As.l, As.r);
  wav24(out.replace(/\.wav$/, " - B.wav"), Bs.l, Bs.r);
  rmSync(dir, { recursive: true, force: true });
  let clip = 0;
  for (const x of [As.l, As.r, Bs.l, Bs.r]) for (let i = 0; i < x.length; i++) if (Math.abs(x[i]) > clip) clip = Math.abs(x[i]);
  return JSON.stringify({ file: out, order: "A (yours), B (reference), A, B", seconds: r1(A.l.length / 48000), loudness: { mixWas: la, referenceWas: lb, both: -16 },
    ...(clip > 1 ? { note: "a quieter part was raised past full scale and clipped: try --seconds or other bars" } : {}) }, null, 2);
}

/** togeda similar's answer: the reference against every audio file under the folders (your sound places by default). */
async function similarText(ref: string, a: Args, asJson: boolean): Promise<string> {
  const ins = a.flags.in ? [String(a.flags.in)] : [];
  for (let i = 0; i < process.argv.length; i++) if (process.argv[i] === "--in" && process.argv[i + 1] && !ins.includes(process.argv[i + 1])) ins.push(process.argv[i + 1]);
  const roots = ins.length ? ins.map((x) => home(x)) : [...soundRoots(), join(KEEP, "freesound")].filter((d) => existsSync(d));
  const files = audioUnder(roots, AUDIO_EXT).filter((f) => f !== ref);
  const t0 = Date.now();
  const feats = await featuresFor([ref, ...files], renderBin(), (d, n) => { if (n > 50 && d % 50 === 0) process.stderr.write(`\rreading ${d}/${n} files…${d === n ? "\n" : ""}`); });
  const rf = feats.get(ref);
  if (!rf) throw new Error(`can't read ${ref}`);
  feats.delete(ref);
  const by = String(a.flags.by ?? "all") as By;
  if (!["all", "timbre", "rhythm", "harmony"].includes(by)) throw new Error("--by timbre, rhythm or harmony");
  const ranked = rank(rf, feats, by).slice(0, a.flags.max ? num(a.flags.max, "max") : 20);
  if (asJson) return JSON.stringify({ reference: ref, compared: feats.size, by, closest: ranked }, null, 2);
  return [`closest to ${basename(ref)} by ${by} (of ${feats.size} files, ${((Date.now() - t0) / 1000).toFixed(1)} s):`,
    ...ranked.map((r, i) => `${String(i + 1).padStart(3)}  ${r.distance.toFixed(2)}  ${by === "all" ? `(${Object.entries(r.parts).map(([k, v]) => `${k} ${v}`).join(", ")})  ` : ""}${r.file.replace(homedir(), "~")}`)].join("\n");
}

/** export --m4a (afconvert, the Mac's AAC encoder) or --dawproject (dawproject/write.ts, the audio decoded by togeda-render). */
async function exportAs(o: Open, a: Args): Promise<string> {
  if (a.flags.m4a) {
    if (process.platform !== "darwin") throw new Error("export --m4a uses the Mac's own AAC encoder (afconvert); on this computer bounce a WAV instead");
    const wav = join(o.dir, "Bounced Files", ".render", "for-m4a.wav");
    const r = await bounce(o, { out: wav, tail: 0, tailGiven: false, ...rangeOf(a), stems: false, heard: false, dry: false, app: false });
    const out = a.pos[0] ? resolve(a.pos[0]) : join(o.dir, "Bounced Files", `${o.name} - mix.m4a`);
    execFileSync("/usr/bin/afconvert", ["-f", "m4af", "-d", "aac", "-b", "256000", wav, out]);
    rmSync(wav, { force: true });
    return JSON.stringify({ file: out, lufs: (r as { lufs?: number }).lufs, kbps: 256 }, null, 2);
  }
  if (a.flags.dawproject) {
    const { writeDawproject } = await import("../../src/arrange/dawproject/write");
    const files = audioFiles(o), tmp = mkdtempSync(join(tmpdir(), "togeda-dawproject-")), pcm = new Map<string, { channels: Float32Array[]; frames: number }>();
    try {
      for (const [hash, path] of files) {
        pcm.set(hash, decodeF32(path, join(tmp, `${hash}.f32`)));
      }
      const names = new Map(o.model.files().map((f) => [f.hash, f.name]));
      const r = writeDawproject(o.model, { title: o.name, audio: (h) => pcm.get(h), audioName: (h) => names.get(h), format: "int24", app: "Togeda (headless)", fxState: (h) => o.parts.plugins.get(h) });
      const out = a.pos[0] ? resolve(a.pos[0]) : join(o.dir, "Bounced Files", `${o.name}.dawproject`);
      writeFileSync(out, Buffer.from(await r.blob.arrayBuffer()));
      return JSON.stringify({ file: out, audioFiles: r.files, plugins: r.plugins, automationLanes: r.lanes, report: r.report }, null, 2);
    } finally { rmSync(tmp, { recursive: true, force: true }); }
  }
  throw new Error("export: --m4a or --dawproject");
}

/**
 * A lane's target from what an agent writes: vol, pan, or a plug-in
 * parameter as "<plug-in>/<parameter>" (the plug-in by number, name or key;
 * the parameter by id or name, as `fx <p> <track> show <n>` lists them).
 */
function autoTarget(t: Track, spec: string): string {
  if (spec === "vol" || spec === "pan") return spec;
  if (spec.startsWith("fx:")) return spec;
  const cut = spec.lastIndexOf("/");
  if (cut < 0) throw new Error(`auto: vol, pan or <plug-in>/<parameter> (like "1/gain"); ${t.name}'s plug-ins: ${t.fx.map((f, i) => `${i + 1} ${f.name}`).join(", ") || "none"}`);
  const s = slot(t, spec.slice(0, cut));
  const want = spec.slice(cut + 1), info = s.info?.find((p) => p.id === want || p.name.toLowerCase() === want.toLowerCase());
  if (!info && !(want in s.params) && s.info?.length) throw new Error(`${s.name} has no parameter ${want}; see fx <p> ${t.name} show ${t.fx.indexOf(s) + 1}`);
  return fxTarget(s.key, info?.id ?? want);
}
/**
 * Ready-made automation shapes (Leo 2026-11-28, electronic rec 8), written over --from..--to (bars) in one
 * edit, replacing what the lane had there:
 * - duck: a sidechain pump every --every (default 1/4: each beat): down to --low at the hit, back to --high
 *   by 60% of the step, as a compressor keyed from a kick. Volume: --depth dB (default 8) under the fader.
 * - ramp: --start to --end across the range (a riser, a filter opening over 8 bars).
 * - sine, triangle, saw, square: an LFO between --low and --high, one cycle every --every.
 * Values in the lane's own units: dB for vol, -1..1 for pan, 0..1 for a plug-in parameter; --low and --high
 * default to the control's value now and a --depth under it (8 dB, 0.5 of a parameter).
 */
function autoShape(o: Open, node: string, trackKey: string, target: string, f: Record<string, string | boolean>) {
  const m = o.model, shape = String(f.shape);
  if (!f.from || !f.to) throw new Error("--shape needs --from <bar> --to <bar>");
  const s = tick(o, String(f.from)), e = tick(o, String(f.to));
  if (e <= s) throw new Error("--to comes after --from");
  const fx = parseFxTarget(target), tr = trackKey === "master" ? m.masterTrack() : m.track(node);
  const now = target === "vol" ? (trackKey === "master" ? m.master().volumeDb : tr?.volumeDb ?? 0) : target === "pan" ? tr?.pan ?? 0
    : fx ? tr?.fx.find((x) => x.key === fx.slot)?.params[fx.param] ?? 0.5 : 0;
  const depth = f.depth !== undefined ? num(f.depth, "depth") : target === "vol" ? 8 : target === "pan" ? 1 : 0.5;
  const high = f.high !== undefined ? num(f.high, "high") : now;
  const low = f.low !== undefined ? num(f.low, "low") : target === "vol" ? now - depth : target === "pan" ? now - depth : Math.max(0, now - depth);
  const every = (() => {
    const w = String(f.every ?? (shape === "duck" ? "1/4" : "1"));
    const [a, b] = w.split("/").map(Number);
    if (!(a > 0) || (b !== undefined && !(b > 0))) throw new Error(`--every: a note length like 1/4, 1/8, 1 (a bar) or 2 (bars), not ${w}`);
    return (b ? (a / b) * PPQ * 4 : a * m.ticksPerBar());
  })();
  const pts: { tick: number; v: number }[] = [];
  const at = (t: number, v: number) => { if (t >= s && t <= e) pts.push({ tick: Math.round(t), v }); };
  if (shape === "ramp") {
    const a0 = f.start !== undefined ? num(f.start, "start") : low, z = f.end !== undefined ? num(f.end, "end") : high;
    at(s, a0); at(e, z);
  } else if (shape === "duck") {
    for (let t = s; t < e; t += every) { at(t, low); at(t + every * 0.25, low + (high - low) * 0.7); at(t + every * 0.6, high); }
    at(e, high);
  } else if (["sine", "triangle", "saw", "square"].includes(shape)) {
    for (let t = s; t < e; t += every) {
      const end = Math.min(e, t + every) - 1;
      if (shape === "saw") { at(t, low); at(end, high); }
      else if (shape === "square") { at(t, high); at(t + every / 2 - 1, high); at(t + every / 2, low); at(end, low); }
      else if (shape === "triangle") { at(t, low); at(t + every / 2, high); }
      else for (let k = 0; k < 8; k++) at(t + (k / 8) * every, low + (high - low) * (0.5 - 0.5 * Math.cos((2 * Math.PI * k) / 8)));
    }
    at(e, low);
  } else throw new Error("--shape duck, ramp, sine, triangle, saw or square");
  pts.sort((x, y) => x.tick - y.tick);
  const lane = m.autoLane(node, target);
  const remove = (lane?.pts ?? []).filter((p) => p.tick >= s && p.tick <= e).map((p) => p.id);
  // Points at the same tick go in order (sub), so a square's edge is a jump.
  const put = pts.map((p, i) => ({ tick: p.tick, v: p.v, sub: i && pts[i - 1].tick === p.tick ? 1 : 0 }));
  if (!m.editAuto(node, target, { remove, put, range: [s, e] })) throw new Error("the track is protected, or too many points");
}
/** A lane's name for agents: vol, pan, or "<plug-in>/<parameter name>". */
function autoName(t: Track, target: string): string {
  const x = parseFxTarget(target);
  if (!x) return target;
  const s = t.fx.find((f) => f.key === x.slot);
  return `${s?.name ?? "(removed plug-in)"}/${s?.info?.find((p) => p.id === x.param)?.name ?? x.param}`;
}

// ---------- What changed (diff, --dry-run, --json) ----------

type Data = ReturnType<typeof data>;
type Change = { kind: "added" | "removed" | "changed"; what: string; from?: unknown; to?: unknown };

/** What differs between two looks at a project, as short facts ("tone: volumeDb 0 → -6"). */
function changes(a: Data, b: Data): Change[] {
  const out: Change[] = [];
  const same = (x: unknown, y: unknown) => JSON.stringify(x) === JSON.stringify(y);
  const field = (what: string, x: unknown, y: unknown) => { if (!same(x, y)) out.push({ kind: "changed", what, from: x, to: y }); };
  field("name", a.name, b.name); field("bpm", a.bpm, b.bpm); field("signature", a.sig, b.sig); field("Main volumeDb", a.main.volumeDb, b.main.volumeDb);
  const byKey = <T,>(list: T[], key: (x: T) => string) => new Map(list.map((x) => [key(x), x]));
  const secA = byKey(a.sections, (x) => x.at), secB = byKey(b.sections, (x) => x.at);
  for (const [k, x] of secA) if (!secB.has(k)) out.push({ kind: "removed", what: `section ${x.name} at ${k}` });
  for (const [k, x] of secB) if (!secA.has(k)) out.push({ kind: "added", what: `section ${x.name} at ${k}` }); else field(`section at ${k}`, secA.get(k)!.name, x.name);
  const ta = byKey([...a.tracks, ...a.returns], (t) => t.id), tb = byKey([...b.tracks, ...b.returns], (t) => t.id);
  for (const [id, t] of ta) if (!tb.has(id)) out.push({ kind: "removed", what: `track ${t.name}` });
  for (const [id, t] of tb) {
    const o = ta.get(id);
    if (!o) { out.push({ kind: "added", what: `track ${t.name}${t.clips.length ? ` with ${t.clips.length} clip(s)` : ""}` }); continue; }
    for (const k of ["name", "volumeDb", "pan", "mute", "out"] as const) field(`${t.name}: ${k}`, o[k], t[k]);
    const pa = byKey(o.plugins, (p) => p.key), pb = byKey(t.plugins, (p) => p.key);
    for (const [k, p] of pa) if (!pb.has(k)) out.push({ kind: "removed", what: `${t.name}: plug-in ${p.name}` });
    for (const [k, p] of pb) {
      const q = pa.get(k);
      if (!q) { out.push({ kind: "added", what: `${t.name}: plug-in ${p.name}` }); continue; }
      field(`${t.name}: ${p.name} bypass`, q.bypass, p.bypass);
      const before = out.length;
      for (const key of new Set([...Object.keys(q.params), ...Object.keys(p.params)])) field(`${t.name}: ${p.name} ${key}`, q.params[key], p.params[key]);
      // A patch or preset picked in the plug-in's window, or settings changed there with no parameter moving.
      if (q.preset !== p.preset && p.preset) out.push({ kind: "changed", what: `${t.name}: ${p.name} preset`, from: q.preset ?? null, to: p.preset });
      else if (q.settings !== p.settings && out.length === before) out.push({ kind: "changed", what: `${t.name}: ${p.name} settings (changed in its window)`, from: q.settings ?? null, to: p.settings ?? null });
    }
    if (!same(o.plugins.map((p) => p.key), t.plugins.map((p) => p.key)) && pa.size === pb.size) out.push({ kind: "changed", what: `${t.name}: plug-in order`, from: o.plugins.map((p) => p.name), to: t.plugins.map((p) => p.name) });
    field(`${t.name}: automation`, o.automation, t.automation);
    const ca = byKey(o.clips, (c) => c.id), cb = byKey(t.clips, (c) => c.id);
    for (const [cid, c] of ca) if (!cb.has(cid) && ![...tb.values()].some((x) => x.clips.some((y) => y.id === cid))) out.push({ kind: "removed", what: `${t.name}: clip ${c.name} at ${c.at} #${cid}` });
    for (const [cid, c] of cb) {
      const old = ca.get(cid) ?? [...ta.values()].flatMap((x) => x.clips.map((y) => ({ ...y, track: x.name }))).find((y) => y.id === cid);
      if (!old) { out.push({ kind: "added", what: `${t.name}: clip ${c.name} at ${c.at} #${cid}` }); continue; }
      if ("track" in old && old.track !== t.name) out.push({ kind: "changed", what: `clip ${c.name} #${cid} track`, from: old.track, to: t.name });
      for (const k of ["name", "at", "to", "gainDb", "fades", "warp", "muted", "notes"] as const) field(`${t.name}: clip ${c.name} #${cid} ${k}`, (old as Record<string, unknown>)[k], (c as Record<string, unknown>)[k]);
    }
  }
  const fa = byKey(a.files, (f) => f.hash), fb = byKey(b.files, (f) => f.hash);
  for (const [h, f] of fb) if (!fa.has(h)) out.push({ kind: "added", what: `file ${f.name} (${f.seconds} s)` });
  for (const [h, f] of fa) if (!fb.has(h)) out.push({ kind: "removed", what: `file ${f.name}` });
  return out;
}
const changeLine = (c: Change) => (c.kind === "changed" ? `~ ${c.what}: ${JSON.stringify(c.from)} → ${JSON.stringify(c.to)}` : `${c.kind === "added" ? "+" : "-"} ${c.what}`);

/** The project as it was just before `since` (an ISO time or "10m" ago) or before the last `runs` named runs. */
function before(o: Open, opts: { since?: string; runs?: number }): Open {
  const all = [...o.doc.getAllChanges()].flatMap(([peer, list]) => list.map((c) => ({ peer, c })));
  let cut: number, cutLamport = Infinity;
  if (opts.since) {
    const m = /^(\d+(?:\.\d+)?)\s*(s|m|h)$/.exec(opts.since);
    cut = m ? Date.now() / 1000 - Number(m[1]) * { s: 1, m: 60, h: 3600 }[m[2] as "s"] : Date.parse(opts.since) / 1000;
    if (!Number.isFinite(cut)) throw new Error(`--since: a time (2026-11-28T08:00) or an age (10m, 2h), not "${opts.since}"`);
  } else {
    const runs = [...new Set(all.filter((x) => x.c.message).sort((x, y) => y.c.timestamp - x.c.timestamp || y.c.lamport - x.c.lamport).map((x) => x.c.message!))];
    const n = Math.max(1, opts.runs ?? 1);
    if (!runs.length) throw new Error("no named runs in this project yet: use --since");
    const msgs = new Set(runs.slice(0, n));
    // By Lamport time, not seconds: runs a second apart (or less) share a timestamp, and cutting by time took
    // the run before too (analyze --vs heard two runs' edits as one).
    cut = Infinity;
    cutLamport = Math.min(...all.filter((x) => x.c.message && msgs.has(x.c.message)).map((x) => x.c.lamport));
  }
  // Every change before the cut (by time, or by Lamport time for runs; a change with no time counts as before), as a version to fork at.
  const vv = new Map<`${number}`, number>();
  const early = (c: { timestamp: number; lamport: number }) => (cutLamport < Infinity ? c.lamport < cutLamport : !c.timestamp || c.timestamp < cut);
  for (const { peer, c } of all) if (early(c)) vv.set(peer, Math.max(vv.get(peer) ?? 0, c.counter + c.length));
  const doc = o.doc.forkAt(o.doc.vvToFrontiers(VersionVector.parseJSON(vv)));
  return { ...o, doc, model: new Model(doc as never, "agent") };
}

/** The project as the person heard it when they wrote a comment (rec 3 of the comment menu page: the comment's `heard`). */
function heardOpen(o: Open, id: string): Open {
  const at = heardAt(o, id);
  const vv = o.doc.oplogVersion();
  // Only what this copy has: edits not brought into the folder yet can't be gone back to.
  if (at.some((f) => (vv.get(f.peer) ?? 0) <= f.counter)) throw new Error(`comment ${id} was written on a version this folder doesn't have yet: save in the window first`);
  const doc = o.doc.forkAt(at);
  return { ...o, doc, model: new Model(doc as never, "agent") };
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
/** Why a clip can't go onto a track: MIDI and audio stay apart (Leo 2026-11-28); groups, VCAs and returns hold none. */
const kindClash = (c: Clip, t: Track | undefined) => !t || t.kind !== "audio" || t.group || t.vca ? `${t?.name ?? "that track"} holds no clips`
  : c.notes ? `${c.name} is a MIDI clip: it goes only onto MIDI tracks, and ${t.name} is an audio track`
  : `${c.name} is an audio clip: it goes only onto audio tracks, and ${t.name} is a MIDI track`;
function clip(o: Open, ref: string) {
  const c = o.model.clipById(ref) ?? o.model.clips().find((x) => x.name === ref);
  if (!c) throw new Error(`no clip "${ref}"`);
  return c;
}
/** Audio clips from refs: #clip ids (or names) and tracks (all their clips, takes left out). */
function audioClipsOf(o: Open, refs: string[], what: string): Clip[] {
  const m = o.model, cs = new Map<string, Clip>();
  for (const ref of refs) {
    if (ref.startsWith("#") || m.clipById(ref)) { const c = clip(o, ref.replace(/^#/, "")); cs.set(c.id, c); continue; }
    const t = track(o, ref);
    for (const c of m.lane(t.id, null).items) if (c.blob && !c.notes) cs.set(c.id, c);
  }
  const out = [...cs.values()];
  for (const c of out) if (c.notes || !c.blob) throw new Error(`${c.name}: ${what} is for audio clips`);
  if (!out.length) throw new Error(`${what}: which clips (#id) or tracks`);
  return out;
}
/** Bar lists like 5,9.3,13 (sample cutting picks 1 and 3). */
const barList = (o: Open, v: unknown) => (v === undefined || v === true ? [] : String(v).split(",").map((x) => x.trim()).filter(Boolean).map((x) => tick(o, x)));
/**
 * The hits in tracks' audio between ticks s and e, as the window finds them (togeda-render onsets, the warp
 * worker's findOnsets, with each attack's level), and the cuts they make: the lead's (else each track's own
 * when `own`, else all of them), quiet ones dropped by the sensitivity (0-1), hits within 30 ms joined.
 */
/** Where `split` (and `kit`) cut: --at bars, --hits or --every grid line, inside --from/--to; the clips and words. */
function cutSpec(o: Open, a: Args, cmd: string): { cs: Clip[]; at: (c: Clip) => number[]; what: string; r: { s: number; e: number } | undefined } {
  const m = o.model, f = a.flags;
      const cs = audioClipsOf(o, a.pos, cmd);
      const r = f.from !== undefined || f.to !== undefined ? { s: f.from !== undefined ? tick(o, String(f.from)) : 0, e: f.to !== undefined ? tick(o, String(f.to)) : Infinity } : undefined;
      const s = Math.max(r?.s ?? 0, Math.min(...cs.map((c) => c.span.s))), e = Math.min(r?.e ?? Infinity, Math.max(...cs.map((c) => m.clipEnd(c))));
      if (e <= s) throw new Error(`${cmd}: --to must be after --from, inside the clips`);
      let at: (c: Clip) => number[], what: string;
      if (f.at !== undefined) { const ts = barList(o, f.at); at = () => ts; what = `at ${ts.map((t) => bar(o, t)).join(", ")}`; }
      else if (f.every !== undefined) {
        const g = String(f.every).toLowerCase(), q = g.match(/^1\/(\d+)(t?)$/);
        const step = g === "bar" ? m.ticksPerBarAt(s) : g === "beat" ? m.beatTicksAt(s) : q ? Math.round((PPQ * 4) / Number(q[1]) * (q[2] ? 2 / 3 : 1)) : NaN;
        if (!(step > 0)) throw new Error(`--every ${f.every}: bar, beat, 1/4, 1/8, 1/16, 1/32 or a triplet like 1/16t`);
        const ts = gridLines(s, e, step, m.tempoMap());
        at = () => ts; what = `on the ${g} grid`;
      } else {
        const tracks = [...new Set(cs.map((c) => c.span.t))], lead = f.lead ? track(o, String(f.lead)).id : null;
        if (lead && !tracks.includes(lead)) throw new Error("--lead must be one of the tracks split");
        const sens = f.sensitivity !== undefined ? Math.max(0, Math.min(100, num(f.sensitivity, "sensitivity"))) / 100 : 0.5;
        const h = hitsIn(o, tracks, s, e, { sensitivity: sens, lead });
        const fix = { add: barList(o, f.add), remove: barList(o, f.remove) }, tol = m.ticksFor(s, RATE * 0.03);
        const pre = m.ticksFor(s, PRE_HIT);
        const per = new Map<string, number[]>();
        for (const t of lead ? [lead] : tracks) per.set(t, editHits(h.cutsOf(t), fix, tol).map((x) => x - pre));
        at = (c) => per.get(lead ?? c.span.t) ?? [];
        const n = [...per.values()].reduce((x, v) => x + v.length, 0);
        what = `at ${n} hit${n === 1 ? "" : "s"}${lead ? ` of ${m.track(lead)?.name}, the same places on each track` : ""}`;
      }
  return { cs, at, what, r };
}

function hitsIn(o: Open, tracks: string[], s: number, e: number, opt: { sensitivity: number; lead?: string | null; merge?: number }) {
  const m = o.model, hits: QuantHit[] = [], frames = new Map<string, number>();
  for (const c of m.clips()) {
    if (c.lane || !c.blob || c.mute || c.notes || !tracks.includes(c.span.t)) continue;
    const c0 = c.span.s, c1 = c0 + m.lengthTicks(c);
    if (c1 <= s || c0 >= e) continue;
    const path = audioFiles(o).get(c.blob);
    if (!path) throw new Error(`${c.name}: its audio isn't in Audio Files`);
    const on = renderJson<{ onsets: number[]; frames: number }>(["onsets", path]), pcm = clipPcm(o, c);
    frames.set(c.blob, on.frames);
    for (const f of on.onsets) if (f >= c.span.o && f < c.span.o + c.span.n) hits.push({ track: c.span.t, tick: c0 + m.srcToTicks(c, f - c.span.o), db: hitDb(pcm, f, RATE) });
  }
  const merge = opt.merge ?? m.ticksFor(s, RATE * 0.03);
  const cutsOf = (lead: string | null) => cuts(hits, { lead, sensitivity: opt.sensitivity, merge, s, e });
  return { hits, frames, cutsOf };
}

function data(o: Open) {
  const m = o.model;
  const trk = (t: Track) => ({
    id: t.id, name: t.name, kind: t.kind, ...(t.midi ? { midi: true } : {}), volumeDb: t.volumeDb, pan: t.pan, mute: t.mute, out: t.out,
    plugins: t.fx.map((f) => {
      // Its preset or patch by name when its settings say (Omnisphere's PatchName…), and which settings: a change
      // made inside the plug-in's window counts in diff (Leo 2026-11-28, "its not count as changes?").
      const st = storedState(o, f);
      const preset = presetName(st);
      const settings = f.stateHash ? f.stateHash.slice(0, 8) : st ? createHash("sha256").update(st).digest("hex").slice(0, 8) : null;
      return { key: f.key, name: f.name, vendor: f.vendor, format: f.format, bypass: f.bypass, params: f.params, ...(preset ? { preset } : {}), ...(settings ? { settings } : {}) };
    }),
    clips: m.clips().filter((c) => c.span.t === t.id).map((c) => ({ id: c.id, name: c.name, at: bar(o, c.span.s), to: bar(o, m.clipEnd(c)), seconds: +(c.span.n / RATE).toFixed(3), gainDb: c.gainDb, ...(c.notes ? { notes: c.notes.length } : {}),
      ...(c.fades && (c.fades[0] || c.fades[1]) ? { fades: [+(c.fades[0] / RATE).toFixed(3), +(c.fades[1] / RATE).toFixed(3)] } : {}),
      ...(c.fades && c.xf !== null ? { crossfade: +(c.xf / RATE).toFixed(3), ...(c.xf === 0 ? { crossfadeAfter: +(c.fades[0] / RATE).toFixed(3) } : {}) } : {}),
      ...(c.warp?.on ? { warp: { mode: c.warp.mode, bpm: c.wb, transpose: c.warp.transpose } } : {}),
      ...(c.mute ? { muted: true } : {}), ...(c.lane ? { take: c.lane } : {}) })),
    automation: Object.fromEntries([...m.autoLanes().values()].filter((l) => l.node === t.id && l.pts.length)
      .map((l) => [autoName(t, l.target), l.pts.map((p) => `${bar(o, p.tick)}=${Math.round(p.v * 1000) / 1000}`)])),
  });
  return {
    project: o.project, name: o.name, file: o.file, bpm: m.bpm(), sig: m.sig(), scale: m.scale() ? scaleName(m.scale()!) : null,
    end: bar(o, m.songEndTick()), sections: m.markers().map((k) => ({ at: bar(o, k.tick), name: k.name })),
    tracks: m.tracks().map(trk), returns: m.returns().map(trk), main: { volumeDb: m.masterTrack()?.volumeDb ?? 0 },
    files: m.files().filter((f) => !f.deleted).map((f) => ({ hash: f.hash, name: f.name, seconds: +(f.frames / RATE).toFixed(3) })),
  };
}

function info(o: Open): string {
  const d = data(o);
  const sc = o.model.scale();
  const lines = [`${d.name}  ${d.bpm} BPM ${d.sig.join("/")}${sc ? `  ${scaleName(sc)}` : ""}  ends ${d.end}  ${o.file}`];
  if (d.sections.length) lines.push(`sections: ${d.sections.map((s) => `${s.at} ${s.name}`).join(" · ")}`);
  d.tracks.forEach((t, i) => {
    lines.push(`${i + 1} ${t.name}${t.midi ? "  MIDI" : ""}${o.model.track(t.id)?.role ? ` ${o.model.track(t.id)!.role}` : ""}  ${t.volumeDb.toFixed(1)} dB  pan ${t.pan}${t.mute ? "  muted" : ""}${t.plugins.length ? `  [${t.plugins.map((p) => (p.preset ? `${p.name}: ${p.preset}` : p.name)).join(", ")}]` : ""}`);
    for (const c of t.clips) lines.push(`    ${c.at}-${c.to}  ${c.name}  ${c.notes !== undefined ? `${c.notes} notes` : `${c.seconds}s`}${c.gainDb ? `  ${c.gainDb} dB` : ""}${c.muted ? "  muted" : ""}  #${c.id}`);
  });
  for (const r of d.returns) lines.push(`return ${r.name}  ${r.volumeDb.toFixed(1)} dB`);
  return lines.join("\n");
}

// ---------- Ops ----------

/** `order`: every flag as given, repeats too (reply's --choice and --hint pairs). */
type Args = { pos: string[]; flags: Record<string, string | true>; order?: [string, string | true][] };
type Op = { help: string; usage: string; write?: boolean; run: (o: Open, a: Args) => unknown | Promise<unknown> };

/** Notes from --notes '<json>' or --file <notes.json>: [{ pitch: "C3" | 60, at: beats, length: beats, velocity? }]. */
const notesArg = (a: Args, key = "notes"): NoteIn[] => {
  const raw = a.flags.file ? readFileSync(resolve(String(a.flags.file)), "utf8") : a.flags[key];
  if (raw === undefined || raw === true) return [];
  let v: unknown;
  try { v = JSON.parse(String(raw)); } catch { throw new Error(`--${a.flags.file ? "file" : key}: JSON, like [{"pitch":"A1","at":0,"length":1}]`); }
  if (!Array.isArray(v)) throw new Error(`--${key}: a list of notes`);
  return v as NoteIn[];
};
const by = (a: Args, o?: { agent?: string }) => String(a.flags.by ?? a.flags.agent ?? o?.agent ?? process.env.TOGEDA_AGENT ?? "agent");
/** --from and --to, as bars. */
const rangeOf = (a: Args) => ({ from: a.flags.from ? String(a.flags.from) : undefined, to: a.flags.to ? String(a.flags.to) : undefined });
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
        if (o.model.track(t)?.midi) throw new Error(`${o.model.track(t)!.name} is a MIDI track: audio goes on audio tracks (--track new)`);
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
  pattern: {
    usage: "pattern <project> <name> [--at <bar>] [--bars n] [--track <name>] [--chords \"F Bb Am7\"] [--feel <take, style or saved part>] [--amount 0-1] [--from <bar of the take> | --loop] [--steps n]", write: true,
    help: "a drummer's take (gmd-…, egmd-…, lean-…) or a part saved by hand (groove save) into a MIDI clip; a saved pitched part follows the score plan's chords (or --chords); drums go onto the project's own drum tracks (Kick, Snare, Hat…) when it has them; --feel lays a drummer's timing and accents on it. Togeda's own generators are gone: write the parts (score --file)",
    run: (o, a) => {
      const m = o.model, [name] = a.pos;
      if (!name) throw new Error("pattern <project> <name>: togeda patterns lists them");
      const all = allPatterns();
      const p = all.find((x) => x.name === name) ?? all.find((x) => x.name.toLowerCase() === name.toLowerCase());
      if (!p) throw new Error(`no pattern ${name}${/^e?gmd-|^lean-/.test(name) ? ` (togeda patterns fill ${name.startsWith("egmd-") ? "e-gmd" : name.startsWith("lean-") ? "lean" : "groove-midi"} first)` : ""}; togeda patterns lists them (Togeda's own generators were removed: write the part with score --file)`);
      const at = a.flags.at ? tick(o, String(a.flags.at)) : 0;
      const bars = a.flags.bars ? num(a.flags.bars, "bars") : p.bars;
      const sc = m.scale(), sp = (k: string) => (typeof a.flags[k] === "string" ? String(a.flags[k]) : undefined);
      const plan = planFor(m, at, bars, { chords: sp("chords") });
      const key = { root: sc?.root ?? 9, minor: sc ? isMinorMode(sc.mode) : true, chordAt: plan.chordAt };
      const time = timeOf(m.sig(), a.flags.steps ? num(a.flags.steps, "steps") : undefined);
      const { notes, credits } = makeNotes(p, { bars, key, time, from: a.flags.from ? num(a.flags.from, "from") : undefined, loop: !!a.flags.loop, feel: sp("feel"), amount: a.flags.amount !== undefined ? num(a.flags.amount, "amount") : undefined });
      // Onto the project's own drum tracks (Leo 2026-11-28, "fix": fills played toms the kit had no track for).
      const kit = p.kind === "drums" && !a.flags.track ? kitOf(m) : null;
      const placed: { track: string; notes: NoteIn[] }[] = [], said: string[] = [];
      if (kit) {
        const r = SC.routeDrums(notes, kit);
        for (const [tn, ns] of r.byTrack) placed.push({ track: tn, notes: ns });
        if (r.moved.length) said.push(`played on the kit's own tracks: ${r.moved.join(", ")} (no track of their own)`);
        if (r.dropped.length) said.push(`left out: ${r.dropped.join(", ")} (no track for them in the kit)`);
      } else placed.push({ track: String(a.flags.track ?? ({ drums: "Drums", bass: "Bass", chords: "Chords", arp: "Arp" } as const)[p.kind]), notes });
      const out: string[] = [];
      for (const pl of placed) {
        const t = m.tracks().find((x) => x.midi && x.name.toLowerCase() === pl.track.toLowerCase())?.id ?? midiTrack(m, pl.track, { by: by(a, o) });
        const id = midiClip(m, t, at, bars, pl.notes, { name: kit ? `${p.name} (${pl.track})` : p.name, by: by(a, o) });
        out.push(`${p.name} on ${m.track(t)?.name} at ${bar(o, at)}, ${bars} bar${bars === 1 ? "" : "s"}, ${pl.notes.length} notes  #${id}`);
      }
      for (const c of credits) {
        if (!m.notes().includes(c)) m.setNotes(`${m.notes()}${m.notes() && !m.notes().endsWith("\n") ? "\n" : ""}${c}`);
        const cf = join(o.dir, "Credits.txt");
        if (!existsSync(cf) || !readFileSync(cf, "utf8").includes(c)) appendFileSync(cf, `${c}\n`);
      }
      return [...out, ...(plan.chordAt && p.source === "saved" ? ["follows the plan's chords"] : []), ...said, ...(credits.length ? ["credit kept in the Notes and Credits.txt"] : [])].join("\n");
    },
  },
  vary: {
    usage: "vary <project> <#clip> [--busier 0-1] [--sparser 0-1] [--ghosts 0-1] [--accents beats|offbeats|shift] [--rotate n] [--swing 0.5-0.67] [--bar n] [--seed n]", write: true,
    help: "a MIDI clip made a little different: busier or sparser, ghost notes, accents moved, rotated by 16ths, swung; --bar n changes only that bar (a fill-ish bar 8)",
    run: (o, a) => {
      const c = clip(o, String(a.pos[0] ?? "").replace(/^#/, ""));
      const bars = Math.max(1, Math.round(o.model.lengthTicks(c) / o.model.ticksPerBar()));
      const before = readNotes(o.model, c.id);
      const f = (k: string) => (a.flags[k] !== undefined ? num(a.flags[k], k) : undefined);
      const out = vary(before.map((n) => ({ pitch: n.note, at: n.at, length: n.length, velocity: n.velocity })), {
        busier: f("busier"), sparser: f("sparser"), ghosts: f("ghosts"), accents: typeof a.flags.accents === "string" ? a.flags.accents as "beats" : undefined,
        rotate: f("rotate"), swing: f("swing"), bar: f("bar"), seed: f("seed") }, bars);
      setNotes(o.model, c.id, { clear: true, add: out }, { by: by(a) });
      return `${c.name}: ${before.length} notes → ${out.length}`;
    },
  },
  "midi-track": {
    usage: "midi-track <project> <name> [--after <track>] [--role drums|bass|chords|lead|pad|none]", write: true, help: "a new MIDI track (notes play a test tone for now); its role from --role, else from its name",
    run: (o, a) => {
      const role = a.flags.role === "none" ? null : a.flags.role ? String(a.flags.role) as TrackRole : undefined;
      const id = midiTrack(o.model, a.pos.join(" ") || "MIDI", { after: a.flags.after ? track(o, String(a.flags.after)).id : null, by: by(a), role });
      const t = o.model.track(id);
      return `MIDI track ${t?.name}${t?.role ? ` (${t.role})` : ""}  ${id}`;
    },
  },
  midi: {
    usage: "midi <project> <track> --at <bar> [--bars n] [--notes json | --file notes.json] [--name n] [--loop beats]", write: true,
    help: "a MIDI clip with notes (pitch C3 = middle C, at and length in beats from its start); --loop repeats its first beats to its end",
    run: (o, a) => {
      const t = track(o, a.pos.join(" "));
      const id = midiClip(o.model, t.id, tick(o, String(a.flags.at ?? "1")), a.flags.bars ? num(a.flags.bars, "bars") : 1, notesArg(a), { name: a.flags.name ? String(a.flags.name) : undefined, by: by(a) });
      if (a.flags.loop !== undefined) {
        const beats = num(a.flags.loop, "loop");
        if (!(beats > 0)) throw new Error("--loop: beats, more than 0");
        const c = o.model.clipById(id)!;
        o.model.setMidiLoop(id, [c.span.o / o.model.midiFramesPerTick(), Math.round(beats * 960)], false);
      }
      return `MIDI clip on ${t.name} at ${bar(o, o.model.clipById(id)!.span.s)}, ${o.model.clipById(id)!.notes!.length} notes  #${id}`;
    },
  },
  notes: {
    usage: "notes <project> <#clip> [--ids id,id] [--add json | --file notes.json] [--remove id,id] [--clear]", write: true,
    help: "a MIDI clip's notes: read (no flags; --ids: only those, as a comment on notes names them), add, remove or replace (--clear --add)",
    run: (o, a) => {
      const c = clip(o, a.pos[0].replace(/^#/, ""));
      if (!a.flags.add && !a.flags.file && !a.flags.remove && !a.flags.clear) {
        o.readOnly = true;
        const all = readNotes(o.model, c.id);
        if (!a.flags.ids) return all;
        const ids = new Set(String(a.flags.ids).split(","));
        return (all as { id: string }[]).filter((n) => ids.has(n.id));
      }
      const ids = setNotes(o.model, c.id, { add: notesArg(a, "add"), remove: a.flags.remove ? String(a.flags.remove).split(",") : [], clear: !!a.flags.clear }, { by: by(a) });
      return `${c.name}: ${o.model.clipById(c.id)!.notes!.length} notes (${ids.length} added)`;
    },
  },
  cc: {
    usage: "cc <project> <#clip> [<lane> --points json | <lane> --clear]", write: true,
    help: "a MIDI clip's controller lanes (pitch bend, mod wheel, sustain, CC 0-119, pressure): read (no lane), or a lane's points [[beat, value], …] (pitch bend −1..1, the rest 0..127), straight lines between; the track's instrument plays them",
    run: (o, a) => {
      const c = clip(o, a.pos[0].replace(/^#/, ""));
      if (!a.pos[1]) { o.readOnly = true; return readCc(o.model, c.id); }
      const lane = a.pos.slice(1).join(" ");
      if (a.flags.clear) { setCc(o.model, c.id, lane, null, { by: by(a) }); return `${c.name}: ${lane} cleared`; }
      if (a.flags.points === undefined) throw new Error("cc: --points [[beat, value], …] or --clear");
      const pts = JSON.parse(String(a.flags.points));
      if (!Array.isArray(pts) || !pts.every((p) => Array.isArray(p) && p.length === 2)) throw new Error("--points: [[beat, value], …]");
      const n = setCc(o.model, c.id, lane, pts, { by: by(a) });
      return `${c.name}: ${lane}, ${n} points`;
    },
  },
  scale: {
    usage: "scale <project> <\"A minor\" | none>", write: true, help: "the project's key and scale: the piano roll shows it, transposing stays in it",
    run: (o, a) => setProjectScale(o.model, a.pos.join(" "), { by: by(a, o) }),
  },
  transform: {
    usage: "transform <project> <#clip> <quantize|velocity|spread|feel|fit|humanize|reverse|invert|stretch|length> [--take <drummer take or saved part> --amount 0-1 --as kick|snare|hat|all] [--of velocity|chance --width % --shift n --scatter n] [--ids a,b] [--grid 1/16] [--strength 0-1] [--swing 0-1] [--groove <name> --feel 0-1] [--ends] [--amount beats] [--factor n] [--length beats] [--from v] [--to v]",
    write: true, help: "a note tool on a MIDI clip's notes (all, or --ids), as the piano roll's; feel: a real drummer's (or a saved part's) timing and accents per 16th on what you wrote, re-centred on the grid (--take, --amount, --as for a one-sound track)",
    run: (o, a) => {
      const [ref, tool] = a.pos, f = a.flags;
      // feel (Leo 2026-11-28, "take 8 i like more"): a drummer's (or a saved part's) feel on notes someone wrote,
      // per piece and per 16th, re-centred on the grid.
      if (tool === "feel") {
        if (typeof f.take !== "string") throw new Error("transform <project> <#clip> feel --take <gmd-…|egmd-…|lean-…|saved part|style> [--amount 0-1] [--as kick|snare|hat|all]");
        const c = clip(o, (ref ?? "").replace(/^#/, "")), t = o.model.track(c.span.t);
        const piece = SC.pieceOfTrack(t?.name ?? ""), as = (typeof f.as === "string" ? f.as : piece === "kick" ? "kick" : piece && ["snare", "clap", "rim"].includes(piece) ? "snare" : piece && ["hat", "openhat", "ride", "shaker"].includes(piece) ? "hat" : undefined) as FeelPiece | undefined;
        if (as && !["kick", "snare", "hat", "all"].includes(as)) throw new Error("--as kick, snare, hat or all");
        const before = readNotes(o.model, c.id);
        const r = withFeel(before.map((n) => ({ pitch: n.note, at: n.at, length: n.length, velocity: n.velocity })), String(f.take), { amount: f.amount !== undefined ? num(f.amount, "amount") : 1, as });
        setNotes(o.model, c.id, { clear: true, add: r.notes }, { by: by(a, o) });
        for (const cr of r.credits) if (!o.model.notes().includes(cr)) o.model.setNotes(`${o.model.notes()}${o.model.notes() && !o.model.notes().endsWith("\n") ? "\n" : ""}${cr}`);
        return `feel of ${r.from}${as ? ` (its ${as})` : ""} at ${f.amount ?? 1} on ${c.name}: ${r.notes.length} notes`;
      }
      const set = {
        ...(f.grid ? { grid: gridOf(String(f.grid)) } : {}), ...(f.strength !== undefined ? { strength: num(f.strength, "strength") } : {}),
        ...(f.swing !== undefined ? { swing: num(f.swing, "swing") } : {}), ...(f.ends ? { ends: true } : {}),
        ...(f.amount !== undefined ? { amount: Math.round(num(f.amount, "amount") * 960) } : {}),
        ...(f.factor !== undefined ? { factor: num(f.factor, "factor") } : {}), ...(f.length !== undefined ? { length: Math.round(num(f.length, "length") * 960) } : {}),
        ...(f.groove ? { groove: (() => { const g = o.model.grooves().find((x) => x.name === String(f.groove)); if (!g) throw new Error(`no groove "${f.groove}": ${o.model.grooves().map((x) => x.name).join(", ") || "none yet (togeda music <file> --groove-to <project>)"}`); return g; })() } : {}),
        ...(f.feel !== undefined ? { feel: num(f.feel, "feel") } : {}), ...(f.from !== undefined ? { from: num(f.from, "from") } : {}), ...(f.to !== undefined ? { to: num(f.to, "to") } : {}),
        ...(f.of ? { of: (String(f.of) === "chance" ? "chance" : "velocity") as "chance" | "velocity" } : {}), ...(f.width !== undefined ? { width: num(f.width, "width") } : {}),
        ...(f.shift !== undefined ? { shift: num(f.shift, "shift") } : {}), ...(f.scatter !== undefined ? { scatter: num(f.scatter, "scatter") } : {}),
      };
      const n = transformNotes(o.model, clip(o, (ref ?? "").replace(/^#/, "")).id, tool as Tool, set, f.ids ? String(f.ids).split(",") : null, { by: by(a, o) });
      return `${tool}: ${n} notes written`;
    },
  },
  bars: {
    usage: "bars <project> <track> <5-8> [--clear] [--add json | --replace json | --file notes.json]", write: true,
    help: "a MIDI track's notes in some bars: read (no flags), add, clear or replace (at: beats from the first bar)",
    run: (o, a) => {
      const [ref, range] = a.pos, t = track(o, ref ?? "");
      const add = a.flags.replace !== undefined ? notesArg(a, "replace") : notesArg(a, "add");
      if (!add.length && !a.flags.clear && a.flags.replace === undefined) { o.readOnly = true; return readBars(o.model, t.id, range ?? ""); }
      return editBars(o.model, t.id, range ?? "", { clear: !!a.flags.clear || a.flags.replace !== undefined, add }, { by: by(a, o) });
    },
  },
  grid: {
    usage: "grid <project> <5-8> [--tracks Bass,Keys] [--step 1/16]", help: "MIDI tracks' notes in some bars as a step grid (X loud, x, o soft, - holds), to read like a drum machine",
    run: (o, a) => gridText(o.model, a.pos[0] ?? "1-4", { tracks: a.flags.tracks ? String(a.flags.tracks).split(",").map((x) => track(o, x.trim()).id) : undefined, step: a.flags.step ? gridOf(String(a.flags.step)) : undefined }),
  },
  "match-groove": {
    usage: "match-groove <project> <reference audio> [--at <bar>]", help: "the project's drums and bass against the groove and bassline `music` hears in a reference (% alike, the bars most different)",
    run: (o, a) => {
      const file = resolve(String(a.pos[0] ?? "").replace(/^~(?=\/|$)/, homedir()));
      if (!existsSync(file)) throw new Error("usage: togeda match-groove <project> <reference audio> [--at <bar>]");
      const r = renderJson(["music", file], 64 << 20);
      const m = matchReference(o.model, r, a.flags.at ? num(a.flags.at, "at") : 1);
      if (a.flags.json) return m;
      const pc = (v: number | null) => (v === null ? "—" : `${v}%`);
      return [`drums against ${basename(file)}: kick ${pc(m.drums.kick)}, snare ${pc(m.drums.snare)}, hats ${pc(m.drums.hats)}`, `bass: ${pc(m.bass)} on the same notes`,
        ...(m.bars.length ? [`most different bars: ${m.bars.map((b) => `${b.bar} (${b.score}%)`).join(", ")}`] : [])].join("\n");
    },
  },
  scene: {
    usage: "scene <project> list | from-sections | add <name> [--at n] | rename <scene> <name> | delete <scene> | <scene> --track <track> --clip <#clip> [--loop on|off] | <scene> --track <track> --clear | <scene> --to-arrangement --at <bar>", write: true,
    help: "Session View scenes (Leo 2026-11-28, \"ok do it\"): list them with their slots, make a scene per section (Make Scenes from Sections: each audio track's clip there, cut to the section), add, rename or delete one (by name or number), put an arrangement or Session clip in a slot (a copy; MIDI on MIDI tracks, audio on audio), or commit a scene to the timeline at a bar (a variant picked by launching it)",
    run: (o, a) => {
      const m = o.model, ses = new Session(m, by(a, o)), [verb, ...rest] = a.pos;
      const sceneOf = (ref: string) => {
        const list = ses.scenes(), n = Number(ref);
        const sc = Number.isInteger(n) && n >= 1 && n <= list.length && !list.some((x) => x.name === ref) ? list[n - 1] : list.find((x) => x.name.toLowerCase() === ref.toLowerCase());
        if (!sc) throw new Error(`no scene "${ref}": ${list.map((x, i) => `${i + 1} ${x.name || "(no name)"}`).join(", ") || "none yet (scene <project> add <name> or from-sections)"}`);
        return sc;
      };
      const listText = () => {
        const list = ses.scenes();
        if (!list.length) return "no scenes";
        return list.map((sc, i) => {
          const slots = m.tracks().flatMap((t) => { const c = ses.at(t.id, sc.id); return c ? [`${t.name}: ${c.name} #${c.id}`] : []; });
          return `${i + 1} ${sc.name || "(no name)"}${slots.length ? `  ${slots.join(" · ")}` : "  (empty)"}`;
        }).join("\n");
      };
      if (!verb || verb === "list") { o.readOnly = true; return jsonOut ? ses.scenes().map((sc) => ({ ...sc, slots: m.tracks().flatMap((t) => { const c = ses.at(t.id, sc.id); return c ? [{ track: t.name, clip: c.id, name: c.name }] : []; }) })) : listText(); }
      if (verb === "from-sections") {
        const made = ses.fromSections();
        return [`made ${made} scene${made === 1 ? "" : "s"} from the project's sections (each track's clip there, MIDI with the notes heard there)`, listText()].join("\n");
      }
      if (verb === "add") { const name = rest.join(" "); const id = ses.addScene(name, a.flags.at ? Math.max(0, num(a.flags.at, "at") - 1) : undefined); return `scene ${name || "(no name)"} added (${ses.scenes().findIndex((x) => x.id === id) + 1})`; }
      if (verb === "rename") { const [ref, ...nm] = rest; const sc = sceneOf(ref ?? ""); ses.renameScene(sc.id, nm.join(" ")); return `scene ${ref} is ${nm.join(" ")}`; }
      if (verb === "delete") { const sc = sceneOf(rest.join(" ")); ses.deleteScenes([sc.id]); return `scene ${sc.name || rest.join(" ")} deleted`; }
      const sc = sceneOf([verb, ...rest].join(" "));
      // --to-arrangement --at <bar> (Leo 2026-11-28, "this way agents can upload more scenes to pick variants"): the
      // scene's clips onto their tracks from that bar, each as long as its slot's loop (played again to fill it
      // when it loops), so a variant picked by launching it is committed to the timeline.
      if (a.flags["to-arrangement"]) {
        const at = tick(o, String(a.flags.at ?? "1")), clips = ses.sceneClips(sc.id);
        const made = ses.toArrangement(clips.map((c) => ({ id: c.id })), at);
        return `${sc.name || "the scene"} at ${bar(o, at)}: ${made.length} clip${made.length === 1 ? "" : "s"} on the timeline (what lay under them went, as Paste does)`;
      }
      // A slot: <scene> --track <track> --clip <#clip> | --clear.
      if (!a.flags.track) throw new Error("scene <project> <scene> --track <track> --clip <#clip> (or --clear), or --to-arrangement --at <bar>");
      const t = track(o, String(a.flags.track));
      if (a.flags.clear) { const c = ses.at(t.id, sc.id); if (!c) return `${t.name} in ${sc.name} was empty`; ses.deleteClips([c.id]); return `${t.name} in ${sc.name} cleared`; }
      const ref = String(a.flags.clip ?? "").replace(/^#/, "");
      if (!ref) throw new Error("--clip <#clip>: an arrangement clip (info) or a Session clip (scene list)");
      const own = ses.clips().find((x) => x.id === ref);
      let id: string | null;
      if (own) id = ses.place(own.id, t.id, sc.id, true);
      else {
        const c = clip(o, ref);
        const there = ses.at(t.id, sc.id);
        if (there) ses.deleteClips([there.id], false);
        if (c.notes) {
          // A MIDI clip: its notes as they sit in it, from its start, one clip long.
          const a0 = c.span.o / m.midiFramesPerTick(), len = m.lengthTicks(c);
          id = ses.addMidiClip({ track: t.id, scene: sc.id, ticks: len, name: c.name || t.name, len,
            notes: c.notes.filter((n) => n.t >= a0 && n.t < a0 + len).map(({ id: _id, ...n }) => ({ ...n, t: n.t - a0 })) });
        } else id = ses.addClip({ track: t.id, scene: sc.id, blob: c.blob, frames: c.span.n, name: c.name || t.name, offset: c.span.o, ch: c.ch, gainDb: c.gainDb, warp: c.warp, wb: c.wb, wm: c.wm });
      }
      if (!id || !ses.clips().some((x) => x.id === id)) throw new Error(`${t.name} can't take that clip in ${sc.name} (MIDI on MIDI tracks, audio on audio tracks; or it's protected)`);
      if (a.flags.loop !== undefined) ses.setClip(id, { loop: a.flags.loop === true || a.flags.loop === "on" });
      return `${t.name} in ${sc.name}: ${ses.clips().find((x) => x.id === id)?.name} #${id}`;
    },
  },
  score: {
    usage: "score <project> --file score.json [--keep] | score <project> [--chords \"1=Fmaj9 3=Bbmaj9 4=Am7\" | \"F Bb Am Gm C\"] [--energy \"1=2 3=4 5-8=build 9=9 22=2\"] [--cues 1.75s,4.25s=land | picture] [--add-cues …] [--cue-track] [--clear]", write: true,
    help: "--file: a score file an agent writes as the composer (parts with bar patterns, notes at beats, seconds or cue names, chords voiced by name, swing and velocity per part, rests; generators only where asked: fills, ghosts, vary, feel, takes) rendered into MIDI clips, one per part's track (--keep leaves what's there); its chords, sections and cues become the plan. Without --file, the score plan every generator follows: chords by bar (7ths, 9ths, sus, slash), an energy level 0-10 by bar (or a build between two), and cue hits in seconds (or the picture's cuts); kept in the project; --cue-track writes the cues as notes on a muted Cues track to see on the timeline; check tests the project against it",
    run: (o, a) => {
      const m = o.model, sp = (k: string) => (typeof a.flags[k] === "string" ? String(a.flags[k]) : undefined);
      // A score file (Leo 2026-11-28, "yes": the agent composes, generators help): rendered into MIDI clips.
      if (typeof a.flags.file === "string") {
        const file = resolve(home(String(a.flags.file)));
        let f: ScoreFile;
        try { f = JSON.parse(readFileSync(file, "utf8")); } catch (e) { throw new Error(`${file}: ${e instanceof Error ? e.message : e}`); }
        return renderScore(m, f, { by: by(a, o), replace: !a.flags.keep }).join("\n");
      }
      let plan = a.flags.clear ? SC.emptyPlan() : getPlan(m) ?? SC.emptyPlan();
      const chords = sp("chords"), energy = sp("energy"), cues = sp("cues"), add = sp("add-cues");
      const fromPicture = () => {
        const cuts = m.videoCuts();
        if (!m.video()) throw new Error("--cues picture: the project has no picture (togeda picture <video> --to <project> --attach)");
        return cuts.map((t, i) => ({ at: Math.round((t + m.videoAt()) * 1000) / 1000, label: `cut ${i + 2}` }));
      };
      if (chords) plan = { ...plan, chords: SC.parseChords(chords) };
      if (energy) plan = { ...plan, energy: SC.parseEnergy(energy) };
      if (cues) plan = { ...plan, cues: cues === "picture" ? fromPicture() : SC.parseCues(cues) };
      if (add) plan = { ...plan, cues: [...plan.cues, ...(add === "picture" ? fromPicture() : SC.parseCues(add))].sort((x, y) => x.at - y.at).filter((c, i, l) => i === 0 || Math.abs(c.at - l[i - 1].at) > 0.001) };
      const changed = !!(a.flags.clear || chords || energy || cues || add);
      if (changed) setPlan(m, plan);
      if (a.flags["cue-track"]) {
        if (!plan.cues.length) throw new Error("--cue-track: no cues in the plan (--cues 1.75s,4.25s or picture)");
        const t = m.tracks().find((x) => x.midi && x.name === "Cues")?.id ?? midiTrack(m, "Cues", { by: by(a, o), role: null });
        const old = m.clips().filter((c) => c.span.t === t).map((c) => c.id);
        if (old.length) m.softDelete(old);
        const end = Math.max(...plan.cues.map((c) => tickOfSecond(m, c.at))), bars = Math.max(1, Math.ceil(m.tempoMap().barAt(end) + 1e-6));
        const bt = PPQ;
        midiClip(m, t, 0, bars, plan.cues.map((c) => ({ pitch: 60, at: Math.round((tickOfSecond(m, c.at) / bt) * 1000) / 1000, length: 0.25, velocity: 100 })), { name: "Cues", by: by(a, o) });
        m.setTrack(t, { mute: true });
      }
      if (!changed && !a.flags["cue-track"]) o.readOnly = true;
      if (jsonOut) return plan;
      return [...SC.planText(plan, (s) => cueBar(m, s)), ...(a.flags["cue-track"] ? [`Cues track: ${plan.cues.length} cues (muted)`] : [])].join("\n");
    },
  },
  check: {
    usage: "check <project> [--rules <text>] [--mix <wav>] [--against <project>] [--repeats 8]", help: "the brief's rules checked against the MIDI (in scale, <part> below/above <note>, no <part> in bars a-b, max n notes a beat) and the score plan: chords by bar, a hit within 30 ms of each cue, each section's energy and its direction at the changes (the MIDI's, and the sound's with --mix, a bounce of the project)",
    run: async (o, a) => {
      const r = checkBrief(o.model, a.flags.rules ? String(a.flags.rules) : o.model.notes());
      const plan = getPlan(o.model);
      let heard: { db: number; hits: number; bright: number }[] | undefined;
      if (plan && typeof a.flags.mix === "string") {
        const mix = resolve(home(String(a.flags.mix)));
        if (!existsSync(mix)) throw new Error(`--mix: no ${mix}`);
        const lines = barLines(o, songEnd(o));
        const ear = JSON.parse(execFileSync(renderBin(), ["ear", mix, "--bars", lines.join(",")], { encoding: "utf8", maxBuffer: 64 << 20 })) as Ear;
        heard = ear.bars.map((b, i) => {
          const sec = (lines[i + 1] - lines[i]) / RATE || 1;
          return { db: b.level, hits: b.on.reduce((x, y) => x + y, 0) / sec, bright: b.bright.reduce((x, y) => x + y, 0) / Math.max(1, b.bright.length) };
        });
      }
      const pc = plan ? checkPlan(o.model, plan, heard) : null;
      // How the parts play (Leo 2026-11-28, "it sucks"): densities, swing, register, repeats, the plan's changes; --against a project to match.
      if (pc && plan) {
        const ref = typeof a.flags.against === "string" ? (await openKept(String(a.flags.against))).model : undefined;
        const pp = checkParts(o.model, plan, ref, { repeats: a.flags.repeats ? num(a.flags.repeats, "repeats") : undefined });
        pc.lines.push(...pp.lines); pc.broken.push(...pp.broken);
      }
      if (jsonOut || a.flags.json) return { ...r, ...(pc ? { plan: pc } : {}) };
      if (!r.rules.length && !pc) return "no rules in the brief to check (lines like: in scale · bass below C3 · no hats in bars 1-8 · max 4 notes a beat) and no score plan (togeda score)";
      return [...(r.rules.length ? [`rules: ${r.rules.join(" · ")}`, r.broken.length ? `broken (${r.broken.length}):` : "all kept", ...r.broken.slice(0, 40).map((x) => `  ${x}`)] : []),
        ...(pc ? ["score plan:", ...pc.lines.map((x) => `  ${x}`), pc.broken.length ? `  off the plan (${pc.broken.length}):` : "  all on the plan", ...pc.broken.slice(0, 40).map((x) => `    ${x}`)] : [])].join("\n");
    },
  },
  groove: {
    usage: "groove <project> save <name> --tracks Kick,Snare,Hat [--bars 9-12] | groove <project> list | groove <project> remove <name>", write: true,
    help: "a part written by hand kept as a pattern the generators reuse (rec 3): pattern <project> <name> plays it again (a pitched part follows the plan's chords), --feel <name> lays its timing and accents on any other pattern; drum tracks of one sound each are kept as General MIDI pieces",
    run: (o, a) => {
      const m = o.model, [verb, ...rest] = a.pos, name = rest.join(" ");
      if (verb === "list") { o.readOnly = true; return savedPatterns().map((p) => `${p.name}  ${p.kind}, ${p.bars} bars, ${p.notes?.length ?? 0} notes  ${p.tags[0]}`).join("\n") || "no saved parts yet"; }
      if (verb === "remove") { o.readOnly = true; return removeSaved(name) ? `${name} removed` : `no saved part ${name}`; }
      if (verb !== "save" || !name) throw new Error("groove <project> save <name> --tracks Kick,Snare --bars 9-12");
      const names = String(a.flags.tracks ?? "").split(",").map((x) => x.trim()).filter(Boolean);
      if (!names.length) throw new Error("--tracks: the tracks to keep, as Kick,Snare,Hat");
      const ts = names.map((n) => track(o, n));
      const range = typeof a.flags.bars === "string" ? a.flags.bars : `1-${Math.max(1, Math.ceil(m.tempoMap().barAt(songEnd(o) > 0 ? m.framesToTicks(songEnd(o)) : 0)))}`;
      const [b0, b1] = range.split("-").map(Number), bars = (b1 ?? b0) - b0 + 1;
      const kit = kitOf(m), GM: Record<string, number> = { kick: 36, snare: 38, clap: 39, rim: 37, hat: 42, openhat: 46, crash: 49, ride: 51, tom: 45, shaker: 82, perc: 75 };
      const drums = ts.every((t) => t.role === "drums" || SC.pieceOfTrack(t.name));
      const notes = ts.flatMap((t) => readBars(m, t.id, range).map((x) => {
        const piece = kit && Object.entries(kit).find(([, v]) => v.track === t.name)?.[0];
        return { pitch: drums && piece ? GM[piece] : x.note, at: x.at, length: x.length, velocity: x.velocity };
      }));
      if (!notes.length) throw new Error(`no notes on ${names.join(", ")} in bars ${range}`);
      const plan = getPlan(m), h = harmony(m).bars;
      const rootAt = (b: number) => { const bar = b0 + b, pl = plan ? SC.chordAtBar(plan, bar) : null; if (pl) return pl.root; const c = SC.parseChord(h.find((x) => x.bar === bar)?.chord ?? "N"); return c ? c.root : null; };
      const kind = drums ? "drums" : ts.every((t) => t.role === "bass") ? "bass" : "chords";
      const saved = savePart({ name, kind, bars, notes, madeFrom: `${o.name} bars ${range}`, tracks: names, bpm: m.bpm(), relativeTo: drums ? undefined : rootAt });
      o.readOnly = true;
      return `${saved.name}: ${notes.length} notes over ${bars} bars from ${names.join(", ")} kept (togeda pattern <project> "${saved.name}", or --feel "${saved.name}")`;
    },
  },
  role: {
    usage: "role <project> <track> <drums|bass|chords|lead|pad|none>", write: true, help: "what a track's part does: drum names, the harmony check and agents read it",
    run: (o, a) => {
      const [ref, r] = a.pos, t = track(o, ref ?? "");
      if (r !== "none" && !TRACK_ROLES.includes(r as TrackRole)) throw new Error(`role: ${TRACK_ROLES.join(", ")} or none`);
      o.model.setTrackRole(t.id, r === "none" ? null : r as TrackRole);
      return `${t.name}: ${r}`;
    },
  },
  alias: {
    usage: "alias <project> <#clip> <#clip>… | alias <project> <#clip> --unlink", write: true,
    help: "links MIDI clips as aliases (Bitwig's): they take the first one's notes, and a note edit to one is an edit to all",
    run: (o, a) => {
      const ids = a.pos.map((r) => clip(o, r.replace(/^#/, "")).id);
      if (a.flags.unlink) { o.model.unlinkAliases(ids); return `unlinked ${ids.length}`; }
      if (ids.length < 2) throw new Error("alias: give two clips or more (or --unlink)");
      o.model.linkAliases(ids);
      return `linked ${ids.length}: ${ids.join(", ")}`;
    },
  },
  "copy-bars": {
    usage: "copy-bars <project> <track> <1-4> --to <bar> [--track-to <track>] [--tool quantize|velocity|humanize|… with its flags]", write: true,
    help: "copies a MIDI track's bars to start at another bar (onto another track with --track-to), optionally through a note tool",
    run: (o, a) => {
      const [ref, range] = a.pos, t = track(o, ref ?? ""), f = a.flags;
      const set = { ...(f.grid ? { grid: gridOf(String(f.grid)) } : {}), ...(f.strength !== undefined ? { strength: num(f.strength, "strength") } : {}), ...(f.amount !== undefined ? { amount: Math.round(num(f.amount, "amount") * 960) } : {}),
        ...(f.from !== undefined ? { from: num(f.from, "from") } : {}), ...(f.to !== undefined && f.tool === "velocity" ? { to: num(f.to, "to") } : {}), ...(f.factor !== undefined ? { factor: num(f.factor, "factor") } : {}) };
      return copyBars(o.model, t.id, range ?? "", num(f.to, "--to bar"), { to: f["track-to"] ? track(o, String(f["track-to"])).id : undefined, tool: f.tool ? String(f.tool) as Tool : undefined, settings: set, by: by(a, o) });
    },
  },
  harmony: {
    usage: "harmony <project> [<5-8>]", help: "the MIDI tracks bar by bar: chord, notes outside the scale, clashes between tracks, notes per track; a bass above C3",
    run: (o, a) => {
      const h = harmony(o.model, a.pos[0]);
      if (a.flags.json) return h;
      return [`scale: ${h.scale ?? "none (togeda scale)"}`, ...h.bars.map((b) => `${String(b.bar).padStart(4)}  ${b.chord.padEnd(6)} ${Object.entries(b.notes).map(([k, v]) => `${k} ${v}`).join(", ")}${b.outOfScale.length ? `  · out of scale: ${b.outOfScale.join(", ")}` : ""}${b.clashes.length ? `  · clash: ${b.clashes.join("; ")}` : ""}`),
        ...(h.bassHigh.length ? [`bass above C3: ${h.bassHigh.join(", ")}`] : [])].join("\n");
    },
  },
  "midi-import": {
    usage: "midi-import <project> <file.mid> [--at <bar>] [--track <track>]", write: true, help: "a .mid as MIDI tracks (a track per part, or all onto --track)",
    run: (o, a) => {
      const file = home(String(a.pos[0] ?? ""));
      const r = importMid(o.model, new Uint8Array(readFileSync(file)), { tick: a.flags.at ? tick(o, String(a.flags.at)) : 0, track: a.flags.track ? track(o, String(a.flags.track)).id : null, name: basename(file, extname(file)), by: by(a, o) });
      return r.map((x) => `${o.model.track(x.track)?.name}: ${x.notes} notes  #${x.clip}`).join("\n");
    },
  },
  "midi-export": {
    usage: "midi-export <project> <out.mid> [#clip…]", help: "MIDI clips (or all of them) as a .mid, a part per clip",
    run: (o, a) => {
      const [out, ...refs] = a.pos;
      const bytes = exportMid(o.model, refs.length ? refs.map((r) => clip(o, r.replace(/^#/, "")).id) : null);
      const file = home(String(out));
      writeFileSync(file, bytes);
      return `${file} (${bytes.length} bytes)`;
    },
  },
  comments: {
    usage: "comments <project> [--all] [--for <agent>] [--csv <file> | --mid <file> | --frames <dir>]", help: "open comments (--all: resolved too) with their place: track and bars, and a pin on the picture's frame and spot; --csv or --mid writes them as Export Comments does (a spreadsheet, or markers for Pro Tools' memory locations, Logic and Cubase); --frames saves each pinned frame with its pin drawn on it (Mac), to look at what a comment means",
    run: async (o, a) => {
      if (a.flags.frames) return pinnedFrames(o, resolve(String(a.flags.frames)), !!a.flags.all);
      const to = a.flags.csv ?? a.flags.mid;
      if (!to) return listComments(o, !!a.flags.all, a.flags.for ? String(a.flags.for) : undefined);
      const kind = a.flags.mid ? "mid" : "csv", file = resolve(String(to));
      const r = await exportComments(o, kind, !!a.flags.all);
      writeFileSync(file, r.bytes);
      return `${r.count === 1 ? "1 comment" : `${r.count} comments`} → ${file}${r.startTc ? ` (starts at ${r.startTc}, the project's start: in Pro Tools, import it with Spot at that timecode)` : ""}`;
    },
  },
  comment: {
    usage: "comment <project> <words> [--track <track>] [--at <bar>] [--to <bar>] [--notes <#clip>[:id,id]] [--fx <n> --track <track>] [--spot x,y[,w,h] --at <bar>] [--suggest]", write: true, help: "a comment from the agent: on a track's bars, a moment, the whole project, some notes of a MIDI clip (--notes), a plug-in (--fx) or a spot on the picture's frame (--spot, parts of the frame from its top left); --suggest: a change you propose there, which the person can tap Do It on",
    run: (o, a) => {
      const words = a.pos.join(" ");
      let anchor: Parameters<typeof addComment>[2];
      if (a.flags.notes) {
        // On notes, as the piano roll's Add Comment… makes it (rec 2 of the comment menu page): all of them without ids.
        const [ref, list] = String(a.flags.notes).split(":"), c = clip(o, ref.replace(/^#/, ""));
        const ids = list ? list.split(",").filter(Boolean) : (c.notes ?? []).map((n) => n.id);
        if (!c.notes) throw new Error(`comment --notes: #${c.id} isn't a MIDI clip`);
        const gone = ids.filter((id) => !c.notes!.some((n) => n.id === id));
        if (!ids.length || gone.length) throw new Error(`comment --notes: ${ids.length ? `no note ${gone.join(", ")} in #${c.id}` : `#${c.id} has no notes`} (togeda notes lists them)`);
        anchor = { k: "clip", clip: c.id, dt: 0, dl: null, piece: { k: "notes", ids } };
      } else if (a.flags.fx) {
        if (!a.flags.track) throw new Error("comment --fx <n>: and --track, whose plug-in");
        const t = String(a.flags.track).toLowerCase() === "main" ? o.model.masterTrack()! : track(o, String(a.flags.track));
        const f = t.fx[num(a.flags.fx, "fx") - 1];
        if (!f) throw new Error(`comment --fx: ${t.name} has no plug-in ${a.flags.fx} (togeda fx lists them)`);
        anchor = { k: "time", s: a.flags.at ? tick(o, String(a.flags.at)) : 0, e: null, track: t.id, piece: { k: "fx", slot: f.key, name: f.name } };
      } else if (a.flags.spot) {
        // A pin on the picture (picture pins): --spot x,y for a point or x,y,w,h for a box, parts of the frame (0 to 1).
        const n = String(a.flags.spot).split(",").map(Number);
        if (!o.model.video()) throw new Error("comment --spot: the project has no picture");
        if (!(n.length === 2 || n.length === 4) || n.some((x) => !(x >= 0 && x <= 1)) || (n.length === 4 && (n[0] + n[2] > 1 || n[1] + n[3] > 1)))
          throw new Error("comment --spot x,y or x,y,w,h: parts of the picture from its top left, 0 to 1");
        if (!a.flags.at) throw new Error("comment --spot: and --at <bar>, the frame it's on");
        anchor = { k: "time", s: tick(o, String(a.flags.at)), e: null, track: null, piece: { k: "spot", x: n[0], y: n[1], w: n[2] ?? 0, h: n[3] ?? 0 } };
      } else anchor = a.flags.at
        ? { k: "time" as const, s: tick(o, String(a.flags.at)), e: a.flags.to ? tick(o, String(a.flags.to)) : null, track: a.flags.track ? track(o, String(a.flags.track)).id : null }
        : { k: "song" as const };
      return `comment ${addComment(o, words, anchor, by(a, o), !!a.flags.suggest)}`;
    },
  },
  reply: {
    usage: "reply <project> <comment id> <words> [--done] [--progress <what you're on>] [--choice <A> [--hint <why>] --choice <B> … --recommend A]", write: true,
    help: "an answer in a comment's thread, under the agent's name: --done resolves it; --progress shows what you're on until you answer; --choice asks with 2-6 choices to tap",
    run: (o, a) => {
      const [id, ...words] = a.pos;
      if (typeof a.flags.progress === "string") return progressOn(o, id, a.flags.progress, by(a, o));
      const choices: { label: string; hint?: string }[] = [];
      for (const [k, v] of a.order ?? []) {
        if (k === "choice" && typeof v === "string") choices.push({ label: v });
        else if (k === "hint" && typeof v === "string" && choices.length) choices[choices.length - 1].hint = v;
      }
      const rec = typeof a.flags.recommend === "string" ? a.flags.recommend.trim() : "";
      const recommend = !rec ? undefined : /^[A-Fa-f]$/.test(rec) ? rec.toUpperCase().charCodeAt(0) - 65 : choices.findIndex((c) => c.label === rec);
      if (recommend !== undefined && (recommend < 0 || recommend >= choices.length)) throw new Error(`reply: --recommend ${rec} isn't one of the choices`);
      // `reply . <id> --done "<words>"` (as the Ask Agent prompt writes it): the words came in as --done's value.
      // 4 of 6 agent runs sent it that way first, failed, read help and sent it again.
      const tail = [a.flags.done, a.flags.resolve].find((x): x is string => typeof x === "string") ?? "";
      const said = [...words, tail].filter(Boolean).join(" ");
      return replyTo(o, id, said, by(a, o), !!(a.flags.done || a.flags.resolve), choices, recommend);
    },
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
      // Notes locked for agents (piano roll pick 15) aren't deleted with their clip or track.
      const held = (ids: string[]) => ids.map((id) => o.model.clipById(id)).filter((c) => c?.nl || c?.notes?.some((n) => n.lk));
      const clips = a.pos.filter((p) => p.startsWith("#")).map((p) => clip(o, p.slice(1)).id);
      if (clips.length) {
        if (held(clips).length) throw new Error(`${held(clips).map((c) => c!.name).join(", ")}: notes locked for agents, so not deleted`);
        o.model.softDelete(clips); return `${clips.length} clip(s) deleted`;
      }
      const t = track(o, a.pos.join(" "));
      if (held(o.model.clips().filter((c) => c.span.t === t.id).map((c) => c.id)).length) throw new Error(`${t.name} has notes locked for agents, so it stays`);
      o.model.deleteTrack(t.id); return `track ${t.name} deleted`;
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
        if (!o.model.fitsAt(c.id, span.t)) throw new Error(kindClash(c, o.model.track(span.t)));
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
      if (!o.model.fitsAt(c.id, t)) throw new Error(kindClash(c, o.model.track(t)));
      // The copy sounds as the clip does: notes, warp and its markers, clip gain and its line, fades, Clip FX
      // (copyClip; it used to keep only the gain, so a copied loop lost its warp, Leo 2026-11-29).
      const id = o.model.copyClip(c.id, { ...c.span, t, s: tick(o, String(a.flags.at)) });
      if (!id) throw new Error(`${o.model.track(t)?.name} is protected`);
      return `${c.name} copied to ${o.model.track(t)?.name} at ${a.flags.at}  #${id}`;
    },
  },
  split: {
    usage: "split <project> <#clip|track…> (--at <bar>[,<bar>…] | --hits [--sensitivity 50] [--lead <track>] [--add <bar,…>] [--remove <bar,…>] | --every 1/16|1/8t|beat|bar) [--from <bar> --to <bar>]", write: true,
    help: "Split and Pro Tools' Separate Clip: at bars, --hits at every hit in each track's own audio (Separate at Transients; --lead: one track's hits on all, so a kit stays in phase; --add/--remove fix hits by hand, as Quantize Audio's preview), or --every grid line counted from each bar (Separate on Grid); nothing moves, a track means all its clips, --from/--to only inside those bars",
    run: (o, a) => {
      const m = o.model, f = a.flags;
      if (!a.pos.length) throw new Error("split: which clips (#id) or tracks");
      const modes = [f.at !== undefined, !!f.hits, f.every !== undefined].filter(Boolean).length;
      if (modes !== 1) throw new Error("split: one of --at <bar>, --hits or --every <grid>");
      if (f.at !== undefined && f.from === undefined && f.to === undefined && !String(f.at).includes(",")) {
        const ids = m.split(a.pos.map((p) => clip(o, p.replace(/^#/, "")).id), tick(o, String(f.at)));
        return `new clips: ${ids.map((i) => `#${i}`).join(" ")}`;
      }
      const { cs, at, what, r } = cutSpec(o, a, "split");
      const pieces = piecesAt(m, cs, at, r);
      if (!pieces.size) throw new Error(`split: nothing to cut ${what} (cuts within 10 ms of an edge are left out)`);
      const ids = m.cutInto(pieces);
      return `separated ${pieces.size} clip${pieces.size === 1 ? "" : "s"} into ${ids.length} ${what}: ${ids.map((i) => `#${i}`).join(" ")}`;
    },
  },
  hits: {
    usage: "hits <project> <#clip|track…> [--from <bar> --to <bar>] [--sensitivity 50] [--lead <track>]",
    help: "the hits Separate at Transients and Quantize Audio find: per track (or the lead's), each as bar, seconds and attack level; read-only",
    run: (o, a) => {
      o.readOnly = true;
      const m = o.model, f = a.flags, cs = audioClipsOf(o, a.pos, "hits"), tracks = [...new Set(cs.map((c) => c.span.t))];
      const s = f.from !== undefined ? tick(o, String(f.from)) : Math.min(...cs.map((c) => c.span.s)), e = f.to !== undefined ? tick(o, String(f.to)) : Math.max(...cs.map((c) => m.clipEnd(c)));
      const sens = f.sensitivity !== undefined ? Math.max(0, Math.min(100, num(f.sensitivity, "sensitivity"))) / 100 : 0.5;
      // From just before the first clip, so a hit on its very start counts here (a cut there would do nothing).
      const lead = f.lead ? track(o, String(f.lead)).id : null, h = hitsIn(o, tracks, s - 1, e, { sensitivity: sens, lead });
      const out: string[] = [];
      for (const t of lead ? [lead] : tracks) {
        const ts = h.cutsOf(t), dbAt = (x: number) => h.hits.find((y) => y.track === t && Math.abs(y.tick - x) < 2)?.db;
        out.push(`${m.track(t)?.name}: ${ts.length} hit${ts.length === 1 ? "" : "s"} (sensitivity ${Math.round(sens * 100)}%)`);
        for (const x of ts) { const db = dbAt(x); out.push(`  ${bar(o, x)}  ${(m.ticksToFrames(x) / RATE).toFixed(3)} s${db !== undefined ? `  ${r1(db)} dB` : ""}`); }
      }
      return out.join("\n");
    },
  },
  trim: {
    usage: "trim <project> <#clip…> [--start <bar>] [--end <bar>] [--slip <ms>]", write: true,
    help: "trims clips: --start and --end move an edge to a bar (in or out, as far as the file has audio; both is Trim to Selection), --slip moves the audio inside the clip by ms (later is +, Pro Tools' slip: edges and fades stay)",
    run: (o, a) => {
      const m = o.model, f = a.flags, out: string[] = [];
      if (f.start === undefined && f.end === undefined && f.slip === undefined) throw new Error("trim: --start, --end or --slip");
      const files = audioFiles(o);
      for (const ref of a.pos) {
        const c = clip(o, ref.replace(/^#/, ""));
        if (c.lock) throw new Error(`${c.name} is locked (Lock Clip): unlock it first`);
        const total = c.blob ? (() => { const p = files.get(c.blob!); try { return p ? probe(p, readFileSync(p)).frames : Infinity; } catch { return Infinity; } })() : Infinity;
        let span = { ...c.span };
        const c0 = c.span.s, c1 = m.clipEnd(c);
        if (f.start !== undefined) {
          const t = tick(o, String(f.start));
          if (t >= c1) throw new Error(`--start ${f.start} is at or after ${c.name}'s end (${bar(o, c1)})`);
          const off = m.ticksToSrc({ ...c, span }, t - c0), o2 = Math.max(0, span.o + off);
          const s2 = o2 === span.o + off ? t : c0 + m.srcToTicks({ ...c, span }, o2 - span.o);
          span = { ...span, s: Math.round(s2), o: o2, n: span.n - (o2 - span.o) };
        }
        if (f.end !== undefined) {
          const t = tick(o, String(f.end));
          if (t <= span.s) throw new Error(`--end ${f.end} is at or before ${c.name}'s start`);
          span.n = Math.max(1, Math.min(total - span.o, m.ticksToSrc({ ...c, span }, t - span.s)));
        }
        const before = span.o;
        if (f.slip !== undefined) {
          const d = Math.round((num(f.slip, "slip") / 1000) * RATE); // later audio: the clip starts earlier in its file
          span.o = Math.max(0, Math.min(total - span.n, span.o - d));
        }
        m.setSpan(c.id, span);
        const n = m.clipById(c.id)!, moved = ((before - n.span.o) / RATE) * 1000;
        const stop = f.slip !== undefined && Math.abs(moved - num(f.slip, "slip")) > 0.05 ? (n.span.o === 0 ? " (the file starts there)" : " (the file ends there)") : "";
        out.push(`${n.name}  ${bar(o, n.span.s)} to ${bar(o, m.clipEnd(n))}${f.slip !== undefined ? `, audio ${moved >= 0 ? "later" : "earlier"} by ${Math.abs(moved).toFixed(1)} ms${stop}` : ""}`);
      }
      return out.join("\n");
    },
  },
  kit: {
    usage: "kit <project> <#clip|track…> [--hits [--sensitivity 50] [--add …] [--remove …] | --every 1/16|beat|bar | --at <bar,…>] [--from <bar> --to <bar>] [--name …]", write: true,
    help: "a drum kit in Apple's AUSampler (Mac): with --hits, --every or --at the clips are sliced there (Slice to MIDI Track), else each clip is one pad (New Drum Kit); the pads go on keys 36 up, each a WAV in Audio Files, on a new MIDI track whose MIDI clip plays them where the audio was (the audio clips are muted); then move, quantize or rewrite the notes (togeda notes, midi)",
    run: (o, a) => {
      const m = o.model, f = a.flags;
      if (!a.pos.length) throw new Error("kit: which clips (#id) or tracks");
      const slicing = f.hits || f.every !== undefined || f.at !== undefined;
      let pieces: KitPiece[] = [];
      if (slicing) {
        const { cs, at, r } = cutSpec(o, a, "kit");
        const cut = piecesAt(m, cs, at, r);
        for (const c of cs) for (const [x, y] of cut.get(c.id) ?? [[c.span.o, c.span.o + c.span.n] as [number, number]]) {
          const t = c.span.s + m.srcToTicks(c, x - c.span.o);
          if (!r || (t >= r.s - 1 && t < r.e)) pieces.push({ clip: c, a: x, b: y });
        }
      } else pieces = audioClipsOf(o, a.pos, "kit").filter((c) => !c.lane).map((c) => ({ clip: c, a: c.span.o, b: c.span.o + c.span.n }));
      const plan = kitPlan(m, pieces), first = plan.pads[0].clip;
      const name = typeof f.name === "string" ? f.name.slice(0, 64) : `${first.name.replace(/ Slice \d+$/, "")} Kit`;
      const tmp = mkdtempSync(join(tmpdir(), "togeda-kit-")), hashes: string[] = [];
      try {
        plan.pads.forEach((p, i) => {
          const all = clipPcm(o, p.clip), src = p.clip.ch != null ? [all[p.clip.ch] ?? all[0]] : all.slice(0, 2);
          const x = Math.max(0, p.a), y = Math.min(src[0].length, p.b), fade = Math.min(Math.round(RATE * 0.002), Math.floor((y - x) / 4));
          const chs = src.map((ch) => { const r = ch.slice(x, y); for (let k = 0; k < fade; k++) { r[k] *= k / fade; r[r.length - 1 - k] *= k / fade; } return r; });
          const path = join(tmp, `${first.name.slice(0, 40).replace(/[\/\\:*?"<>|]/g, " ")} Slice ${String(i + 1).padStart(2, "0")}.wav`);
          writeFileSync(path, floatWav(chs, new Uint8Array(0)));
          hashes.push(addAudio(o, path).hash);
        });
      } finally { rmSync(tmp, { recursive: true, force: true }); }
      const made = placeKit(m, plan, hashes, { name, after: first.span.t });
      m.setClipLook([...new Set(pieces.map((p) => p.clip.id))], { mute: true });
      return [`${name}: ${plan.pads.length} pad${plan.pads.length === 1 ? "" : "s"} in AUSampler on ${plan.pads.length === 1 ? `key ${KIT_FIRST_KEY}` : `keys ${KIT_FIRST_KEY}-${KIT_FIRST_KEY + plan.pads.length - 1}`}, ${plan.notes.length} note${plan.notes.length === 1 ? "" : "s"} in #${made.clip} where the audio was (now muted)`,
        ...(process.platform === "darwin" ? [] : ["  AUSampler is a Mac plug-in: the kit plays on a Mac"])].join("\n");
    },
  },
  heal: {
    usage: "heal <project> <#clip|track…>", write: true, help: "Heal (Pro Tools' Heal Separation): joins pieces of one clip that still sit end to end with the same gain",
    run: (o, a) => {
      const ids = o.model.heal(audioClipsOf(o, a.pos, "heal").map((c) => c.id));
      return ids.length ? `healed into ${ids.length} clip${ids.length === 1 ? "" : "s"}: ${ids.map((i) => `#${i}`).join(" ")}` : "nothing to heal: no pieces of one clip end to end with the same gain";
    },
  },
  cut: {
    usage: "cut <project> <track…> --from <bar> --to <bar> [--close]", write: true,
    help: "Delete on a range: the audio between the bars goes from those tracks only, clips cut at its edges; --close also moves their later clips up (Delete and Close Gap, Pro Tools' Shuffle). For the whole project: time delete",
    run: (o, a) => {
      const m = o.model, ts = a.pos.map((r) => track(o, r).id);
      if (!ts.length || a.flags.from === undefined || a.flags.to === undefined) throw new Error("cut <project> <track…> --from <bar> --to <bar>");
      const s = tick(o, String(a.flags.from)), e = tick(o, String(a.flags.to));
      if (e <= s) throw new Error("cut: --to must be after --from");
      const shut = ts.filter((t) => m.shut(t));
      if (shut.length) throw new Error(`${shut.map((t) => m.track(t)?.name).join(", ")}: protected`);
      if (a.flags.close) m.deleteTimeOn(ts, s, e); else m.clearRange(ts, s, e);
      return `${a.flags.close ? "deleted and closed the gap" : "cleared"} ${bar(o, s)} to ${bar(o, e)} on ${ts.map((t) => m.track(t)?.name).join(", ")}`;
    },
  },
  normalize: {
    usage: "normalize <project> <#clip|track…> [--peak -1] [--loudest]", write: true,
    help: "Normalize: clip gain so each clip peaks at --peak dBFS (or, --loudest, the loudest of them, the rest keeping their balance); the file stays as it is",
    run: (o, a) => {
      const m = o.model, cs = audioClipsOf(o, a.pos, "normalize"), target = a.flags.peak !== undefined ? num(a.flags.peak, "peak") : -1;
      if (target > 0 || target < -60) throw new Error("--peak: -60 to 0 dBFS");
      const chans = (c: Clip) => { const all = clipPcm(o, c); return c.ch != null ? [all[c.ch] ?? all[0]] : all.slice(0, 2); };
      const peaks = cs.map((c) => peakDb(chans(c), c));
      if (!peaks.some(Number.isFinite)) throw new Error("those clips are silent: nothing to normalize");
      const gains = normalGains(cs, peaks, target, !a.flags.loudest);
      cs.forEach((c, i) => { if (gains[i] !== c.gainDb) m.setClip(c.id, { gainDb: gains[i] }); });
      return cs.map((c, i) => `${c.name}  clip gain ${gains[i] > 0 ? "+" : ""}${gains[i].toFixed(1)} dB${Number.isFinite(peaks[i]) ? ` (peaks at ${r1(peaks[i] + gains[i])} dBFS)` : " (silent)"}`).join("\n");
    },
  },
  reverse: {
    usage: "reverse <project> <#clip…>", write: true,
    help: "Reverse: the clips play their audio backwards from a new file in Audio Files (2 s handles either side, so they still trim); where they sit and how long they last stay",
    run: (o, a) => {
      const m = o.model, cs = audioClipsOf(o, a.pos, "reverse").filter((c) => !c.lane), groups = new Map<string, Clip[]>();
      for (const c of cs) { const k = `${c.blob}:${c.ch ?? ""}`; groups.set(k, [...(groups.get(k) ?? []), c]); }
      const tmp = mkdtempSync(join(tmpdir(), "togeda-reverse-")), done: string[] = [];
      try {
        for (const list of groups.values()) {
          const all = clipPcm(o, list[0]), src = list[0].ch != null ? [all[list[0].ch!] ?? all[0]] : all.slice(0, 2), frames = src[0].length;
          let lo = Infinity, hi = 0;
          for (const c of list) { lo = Math.min(lo, c.span.o); hi = Math.min(frames, Math.max(hi, c.span.o + c.span.n)); }
          lo = Math.max(0, lo - 2 * RATE); hi = Math.min(frames, hi + 2 * RATE);
          const outCh = src.map((ch) => { const r = new Float32Array(hi - lo); for (let i = 0; i < r.length; i++) r[i] = ch[hi - 1 - i]; return r; });
          const path = join(tmp, `${list[0].name.slice(0, 50).replace(/[\/\\:*?"<>|]/g, " ")} Reversed.wav`);
          writeFileSync(path, floatWav(outCh, new Uint8Array(0)));
          const file = addAudio(o, path);
          for (const c of list) { const p = reversedPlace(c, lo, hi); m.reverseClip(c.id, file.hash, p.o, p.gp, p.wm); done.push(`${c.name} #${c.id}`); }
        }
      } finally { rmSync(tmp, { recursive: true, force: true }); }
      return `reversed ${done.length} clip${done.length === 1 ? "" : "s"}: ${done.join(", ")}`;
    },
  },
  consolidate: {
    usage: "consolidate <project> <track…> [--from <bar> --to <bar>]", write: true,
    help: "Consolidate: what plays on each track between the bars (its clips' gain, fades, crossfades and warping; not the fader or plug-ins) becomes one new clip there, gaps as silence; whole clips' span when no bars are given; tracks with takes are left out",
    run: async (o, a) => {
      const m = o.model, out: string[] = [];
      const tmp = mkdtempSync(join(tmpdir(), "togeda-consolidate-"));
      try {
        for (const ref of a.pos) {
          const t = track(o, ref);
          if (t.kind !== "audio" || t.midi || t.group || t.vca) throw new Error(`${t.name}: Consolidate is for audio tracks`);
          if (t.lanes.length) throw new Error(`${t.name} has takes: use the takes you want, then commit the track`);
          if (m.shut(t.id)) throw new Error(`${t.name} is protected`);
          const own = m.clips().filter((c) => c.span.t === t.id && !c.lane && !c.mute && c.blob);
          if (!own.length) throw new Error(`${t.name} has no audio clips`);
          const s = a.flags.from !== undefined ? tick(o, String(a.flags.from)) : Math.min(...own.map((c) => c.span.s));
          const e = a.flags.to !== undefined ? tick(o, String(a.flags.to)) : Math.max(...own.map((c) => m.clipEnd(c)));
          const inside = own.filter((c) => c.span.s < e && m.clipEnd(c) > s).sort((x, y) => x.span.s - y.span.s);
          if (!inside.length || e <= s) throw new Error(`${t.name}: no audio between ${bar(o, s)} and ${bar(o, e)}`);
          // The track alone, before its fader and plug-ins: a copy of the project with the track at unity, centered, unmuted, unsoloed and no automation.
          const name = (inside[0].name || t.name).slice(0, 50);
          const file = join(tmp, `${name.replace(/[\/\\:*?"<>|]/g, " ")} Consolidated.wav`);
          const doc = o.doc.fork(), copy: Open = { ...o, doc, model: new Model(doc as never, "agent") };
          copy.model.setTrack(t.id, { volumeDb: 0, pan: 0, mute: false });
          for (const target of ["vol", "pan"]) if (copy.model.autoLane(t.id, target)) copy.model.setAutoRead(t.id, target, false);
          await bounce(copy, { out: file, tail: 0, tailGiven: true, fromTick: s, toTick: e, from: bar(o, s), to: bar(o, e), track: t.id, dry: true });
          const got = addAudio(o, file);
          m.clearRange([t.id], s, e, false);
          const id = m.addClip({ track: t.id, tick: s, blob: got.hash, frames: got.frames, name: inside[0].name || t.name }, false);
          m.doc.commit();
          out.push(`${t.name}: ${inside.length} clip${inside.length === 1 ? "" : "s"} from ${bar(o, s)} to ${bar(o, e)} → #${id} (Audio Files/${basename(file)})`);
        }
      } finally { rmSync(tmp, { recursive: true, force: true }); }
      return out.join("\n");
    },
  },
  gain: {
    usage: "gain <project> <#clip…> <dB>", write: true, help: "clip gain",
    run: (o, a) => { const db = num(a.pos.pop(), "dB"); for (const p of a.pos) o.model.setClip(clip(o, p.replace(/^#/, "")).id, { gainDb: db }); return `${a.pos.length} clip(s) at ${db} dB`; },
  },
  fade: {
    usage: "fade <project> <#clip|track…> [--in seconds] [--out seconds] [--shape lin|eqp|fast|slow] [--in-shape …] [--out-shape …] [--xf ms [--place before|center|after] [--link auto|eqp|lin]]", write: true,
    help: "fades as the Fades dialog makes them: in and out lengths and shapes (Linear, Equal Power, Fast Start, Slow Start); --xf crossfades the edits where these clips meet their neighbors (between them when several), before, centered on or after the cut, equal power or gain (auto: gain inside one recording); a track means all its clips",
    run: (o, a) => {
      const m = o.model;
      const SHAPES: Record<string, FadeShape> = { lin: "lin", linear: "lin", eqp: "eqp", power: "eqp", fast: 0.5, slow: -0.5 };
      const shapeOf = (f: string): FadeShape | undefined => {
        const v = a.flags[f] ?? a.flags.shape;
        if (v === undefined) return undefined;
        const x = SHAPES[String(v).toLowerCase()];
        if (x === undefined) throw new Error(`--${a.flags[f] !== undefined ? f : "shape"} ${v}: lin, eqp, fast or slow`);
        return x;
      };
      const cs = new Map<string, Clip>();
      for (const p of a.pos) {
        if (p.startsWith("#") || m.clipById(p)) { const c = clip(o, p.replace(/^#/, "")); cs.set(c.id, c); continue; }
        const t = track(o, p);
        for (const c of m.lane(t.id, null).items) if (c.blob) cs.set(c.id, c);
      }
      if (!cs.size) throw new Error("fade: which clips (#id) or tracks");
      const files = audioFiles(o), lenOf = new Map<string, number | undefined>();
      const framesOf = (c: Clip) => {
        if (!c.blob) return undefined;
        if (!lenOf.has(c.blob)) { const path = files.get(c.blob); let f: number | undefined; try { f = path ? probe(path, readFileSync(path)).frames : undefined; } catch { f = undefined; } lenOf.set(c.blob, f); }
        return lenOf.get(c.blob);
      };
      type Edit = { fades: Fades; xf: number | null; xs?: "eqp" | "lin" | null };
      const next = new Map<string, Edit>();
      const get = (c: Clip): Edit => next.get(c.id) ?? { fades: [...fadesOf(c, framesOf(c))] as Fades, xf: c.xf };
      let crossed = 0;
      const xfMs = a.flags.xf !== undefined ? num(a.flags.xf, "xf") : null;
      const after = new Set<string>(), before = new Set<string>();
      if (xfMs !== null) {
        const place = String(a.flags.place ?? "before"), link = String(a.flags.link ?? "auto");
        if (!["before", "center", "after"].includes(place)) throw new Error(`--place ${place}: before, center or after`);
        if (!["auto", "eqp", "lin"].includes(link)) throw new Error(`--link ${link}: auto, eqp or lin`);
        const len = m.framesToTicks((m.rate() * xfMs) / 1000), sel = new Set(cs.keys());
        for (const t of new Set([...cs.values()].map((c) => c.span.t))) {
          const lane = m.lane(t, null).items.filter((c) => c.blob), ends = new Map(lane.map((c) => [`${Math.round(m.clipEnd(c))}`, c]));
          for (const bc of lane) {
            const at = Math.round(bc.span.s), ac = [0, -1, 1].map((d) => ends.get(`${at + d}`)).find((x) => x && x !== bc);
            if (!ac || !(sel.size > 1 ? sel.has(ac.id) && sel.has(bc.id) : sel.has(ac.id) || sel.has(bc.id))) continue;
            const fa = framesOf(ac), af = fa === undefined ? Infinity : fa - (ac.span.o + ac.span.n);
            const back = m.srcToTicks(bc, bc.span.o, 0), fwd = Number.isFinite(af) ? m.srcToTicks(ac, Math.max(0, af), ac.span.o + ac.span.n) : Infinity;
            let pre = place === "before" ? len : place === "center" ? len / 2 : 0, post = len - pre;
            pre = Math.min(pre, back, m.lengthTicks(ac)); post = Math.min(post, fwd, m.lengthTicks(bc));
            if (pre + post < 1) continue;
            const e = get(bc);
            e.fades = [Math.max(0, m.ticksToSrc(bc, post)), e.fades[1], "eqp", e.fades[3]];
            e.xf = -m.ticksToSrc(bc, -pre);
            e.xs = link === "auto" ? null : (link as "eqp" | "lin");
            next.set(bc.id, e);
            before.add(ac.id); after.add(bc.id);
            crossed++;
          }
        }
      }
      const inShape = shapeOf("in-shape"), outShape = shapeOf("out-shape");
      const setIn = a.flags.in !== undefined || inShape !== undefined, setOut = a.flags.out !== undefined || outShape !== undefined;
      let faded = 0;
      for (const c of cs.values()) {
        const doIn = setIn && !after.has(c.id), doOut = setOut && !before.has(c.id);
        if (!doIn && !doOut) continue;
        const e = get(c), n = c.span.n, fr = (sec: number) => Math.round(sec * m.rate() * m.warpSpeed(c));
        let fin = doIn && a.flags.in !== undefined ? fr(num(a.flags.in, "in")) : e.fades[0], fout = doOut && a.flags.out !== undefined ? fr(num(a.flags.out, "out")) : e.fades[1];
        if (fin + fout > n) { const want = fin + fout; fin = Math.floor((fin / want) * n); fout = Math.floor((fout / want) * n); }
        e.fades = [fin, fout, doIn && inShape !== undefined ? inShape : e.fades[2], doOut && outShape !== undefined ? outShape : e.fades[3]];
        next.set(c.id, e);
        faded++;
      }
      if (!next.size) throw new Error(xfMs !== null ? "fade --xf: no clips meet here (a crossfade goes where one clip ends and the next starts)" : "fade: give --in, --out, a --shape or --xf");
      m.setFades([...next].map(([id, e]) => ({ id, ...e })));
      return [crossed ? `crossfaded ${crossed} edit${crossed === 1 ? "" : "s"}` : "", faded ? `faded ${faded} clip${faded === 1 ? "" : "s"}` : ""].filter(Boolean).join(" and ");
    },
  },
  compare: {
    usage: "compare <project> <reference.wav…> [--deep] [--taste <profile>] | --before [--runs n] | --since 10m | --with <project> [--from <bar>] [--to <bar>]",
    help: "the mix next to references (averaged), itself before the last run, or another project: loudness, dynamics, 10 bands, width, tempo, key, streaming, suggested commands; --deep: section by section, the arrangement, the groove and the low end against the first reference, how yours goes as heard (listen), its monotony and its transitions next to theirs; --taste: where it falls outside a taste profile's ranges",
    run: (o, a) => compare(o, a.pos, { ...rangeOf(a),
      before: !!a.flags.before, runs: a.flags.runs ? num(a.flags.runs, "runs") : undefined, since: a.flags.since ? String(a.flags.since) : undefined,
      with: a.flags.with ? String(a.flags.with) : undefined, deep: !!a.flags.deep, taste: a.flags.taste ? String(a.flags.taste) : undefined }),
  },
  match: {
    usage: "match <project> <reference.wav> [--track <track|main>] [--from <bar>] [--to <bar>]", write: true,
    help: "EQ match: an EQ (Apple's AUNBandEQ, on every Mac) on Main or a track, set from the octave-band differences to the reference: half of each gap of 2 dB or more, ±6 dB at most, shelves at the ends; then compare --before tells if it got closer",
    run: async (o, a) => eqMatch(o, a),
  },
  ab: {
    usage: "ab <project> <reference.wav> [--from <bar> --to <bar>] [--seconds 10] [--out <file>]",
    help: "a level-matched A/B: your mix (its loudest stretch, or the bars given) then the reference's loudest stretch, both at -16 LUFS, twice, as one WAV in Bounced Files/ (and A and B apart), to judge by ear without louder-sounds-better",
    run: async (o, a) => abClips(o, a),
  },
  level: {
    usage: "level <project> [--target -20] [--tracks Bass,Keys]", write: true,
    help: "gain staging: each track's fader so it plays at the target LUFS in the mix (not tracks with volume automation)",
    run: (o, a) => level(o, { target: a.flags.target !== undefined ? num(a.flags.target, "target") : -20, only: a.flags.tracks ? String(a.flags.tracks).split(",") : undefined }),
  },
  brief: {
    usage: "brief <project> [<text> | --file <f> | --add <line>]", write: true,
    help: "the plan in the project's Notes (what was asked, the reference, mood, length, sections): show it, write it, or add a line",
    run: (o, a) => {
      const m = o.model;
      if (a.flags.file) m.setNotes(readFileSync(resolve(String(a.flags.file)), "utf8"));
      else if (a.flags.add) m.setNotes(`${m.notes()}${m.notes() && !m.notes().endsWith("\n") ? "\n" : ""}${String(a.flags.add)}`);
      else if (a.pos.length) m.setNotes(a.pos.join(" "));
      else { o.readOnly = true; return m.notes() || "no notes yet"; }
      o.doc.commit();
      return m.notes();
    },
  },
  analyze: {
    usage: "analyze <project> [--from <bar>] [--to <bar>] [--at <track>/<plug-in> | --vs [last|<runs>|<10m>|<backup.togeda>]]",
    help: "the mix in numbers: loudness (and per section), peaks, clipping, low/mid/high balance, silence, mono, each track's share; --at: what one plug-in does here (its chain before and with it, in words); --vs: what changed audibly since the last run (or n runs, an age, a backup), with the edits",
    run: (o, a) => {
      if (a.flags.at && a.flags.vs) throw new Error("analyze: --at or --vs, not both");
      if (typeof a.flags.at === "string") { o.readOnly = true; return analyzeAt(o, a.flags.at, rangeOf(a)); }
      if (a.flags.vs) { o.readOnly = true; return analyzeVs(o, a.flags.vs as string | true, rangeOf(a)); }
      return analyze(o, rangeOf(a));
    },
  },
  diff: {
    usage: "diff <project> [--runs n | --since 10m|<time> | --comment <id>]",
    help: "what changed since before the last named run (or the last n runs, a time, or what the person heard when they wrote a comment): tracks, clips, mix, plug-ins, automation",
    run: (o, a) => {
      const was = a.flags.comment ? heardOpen(o, String(a.flags.comment))
        : before(o, { since: a.flags.since ? String(a.flags.since) : undefined, runs: a.flags.runs ? num(a.flags.runs, "runs") : undefined });
      const c = changes(data(was), data(o));
      return c.length ? c.map(changeLine).join("\n") : "no changes";
    },
  },
  // Agents and the window (Leo 2026-11-29, "do recs and 5" on agent ↔ app comms): the window answers through the
  // project folder's inbox while it has the project open.
  selection: {
    usage: "selection <project> [--json]",
    help: "what you have selected in the Togeda window now: tracks, a time range, clips, notes, the playhead (the project must be open there)",
    run: async (o) => {
      o.readOnly = true;
      const r = await windowAsk(o, { op: "selection" });
      if (jsonOut) return r;
      const lines = [`playhead ${r.playhead}${r.playing ? " (playing)" : ""}`];
      if (r.tracks?.length) lines.push(`tracks: ${r.tracks.join(", ")}`);
      if (r.range) lines.push(`range: ${r.range.from} to ${r.range.to} on ${r.range.tracks.join(", ")}`);
      for (const c of r.clips ?? []) lines.push(`clip ${c.name} on ${c.track}, ${c.from}-${c.to}  #${c.id}`);
      if (r.notes) lines.push(`${r.notes.count} notes selected in #${r.notes.clip}${r.notes.notes?.length ? `: ${r.notes.notes.map((n: { pitch: string; at: number }) => `${n.pitch}@${n.at}`).join(" ")}` : ""}`);
      return lines.length > 1 ? lines.join("\n") : `${lines[0]}\nnothing selected`;
    },
  },
  show: {
    usage: "show <project> <bar>[-<bar>] [--track <track>] [--play]",
    help: "points the person at bars in the Togeda window: selects them (on one track with --track), scrolls there and moves the playhead; --play plays from there",
    run: async (o, a) => {
      o.readOnly = true;
      const [from, to] = String(a.pos[0] ?? "").split("-");
      if (!from) throw new Error("show <project> <bar>[-<bar>]: which bars, like 17-25");
      const r = await windowAsk(o, { op: "show", from, to: to ?? null, track: typeof a.flags.track === "string" ? a.flags.track : null, play: !!a.flags.play });
      return `shown ${r.shown.from} to ${r.shown.to}${r.shown.track ? ` on ${r.shown.track}` : ""}${r.playing ? ", playing" : ""}`;
    },
  },
  history: {
    usage: "history <project> [--all]", help: "the named edits, newest first (agents' runs: \"<agent>: <what>\"); --all adds the window's own",
    run: (o, a) => {
      const rows: { t: number; l: number; msg: string; peer: string }[] = [];
      for (const [peer, list] of o.doc.getAllChanges()) for (const c of list) if (c.message || a.flags.all) rows.push({ t: c.timestamp, l: c.lamport, msg: c.message ?? "(edit)", peer: String(peer) });
      rows.sort((x, y) => y.t - x.t || y.l - x.l);
      // One run's commits once (by peer); two runs of the same command, in the same second, both.
      const seen = new Set<string>();
      return rows.filter((r) => { const k = `${r.peer}|${r.t}|${r.msg}`; if (seen.has(k)) return false; seen.add(k); return true; })
        .slice(0, 50).map((r) => `${r.t ? new Date(r.t * 1000).toISOString().replace("T", " ").slice(0, 19) : "(no time)          "}  ${r.msg}`).join("\n") || "no named edits";
    },
  },
  bounce: {
    usage: "bounce <project> [<out>] [--from <bar>] [--to <bar>] [--track <track> | --stems] [--heard] [--tail s] [--dry]",
    help: "the mix (or a track's stem, or every track's) as 24-bit WAV in Bounced Files/, with LUFS and true peak; a range with --from/--to",
    run: (o, a) => bounce(o, {
      out: a.pos[0], tail: a.flags.tail ? num(a.flags.tail, "tail") : 0, tailGiven: a.flags.tail !== undefined || !!a.flags.to,
      ...rangeOf(a),
      track: typeof a.flags.track === "string" ? a.flags.track : undefined, stems: !!a.flags.stems, heard: !!a.flags.heard, dry: !!a.flags.dry, app: !!a.flags.app,
    }),
  },
  warm: {
    usage: "warm <project>",
    help: "the project's plug-ins printed now, silently, into the print cache (and kept loaded under serve), so the next bounce is quick; serve does it by itself for a project it opens",
    run: (o) => warmUp(o),
  },
  fx: {
    usage: "fx <project> <track|main> [add <plug-in> [--at n] | rack <n…> [--name …] | macro <rack> [<1-8> [value] [--map <plug-in>/<param> [--min --max]] [--unmap …] [--name …]] | remove <n> | bypass <n> on|off | move <n> <to> | param <n> <param> <0-1 | value in its units: -16dB, 4:1, 30ms, a word> | show <n> | presets <n> [words] | preset <n> <name|number> | patch <n> <name or filters> | fxrack <n> <rack preset> [--part n] | effect <n> <effect> …]",
    write: true,
    help: "a track's plug-ins: list (no action), add one by name or id, group some into a rack and map, name and turn its macros, remove, bypass, reorder, set a parameter (0-1, or in the plug-in's own units, found on its scale; prints the plug-in's own text), show one's parameters as the plug-in shows them now, list its own presets or load one by name; Omnisphere (Spectrasonics): load a patch from the person's library, an FX rack preset or one effect",
    run: async (o, a) => {
      const [tname, action, ...args] = a.pos;
      const m = o.model;
      const t = (tname ?? "").toLowerCase() === "main" ? m.masterTrack() : track(o, tname ?? "");
      if (!t) throw new Error("no track");
      const list = () => m.track(t.id)?.fx ?? m.masterTrack()?.fx ?? [];
      const lines = () => list().map((f, i) => { const pr = presetName(storedState(o, f)); return `${i + 1} ${f.name}${pr ? `: ${pr}` : ""}  ${f.vendor} ${f.format}${f.bypass ? "  bypassed" : ""}  [${f.key}]`; }).join("\n") || `${t.name} has no plug-ins`;
      if (!action) { o.readOnly = true; return lines(); }
      if (action === "add") {
        const p = findPlugin(args.join(" "));
        const key = newKey();
        // An instrument (an AU music device, a VST3 "Instrument", a CLAP instrument) goes first and plays the notes.
        const inst = isInstrument(p);
        if (inst && !t.midi) throw new Error(`${p.name} is an instrument: put it on a MIDI track (togeda midi-track)`);
        m.addFx(t.id, { key, plugin: p.id, name: p.name, vendor: p.vendor, format: p.format, ...(inst ? { inst: true } : {}) }, a.flags.at === undefined);
        if (a.flags.at !== undefined) { m.placeFx(t.id, key, Math.max(0, num(a.flags.at, "at") - 1)); m.doc.commit(); }
        // Its parameters' names and settings, from the plug-in itself, as the app saves them.
        const fresh = m.track(t.id) ?? m.masterTrack();
        if (fresh) await learnParams(o, fresh, [key]).catch(() => 0);
        return lines();
      }
      if (action === "rack") {
        // Group plug-ins into a rack (Cmd+G in Track View), in chain order: fx <t> rack 2 3.
        const keys = args.map((r) => slot(m.track(t.id) ?? t, r).key);
        if (!keys.length) throw new Error("rack <n…>: the plug-ins to group");
        const id = m.groupFx(t.id, keys);
        if (!id) throw new Error(`${t.name} is protected`);
        if (a.flags.name) m.setRack(t.id, id, { name: String(a.flags.name).slice(0, 64) });
        return `${keys.length} plug-ins in a rack (${(m.track(t.id) ?? m.masterTrack())?.racks.find((r) => r.id === id)?.name ?? "Rack"})`;
      }
      if (action === "macro") {
        // A rack's macros (Live's Map mode): fx <t> macro <rack> <1-8> [value] [--map <plug-in>/<param> [--min 0 --max 1]] [--unmap <plug-in>/<param>] [--name …]; no macro lists them.
        const cur = () => m.track(t.id) ?? m.masterTrack() ?? t;
        const racks = cur().racks, rref = args[0] ?? "";
        const rack = racks.find((r) => r.id === rref || r.name.toLowerCase() === rref.toLowerCase()) ?? (/^\d+$/.test(rref) ? racks[Number(rref) - 1] : undefined);
        if (!rack) throw new Error(`no rack ${rref || "named"} on ${t.name}; racks: ${racks.map((r, i) => `${i + 1} ${r.name}`).join(", ") || "none (fx … rack <n…> makes one)"}`);
        const nameOf = (mp: { slot: string; param: string }) => { const f = cur().fx.find((x) => x.key === mp.slot); return `${f?.name ?? mp.slot}/${f?.info?.find((x) => x.id === mp.param)?.name ?? mp.param}`; };
        const show = () => cur().racks.find((r) => r.id === rack.id)!.macros.map((mc, i) => mc.maps.length || mc.name ? `${i + 1} ${mc.name ?? ""}${mc.name ? " " : ""}${round(mc.v, 3)}: ${mc.maps.map((mp) => `${nameOf(mp)} ${round(mp.min, 3)}..${round(mp.max, 3)}`).join(", ") || "nothing mapped"}` : "").filter(Boolean).join("\n") || `${rack.name} has no macros mapped`;
        if (args[1] === undefined) { o.readOnly = true; return show(); }
        const n = num(args[1], "macro") - 1;
        if (!Number.isInteger(n) || n < 0 || n >= 8) throw new Error("a macro is 1 to 8");
        const param = (spec: string) => {
          const cut = spec.lastIndexOf("/");
          if (cut <= 0) throw new Error(`"${spec}": a parameter is <plug-in>/<parameter>, like "Pro-Q 3/Gain" or "2/gain"`);
          const f = slot(cur(), spec.slice(0, cut));
          if (f.rack !== rack.id) throw new Error(`${f.name} isn't in ${rack.name}`);
          const want = spec.slice(cut + 1), info = f.info?.find((x) => x.id === want || x.name.toLowerCase() === want.toLowerCase());
          if (f.info?.length && !info) throw new Error(`${f.name} has no parameter "${want}" (fx … show lists them)`);
          return { f, id: info?.id ?? want };
        };
        if (a.flags.unmap) { const { f, id } = param(String(a.flags.unmap)); m.unmapMacro(t.id, rack.id, n, f.key, id); }
        if (a.flags.map) {
          const { f, id } = param(String(a.flags.map));
          m.mapMacro(t.id, rack.id, n, f.key, id, f.params[id] ?? 0.5, false);
          if (a.flags.min !== undefined || a.flags.max !== undefined) m.setMacroRange(t.id, rack.id, n, f.key, id, a.flags.min !== undefined ? num(a.flags.min, "min") : 0, a.flags.max !== undefined ? num(a.flags.max, "max") : 1);
        }
        if (a.flags.name !== undefined) m.setMacroName(t.id, rack.id, n, String(a.flags.name) || null);
        if (args[2] !== undefined) {
          // Turning it moves what it maps, as the knob does (macroValue), saved as the plug-ins' values.
          const v = Math.max(0, Math.min(1, num(args[2], "value (0-1)")));
          m.setMacro(t.id, rack.id, n, v, false);
          for (const mp of cur().racks.find((r) => r.id === rack.id)!.macros[n].maps) m.setFxParam(t.id, mp.slot, mp.param, macroValue(mp, v), false);
          m.doc.commit();
        }
        return show();
      }
      let s = slot(m.track(t.id) ?? t, args[0] ?? "");
      // No names yet (added before, never loaded): read them from the plug-in first, and keep them.
      const learned = (action === "show" || action === "param") && !s.info?.length && !!await learnParams(o, m.track(t.id) ?? m.masterTrack() ?? t, [s.key]).catch(() => 0);
      if (learned) s = slot(m.track(t.id) ?? m.masterTrack() ?? t, s.key);
      if (action === "remove") m.removeFx(t.id, s.key);
      else if (action === "bypass") m.setFxBypass(t.id, s.key, args[1] !== "off");
      else if (action === "move") { m.placeFx(t.id, s.key, Math.max(0, num(args[1], "to") - 1)); m.doc.commit(); }
      else if (action === "param") {
        const want = args[1] ?? "", value = args.slice(2).join(" ");
        if (!value) throw new Error("param <n> <parameter> <value>: 0-1, or in the plug-in's units (-16dB, 4:1, 30ms)");
        // Through the plug-in host: its own text back, and values in its units (Leo 2026-11-28).
        const r = await setParamShown(o, m.track(t.id) ?? m.masterTrack() ?? t, s, want, value).catch((e) => { if (inUnits(value)) throw e; return null; });
        if (r) return `${s.name}  ${r.name}  ${r.text}  (${round(r.v, 4)})${r.asked ? `\n  ${r.asked}: set to the nearest` : ""}`;
        if (inUnits(value)) throw new Error(NO_HOST);
        const info = s.info?.find((p) => p.id === want || p.name.toLowerCase() === want.toLowerCase());
        m.setFxParam(t.id, s.key, info?.id ?? want, Math.max(0, Math.min(1, num(value, "value (0-1)"))));
      } else if (action === "show") {
        // The plug-in's own text for each value (Leo 2026-11-28): read again from the plug-in when a value was set
        // without it (auto, the TUI, an older run), so "Threshold" says -16.0 dB, not 0.6.
        const cur = s, now = new Map<string, { id: string; text: string; v: number }[]>();
        // Kept by what decides them (headless speed rec 5): the plug-in, its settings and its parameter values. A
        // second show of the same settings reads no plug-in (Omnisphere 1.9 s → instant).
        const st = slotState(o, s);
        const textKey = createHash("sha256").update(JSON.stringify([s.plugin, s.stateHash ?? (st ? createHash("sha256").update(st).digest("hex") : null), s.params])).digest("hex");
        const textFile = join(KEEP, "cache", "fx-texts", `${textKey}.json`);
        try { now.set(s.key, JSON.parse(readFileSync(textFile, "utf8"))); } catch { /* not yet */ }
        if (!learned && !now.has(s.key)) {
          await learnParams(o, m.track(t.id) ?? m.masterTrack() ?? t, [s.key], now).catch(() => 0);
          if (now.has(s.key)) { mkdirSync(dirname(textFile), { recursive: true }); writeFileSync(textFile, JSON.stringify(now.get(s.key))); }
        }
        const live = new Map((now.get(s.key) ?? []).map((x) => [x.id, x]));
        o.readOnly = !learned;
        const p = cur.params, info = (cur.info ?? []).map((x) => ({ ...x, text: live.get(x.id)?.text ?? x.text, v: live.get(x.id)?.v ?? p[x.id] }));
        return [`${cur.name} (${cur.vendor} ${cur.format})${cur.bypass ? " bypassed" : ""}`, ...(info.length
          ? info.map((x) => `  ${x.id}  ${x.name}  ${x.text || "?"}${x.unit && x.text && !x.text.toLowerCase().includes(x.unit.toLowerCase()) ? ` ${x.unit}` : ""}${(p[x.id] ?? x.v) !== undefined ? `  (${round(p[x.id] ?? x.v, 4)})` : ""}`)
          : ["  no parameter names: the plug-in host couldn't load it here (set by id meanwhile)"]), ...Object.entries(p).filter(([k]) => !info.some((x) => x.id === k)).map(([k, v]) => `  ${k}  ${v}`)].join("\n");
      } else if (action === "fxrack" || action === "effect") {
        // Omnisphere's own effects (Leo 2026-11-28, "omnisphere fx as well?"): a rack preset, or one unit and its settings.
        return omnisphereFx(o, m.track(t.id) ?? t, s, action, args.slice(1).join(" "), a);
      } else if (action === "patch") {
        // A Spectrasonics patch from the person's own library files, by name or by filters (Leo 2026-11-28).
        return spectrasonicsLoad(o, m.track(t.id) ?? t, s, args.slice(1).join(" "), a);
      } else if (action === "presets" || action === "preset") {
        // The plug-in's own presets (its factory list and preset files), through the headless plug-in host.
        return pluginPresets(o, m.track(t.id) ?? m.masterTrack() ?? t, s, action === "preset" ? args.slice(1).join(" ") : null, action === "presets" ? args.slice(1).join(" ") : "");
      } else throw new Error(`no fx action "${action}"`);
      return lines();
    },
  },
  auto: {
    usage: "auto <project> <track|main> [vol|pan|<plug-in>/<parameter>] [<bar>=<value>[!]…] [--clear] [--from <bar> --to <bar>] [--shape duck|ramp|sine|triangle|saw|square --from <bar> --to <bar> [--every 1/4] [--low v --high v | --depth v] [--start v --end v]]",
    write: true,
    help: "automation: volume (dB), pan (-1..1) or any plug-in parameter (0..1, as \"Pro-Q 3/Gain\" or \"1/gain\"): list, put points (5=-6 9.3=0; 5=-6! holds it until the next point, which jumps), clear all or a range; no lane lists the track's lanes; --shape draws a duck (sidechain pump), a ramp (a riser, a filter opening) or an LFO over a range",
    run: async (o, a) => {
      const [tname, spec, ...pts] = a.pos;
      const m = o.model;
      const isMain = (tname ?? "").toLowerCase() === "main";
      const node = isMain ? m.masterId() : track(o, tname ?? "").id;
      if (!node) throw new Error("no track");
      const t = isMain ? m.masterTrack()! : m.track(node)!;
      const fmt = (v: number) => Math.round(v * 1000) / 1000;
      const lineOf = (target: string) => (m.autoLane(node, target)?.pts ?? []).map((p) => `${bar(o, p.tick)}=${fmt(p.v)}`).join(" ");
      if (!spec) {
        o.readOnly = true;
        return [...m.autoLanes().values()].filter((l) => l.node === node && l.pts.length)
          .map((l) => `${autoName(t, l.target)}${l.read ? "" : " (off)"}: ${lineOf(l.target)}`).join("\n") || `${t.name} has no automation`;
      }
      // A plug-in named without parameter names yet: read them from the plug-in first.
      const cut = spec.lastIndexOf("/");
      if (cut > 0 && spec !== "vol" && spec !== "pan") {
        const f = findSlot(t, spec.slice(0, cut));
        if (f && !f.info?.length) await learnParams(o, t, [f.key]).catch(() => 0);
      }
      const target = autoTarget(isMain ? m.masterTrack()! : m.track(node)!, spec);
      const show = () => lineOf(target) || "no points";
      if (a.flags.shape) return autoShape(o, node, isMain ? "master" : node, target, a.flags), show();
      if (!pts.length && !a.flags.clear) { o.readOnly = true; return show(); }
      const from = a.flags.from ? tick(o, String(a.flags.from)) : -Infinity, to = a.flags.to ? tick(o, String(a.flags.to)) : Infinity;
      const lane = m.autoLane(node, target);
      const remove = a.flags.clear ? (lane?.pts ?? []).filter((p) => p.tick >= from && p.tick <= to).map((p) => p.id) : [];
      // <bar>=<value>! holds the value until the next point, which then jumps (the Clip View's Hold, Bitwig's).
      const holds: number[] = [];
      const put = pts.map((x) => {
        const [at, v0] = x.split("=");
        if (v0 === undefined) throw new Error(`"${x}": a point is <bar>=<value>, like 5=-6 (5=-6! holds it until the next point)`);
        const hold = v0.endsWith("!"), v = hold ? v0.slice(0, -1) : v0;
        const n = num(v, "value");
        if (parseFxTarget(target) && (n < 0 || n > 1)) throw new Error(`"${x}": a plug-in parameter goes from 0 to 1`);
        const tk = tick(o, at);
        if (hold) holds.push(tk);
        return { tick: tk, v: n };
      });
      if (!m.editAuto(node, target, { remove, put })) throw new Error("the track is protected, or too many points");
      if (holds.length) {
        const lp = lanePts(m, node, target), ids = holds.map((tk) => lp.filter((p) => p.tick === tk).at(-1)).filter((p) => p && canHold(lp, p.id) && !isHeld(lp, p.id)).map((p) => p!.id);
        if (ids.length) toggleHold(m, node, target, ids);
      }
      return show();
    },
  },
  warp: {
    usage: "warp <project> <#clip…> on|off [--bpm <its tempo>] [--mode complex|repitch|beats] [--transpose st] [--formants]",
    write: true, help: "Warp on a clip (it follows the project's tempo from its own --bpm), its mode and transpose",
    run: (o, a) => {
      const onOff = a.pos.pop();
      if (onOff !== "on" && onOff !== "off") throw new Error("warp: end with on or off");
      const mode = String(a.flags.mode ?? "complex");
      if (!["complex", "repitch", "beats"].includes(mode)) throw new Error("--mode complex, repitch or beats");
      return a.pos.map((ref) => {
        const c = clip(o, ref.replace(/^#/, ""));
        const bpm = a.flags.bpm !== undefined ? num(a.flags.bpm, "bpm") : c.wb ?? null;
        if (onOff === "on" && !bpm) throw new Error(`${c.name}: say its tempo with --bpm (Warp needs the clip's own tempo)`);
        o.model.setWarp(c.id, { on: onOff === "on", mode: mode as "complex", transpose: a.flags.transpose !== undefined ? num(a.flags.transpose, "transpose") : c.warp?.transpose ?? 0,
          formants: !!a.flags.formants }, bpm);
        const st = a.flags.transpose !== undefined ? num(a.flags.transpose, "transpose") : 0;
        return `${c.name}: Warp ${onOff}${onOff === "on" ? ` (${mode}, its tempo ${bpm}${st ? `, ${st > 0 ? "+" : ""}${st} semitones` : ""})` : ""}`;
      }).join("\n");
    },
  },
  tempo: {
    usage: "tempo <project> <bpm> | tempo <project> [<bar>=<bpm> | <bar>=~<bpm>…] [--sig <bar>=<n>/<d>…] [--clear]", write: true,
    help: "the project's tempo, or its tempo map: a step at a bar (17=128) or a ramp that glides there from the point before (33=~90); --sig changes the time signature on whole bars (25=7/8, comma-separated for several); --clear takes every change out; no values lists the map",
    run: (o, a) => tempoEdit(o, a),
  },
  section: {
    usage: "section <project> <bar> <name> | list | <name|n> duplicate | <name|n> delete | <name|n> move|copy --to <name|n|bar|end>", write: true,
    help: "sections: add one at a bar; list them; duplicate one (its copy follows it, the rest moves later), delete one with its time, or move or copy it before another, to a bar or to the end: every track's clips and automation go with it",
    run: (o, a) => {
      const m = o.model, [first, op, ...rest] = a.pos;
      const list = () => m.sections().filter((x) => x.key !== "all" && x.key !== "start");
      if (first === "list" || first === undefined) {
        o.readOnly = true;
        return list().map((x, i) => { const t = sectionSpan(o, x.key); return `${i + 1} ${x.name}  bars ${bar(o, x.start)}-${t ? bar(o, t.e) : "end"}`; }).join("\n") || "no sections";
      }
      if (!["duplicate", "delete", "move", "copy"].includes(op ?? "")) {
        m.addMarker(tick(o, first), [op, ...rest].filter(Boolean).join(" ") || "Section");
        return `section ${[op, ...rest].join(" ")} at ${first}`;
      }
      const find = (ref: string) => {
        const all = list(), x = /^\d+$/.test(ref) ? all[Number(ref) - 1] : all.find((y) => y.name.toLowerCase() === ref.toLowerCase());
        if (!x) throw new Error(`no section ${ref}; there are: ${all.map((y, i) => `${i + 1} ${y.name}`).join(", ") || "none"}`);
        return x;
      };
      const sec = find(first), t = sectionSpan(o, sec.key);
      if (!t) throw new Error(`${sec.name} has no length`);
      if (op === "duplicate") m.copySongRange(t.s, t.e, t.e, t.m);
      else if (op === "delete") m.deleteSongRange(sec.key, t.s, t.e);
      else {
        const to = String(a.flags.to ?? "");
        if (!to) throw new Error(`${op}: say where with --to <section|bar|end>`);
        // The end: after the last section (or the project's last bar, if later).
        const lastEnd = Math.max(...list().map((y) => sectionSpan(o, y.key)?.e ?? 0));
        const at = to === "end" ? Math.max(lastEnd, m.tempoMap().tickOfBar(Math.ceil(m.tempoMap().barAt(m.songEndTick()) - 1e-9)))
          : /^\d+(\.\d+){0,2}$/.test(to) && !list().some((y) => y.name === to) && Number(to) > list().length ? tick(o, to)
          : (() => { try { return find(to).start; } catch { return tick(o, to); } })();
        if (at > t.s && at < t.e) throw new Error(`--to is inside ${sec.name}`);
        m.copySongRange(t.s, t.e, at, t.m);
        if (op === "move") { const len = t.e - t.s, s0 = t.s >= at ? t.s + len : t.s; m.deleteSongRange(sec.key, s0, s0 + len); }
      }
      return `${op === "duplicate" ? "duplicated" : op === "delete" ? "deleted" : op === "move" ? "moved" : "copied"} ${sec.name}\n` + list().map((x, i) => `${i + 1} ${x.name}  bar ${bar(o, x.start)}`).join("\n");
    },
  },
  send: {
    usage: "send <project> <track> [<return> <dB>|off] [--pre]", write: true,
    help: "a track's sends to the returns (A-D, by letter, number or name): list (no return), set one's level in dB (pre-fader with --pre), or off",
    run: (o, a) => {
      const m = o.model, [tname, rref, level] = a.pos, t = track(o, tname ?? ""), rets = m.returns();
      const show = () => { const tr = m.track(t.id)!; return rets.map((r, i) => { const v = tr.sends[r.id]; return `${returnLetter(i)} ${r.name}: ${v && v[0] > SEND_OFF_DB ? `${v[0]} dB${v[1] ? " pre" : ""}` : "off"}`; }).join("\n") || "no returns (togeda return <project>)"; };
      if (!rref) { o.readOnly = true; return show(); }
      const ri = /^[A-Da-d]$/.test(rref) ? rref.toUpperCase().charCodeAt(0) - 65 : /^\d$/.test(rref) ? Number(rref) - 1 : rets.findIndex((r) => r.name.toLowerCase() === rref.toLowerCase());
      const r = rets[ri];
      if (!r) throw new Error(`no return ${rref}; there are: ${rets.map((x, i) => `${returnLetter(i)} ${x.name}`).join(", ") || "none (togeda return <project>)"}`);
      if (level === undefined) throw new Error("send: a level in dB, or off");
      if (level === "off") m.setSend(t.id, r.id, -Infinity, false);
      else m.setSend(t.id, r.id, num(level, "dB"), !!a.flags.pre);
      return show();
    },
  },
  "quantize-audio": {
    usage: "quantize-audio <project> <track…> [--from <bar> --to <bar>] [--lead <track>] [--grid 1/16] [--strength 100] [--swing 0] [--sensitivity 50] [--add <bar,…>] [--remove <bar,…>] [--warp] [--no-fill] [--xfade 5]", write: true,
    help: "Quantize Audio (Beat Detective): the hits in those tracks' audio (the lead track's, else all of them) moved onto the grid, the same cuts on every track so a kit stays in phase; slices with the gaps filled and crossfaded, or --warp for warp markers; strength, swing and sensitivity in percent; --add/--remove fix the hits by hand (as the window's preview; `hits` lists them); whole clips' span when no bars are given",
    run: (o, a) => {
      if (!a.pos.length) throw new Error("quantize-audio: which tracks");
      const m = o.model, ts = a.pos.map((r) => track(o, r));
      for (const t of ts) if (t.kind !== "audio" || t.midi || t.group || t.vca) throw new Error(`${t.name}: Quantize Audio is for audio tracks (MIDI notes: transform … quantize)`);
      const ids = ts.map((t) => t.id), clips = m.clips().filter((c) => !c.lane && c.blob && !c.mute && ids.includes(c.span.t));
      if (!clips.length) throw new Error("quantize-audio: no audio clips on those tracks");
      const s = a.flags.from !== undefined ? tick(o, String(a.flags.from)) : Math.min(...clips.map((c) => c.span.s));
      const e = a.flags.to !== undefined ? tick(o, String(a.flags.to)) : Math.max(...clips.map((c) => c.span.s + m.lengthTicks(c)));
      if (e <= s) throw new Error("quantize-audio: --to must be after --from");
      const pct = (f: string, d: number) => a.flags[f] !== undefined ? Math.max(0, Math.min(100, num(a.flags[f], f))) / 100 : d;
      const g = String(a.flags.grid ?? "1/16").match(/^1\/(\d+)(t?)$/i);
      if (!g) throw new Error(`--grid ${a.flags.grid}: 1/4, 1/8, 1/16, 1/32 or a triplet like 1/16t`);
      const v: QuantizeSettings = { ...DEFAULT_QUANTIZE, method: a.flags.warp ? "warp" : "slices", lead: a.flags.lead ? track(o, String(a.flags.lead)).id : null,
        grid: Math.round((PPQ * 4) / Number(g[1]) * (g[2] ? 2 / 3 : 1)), strength: pct("strength", 1), swing: pct("swing", 0), sensitivity: pct("sensitivity", 0.5),
        fill: !a.flags["no-fill"], xfadeMs: a.flags.xfade !== undefined ? num(a.flags.xfade, "xfade") : 5 };
      if (v.lead && !ids.includes(v.lead)) throw new Error("--lead must be one of the tracks quantized");
      // The hits, as the page finds them (the warp worker's findOnsets, here togeda-render onsets), with their attack's level.
      const hits: QuantHit[] = [], frames = new Map<string, number>();
      for (const c of clips) {
        const c0 = c.span.s, c1 = c0 + m.lengthTicks(c);
        if (c1 <= s || c0 >= e) continue;
        const path = audioFiles(o).get(c.blob!);
        if (!path) throw new Error(`${c.name}: its audio isn't in Audio Files`);
        const on = renderJson<{ onsets: number[]; frames: number }>(["onsets", path]), pcm = clipPcm(o, c);
        frames.set(c.blob!, on.frames);
        for (const f of on.onsets) if (f >= c.span.o && f < c.span.o + c.span.n) hits.push({ track: c.span.t, tick: c0 + m.srcToTicks(c, f - c.span.o), db: hitDb(pcm, f, RATE) });
      }
      const tm = m.tempoMap(), merge = Math.max(m.ticksFor(s, RATE * 0.03), v.grid / 2);
      const points = editHits(cuts(hits, { lead: v.lead, sensitivity: v.sensitivity, merge, s, e }), { add: barList(o, a.flags.add).filter((t) => t > s && t < e), remove: barList(o, a.flags.remove) }, m.ticksFor(s, RATE * 0.03));
      const mv = quantMoves(points, (t) => tm.barStart(t), v);
      if (!mv.length) throw new Error("quantize-audio: no hits found there (raise --sensitivity, or pick another --lead)");
      if (v.method === "warp") {
        for (const c0 of clips) {
          const a0 = c0.span.s, a1 = a0 + m.lengthTicks(c0);
          if (a1 <= s || a0 >= e) continue;
          const inside = mv.filter((x) => x.from > Math.max(s, a0) && x.from < Math.min(e, a1));
          if (!inside.length) continue;
          if (!isWarped(c0)) m.setWarp(c0.id, { ...(c0.warp ?? { on: true, mode: "beats", transpose: 0, formants: false }), on: true, mode: c0.warp?.mode ?? "beats" }, m.bpmAt(a0));
          const c = m.clipById(c0.id), w = c && m.warpMap(c);
          if (!c || !w) continue;
          const srcAt = (t: number) => c.span.o + m.ticksToSrc(c, t - a0), b0 = w.beat(c.span.o), beatOf = (t: number) => b0 + (t - a0) / PPQ;
          const lo = Math.max(s, a0), hi = Math.min(e, a1), fLo = srcAt(lo), fHi = srcAt(hi);
          const next = c.wm.filter((x) => x.f < fLo || x.f > fHi);
          next.push({ f: fLo, b: beatOf(lo) }, { f: fHi, b: beatOf(hi) });
          for (const x of inside) next.push({ f: srcAt(x.from), b: beatOf(x.to) });
          m.setWarpMarkers(c.id, next, frames.get(c.blob!));
        }
      } else {
        // Each cut a little ahead of its hit, so no attack is cut into (as the page does).
        const pre = m.ticksFor(s, RATE * 0.002);
        m.sliceAudio(ids, s, e, mv.map((x) => ({ from: x.from - pre, to: x.to - pre })), { fill: v.fill, xf: Math.round((v.xfadeMs / 1000) * RATE) });
      }
      const n = mv.filter((x) => x.to !== x.from).length;
      return `quantized ${n} hit${n === 1 ? "" : "s"} of ${hits.length} found on ${ts.map((t) => t.name).join(", ")} (${m.barsText(s)} to ${m.barsText(e)}), ${v.method === "warp" ? "with warp markers" : "cut in the same places on each"}`;
    },
  },
  loop: {
    usage: "loop <project> <#clip> | loop <audio file> [--import <project>] | loop --in <folder> --save <folder> [--per 2] [--min 85] … [--bars 1,2,3,4,6,8,12,16] [--beats 4] [--max 8] [--pick <n> [--track <name|new>] [--at <bar>] [--times 4 | --to <bar>] [--xf 15 | --wrap [ms]] [--mode complex|repitch|beats] [--no-warp]]", write: true,
    help: "a clean loop from a long recording: the take's bars (the beat finder's, beat 1 chosen by where chords, sound and kicks change, each line moved onto its hit), its 1-16 bar loops ranked by how clean the seam is (no cut tail, no tail carried in, no level, tone, chord or click jump, steady tempo, kicks on its beats, a phrase that comes round again), the seam's waveforms lined up; --pick makes one: the loop as a clip on a new track (or --track), warped to exactly its bars at the project's tempo with a warp marker on each bar line, repeated --times (or to --to) with a --xf ms crossfade into each repeat from the take's own audio before the loop, or --wrap: the take plays on past each seam and crossfades into the repeat over a beat (or ms), so a tail rings over instead of being cut; --in/--save: the best clean loops of every take in a folder saved as WAVs that loop seamlessly, named with their bars, tempo and key, for sounds to find",
    run: async (o, a) => {
      const m = o.model, c = clip(o, String(a.pos[0] ?? "").replace(/^#/, ""));
      if (c.notes || !c.blob) throw new Error(`${c.name}: loop is for audio clips (a MIDI clip's loop: midi --loop)`);
      const path = audioFiles(o).get(c.blob);
      if (!path) throw new Error(`${c.name}: its audio isn't in Audio Files`);
      const xfMs = a.flags.xf !== undefined ? num(a.flags.xf, "xf") : 15;
      const { loops } = await loopsIn(path, { from: c.span.o, to: c.span.o + c.span.n, lengths: loopLengths(a), xfMs, beatsPerBar: beatsOf(a, m.sig()) });
      if (!loops.length) throw new Error(`${c.name}: no loop found (too short for a whole bar, or quiet)`);
      // Where each candidate plays now on the timeline.
      const nowAt = (x: LoopFound) => bar(o, c.span.s + m.srcToTicks(c, x.s - c.span.o));
      const max = a.flags.max !== undefined ? num(a.flags.max, "max") : 8;
      const top = bestLoops(loops, max);
      if (a.flags.pick === undefined) {
        o.readOnly = true;
        if (jsonOut) return top.map((x, i) => loopJson(x, i + 1, { at: nowAt(x) }));
        return [`${c.name}: ${loops.length} loops found; best:`, ...offGridWarning(loops), ...top.map((x, i) => loopLine(x, i + 1, `now at ${nowAt(x)}`)), `make one: togeda loop <project> #${c.id} --pick <n>`].join("\n");
      }
      const pick = top[num(a.flags.pick, "pick") - 1];
      if (!pick) throw new Error(`--pick ${a.flags.pick}: 1 to ${top.length}`);
      const mode = String(a.flags.mode ?? "complex");
      if (!["complex", "repitch", "beats"].includes(mode)) throw new Error("--mode complex, repitch or beats");
      const t = a.flags.track && a.flags.track !== "new" ? track(o, String(a.flags.track)).id : undefined;
      if (t && !m.fitsAt(c.id, t, true)) throw new Error(kindClash(c, m.track(t)));
      const wrap = a.flags.wrap !== undefined;
      const placed = placeLoop(m, c, pick, {
        at: a.flags.at !== undefined ? tick(o, String(a.flags.at)) : undefined, track: t,
        times: a.flags.times !== undefined ? num(a.flags.times, "times") : undefined, to: a.flags.to !== undefined ? tick(o, String(a.flags.to)) : undefined,
        xfMs, wrap: !wrap ? undefined : a.flags.wrap === true ? true : (num(a.flags.wrap, "wrap") / 1000) * RATE,
        alike: wrap ? (s0, e0, n0) => { try { return alikeIn(pcmOf(path))(s0, e0, n0); } catch { return 0; } } : undefined, // equal power when unread
        mode: mode as WarpMode, noWarp: !!a.flags["no-warp"], beatsPerBar: beatsOf(a, m.sig()), rate: RATE,
      });
      const { id, reps } = placed, at = m.clipById(id)!.span.s, proj = m.bpmAt(at);
      const lines = [`${c.name} ${pick.bars === 1 ? `bar ${pick.bar + 1}` : `bars ${pick.bar + 1}-${pick.bar + pick.bars}`} → ${m.track(placed.track)?.name} at ${bar(o, at)}  #${id}`];
      if (placed.warped) lines.push(`  warped (${mode}) from its own ${pick.bpm} BPM to ${r1(proj)}${pick.driftMs > 1 ? `, its ${pick.bars + 1} bar lines on the grid` : ""}`);
      const last = reps.length ? reps[reps.length - 1] : id;
      const endAt = bar(o, Math.round(m.clipEnd(m.clipById(last)!)));
      lines.push(`  ${reps.length + 1} time${reps.length ? "s" : ""} to ${endAt}${reps.length ? wrap ? ", the take playing on over each seam into the repeat" : xfMs > 0 ? `, ${xfMs} ms crossfade into each repeat` : "" : ""}`);
      if (!wrap && pick.notes.some((x) => x.startsWith("cuts a tail"))) lines.push("  it cuts a tail: --wrap lets the take ring on over each seam");
      if (pick.notes.length) lines.push(`  seam: ${pick.notes.join("; ")}`);
      return lines.join("\n");
    },
  },
  process: {
    usage: "process <project> <#clip…> (<plug-in> [--param <id>=<0-1>…] | --like <track>/<n>)", write: true,
    help: "Render with Plug-in (Pro Tools' AudioSuite, Clip FX): the clips' audio as it plays now, with 2 s handles, through one plug-in, as a new step on top (the original kept; the window's Clip FX card changes or removes it); a plug-in by name with its default settings and --param values, or --like a track's plug-in with its settings; clips cut or copied from one recording are processed together; Mac with the plug-in host",
    run: async (o, a) => {
      const m = o.model, refs = a.pos.filter((p) => p.startsWith("#")), words = a.pos.filter((p) => !p.startsWith("#"));
      if (!refs.length) throw new Error("process: which clips (#id)");
      // The plug-in and its settings: one on a track (--like Bass/2), else by name with its defaults.
      let plugin: ProcStep["p"], state: string | null = null, params: Record<string, number> = {};
      if (a.flags.like) {
        const spec = String(a.flags.like), cut = spec.lastIndexOf("/");
        if (cut <= 0) throw new Error(`--like ${spec}: <track>/<plug-in>, like Bass/2 or "Vocals/Pro-Q 3"`);
        const t = track(o, spec.slice(0, cut)), sl = slot(t, spec.slice(cut + 1));
        plugin = { id: sl.plugin, name: sl.name, vendor: sl.vendor, format: sl.format };
        state = slotState(o, sl); params = { ...sl.params };
      } else {
        if (!words.length) throw new Error("process: which plug-in (a name, or --like <track>/<n>)");
        const p = findPlugin(words.join(" "));
        if (isInstrument(p)) throw new Error(`${p.name} is an instrument: Render with Plug-in takes an effect`);
        plugin = { id: p.id, name: p.name, vendor: p.vendor, format: p.format };
      }
      for (const x of [a.flags.param ?? []].flat()) {
        const [k, v] = String(x).split("=");
        if (v === undefined) throw new Error(`--param ${x}: <id>=<0-1>`);
        params[k] = Math.max(0, Math.min(1, num(v, "param")));
      }
      const HANDLE = 2 * RATE, TAIL = 10 * RATE, END_FADE = 96, SILENT = 1e-5;
      const done = new Set<string>(), said: string[] = [];
      // The host only when a print isn't kept (speed rec 2, 2026-11-29): Bounced Files/.render/print-cache, as bounces.
      let ws: Awaited<ReturnType<typeof openHost>> | null = null;
      const cache = join(o.dir, "Bounced Files", ".render", "print-cache");
      try {
        for (const ref of refs) {
          const c = clip(o, ref.slice(1));
          if (done.has(c.id)) continue;
          if (!!c.notes || !c.blob) throw new Error(`${c.name}: Render with Plug-in is for audio clips`);
          // The clips that play the same audio with the same steps (split pieces, copies): processed together.
          const same = (x: Clip) => x.blob === c.blob && x.ch === c.ch && JSON.stringify(x.pv) === JSON.stringify(c.pv);
          const clips = [c, ...m.clips().filter((x) => x.id !== c.id && same(x))];
          for (const x of clips) done.add(x.id);
          const pv = c.pv, ob = pv?.ob ?? c.blob, ch = pv ? pv.ch ?? null : c.ch ?? null;
          const pcmOf = (hash: string, only: number | null) => {
            const all = clipPcm(o, { ...c, blob: hash } as Clip);
            return only !== null ? [all[only] ?? all[0]] : all.slice(0, 2);
          };
          let input: Float32Array[], at: number, origLen: number;
          if (!pv || pv.on === 0) {
            const orig = pcmOf(ob, ch);
            origLen = orig[0].length;
            let lo = Infinity, hi = 0;
            for (const x of clips) { lo = Math.min(lo, x.span.o); hi = Math.max(hi, x.span.o + x.span.n); }
            lo = Math.max(0, lo - HANDLE); hi = Math.min(origLen, hi + HANDLE);
            at = lo;
            input = orig.map((x) => x.subarray(lo, hi));
          } else {
            const top = pv.steps[pv.on - 1];
            input = pcmOf(top.b, null);
            at = top.at;
            origLen = pcmOf(ob, ch)[0].length;
          }
          // Through the plug-in host, as the page's render does: at the file's end the plug-in rings out over silence.
          const len = input[0].length, tail = at + len >= origLen, frames = len + (tail ? TAIL : 0);
          const dir = mkdtempSync(join(tmpdir(), "togeda-process-"));
          let l: Float32Array, r: Float32Array;
          try {
            const inBuf = new Float32Array(frames * 2);
            inBuf.set(input[0], 0); inBuf.set(input[1] ?? input[0], frames);
            writeFileSync(join(dir, "in.f32"), Buffer.from(inBuf.buffer));
            const bpm = m.bpmAt(c.span.s), [sigNum, sigDen] = m.sigAt(c.span.s);
            const key = createHash("sha256").update(JSON.stringify(["process", plugin.id, params, state, frames, bpm, sigNum, sigDen])).update(Buffer.from(inBuf.buffer)).digest("hex");
            const kept = join(cache, `${key}.f32`);
            if (!process.env.TOGEDA_FRESH_PRINTS && existsSync(kept)) copyFileSync(kept, join(dir, "out.f32"));
            else {
            ws ??= await openHost(undefined, { turn: takesTurns(plugin) });
            await printChain(ws.ws, { id: `render:process:${randomUUID().slice(0, 8)}`, name: c.name, trackName: `${c.name} (Render with Plug-in)`, project: o.project, projectName: o.name,
              slots: [{ key: "p", plugin: plugin.id, bypass: false, by: "", params, auto: {}, state }], input: join(dir, "in.f32"), output: join(dir, "out.f32"), frames, at: 0, bpm, sigNum, sigDen });
            try { mkdirSync(cache, { recursive: true }); copyFileSync(join(dir, "out.f32"), kept); } catch { /* not kept */ }
            }
            const b = readFileSync(join(dir, "out.f32")), all = new Float32Array(b.buffer, b.byteOffset, frames * 2);
            l = all.slice(0, frames); r = all.slice(frames);
          } finally { rmSync(dir, { recursive: true, force: true }); }
          let n = frames;
          if (tail) {
            while (n > len && Math.abs(l[n - 1]) < SILENT && Math.abs(r[n - 1]) < SILENT) n--;
            const f = Math.min(END_FADE, n);
            for (let i = 0; i < f; i++) { const g = i / f; l[n - 1 - i] *= g; r[n - 1 - i] *= g; }
          }
          const out = input.length === 2 ? [l.slice(0, n), r.slice(0, n)] : [l.slice(0, n).map((x, i) => (x + r[i]) / 2)];
          // A 32-bit float WAV, time stamped where its first frame plays in the project (bwf.ts), into Audio Files.
          const stamp = Math.max(0, m.startSeconds() + (m.ticksToFrames(c.span.s) - (c.span.o + procAt(pv) - at)) / RATE);
          const name = `${c.name} ${plugin.name}`.replace(/[\\/:*?"<>|]+/g, " ").slice(0, 60);
          const file = join(tmpdir(), `${name} ${randomUUID().slice(0, 6)}.wav`);
          writeFileSync(file, floatWav(out, bextChunk({ at: stamp, rate: RATE, description: name, channels: out.length, bits: 32, float: true })));
          const added = addAudio(o, file);
          rmSync(file, { force: true });
          // Its settings with the project, as the window keeps them (by hash when large).
          let sh: string | null = null, st: string | null = null;
          if (state) { if (state.length <= MAX_FX_STATE) st = state; else { sh = createHash("sha256").update(Buffer.from(state, "base64")).digest("hex"); o.parts.plugins.set(sh, state); } }
          const step: ProcStep = { b: added.hash, at, n: out[0].length, p: plugin, sh, st, v: params, by: `agent:${by(a)}`, t: Date.now() };
          const steps = [...(pv ? pv.steps.slice(0, pv.on) : []), step], next: ClipProc = { ob, ch, on: steps.length, steps };
          m.setFileStamp(added.hash, stamp, false);
          m.setClipAudio(clips.map((x) => x.id), added.hash, procAt(pv) - procAt(next), next, null);
          said.push(`${clips.length === 1 ? c.name : `${c.name} and ${clips.length - 1} more from the same recording`} through ${plugin.name} (step ${steps.length})`);
        }
      } finally { await ws?.close().catch(() => {}); }
      return `rendered ${said.join("; ")}`;
    },
  },
  strip: {
    usage: "strip <project> <#clip|track…> [--from <bar> --to <bar>] [--db -48] [--silence 250] [--min 50] [--pre 10] [--post 80] [--separate]", write: true,
    help: "Strip Silence (Pro Tools'): keeps the clips' stretches louder than --db (after clip gain), quiet gaps under --silence ms joined, loud bits under --min ms dropped, --pre/--post ms kept round each; --separate cuts there and keeps everything; a track means all its clips; --from/--to only inside those bars",
    run: (o, a) => {
      if (!a.pos.length) throw new Error("strip: which clips (#id) or tracks");
      const m = o.model, set: StripSettings = { ...STRIP_DEFAULTS };
      for (const [k, f] of [["db", "db"], ["silence", "silence"], ["clip", "min"], ["pre", "pre"], ["post", "post"]] as const) if (a.flags[f] !== undefined) set[k] = num(a.flags[f], f);
      const r0 = a.flags.from !== undefined ? tick(o, String(a.flags.from)) : null, r1 = a.flags.to !== undefined ? tick(o, String(a.flags.to)) : null;
      const cs = new Map<string, Clip>();
      for (const ref of a.pos) {
        if (ref.startsWith("#")) { const c = clip(o, ref.slice(1)); cs.set(c.id, c); continue; }
        const t = track(o, ref);
        for (const c of m.clips()) if (c.span.t === t.id && !c.lane && c.blob && !c.notes) cs.set(c.id, c);
      }
      const separate = !!a.flags.separate, pieces = new Map<string, [number, number][]>();
      let cut = 0, before = 0;
      for (const c of cs.values()) {
        if (!!c.notes || !c.blob) throw new Error(`${c.name}: Strip Silence is for audio clips`);
        const o0 = c.span.o, end = o0 + c.span.n, len = m.lengthTicks(c);
        const from = r0 !== null ? o0 + m.ticksToSrc(c, Math.max(0, r0 - c.span.s)) : o0;
        const to = r1 !== null ? Math.min(end, o0 + m.ticksToSrc(c, Math.min(len, r1 - c.span.s))) : end;
        if (to <= from) continue;
        const lv = levels(clipPcm(o, c), c.ch ?? null), keep = loudParts(lv, STRIP_BLOCK, from, to, set, m.rate(), c.gainDb);
        const inner = separate ? separateParts(keep, from, to) : keep, ps: [number, number][] = [];
        for (const p of [...(from > o0 ? [[o0, from] as [number, number]] : []), ...inner, ...(to < end ? [[to, end] as [number, number]] : [])]) {
          const last = ps.at(-1);
          if (last && !separate && last[1] >= p[0]) last[1] = Math.max(last[1], p[1]); else ps.push([p[0], p[1]]);
        }
        pieces.set(c.id, ps); before++;
        cut += c.span.n - ps.reduce((n, [x, y]) => n + y - x, 0);
      }
      if (!pieces.size) throw new Error("strip: no audio clips there");
      const ids = m.cutInto(pieces);
      return separate ? `separated ${before} clip${before === 1 ? "" : "s"} into ${ids.length}: ${ids.map((i) => `#${i}`).join(" ")}`
        : cut > 0 ? `stripped ${(cut / m.rate()).toFixed(1)} s of silence (under ${set.db} dB): ${ids.length} clip${ids.length === 1 ? "" : "s"} left: ${ids.map((i) => `#${i}`).join(" ")}` : `nothing under ${set.db} dB to strip`;
    },
  },
  route: {
    usage: "route <project> <track> [--output <track|group|return|main>]", write: true,
    help: "a track's Output (Pro Tools' word): where it plays into, a group, another track, a return, or Main; no flag says where it plays now",
    run: (o, a) => {
      const t = track(o, a.pos[0] ?? ""), m = o.model;
      const where = (x: Track) => { const to = m.track(x.out ?? "") ?? m.returns().find((r) => r.id === x.out); return to ? to.name : "Main"; };
      if (a.flags.output === undefined) { o.readOnly = true; return `${t.name} → ${where(t)}`; }
      const want = String(a.flags.output);
      const to = want.toLowerCase() === "main" ? null : track(o, want).id;
      if (to === t.id) throw new Error(`${t.name} can't play into itself`);
      if (t.kind !== "audio") throw new Error(`${t.name} has no Output to set`);
      m.setAudioTo(t.id, to);
      return `${t.name} → ${where(m.track(t.id)!)}`;
    },
  },
  group: {
    usage: "group <project> <name> <track,track…> | group <project> --ungroup <group>", write: true,
    help: "a group track (Logic's summing stack, Cmd+G): the tracks play into it, nested under it; --ungroup puts them back where it was",
    run: (o, a) => {
      const m = o.model;
      if (a.flags.ungroup) {
        const g = track(o, String(a.flags.ungroup));
        if (!g.group) throw new Error(`${g.name} isn't a group track`);
        m.ungroup(g.id);
        return `${g.name} ungrouped`;
      }
      const [name, list] = a.pos;
      if (!name || !list) throw new Error("group <project> <name> <track,track…>");
      const ids = list.split(",").map((x) => track(o, x.trim()).id);
      const id = m.groupTracks(ids, name);
      if (!id) throw new Error("couldn't group them (VCAs and returns can't be grouped; groups nest at most a few levels deep)");
      return `group ${name}: ${m.tracks().filter((t) => ids.includes(t.id)).map((t) => t.name).join(", ")}`;
    },
  },
  vca: {
    usage: "vca <project> <name> <track,track…>", write: true,
    help: "a VCA (fader only): its volume moves the tracks' faders together, their balance kept; set it with `mix <project> <vca> --volume`",
    run: (o, a) => {
      const [name, list] = a.pos;
      if (!name || !list) throw new Error("vca <project> <name> <track,track…>");
      const ids = list.split(",").map((x) => track(o, x.trim()).id);
      const id = o.model.addVca(ids, name);
      if (!id) throw new Error("couldn't make it (VCAs follow audio, MIDI and group tracks, not returns or other VCAs)");
      return `VCA ${name} over ${o.model.vcaMembers(id).map((x) => o.model.track(x)?.name).join(", ")}`;
    },
  },
  "mix-group": {
    usage: "mix-group <project> <name> <track,track…> | mix-group <project> --delete <name>", write: true,
    help: "a mix group (Pro Tools): volume (relative), mute, solo and selection linked, not pan or Output",
    run: (o, a) => {
      const m = o.model;
      if (a.flags.delete) {
        const g = m.mixGroups().find((x) => x.name === String(a.flags.delete));
        if (!g) throw new Error(`no mix group "${a.flags.delete}": ${m.mixGroups().map((x) => x.name).join(", ") || "none"}`);
        m.deleteMixGroup(g.id);
        return `mix group ${g.name} deleted (its tracks stay)`;
      }
      const [name, list] = a.pos;
      if (!name || !list) throw new Error("mix-group <project> <name> <track,track…>");
      const id = m.addMixGroup(list.split(",").map((x) => track(o, x.trim()).id), name);
      if (!id) throw new Error("no tracks");
      return `mix group ${name}: ${m.mixMembers(id).map((x) => m.track(x)?.name).join(", ")}`;
    },
  },
  time: {
    usage: "time <project> insert --at <bar> (--bars n | --seconds s) | time <project> delete --from <bar> --to <bar>", write: true,
    help: "Insert Silence or Delete Time across the whole project: clips, automation, sections and comments move with it (refused while a track is protected)",
    run: (o, a) => {
      const m = o.model, f = a.flags, op = a.pos[0];
      commentTimes(o);
      if (op === "insert") {
        const at = tick(o, String(f.at ?? ""));
        let len: number;
        // n bars: as long as the n bars from the one it starts in (signature changes counted).
        if (f.bars !== undefined) { const map = m.tempoMap(), k = Math.floor(map.barAt(at) + 1e-9); len = map.tickOfBar(k + Math.round(num(f.bars, "bars"))) - map.tickOfBar(k); }
        else if (f.seconds !== undefined) len = Math.ceil(m.framesToTicks(m.ticksToFrames(at) + num(f.seconds, "seconds") * RATE) - 1e-6) - at;
        else throw new Error("insert: --bars n or --seconds s");
        if (!(len > 0)) throw new Error("insert: nothing to insert");
        m.insertTime(at, len);
        return `inserted ${f.bars !== undefined ? `${f.bars} bar${Number(f.bars) === 1 ? "" : "s"}` : `${f.seconds} s`} at ${bar(o, at)}`;
      }
      if (op === "delete") {
        const s = tick(o, String(f.from ?? "")), e = tick(o, String(f.to ?? ""));
        if (!(e > s)) throw new Error("delete: --to must be after --from");
        m.deleteTime(s, e);
        return `deleted ${bar(o, s)} to ${bar(o, e)}`;
      }
      throw new Error("time <project> insert --at <bar> --bars n | delete --from <bar> --to <bar>");
    },
  },
  commit: {
    usage: "commit <project> <track>", write: true,
    help: "Commit Track (Pro Tools): prints the track through its plug-ins to a new audio track right under it, which takes over its volume, pan, sends, Output and automation; the original stays, muted with its plug-ins off",
    run: async (o, a) => commitTrack(o, track(o, a.pos[0] ?? "")),
  },
  conform: {
    usage: "conform <project> <new cut video> [--from <old cut video>]", write: true,
    help: "Add New Cut and Conform (Mac): compares the new cut with the project's picture frame by frame, moves clips, automation, sections and comments per shot, and makes the new cut the picture (Picture/)",
    run: async (o, a) => conformTo(o, a),
  },
  export: {
    usage: "export <project> --m4a | --dawproject [<out>] [--from <bar>] [--to <bar>]",
    help: "the mix as M4A (AAC 256 kbps, for listening; the Mac's own encoder) or the project as a .dawproject (its audio inside, 24-bit), as the app's Export",
    run: async (o, a) => exportAs(o, a),
  },
};

// ---------- The command line ----------

/** Time comments for the model (as collab.ts gives the window's): Delete Time, Insert Silence and Conform move them too. */
function commentTimes(o: Open) {
  const doc = new LoroDoc();
  if (o.parts.comments) doc.import(o.parts.comments);
  const map = doc.getMap("comments");
  o.model.timeComments = () => {
    const out: { id: string; s: number; track: string | null }[] = [];
    for (const id of map.keys()) {
      const a = (map.get(id) as { get?: (k: string) => unknown } | undefined)?.get?.("anchor") as { k?: string; s?: number; track?: string | null } | undefined;
      if (a?.k === "time" && typeof a.s === "number") out.push({ id, s: a.s, track: a.track ?? null });
    }
    return out;
  };
}

/** tempo: one BPM (as before), or the map's steps, ramps and signature changes (Leo 2026-11-29, CLI gaps 2). */
function tempoEdit(o: Open, a: Args): string {
  const m = o.model, f = a.flags;
  const list = () => {
    const map = m.tempoMap(), sig0 = m.sig();
    return [`bar 1: ${m.bpm()} BPM, ${sig0[0]}/${sig0[1]}`,
      ...map.points.map((p) => `${bar(o, p.tick)}: ${p.ramp ? "ramps to " : ""}${p.bpm} BPM`),
      ...map.sigs.map((x) => `bar ${x.bar}: ${x.n}/${x.d}`)].join("\n");
  };
  if (a.pos.length === 1 && /^\d+(\.\d+)?$/.test(a.pos[0])) { m.setTempo(num(a.pos[0], "bpm")); return `${m.bpm()} BPM`; }
  const sigs = typeof f.sig === "string" ? f.sig.split(",").filter(Boolean) : [];
  if (!a.pos.length && !sigs.length && !f.clear) { o.readOnly = true; return list(); }
  if (f.clear) {
    const map = m.tempoMap();
    if (map.points.length) m.editTempo([], map.points.map((p) => p.id));
    if (map.sigs.length) m.editSigs([], map.sigs.map((x) => x.id));
  }
  // Signatures first: they move where later bars start.
  const put = sigs.map((x) => {
    const r = /^(\d+)=(\d+)\/(1|2|4|8|16|32)$/.exec(x.trim());
    if (!r) throw new Error(`--sig ${x}: <bar>=<n>/<d>, like 25=7/8`);
    return { bar: Number(r[1]), n: Number(r[2]), d: Number(r[3]) };
  });
  for (const x of put) if (x.bar === 1) m.setSig(x.n, x.d);
  if (put.some((x) => x.bar > 1)) m.editSigs(put.filter((x) => x.bar > 1));
  const steps = a.pos.map((x) => {
    const r = /^([\d.]+)=(~?)(\d+(\.\d+)?)$/.exec(x.trim());
    if (!r) throw new Error(`"${x}": <bar>=<bpm> for a step, <bar>=~<bpm> for a ramp`);
    return { tick: tick(o, r[1]), bpm: Number(r[3]), ramp: r[2] === "~" };
  });
  for (const x of steps.filter((x) => x.tick === 0)) m.setTempo(x.bpm);
  const later = steps.filter((x) => x.tick > 0);
  if (later.length) {
    const have = m.tempoMap().points;
    m.editTempo(later.map((x) => ({ ...(have.find((p) => p.tick === x.tick) ? { id: have.find((p) => p.tick === x.tick)!.id } : { tick: x.tick }), bpm: x.bpm, ramp: x.ramp })));
  }
  return list();
}

/**
 * Commit Track headless (CLI gaps 3, as arrange/commit.ts): the track's stem For Mixing (its plug-ins printed,
 * pre-fader) from its first clip to where its tail falls silent, onto a new track under it that takes over its
 * volume, pan, sends, Output and automation; the original is muted with its plug-ins off.
 */
async function commitTrack(o: Open, t: Track): Promise<string> {
  const m = o.model;
  if (t.kind !== "audio" || t.group || t.vca) throw new Error(`${t.name}: only audio and MIDI tracks can be committed`);
  if (!t.fx.some((f) => !fxOff(t, f))) throw new Error(`${t.name} has no plug-ins on, so there is nothing to commit`);
  if (m.sourcesOf(t.id).length) throw new Error(`other tracks play into ${t.name}: commit those first, or change their Output`);
  const own = m.clips().filter((c) => c.span.t === t.id && !c.lane);
  if (!own.length) throw new Error(`${t.name} has no clips to commit`);
  const s = Math.min(...own.map((c) => c.span.s)), e = Math.max(...own.map((c) => m.clipEnd(c)));
  const name = `${t.name} Committed`.slice(0, 64);
  const tmp = mkdtempSync(join(tmpdir(), "togeda-commit-"));
  try {
    const out = join(tmp, `${name.replace(/[\/\\:*?"<>|]/g, " ")}.wav`);
    await bounce(o, { out, tail: 0, tailGiven: false, fromTick: s, toTick: e, from: bar(o, s), to: bar(o, e), track: t.id });
    const file = addAudio(o, out);
    const now = m.track(t.id)!;
    const id = m.addTrack(name, now.color);
    const after = m.tracks()[m.tracks().findIndex((x) => x.id === t.id) + 1]?.id ?? null;
    m.moveTrack(id, after === id ? null : after);
    m.setTrack(id, { volumeDb: now.volumeDb, pan: now.pan });
    for (const [ret, [db, pre]] of Object.entries(now.sends)) m.setSend(id, ret, db, pre);
    if (now.out) m.setAudioTo(id, now.out);
    for (const target of ["vol", "pan"]) {
      const lane = m.autoLane(t.id, target);
      if (!lane) continue;
      if (lane.pts.length) m.editAuto(id, target, { put: lane.pts.map((p) => ({ tick: p.tick, v: p.v, sub: p.sub })) });
      if (!lane.read) m.setAutoRead(id, target, false);
    }
    m.addClip({ track: id, tick: s, blob: file.hash, frames: file.frames, name });
    m.setTrack(t.id, { mute: true });
    for (const slot of now.fx) if (!fxOff(now, slot)) m.setFxBypass(t.id, slot.key, true);
    return `${t.name} committed to ${name} (${(file.frames / RATE).toFixed(1)} s, Audio Files/${basename(out)}); ${t.name} is muted with its plug-ins off`;
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

/**
 * togeda comments --frames <dir> (picture pins rec 5): every comment with a pin on the picture, as a JPEG of its frame
 * with the pin drawn on it (togeda-picture --pin), named comment-<id>-<timecode>.jpg. The picture is the project
 * folder's Picture/<name> (where --attach and the window keep it), or TOGEDA_PICTURE_FILE.
 */
function pinnedFrames(o: Open, dir: string, all: boolean) {
  const v = o.model.video();
  if (!v) throw new Error("comments --frames: the project has no picture");
  const pins = listComments(o, all).filter((c) => c.spot);
  if (!pins.length) return "no comments with a pin on the picture";
  const file = process.env.TOGEDA_PICTURE_FILE ?? join(dirname(o.file), "Picture", v.name);
  if (!existsSync(file)) throw new Error(`comments --frames: ${v.name} isn't in the project's folder (Picture/); togeda picture <video> --to <project> --attach puts it there`);
  const exe = process.env.TOGEDA_PICTURE ?? builtTool("togeda-picture");
  if (!exe) throw new Error("no togeda-picture (Mac only): cmake --build build-bridge --target togeda-picture");
  mkdirSync(dir, { recursive: true });
  const args = [file];
  const paths: { id: string; path: string; body: string; timecode: string }[] = [];
  for (const c of pins) {
    const sp = c.spot!, path = join(dir, `comment-${String(c.id).replace(/[^A-Za-z0-9_-]/g, "_")}-${sp.timecode.replace(/[:;]/g, "-")}.jpg`);
    args.push("--pin", String(sp.videoSeconds), String(sp.x), String(sp.y), String(sp.w), String(sp.h), path);
    paths.push({ id: c.id, path, body: c.body, timecode: sp.timecode });
  }
  const r = JSON.parse(execFileSync(exe, args, { encoding: "utf8" }).trim() || "{}") as { pins?: string[]; error?: string };
  if (r.error) throw new Error(`comments --frames: ${r.error}`);
  const made = new Set(r.pins ?? []);
  return paths.map((p) => `${made.has(p.path) ? p.path : `(couldn't make) ${p.path}`}  ${p.timecode}  ${p.body.slice(0, 60)}`).join("\n");
}

/** A video through togeda-picture (Mac): its size, rate, timecode, cuts and, with a file, every frame's fingerprint. */
function pictureInfo(file: string, printsTo?: string) {
  const exe = process.env.TOGEDA_PICTURE ?? builtTool("togeda-picture");
  if (!exe) throw new Error("no togeda-picture (Mac only): cmake --build build-bridge --target togeda-picture");
  let raw = "";
  try { raw = execFileSync(exe, [file, ...(printsTo ? ["--prints", printsTo] : [])], { encoding: "utf8", maxBuffer: 64 << 20 }); } catch (e) { raw = String((e as { stdout?: string }).stdout ?? ""); }
  const v = JSON.parse(raw.trim() || "{}");
  if (v.error) throw new Error(`${basename(file)}: ${v.error}`);
  return v as { name: string; size: number; w: number; h: number; fps: number; dur: number; tc: number; cuts: number[] };
}
/** togeda-picture --prints' file as the window's Prints (video-worker.ts): per frame a float64 second, then 16×9 bytes. */
function readPrints(path: string): Prints {
  const b = readFileSync(path), rec = 8 + 144, n = Math.floor(b.length / rec);
  const at = new Float64Array(n), data = new Uint8Array(n * 144);
  for (let i = 0; i < n; i++) { at[i] = b.readDoubleLE(i * rec); data.set(b.subarray(i * rec + 8, (i + 1) * rec), i * 144); }
  return { at, data };
}

/**
 * Add New Cut and Conform headless (CLI gaps 5): the new cut becomes the picture (a new version, the old one
 * kept in the list), then everything moves with the picture it was on, as the window's Conform does
 * (arrange/conform.ts applyConform), as one run. The old cut is the project's picture in Picture/, or --from.
 */
async function conformTo(o: Open, a: Args): Promise<string> {
  const m = o.model, old = m.video();
  if (!old) throw new Error("the project has no picture yet: togeda picture <video> --to <project> --attach");
  const file = a.pos[0] ? home(a.pos[0]) : "";
  if (!file || !existsSync(file)) throw new Error("conform <project> <new cut video> [--from <old cut video>]");
  const from = a.flags.from ? home(String(a.flags.from)) : join(dirname(o.file), "Picture", old.name);
  if (!existsSync(from)) throw new Error(`the project's picture isn't on this computer (${from}): --from <old cut video>`);
  if (resolve(from) === resolve(file)) throw new Error("that's the cut the project has now");
  const tmp = mkdtempSync(join(tmpdir(), "togeda-conform-"));
  try {
    const was = pictureInfo(from, join(tmp, "old.prints")), v = pictureInfo(file, join(tmp, "new.prints"));
    const rate = nearestRate(v.fps), fps = rate.fps;
    if (Math.abs(nearestRate(was.fps).fps - fps) > 1e-6) throw new Error(`the cuts' frame rates differ (${was.fps} and ${v.fps} fps): conform needs the same rate`);
    const c = compareCuts(readPrints(join(tmp, "old.prints")), readPrints(join(tmp, "new.prints")), fps, v.cuts);
    if (unchanged(c)) { o.readOnly = true; return `${basename(file)} has the same picture as ${old.name}, frame for frame: nothing to conform`; }
    const id = newKey();
    m.addVideoVersion({ id, name: basename(file), size: v.size, dur: v.dur, w: v.w, h: v.h, tc: Math.round(v.tc * fps), by: o.agent ?? "Agent" }, rate);
    if (v.cuts.length) m.setVideoCuts(id, v.cuts);
    commentTimes(o);
    applyConform(m, c);
    m.doc.commit();
    // The file into Picture/, where the window links it by itself (as picture --attach).
    if (!process.argv.includes("--dry-run")) {
      const dest = join(dirname(o.file), "Picture", basename(file));
      if (resolve(file) !== resolve(dest) && !(existsSync(dest) && statSync(dest).size === statSync(file).size)) {
        mkdirSync(dirname(dest), { recursive: true });
        copyFileSync(file, `${dest}.part`);
        renameSync(`${dest}.part`, dest);
      }
    }
    const kept = c.runs.filter((r) => !r.moved).length, moved = c.runs.filter((r) => r.moved).length;
    return [`conformed to ${basename(file)} from ${old.name}: ${kept} stretch${kept === 1 ? "" : "es"} in order, ${moved} moved, ${c.added.length} new, ${c.removed.length} taken out`,
      ...c.added.map((x) => `  new picture at ${(x.n0 / fps).toFixed(2)} s (${x.len} frames): silence there`),
      ...c.removed.map((x) => `  taken out: ${x.len} frames from ${(x.o0 / fps).toFixed(2)} s of the old cut, with its audio`),
      ...c.runs.filter((r) => r.moved).map((r) => `  moved: ${r.len} frames from ${(r.o0 / fps).toFixed(2)} s to ${(r.n0 / fps).toFixed(2)} s, its audio with it`)].join("\n");
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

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
  const pos: string[] = [], flags: Record<string, string | true> = {}, order: [string, string | true][] = [];
  for (let i = 0; i < argv.length; i++) {
    const s = argv[i];
    if (s.startsWith("--")) { const k = s.slice(2); flags[k] = argv[i + 1] !== undefined && !argv[i + 1].startsWith("--") ? argv[++i] : true; order.push([k, flags[k]]); } else pos.push(s);
  }
  return { pos, flags, order };
}

/** An agent's icon file as a data: URL for the window's toolbar. */
function agentIcon(file: string): string {
  const p = home(file);
  const type = ({ ".svg": "image/svg+xml", ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".webp": "image/webp" } as Record<string, string>)[extname(p).toLowerCase()];
  if (!type) throw new Error("--icon: an .svg, .png, .jpg or .webp file");
  const bytes = readFileSync(p);
  if (bytes.length > 16 * 1024) throw new Error(`--icon: ${Math.round(bytes.length / 1024)} KB; keep it under 16 KB (it travels in the project)`);
  return `data:${type};base64,${bytes.toString("base64")}`;
}
/** Puts the agent's icon in the project when it's new or changed (part of the run's own edits). */
function setIcon(o: Open, agent: string, icon: string | null) {
  if (!icon || o.model.meta.get(`agentIcon:${agent}`) === icon) return;
  o.model.meta.set(`agentIcon:${agent}`, icon);
  o.doc.commit();
}

/**
 * A run as a person reads it in Comments and History: plug-in ids as their names ("fx Bass add Omnisphere",
 * not AU:aumu:Ambr:GOSW), so a card says what was added.
 */
function whatOf(cmd: string, args: string[]): string {
  const named = args.map((x) => { if (!/^(AU|VST3|CLAP):/.test(x)) return x; try { return findPlugin(x).name; } catch { return x; } });
  return [cmd, ...named].join(" ");
}

/**
 * Names every commit of this run "<agent>: <what>" (Leo 2026-11-28, "versioning, smart undo"):
 * the window's version before it brings them in and Edit's Revert Agent Edit read it.
 * Returns the unsubscribe (a project kept open by `serve` runs many).
 */
function nameCommits(o: Open, agent: string, what: string): () => void {
  // Asked from a comment (the app's Ask Agent sets TOGEDA_THREAD): the run's edit shows in that thread, with
  // Revert and Keep, rather than as a thread of its own (rec 4 of the comment menu page; agentEdits.ts threadOf).
  const t = process.env.TOGEDA_THREAD, re = t && /^[\w-]{1,64}$/.test(t) ? ` (re: comment ${t})` : "";
  const msg = `${`${agent}: ${what}`.slice(0, 300 - re.length)}${re}`;
  o.doc.setRecordTimestamp(true); // when, for history and the window's versions
  return o.doc.subscribePreCommit((e) => { e.modifier.setMessage(msg); });
}

// ---------- Projects kept open (togeda serve) ----------
// `serve` keeps each project it opened in memory and opens it again only when
// its file changed on disk since (the window wrote it, another togeda).

let serving = false;
/** Under `serve`: the plug-in host kept up between bounces (headless speed rec 2). */
let warmHost: Awaited<ReturnType<typeof openHost>> | null = null;
/** Chains kept loaded in the warm host between bounces (headless speed rec 4): last use and the epoch of their next print. */
const keptChains = new Map<string, { used: number; epoch: number }>();
/**
 * How much memory kept plug-ins may hold, in bytes (Leo 2026-11-28, "check 4 if it wont overflow"): a cold print
 * of 11 Omnispheres peaked at 11.5 GB across the host and its plug-in helpers. A quarter of this Mac's memory, at
 * most 16 GB; TOGEDA_KEEP_PLUGINS_MB sets it, 0 keeps none.
 */
const keepBudget = () => {
  const env = process.env.TOGEDA_KEEP_PLUGINS_MB;
  if (env !== undefined) return Math.max(0, Number(env) || 0) * 1024 * 1024;
  return Math.min(16 * 1024 ** 3, totalmem() / 4);
};
/** The host and every plug-in helper under it, in bytes (resident). */
function hostMemory(pid: number): number {
  try {
    const rows = execFileSync("ps", ["-axo", "pid=,ppid=,rss="], { encoding: "utf8" }).trim().split("\n").map((l) => l.trim().split(/\s+/).map(Number));
    const kids = new Map<number, number[]>();
    for (const [p, pp] of rows) kids.set(pp, [...(kids.get(pp) ?? []), p]);
    const rss = new Map(rows.map(([p, , r]) => [p, r]));
    let sum = 0;
    for (const stack = [pid]; stack.length;) { const p = stack.pop()!; sum += (rss.get(p) ?? 0) * 1024; stack.push(...(kids.get(p) ?? [])); }
    return sum;
  } catch { return 0; }
}
/** After a bounce: the least recently used chains go until the host fits the budget (their helpers end with them). */
async function trimKept(h: { ws: { send: (m: unknown) => void }; pid: number }, dbg: (w: string) => void) {
  const budget = keepBudget();
  for (let i = 0; i < 64 && keptChains.size; i++) {
    const used = hostMemory(h.pid);
    if (used <= budget) { dbg(`kept plug-ins: ${(used / 1024 ** 3).toFixed(1)} GB of ${(budget / 1024 ** 3).toFixed(1)} GB, ${keptChains.size} chains`); return; }
    const [oldest] = [...keptChains.entries()].sort((a, b) => a[1].used - b[1].used)[0];
    keptChains.delete(oldest);
    h.ws.send({ t: "unchain", track: oldest });
    await new Promise((r) => setTimeout(r, 400)); // its helpers end
  }
}
const kept = new Map<string, { o: Open; mtime: number; size: number }>();
const stamp = (file: string) => { try { const st = statSync(file); return { mtime: st.mtimeMs, size: st.size }; } catch { return { mtime: 0, size: -1 }; } };

async function openKept(path: string): Promise<Open> {
  if (!serving) return open(path);
  const file = songFileOf(path);
  await freshen(file);
  const k = kept.get(file), now = stamp(file);
  if (k && k.mtime === now.mtime && k.size === now.size) return k.o;
  const o = await open(file, true);
  kept.set(file, { o, ...now });
  // Seen by this serve: its plug-ins load in the background when they changed since its last warm-up (option 2).
  warmSoon.add(file);
  return o;
}

// ---------- Warm-up (Leo 2026-11-29, "recs" on the headless speed outline, option 2) ----------
// A project serve opens for the first time has its plug-in chains printed in the background, once serve is idle:
// the plug-ins stay loaded in the warm host and the prints go into the print cache, so the first bounce costs what
// a bounce after an edit does (or nothing, when nothing changed). Silent, as every bounce. It never waits for the
// Omnisphere host (hostQueue.ts): taken by someone else, the warm-up just stops. TOGEDA_NO_WARM=1 leaves it out;
// `togeda warm <project>` does it now.
const warmSoon = new Set<string>();
/** Per project, the plug-ins (by track) its last warm-up printed: it warms again only when they change. */
const warmed = new Map<string, string>();
const warmKey = (o: Open) => playingPlugins(o).join("\n");
/** The project's chains printed into the print cache and, under serve, kept loaded. A line saying what it did. */
async function warmUp(o: Open): Promise<string> {
  if (!hostBin()) return "nothing to warm: no plug-in host built";
  if (!playingPlugins(o).length) return "nothing to warm: no plug-ins play";
  const t0 = Date.now();
  let pr: Awaited<ReturnType<typeof printPlugins>> | null = null;
  try {
    // The same range as a plain `togeda bounce` (Tail Until Silent: 10 s past the end), so its prints are the ones kept.
    pr = await printPlugins(o, 0, songEnd(o) + 10 * RATE, true, { warmUp: true });
    return `warm: ${playingPlugins(o).length} plug-ins printed and ${serving ? "kept loaded" : "kept in the print cache"} (${((Date.now() - t0) / 1000).toFixed(1)} s)`;
  } catch (e) {
    if (e instanceof HostTaken) return "not warmed: the Omnisphere host is taken (the first bounce waits for it)";
    throw e;
  } finally {
    if (pr) rmSync(pr.scratch, { recursive: true, force: true });
  }
}
// A write's whole run (open, edit, save) holds the project's lock: one at a time in this process (serve) and, through
// a lock file beside the project, across togeda processes. A save that finds the file changed anyway (the window
// wrote it) refuses rather than drop that edit (`save`).
const lockChain = new Map<string, Promise<void>>();
const sleepMs = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
async function takeFileLock(file: string): Promise<() => void> {
  const lock = `${file}.run.lock`;
  const until = Date.now() + 60_000;
  for (;;) {
    try {
      const fd = openSync(lock, "wx");
      writeFileSync(fd, String(process.pid));
      closeSync(fd);
      return () => rmSync(lock, { force: true });
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
      let stale = false;
      try {
        const pid = Number(readFileSync(lock, "utf8"));
        if (pid) { try { process.kill(pid, 0); } catch (k) { stale = (k as NodeJS.ErrnoException).code === "ESRCH"; } }
        if (Date.now() - statSync(lock).mtimeMs > 10 * 60_000) stale = true; // a run never takes this long
      } catch { /* gone: take it */ stale = true; }
      if (stale) { rmSync(lock, { force: true }); continue; }
      if (Date.now() > until) throw new Error(`${basename(file)} is being written by another togeda (waited 60 s)`);
      await sleepMs(30);
    }
  }
}
async function locked<T>(file: string, fn: () => Promise<T>): Promise<T> {
  const before = lockChain.get(file) ?? Promise.resolve();
  let done!: () => void;
  const mine = new Promise<void>((r) => { done = r; });
  const tail = before.then(() => mine);
  lockChain.set(file, tail);
  await before;
  try {
    const unlock = await takeFileLock(file);
    try { return await fn(); } finally { unlock(); }
  } finally {
    done();
    if (lockChain.get(file) === tail) lockChain.delete(file);
  }
}

async function saveKept(o: Open) {
  await save(o);
  if (serving) kept.set(o.file, { o, ...stamp(o.file) });
}

/** One command line (without "togeda"): its output text. `stdin` is batch's "-". */
export async function run(argv: string[], stdin?: () => string): Promise<string> {
  argv = [...argv];
  // A project link (Copy Link for Agent: togeda://project/<id>/<name>, or the project's studio address) works
  // wherever a project folder does: it is the folder the Togeda app keeps for that project here (./projectLink.ts).
  for (let i = 0; i < argv.length; i++) if (parseAgentLink(argv[i])) argv[i] = await folderOfLink(argv[i]);
  // --agent <name> (or TOGEDA_AGENT): who's editing, in every commit's name and backup.
  const ai = argv.indexOf("--agent");
  const agent = String((ai >= 0 ? argv.splice(ai, 2)[1] : undefined) ?? process.env.TOGEDA_AGENT ?? "agent").replace(/[:\n]/g, " ").trim() || "agent";
  // --json: one JSON answer ({ok, command, result, changes}); --dry-run: a write says what it would change and saves nothing.
  const flag = (f: string) => { const i = argv.indexOf(f); if (i < 0) return false; argv.splice(i, 1); return true; };
  const asJson = flag("--json"), dry = flag("--dry-run");
  jsonOut = asJson;
  // --icon <file> (Leo 2026-11-28, "2"): the agent's own picture for the person's toolbar, kept in the project
  // (meta agentIcon:<agent>) with its next write. SVG, PNG, JPEG or WebP, up to 16 KB.
  const ii = argv.indexOf("--icon");
  const iconFile = ii >= 0 ? argv.splice(ii, 2)[1] : process.env.TOGEDA_AGENT_ICON;
  const icon = iconFile ? agentIcon(iconFile) : null;
  const [cmd, ...rest] = argv;
  const plain = (v: unknown) => (typeof v === "string" ? v : JSON.stringify(v, null, 2));
  const text = (v: unknown, chg?: Change[] | null) => {
    if (asJson) return JSON.stringify({ ok: true, command: cmd, result: v, ...(chg ? { changes: chg.map(changeLine) } : {}), ...(dry ? { dryRun: true } : {}) });
    if (dry) return chg?.length ? `would change:\n${chg.map(changeLine).join("\n")}` : "would change nothing";
    return plain(v);
  };
  if (cmd === "help" && rest[0]) {
    // One command's usage and help (speed rec 10: the slim brief lists usages, an agent reads the rest here).
    const want = rest[0].toLowerCase(), op = (OPS as Record<string, { usage: string; help: string }>)[want];
    if (op) return `togeda ${op.usage}\n  ${op.help}`;
    const hits = (await run(["help"])).split("\n").filter((l) => l.toLowerCase().startsWith(`togeda ${want} `) || l.toLowerCase() === `togeda ${want}`);
    return hits.length ? hits.map((l) => l.replace(/ {2,}/, "\n  ")).join("\n") : `no command "${rest[0]}": togeda help lists them all`;
  }
  if (!cmd || cmd === "help") {
    return ["togeda new <folder> [--name <name>] [--from <project> [--sections]]   a new project folder (Audio 1, 120 BPM), or a template's tracks, plug-ins and mix with no audio",
      "togeda batch <project> [<file> | -]   many commands in one open and save: lines of \"<command> <args…>\" without the project",
      "togeda guide [<section> | --sections]   how to work as an agent: notation, commands, checking a bounce (the repo's togeda skill); one section by a word of its heading",
      "togeda help [<command>]   every command, or one command's usage and what it does",
      "togeda agent-brief [--full]   the system prompt of an agent asked from the app or togeda tui: the rules and every command's usage (--full: the whole guide and help)",
      "togeda similar <audio file | project> [--in <folder>] [--by timbre|rhythm|harmony] [--max n]   the closest files in your library (sound places, ~/Music, Freesound downloads) by sound, rhythm and harmony",
      "togeda sounds <words…> [--in dir] [--bpm n] [--key Am] [--min s] [--max s] [--tempo] [--like <file> [--by timbre|rhythm|harmony]] [--import <project> [--pick 1,3] [--track t] [--at bar] [--no-warp] [--no-key]]   find audio in your Places, ~/Music, ~/Splice; imported loops follow the project's tempo and key",
      "togeda listen <project | audio file> [--every 4|8] [--stock]   the song as a listener hears it, a line per 8 bars (in, out, lifts, drops, new, nothing new); the whole: contrast, hook, tension and release, register, feel (--stock: audio tracks that all but match a library sound); then monotony and what happens at each section change",
      "togeda taste add <name> <files|folders|links… --on-request> [--players 5] [--refresh] [--limit 50] | list | show <name> | remove <name> [<song>…] | check <project|file> <name> | decide <project> keep|revert [<edit>] | learn [<project>…] | rank <project> <comment id | #clip --a … --b … | other projects…>   taste profiles (a label, album or playlist in numbers and ranges) and what the person keeps and reverts. Links (only when the person asked: --on-request): played, never downloaded, by up to 5 hidden muted players through the sites' own pages, whole tracks at 1x; each track once ever, 50 a day per site",
      "togeda music <audio file> [--sections-to <project>] [--build <project>] [--groove-to <project> [--groove-name n]] [--drums-to <project> [--bars n] [--at bar]]   a reference as music: tempo, key, chords by bar, sections, groove with accents, drum fills and breaks, energy (builds, drops), bass, top line and its motifs; --build: a skeleton of MIDI tracks; --groove-to: its groove for Quantize",
      "togeda picture <video> [--frames <dir>] [--to <project> [--attach] [--markers]]   a video's rate, timecode, cuts and a still per shot (Mac); cuts as bars, the project's picture, sections; an .svg or .html animation goes into the project (same name again: updated in place)",
      "togeda plugins [<search>]   the plug-ins on this Mac (AU, VST3, CLAP), for fx add",
      "togeda patterns [<words>] [--kind drums|bass|chords] [--source s] [--fill] [--bpm n] [--all] | sources | fill <source> | clean <source> | repeats   material to place (pattern) or use in a score file: real drummers' takes and fills (Groove MIDI, CC BY 4.0, fetched on request) and parts saved by hand",
      "togeda library [map <plug-in> | search <words> [--plugin p] [--max n] | find <plug-in> [words] [--category … --mood … --genre … …] [--kind rack] [--max n] | filters <plug-in> [--filter <name>] | forget <plug-in>]   a plug-in's sounds mapped when you ask (its presets; Omnisphere's library files too), searchable by name, folder, tags; find by the library's own filters",
      "togeda watch <project> [--once] [--timeout s] [--json]   what changes as it happens: your edits in the window and agents' runs",
      "togeda watch <project> --window [--once] [--timeout s] [--json]   the Togeda window live: the person's edits, comments, play, stop, the bar playing, selection",
      "togeda tui <project>   the project in the terminal: arrangement, mix, comments with the agent (ask Claude, pick its choices, keep or revert); live as the window or an agent edits",
      "togeda serve [--port <n>] [--idle <minutes>]   keeps projects open: POST [\"<command>\", \"<project>\", …] as JSON to it (curl), a few ms a command; the first togeda command starts one by itself (TOGEDA_AUTOSERVE=0 doesn't), which ends after 30 idle minutes",
      ...Object.values(OPS).map((o) => `togeda ${o.usage.padEnd(62)} ${o.help}`),
      "", "<project> is a project folder or its .togeda, or its link (togeda://project/<id>/<name>, from Copy Link for Agent); edits save at once. --agent <name> names the edits; --dry-run says what a",
      "write would change and saves nothing; --json answers {ok, command, result, changes} (errors: {ok: false, error});",
      "--icon <svg|png> (or TOGEDA_AGENT_ICON) shows your own picture for --agent in the person's toolbar."].join("\n");
  }
  if (cmd === "guide") {
    // The agents' guide: the repo's Claude skill (.claude/skills/togeda/SKILL.md), without its header; `guide <word>`
    // gives only the sections whose heading has that word (speed rec 10), `guide --sections` their headings.
    const all = readFileSync(PACKAGED ? join(ROOT, "SKILL.md") : join(ROOT, ".claude", "skills", "togeda", "SKILL.md"), "utf8").replace(/^---[\s\S]*?---\n+/, "").trim();
    const parts = all.split(/\n(?=## )/);
    if (rest[0] === "--sections") return parts.slice(1).map((x) => x.split("\n")[0].replace(/^## /, "")).join("\n");
    if (rest[0]) {
      const w = rest.join(" ").toLowerCase(), hit = parts.slice(1).filter((x) => x.split("\n")[0].toLowerCase().includes(w));
      return hit.length ? hit.join("\n\n") : `no section with "${rest.join(" ")}"; togeda guide --sections lists them`;
    }
    return all;
  }
  if (cmd === "agent-brief") {
    // What an agent started from the app (Ask Agent) or togeda tui gets as its system prompt (Leo 2026-11-28, "claude
    // dont understand tooling from togeda calls"): the guide and every command, from this very CLI, so it is never
    // behind what togeda can do.
    const full = rest.includes("--full") || process.env.TOGEDA_BRIEF === "full";
    const guide = await run(["guide"]), all = await run(["help"]);
    // The slim brief (speed rec 10, Leo 2026-11-29): the rules, how things are written and the guide's section
    // names, and every command's usage without its help (`togeda help <command>`, `togeda guide <section>` read the
    // rest when needed). About a third of the full one; --full (TOGEDA_BRIEF=full) is the whole guide and help.
    if (!full) {
      const sections = guide.split(/\n(?=## )/);
      const keep = sections.filter((x) => /^## (Asked from a comment|How things are written)/.test(x));
      const opsLines = new Set(Object.values(OPS).map((o) => `togeda ${o.usage}`.split(" ")[1]));
      const index = [...all.split("\n").filter((l) => l.startsWith("togeda ") && !opsLines.has(l.split(" ")[1])).map((l) => l.replace(/ {2,}.*$/, "")),
        ...Object.values(OPS).map((o) => `togeda ${o.usage}`)];
      return [
        "# You are Togeda's agent, asked from a comment",
        "You run headless on the person's Mac, in the project's folder, with one tool: the `togeda` command line (run as `togeda …`; the project is `.`).",
        "- Every command is listed below by its usage. `togeda help <command>` says what one does and its flags; `togeda guide <section>` reads a part of the guide. Read them before a command you haven't used yet; never say togeda can't do something before checking.",
        "- Answer from measurements, not guesses: listen, analyze (--at <track>/<plug-in> for what one plug-in does, --vs for what your run changed), music, compare --deep, taste check, fx … show, library search; quote their numbers.",
        "- No web tools here. A link: `togeda taste add \"<name>\" <link> --on-request`. A file: `togeda music <file>`, `togeda compare . <file> --deep`. Never suggest installing or running another program.",
        "- If a command fails, read its error and `togeda help <command>`, then try again before telling the person.",
        "",
        ...keep,
        "",
        `## The guide's sections (togeda guide <section>)\n${sections.slice(1).map((x) => `- ${x.split("\n")[0].replace(/^## /, "")}`).join("\n")}`,
        "",
        "## Every command (togeda help <command> for its help)",
        ...index,
      ].join("\n");
    }
    return [
      "# You are Togeda's agent, asked from a comment",
      "You run headless on the person's Mac, in the project's folder, with one tool: the `togeda` command line (run as `togeda …`; the project is `.`).",
      "- A project link the person pastes (togeda://project/<id>/<name>, from Copy Link for Agent) names another project on this computer: use it as the project in any command.",
      "- Use the commands below for everything: listening, analysis, references, sounds, plug-ins, edits. Never say togeda can't do something, or that a tool is missing, before checking `togeda help` and trying the command.",
      "- Answer from measurements, not guesses: run the command that measures it (listen, analyze, music, compare --deep, taste check, fx … show, library search) and quote its numbers.",
      "- No web tools here. A reference given as a link: `togeda taste add \"<name>\" <link> --on-request` fetches and measures it (the person's comment asking about it counts as asking). A file: `togeda music <file>`, `togeda compare . <file> --deep`.",
      "- Plug-ins and their effects: `togeda fx . <track>` lists them, `togeda fx . <track> show <n>` reads a plug-in's parameters (reverb size, delay time, mix), `togeda library search` finds sounds and presets.",
      "- If a command fails, read its error and try the right form (`togeda help` has every usage) before telling the person.",
      "- Never suggest installing, allowing or running another program (yt-dlp, ffmpeg, a downloader, a browser): togeda has what you need, and only togeda commands run here. Links are played in the browser by `togeda taste add … --on-request`, never downloaded.",
      "",
      guide,
      "",
      "## Every command (togeda help)",
      all,
    ].join("\n");
  }
  if (cmd === "picture") {
    // togeda picture <video> [--frames <dir>] [--to <project> [--attach] [--markers]] (Leo 2026-11-28, video from the
    // command line): size, rate, start timecode and cuts (as the window finds them), stills of each shot to look at;
    // --to: where each cut falls in the project (bar.beat), --attach makes it the project's picture with its cut
    // marks, --markers puts a section at each cut ("Shot 2"…). --attach also puts the video in the project's folder
    // (Picture/, beside the .togeda), where the Togeda window links it by itself, no Link Video click (Leo 2026-11-28, "build it").
    const a = parse(rest);
    const file = a.pos[0] ? home(a.pos[0]) : "";
    if (!file || !existsSync(file)) throw new Error("usage: togeda picture <video> [--frames <dir>] [--to <project> [--attach] [--markers]]");
    if (isCodeName(file)) {
      // togeda picture <file.svg|file.html> [--to <project> --attach] (Leo 2026-11-29, recs 14-17 of the picture pins
      // page): an animation in code as the picture. Its text goes into the project (everyone has it, the open window
      // plays the new text on the same frame), and a copy into the folder's Picture/. Attaching the same name again
      // updates that cut in place, so an agent can work on the animation and its score together; another name is a
      // new cut.
      const r = readCode(basename(file), readFileSync(file, "utf8"));
      if ("error" in r) throw new Error(`${basename(file)}: ${r.error}`);
      const rate = nearestRate(r.fps);
      const out: Record<string, unknown> = { file: basename(file), kind: r.kind, size: `${r.w}x${r.h}`, fps: rate.fps, seconds: r.dur,
        cuts: r.cuts.map((t, i) => ({ shot: i + 2, at: t })) };
      if (a.flags.to) {
        const o = await openKept(String(a.flags.to));
        const m = o.model;
        for (const c of out.cuts as { at: number; bar?: string }[]) c.bar = bar(o, m.framesToTicks(c.at * RATE));
        if (a.flags.attach) {
          o.agent = agent; o.what = `picture ${basename(file)}`;
          const off = nameCommits(o, agent, o.what);
          try {
            const now = m.video(), name = basename(file).slice(0, 255);
            if (now?.code && now.name === name) {
              m.setVideoCode(now.id, r.text);
              m.updateVideo({ ...now, code: r.kind, dur: r.dur, w: r.w, h: r.h, size: r.text.length });
              m.setVideoRate(rate);
              m.setVideoCuts(now.id, r.cuts);
              out.attached = "updated: the open window plays the new version on the same frame";
            } else {
              const id = newKey(), v = { id, name, size: r.text.length, dur: r.dur, w: r.w, h: r.h, tc: 0, by: agent, code: r.kind };
              m.setVideoCode(id, r.text);
              if (now) m.addVideoVersion(v, rate); else m.setVideo(v, rate);
              if (r.cuts.length) m.setVideoCuts(id, r.cuts);
              out.attached = `the project's picture now${now ? " (a new cut; the one before stays in Picture Cut)" : ""}`;
            }
            o.doc.commit();
          } finally { off(); }
          if (!dry) {
            const dest = join(dirname(o.file), "Picture", basename(file));
            if (resolve(file) !== resolve(dest)) { mkdirSync(dirname(dest), { recursive: true }); copyFileSync(file, `${dest}.part`); renameSync(`${dest}.part`, dest); }
            await saveKept(o);
          } else kept.delete(o.file);
        }
      }
      if (asJson) return text(out);
      return [`${out.file}  ${r.kind === "svg" ? "SVG animation" : "HTML page"}  ${out.size}  ${rate.fps} fps  ${r.dur} s`,
        ...((out.cuts as { shot: number; at: number; bar?: string }[]).map((c) => `cut to shot ${c.shot} at ${c.at} s${c.bar ? `  bar ${c.bar}` : ""}`)),
        ...(out.attached ? [`attached: ${out.attached}`] : [])].join("\n");
    }
    const exe = process.env.TOGEDA_PICTURE ?? builtTool("togeda-picture");
    if (!exe) throw new Error("no togeda-picture (Mac only): cmake --build build-bridge --target togeda-picture");
    let raw = "";
    try { raw = execFileSync(exe, [file, ...(a.flags.frames ? ["--frames", resolve(String(a.flags.frames))] : [])], { encoding: "utf8" }); } catch (e) { raw = String((e as { stdout?: string }).stdout ?? ""); }
    const v = JSON.parse(raw.trim() || "{}");
    if (v.error) throw new Error(`${basename(file)}: ${v.error}`);
    const rate = nearestRate(v.fps);
    const tcFrames = Math.round(v.tc * rate.fps);
    const tcOf = (sec: number) => framesToTc(tcFrames + Math.round(sec * rate.fps), rate);
    const out: Record<string, unknown> = { file: basename(file), size: `${v.w}x${v.h}`, fps: Math.round(v.fps * 1000) / 1000, seconds: v.dur, startTimecode: tcOf(0),
      cuts: (v.cuts as number[]).map((t, i) => ({ shot: i + 2, at: Math.round(t * 1000) / 1000, timecode: tcOf(t) })), frames: v.frames };
    if (a.flags.to) {
      const o = await openKept(String(a.flags.to));
      const m = o.model;
      const atBar = (sec: number) => bar(o, m.framesToTicks(sec * RATE));
      for (const c of out.cuts as { at: number; bar?: string }[]) c.bar = atBar(c.at);
      if (a.flags.attach || a.flags.markers) {
        o.agent = agent; o.what = `picture ${basename(file)}`;
        const off = nameCommits(o, agent, o.what);
        try {
          if (a.flags.attach) {
            const id = newKey();
            m.setVideo({ id, name: basename(file), size: v.size, dur: v.dur, w: v.w, h: v.h, tc: tcFrames, by: agent }, rate);
            if ((v.cuts as number[]).length) m.setVideoCuts(id, v.cuts);
            out.attached = `the project's picture now; the Togeda window plays it from Picture/${basename(file)}`;
          }
          if (a.flags.markers) {
            m.addMarker(0, "Shot 1");
            for (const c of out.cuts as { at: number; shot: number }[]) m.addMarker(m.framesToTicks(c.at * RATE), `Shot ${c.shot}`);
          }
          o.doc.commit();
        } finally { off(); }
        // The file first, then the song: a window that takes the song in finds the file there.
        if (!dry && a.flags.attach) {
          const dest = join(dirname(o.file), "Picture", basename(file));
          if (resolve(file) !== resolve(dest) && !(existsSync(dest) && statSync(dest).size === statSync(file).size)) {
            mkdirSync(dirname(dest), { recursive: true });
            copyFileSync(file, `${dest}.part`);
            renameSync(`${dest}.part`, dest); // never half a file under the name the window looks for
          }
        }
        if (!dry) await saveKept(o); else kept.delete(o.file);
      }
    }
    if (asJson) return text(out);
    return [`${out.file}  ${out.size}  ${out.fps} fps  ${v.dur} s  starts ${out.startTimecode}`,
      ...((out.cuts as { shot: number; at: number; timecode: string; bar?: string }[]).map((c) => `cut to shot ${c.shot} at ${c.at} s  ${c.timecode}${c.bar ? `  bar ${c.bar}` : ""}`)),
      ...((v.frames as string[]).length ? [`stills: ${(v.frames as string[]).join("  ")}`] : []),
      ...(out.attached ? [`attached: ${out.attached}`] : [])].join("\n");
  }
  if (cmd === "loop" && rest.includes("--in")) {
    // togeda loop --in <folder> --save <folder> [--per 2] [--min 85] [--bars …] [--beats 4] (rec 8): the best clean
    // loops of every take in a folder, each saved as a WAV exactly its bars long whose last --xf ms crossfades
    // from the take's audio before the loop, so it loops seamlessly anywhere; named "<take> · bars a-b · N bars ·
    // BPM · key" so sounds finds them by tempo and key. A file already saved is left alone, so a rerun adds only
    // what's new (the analysis is kept too).
    const a = parse(rest), from = home(String(a.flags.in));
    if (!a.flags.save || a.flags.save === true) throw new Error("loop --in: say where the loops go with --save <folder>");
    const to = home(String(a.flags.save));
    if (!existsSync(from) || !statSync(from).isDirectory()) throw new Error(`no folder ${a.flags.in}`);
    const per = a.flags.per !== undefined ? num(a.flags.per, "per") : 2, min = a.flags.min !== undefined ? num(a.flags.min, "min") : 85;
    const xfMs = a.flags.xf !== undefined ? num(a.flags.xf, "xf") : 15, beats = beatsOf(a);
    const takes: string[] = [];
    const walk = (d: string) => {
      if (resolve(d) === resolve(to)) return;
      for (const e of readdirSync(d, { withFileTypes: true }).sort((x, y) => x.name.localeCompare(y.name))) {
        if (e.name.startsWith(".")) continue;
        const f = join(d, e.name);
        if (e.isDirectory()) walk(f); else if (AUDIO_EXT.test(e.name)) takes.push(f);
      }
    };
    walk(from);
    if (!takes.length) throw new Error(`no audio files in ${a.flags.in}`);
    if (!dry) mkdirSync(to, { recursive: true });
    // What each take gave last time, by its size and time and the options (in the save folder): a rerun reads only
    // takes that are new or changed (a rerun of 1,587 takes analysed them all again, 24 min; Mac test 2026-11-29).
    const indexFile = join(to, ".togeda-loops.json"), opts = JSON.stringify([LOOPS_VERSION, loopLengths(a) ?? null, beats, per, min, xfMs]);
    let index: Record<string, { size: number; mtime: number; opts: string; files: string[]; said?: string }> = {};
    try { index = JSON.parse(readFileSync(indexFile, "utf8")); } catch { /* first run */ }
    const keep = () => { if (!dry) try { writeFileSync(indexFile, JSON.stringify(index)); } catch { /* a full disk */ } };
    // A take kept as WAV and MP3 (or any two formats) is one take: the first in this order is read, the rest skipped.
    const rank = (f: string) => [".wav", ".wave", ".aif", ".aiff", ".flac", ".caf", ".m4a", ".mp3", ".ogg"].indexOf(extname(f).toLowerCase());
    const byTake = new Map<string, string>();
    for (const f of [...takes].sort((x, y) => rank(x) - rank(y))) { const k = join(dirname(f), basename(f).replace(/\.[^.]+$/, "")).toLowerCase(); if (!byTake.has(k)) byTake.set(k, f); }
    const lines: string[] = [];
    let saved = 0, had = 0, same = 0, unchanged = 0;
    for (const f of takes) {
      const take = basename(f).replace(/\.[^.]+$/, "");
      if (byTake.get(join(dirname(f), take).toLowerCase()) !== f) { same++; continue; }
      const st = statSync(f), was = index[resolve(f)];
      if (was && was.size === st.size && was.mtime === st.mtimeMs && was.opts === opts && was.files.every((x) => existsSync(join(to, x)))) { unchanged++; had += was.files.length; continue; }
      const made: string[] = [];
      try {
        const { loops, keyAt } = await loopsIn(f, { lengths: loopLengths(a), xfMs, beatsPerBar: beats });
        const good = bestLoops(loops, per).filter((x) => x.score >= min && !x.notes.some((n) => n.startsWith("its kicks drift")));
        if (!good.length) {
          lines.push(`${take}: no loop scores ${min} or more${loops.length ? ` (best ${Math.round(Math.max(...loops.map((x) => x.score)))})` : ""}`);
          index[resolve(f)] = { size: st.size, mtime: st.mtimeMs, opts, files: [] }; continue;
        }
        const ch = pcmOf(f);
        for (const x of good) {
          const k = keyAt(x.s)?.replace(/\s*major$/i, "").replace(/\s*minor$/i, "m");
          const bpmText = Number.isInteger(r1(x.bpm)) ? String(r1(x.bpm)) : r1(x.bpm).toFixed(1);
          const name = `${take} · ${x.bars === 1 ? `bar ${x.bar + 1}` : `bars ${x.bar + 1}-${x.bar + x.bars}`} · ${x.bars} bar${x.bars > 1 ? "s" : ""} · ${bpmText} BPM${k ? ` · ${k}` : ""}.wav`;
          const out = join(to, name.replace(/[/\\:]/g, "-"));
          made.push(basename(out));
          if (existsSync(out)) { had++; continue; }
          if (dry) { lines.push(`would save ${basename(out)}  (score ${Math.round(x.score)})`); continue; }
          // The end's last xf frames fade into the audio before the start, which plays on into the start itself.
          const len = x.e - x.s, xf = Math.min(Math.round((xfMs / 1000) * RATE), x.s, Math.floor(len / 4));
          const chs = ch.map((c) => {
            const o2 = c.slice(x.s, x.e);
            for (let i = 0; i < xf; i++) {
              const t = (i + 0.5) / xf, out2 = Math.cos((t * Math.PI) / 2), in2 = Math.sin((t * Math.PI) / 2);
              o2[len - xf + i] = c[x.e - xf + i] * out2 + c[x.s - xf + i] * in2;
            }
            return o2;
          });
          writeFileSync(out, floatWav(chs, bextChunk({ at: 0, rate: RATE, description: `${take} bars ${x.bar + 1}-${x.bar + x.bars}`, channels: chs.length, bits: 32, float: true })));
          lines.push(`saved ${basename(out)}  (score ${Math.round(x.score)})`); saved++;
        }
        index[resolve(f)] = { size: st.size, mtime: st.mtimeMs, opts, files: made };
      } catch (e) {
        lines.push(`${take}: ${e instanceof Error ? e.message.replace(/^[^:]*: /, "") : e}`);
        if (/no steady beat|free time|too short/.test(String(e))) index[resolve(f)] = { size: st.size, mtime: st.mtimeMs, opts, files: [] };
      } finally { pcmKept.delete(f); }
      if (!dry && (saved + unchanged) % 20 === 0) keep();
    }
    keep();
    lines.push(`${takes.length} take${takes.length > 1 ? "s" : ""}: ${dry ? "nothing saved (--dry-run)" : `${saved} loop${saved === 1 ? "" : "s"} saved to ${a.flags.save}`}${had ? `, ${had} already there` : ""}${unchanged ? `, ${unchanged} take${unchanged > 1 ? "s" : ""} unchanged since the last run` : ""}${same ? `, ${same} other format${same > 1 ? "s" : ""} of the same take${same > 1 ? "s" : ""} skipped` : ""}; find them: togeda sounds --in ${JSON.stringify(String(a.flags.save))}`);
    return lines.join("\n");
  }
  if (cmd === "loop" && rest[0] && AUDIO_EXT.test(rest[0]) && !rest[0].endsWith(".togeda")) {
    // togeda loop <audio file> [--bars 1,2,4,8] [--max 8] [--import <project> --pick n …]: a recording's loops
    // before it is in a project; --import brings it in and makes the picked one (loop <project> #clip --pick n).
    const a = parse(rest), file = home(a.pos[0]);
    if (!existsSync(file)) throw new Error(`no file ${a.pos[0]}`);
    if (a.flags.import) {
      if (a.flags.pick === undefined) throw new Error("loop --import: say which loop with --pick <n> (togeda loop <file> lists them)");
      const project = String(a.flags.import);
      const done = await run(["import", project, file, "--track", "new", "--agent", agent, ...(dry ? ["--dry-run"] : [])]);
      const id = /#([\w-]+)/.exec(done)?.[1];
      if (dry || !id) return done;
      const pass = rest.slice(1).flatMap((x, i, all) => (x === "--import" ? [] : all[i - 1] === "--import" ? [] : [x]));
      const made = await run(["loop", project, `#${id}`, ...pass, "--agent", agent]);
      return `${done}\n${made}`;
    }
    const max = a.flags.max !== undefined ? num(a.flags.max, "max") : 8;
    const { loops, bpm, stretches } = await loopsIn(file, { lengths: loopLengths(a), xfMs: a.flags.xf !== undefined ? num(a.flags.xf, "xf") : 15, beatsPerBar: beatsOf(a) });
    const top = bestLoops(loops, max);
    if (asJson) return text({ bpm, stretches, loops: top.map((x, i) => loopJson(x, i + 1)) });
    return [`${basename(file)}: ${tempoWords(bpm, stretches)}, ${loops.length} loops found; best:`, ...offGridWarning(loops), ...top.map((x, i) => loopLine(x, i + 1)),
      `make one: togeda loop ${a.pos[0]} --import <project> --pick <n>`].join("\n") || "no loops";
  }
  if (cmd === "music") {
    // togeda music <file> [--bars] [--sections-to <project>]: a reference as music: tempo, key, chords by bar, sections (Leo 2026-11-28).
    const a = parse(rest);
    const file = a.pos[0] ? home(a.pos[0]) : "";
    if (!file || !existsSync(file)) throw new Error("usage: togeda music <audio file> [--bars] [--sections-to <project>]");
    // --bars (speed outline option 4): tempo, bars, chords, sections, key only, a fraction of the full read; a full
    // read already kept answers it too.
    const barsOnly = !!a.flags.bars;
    const fullKept = barsOnly ? keptRead(["music", file], renderBin()) : null;
    const r = fullKept && existsSync(fullKept) ? renderJson(["music", file], 64 << 20) : renderJson(barsOnly ? ["music", file, "--bars"] : ["music", file], 64 << 20);
    // Chords as rows of 4 bars, a section's letter where it starts.
    const starts = new Map<number, string>(r.sections.map((x: { fromBar: number; label: string }) => [x.fromBar, x.label]));
    const rows: string[] = [];
    for (let i = 0; i < r.chords.length; i += 4) {
      const label = [0, 1, 2, 3].map((k) => starts.get(i + k + 1)).find(Boolean);
      rows.push(`${String(i + 1).padStart(4)}  ${r.chords.slice(i, i + 4).map((c: string) => c.padEnd(4)).join(" | ")}${label ? `   ← ${label}` : ""}`);
    }
    const changes = <T extends { fromBar: number }>(list: T[], key: (x: T) => string) => list.filter((x, i) => i === 0 || key(x) !== key(list[i - 1]));
    const out = {
      file: basename(file), seconds: r.seconds, bpm: r.beatConfidence > 2 ? r1(r.bpm) : null, bars: r.bars, barsAreBeats: r.barsAreBeats, firstBarAt: r.firstBarAt,
      key: changes(r.key as { fromBar: number; key: string }[], (x) => x.key).map((x) => `${x.key} from bar ${x.fromBar}`),
      tempo: changes(r.tempo as { fromBar: number; bpm: number }[], (x) => String(Math.round(x.bpm))).map((x) => `${x.bpm} BPM from bar ${x.fromBar}`),
      // Each stretch's tempo by the second it starts (every 8 bars), for a reader that times them.
      tempoAt: (r.tempo as { fromBar: number; bpm: number }[]).map((x) => ({ at: r.barStarts?.[x.fromBar - 1] !== undefined ? +(r.barStarts[x.fromBar - 1] / RATE).toFixed(2) : null, bpm: x.bpm })).filter((x) => x.at !== null),
      // Where the tempo holds (findBeats' windows joined), how sure (0..1, under 0.2 "unsure") and the next best tempo.
      stretches: ((r.stretches ?? []) as Stretch[]).map((x) => ({ ...x, unsure: x.sure < UNSURE })),
      sections: r.sections.map((x: { label: string; fromBar: number; toBar: number; start: number; end: number; levelDb: number }) => `${x.label}  bars ${x.fromBar}-${x.toBar}  ${x.start.toFixed(1)}-${x.end.toFixed(1)} s  ${x.levelDb} dB`),
      chords: r.chords,
    };
    // --sections-to: the reference's tempo and its sections as the project's sections, at the same bars.
    const sectionsTo = async () => {
      if (!a.flags["sections-to"]) return;
      const o = await openKept(String(a.flags["sections-to"]));
      o.agent = agent; o.what = `sections from ${basename(file)}`;
      const off = nameCommits(o, agent, o.what);
      try {
        if (out.bpm) o.model.setTempo(Math.round(out.bpm));
        for (const x of r.sections as { label: string; fromBar: number }[]) o.model.addMarker(o.model.parseBarsText(String(x.fromBar)) ?? 0, x.label);
      } finally { off(); }
      if (!dry) await saveKept(o); else kept.delete(o.file);
    };
    if (barsOnly) {
      if (a.flags.build || a.flags["groove-to"]) throw new Error("--bars leaves out the groove and the lines: --build and --groove-to need the full read (no --bars)");
      await sectionsTo();
      if (asJson) return text({ ...out, barsOnly: true });
      return [`${out.file}  ${out.seconds} s  ${tempoWords(out.bpm, out.stretches)}  key ${out.key.join(", ") || "?"}`,
        `sections: ${out.sections.join(" · ")}`, "chords (4 bars a row):", ...rows, "(bars only: no --bars for the groove, energy, motifs, bass and top line)"].join("\n");
    }
    // The rest of the answer, added below in this order (the JSON keeps it).
    const more: Record<string, unknown> = out;
    // The groove each section keeps: a 16th counts where most of its bars hit (one bar's bleed and ghost notes drop out).
    type G = { bar: number; kick: string; snare: string; hats: string; kickVel?: string; snareVel?: string; hatsVel?: string };
    const grooveOf = (from: number, to: number) => {
      const bars = (r.groove as G[]).filter((g) => g.bar >= from && g.bar <= to);
      const keep = (k: "kick" | "snare" | "hats", ch: string) => [...Array(16)].map((_, i) => (bars.filter((g) => g[k][i] === ch).length * 2 > bars.length ? ch : ".")).join("");
      // Accents (rec 4): each kept 16th's usual strength over its bars, 1-9 (7 is the drum's usual hit).
      const acc = (k: "kick" | "snare" | "hats", row: string) => [...row].map((c, i) => {
        if (c === ".") return ".";
        const v = bars.map((g) => Number(g[`${k}Vel`]?.[i])).filter((x) => x > 0);
        return v.length ? String(Math.round(v.reduce((x, y) => x + y, 0) / v.length)) : "7";
      }).join("");
      const kick = keep("kick", "K"), snare = keep("snare", "S"), hats = keep("hats", "H");
      return { kick, snare, hats, kickAccents: acc("kick", kick), snareAccents: acc("snare", snare), hatsAccents: acc("hats", hats) };
    };
    const secs = r.sections as { label: string; fromBar: number; toBar: number }[];
    const groove = secs.map((x) => ({ section: x.label, bars: `${x.fromBar}-${x.toBar}`, ...grooveOf(x.fromBar, x.toBar) }));
    more.groove = groove;
    // Fills and changes (rec 5): bars whose drums differ from their section's groove: no drums (a break), more
    // hits late in the bar (a fill), or simply another pattern.
    const drumChanges: { bar: number; what: string }[] = [];
    for (const x of secs) {
      const g = grooveOf(x.fromBar, x.toBar), usual = g.kick + g.snare + g.hats, hitsIn = (t: string) => [...t].filter((c) => c !== ".").length;
      if (hitsIn(usual) < 3) continue;
      for (const b of (r.groove as G[]).filter((y) => y.bar >= x.fromBar && y.bar <= x.toBar)) {
        const now = b.kick + b.snare + b.hats;
        const diff = [...now].filter((c, i) => (c !== ".") !== (usual[i] !== ".")).length;
        const late = (t: string) => hitsIn(t.slice(12, 16)) + hitsIn(t.slice(28, 32)) + hitsIn(t.slice(44, 48));
        // A break: the kick and snare drop out (what's left, hats or a bass's attack, doesn't hold the beat).
        if (hitsIn(now) <= hitsIn(usual) / 4 || (hitsIn(g.kick) + hitsIn(g.snare) >= 3 && !hitsIn(b.kick) && !hitsIn(b.snare))) drumChanges.push({ bar: b.bar, what: "break (drums out)" });
        else if (hitsIn(b.snare) >= 8 && hitsIn(b.snare) >= 2 * hitsIn(g.snare)) drumChanges.push({ bar: b.bar, what: "snare roll" });
        else if (diff >= 4 && late(now) >= late(usual) + 3) drumChanges.push({ bar: b.bar, what: "fill" });
        else if (diff >= 6) drumChanges.push({ bar: b.bar, what: "another pattern" });
      }
    }
    more.drumChanges = drumChanges;
    // The energy map (rec 7): each section's loudness, brightness, width and low end, and where it builds and drops.
    type E = { bar: number; db: number; bright: number; width: number; low: number };
    const energy = (r.energy ?? []) as E[];
    let energyMap: { sections: { section: string; bars: string; db: number | null; brightPercent: number | null; widthPercent: number | null; lowPercent: number | null }[]; builds: string[]; drops: string[]; bars: E[] } | undefined;
    if (energy.length) {
      const avg = (from: number, to: number, k: keyof E) => { const v = energy.filter((e) => e.bar >= from && e.bar <= to).map((e) => e[k]); return v.length ? r1(v.reduce((x, y) => x + y, 0) / v.length) : null; };
      const builds: string[] = [], drops: string[] = [];
      // A build: 2 or more bars in a row each louder or brighter than the last, 3 dB or 50% brighter in all.
      for (let i = 1; i < energy.length;) {
        let j = i;
        while (j < energy.length && (energy[j].db > energy[j - 1].db + 0.3 || energy[j].bright > energy[j - 1].bright * 1.08)) j++;
        if (j - i >= 2 && (energy[j - 1].db - energy[i - 1].db >= 3 || energy[j - 1].bright >= energy[i - 1].bright * 1.5)) builds.push(`bars ${energy[i - 1].bar}-${energy[j - 1].bar}`);
        i = j + 1;
      }
      // A drop: a bar 4 dB louder than the one before, or the low end coming back (+15 points) after a quieter stretch.
      for (let i = 1; i < energy.length; i++)
        if (energy[i].db >= energy[i - 1].db + 4 || energy[i].low >= energy[i - 1].low + 15) drops.push(`bar ${energy[i].bar}`);
      more.energy = energyMap = {
        sections: secs.map((x) => ({ section: x.label, bars: `${x.fromBar}-${x.toBar}`, db: avg(x.fromBar, x.toBar, "db"), brightPercent: avg(x.fromBar, x.toBar, "bright"), widthPercent: avg(x.fromBar, x.toBar, "width"), lowPercent: avg(x.fromBar, x.toBar, "low") })),
        builds, drops, bars: energy,
      };
    }
    // Motifs (rec 2): a phrase of the top line (1 or 2 bars) that comes back at other bars, as notes or a step away.
    let topMotifs: { bars: string; length: number; comesBackAt: number[]; transposed: number[] }[] = [];
    {
      const top = r.top as { pitch: number; at: number; length: number }[], nb = r.bars as number;
      const grid = new Array(nb * 16).fill(-1);
      for (const n of top) for (let k = 0; k < Math.round(n.length * 4); k++) { const i = Math.round(n.at * 4) + k; if (i >= 0 && i < grid.length) grid[i] = n.pitch; }
      const motifs: { bars: string; length: number; comesBackAt: number[]; transposed: number[] }[] = [];
      const used = new Set<number>();
      for (const L of [2, 1]) {
        for (let a0 = 0; a0 + L <= nb; a0++) {
          if (used.has(a0)) continue;
          const seg = grid.slice(a0 * 16, (a0 + L) * 16);
          if (seg.filter((p) => p >= 0).length < 4 * L) continue;
          const back: number[] = [], shift: number[] = [];
          for (let b0 = a0 + L; b0 + L <= nb; b0++) {
            const other = grid.slice(b0 * 16, (b0 + L) * 16);
            // The same shape at any transposition: the most common pitch difference where both play.
            const diffs = new Map<number, number>();
            seg.forEach((p, i) => { if (p >= 0 && other[i] >= 0) diffs.set(other[i] - p, (diffs.get(other[i] - p) ?? 0) + 1); });
            const [d, n] = [...diffs].sort((x, y) => y[1] - x[1])[0] ?? [0, 0];
            const both = seg.filter((p, i) => p >= 0 || other[i] >= 0).length;
            if (both && n / both >= 0.8) { back.push(b0 + 1); shift.push(d); }
          }
          if (back.length) {
            motifs.push({ bars: L === 1 ? `${a0 + 1}` : `${a0 + 1}-${a0 + L}`, length: L, comesBackAt: back, transposed: shift });
            for (const b of [a0, ...back.map((x) => x - 1)]) for (let k = 0; k < L; k++) used.add(b + k);
          }
        }
      }
      more.motifs = topMotifs = motifs.sort((x, y) => y.comesBackAt.length * y.length - x.comesBackAt.length * x.length).slice(0, 4);
    }
    more.swingPercent = r.swingPercent;
    // The groove as a template (pick 55): --groove-to <project> keeps it there, so Quantize can follow it.
    const tpl = readGroove({ name: String(a.flags["groove-name"] ?? basename(file).replace(/\.[^.]+$/, "")), ...(r.grooveTemplate ?? {}) });
    if (tpl) more.grooveTemplate = tpl;
    if (a.flags["groove-to"]) {
      if (!tpl) throw new Error("no groove heard in it (no drums found)");
      const o = await openKept(String(a.flags["groove-to"]));
      o.agent = agent; o.what = `groove ${tpl.name}`;
      const off = nameCommits(o, agent, o.what);
      try { o.model.saveGroove(tpl); } finally { off(); }
      await saveKept(o);
      more.grooveSaved = `${tpl.name} in ${o.name} (Quantize › Groove, or togeda transform … quantize --groove "${tpl.name}")`;
    }
    more.bass = r.bass;
    more.top = r.top;
    // --build <project>: a skeleton to start from (rec 4): the tempo and sections, and MIDI tracks of block chords, the
    // bassline, each section's drum groove (General MIDI: kick 36, snare 38, closed hat 42) and the top line.
    let built: string[] | undefined;
    if (a.flags.build) {
      const o = await openKept(String(a.flags.build));
      o.agent = agent; o.what = `skeleton from ${basename(file)}`;
      const off = nameCommits(o, agent, o.what);
      const m = o.model, who = { by: agent };
      try {
        if (out.bpm) m.setTempo(Math.round(out.bpm));
        // The key it heard as the project's scale (piano roll pick 26), so the roll and later agents stay in it.
        const first = (r.key as { key: string }[])[0]?.key, heard = first ? parseScale(first) : null;
        if (heard) m.setScale(heard);
        for (const x of r.sections as { label: string; fromBar: number }[]) m.addMarker(m.parseBarsText(String(x.fromBar)) ?? 0, x.label);
        const bars = Math.max(1, r.bars as number);
        const chordNotes = (r.chords as string[]).flatMap((c, i) => {
          if (c === "N") return [];
          const minor = c.endsWith("m"), root = PCS.indexOf(minor ? c.slice(0, -1) : c);
          const base = 57 + ((root - 9 + 12) % 12); // the triad from A2 up (MIDI 57-68)
          return [0, minor ? 3 : 4, 7].map((d) => ({ pitch: base + d, at: i * 4, length: 4, velocity: 80 }));
        });
        const made: string[] = [];
        const add = (name: string, notes: NoteIn[]) => {
          if (!notes.length) return;
          const t = midiTrack(m, name, who);
          midiClip(m, t, 0, bars, notes, { name, ...who });
          made.push(`${name} (${notes.length} notes)`);
        };
        add("Chords", chordNotes);
        add("Bass", (r.bass as NoteIn[]).map((n) => ({ ...n, velocity: 100 })));
        const drums: NoteIn[] = [];
        // Each section's groove with its accents; a bar heard as a fill, break or other pattern plays its own hits (rec 5).
        const vel = (d: string | undefined, top: number) => Math.round(top * Math.min(1.25, Number(d || 7) / 7));
        const odd = new Set(drumChanges.map((c) => c.bar));
        for (const x of r.sections as { fromBar: number; toBar: number }[]) {
          const g = grooveOf(x.fromBar, x.toBar);
          for (let b = x.fromBar; b <= x.toBar; b++) {
            const own = odd.has(b) ? (r.groove as G[]).find((y) => y.bar === b) : undefined;
            const row = own ? { kick: own.kick, snare: own.snare, hats: own.hats, kickAccents: own.kickVel, snareAccents: own.snareVel, hatsAccents: own.hatsVel } : g;
            for (let i = 0; i < 16; i++) {
              const at = (b - 1) * 4 + i / 4;
              if (row.kick[i] === "K") drums.push({ pitch: 36, at, length: 0.25, velocity: Math.min(127, vel(row.kickAccents?.[i], 100)) });
              if (row.snare[i] === "S") drums.push({ pitch: 38, at, length: 0.25, velocity: Math.min(127, vel(row.snareAccents?.[i], 95)) });
              if (row.hats[i] === "H") drums.push({ pitch: 42, at, length: 0.25, velocity: Math.min(127, vel(row.hatsAccents?.[i], 75)) });
            }
          }
        }
        add("Drums", drums);
        add("Melody", (r.top as NoteIn[]).map((n) => ({ ...n, velocity: 90 })));
        more.built = built = made;
      } finally { off(); }
      if (!dry) await saveKept(o); else kept.delete(o.file);
    }
    // --drums-to <project>: drums like the reference (Leo 2026-11-28, "do recs" 3): its main section's groove,
    // matched to the nearest real drummer loop (the generative side), placed with that drummer's feel; or its
    // own rows when no loops are fetched.
    if (a.flags["drums-to"]) {
      const main = [...groove].sort((x, y) => { const len = (g: { bars: string }) => { const [f, t] = g.bars.split("-").map(Number); return t - f; }; return len(y) - len(x); })[0];
      if (!main) throw new Error("no drum groove heard in it");
      const project = String(a.flags["drums-to"]), bars = a.flags.bars ? num(a.flags.bars, "bars") : 4;
      const near = nearestLoop([main.kick, main.snare, main.hats]);
      let args: string[];
      if (near && near.distance <= 12) {
        args = ["pattern", project, near.pattern.name, ...(near.pattern.source === "lean" ? [] : ["--loop"]), "--bars", String(bars)];
        if (a.flags.at) args.push("--at", String(a.flags.at));
      } else {
        // Its own rows, as a score file's drum parts (onto the kit's tracks, or a General MIDI Drums track), kept beside what's there.
        const k = (await openKept(project)).model, kit = kitOf(k), from = Number(String(a.flags.at ?? "1").split(".")[0]) || 1;
        const beats = (row: string) => [...row].flatMap((x, i) => (x === "." ? [] : [i / 4]));
        const part = (piece: string, gm: number, row: string) => ({ track: kit?.[piece]?.track ?? "Drums", bars: `${from}-${from + bars - 1}`, pattern: { at: beats(row), pitch: kit?.[piece]?.pitch ?? gm, length: 0.25, velocity: 100 } });
        const f = join(mkdtempSync(join(tmpdir(), "togeda-drums-")), "score.json");
        writeFileSync(f, JSON.stringify({ parts: { Kick: part("kick", 36, main.kick), Snare: part("snare", 38, main.snare), Hat: part("hat", 42, main.hats) } }));
        args = ["score", project, "--file", f, "--keep"];
      }
      const placed = await run([...args, "--agent", agent, ...(dry ? ["--dry-run"] : [])]);
      more.drums = { heard: main, matched: near && near.distance <= 12 ? { pattern: near.pattern.name, differentSteps: near.distance } : "its own rows (no close drummer loop)", placed };
    }
    await sectionsTo();
    if (asJson) return text(out);
    return [`${out.file}  ${out.seconds} s  ${tempoWords(out.bpm, out.stretches)}  key ${out.key.join(", ") || "?"}`,
      `sections: ${out.sections.join(" · ")}`, "chords (4 bars a row):", ...rows,
      ...groove.flatMap((g) => [`groove ${g.section} (bars ${g.bars}), accents 1-9 under each:`, `  kick  ${g.kick}`, `        ${g.kickAccents}`, `  snare ${g.snare}`, `        ${g.snareAccents}`, `  hats  ${g.hats}`, `        ${g.hatsAccents}`]),
      ...(drumChanges.length ? [`drum changes: ${drumChanges.map((c) => `bar ${c.bar} ${c.what}`).join(", ")}`] : []),
      ...(energyMap ? ["energy (loudness dB, bright % over 4 kHz, width %, low % under 150 Hz):", ...energyMap.sections.map((x) => `  ${x.section} bars ${x.bars}: ${x.db} dB, bright ${x.brightPercent}, width ${x.widthPercent}, low ${x.lowPercent}`),
        ...(energyMap.builds.length ? [`  builds: ${energyMap.builds.join(", ")}`] : []), ...(energyMap.drops.length ? [`  drops: ${energyMap.drops.join(", ")}`] : [])] : []),
      ...topMotifs.map((m) => `motif bars ${m.bars} comes back at ${m.comesBackAt.map((b, i) => `${b}${m.transposed[i] ? ` (${m.transposed[i] > 0 ? "+" : ""}${m.transposed[i]})` : ""}`).join(", ")}`),
      ...(r.swingPercent ? [`swing ${r.swingPercent}% (50 straight, 67 triplet)`] : []),
      `bass: ${(r.bass as { pitch: number }[]).length} notes, top line: ${(r.top as { pitch: number }[]).length} notes${built ? `\nbuilt: ${built.join(", ")}` : ""}`].join("\n");
  }
  if (cmd === "library") return library(parse(rest), asJson, agent);
  // togeda listen <project | file> [--every 4|8] (taste ear 2): the song as a listener hears it, then monotony and transitions.
  if (cmd === "listen") {
    const a = parse(rest);
    if (!a.pos[0]) throw new Error("listen <project | audio file> [--every 4|8] [--stock]");
    return listenText(a.pos[0], a.flags.every ? Math.max(1, num(a.flags.every, "every")) : 8, asJson, !!a.flags.stock);
  }
  if (cmd === "taste") return taste(parse(rest), asJson, agent);
  if (cmd === "patterns") {
    // The generative side (src/generative): togeda patterns [words] | sources | fill <source> | clean <source> | repeats
    const a = parse(rest), [op, id] = a.pos;
    const kb = (n: number) => (n > 1e6 ? `${(n / 1e6).toFixed(1)} MB` : n ? `${Math.round(n / 1e3)} KB` : "");
    if (op === "sources") return SOURCES.map((x) => `${x.id.padEnd(12)} ${x.here() ? "here" : x.fill ? "not fetched" : ""}${x.here() && x.size() ? ` (${kb(x.size())})` : ""}  ${x.name}, ${x.licence}: ${x.what}`).join("\n");
    if (op === "fill" || op === "fetch") {
      const want = op === "fetch" ? (a.flags.expanded ? "e-gmd" : "groove-midi") : id;
      const sres = want ? genSource(want) : undefined;
      if (!sres?.fill) throw new Error(`patterns fill <source>: ${SOURCES.filter((x) => x.fill).map((x) => x.id).join(", ")}`);
      return sres.fill();
    }
    if (op === "clean") {
      const sres = id ? genSource(id) : undefined;
      if (!sres?.clean) throw new Error(`patterns clean <source>: ${SOURCES.filter((x) => x.clean).map((x) => x.id).join(", ")}`);
      return sres.clean();
    }
    if (op === "repeats") return indexRepeats();
    const words = a.pos.filter((w) => w !== "search").map((w) => w.toLowerCase());
    // One take per group of takes that share a loop, unless --all.
    const list = allPatterns().filter((p) => a.flags.all || !p.group || p.group === p.name).filter((p) =>
      words.every((w) => `${p.name} ${p.style} ${p.tags.join(" ")}`.toLowerCase().includes(w)) && (!a.flags.kind || p.kind === a.flags.kind)
      && (a.flags.fill === undefined || !!p.fill) && (!a.flags.bpm || !p.file || Math.abs(p.bpm - num(a.flags.bpm, "bpm")) <= 8)
      && (!a.flags.source || p.source === a.flags.source));
    const max = a.flags.max ? num(a.flags.max, "max") : 60;
    if (asJson) return JSON.stringify(list.slice(0, max), null, 2);
    const missing = SOURCES.filter((x) => x.fill && !x.here()).map((x) => x.id);
    return [...list.slice(0, max).map((p) => `${p.name}  ${p.kind}${p.bpm ? `  ${p.bpm} BPM` : ""}  ${p.bars} bar${p.bars === 1 ? "" : "s"}  ${genSource(p.source)?.name ?? p.source}${p.drummer ? ` (${p.drummer})` : ""}${p.loop ? `  loop: ${p.loop.bars} bar${p.loop.bars > 1 ? "s" : ""} from bar ${p.loop.at}, ×${p.loop.repeats}` : ""}${p.sameAs ? `  (${p.sameAs} takes share it)` : ""}  ${p.tags.filter((t) => !t.startsWith("kit ")).join(", ")}`),
      `${list.length} found${missing.length ? ` (more after: togeda patterns fill ${missing.join(" / ")})` : ""}`].join("\n");
  }
  if (cmd === "similar") {
    // togeda similar <file> [--in dir]… [--by timbre|rhythm|harmony] [--max n]: the closest files in your library.
    const a = parse(rest);
    let ref = a.pos[0] ? home(a.pos[0]) : "";
    if (!ref || !existsSync(ref)) throw new Error("usage: togeda similar <audio file | project> [--in <folder>] [--by timbre|rhythm|harmony] [--max n]");
    // A project: its mix as it plays now (bounced dry, so no plug-in host is needed), against the library.
    if (ref.endsWith(".togeda") || (statSync(ref).isDirectory() && readdirSync(ref).some((n) => n.endsWith(".togeda")))) {
      const out = join(mkdtempSync(join(tmpdir(), "togeda-similar-")), "mix.wav");
      await run(["bounce", ref, out, "--dry", "--json"]);
      ref = out;
    }
    return similarText(ref, a, asJson);
  }
  if (cmd === "sounds") {
    // togeda sounds <words…> [--in <dir>] [--bpm n] [--key Am] [--min s] [--max s] [--limit n] [--tempo] [--import <project> [--track t] [--at bar] [--pick n]]
    const a = parse(rest);
    const list = findSounds(a.pos, {
      in: a.flags.in ? String(a.flags.in) : undefined, limit: a.flags.limit ? num(a.flags.limit, "limit") : 30,
      min: a.flags.min !== undefined ? num(a.flags.min, "min") : undefined, max: a.flags.max !== undefined ? num(a.flags.max, "max") : undefined,
      bpm: a.flags.bpm ? num(a.flags.bpm, "bpm") : undefined, key: a.flags.key ? String(a.flags.key) : undefined,
    });
    // --like <file>: the sounds found, closest to it first (the find-similar fingerprint).
    if (typeof a.flags.like === "string") {
      const ref = home(a.flags.like);
      const feats = await featuresFor([ref, ...list.map((x) => x.path)], renderBin());
      const rf = feats.get(ref);
      if (!rf) throw new Error(`--like: can't read ${a.flags.like}`);
      feats.delete(ref);
      const order = new Map(rank(rf, feats, (String(a.flags.by ?? "all")) as By).map((r, i) => [r.file, i]));
      list.sort((x, y) => (order.get(x.path) ?? 1e9) - (order.get(y.path) ?? 1e9));
    }
    // --tempo: the tempo as heard (soundTempo), where the name says none or another.
    if (a.flags.tempo) for (const x of list) x.bpm = soundTempo(x);
    if (a.flags.import) {
      const pick = a.flags.pick ? String(a.flags.pick).split(",").map((x) => num(x, "pick") - 1) : [0];
      const files = pick.map((i) => list[i]?.path).filter(Boolean) as string[];
      if (!files.length) throw new Error("no sound to import: nothing matched");
      const done = await run(["import", String(a.flags.import), ...files, ...(a.flags.track ? ["--track", String(a.flags.track)] : []), ...(a.flags.at ? ["--at", String(a.flags.at)] : []), "--agent", agent, ...(dry ? ["--dry-run"] : [])]);
      if (dry || a.flags["no-warp"]) return done;
      // Loops follow the project's tempo (Leo 2026-11-28, rec 5): Warp on at the loop's own tempo (its name, else measured).
      const proj = (await openKept(String(a.flags.import))).model.bpm();
      const ids = [...done.matchAll(/#([\w-]+)/g)].map((x) => x[1]);
      const lines = [done];
      // ...and the project's key (Leo 2026-11-28, rec 10): a loop with a key (its name, else heard) moves by the
      // fewest semitones to the project's key (Project Settings' scale; a minor loop into a major key goes to its
      // relative minor), as Warp's transpose. --no-key leaves the pitch alone.
      const projScale = (await openKept(String(a.flags.import))).model.scale();
      ids.forEach((id, i) => {
        const x = list[pick[i]];
        // The tempo and key as heard, not as named (Leo 2026-11-29: Loopcloud's exports say other tempos and keys than they
        // play, 138 BPM in G): soundTempo and soundKey, the name only where the audio doesn't say.
        const bpm = x ? soundTempo(x) : null;
        let shift = 0;
        if (projScale && x && !a.flags["no-key"] && (x.seconds ?? 0) >= 1) {
          const key = soundKey(x);
          const ls = key ? parseScale(key) : null;
          if (ls) shift = keyShift(ls, projScale);
        }
        if (x && bpm !== null && x.bpm !== null && Math.abs(bpm - x.bpm) >= 0.5) lines.push(`  ${x.name}: its name says ${x.bpm} BPM, it plays ${bpm}`);
        if (x && x.key && soundKey(x) !== x.key) lines.push(`  ${x.name}: its name says ${x.key}, it sounds in ${soundKey(x)}`);
        const tempoOff = bpm !== null && Math.abs(bpm - proj) >= 0.5 && (x?.seconds ?? 0) >= 1;
        if (!tempoOff && !shift) return;
        lines.push(run(["warp", String(a.flags.import), `#${id}`, "on", "--bpm", String(bpm ?? proj), ...(shift ? ["--transpose", String(shift)] : []), "--agent", agent]) as unknown as string);
      });
      const out = (await Promise.all(lines)).join("\n");
      return asJson ? text(out) : out;
    }
    if (asJson) return text(list);
    return list.map((x, i) => `${i + 1} ${x.name}  ${x.seconds ?? "?"} s${x.bpm ? `  ${x.bpm} BPM` : ""}${x.key ? `  ${x.key}` : ""}  ${x.path}`).join("\n") || `no sounds with ${a.pos.join(" ")} in ${soundRoots(a.flags.in ? String(a.flags.in) : undefined).join(", ")}`;
  }
  if (cmd === "plugins") {
    const q = rest.filter((x) => !x.startsWith("--")).join(" ").toLowerCase();
    const list = installedPlugins().filter((p) => !q || `${p.vendor} ${p.name} ${p.format} ${p.category ?? ""}`.toLowerCase().includes(q));
    return list.map((p) => `${p.name}  ${p.vendor}  ${p.format}${p.category ? `  ${p.category}` : ""}  ${p.id}`).join("\n") || "none";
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
    // --from <project>: a template (idea 5): its tracks, returns, groups, faders, pans, plug-ins with their
    // settings, routing, Main's plug-ins and level, tempo and signature; no clips, audio or automation.
    // --sections brings its sections too.
    if (a.flags.from) {
      const src = await open(String(a.flags.from));
      const sm = src.model, m = o.model;
      m.setTempo(sm.bpm());
      const [n, d] = sm.sig();
      if (n !== 4 || d !== 4) m.setSig(n, d);
      // The empty "Audio 1" goes first, so the template's own "Audio 1" keeps its name.
      if (sm.tracks().length) for (const t of m.tracks()) m.deleteTrack(t.id);
      // Returns (also ones no send uses yet), with their level and plug-ins, before the tracks: their sends find them by name.
      const copyFx = (from: Track, to: string) => {
        for (const f of from.fx) {
          m.addFx(to, { key: f.key, plugin: f.plugin, name: f.name, vendor: f.vendor, format: f.format });
          for (const [pid, v] of Object.entries(f.params)) m.setFxParam(to, f.key, pid, v);
          if (f.bypass) m.setFxBypass(to, f.key, true);
          const st = f.state ?? (f.stateHash ? src.parts.plugins.get(f.stateHash) : undefined);
          if (st) m.setFxState(to, f.key, f.plugin, st, (f.info ?? []).map((x) => ({ ...x, v: f.params[x.id] ?? 0 })));
        }
      };
      for (const r of sm.returns()) {
        const id = m.addReturn(r.name);
        if (!id) continue;
        m.setTrack(id, { volumeDb: r.volumeDb, pan: r.pan, mute: r.mute, color: r.color });
        copyFx(r, id);
      }
      if (sm.tracks().length) m.copyTracksFrom(sm, { ids: sm.tracks().map((t) => t.id), range: [0, 0], groups: true });
      // No audio in a template: the copy's file list goes too.
      const files = m.files().filter((f) => !f.deleted).map((f) => f.hash);
      if (files.length) m.deleteFiles(files);
      const sMain = sm.masterTrack(), dMain = m.masterTrack();
      if (sMain && dMain) {
        m.setMasterVolume(sMain.volumeDb);
        copyFx(sMain, dMain.id);
      }
      if (a.flags.sections) for (const k of sm.markers()) m.addMarker(k.tick, k.name);
      o.parts.plugins = new Map(src.parts.plugins); // plug-in settings stored by hash travel with the file
      doc.commit();
    }
    // Made by an agent (Leo 2026-11-28, "not useful info on new tracks"): until a person edits it, the agents'
    // runs on it are one edit in Comments ("Claude made Windhover test"), not a card per step (agentEdits.ts).
    o.model.meta.set("madeBy", agent);
    doc.commit({ message: `${agent}: new ${name}` });
    await saveKept(o);
    return info(o);
  }
  if (cmd === "batch") {
    // Many commands, one open and one save: lines of "<command> <args…>" without the project, from a file or stdin ("-").
    const a = parse(rest);
    const path = a.pos.shift();
    const from = a.pos.shift() ?? "-";
    if (!path) throw new Error("usage: togeda batch <project> [<file> | -]");
    const body = from === "-" ? (stdin ? stdin() : readFileSync(0, "utf8")) : readFileSync(resolve(from), "utf8");
    const lines = body.split("\n").map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
    return locked(songFileOf(path), async () => {
    const o = await openKept(path);
    o.agent = agent;
    o.what = lines.length === 1 ? lines[0] : `batch of ${lines.length}`;
    // One name for the whole batch: Revert takes it back as one.
    const said = lines.map((l) => { const [c, ...r] = l.split(/\s+/); return whatOf(c, r); });
    const off = nameCommits(o, agent, said.length === 1 ? said[0] : `batch of ${said.length}: ${said.slice(0, 3).join("; ")}${said.length > 3 ? "; …" : ""}`);
    const before = o.doc.oplogVersion();
    setIcon(o, agent, icon);
    const look = dry || asJson ? data(o) : null;
    const results: string[] = [];
    try {
      for (const [i, line] of lines.entries()) {
        const [c, ...args] = words(line);
        const op2 = OPS[c];
        if (!op2 || c === "batch") throw new Error(`line ${i + 1}: no command "${c}" (nothing saved)`);
        try { results.push(plain(await op2.run(o, parse(args)))); } catch (e) { throw new Error(`line ${i + 1} (${line}): ${e instanceof Error ? e.message : e} (nothing saved)`); }
      }
    } catch (e) {
      kept.delete(o.file); // its edits so far stay unsaved: the next command opens the file again
      throw e;
    } finally { off(); }
    const chg = look ? changes(look, data(o)) : null;
    if (dry) { kept.delete(o.file); return text(results, chg); } // the edits stay unsaved: the next command opens the file again
    if (o.doc.oplogVersion().compare(before) !== 0) await saveKept(o);
    return asJson ? text(results, chg) : results.join("\n");
    });
  }
  const op = OPS[cmd];
  if (!op) throw new Error(`no command "${cmd}": togeda help`);
  const a = parse(rest);
  const path = a.pos.shift();
  if (!path) throw new Error(`usage: togeda ${op.usage}`);
  const runOp = async () => {
  const o = await openKept(path);
  o.agent = agent;
  o.what = whatOf(cmd, rest.filter((x) => x !== path));
  const off = op.write ? nameCommits(o, agent, o.what) : () => {};
  const before = o.doc.oplogVersion();
  const look = op.write && (dry || asJson) ? data(o) : null;
  let r: unknown;
  o.readOnly = false; o.commentsChanged = false; // a kept project (serve) carries them from the last run
  try {
    if (op.write) setIcon(o, agent, icon);
    r = await op.run(o, a);
  } catch (e) { if (op.write) kept.delete(o.file); throw e; } finally { off(); }
  const chg = look && !o.readOnly ? changes(look, data(o)) : null;
  if (op.write && !o.readOnly) {
    if (dry) { kept.delete(o.file); return text(r, chg); }
    if (o.doc.oplogVersion().compare(before) === 0 && !o.commentsChanged) throw new Error("nothing changed (a protected track, or the same value)");
    await saveKept(o);
  }
  return text(asJson && cmd === "info" ? data(o) : r, chg); // info's JSON is the project's data, as json gives it
  };
  return op.write ? locked(songFileOf(path), runOp) : runOp();
}


/**
 * togeda watch (idea 8): what changes in a project as it happens, as lines (or
 * JSON lines): the window's edits ("you", written to the file a few seconds
 * after they settle) and agents' named runs. --once waits for the next change
 * and exits, as `labit wait` does for pins; --timeout <s> gives up.
 */
async function watch(path: string, o: { json: boolean; once: boolean; timeout: number }) {
  const file = songFileOf(path);
  let prev = await open(file), seen = stamp(file);
  const known = new Set([...prev.doc.getAllChanges()].flatMap(([peer, list]) => list.map((c) => `${peer}:${c.counter}`)));
  const end = o.timeout > 0 ? Date.now() + o.timeout * 1000 : Infinity;
  if (!o.json && !o.once) process.stdout.write(`watching ${file}\n`);
  for (;;) {
    await new Promise((r) => setTimeout(r, 300));
    if (Date.now() > end) { process.stdout.write(o.json ? JSON.stringify({ ok: true, timeout: true }) + "\n" : "no change\n"); return; }
    const now = stamp(file);
    if (now.mtime === seen.mtime && now.size === seen.size) continue;
    seen = now;
    let next: Open;
    try { next = await open(file); } catch { continue; } // mid-write: the next look
    const fresh = [...next.doc.getAllChanges()].flatMap(([peer, list]) => list.filter((c) => !known.has(`${peer}:${c.counter}`)));
    for (const [peer, list] of next.doc.getAllChanges()) for (const c of list) known.add(`${peer}:${c.counter}`);
    const by = [...new Set(fresh.map((c) => c.message?.split(":")[0] ?? "you"))];
    const chg = changes(data(prev), data(next));
    prev = next;
    if (!chg.length) continue;
    const at = new Date().toISOString().slice(11, 19);
    if (o.json) process.stdout.write(JSON.stringify({ at, by, runs: [...new Set(fresh.map((c) => c.message).filter(Boolean))], changes: chg.map(changeLine) }) + "\n");
    else process.stdout.write(`${at}  ${by.join(", ")}\n${chg.map((c) => `  ${changeLine(c)}`).join("\n")}\n`);
    if (o.once) return;
  }
}

/** A full garbage collection (V8's gc, reached without starting Node with --expose-gc). */
const collect = (() => {
  let gc: (() => void) | null = null;
  return () => {
    try {
      if (!gc) { setFlagsFromString("--expose-gc"); gc = runInNewContext("gc") as () => void; }
      gc();
    } catch { /* not available: left to V8 */ }
  };
})();

/** togeda serve: projects kept open; each request a command line as a JSON array, the answer its output (400: the error). */
async function serve(port: number, opts: { idleMin?: number; auto?: boolean } = {}) {
  serving = true;
  const bundle = fileURLToPath(import.meta.url);
  const { note: mine, starting } = servePaths(bundle);
  // The warm plug-in host ends with the server, never left behind; so does this serve's note for launchers.
  const stop = () => {
    try { if (JSON.parse(readFileSync(mine, "utf8")).pid === process.pid) rmSync(mine, { force: true }); } catch { /* gone */ }
    if (stopping) return;
    stopping = true;
    try { server.close(); } catch { /* not listening yet */ } // no new connections; requests on open ones get 503
    // Every host is asked to go, waited for up to 3 s, then killed: a plug-in that blocks a host's own shutdown
    // never leaves it running after the serve.
    const h = warmHost; warmHost = null; void h?.close(true);
    for (const x of liveHosts) { try { x.kill(); } catch { /* gone */ } }
    const t0 = Date.now();
    const done = setInterval(() => {
      if (liveHosts.size && Date.now() - t0 < 3000) return;
      clearInterval(done);
      for (const x of liveHosts) { try { x.kill("SIGKILL"); } catch { /* gone */ } }
      for (const d of liveScratch) { try { rmSync(d, { recursive: true, force: true }); } catch { /* gone */ } }
      process.exit(process.exitCode ?? 0);
    }, 50);
  };
  let stopping = false;
  process.on("SIGTERM", stop);
  process.on("SIGINT", stop);
  // A crash takes the same way out, so its plug-in hosts get the bounded wait and SIGKILL too.
  const crashed = (e: unknown) => { console.error(e); process.exitCode = 1; stop(); };
  process.on("uncaughtException", crashed);
  process.on("unhandledRejection", crashed);
  const { createServer } = await import("node:http");
  let queue: Promise<unknown> = Promise.resolve(); // one command at a time, as from a shell
  let busy = 0, last = Date.now(), lastCommand = Date.now(), warming = false, dirty = false, noted = false;
  // Every second: the warm host gives the Omnisphere turn back when another togeda wants it, or after 5 idle
  // minutes (the sound map waits for it); idle projects seen for the first time warm up; an idle serve that was
  // started by itself ends after its idle minutes, or once its bundle was rebuilt (launchers no longer use it).
  const idleMs = (opts.idleMin ?? 0) * 60_000;
  let bundleTime = statSync(bundle).mtimeMs;
  setInterval(() => {
    const idle = !busy && !warming;
    if (idle && warmHost?.turned() && (othersWant().length || Date.now() - last > 5 * 60_000)) {
      const h = warmHost; warmHost = null; keptChains.clear(); void h.close();
    }
    if (idle && warmSoon.size && Date.now() - last > 300 && !process.env.TOGEDA_NO_WARM) {
      const [file] = warmSoon; warmSoon.delete(file);
      const k = kept.get(file), key = k ? warmKey(k.o) : "";
      if (k && key && warmed.get(file) !== key && hostBin()) {
        warmed.set(file, key); warming = true;
        warmUp(k.o).then((w) => process.stdout.write(`${k.o.name}: ${w}\n`), (e) => process.stderr.write(`${k.o.name}: warm-up failed: ${e?.message ?? e}\n`)).finally(() => { warming = false; dirty = true; last = Date.now(); });
      }
    }
    // A print's audio (a few hundred MB a long track) is garbage once it's done, but an idle process never collects
    // it: 2 s after the last command or warm-up, a full collection gives it back (8 tracks of 4 minutes held 2.8 GB).
    if (idle && dirty && Date.now() - last > 2000) { dirty = false; collect(); }
    // A started-by-itself serve ends once no launcher can reach it, whatever a warm-up is doing (a warm-up is only a
    // head start, and a stuck one kept 8 serves alive for hours on Leo's Mac): its bundle was rebuilt, another serve's
    // note took its place, or no command came for its idle minutes. Only a command still running holds it.
    if (opts.auto && noted && !busy) {
      let rebuilt = false, replaced = false;
      try { rebuilt = statSync(bundle).mtimeMs !== bundleTime; } catch { rebuilt = true; }
      try { replaced = JSON.parse(readFileSync(mine, "utf8")).pid !== process.pid; } catch { replaced = true; }
      if (rebuilt || replaced || (idleMs > 0 && Date.now() - lastCommand > idleMs)) stop();
    }
    if (!opts.auto) { try { bundleTime = statSync(bundle).mtimeMs; } catch { /* rebuilding */ } }
  }, 1000).unref();
  const server = createServer((req, res) => {
    if (stopping) { res.writeHead(503, { "content-type": "text/plain; charset=utf-8" }).end("togeda serve is stopping\n"); return; }
    let body = "", queued = false;
    busy++; last = lastCommand = Date.now();
    req.on("data", (d) => { body += d; });
    // A launcher gone before its whole request arrived queues nothing: its count goes back here, once.
    // One that keeps a request open without finishing it is cut off after 10 s, so it can't hold the serve up.
    const slow = setTimeout(() => req.destroy(), 10_000);
    req.once("close", () => { clearTimeout(slow); if (!queued && !req.complete) { queued = true; busy--; last = Date.now(); } });
    req.on("end", () => {
      clearTimeout(slow);
      if (queued) return;
      queued = true;
      queue = queue.then(async () => {
        try { return await answer(); } finally {
          busy--; last = lastCommand = Date.now(); dirty = true;
          // An edit through serve (fx add) may change what plays: those projects are looked at for a warm-up again.
          for (const f of kept.keys()) warmSoon.add(f);
        }
      });
    });
    const answer = async () => {
        try {
          const j = JSON.parse(body || "[]");
          const args: string[] = Array.isArray(j) ? j.map(String) : (j.args ?? []).map(String);
          // From the launcher (client.mjs): its folder, so relative paths mean what they did there, and its agent's name.
          const was = { cwd: process.cwd(), agent: process.env.TOGEDA_AGENT, icon: process.env.TOGEDA_AGENT_ICON, thread: process.env.TOGEDA_THREAD };
          if (!Array.isArray(j) && typeof j.cwd === "string") process.chdir(j.cwd);
          const env = (!Array.isArray(j) && j.env) || {};
          const put = (k: string, v: string | undefined) => { if (v === undefined) delete process.env[k]; else process.env[k] = v; };
          put("TOGEDA_AGENT", typeof env.TOGEDA_AGENT === "string" ? env.TOGEDA_AGENT : undefined);
          put("TOGEDA_AGENT_ICON", typeof env.TOGEDA_AGENT_ICON === "string" ? env.TOGEDA_AGENT_ICON : undefined);
          put("TOGEDA_THREAD", typeof env.TOGEDA_THREAD === "string" ? env.TOGEDA_THREAD : undefined);
          try {
            const out = await run(args, () => String(Array.isArray(j) ? "" : j.stdin ?? ""));
            res.writeHead(200, { "content-type": "text/plain; charset=utf-8" }).end(out + "\n");
          } finally {
            process.chdir(was.cwd); put("TOGEDA_AGENT", was.agent); put("TOGEDA_AGENT_ICON", was.icon); put("TOGEDA_THREAD", was.thread);
          }
        } catch (e) {
          res.writeHead(400, { "content-type": "text/plain; charset=utf-8" }).end(`${e instanceof Error ? e.message : e}\n`);
        }
    };
  });
  // 47870 unless taken (a serve of another checkout): then any free port; serve.json says which.
  const listen = (p: number) => new Promise<void>((ok, no) => { server.once("error", no); server.listen(p, "127.0.0.1", () => { server.off("error", no); ok(); }); });
  try { await listen(port); } catch (e) { if (!opts.auto || (e as { code?: string }).code !== "EADDRINUSE") throw e; await listen(0); }
  const at = (server.address() as { port: number }).port;
  mkdirSync(KEEP, { recursive: true });
  // The bundle it runs (path and time) and the settings it runs with: launchers on the same bundle and settings hand
  // their commands over (client.mjs).
  const me = JSON.stringify({ port: at, pid: process.pid, bundle, mtime: statSync(bundle).mtimeMs, env: serveEnvKey(givenEnv), auto: !!opts.auto });
  writeFileSync(join(KEEP, "serve.json"), me);
  // One per bundle as well, so a serve from another checkout or the npm package doesn't take this one's launchers.
  writeFileSync(mine, me);
  noted = true;
  rmSync(starting, { force: true });
  process.stdout.write(`togeda serve on http://127.0.0.1:${at}  (curl -s 127.0.0.1:${at} -d '["info","<project>"]')\n`);
  await new Promise(() => {});
}

/**
 * The Togeda window's live events (Leo 2026-11-29, "do recs and 5"): the person's edits (with Undo's name), comments,
 * play, stop and the bar playing, selection; one line each as they happen (the folder's .togeda-events.jsonl).
 */
async function watchWindow(path: string, opts: { once: boolean; timeout: number; json: boolean }) {
  const dir = dirname(songFileOf(path)), file = join(dir, ".togeda-events.jsonl");
  if (!windowHas(dir)) process.stderr.write("the project isn't open in the Togeda app here yet: events start when it is\n");
  let pos = existsSync(file) ? statSync(file).size : 0;
  const until = opts.timeout ? Date.now() + opts.timeout * 1000 : Infinity;
  const line = (e: Record<string, any>) => {
    if (opts.json) return JSON.stringify(e);
    const t = new Date(e.at ?? Date.now()).toTimeString().slice(0, 8);
    const what = e.t === "edit" ? `edit: ${e.what}` : e.t === "select" ? `selected: ${[e.tracks?.length ? e.tracks.join(", ") : "", e.range ? `${e.range.from}-${e.range.to}` : "", e.clips ? `${e.clips} clips` : "", e.notes ? `${e.notes} notes` : ""].filter(Boolean).join(" · ") || "nothing"}`
      : e.t === "play" ? `play from bar ${e.bar}` : e.t === "stop" ? `stop at bar ${e.bar}` : e.t === "position" ? `playing bar ${e.bar}` : e.t === "comment" ? "comments changed (togeda comments)" : JSON.stringify(e);
    return `${t}  ${what}`;
  };
  while (Date.now() < until) {
    try {
      const size = statSync(file).size;
      if (size < pos) pos = 0; // trimmed: from its start
      if (size > pos) {
        const fd = openSync(file, "r"), buf = Buffer.alloc(size - pos);
        readSync(fd, buf, 0, buf.length, pos); closeSync(fd);
        const text = buf.toString("utf8"), end = text.lastIndexOf("\n");
        if (end >= 0) {
          pos += Buffer.byteLength(text.slice(0, end + 1));
          for (const l of text.slice(0, end).split("\n")) {
            if (!l.trim()) continue;
            try { process.stdout.write(line(JSON.parse(l)) + "\n"); } catch { continue; }
            if (opts.once) return;
          }
        }
      }
    } catch { /* no events yet */ }
    await new Promise((r) => setTimeout(r, 100));
  }
}

export async function main(argv: string[]) {
  if (argv[0] === "watch") {
    const a = parse(argv.slice(1));
    if (!a.pos[0]) throw new Error("usage: togeda watch <project> [--once] [--timeout s] [--json] [--window]");
    if (a.flags.window) return watchWindow(a.pos[0], { once: !!a.flags.once, timeout: a.flags.timeout ? Number(a.flags.timeout) : 0, json: !!a.flags.json });
    return watch(a.pos[0], { json: !!a.flags.json, once: !!a.flags.once, timeout: a.flags.timeout ? Number(a.flags.timeout) : 0 });
  }
  if (argv[0] === "tui") {
    // The project in the terminal (tui.ts), over the same kept projects as serve.
    if (!argv[1]) throw new Error("usage: togeda tui <project>");
    serving = true;
    return tui(argv[1], { open: (p) => openKept(p), run: (a) => run(a), comments: (o) => listComments(o as never, true) as never });
  }
  if (argv[0] === "serve") {
    const a = parse(argv.slice(1));
    return serve(a.flags.port !== undefined ? Number(a.flags.port) : 47870, { idleMin: a.flags.idle !== undefined ? Number(a.flags.idle) : 0, auto: !!a.flags.auto });
  }
  try {
    process.stdout.write((await run(argv)) + "\n");
  } catch (e) {
    if (!argv.includes("--json")) throw e;
    process.stdout.write(JSON.stringify({ ok: false, command: argv[0], error: e instanceof Error ? e.message : String(e) }) + "\n");
    process.exitCode = 1;
  }
}

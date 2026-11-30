// Alternatives for agents (Leo 2026-11-30, "need better version control to
// avoid this spam", recs 3 and 5): a variant of a project lives inside its
// folder, never as a copied folder beside it. The layout is the app's
// (bridge/src/core/SongFolders.h):
//
//   <Project>/<Project>.togeda
//   <Project>/Alternatives/<Name>/<Name>.togeda      its own history, versions, comments
//   <Project>/Alternatives/<Name>/.togeda-alt.json   {project, altOf, name}: which project it is
//   <Project>/Alternatives/<Name>/Backups/
//
// and it shares the project's Audio Files, Bounced Files and Picture. The
// window lists an alternative an agent made here once it opens the project.

import { createHash, randomUUID } from "node:crypto";
import { createReadStream, existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, renameSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join } from "node:path";
import { LoroDoc } from "loro-crdt";
import { readSongFile, songFileBlob } from "../../src/arrange/songFile";
import { lookAlikes, suffixName } from "../../src/arrange/lookAlikes";

export type AltNote = { project: string; altOf: string; name: string };

/** A file or folder name, as the app makes them (SongFolders safeName): no / \ : or control characters, trimmed, 100 bytes at most. */
export function safeName(name: string, fallback: string): string {
  let s = name.replace(/[/\\:\u0000-\u001f\u007f]/g, " ").replace(/^[\s.]+|[\s.]+$/g, "");
  while (Buffer.byteLength(s) > 100) s = [...s].slice(0, -1).join("");
  s = s.replace(/[\s.]+$/, "");
  return s || fallback;
}

const noteOf = (dir: string): AltNote | null => {
  try {
    const f = join(dir, ".togeda-alt.json");
    if (lstatSync(f).isSymbolicLink() || statSync(f).size > 4096) return null;
    const v = JSON.parse(readFileSync(f, "utf8")) as Partial<AltNote>;
    return typeof v.project === "string" && typeof v.altOf === "string" && typeof v.name === "string" ? (v as AltNote) : null;
  } catch { return null; }
};
const writeNote = (dir: string, n: AltNote) => writeFileSync(join(dir, ".togeda-alt.json"), JSON.stringify(n, null, 2));

/** The project folder an alternative's folder is in, else the folder itself. */
export function mainDirOf(dir: string): string {
  return basename(dirname(dir)) === "Alternatives" ? dirname(dirname(dir)) : dir;
}

/** A project's alternatives: name, folder, file and ids, oldest first. */
export function alternativesIn(mainDir: string): { name: string; dir: string; file: string; note: AltNote | null }[] {
  const root = join(mainDir, "Alternatives");
  if (!existsSync(root)) return [];
  return readdirSync(root, { withFileTypes: true }).filter((e) => e.isDirectory() && !e.name.startsWith("."))
    .map((e) => {
      const dir = join(root, e.name), note = noteOf(dir);
      const files = readdirSync(dir).filter((n) => n.endsWith(".togeda") && !n.startsWith("."));
      const file = join(dir, files.find((n) => n === `${e.name}.togeda`) ?? files[0] ?? `${e.name}.togeda`);
      return { name: note?.name ?? e.name, dir, file, note, at: existsSync(file) ? statSync(file).birthtimeMs : 0 };
    })
    .filter((a) => existsSync(a.file))
    .sort((a, b) => a.at - b.at);
}

/** --alt <name>: that alternative's .togeda, by its name or folder name (any case). */
export function altFile(mainFile: string, name: string): string {
  const main = mainDirOf(dirname(mainFile)), want = name.trim().toLowerCase();
  if (want === "main") return mainFileIn(main);
  const all = alternativesIn(main);
  const hit = all.find((a) => a.name.toLowerCase() === want) ?? all.find((a) => basename(a.dir).toLowerCase() === want);
  if (!hit) throw new Error(`no alternative "${name}" in ${basename(main)}${all.length ? ` (it has: ${all.map((a) => a.name).join(", ")})` : " (it has none: togeda alt <project> new \"<name>\" makes one)"}`);
  return hit.file;
}
function mainFileIn(dir: string): string {
  const f = readdirSync(dir).filter((n) => n.endsWith(".togeda") && !n.startsWith("."));
  const own = f.find((n) => n === `${basename(dir)}.togeda`) ?? f[0];
  if (!own) throw new Error(`no project in ${dir}`);
  return join(dir, own);
}

/** A name no alternative of the project has ("Claude cut 2"), "Main" never. */
function freeName(mainDir: string, want: string): string {
  const taken = new Set(alternativesIn(mainDir).flatMap((a) => [a.name.toLowerCase(), basename(a.dir).toLowerCase()]));
  taken.add("main");
  const base = safeName(want, "Alternative");
  let name = base;
  for (let n = 2; taken.has(name.toLowerCase()) || existsSync(join(mainDir, "Alternatives", name)); n++) name = `${base} ${n}`;
  return name;
}

const projectIdOf = async (file: string) => (await readSongFile(new Uint8Array(readFileSync(file)))).project;

/**
 * togeda alt <project> new "<name>": the project as it is now (the Main, or the alternative given with --alt) as a new
 * alternative with its history and comments; its versions start empty. Returns its name.
 */
export async function newAlternative(fromFile: string, want: string): Promise<{ name: string; file: string }> {
  const fromDir = dirname(fromFile), main = mainDirOf(fromDir);
  const mainId = noteOf(fromDir)?.altOf ?? await projectIdOf(mainFileIn(main));
  if (!mainId) throw new Error(`${basename(main)} has no project id (an old .togeda): open it in Togeda once, then try again`);
  const parts = await readSongFile(new Uint8Array(readFileSync(fromFile)));
  const name = freeName(main, want);
  const dir = join(main, "Alternatives", name);
  mkdirSync(join(dir, "Backups"), { recursive: true });
  const id = randomUUID();
  const doc = new LoroDoc();
  doc.import(parts.song);
  const file = join(dir, `${name}.togeda`);
  const blob = songFileBlob({ project: id, name, song: doc.export({ mode: "snapshot" }), comments: parts.comments, plugins: parts.plugins });
  writeFileSync(`${file}.part`, new Uint8Array(await blob.arrayBuffer()));
  renameSync(`${file}.part`, file);
  writeNote(dir, { project: id, altOf: mainId, name });
  return { name, file };
}

/** togeda alt <project> rename "<old>" "<new>": its folder and file take the new name. */
export function renameAlternative(mainFile: string, from: string, to: string, open: (dir: string) => boolean): string {
  const file = altFile(mainFile, from), dir = dirname(file), main = mainDirOf(dir);
  if (open(dir)) throw new Error("Togeda has that alternative open: rename it there (its name in the toolbar › Rename Alternative…)");
  const note = noteOf(dir);
  const name = freeName(main, to);
  const nd = join(main, "Alternatives", name);
  renameSync(file, join(dir, `${name}.togeda`));
  renameSync(dir, nd);
  if (note) writeNote(nd, { ...note, name });
  return name;
}

export async function hashFile(path: string): Promise<string> {
  const h = createHash("sha256");
  for await (const chunk of createReadStream(path)) h.update(chunk as Buffer);
  return h.digest("hex");
}

/** A path no file has: "<name> 2.wav" when "<name>.wav" is there. */
function freePath(dir: string, name: string): string {
  const dot = name.lastIndexOf("."), stem = dot > 0 ? name.slice(0, dot) : name, ext = dot > 0 ? name.slice(dot) : "";
  let p = join(dir, name);
  for (let n = 2; existsSync(p); n++) p = join(dir, `${stem} ${n}${ext}`);
  return p;
}

/** Into the Trash (the Mac's, else a .Trash beside the projects), never deleted. */
function toTrash(path: string): string {
  const bin = process.platform === "darwin" ? join(homedir(), ".Trash") : join(dirname(path), ".Trash");
  mkdirSync(bin, { recursive: true });
  const to = freePath(bin, basename(path));
  renameSync(path, to);
  return to;
}

export type FoldStep = { from: string; name: string; project: string | null; audio: { moved: number; same: number }; bounced: number; picture: number; alts: number; trash: string;
  /** It had the id of the main or of another project folded here (a folder copied by hand): it gets a new one. */
  newId?: boolean;
  /** The window has it open (a dry run only says so; folding refuses). */
  open?: boolean };

/**
 * togeda fold <main> <other>… [--dry] (rec 5): each other project becomes an alternative of the main, as the app's
 * Combine into One Project does (SongFolders::fold): its song file and Backups into Alternatives/<name>/, its sounds
 * into the main's Audio Files (the same sound once), Bounced Files into Bounced Files/<name>/, Picture into Picture,
 * its own alternatives along; what's left of its folder goes to the Trash. `dry` reads and says, moves nothing.
 */
export async function fold(mainPath: string, others: string[], o: { dry: boolean; names?: Record<string, string>; open: (dir: string) => boolean }): Promise<FoldStep[]> {
  const mainFile = mainFileIn(mainDirOf(existsSync(mainPath) && statSync(mainPath).isDirectory() ? mainPath : dirname(mainPath)));
  const main = dirname(mainFile);
  const mainParts = await readSongFile(new Uint8Array(readFileSync(mainFile)));
  if (!mainParts.project) throw new Error(`${basename(main)} has no project id (an old .togeda): open it in Togeda once, then try again`);
  const mainOpen = o.open(main);
  if (mainOpen && !o.dry) throw new Error(`Togeda has ${basename(main)} open: close it there (or open another project), then fold`);
  const dirs = others.map((p) => { const d = existsSync(p) && statSync(p).isDirectory() ? p : dirname(p); return mainDirOf(d) === d ? d : ""; });
  for (const [i, d] of dirs.entries()) {
    if (!d) throw new Error(`${others[i]} is an alternative already: fold takes projects with folders of their own`);
    if (d === main) throw new Error(`${others[i]} is the main project itself`);
    if (!o.dry && o.open(d)) throw new Error(`Togeda has ${basename(d)} open: open another project there, then fold`);
  }
  // Names from the folders, as the person sees them in the Finder (a copied folder's file often still carries its
  // original's name inside): what follows the main's ("labit kinetic v4 plain" → "v4 plain"), else the whole name.
  const mainName = basename(main);
  const fam = lookAlikes([{ id: main, name: mainName, at: 0 }, ...dirs.map((d, i) => ({ id: d, name: basename(d), at: i + 1 }))]).find((f) => f.main.id === main || f.others.some((x) => x.id === main));
  // Ids taken: the main's, its alternatives', and each folded one's as it is planned.
  const ids = new Set<string>([mainParts.project]);
  for (const a of alternativesIn(main)) { const had = a.note?.project ?? (await projectIdOf(a.file)); if (had) ids.add(had); }
  const mainHashes = new Map<string, string>();
  const audioDir = join(main, "Audio Files");
  if (existsSync(audioDir)) for (const n of readdirSync(audioDir)) {
    const p = join(audioDir, n);
    if (!n.startsWith(".") && statSync(p).isFile()) mainHashes.set(await hashFile(p), n);
  }
  const steps: FoldStep[] = [];
  const planned = new Set<string>();
  for (const d of dirs) {
    const file = mainFileIn(d);
    const parts = await readSongFile(new Uint8Array(readFileSync(file)));
    const given = o.names?.[d] ?? o.names?.[basename(d)];
    let name = freeName(main, given ?? (suffixName(basename(d), mainName, fam?.family ?? "") || basename(d)));
    for (let n = 2; planned.has(name.toLowerCase()); n++) name = `${name.replace(/ \d+$/, "")} ${n}`;
    planned.add(name.toLowerCase());
    const newId = !parts.project || ids.has(parts.project);
    const project = newId ? randomUUID() : parts.project!;
    ids.add(project);
    // Its own alternatives, read now: one that can't be read stops the fold before anything moves (--dry says so too).
    const carried = [];
    for (const a of alternativesIn(d)) {
      if (lstatSync(a.file).isSymbolicLink()) throw new Error(`${basename(d)}: its alternative ${a.name} is a link, not a file: fold takes real files only`);
      carried.push({ a, parts: await readSongFile(new Uint8Array(readFileSync(a.file))) });
    }
    const step: FoldStep = { from: d, name, project, audio: { moved: 0, same: 0 }, bounced: 0, picture: 0, alts: carried.length, trash: "",
      ...(newId && parts.project ? { newId: true } : {}), ...(o.dry && o.open(d) ? { open: true } : {}) };
    const audio = join(d, "Audio Files");
    const sounds = existsSync(audio) ? readdirSync(audio).filter((n) => !n.startsWith(".") && statSync(join(audio, n)).isFile()) : [];
    const bounced = join(d, "Bounced Files"), picture = join(d, "Picture");
    step.bounced = existsSync(bounced) ? readdirSync(bounced).filter((n) => !n.startsWith(".")).length : 0;
    step.picture = existsSync(picture) ? readdirSync(picture).filter((n) => !n.startsWith(".")).length : 0;
    if (o.dry) {
      for (const n of sounds) { const h = await hashFile(join(audio, n)); if (mainHashes.has(h)) step.audio.same++; else { step.audio.moved++; mainHashes.set(h, n); } }
      steps.push(step);
      continue;
    }
    if (!parts.project) throw new Error(`${basename(d)} has no project id (an old .togeda): open it in Togeda once, then fold`);
    const alt = join(main, "Alternatives", name);
    mkdirSync(alt, { recursive: true });
    if (newId) {
      // Same history, its own id: written anew, the old file to the Trash with the rest of its folder.
      const blob = songFileBlob({ project, name, song: parts.song, comments: parts.comments, plugins: parts.plugins, versions: parts.versions });
      writeFileSync(join(alt, `${name}.togeda`), new Uint8Array(await blob.arrayBuffer()));
    } else renameSync(file, join(alt, `${name}.togeda`));
    if (existsSync(join(d, "Backups"))) renameSync(join(d, "Backups"), join(alt, "Backups"));
    else mkdirSync(join(alt, "Backups"));
    writeNote(alt, { project, altOf: mainParts.project, name });
    mkdirSync(audioDir, { recursive: true });
    for (const n of sounds) {
      const p = join(audio, n), h = await hashFile(p);
      if (mainHashes.has(h)) { step.audio.same++; continue; }
      const to = freePath(audioDir, n);
      renameSync(p, to);
      mainHashes.set(h, basename(to));
      step.audio.moved++;
    }
    if (step.bounced) {
      const to = join(main, "Bounced Files", name);
      mkdirSync(to, { recursive: true });
      for (const n of readdirSync(bounced).filter((x) => !x.startsWith("."))) renameSync(join(bounced, n), freePath(to, n));
    }
    if (step.picture) {
      mkdirSync(join(main, "Picture"), { recursive: true });
      for (const n of readdirSync(picture).filter((x) => !x.startsWith("."))) renameSync(join(picture, n), freePath(join(main, "Picture"), n));
    }
    // Its own alternatives: the main's now.
    for (const { a, parts: ap } of carried) {
      const an = freeName(main, a.name), to = join(main, "Alternatives", an);
      renameSync(a.dir, to);
      if (basename(a.file) !== `${an}.togeda`) renameSync(join(to, basename(a.file)), join(to, `${an}.togeda`));
      const file = join(to, `${an}.togeda`);
      const had = a.note?.project ?? ap.project;
      const aid = had && !ids.has(had) ? had : randomUUID();
      ids.add(aid);
      // A new id goes in the file too, so the note and the .togeda name the same project.
      if (ap.project !== aid) writeFileSync(file, new Uint8Array(await songFileBlob({ project: aid, name: an, song: ap.song, comments: ap.comments, plugins: ap.plugins, versions: ap.versions }).arrayBuffer()));
      writeNote(to, { project: aid, altOf: mainParts.project, name: an });
    }
    step.trash = toTrash(d);
    steps.push(step);
  }
  return steps;
}

/** One line a project folded, for the CLI. */
export function foldLine(s: FoldStep, dry: boolean): string {
  const bits = [`${s.audio.moved} sound${s.audio.moved === 1 ? "" : "s"} ${dry ? "to move" : "moved"}`, ...(s.audio.same ? [`${s.audio.same} already there`] : []),
    ...(s.bounced ? [`${s.bounced} bounce${s.bounced === 1 ? "" : "s"}`] : []), ...(s.picture ? [`${s.picture} picture file${s.picture === 1 ? "" : "s"}`] : []),
    ...(s.alts ? [`${s.alts} alternative${s.alts === 1 ? "" : "s"} along`] : []),
    ...(s.newId ? [`a new project id (it had another project's)`] : []), ...(s.open ? ["open in Togeda now: close it first"] : [])];
  return `${basename(s.from)} → alternative "${s.name}" (${bits.join(", ")})${dry ? "" : `; the rest of its folder is in the Trash`}`;
}

/** togeda new: a name that starts like an existing project's ("labit kinetic v4") is a variant, not a new project. */
export function lookAlikeOf(dir: string, name: string): string | null {
  const parent = dirname(dir);
  if (!existsSync(parent)) return null;
  const list = readdirSync(parent, { withFileTypes: true })
    .filter((e) => e.isDirectory() && !e.name.startsWith(".") && join(parent, e.name) !== dir)
    .filter((e) => { try { return readdirSync(join(parent, e.name)).some((n) => n.endsWith(".togeda")); } catch { return false; } })
    .map((e, i) => ({ id: e.name, name: e.name, at: i }));
  const fam = lookAlikes([...list, { id: "\u0000new", name, at: list.length }]).find((f) => f.main.id === "\u0000new" || f.others.some((x) => x.id === "\u0000new"));
  if (!fam) return null;
  return fam.main.id === "\u0000new" ? fam.others[0]?.name ?? null : fam.main.name;
}

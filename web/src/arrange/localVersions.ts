// Versions of a project on this computer (Leo 2026-11-30, rec 2 of the
// version control page): named and auto versions are kept here and in the
// project's .togeda (versions.json, ./songFile.ts), so `togeda versions`, a
// copy on another Mac and History all see the same list. Online projects keep
// theirs on the server as before (collab.ts).
//
// A version is a mark in the song's own history (its version vector, `vv`):
// previewing or restoring one forks the song there, so nothing is copied.
// Deleting one leaves a mark that it was deleted (`deleted`), so a copy of
// the file brought in later doesn't bring it back.

import { LoroDoc, VersionVector } from "loro-crdt/web";
import { getKept, putKept } from "../kept";

export type LocalVersion = {
  id: string;
  kind: "auto" | "named" | "restore";
  name: string | null;
  /** When it was saved (ms). */
  at: number;
  /** Who saved it: a person's name, or "agent:<name>" for the CLI. */
  by: string;
  /** The song's version vector then, hex. */
  vv: string;
  deleted?: boolean;
  /** Last renamed or deleted (ms): the newer edit wins when two lists meet. */
  ed?: number;
};

/** Auto versions after this many minutes with no edits, the newest AUTO_KEEP kept (named ones always stay). */
export const AUTO_QUIET_MS = 2 * 60_000;
export const AUTO_KEEP = 50;

const key = (project: string) => `versions:${project}`;
const lists = new Map<string, LocalVersion[]>();

const isVersion = (v: unknown): v is LocalVersion => {
  const x = v as LocalVersion;
  return !!x && typeof x.id === "string" && (x.kind === "auto" || x.kind === "named" || x.kind === "restore")
    && typeof x.at === "number" && typeof x.vv === "string" && /^[0-9a-f]*$/.test(x.vv);
};
/** The versions in a list read from a file or storage, anything else left out. */
export function cleanVersions(v: unknown): LocalVersion[] {
  return Array.isArray(v) ? v.filter(isVersion).map((x) => ({ ...x, name: typeof x.name === "string" ? x.name.slice(0, 200) : null, by: typeof x.by === "string" ? x.by.slice(0, 100) : "" })) : [];
}

/** Two lists as one: each version once, the newer rename or delete winning. */
export function mergeVersions(a: LocalVersion[], b: LocalVersion[]): LocalVersion[] {
  const out = new Map<string, LocalVersion>();
  for (const v of [...a, ...b]) {
    const was = out.get(v.id);
    if (!was || (v.ed ?? 0) > (was.ed ?? 0) || (v.deleted && !was.deleted && (v.ed ?? 0) >= (was.ed ?? 0))) out.set(v.id, v);
  }
  return prune([...out.values()].sort((x, y) => x.at - y.at));
}

/** The newest AUTO_KEEP auto versions; older ones are dropped for good (as the server's). */
function prune(list: LocalVersion[]): LocalVersion[] {
  const autos = list.filter((v) => v.kind === "auto" && !v.deleted);
  const drop = new Set(autos.slice(0, Math.max(0, autos.length - AUTO_KEEP)).map((v) => v.id));
  return list.filter((v) => !drop.has(v.id));
}

/** Every version this computer has for the project, deleted marks included, oldest first. */
export async function loadLocalVersions(project: string): Promise<LocalVersion[]> {
  const kept = cleanVersions(await getKept<unknown>(key(project)).catch(() => null));
  const list = mergeVersions(lists.get(project) ?? [], kept);
  lists.set(project, list);
  return list;
}
/** As last loaded or saved (the folder copy writes these into the .togeda). */
export function localVersionsNow(project: string): LocalVersion[] {
  return lists.get(project) ?? [];
}
/** The list with these versions in it (from a file brought in, or saved here). */
export async function keepLocalVersions(project: string, add: LocalVersion[]): Promise<LocalVersion[]> {
  const list = mergeVersions(await loadLocalVersions(project), add);
  lists.set(project, list);
  await putKept(key(project), list);
  changed.forEach((f) => f(project));
  return list;
}
const changed = new Set<(project: string) => void>();
/** A version saved, renamed or deleted here or brought in from the file. */
export function onLocalVersions(f: (project: string) => void): () => void {
  changed.add(f);
  return () => changed.delete(f);
}

export function vvHex(doc: LoroDoc): string {
  return [...doc.oplogVersion().encode()].map((x) => x.toString(16).padStart(2, "0")).join("");
}
const fromHex = (h: string) => new Uint8Array((h.match(/../g) ?? []).map((x) => parseInt(x, 16)));

/** The song as it was at a version: a fork of its history there. Throws when the song doesn't hold that version. */
export function songAt(song: LoroDoc, vv: string): LoroDoc {
  const v = VersionVector.decode(fromHex(vv));
  const cmp = song.oplogVersion().compare(v);
  if (cmp === undefined || cmp < 0) throw new Error("This project doesn't have that version's edits.");
  return song.forkAt(song.vvToFrontiers(v));
}

/** A new version of the song as it is now. */
export function newVersion(song: LoroDoc, kind: LocalVersion["kind"], name: string | null, by: string): LocalVersion {
  song.commit();
  return { id: crypto.randomUUID(), kind, name, at: Date.now(), by, vv: vvHex(song) };
}

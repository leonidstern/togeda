// Put Online for a song that's only on this computer (Leo 2026-11-09, cloud
// upload picks 3 and 4). By default the song goes up as a clean copy: a new
// song with its own id made from how the song is now (./cleanCopy.ts), with
// only the audio it plays and the Project Audio files the person ticks; the
// song itself, with all its history, stays on this computer as
// "<Name> (before sharing)". "Include history" puts the song itself online,
// as before (../localProjects.ts putOnline).
//
// Nothing here talks to the server: the copy is seeded into this browser's
// storage as a song that's only here, its audio, voice notes and plug-in
// settings are queued as for any song made here, and putOnline then makes
// the project and lets everything that waited go up.

import { LoroDoc, LoroMap } from "loro-crdt/web";
import { cleanComments, cleanSong } from "./cleanCopy";
import { getKept } from "../kept";
import { addLocalProject, localProjects, putOnline, setLocalProject } from "../localProjects";
import { queueUploadFor } from "../media";
import { waiting } from "../outbox";
import { storeFxState } from "./fxstates";

const HASH = /^[0-9a-f]{64}$/;

export type ShareFile = { hash: string; name: string; size: number };
export type SharePlan = {
  /** Versions saved of the song, which only "Include history" sends. */
  versions: number;
  /** Audio the song plays: always sent. */
  used: ShareFile[];
  /** Project Audio files nothing plays: sent only when ticked. */
  unused: ShareFile[];
};

/** Every 64-hex string under one of `keys`, anywhere in a plain value. */
function hashesUnder(v: unknown, keys: Set<string>, out: Set<string>): void {
  if (Array.isArray(v)) { for (const x of v) hashesUnder(x, keys, out); return; }
  if (!v || typeof v !== "object") return;
  for (const [k, x] of Object.entries(v)) {
    if (keys.has(k) && typeof x === "string" && HASH.test(x)) out.add(x);
    else hashesUnder(x, keys, out);
  }
}

/** The audio files a song's clips play: the clip's file and a Clip FX render's original and steps (model.ts readProc). */
export function playedAudio(song: LoroDoc): Set<string> {
  const out = new Set<string>();
  const clips = song.getMap("clips");
  for (const id of clips.keys()) {
    const c = clips.get(id);
    if (!(c instanceof LoroMap) || c.get("deleted")) continue;
    const b = c.get("blob");
    if (typeof b === "string" && HASH.test(b)) out.add(b);
    hashesUnder(c.get("pv"), new Set(["ob", "b"]), out);
  }
  return out;
}

/** Plug-in settings a song uses (slots' and Clip FX steps' `sh`). */
export function usedSettings(song: LoroDoc): Set<string> {
  const out = new Set<string>();
  hashesUnder(song.toJSON(), new Set(["sh"]), out);
  return out;
}

/** Voice notes on a song's comments. */
export function voiceNotes(comments: LoroDoc | null): Set<string> {
  const out = new Set<string>();
  if (comments) hashesUnder(comments.toJSON(), new Set(["h"]), out);
  return out;
}

/** What Put Online would send, for the sheet. */
export async function sharePlan(project: string, song: LoroDoc, size: (hash: string) => Promise<number | null>): Promise<SharePlan> {
  // The clean copy's own view: clips of deleted tracks don't play (cleanSong drops them).
  const copy = cleanSong(song, () => true).doc;
  const played = playedAudio(copy);
  const files = song.getMap("files");
  const named = (hash: string) => ((files.get(hash) as { name?: unknown } | undefined)?.name as string | undefined) ?? "";
  const list = async (hashes: string[]) => Promise.all(hashes.map(async (hash) => ({ hash, name: named(hash), size: (await size(hash)) ?? 0 })));
  const pool = files.keys().filter((h) => HASH.test(h) && !(files.get(h) as { deleted?: unknown } | undefined)?.deleted && !played.has(h));
  return {
    versions: waiting("version", project).length,
    used: await list([...played]),
    unused: (await list(pool)).sort((a, b) => a.name.localeCompare(b.name)),
  };
}

export type ShareCopyOpts = {
  project: string;
  song: LoroDoc;
  comments: LoroDoc | null;
  /** Project Audio files nothing plays that the person ticked. */
  keep: string[];
  /** The sharer's id: the copy's comments are theirs. */
  me: string;
  nameOf: (id: string) => string | null;
  size: (hash: string) => Promise<number | null>;
  /** Renames the song's folder before the copy takes the name (./songFolder.ts). */
  renameFolder?: (project: string, name: string) => Promise<void>;
};

/** Writes a doc as a song's storage (sync/client.ts): its snapshot, and its one peer free for the next tab to take. */
async function seedStore(store: string, doc: LoroDoc): Promise<void> {
  const db = await new Promise<IDBDatabase>((ok, err) => {
    const r = indexedDB.open(store, 1);
    r.onupgradeneeded = () => { r.result.createObjectStore("kv"); r.result.createObjectStore("log", { autoIncrement: true }); };
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
  try {
    const tx = db.transaction("kv", "readwrite");
    const kv = tx.objectStore("kv");
    const peer = doc.peerIdStr;
    kv.put(doc.export({ mode: "snapshot" }), "snap");
    kv.put([peer], "peers");
    kv.put({ ackedOwn: 0 }, `meta:${peer}`);
    // A commit can abort with no request error: that ends the wait too.
    await new Promise<void>((ok, err) => {
      tx.oncomplete = () => ok();
      tx.onerror = () => err(tx.error);
      tx.onabort = () => err(tx.error ?? new Error("The browser couldn't save the project."));
    });
  } finally {
    db.close();
  }
}

/** The local song's name once its clean copy is shared. */
export const beforeSharing = (name: string) => `${name} (before sharing)`;

/**
 * Makes the clean copy and puts it online. Resolves to the new song's id and
 * whether it's online yet (false: no network, or the server turned it away;
 * it goes up by itself later, as any shared song made here).
 */
export async function shareCleanCopy(o: ShareCopyOpts): Promise<{ id: string; online: boolean }> {
  const local = localProjects().find((p) => p.id === o.project);
  if (!local) throw new Error("not a project on this computer");
  const keep = new Set(o.keep);
  const played = playedAudio(cleanSong(o.song, () => true).doc);
  const { doc, ids } = cleanSong(o.song, (h) => played.has(h) || keep.has(h));
  const comments = o.comments ? cleanComments(o.comments, ids, o.me, o.nameOf) : new LoroDoc();
  const id = crypto.randomUUID();
  await seedStore(`daw-${id}`, doc);
  await seedStore(`daw-${id}-comments`, comments);

  // What the copy plays, the files ticked, and the voice notes go up with it.
  const files = doc.getMap("files");
  for (const hash of new Set([...playedAudio(doc), ...keep])) {
    const name = ((files.get(hash) as { name?: unknown } | undefined)?.name as string | undefined) ?? "";
    await queueUploadFor(id, hash, (await o.size(hash)) ?? 0, name);
  }
  for (const hash of voiceNotes(comments)) {
    const blob = await getKept<Blob>(`voice:${hash}`);
    if (blob) await queueUploadFor(id, hash, blob.size, undefined, "voice");
  }
  // Its plug-in settings, kept on this computer (../kept.ts), wait in the outbox for the new song.
  for (const hash of usedSettings(doc)) {
    const b64 = await getKept<string>(`fx:${hash}`);
    if (b64) await storeFxState(id, b64).catch(() => {});
  }

  // The song stays here under a new name; the copy takes its name (and its folder's).
  const name = local.name;
  await o.renameFolder?.(o.project, beforeSharing(name)).catch(() => {});
  // Its review links keep the song's name (renameLocalProject would rename them too).
  setLocalProject(o.project, { name: beforeSharing(name), sharedAs: id });
  addLocalProject(name, id);
  return { id, online: await putOnline(id) };
}

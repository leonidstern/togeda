// Songs that live on this Mac (Togeda for Mac; Leo 2026-11-08: "we need
// offline first and online only after sharing"). In the Togeda window every
// new song starts here: it gets its id here and starts in this computer's
// storage (the sync client makes the empty song itself, sync/client.ts
// `local`), and nothing about it goes to the server, edits, audio, comments
// or versions, until the person shares it. Share puts it online (putOnline):
// the api makes the project with that id and no server-made start
// (`genesis: "client"`, services/api/src/projects.rs), then everything that
// waited goes up and it works as every online song does. Only people let in
// may: the api checks again then. The song's folder (~/Music/Togeda) is its
// copy on disk meanwhile.

import { api, ApiError } from "./account";
import { createdReply } from "./replies";
import { appState } from "./appState";

/**
 * `online`: the person chose to share it, so it goes up as soon as the network lets it.
 * `sharedAs`: its clean copy went online as that song (../arrange/shareCopy.ts); this one stays here.
 * `reviews`: it sends mixes for review from here (reviewOnly): the server has its reviews, not the song.
 * `locked`: Lock to This Mac (cloud upload pick 8): it never goes online
 *   (Send for Review still sends the mix only); the app keeps the lock too
 *   and uploads nothing of it (bridge core/SongFolders.h).
 */
export type LocalProject = { id: string; name: string; at: number; online?: boolean; sharedAs?: string; reviews?: boolean; locked?: boolean; seeded?: boolean;
  /** Its folder's name in ~/Music/Togeda (the app says it on opening); Projects shows it when it isn't the name. */
  folder?: string;
  /** In Projects' Trash since then (Leo 2026-11-30): Restore takes it out, Empty Trash deletes it from this computer. */
  trashed?: number;
  /** An alternative of that project (arrange/alternatives.ts, Leo 2026-11-30): kept in its folder's Alternatives/. */
  altOf?: string };

/** Locked to this Mac: Put Online, Import Tracks into an online project and the app's uploads refuse it. */
export function isLocked(id: string): boolean {
  return !!localProjects().find((p) => p.id === id)?.locked;
}
export const LOCKED_TEXT = "This project is locked to this Mac. Unlock it in Projects first.";

const KEY = "togeda.localProjects";

// When the browser won't store the list (full or blocked), this page keeps it, so a new project is still known as local here.
let memory: LocalProject[] | null = null;

export function localProjects(): LocalProject[] {
  if (memory) return memory;
  try {
    const v = JSON.parse(appState.getItem(KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((p): p is LocalProject => typeof p?.id === "string" && typeof p?.name === "string") : [];
  } catch { return []; }
}

function save(list: LocalProject[]): void {
  try { appState.setItem(KEY, JSON.stringify(list)); memory = null; } catch { memory = list; /* storage refused: this page still knows the project */ }
  window.dispatchEvent(new Event("togeda:projects"));
}

/** Made on this computer and not on the server yet. */
export function isLocalProject(id: string): boolean {
  return localProjects().some((p) => p.id === id);
}

/** `seeded`: it started from a file's history (../arrange/openFile.ts), so it never starts empty (localSync). */
export function addLocalProject(name: string, id: string = crypto.randomUUID(), o: { seeded?: boolean } = {}): LocalProject {
  const p: LocalProject = { id, name, at: Date.now(), ...(o.seeded ? { seeded: true } : {}) };
  save([...localProjects(), p]);
  return p;
}

/** Takes a project off this computer's list (Stop Sharing that didn't finish). */
export function forgetLocalProject(id: string): void {
  save(localProjects().filter((p) => p.id !== id));
}

/** Moves it to Trash or back (Projects); nothing is deleted. */
export function trashLocalProject(id: string, on: boolean): void {
  save(localProjects().map((p) => (p.id === id ? { ...p, trashed: on ? Date.now() : undefined } : p)));
}

/**
 * Empty Trash: off the list, and its doc and comments out of this
 * computer's storage (sync/client.ts `daw-<id>`). Its folder in
 * ~/Music/Togeda stays: opening its .togeda again brings it back.
 */
export function deleteLocalProject(id: string): void {
  forgetLocalProject(id);
  for (const db of [`daw-${id}`, `daw-${id}-comments`]) try { indexedDB.deleteDatabase(db); } catch { /* none here */ }
}

export function renameLocalProject(id: string, name: string): void {
  save(localProjects().map((p) => (p.id === id ? { ...p, name } : p)));
  // Its review links and albums show the new name (reviewOnly keeps it).
  if (localProjects().find((p) => p.id === id)?.reviews) void reviewOnly(id).catch(() => {});
}

export function setLocalProject(id: string, fields: Partial<Omit<LocalProject, "id">>): void {
  save(localProjects().map((p) => (p.id === id ? { ...p, ...fields } : p)));
}

/**
 * Send for Review and Albums from a song that stays here (Leo 2026-11-09,
 * cloud upload pick 2): the server gets a review-only project with the
 * song's id and name, for the mix, its cover and the section names. It has
 * no song: the relay never opens it and Projects doesn't list it; Put
 * Online with history later makes it a full project in place
 * (services/api/src/projects.rs `only: "reviews"`). Throws with the
 * server's reason (the waitlist applies as for Put Online).
 */
export async function reviewOnly(id: string): Promise<void> {
  const p = localProjects().find((x) => x.id === id);
  if (!p) return;
  await api("/v1/projects", { method: "POST", body: { name: p.name, id: p.id, genesis: "client", only: "reviews" }, schema: createdReply });
  if (!p.reviews) setLocalProject(id, { reviews: true });
}

const pending = new Map<string, Promise<boolean>>();
/**
 * Makes the project on the server with this computer's id. True once it's
 * there (also when an earlier try already made it); false while offline or
 * when the server can't be reached, so the caller tries again later.
 */
export function publishLocalProject(id: string): Promise<boolean> {
  const p = localProjects().find((x) => x.id === id);
  if (!p) return Promise.resolve(true);
  if (!p.online || p.locked || !navigator.onLine) return Promise.resolve(false); // stays on this computer until shared
  const running = pending.get(id);
  if (running) return running;
  const req = api("/v1/projects", { method: "POST", body: { name: p.name, id: p.id, genesis: "client" }, schema: createdReply })
    .then(() => { save(localProjects().filter((x) => x.id !== id)); return true; })
    .catch((e: unknown) => {
      // Refused for good (waitlist, someone else's id): stays on this computer; said in the status.
      if (e instanceof ApiError && e.status !== 401 && e.status < 500) refused.set(id, e.message);
      return false;
    })
    .finally(() => { pending.delete(id); });
  pending.set(id, req);
  return req;
}

/**
 * Share on a song that's only here: from now on it goes online. True once
 * it's there; false while there's no network (it goes up by itself later).
 * Pages listening for `togeda:online` (the sync clients, the media
 * pipeline, the outbox) send what waited at once.
 */
export async function putOnline(id: string): Promise<boolean> {
  if (isLocked(id)) throw new Error(LOCKED_TEXT);
  // Alternatives stay on this computer for now (online later, rec 8 of Leo's 2026-11-30 page).
  if (localProjects().find((p) => p.id === id)?.altOf) throw new Error(ALT_TEXT);
  save(localProjects().map((p) => (p.id === id ? { ...p, online: true } : p)));
  const ok = await publishLocalProject(id);
  if (ok) window.dispatchEvent(new CustomEvent("togeda:online", { detail: id }));
  return ok;
}

export const ALT_TEXT = "Alternatives stay on this Mac. Use it as Main to share it.";

const refused = new Map<string, string>();
/** Why the server turned the song away, if it did ("waitlist"). */
export function localProjectRefused(id: string): string | null {
  return refused.get(id) ?? null;
}

/**
 * The empty song, as the relay makes one (services/relay/src/room.rs
 * genesis, CD-15): Main and one empty "Audio 1", 120 BPM, 4/4, 48 kHz.
 * Committed with a sys: origin, which Undo leaves out.
 */
export function startSong(doc: import("loro-crdt/web").LoroDoc): void {
  const meta = doc.getMap("meta");
  meta.set("schema", 1);
  meta.set("ppq", 960);
  meta.set("rate", 48000);
  meta.set("bpm", 120);
  meta.set("sig", [4, 4]);
  const tree = doc.getTree("structure");
  const master = tree.createNode();
  master.data.set("kind", "master");
  master.data.set("name", "Master");
  meta.set("masterId", master.id);
  const track = tree.createNode();
  track.data.set("kind", "audio");
  track.data.set("name", "Audio 1");
  track.data.set("color", 0);
  track.data.set("volumeDb", 0);
  track.data.set("pan", 0);
  track.data.set("mute", false);
  doc.setNextCommitOrigin("sys:genesis");
  doc.commit();
}

/** SyncOptions.local for a song made here (the song doc makes its start; the comments doc only waits). */
export function localSync(id: string, song = true): { start?: (doc: import("loro-crdt/web").LoroDoc) => void; publish: () => Promise<boolean> } | undefined {
  const p = localProjects().find((x) => x.id === id);
  if (!p) return undefined;
  // A project opened from a .togeda has its history in storage: with none there it fails loudly instead of starting
  // an empty one under its name (Leo 2026-11-28, "do recs" 0).
  const start = p.seeded ? () => { throw new Error(`“${p.name}” has no history on this computer. Open its .togeda file again.`); } : startSong;
  return { ...(song ? { start } : {}), publish: () => publishLocalProject(id) };
}

// Things done with no network that go to the server later (Togeda for Mac,
// plan item 11, Leo 2026-11-08 "1,2,3"): Save Version, Move to Trash and
// Restore, and saving presets. Each is an api call kept in IndexedDB, in the
// order it was made, and sent when the network is back: on the `online`
// event, every 30 s, and when a page opens. Every call can be sent twice
// safely (ids made here, PATCH and PUT), so a lost answer costs nothing.
//
// A call the server turns away for good (a 4xx other than 401, 408, 409 and
// 429) is dropped and said once in a toast; 409 "not here yet" (a version
// whose edits haven't gone up yet) waits for the next try, without holding
// up calls about other things, and is dropped after a week of 409s.
// Each call is sent only as the person who made it (another account signed
// in on this computer leaves it waiting); one made signed out goes as
// whoever signs in, as the song it's about does (security review 2026-11-09).

import { api, ApiError, knownUserId, myUserId } from "./account";
import { isLocalProject } from "./localProjects";
import { signal } from "./ui/store";

export type OutKind = "version" | "trash" | "preset" | "fx";
export type OutItem = {
  id: string;
  at: number;
  kind: OutKind;
  method: "POST" | "PUT" | "PATCH" | "DELETE";
  path: string;
  /** For calls about one project: sent with its share link and shown in its History. */
  project?: string;
  body?: unknown;
  bytes?: Uint8Array;
  /** What the person did, for the toast if the server turns it away ("Save Version “Mix 2”"). */
  what: string;
  /** Who made it (their id), if known then. */
  user?: string;
  /** When the server first answered 409 "not here yet". */
  waitingSince?: number;
};

/** How long a call may keep getting 409 before it's dropped. */
const WAIT_409_MS = 7 * 86_400_000;

/** Bumped whenever the outbox changes: lists that show waiting items re-render. */
export const outboxChanged = signal();
let toast: ((text: string) => void) | null = null;
/** Where "couldn't …" goes when the server turns something away. */
export function onOutboxRefused(f: (text: string) => void): void {
  toast = f;
}

let items: OutItem[] = [];
let dbp: Promise<IDBDatabase> | null = null;
function db(): Promise<IDBDatabase> {
  dbp ??= new Promise((ok, err) => {
    const r = indexedDB.open("togeda-outbox", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("items", { keyPath: "id" });
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
  return dbp;
}
async function store(mode: IDBTransactionMode, f: (s: IDBObjectStore) => void): Promise<void> {
  const tx = (await db()).transaction("items", mode);
  f(tx.objectStore("items"));
  await new Promise<void>((ok, err) => { tx.oncomplete = () => ok(); tx.onerror = () => err(tx.error); });
}

const loaded: Promise<void> = (async () => {
  if (typeof indexedDB === "undefined") return; // node tests
  try {
    const tx = (await db()).transaction("items");
    const all = await new Promise<OutItem[]>((ok, err) => {
      const r = tx.objectStore("items").getAll();
      r.onsuccess = () => ok(r.result as OutItem[]);
      r.onerror = () => err(r.error);
    });
    items = all.sort((a, b) => a.at - b.at);
    outboxChanged.bump();
  } catch { /* private window: this page only */ }
})();

/** What waits, oldest first (optionally one kind, one project's). */
export function waiting(kind?: OutKind, project?: string): OutItem[] {
  return items.filter((i) => (!kind || i.kind === kind) && (!project || i.project === project));
}

/** No answer at all, or a server error: try again later. */
const later = (e: unknown) => !(e instanceof ApiError) || e.status >= 500 || e.status === 0 || [401, 408, 409, 429].includes(e.status);

/**
 * Sends a call now, or keeps it for later when the network or the server
 * isn't there. True when it went now; false when it waits. Throws only when
 * the server turned it away for good.
 */
export async function sendOrKeep(item: Omit<OutItem, "id" | "at">): Promise<boolean> {
  await loaded;
  const at = Date.now();
  let first = false; // went out now and didn't get there: it comes before what queued up behind it
  // Behind others of the same kind: order matters (a preset's settings before the preset).
  // A song that's only on this computer: everything about it waits until Share puts it online.
  // A call still on its way holds the queue too: a later one waits for its answer.
  if (!items.length && !immediate && navigator.onLine && !(item.project && isLocalProject(item.project))) {
    immediate++;
    first = true;
    try { await call(item); return true; } catch (e) { if (!later(e)) throw e; } finally {
      immediate--;
      if (!immediate && items.length) setTimeout(() => void flushOutbox(), 0); // what queued meanwhile goes on, in order
    }
  }
  const user = knownUserId();
  const kept: OutItem = { ...item, id: crypto.randomUUID(), at, ...(user ? { user } : {}) };
  if (first) items.unshift(kept); else items.push(kept);
  outboxChanged.bump();
  await store("readwrite", (s) => s.put(kept)).catch(() => {});
  return false;
}

function call(i: Omit<OutItem, "id" | "at">): Promise<void> {
  return api(i.path, { method: i.method, project: i.project, ...(i.bytes ? { bytes: i.bytes } : i.body !== undefined ? { body: i.body } : {}) });
}

let flushing = false;
/** Calls sent at once (sendOrKeep) and not answered yet. */
let immediate = 0;
/** Sends what waits, in order; stops at the first that has to wait again. */
export async function flushOutbox(): Promise<void> {
  await loaded;
  if (flushing || immediate || !items.length || !navigator.onLine) return;
  flushing = true;
  try {
    const me = await myUserId();
    if (!me) return; // signed out, or the api can't be reached: nothing can go
    // A 409 holds back only the calls of its kind about its project (a
    // preset's settings before the preset, a version before the next).
    const held = new Set<string>();
    const lane = (x: OutItem) => `${x.kind}|${x.project ?? ""}`;
    for (;;) {
      // In order, skipping songs that are only on this computer (they wait
      // for Share) and calls someone else made.
      const i = items.find((x) => !(x.project && isLocalProject(x.project)) && (!x.user || x.user === me) && !held.has(lane(x)));
      if (!i) return;
      let ok = true;
      try {
        await call(i);
      } catch (e) {
        ok = false;
        const stuck = e instanceof ApiError && e.status === 409;
        if (stuck && Date.now() - (i.waitingSince ??= Date.now()) < WAIT_409_MS) {
          held.add(lane(i));
          await store("readwrite", (s) => s.put(i)).catch(() => {});
          continue;
        }
        if (later(e) && !stuck) return;
        toast?.(`Couldn't ${i.what.charAt(0).toLowerCase()}${i.what.slice(1)}: ${e instanceof Error ? e.message : String(e)}.`);
      }
      items = items.filter((x) => x !== i);
      await store("readwrite", (s) => s.delete(i.id)).catch(() => {});
      outboxChanged.bump();
      sent.forEach((f) => f(i, ok));
    }
  } finally { flushing = false; }
}

const sent = new Set<(i: OutItem, ok: boolean) => void>();
/** After each item goes (ok) or is dropped (not ok): lists reload from the server. */
export function onOutboxSent(f: (i: OutItem, ok: boolean) => void): () => void {
  sent.add(f);
  return () => sent.delete(f);
}

// Only in a page: node tests load these modules too.
if (typeof window !== "undefined") {
  addEventListener("online", () => void flushOutbox());
  addEventListener("togeda:online", () => void flushOutbox());
  setInterval(() => void flushOutbox(), 30_000);
  void loaded.then(flushOutbox);
}

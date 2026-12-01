// Project sync client (collab-data.md sections 2, 5, 6, 7): the Loro doc on
// the main thread, IndexedDB first, then the relay; presence over the same
// socket. Wire frames are described in services/relay/src/proto.rs.
// Shared by the sync prototype page and the arrangement view.

import { EphemeralStore, LoroDoc, UndoManager, VersionVector } from "loro-crdt/web";
import init from "loro-crdt/web/loro_wasm.js";
import wasmUrl from "loro-crdt/web/loro_wasm_bg.wasm?url";
import { accessToken, displayName, knownDisplayName, linkToken } from "../account";
import { PROTOCOL } from "../protocol";
import { needReload } from "../update";

const JOIN = 1, JOINED = 2, UPDATE = 3, ACK = 4, REJECT = 5, PRESENCE = 6, BLOB = 7;
const R_INVALID = 1, R_MISSING_DEPS = 2, R_BAD_PEER = 3, R_FORBIDDEN = 4, R_UNAUTHORIZED = 5;
/** Under the relay's 256 KiB message cap (CD-50), with room for the frame. */
const MAX_UPDATE = 192 * 1024;
const CLOSE_RELOAD = 4426; // the relay is newer than this page (services/relay/src/main.rs)
// Alone in a project (Leo 2026-10-29, solo server use 1-3): no presence goes
// out, own edits go out together at most this often, and a tab hidden for
// SLEEP_MS with everything saved lets go of its socket until it's shown.
const SOLO_BATCH_MS = 2000;
const SLEEP_MS = 10 * 60_000;

export type SyncOptions = {
  project: string;
  relayUrl: string;
  devUser: string | null; // dev sign-in (relay without SUPABASE_URL)
  /** The comments doc has its own socket and no presence (CD-7). */
  doc?: "project" | "comments";
  /** Whether nobody else has the project open, for a client without presence: the project's own client knows. */
  alone?: () => boolean;
  /**
   * A song made on this computer and not on the server yet (../localProjects.ts):
   * `start` makes the empty song when there's none here, and nothing goes to
   * the relay until `publish` says the server has the project.
   */
  local?: { start?: (doc: LoroDoc) => void; publish: () => Promise<boolean> };
  /**
   * Runs before each connection, before anything goes up: comments made in
   * a song only on this computer before sign-in get their author here
   * (../arrange/claimComments.ts). `adopted`: peers that came from another
   * person's .togeda, never this person's own.
   */
  prepare?: (doc: LoroDoc, adopted: ReadonlySet<string>) => Promise<void> | void;
};

export type NetState = "connecting" | "online" | "offline";
export type Changes = { doc: boolean; presence: boolean; status: boolean };

export interface SyncClient<P extends { colorIdx: number }> {
  doc: LoroDoc;
  me: `${number}`; // peer id as text, also the presence key
  user: string;
  undo: UndoManager;
  presence: EphemeralStore<Record<string, P>>;
  loadMs: number;
  local(): P;
  setPresence(p: Partial<P>): void;
  colorIdx(): number;
  canEdit(): boolean;
  /** 0 owner, 1 editor, 2 commenter, 3 viewer; -1 before joining. */
  role(): number;
  joined(): boolean;
  net(): NetState;
  unacked(): number;
  statusText(): string;
  /** "saved", "online" (unsaved changes), "connecting", "offline" or "problem". */
  statusState(): string;
  /**
   * Called after any doc, presence or status change (batched, right after the
   * current task); `what` says what changed: the doc, presence, or only the
   * connection and save status.
   */
  onChange(cb: (what: Changes) => void): void;
  /** media-jobs finished with a blob (BLOB frame JSON, for MediaPipeline.onBlobFrame). */
  onBlob(cb: (json: string) => void): void;
  /**
   * For the next `ms`, this browser's own edits go out together at most
   * every `ms` (moves in a plug-in's own window, 12-20 commits a second):
   * one update, one row on the server and one re-read on each collaborator's
   * page per `ms`, not per commit. Each edit is on disk at once as always.
   */
  sendSlowly(ms: number): void;
  /** Resolves once every edit so far is in IndexedDB (before a reload). */
  flush(): Promise<void>;
  /** Nobody else has the project open (no one else's presence). */
  alone(): boolean;
  /**
   * Peers whose edits came in from a file (../arrange/songMerge.ts): sent
   * up like this browser's other peers' edits from now on, never used as
   * this tab's own.
   */
  adoptPeers(ids: string[]): Promise<void>;
  /**
   * Edits from a file (../arrange/songMerge.ts: an agent's run in the project's
   * folder, a .togeda brought in): imported and kept in this browser's storage,
   * as a collaborator's are, so a reload still has them.
   */
  take(bytes: Uint8Array): void;
  /** This browser's own peers for this project (its tabs, now and before). */
  ownPeers(): string[];
  /** Headers for the REST api: X-Dev-User in dev, else a fresh Supabase bearer token. */
  auth(): Promise<Record<string, string>>;
  connect(): void;
  /**
   * Another project opens in this page (no reload): edits to disk, the
   * socket, timers and listeners closed, the peer's lock let go. Edits not
   * yet acked stay in IndexedDB and go out when the project opens again.
   */
  close(): Promise<void>;
}


// ---------- IndexedDB (CD-61, CD-62) ----------

function req<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((ok, err) => { r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error); });
}
function done(tx: IDBTransaction): Promise<void> {
  return new Promise((ok, err) => { tx.oncomplete = () => ok(); tx.onerror = () => err(tx.error); tx.onabort = () => err(tx.error); });
}
// own: the writing tab's counter end for its own commits; p: that tab's peer
// (older entries have none and belong to the single peer of the old "meta").
/** Log size, in update bytes, at which it's folded into the snapshot. */
const LOG_BYTES = 256 * 1024;
type LogEntry = { u: Uint8Array; own: number | null; p?: string };
/** A record in the log: one entry, or a burst written as one record (`b`). */
type LogRecord = LogEntry | { b: LogEntry[] };
const entries = (recs: LogRecord[]): LogEntry[] => recs.flatMap((r) => ("b" in r ? r.b : [r]));
type Meta = { ackedOwn: number };

/**
 * A project's doc as this computer's storage holds it, read only (Bring Tracks to Main and Import Tracks from a
 * project only on this computer, arrange/trackCopy.ts localSong). Null when nothing is stored.
 */
let loroInit: Promise<unknown> | null = null;
/**
 * Loro's WebAssembly, fetched and compiled once: arrange/main.tsx starts it at the page's start, beside the
 * project's own loading, and the docs below wait for it. (Two inits at once would make two instances.)
 */
export function loroReady(): Promise<unknown> {
  return (loroInit ??= init({ module_or_path: wasmUrl }).catch((e: unknown) => { loroInit = null; throw e; }));
}

export async function readStored(project: string, comments = false): Promise<LoroDoc | null> {
  const db = await new Promise<IDBDatabase>((ok, err) => {
    const r = indexedDB.open(`daw-${project}${comments ? "-comments" : ""}`, 1);
    r.onupgradeneeded = () => { r.result.createObjectStore("kv"); r.result.createObjectStore("log", { autoIncrement: true }); };
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
  try {
    const tx = db.transaction(["kv", "log"], "readonly");
    const snap: Uint8Array | undefined = await req(tx.objectStore("kv").get("snap"));
    const log = entries(await req(tx.objectStore("log").getAll()));
    const blobs = [...(snap ? [snap] : []), ...log.map((e) => e.u)];
    if (!blobs.length) return null;
    const doc = new LoroDoc();
    doc.importBatch(blobs);
    return doc;
  } finally { db.close(); }
}

/**
 * The doc's kv store as JSON (peers, retired, adopted, meta:<peer> acks; not the snapshot), for the app's working
 * copy (bridge core/DocStore.h, docs/dev/doc-store.md). "{}" when the project has none.
 */
export async function readStoredKv(project: string, comments = false): Promise<string> {
  const db = await new Promise<IDBDatabase>((ok, err) => {
    const r = indexedDB.open(`daw-${project}${comments ? "-comments" : ""}`, 1);
    r.onupgradeneeded = () => { r.result.createObjectStore("kv"); r.result.createObjectStore("log", { autoIncrement: true }); };
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
  try {
    const store = db.transaction("kv", "readonly").objectStore("kv");
    const [keys, values] = await Promise.all([req(store.getAllKeys()), req(store.getAll())]);
    const out: Record<string, unknown> = {};
    keys.forEach((k, i) => { if (typeof k === "string" && k !== "snap" && k !== "meta") out[k] = values[i]; });
    return JSON.stringify(out);
  } finally { db.close(); }
}

/**
 * Holds a Web Lock on a peer for as long as this tab has the project open:
 * a function that lets it go, or null if another tab has it. Without Web
 * Locks every tab shares one peer, as before.
 */
function lockPeer(name: string): Promise<(() => void) | null> {
  const none = () => {};
  if (!navigator.locks) return Promise.resolve(none);
  return new Promise((ok) => {
    navigator.locks.request(name, { ifAvailable: true }, (lock) => {
      if (!lock) { ok(null); return; }
      return new Promise<void>((release) => ok(release)); // until the tab closes or the project does
    }).catch(() => ok(none));
  });
}

export async function openProject<P extends { colorIdx: number }>(
  opts: SyncOptions, initial: Omit<P, "colorIdx" | "user">,
): Promise<SyncClient<P>> {
  // Who I am from what this browser knows (the dev user, else the kept session's name): the doc opens from
  // IndexedDB without waiting for a token, which only the relay's join needs (fetched fresh there, sock.onopen).
  const user = opts.devUser ?? knownDisplayName() ?? (await displayName());
  let token = "";
  const idb: IDBDatabase = await new Promise((ok, err) => {
    const comments = opts.doc === "comments";
    const r = indexedDB.open(`daw-${opts.project}${comments ? "-comments" : ""}`, 1);
    r.onupgradeneeded = () => { r.result.createObjectStore("kv"); r.result.createObjectStore("log", { autoIncrement: true }); };
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });

  // ---------- Peer (CD-55, stress Y1) ----------
  // A peer per tab: two tabs of one person sharing one made the same op ids
  // for different edits, and the relay kept only one. Peers stay in this
  // browser ("peers") and the next tab that finds one free takes it over,
  // with its unsaved edits.
  const lockBase = `daw-peer-${opts.project}${opts.doc === "comments" ? "-comments" : ""}-`;
  let mine: `${number}` | null = null;
  let unlock: () => void = () => {};
  let peers: string[] = [];
  // The one peer a browser had before tabs got their own: never taken over,
  // only its unsaved edits sent. A tab still on the old build uses it without
  // a lock, so a tab on the new one would share it (test 2026-10-28).
  let retired: string[] = [];
  // Peers taken in from another person's .togeda (../arrange/openFile.ts, songMerge.ts): retired, and never this person's.
  let adopted: string[] = [];
  {
    const tx = idb.transaction("kv", "readwrite");
    const kv = tx.objectStore("kv");
    peers = (await req(kv.get("peers"))) ?? [];
    retired = (await req(kv.get("retired"))) ?? [];
    adopted = (await req(kv.get("adopted"))) ?? [];
    if (!peers.length) {
      const legacy: { peer: string; ackedOwn: number } | undefined = await req(kv.get("meta"));
      if (legacy) {
        peers = [legacy.peer]; retired = [legacy.peer];
        kv.put({ ackedOwn: legacy.ackedOwn }, `meta:${legacy.peer}`); kv.put(peers, "peers"); kv.put(retired, "retired");
      }
    }
    await done(tx);
  }
  for (const p of peers) {
    const got = retired.includes(p) ? null : await lockPeer(lockBase + p);
    if (got) { mine = p as `${number}`; unlock = got; break; }
  }
  if (!mine) {
    const r = new BigUint64Array(1);
    crypto.getRandomValues(r);
    mine = r[0].toString() as `${number}`;
    unlock = (await lockPeer(lockBase + mine)) ?? unlock;
    const tx = idb.transaction("kv", "readwrite");
    const kv = tx.objectStore("kv");
    const now: string[] = (await req(kv.get("peers"))) ?? [];
    peers = [...now.filter((p) => p !== mine), mine];
    kv.put(peers, "peers");
    kv.put({ ackedOwn: 0 }, `meta:${mine}`);
    await done(tx);
  }
  const me = mine;
  const legacyPeer = retired[0] ?? peers[0];

  // ---------- Doc load ----------
  await loroReady();
  const doc = new LoroDoc();
  const t0 = performance.now();
  let meta: Meta = { ackedOwn: 0 };
  let logCount = 0, logBytes = 0;
  // Own commits not yet acked, by counter end (not kept on disk: rebuilt from the log).
  let pendingEnds: number[] = [];
  {
    const tx = idb.transaction(["kv", "log"]);
    meta = (await req(tx.objectStore("kv").get(`meta:${me}`))) ?? meta;
    const snap: Uint8Array | undefined = await req(tx.objectStore("kv").get("snap"));
    const log = entries(await req(tx.objectStore("log").getAll()));
    const blobs = [...(snap ? [snap] : []), ...log.map((e) => e.u)];
    if (blobs.length) doc.importBatch(blobs);
    logCount = log.length;
    logBytes = log.reduce((n, e) => n + e.u.length, 0);
    const ends = new Set<number>();
    for (const e of log) if (e.own !== null && e.own > meta.ackedOwn && (e.p ?? legacyPeer) === me) ends.add(e.own);
    pendingEnds = [...ends].sort((a, b) => a - b);
  }
  doc.setPeerId(BigInt(me));
  const loadMs = performance.now() - t0;
  // Edits a compacted log no longer lists still count as one change.
  const ownNow = doc.oplogVersion().get(me) ?? 0;
  if (ownNow > meta.ackedOwn && !pendingEnds.includes(ownNow)) pendingEnds.push(ownNow);

  // The acked counter goes to disk at most a few times a second (stress Y3:
  // writing the whole pending list on every ack held up the edit queue). An
  // older value on disk only means a resend, which the relay acks as known.
  let metaTimer: number | null = null;
  function saveMeta(now = false) {
    if (metaTimer !== null) { if (!now) return; clearTimeout(metaTimer); }
    const write = () => { metaTimer = null; idb.transaction("kv", "readwrite").objectStore("kv").put({ ...meta }, `meta:${me}`); };
    if (now) write(); else metaTimer = window.setTimeout(write, 300);
  }
  // Listeners for as long as the project is open here (close()).
  const life = new AbortController();
  const on = { signal: life.signal };
  addEventListener("pagehide", () => saveMeta(true), on);

  // One write queue keeps IndexedDB order equal to commit order. Commits that
  // arrive while a write runs go into the next transaction together, so a
  // burst of edits is on disk (and sent) within a few writes.
  let writeChain: Promise<void> = Promise.resolve();
  let queued: { e: LogEntry; ok: () => void }[] = [];
  let durableOwn = ownNow; // own edits up to here are on disk and may go out (CD-1)
  let writePending = false; // a flush is queued and hasn't started
  let writeFailed = false;  // the last write didn't reach the disk: its batch is still in `queued`
  const scheduleFlush = () => { if (!writePending) { writePending = true; writeChain = writeChain.then(flush).catch(() => {}); } };
  async function flush() {
    writePending = false;
    const batch = queued;
    queued = [];
    if (!batch.length) return;
    // The batch goes into the log first, as one record, so a burst is on
    // disk at once (stress Y3: 2000 records took over a second to write, and
    // a reload a second after 2000 edits could keep none of them). The
    // slower compaction comes after.
    try {
      const add = idb.transaction("log", "readwrite");
      add.objectStore("log").add(batch.length === 1 ? batch[0].e : { b: batch.map((x) => x.e) } satisfies LogRecord);
      await done(add);
    } catch (e) {
      // Not on disk (quota, a closed database): the edits stay queued, in order, and go again with the next write or in a moment.
      console.warn("sync: couldn't write to disk", e);
      queued = [...batch, ...queued];
      writeFailed = true;
      setTimeout(() => { if (!stale && queued.length) scheduleFlush(); }, 2000);
      return;
    }
    writeFailed = false;
    for (const { e, ok } of batch) { if (e.own !== null && e.own > durableOwn) durableOwn = e.own; ok(); }
    logCount += batch.length;
    logBytes += batch.reduce((n, x) => n + x.e.u.length, 0);
    // Compacted by size too: a new computer's first catch-up is one big
    // record, and replaying it as updates on every reload cost seconds,
    // where a snapshot opens in a few ms (Ardour comparison 2026-10-29).
    if (logCount > 500 || logBytes > LOG_BYTES) {
      // The edits are on disk already: a compaction that fails is tried again with a later write, and never holds the log back.
      try {
        // Other tabs write to the same log and may have compacted it first: take their snapshot and entries into
        // this doc, so the snapshot that replaces the log keeps them.
        const tx = idb.transaction(["kv", "log"], "readwrite");
        const other: Uint8Array | undefined = await req(tx.objectStore("kv").get("snap"));
        const log = entries(await req(tx.objectStore("log").getAll()));
        const blobs = [...(other ? [other] : []), ...log.map((e) => e.u)];
        if (blobs.length) doc.importBatch(blobs);
        tx.objectStore("kv").put(doc.export({ mode: "snapshot" }), "snap");
        tx.objectStore("log").clear();
        await done(tx);
        logCount = 0; logBytes = 0;
      } catch (e) {
        console.warn("sync: couldn't compact the log", e);
      }
    }
  }
  function persist(u: Uint8Array, own: number | null): Promise<void> {
    return new Promise((ok) => {
      queued.push({ e: own === null ? { u, own } : { u, own, p: me }, ok });
      scheduleFlush();
    });
  }
  const ownCounter = () => doc.oplogVersion().get(me) ?? 0;
  // Made before any edit, so it sees all of this tab's; the song page sets it
  // up (steps, names, what it skips) in arrange/undo.ts.
  // sys: commits (the empty song made here, localProjects.ts) aren't steps.
  const undo = new UndoManager(doc, { maxUndoSteps: 200, mergeInterval: 0, excludeOriginPrefixes: ["sys:"] });

  // ---------- Change notification ----------
  const listeners: ((what: Changes) => void)[] = [];
  const blobListeners: ((json: string) => void)[] = [];
  // Not tied to animation frames: the page draws on its own frame, and a
  // hidden tab gets none, but its engine must still hear collaborators' edits.
  let what: Changes | null = null;
  function changed(kind: keyof Changes = "status") {
    const first = !what;
    what ??= { doc: false, presence: false, status: false };
    what[kind] = true;
    if (first) queueMicrotask(() => { const w = what!; what = null; for (const cb of listeners) cb(w); });
  }

  // ---------- Presence (CD-44 to CD-48) ----------
  const presence = new EphemeralStore<Record<string, P>>(30_000);
  let colorIdx = 0;
  let local = { user, ...initial, colorIdx } as unknown as P;
  let presenceTimer: number | null = null;
  let lastPresence = 0;
  const alone = opts.alone ?? (() => !Object.entries(presence.getAllStates()).some(([k, v]) => k !== me && v));
  // Alone, presence stays here: nobody would get it. Joining always says it
  // once (others answer with theirs), and it all goes out when someone comes.
  function setPresence(p: Partial<P>) {
    local = { ...local, ...p };
    if (presenceTimer !== null) return;
    const wait = Math.max(0, 33 - (performance.now() - lastPresence)); // at most 30 per second
    presenceTimer = window.setTimeout(() => {
      presenceTimer = null;
      lastPresence = performance.now();
      if (!alone()) presence.set(me, local);
    }, wait);
  }
  const withPresence = opts.doc !== "comments";
  let heartbeat = 0;
  if (withPresence) {
    heartbeat = window.setInterval(() => { if (!alone()) presence.set(me, local); }, 10_000);
    presence.subscribeLocalUpdates((bytes) => send(PRESENCE, 0, bytes));
  }
  presence.subscribe(() => changed("presence"));

  // ---------- Network (CD-50 to CD-56, CD-65) ----------
  let ws: WebSocket | null = null;
  let joined = false;
  let netState: NetState = "connecting";
  let seq = 0;
  const inflight = new Map<number, number>(); // seq → own counter end (-1: another of this browser's peers)
  const sentTo = new Map<string, number>(); // peer → counter the relay has or was sent
  let attempt = 0;
  let retryTimer: number | null = null;
  let syncProblem = "";
  let stale = false; // the relay turned this page away: no more tries until a reload
  let canEdit = true;
  let role = opts.local ? 0 : -1; // a song only on this computer is its person's (offline first): theirs to edit and comment on until it goes up
  let asleep = false; // a hidden tab let go of its socket (SLEEP_MS)
  let sleepTimer: number | null = null;
  let batchTimer: number | null = null;

  function frame(kind: number, s: number, body: Uint8Array): Uint8Array {
    const out = new Uint8Array(new ArrayBuffer(5 + body.length));
    out[0] = kind;
    new DataView(out.buffer).setUint32(1, s);
    out.set(body, 5);
    return out;
  }
  function send(kind: number, s: number, body: Uint8Array) {
    if (ws && joined && ws.readyState === WebSocket.OPEN) ws.send(frame(kind, s, body));
  }
  /**
   * Sends this browser's own edits the relay lacks, and only those: a bundle
   * with someone else's ops is refused (stress Y5), and one over the relay's
   * message cap closed the socket and was resent forever (Y2). So each peer's
   * range goes in pieces under MAX_UPDATE, split inside a commit if need be.
   */
  function pushOwn() {
    if (!joined || !canEdit) return;
    const vv = doc.oplogVersion();
    for (const p of peers) {
      const end = p === me ? Math.min(durableOwn, vv.get(me) ?? 0) : vv.get(p as `${number}`) ?? 0;
      let c = sentTo.get(p) ?? 0;
      while (c < end) {
        let len = end - c;
        let u = doc.export({ mode: "updates-in-range", spans: [{ id: { peer: p as `${number}`, counter: c }, len }] });
        while (u.length > MAX_UPDATE && len > 1) {
          len = Math.ceil(len / 2);
          u = doc.export({ mode: "updates-in-range", spans: [{ id: { peer: p as `${number}`, counter: c }, len }] });
        }
        seq++;
        inflight.set(seq, p === me ? c + len : -1);
        send(UPDATE, seq, u);
        c += len;
      }
      sentTo.set(p, Math.max(c, sentTo.get(p) ?? 0));
    }
  }
  /** Own edits out now, or alone in a shown tab within SOLO_BATCH_MS: one message (and one row on the server) for a run of edits. */
  function sendOwn(now = !alone() || document.hidden) {
    if (now) {
      if (batchTimer !== null) { clearTimeout(batchTimer); batchTimer = null; }
      pushOwn();
    } else batchTimer ??= window.setTimeout(() => { batchTimer = null; pushOwn(); }, SOLO_BATCH_MS);
  }
  // sendSlowly(): own edits within a slow window go out at most every slowMs.
  let slowMs = 0, slowUntil = 0, lastOut = 0, slowTimer: number | null = null;
  function afterCommit() {
    const t = performance.now();
    if (t >= slowUntil || document.hidden || alone()) { lastOut = t; sendOwn(); return; }
    const wait = lastOut + slowMs - t;
    if (wait <= 0) { lastOut = t; sendOwn(); return; }
    slowTimer ??= window.setTimeout(() => { slowTimer = null; lastOut = performance.now(); sendOwn(); }, wait);
  }
  /** Hidden for SLEEP_MS, saved and alone: the socket closes, so the relay can unload the project; shown again, it reconnects. */
  function sleepLater() {
    if (sleepTimer !== null) { clearTimeout(sleepTimer); sleepTimer = null; }
    if (!document.hidden || stale) return;
    sleepTimer = window.setTimeout(() => {
      sleepTimer = null;
      if (!document.hidden) return;
      if (!joined || unacked() > 0 || queued.length > 0 || !alone()) { sleepLater(); return; }
      asleep = true;
      const sock = ws;
      ws = null; joined = false; inflight.clear(); sentTo.clear();
      netState = "connecting"; // nobody sees it: the tab is hidden
      sock?.close();
      changed();
    }, SLEEP_MS);
  }
  function acked(end: number) {
    if (end <= meta.ackedOwn) return;
    meta.ackedOwn = end;
    let i = 0;
    while (i < pendingEnds.length && pendingEnds[i] <= end) i++;
    if (i) pendingEnds = pendingEnds.slice(i);
    saveMeta();
  }

  // A song made here goes up first (SyncOptions.local); tried again every 30 s and when back online.
  let published = !opts.local;
  let publishing = false;
  let preparing = false, prepared = false;
  // Share put the song online (../localProjects.ts putOnline): go now, not at the next try.
  addEventListener("togeda:online", (e) => { if ((e as CustomEvent).detail === opts.project && !published) { if (retryTimer !== null) { clearTimeout(retryTimer); retryTimer = null; } connect(); } }, on);
  function connect() {
    if (stale || (asleep && document.hidden)) return;
    if (!published) {
      if (!navigator.onLine) { netState = "offline"; changed(); return; }
      if (publishing) return;
      publishing = true;
      void opts.local!.publish().catch(() => false).then((ok) => {
        publishing = false;
        if (ok) { published = true; connect(); return; }
        changed();
        if (retryTimer === null) retryTimer = window.setTimeout(() => { retryTimer = null; connect(); }, 30_000);
      });
      return;
    }
    asleep = false;
    if (retryTimer !== null) { clearTimeout(retryTimer); retryTimer = null; }
    if (ws || !navigator.onLine) { if (!navigator.onLine) netState = "offline"; changed(); return; }
    if (opts.prepare && !prepared) {
      if (preparing) return;
      preparing = true;
      void Promise.resolve(opts.prepare(doc, new Set(adopted))).catch(() => {}).then(() => { preparing = false; prepared = true; connect(); });
      return;
    }
    prepared = false; // again before the next connection
    netState = "connecting";
    const dev = opts.devUser ? `&dev_user=${encodeURIComponent(opts.devUser)}` : "";
    const link = linkToken(opts.project);
    const extra = `${opts.doc === "comments" ? "&doc=comments" : ""}${link ? `&link=${encodeURIComponent(link)}` : ""}`;
    const sock = new WebSocket(`${opts.relayUrl}?project=${encodeURIComponent(opts.project)}&key=${me}&v=${PROTOCOL}${dev}${extra}`);
    sock.binaryType = "arraybuffer";
    ws = sock;
    sock.onopen = async () => {
      // A long-open tab needs a fresh token (Supabase refreshes it hourly).
      if (!opts.devUser) token = await accessToken();
      const t = new TextEncoder().encode(token);
      const vv = doc.oplogVersion().encode();
      const body = new Uint8Array(2 + t.length + vv.length);
      new DataView(body.buffer).setUint16(0, t.length);
      body.set(t, 2);
      body.set(vv, 2 + t.length);
      sock.send(frame(JOIN, 0, body));
    };
    sock.onmessage = (ev) => onFrame(new Uint8Array(ev.data as ArrayBuffer));
    sock.onclose = (ev) => {
      if (ws !== sock) return;
      ws = null; joined = false; inflight.clear(); sentTo.clear();
      if (ev.code === CLOSE_RELOAD) { // retrying can't help; edits wait in IndexedDB for the reload
        stale = true;
        syncProblem = "Reload to keep working";
        netState = "connecting";
        needReload();
        changed();
        return;
      }
      netState = navigator.onLine ? "connecting" : "offline";
      changed();
      if (navigator.onLine) {
        const base = [1, 2, 4, 8, 16, 30][Math.min(attempt++, 5)] * 1000;
        retryTimer = window.setTimeout(connect, base * (0.8 + Math.random() * 0.4));
      }
    };
  }
  addEventListener("online", connect, on);
  addEventListener("offline", () => { netState = "offline"; ws?.close(); changed(); }, on);
  addEventListener("focus", () => { if (!ws) connect(); }, on);
  // Hidden: batched edits go now (the tab may be closing) and the sleep timer starts; shown: awake again.
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) sendOwn(true);
    else if (asleep) connect();
    sleepLater();
  }, on);
  addEventListener("pagehide", () => sendOwn(true), on);
  sleepLater(); // a tab opened in the background

  async function onFrame(f: Uint8Array) {
    const kind = f[0];
    const s = new DataView(f.buffer, f.byteOffset).getUint32(1);
    const body = f.subarray(5);
    if (kind === JOINED) {
      const dv = new DataView(body.buffer, body.byteOffset);
      role = body[0];
      canEdit = opts.doc === "comments" ? role <= 2 : role <= 1; // CD-7
      colorIdx = dv.getUint32(1);
      const vvLen = dv.getUint32(5);
      const serverVV = VersionVector.decode(body.slice(9, 9 + vvLen));
      const missing = body.slice(9 + vvLen);
      if (missing.length) { doc.import(missing); persist(missing, null); }
      // Everything the server has of mine is durable there.
      acked(serverVV.get(me) ?? 0);
      for (const p of peers) sentTo.set(p, serverVV.get(p as `${number}`) ?? 0);
      await writeChain; // nothing goes out before it is on disk (CD-1)
      joined = true; attempt = 0; netState = "online"; syncProblem = "";
      local = { ...local, colorIdx };
      if (withPresence) presence.set(me, local);
      // This browser's other peers too: a tab closed before its edits went out.
      const now: string[] | undefined = await req(idb.transaction("kv").objectStore("kv").get("peers"));
      if (now) peers = [...new Set([...now, me])];
      for (const p of peers) if (!sentTo.has(p)) sentTo.set(p, serverVV.get(p as `${number}`) ?? 0);
      pushOwn();
      changed();
    } else if (kind === UPDATE) {
      doc.import(body);
      persist(body.slice(), null);
    } else if (kind === ACK) {
      const end = inflight.get(s);
      inflight.delete(s);
      if (end !== undefined && end > 0) acked(end);
      changed();
    } else if (kind === REJECT) {
      const reason = body[0];
      inflight.delete(s);
      if (reason === R_UNAUTHORIZED) {
        // Turned away at join (removed, or a sign-in that ran out): no more
        // editing here (stress Y4). The edits stay in this browser, in case
        // it's only the sign-in.
        canEdit = false; role = 3; attempt = 5;
        syncProblem = "No access to this project";
        changed();
      } else if (reason === R_FORBIDDEN && opts.doc === "comments") {
        // A comment the relay won't take as this person's (comment_rules_ok:
        // say one brought in from someone else's file). Never wipe the
        // comments here: they stay in this browser and in the song file.
        canEdit = false;
        pendingEnds = [];
        syncProblem = "Comments aren't saving: the server turned one down. They're kept on this computer.";
        changed();
      } else if (reason === R_FORBIDDEN) {
        // Now a viewer or commenter: stop at once, and drop the edits that
        // can't be saved, so they don't go out after a later promotion (Y4).
        canEdit = false;
        pendingEnds = [];
        // The log and the snapshot are shared with the project's other tabs: only what this peer wrote goes
        // (its own log entries); other peers' edits, and what is already compacted, stay.
        const tx = idb.transaction(["kv", "log"], "readwrite");
        const cur = tx.objectStore("log").openCursor();
        cur.onsuccess = () => {
          const c = cur.result;
          if (!c) return;
          const mine = (x: LogEntry) => x.own !== null && (x.p ?? legacyPeer) === me;
          const rec = c.value as LogRecord;
          if ("b" in rec) {
            const keep = rec.b.filter((x) => !mine(x));
            if (!keep.length) c.delete(); else if (keep.length !== rec.b.length) c.update({ b: keep } satisfies LogRecord);
          } else if (mine(rec)) c.delete();
          c.continue();
        };
        // And the peer that made them: its dropped counters must not be used
        // again, so this browser's next tab starts a new one (test 2026-10-28).
        peers = peers.filter((p) => p !== me);
        const kv = tx.objectStore("kv"), all = kv.get("peers"); // as other tabs left it
        all.onsuccess = () => kv.put(((all.result as string[] | undefined) ?? []).filter((p) => p !== me), "peers");
        kv.delete(`meta:${me}`);
        syncProblem = "View only: your last changes weren’t saved. Reload to see the project.";
        changed();
      } else if (reason === R_MISSING_DEPS) {
        const vv = VersionVector.decode(body.slice(1));
        for (const p of peers) sentTo.set(p, vv.get(p as `${number}`) ?? 0);
        pushOwn();
      } else {
        console.warn("sync rejected", reason);
        syncProblem = reason === R_BAD_PEER ? "Not saving: this browser’s edits belong to another account. Reload the page."
          : reason === R_INVALID ? "Not saving: the server couldn’t read a change. Reload the page."
          : "Not saving: the server refused a change. Reload the page.";
        changed();
      }
    } else if (kind === PRESENCE) {
      const was = alone();
      presence.apply(body);
      // Someone came: they see me at once, and edits waiting for a batch go out.
      if (was && !alone()) { presence.set(me, local); sendOwn(true); }
    } else if (kind === BLOB) {
      const json = new TextDecoder().decode(body);
      for (const cb of blobListeners) cb(json);
    }
  }

  doc.subscribeLocalUpdates((bytes) => {
    const end = ownCounter();
    pendingEnds.push(end);
    persist(bytes.slice(), end).then(afterCommit);
    if (asleep) { asleep = false; connect(); sleepLater(); } // an edit while hidden (a MIDI controller): awake to save it
    changed("doc");
  });
  doc.subscribe(() => changed("doc"));
  // A song made here with nothing on this computer yet: its empty start, as the relay makes one.
  if (opts.local?.start && doc.getMap("meta").get("masterId") === undefined) opts.local.start(doc);

  const unacked = () => pendingEnds.length;
  function statusText(): string {
    const n = unacked();
    if (syncProblem) return syncProblem;
    if (!published) return "Only on this computer";
    // Short enough to show in full under the project name.
    // Offline stays said after an edit (I6): the changes wait in this browser.
    // After two failed tries the server is down rather than slow: say so, and that edits stay here (Leo 2026-10-28).
    const lost = netState === "connecting" && attempt >= 2;
    if (n > 0) return netState === "online" ? `Saving ${n} change${n === 1 ? "" : "s"}…` : `${netState === "offline" ? "Offline · " : lost ? "Can't reach Togeda · " : ""}${n} unsaved change${n === 1 ? "" : "s"}`;
    if (netState === "online") return canEdit ? "Saved" : "View only";
    return netState === "offline" ? "Offline" : lost ? "Can't reach Togeda, retrying" : "Connecting to Togeda…";
  }
  function statusState(): string {
    if (syncProblem) return "problem";
    return unacked() === 0 && netState === "online" ? "saved" : netState;
  }

  return {
    doc, me, user, undo, presence, loadMs,
    local: () => local,
    setPresence,
    colorIdx: () => colorIdx,
    canEdit: () => canEdit,
    role: () => role,
    joined: () => joined,
    net: () => netState,
    unacked, statusText, statusState, alone,
    onChange: (cb) => { listeners.push(cb); },
    onBlob: (cb) => { blobListeners.push(cb); },
    sendSlowly: (ms) => { slowMs = ms; slowUntil = performance.now() + ms; },
    flush: async () => {
      doc.commit();
      // A commit's update reaches persist() from Loro's callback; wait until the queue is idle.
      await new Promise((ok) => setTimeout(ok, 0));
      let w: Promise<void>;
      do { w = writeChain; await w; } while ((w !== writeChain || queued.length > 0) && !writeFailed);
      if (writeFailed) throw new Error("Couldn't save your last changes to this computer.");
    },
    auth: async (): Promise<Record<string, string>> => {
      const link = linkToken(opts.project);
      const h: Record<string, string> = link ? { "X-Share-Link": link } : {};
      if (opts.devUser) return { ...h, "X-Dev-User": opts.devUser };
      const t = await accessToken();
      return t ? { ...h, Authorization: `Bearer ${t}` } : h;
    },
    connect,
    take(bytes: Uint8Array) {
      const before = doc.oplogVersion();
      doc.import(bytes);
      const added = doc.export({ mode: "update", from: before });
      if (added.length) void persist(added, null);
    },
    async adoptPeers(ids: string[]) {
      const add = ids.filter((p) => p !== me && /^\d+$/.test(p));
      if (!add.length) return;
      const tx = idb.transaction("kv", "readwrite"), kv = tx.objectStore("kv");
      const nowPeers: string[] = (await req(kv.get("peers"))) ?? [];
      const nowRetired: string[] = (await req(kv.get("retired"))) ?? [];
      kv.put([...new Set([...nowPeers, ...add])], "peers");
      kv.put([...new Set([...nowRetired, ...add])], "retired");
      const nowAdopted: string[] = (await req(kv.get("adopted"))) ?? [];
      kv.put([...new Set([...nowAdopted, ...add])], "adopted");
      await done(tx);
      peers = [...new Set([...peers, ...add])];
      retired = [...new Set([...retired, ...add])];
      adopted = [...new Set([...adopted, ...add])];
      for (const p of add) if (!sentTo.has(p)) sentTo.set(p, 0);
      pushOwn();
      changed();
    },
    ownPeers: () => [...new Set([...peers, me])],
    async close() {
      stale = true; // no reconnect
      life.abort();
      clearInterval(heartbeat);
      if (retryTimer !== null) clearTimeout(retryTimer);
      if (presenceTimer !== null) clearTimeout(presenceTimer);
      if (sleepTimer !== null) clearTimeout(sleepTimer);
      if (slowTimer !== null) clearTimeout(slowTimer);
      listeners.length = 0;
      blobListeners.length = 0;
      let failure: Error | null = null;
      try {
        doc.commit();
        await new Promise((ok) => setTimeout(ok, 0));
        let w: Promise<void>;
        do { w = writeChain; await w; } while ((w !== writeChain || queued.length > 0) && !writeFailed);
        if (writeFailed) failure = new Error("Couldn't save your last changes to this computer.");
        sendOwn(true); // a batch still waiting
      } catch (e) {
        failure = e instanceof Error ? e : new Error(String(e));
      } finally {
        // The socket and the peer's lock go even when the last write didn't: another tab may need that peer.
        saveMeta(true);
        const sock = ws;
        ws = null; joined = false;
        sock?.close();
        unlock();
        // The last writes finish before IndexedDB closes.
        setTimeout(() => idb.close(), 1000);
      }
      if (failure) throw failure;
    },
  };
}

/** A read-only doc from a version snapshot (CD-71): same shape, no network. */
export async function openSnapshot<P extends { colorIdx: number }>(
  project: string, devUser: string | null, bytes: Uint8Array | ((doc: LoroDoc) => void), initial: Omit<P, "colorIdx" | "user">,
  status = "Earlier version, read-only",
): Promise<SyncClient<P>> {
  await loroReady();
  const doc = new LoroDoc();
  // Bytes of a saved version, or a doc made here (a review: ../review/doc.ts).
  if (typeof bytes === "function") bytes(doc); else doc.import(bytes);
  const local = { user: "", ...initial, colorIdx: 0 } as unknown as P;
  return {
    doc, me: "0", user: "", undo: new UndoManager(doc, {}), presence: new EphemeralStore<Record<string, P>>(30_000), loadMs: 0,
    local: () => local,
    setPresence: () => {},
    colorIdx: () => 0,
    canEdit: () => false,
    role: () => 3,
    joined: () => true,
    net: () => "online",
    unacked: () => 0,
    alone: () => true,
    statusText: () => status,
    statusState: () => "saved",
    onChange: () => {},
    onBlob: () => {},
    sendSlowly: () => {},
    flush: async () => {},
    auth: async () => {
      const link = linkToken(project);
      const h: Record<string, string> = link ? { "X-Share-Link": link } : {};
      if (devUser) return { ...h, "X-Dev-User": devUser };
      const t = await accessToken();
      return t ? { ...h, Authorization: `Bearer ${t}` } : h;
    },
    connect: () => {},
    adoptPeers: async () => {},
    take: (b) => { doc.import(b); },
    ownPeers: () => [],
    close: async () => {},
  };
}

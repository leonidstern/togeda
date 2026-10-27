// Project sync client (collab-data.md sections 2, 5, 6, 7): the Loro doc on
// the main thread, IndexedDB first, then the relay; presence over the same
// socket. Wire frames are described in services/relay/src/proto.rs.
// Shared by the sync prototype page and the arrangement view.

import { EphemeralStore, LoroDoc, UndoManager, VersionVector } from "loro-crdt/web";
import init from "loro-crdt/web/loro_wasm.js";
import wasmUrl from "loro-crdt/web/loro_wasm_bg.wasm?url";
import { accessToken, displayName, linkToken } from "../account";
import { PROTOCOL } from "../protocol";
import { needReload } from "../update";

const JOIN = 1, JOINED = 2, UPDATE = 3, ACK = 4, REJECT = 5, PRESENCE = 6, BLOB = 7;
const R_MISSING_DEPS = 2, R_UNAUTHORIZED = 5;
const CLOSE_RELOAD = 4426; // the relay is newer than this page (services/relay/src/main.rs)

export type SyncOptions = {
  project: string;
  relayUrl: string;
  devUser: string | null; // dev sign-in (relay without SUPABASE_URL)
  /** The comments doc has its own socket and no presence (CD-7). */
  doc?: "project" | "comments";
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
  /** Resolves once every edit so far is in IndexedDB (before a reload). */
  flush(): Promise<void>;
  /** Headers for the REST api: X-Dev-User in dev, else a fresh Supabase bearer token. */
  auth(): Promise<Record<string, string>>;
  connect(): void;
}

async function signIn(opts: SyncOptions): Promise<{ token: string; user: string }> {
  if (opts.devUser) return { token: "", user: opts.devUser };
  return { token: await accessToken(), user: await displayName() };
}

// ---------- IndexedDB (CD-61, CD-62) ----------

function req<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((ok, err) => { r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error); });
}
function done(tx: IDBTransaction): Promise<void> {
  return new Promise((ok, err) => { tx.oncomplete = () => ok(); tx.onerror = () => err(tx.error); tx.onabort = () => err(tx.error); });
}
type LogEntry = { u: Uint8Array; own: number | null }; // own: own counter end, for own commits
type Meta = { peer: string; ackedOwn: number; pendingEnds: number[] };

export async function openProject<P extends { colorIdx: number }>(
  opts: SyncOptions, initial: Omit<P, "colorIdx" | "user">,
): Promise<SyncClient<P>> {
  const signedIn = await signIn(opts);
  const user = signedIn.user;
  let token = signedIn.token;
  const idb: IDBDatabase = await new Promise((ok, err) => {
    const comments = opts.doc === "comments";
    const r = indexedDB.open(`daw-${opts.project}${comments ? "-comments" : ""}`, 1);
    r.onupgradeneeded = () => { r.result.createObjectStore("kv"); r.result.createObjectStore("log", { autoIncrement: true }); };
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });

  // ---------- Doc load ----------
  await init({ module_or_path: wasmUrl });
  const doc = new LoroDoc();
  const t0 = performance.now();
  let meta: Meta | undefined;
  let logCount = 0;
  {
    const tx = idb.transaction(["kv", "log"]);
    meta = await req(tx.objectStore("kv").get("meta"));
    const snap: Uint8Array | undefined = await req(tx.objectStore("kv").get("snap"));
    const log: LogEntry[] = await req(tx.objectStore("log").getAll());
    const blobs = [...(snap ? [snap] : []), ...log.map((e) => e.u)];
    if (blobs.length) doc.importBatch(blobs);
    logCount = log.length;
    if (meta) for (const e of log) if (e.own !== null) meta.pendingEnds.push(e.own);
  }
  function putMeta(tx: IDBTransaction): IDBTransaction {
    meta!.pendingEnds = meta!.pendingEnds.filter((e) => e > meta!.ackedOwn);
    tx.objectStore("kv").put({ ...meta }, "meta");
    return tx;
  }
  if (!meta) {
    // CD-55: a fresh peer per (user, project, browser profile), kept with the doc.
    const r = new BigUint64Array(1);
    crypto.getRandomValues(r);
    meta = { peer: r[0].toString(), ackedOwn: 0, pendingEnds: [] };
    await done(putMeta(idb.transaction("kv", "readwrite")));
  }
  doc.setPeerId(BigInt(meta.peer));
  const me = meta.peer as `${number}`;
  const loadMs = performance.now() - t0;

  // One write queue keeps IndexedDB order equal to commit order. Commits that
  // arrive while a write runs go into the next transaction together, so a
  // burst of edits is on disk (and sent) within a few writes.
  let writeChain: Promise<void> = Promise.resolve();
  let queued: { e: LogEntry; ok: () => void }[] = [];
  async function flush() {
    const batch = queued;
    queued = [];
    logCount += batch.length;
    if (logCount > 500) {
      const tx = idb.transaction(["kv", "log"], "readwrite");
      tx.objectStore("kv").put(doc.export({ mode: "snapshot" }), "snap");
      tx.objectStore("log").clear();
      putMeta(tx);
      logCount = 0;
      await done(tx);
    } else {
      const tx = idb.transaction("log", "readwrite");
      for (const { e } of batch) tx.objectStore("log").add(e);
      await done(tx);
    }
    for (const { ok } of batch) ok();
  }
  function persist(u: Uint8Array, own: number | null): Promise<void> {
    return new Promise((ok) => {
      queued.push({ e: { u, own }, ok });
      if (queued.length === 1) writeChain = writeChain.then(flush);
    });
  }
  const ownCounter = () => doc.oplogVersion().get(me) ?? 0;
  const undo = new UndoManager(doc, { maxUndoSteps: 200, mergeInterval: 0 });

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
  function setPresence(p: Partial<P>) {
    local = { ...local, ...p };
    if (presenceTimer !== null) return;
    const wait = Math.max(0, 33 - (performance.now() - lastPresence)); // at most 30 per second
    presenceTimer = window.setTimeout(() => {
      presenceTimer = null;
      lastPresence = performance.now();
      presence.set(me, local);
    }, wait);
  }
  const withPresence = opts.doc !== "comments";
  if (withPresence) {
    setInterval(() => presence.set(me, local), 10_000); // heartbeat
    presence.subscribeLocalUpdates((bytes) => send(PRESENCE, 0, bytes));
  }
  presence.subscribe(() => changed("presence"));

  // ---------- Network (CD-50 to CD-56, CD-65) ----------
  let ws: WebSocket | null = null;
  let joined = false;
  let netState: NetState = "connecting";
  let seq = 0;
  const inflight = new Map<number, number>(); // seq → own counter end
  let attempt = 0;
  let retryTimer: number | null = null;
  let syncProblem = "";
  let stale = false; // the relay turned this page away: no more tries until a reload
  let canEdit = true;
  let role = -1;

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
  /** `end`: the own counter at the end of `bytes`, which the server's ACK makes durable. */
  function sendOwn(bytes: Uint8Array, end: number) {
    if (!joined || bytes.length === 0) return;
    seq++;
    inflight.set(seq, end);
    send(UPDATE, seq, bytes);
  }

  function connect() {
    if (stale) return;
    if (retryTimer !== null) { clearTimeout(retryTimer); retryTimer = null; }
    if (ws || !navigator.onLine) { if (!navigator.onLine) netState = "offline"; changed(); return; }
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
      ws = null; joined = false; inflight.clear();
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
  addEventListener("online", connect);
  addEventListener("offline", () => { netState = "offline"; ws?.close(); changed(); });
  addEventListener("focus", () => { if (!ws) connect(); });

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
      meta!.ackedOwn = Math.max(meta!.ackedOwn, serverVV.get(me) ?? 0);
      await writeChain; // nothing goes out before it is on disk (CD-1)
      joined = true; attempt = 0; netState = "online"; syncProblem = "";
      local = { ...local, colorIdx };
      if (withPresence) presence.set(me, local);
      sendOwn(doc.export({ mode: "update", from: serverVV }), ownCounter());
      putMeta(idb.transaction("kv", "readwrite"));
      changed();
    } else if (kind === UPDATE) {
      doc.import(body);
      persist(body.slice(), null);
    } else if (kind === ACK) {
      const end = inflight.get(s);
      inflight.delete(s);
      if (end !== undefined && end > meta!.ackedOwn) { meta!.ackedOwn = end; putMeta(idb.transaction("kv", "readwrite")); }
      changed();
    } else if (kind === REJECT) {
      const reason = body[0];
      inflight.delete(s);
      if (reason === R_UNAUTHORIZED) { syncProblem = "No access to this project"; attempt = 5; changed(); }
      else if (reason === R_MISSING_DEPS) sendOwn(doc.export({ mode: "update", from: VersionVector.decode(body.slice(1)) }), ownCounter());
      else { console.warn("sync rejected", reason); syncProblem = "Not saving: the server refused a change. Reload the page."; changed(); }
    } else if (kind === PRESENCE) {
      presence.apply(body);
    } else if (kind === BLOB) {
      const json = new TextDecoder().decode(body);
      for (const cb of blobListeners) cb(json);
    }
  }

  doc.subscribeLocalUpdates((bytes) => {
    const end = ownCounter();
    meta!.pendingEnds.push(end);
    const copy = bytes.slice();
    persist(copy, end).then(() => sendOwn(copy, end));
    changed("doc");
  });
  doc.subscribe(() => changed("doc"));

  const unacked = () => meta!.pendingEnds.filter((e) => e > meta!.ackedOwn).length;
  function statusText(): string {
    const n = unacked();
    if (syncProblem) return syncProblem;
    // Short enough to show in full under the project name.
    // Offline stays said after an edit (I6): the changes wait in this browser.
    if (n > 0) return netState === "online" ? `Saving ${n} change${n === 1 ? "" : "s"}…` : `${netState === "offline" ? "Offline · " : ""}${n} unsaved change${n === 1 ? "" : "s"}`;
    if (netState === "online") return canEdit ? "Saved" : "View only";
    return netState === "offline" ? "Offline" : "Connecting…";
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
    unacked, statusText, statusState,
    onChange: (cb) => { listeners.push(cb); },
    onBlob: (cb) => { blobListeners.push(cb); },
    flush: async () => {
      doc.commit();
      // A commit's update reaches persist() from Loro's callback; wait until the queue is idle.
      await new Promise((ok) => setTimeout(ok, 0));
      let w: Promise<void>;
      do { w = writeChain; await w; } while (w !== writeChain || queued.length > 0);
    },
    auth: async (): Promise<Record<string, string>> => {
      const link = linkToken(opts.project);
      const h: Record<string, string> = link ? { "X-Share-Link": link } : {};
      if (opts.devUser) return { ...h, "X-Dev-User": opts.devUser };
      const t = await accessToken();
      return t ? { ...h, Authorization: `Bearer ${t}` } : h;
    },
    connect,
  };
}

/** A read-only doc from a version snapshot (CD-71): same shape, no network. */
export async function openSnapshot<P extends { colorIdx: number }>(
  project: string, devUser: string | null, bytes: Uint8Array, initial: Omit<P, "colorIdx" | "user">,
): Promise<SyncClient<P>> {
  await init({ module_or_path: wasmUrl });
  const doc = new LoroDoc();
  doc.import(bytes);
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
    statusText: () => "Earlier version, read-only",
    statusState: () => "saved",
    onChange: () => {},
    onBlob: () => {},
    flush: async () => {},
    auth: async () => {
      const link = linkToken(project);
      const h: Record<string, string> = link ? { "X-Share-Link": link } : {};
      if (devUser) return { ...h, "X-Dev-User": devUser };
      const t = await accessToken();
      return t ? { ...h, Authorization: `Bearer ${t}` } : h;
    },
    connect: () => {},
  };
}

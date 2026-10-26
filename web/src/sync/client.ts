// Project sync client (collab-data.md sections 2, 5, 6, 7): the Loro doc on
// the main thread, IndexedDB first, then the relay; presence over the same
// socket. Wire frames are described in services/relay/src/proto.rs.
// Shared by the sync prototype page and the arrangement view.

import { EphemeralStore, LoroDoc, UndoManager, VersionVector } from "loro-crdt/web";
import init from "loro-crdt/web/loro_wasm.js";
import wasmUrl from "loro-crdt/web/loro_wasm_bg.wasm?url";
import { createClient } from "@supabase/supabase-js";

const JOIN = 1, JOINED = 2, UPDATE = 3, ACK = 4, REJECT = 5, PRESENCE = 6, BLOB = 7;
const R_MISSING_DEPS = 2, R_UNAUTHORIZED = 5;

export type SyncOptions = {
  project: string;
  relayUrl: string;
  devUser: string | null; // dev sign-in (relay without SUPABASE_URL)
};

export type NetState = "connecting" | "online" | "offline";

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
  joined(): boolean;
  net(): NetState;
  unacked(): number;
  statusText(): string;
  /** "saved", "online" (unsaved changes), "connecting", "offline" or "problem". */
  statusState(): string;
  /** Called (at most once per animation frame) after any doc, presence or status change. */
  onChange(cb: () => void): void;
  /** media-jobs finished with a blob (BLOB frame JSON, for MediaPipeline.onBlobFrame). */
  onBlob(cb: (json: string) => void): void;
  /** Headers for the REST api: X-Dev-User in dev, else a fresh Supabase bearer token. */
  auth(): Promise<Record<string, string>>;
  connect(): void;
}

const supabaseUrl = import.meta.env.VITE_SUPABASE_URL as string | undefined;
const supabaseKey = import.meta.env.VITE_SUPABASE_ANON_KEY as string | undefined;
const supabase = supabaseUrl && supabaseKey ? createClient(supabaseUrl, supabaseKey) : null;

async function signIn(opts: SyncOptions): Promise<{ token: string; user: string }> {
  if (opts.devUser || !supabase) return { token: "", user: opts.devUser ?? "guest" };
  const { data } = await supabase.auth.getSession();
  return { token: data.session?.access_token ?? "", user: data.session?.user.email ?? "guest" };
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
  const { token, user } = await signIn(opts);
  const idb: IDBDatabase = await new Promise((ok, err) => {
    const r = indexedDB.open(`daw-${opts.project}`, 1);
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

  // One write queue keeps IndexedDB order equal to commit order.
  let writeChain: Promise<void> = Promise.resolve();
  function persist(u: Uint8Array, own: number | null): Promise<void> {
    writeChain = writeChain.then(async () => {
      logCount++;
      if (logCount > 500) {
        const tx = idb.transaction(["kv", "log"], "readwrite");
        tx.objectStore("kv").put(doc.export({ mode: "snapshot" }), "snap");
        tx.objectStore("log").clear();
        putMeta(tx);
        logCount = 0;
        await done(tx);
      } else {
        const tx = idb.transaction("log", "readwrite");
        tx.objectStore("log").add({ u, own } satisfies LogEntry);
        await done(tx);
      }
    });
    return writeChain;
  }
  const ownCounter = () => doc.oplogVersion().get(me) ?? 0;
  const undo = new UndoManager(doc, { maxUndoSteps: 200, mergeInterval: 0 });

  // ---------- Change notification ----------
  const listeners: (() => void)[] = [];
  const blobListeners: ((json: string) => void)[] = [];
  let rafPending = false;
  function changed() {
    if (rafPending) return;
    rafPending = true;
    requestAnimationFrame(() => { rafPending = false; for (const cb of listeners) cb(); });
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
  setInterval(() => presence.set(me, local), 10_000); // heartbeat
  presence.subscribeLocalUpdates((bytes) => send(PRESENCE, 0, bytes));
  presence.subscribe(() => changed());

  // ---------- Network (CD-50 to CD-56, CD-65) ----------
  let ws: WebSocket | null = null;
  let joined = false;
  let netState: NetState = "connecting";
  let seq = 0;
  const inflight = new Map<number, number>(); // seq → own counter end
  let attempt = 0;
  let retryTimer: number | null = null;
  let syncProblem = "";
  let canEdit = true;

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
  function sendOwn(bytes: Uint8Array) {
    if (!joined || bytes.length === 0) return;
    seq++;
    inflight.set(seq, ownCounter());
    send(UPDATE, seq, bytes);
  }

  function connect() {
    if (retryTimer !== null) { clearTimeout(retryTimer); retryTimer = null; }
    if (ws || !navigator.onLine) { if (!navigator.onLine) netState = "offline"; changed(); return; }
    netState = "connecting";
    const dev = opts.devUser ? `&dev_user=${encodeURIComponent(opts.devUser)}` : "";
    const sock = new WebSocket(`${opts.relayUrl}?project=${encodeURIComponent(opts.project)}&key=${me}${dev}`);
    sock.binaryType = "arraybuffer";
    ws = sock;
    sock.onopen = () => {
      const t = new TextEncoder().encode(token);
      const vv = doc.oplogVersion().encode();
      const body = new Uint8Array(2 + t.length + vv.length);
      new DataView(body.buffer).setUint16(0, t.length);
      body.set(t, 2);
      body.set(vv, 2 + t.length);
      sock.send(frame(JOIN, 0, body));
    };
    sock.onmessage = (ev) => onFrame(new Uint8Array(ev.data as ArrayBuffer));
    sock.onclose = () => {
      if (ws !== sock) return;
      ws = null; joined = false; inflight.clear();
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
      canEdit = body[0] <= 1; // owner or editor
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
      presence.set(me, local);
      sendOwn(doc.export({ mode: "update", from: serverVV }));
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
      else if (reason === R_MISSING_DEPS) sendOwn(doc.export({ mode: "update", from: VersionVector.decode(body.slice(1)) }));
      else { syncProblem = `Sync problem (${reason})`; changed(); }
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
    persist(copy, end).then(() => sendOwn(copy));
    changed();
  });
  doc.subscribe(() => changed());

  const unacked = () => meta!.pendingEnds.filter((e) => e > meta!.ackedOwn).length;
  function statusText(): string {
    const n = unacked();
    if (syncProblem) return syncProblem;
    if (n > 0) return `${n} change${n === 1 ? "" : "s"} only on this device${netState === "online" ? " · Saving…" : ""}`;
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
    joined: () => joined,
    net: () => netState,
    unacked, statusText, statusState,
    onChange: (cb) => { listeners.push(cb); },
    onBlob: (cb) => { blobListeners.push(cb); },
    auth: async (): Promise<Record<string, string>> => {
      if (opts.devUser) return { "X-Dev-User": opts.devUser };
      const t = (await signIn(opts)).token;
      return t ? { Authorization: `Bearer ${t}` } : {};
    },
    connect,
  };
}

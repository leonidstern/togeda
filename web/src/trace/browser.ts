// The trace's browser side (issue #218): what any web app gets without
// writing a line, plus the last-session store. Like trace.ts, nothing here
// imports from a Togeda page.
//
// - browserEnv(): browser, OS, screen, cores: no ids, nothing personal.
// - watchErrors(): script errors and rejections nobody caught, with the top
//   stack frames; watchSlow(): the page frozen 200 ms or more (Chromium).
// - SessionStore: every event also goes to IndexedDB, per project, so "my
//   last session" survives a reload or a crash. A session runs from opening
//   the project until 30 minutes without an event; sessions older than 7
//   days are deleted. Writes are batched every 2 s, off the hot path. It
//   never leaves the browser unless the person ticks "Include my last
//   session" and presses Send.

import { frames, type Env, type Ev, type Trace } from "./trace";

export function browserEnv(): Env {
  const ua = navigator.userAgent;
  const pick = (re: RegExp) => ua.match(re)?.[1];
  const browser = pick(/Edg\/(\d+)/) ? `Edge ${pick(/Edg\/(\d+)/)}` : pick(/Firefox\/(\d+)/) ? `Firefox ${pick(/Firefox\/(\d+)/)}`
    : pick(/Chrome\/(\d+)/) ? `Chrome ${pick(/Chrome\/(\d+)/)}` : pick(/Version\/([\d.]+).*Safari/) ? `Safari ${pick(/Version\/([\d.]+).*Safari/)}` : "other";
  const touch = navigator.maxTouchPoints > 1;
  const os = /iPhone/.test(ua) ? "iPhone" : /iPad/.test(ua) || (/Macintosh/.test(ua) && touch) ? "iPad" : /Mac OS X/.test(ua) ? "macOS"
    : /Windows/.test(ua) ? "Windows" : /Android/.test(ua) ? "Android" : /Linux/.test(ua) ? "Linux" : "other";
  const env: Env = {
    browser, os, touch,
    screen: `${screen.width}x${screen.height}`, window: `${innerWidth}x${innerHeight}`, dpr: devicePixelRatio,
    cores: navigator.hardwareConcurrency || 0, lang: navigator.language, online: navigator.onLine,
    webgpu: "gpu" in navigator, isolated: crossOriginIsolated,
  };
  const mem = (navigator as Navigator & { deviceMemory?: number }).deviceMemory;
  if (mem) env.memoryGB = mem;
  return env;
}

/** Errors nobody caught: message and the top frames. The same message within a second counts once. */
export function watchErrors(t: Trace): () => void {
  let last = "", at = 0;
  const note = (msg: string, stack?: string) => {
    if (/^ResizeObserver loop/.test(msg)) return; // the browser's own, harmless
    const now = Date.now();
    if (msg === last && now - at < 1000) return;
    last = msg; at = now;
    t.event("error", { msg: msg.slice(0, 300), at: frames(stack, 5) });
  };
  const onError = (e: ErrorEvent) => note(e.message || String(e.error), (e.error as Error | undefined)?.stack);
  const onReject = (e: PromiseRejectionEvent) => {
    const r = e.reason as unknown;
    note(r instanceof Error ? `${r.name}: ${r.message}` : `Unhandled rejection: ${String(r)}`, r instanceof Error ? r.stack : undefined);
  };
  addEventListener("error", onError);
  addEventListener("unhandledrejection", onReject);
  return () => { removeEventListener("error", onError); removeEventListener("unhandledrejection", onReject); };
}

/** The page frozen 200 ms or more (long tasks; Chromium only, elsewhere nothing). */
export function watchSlow(t: Trace, minMs = 200): () => void {
  if (typeof PerformanceObserver === "undefined" || !PerformanceObserver.supportedEntryTypes?.includes("longtask")) return () => {};
  const po = new PerformanceObserver((list) => {
    for (const e of list.getEntries()) if (e.duration >= minMs) t.event("slow", { ms: Math.round(e.duration) }, Math.round(performance.timeOrigin + e.startTime));
  });
  po.observe({ type: "longtask", buffered: false });
  return () => po.disconnect();
}

// ---------- The last-session store ----------

export type SessionInfo = { id: string; project: string; from: number; to: number; n: number };

const DB = "togeda-trace";
const IDLE_MS = 30 * 60_000;
const KEEP_MS = 7 * 24 * 3600_000;
const FLUSH_MS = 2000;
const MAX_PER_SESSION = 20_000;

let dbp: Promise<IDBDatabase | null> | null = null;
function open(): Promise<IDBDatabase | null> {
  dbp ??= new Promise((resolve) => {
    try {
      const r = indexedDB.open(DB, 1);
      r.onupgradeneeded = () => {
        const db = r.result;
        db.createObjectStore("events", { autoIncrement: true }).createIndex("s", "s");
        db.createObjectStore("sessions", { keyPath: "id" }).createIndex("project", "project");
      };
      r.onsuccess = () => resolve(r.result);
      r.onerror = () => resolve(null); // a private window: no store, the rest works
    } catch { resolve(null); }
  });
  return dbp;
}
const done = (tx: IDBTransaction) => new Promise<void>((res, rej) => { tx.oncomplete = () => res(); tx.onerror = tx.onabort = () => rej(tx.error); });
const req = <T>(r: IDBRequest<T>) => new Promise<T>((res, rej) => { r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });

export class SessionStore {
  private queue: Ev[] = [];
  private timer: ReturnType<typeof setTimeout> | null = null;
  private cur: SessionInfo;
  private stopped = false;

  constructor(readonly project: string, now = Date.now()) {
    this.cur = this.fresh(now);
    void this.prune(now);
    addEventListener("pagehide", this.flushNow);
  }

  private fresh(now: number): SessionInfo {
    return { id: `${now.toString(36)}-${Math.random().toString(36).slice(2, 8)}`, project: this.project, from: now, to: now, n: 0 };
  }

  /** The session events go to now. */
  get current(): SessionInfo { return this.cur; }

  add(e: Ev) {
    if (this.stopped) return;
    if (this.cur.n > 0 && e.t - this.cur.to > IDLE_MS) { void this.flush(); this.cur = this.fresh(e.t); }
    if (this.cur.n >= MAX_PER_SESSION) return; // a runaway loop mustn't fill the disk
    this.cur.n++;
    this.cur.to = Math.max(this.cur.to, e.t);
    this.queue.push(e);
    this.timer ??= setTimeout(this.flushNow, FLUSH_MS);
  }

  private flushNow = () => { void this.flush(); };

  /** Writes what's queued, in one transaction. */
  async flush(): Promise<void> {
    if (this.timer !== null) { clearTimeout(this.timer); this.timer = null; }
    if (!this.queue.length) return;
    const evs = this.queue, s = { ...this.cur };
    this.queue = [];
    const db = await open();
    if (!db) return;
    try {
      const tx = db.transaction(["events", "sessions"], "readwrite");
      const store = tx.objectStore("events");
      for (const e of evs) store.add({ s: s.id, t: e.t, k: e.k, d: e.d });
      tx.objectStore("sessions").put(s);
      await done(tx);
    } catch { /* full or blocked: the in-memory trace still works */ }
  }

  /** This project's sessions in this browser, newest first. */
  async sessions(): Promise<SessionInfo[]> {
    await this.flush();
    const db = await open();
    if (!db) return this.cur.n ? [this.cur] : [];
    try {
      const all = await req(db.transaction("sessions").objectStore("sessions").index("project").getAll(this.project)) as SessionInfo[];
      return all.filter((x) => x.n > 0).sort((a, b) => b.from - a.from);
    } catch { return []; }
  }

  /** A session's events, oldest first. */
  async events(id: string): Promise<Ev[]> {
    await this.flush();
    const db = await open();
    if (!db) return [];
    try {
      const rows = await req(db.transaction("events").objectStore("events").index("s").getAll(id)) as (Ev & { s: string })[];
      return rows.map(({ t, k, d }) => ({ t, k, d }));
    } catch { return []; }
  }

  /** Deletes sessions (any project) that ended over 7 days ago. */
  async prune(now = Date.now()): Promise<number> {
    const db = await open();
    if (!db) return 0;
    try {
      const old = (await req(db.transaction("sessions").objectStore("sessions").getAll()) as SessionInfo[]).filter((x) => now - x.to > KEEP_MS);
      for (const x of old) {
        const tx = db.transaction(["events", "sessions"], "readwrite");
        const keys = await req(tx.objectStore("events").index("s").getAllKeys(x.id));
        for (const k of keys) tx.objectStore("events").delete(k);
        tx.objectStore("sessions").delete(x.id);
        await done(tx);
      }
      return old.length;
    } catch { return 0; }
  }

  /** Another project opens in this page: write what's left and stop. */
  stop() {
    void this.flush();
    this.stopped = true;
    removeEventListener("pagehide", this.flushNow);
  }
}

/** "2 h 14 min", "6 min", "under a minute". */
export function lengthText(ms: number): string {
  const min = Math.round(ms / 60_000);
  if (min < 1) return "under a minute";
  const h = Math.floor(min / 60), m = min % 60;
  return h ? `${h} h${m ? ` ${m} min` : ""}` : `${m} min`;
}

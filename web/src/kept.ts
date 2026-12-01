// A small key-value store for what a page keeps between visits to work with no network (Togeda for Mac, plan item
// 11): the person's presets, their bodies and settings, voice notes, local versions, files waiting to open, and the
// api calls waiting to go (./outbox.ts, keys "outbox:<id>"). Reads give null when there's nothing or storage is
// blocked; writes never throw.
//
// In the Togeda window on a Mac the app keeps it (bridge/src/core/KeptStore.h; Leo 2026-12-01, "removing webview"),
// so the native editor finds the same presets and waiting calls: values go as JSON with bytes as {"$bytes": base64}
// and a Blob as {"$blob": base64, "type"}. The first time, what the page had in IndexedDB is copied over once
// (`MOVED`). Everywhere else it is IndexedDB.

import { keptGet, keptList, keptPut } from "./app";
import { appKeeps, appState } from "./appState";
import { fromBase64, toBase64 } from "./bytes";

/** Set once IndexedDB's store was copied to the app. */
const MOVED = "togeda.keptMoved";

let dbp: Promise<IDBDatabase> | null = null;
function db(): Promise<IDBDatabase> {
  dbp ??= new Promise((ok, err) => {
    const r = indexedDB.open("togeda-kept", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("kv");
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
  return dbp;
}

async function encode(v: unknown): Promise<unknown> {
  if (v instanceof Uint8Array) return { $bytes: toBase64(v) };
  if (v instanceof ArrayBuffer) return { $bytes: toBase64(new Uint8Array(v)) };
  if (typeof Blob !== "undefined" && v instanceof Blob) return { $blob: toBase64(new Uint8Array(await v.arrayBuffer())), type: v.type };
  if (Array.isArray(v)) return Promise.all(v.map(encode));
  if (v && typeof v === "object") {
    const out: Record<string, unknown> = {};
    for (const [k, x] of Object.entries(v)) if (x !== undefined) out[k] = await encode(x);
    return out;
  }
  return v;
}

function decode(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(decode);
  if (v && typeof v === "object") {
    const o = v as Record<string, unknown>;
    if (typeof o.$bytes === "string") return fromBase64(o.$bytes);
    if (typeof o.$blob === "string") return new Blob([fromBase64(o.$blob) as BlobPart], { type: typeof o.type === "string" ? o.type : "" });
    const out: Record<string, unknown> = {};
    for (const [k, x] of Object.entries(o)) out[k] = decode(x);
    return out;
  }
  return v;
}

async function idbAll(): Promise<[string, unknown][]> {
  const store = (await db()).transaction("kv").objectStore("kv");
  const [keys, values] = await Promise.all([
    new Promise<IDBValidKey[]>((ok, err) => { const r = store.getAllKeys(); r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error); }),
    new Promise<unknown[]>((ok, err) => { const r = store.getAll(); r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error); }),
  ]);
  return keys.map((k, i) => [String(k), values[i]]);
}

/** The app keeps it: what IndexedDB had goes over first, once. */
const toApp: Promise<boolean> = (async () => {
  if (!appKeeps) return false;
  if (appState.getItem(MOVED)) return true;
  try {
    for (const [k, v] of await idbAll()) if (v !== null && v !== undefined) await keptPut(k, JSON.stringify(await encode(v)));
  } catch { /* nothing kept here, or storage blocked */ }
  appState.setItem(MOVED, "1");
  return true;
})();

export async function getKept<T>(key: string): Promise<T | null> {
  try {
    if (await toApp) {
      const json = await keptGet(key);
      return json === null ? null : (decode(JSON.parse(json)) as T | null);
    }
    const tx = (await db()).transaction("kv");
    return await new Promise<T | null>((ok, err) => {
      const r = tx.objectStore("kv").get(key);
      r.onsuccess = () => ok((r.result as T | undefined) ?? null);
      r.onerror = () => err(r.error);
    });
  } catch { return null; }
}

/** Sets a key; null removes it. */
export async function putKept(key: string, value: unknown): Promise<void> {
  try {
    if (await toApp) {
      await keptPut(key, value === null || value === undefined ? null : JSON.stringify(await encode(value)));
      return;
    }
    const tx = (await db()).transaction("kv", "readwrite");
    if (value === null || value === undefined) tx.objectStore("kv").delete(key);
    else tx.objectStore("kv").put(value, key);
    await new Promise<void>((ok, err) => { tx.oncomplete = () => ok(); tx.onerror = () => err(tx.error); });
  } catch { /* storage blocked: only this visit has it */ }
}

/** Every key that starts with `prefix` and its value, by key. */
export async function listKept<T>(prefix: string): Promise<[string, T][]> {
  try {
    if (await toApp) return (await keptList(prefix)).map(([k, json]) => [k, decode(JSON.parse(json)) as T]);
    return (await idbAll()).filter(([k]) => k.startsWith(prefix)).sort((a, b) => (a[0] < b[0] ? -1 : 1)) as [string, T][];
  } catch { return []; }
}

// A small key-value store for what a page keeps between visits to work with no network (Togeda for Mac, plan item
// 11): the person's presets, their bodies and settings, voice notes, local versions, files waiting to open, and the
// api calls waiting to go (./outbox.ts, keys "outbox:<id>"). Reads give null when there's nothing or storage is
// blocked; writes never throw.
//
// It is IndexedDB (the Togeda window's app kept it while the Mac app was a web view; that window is gone).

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


async function idbAll(): Promise<[string, unknown][]> {
  const store = (await db()).transaction("kv").objectStore("kv");
  const [keys, values] = await Promise.all([
    new Promise<IDBValidKey[]>((ok, err) => { const r = store.getAllKeys(); r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error); }),
    new Promise<unknown[]>((ok, err) => { const r = store.getAll(); r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error); }),
  ]);
  return keys.map((k, i) => [String(k), values[i]]);
}


export async function getKept<T>(key: string): Promise<T | null> {
  try {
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
    const tx = (await db()).transaction("kv", "readwrite");
    if (value === null || value === undefined) tx.objectStore("kv").delete(key);
    else tx.objectStore("kv").put(value, key);
    await new Promise<void>((ok, err) => { tx.oncomplete = () => ok(); tx.onerror = () => err(tx.error); });
  } catch { /* storage blocked: only this visit has it */ }
}

/** Every key that starts with `prefix` and its value, by key. */
export async function listKept<T>(prefix: string): Promise<[string, T][]> {
  try {
    return (await idbAll()).filter(([k]) => k.startsWith(prefix)).sort((a, b) => (a[0] < b[0] ? -1 : 1)) as [string, T][];
  } catch { return []; }
}

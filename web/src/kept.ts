// A small key-value store in IndexedDB for what a page keeps between visits
// to work with no network (Togeda for Mac, plan item 11): the person's
// presets, their bodies and settings. Reads give null when there's nothing
// or storage is blocked; writes never throw.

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

export async function putKept(key: string, value: unknown): Promise<void> {
  try {
    const tx = (await db()).transaction("kv", "readwrite");
    tx.objectStore("kv").put(value, key);
    await new Promise<void>((ok, err) => { tx.oncomplete = () => ok(); tx.onerror = () => err(tx.error); });
  } catch { /* storage blocked: only this visit has it */ }
}

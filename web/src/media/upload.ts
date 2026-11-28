// Uploads to the media edge (CD-78): one PUT up to 16 MiB, else 8 MiB parts,
// 4 in parallel. The multipart id and finished parts are kept in IndexedDB,
// so a reloaded tab resumes from the last part (kept 7 days, like the
// server's upload session).

export interface UploadAnswer {
  action: "upload";
  upload: string;
  token: string;
  size: number;
  multipart: boolean;
  partSize: number;
}

type Resume = { mpu: string; parts: Record<number, string>; at: number };

const RESUME_DAYS = 7;
let dbPromise: Promise<IDBDatabase> | null = null;

function db(): Promise<IDBDatabase> {
  dbPromise ??= new Promise((ok, err) => {
    const r = indexedDB.open("daw-media", 1);
    r.onupgradeneeded = () => {
      r.result.createObjectStore("mpu");
      r.result.createObjectStore("pending");
    };
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
  return dbPromise;
}

export async function idb<T>(store: string, mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest): Promise<T> {
  const d = await db();
  return new Promise((ok, err) => {
    // Done when the transaction commits, not when the request succeeds: a commit can still abort (quota).
    const tx = d.transaction(store, mode);
    const r = f(tx.objectStore(store));
    tx.oncomplete = () => ok(r.result as T);
    tx.onabort = () => err(tx.error ?? r.error ?? new Error("IndexedDB transaction aborted"));
  });
}

async function retry<T>(f: () => Promise<T>, tries = 5): Promise<T> {
  for (let i = 0; ; i++) {
    try {
      return await f();
    } catch (e) {
      if (i + 1 >= tries || (e as { fatal?: boolean }).fatal) throw e;
      await new Promise((r) => setTimeout(r, 1000 * 2 ** i));
    }
  }
}

async function send(url: string, init: RequestInit): Promise<Response> {
  const res = await fetch(url, init);
  if (res.ok) return res;
  const err = Object.assign(new Error(`${init.method} ${new URL(url).pathname}: ${res.status}`), { status: res.status, fatal: false });
  // 4xx other than 408/429 will not get better by retrying.
  if (res.status >= 400 && res.status < 500 && res.status !== 408 && res.status !== 429) {
    err.fatal = true;
  }
  throw err;
}

/** The edge keeps a staged file once (409 after that): an earlier try, whose answer got lost, already sent it. */
const already = (e: unknown) => (e as { status?: number }).status === 409;

export async function uploadBlob(
  edge: string,
  blob: Blob,
  a: UploadAnswer,
  onProgress: (done: number) => void,
): Promise<void> {
  const base = `${edge}/upload/${a.upload}`;
  const headers = { "X-Upload-Token": a.token, "Content-Type": "application/octet-stream" };
  if (!a.multipart) {
    await retry(() => send(base, { method: "PUT", headers, body: blob })).catch((e: unknown) => { if (!already(e)) throw e; });
    onProgress(1);
    return;
  }

  let state = await idb<Resume | undefined>("mpu", "readonly", (s) => s.get(a.upload));
  if (!state || Date.now() - state.at > RESUME_DAYS * 86400e3) {
    const r = await retry(() => send(`${base}/mpu`, { method: "POST", headers })).catch((e: unknown) => { if (already(e)) return null; throw e; });
    if (!r) { onProgress(1); return; }
    state = { mpu: ((await r.json()) as { mpu: string }).mpu, parts: {}, at: Date.now() };
    await idb("mpu", "readwrite", (s) => s.put(state, a.upload));
  }
  const s = state;
  const count = Math.ceil(blob.size / a.partSize);
  const todo = Array.from({ length: count }, (_, i) => i + 1).filter((n) => !s.parts[n]);
  let done = count - todo.length;
  onProgress(done / count);
  let stopped = false;
  const worker = async () => {
    try {
      for (let n = todo.shift(); n !== undefined && !stopped; n = todo.shift()) {
        const part = n;
        const body = blob.slice((part - 1) * a.partSize, part * a.partSize);
        const r = await retry(() =>
          send(`${base}/mpu/${encodeURIComponent(s.mpu)}/${part}`, { method: "PUT", headers, body }),
        );
        s.parts[part] = ((await r.json()) as { etag: string }).etag;
        await idb("mpu", "readwrite", (st) => st.put(s, a.upload));
        onProgress(++done / count);
      }
    } catch (e) {
      stopped = true; // no worker takes another part after the first terminal error
      throw e;
    }
  };
  // Every worker has finished (or stopped) before a failed attempt returns, so none is left saving resume state.
  const ended = await Promise.allSettled([worker(), worker(), worker(), worker()]);
  const failed = ended.find((r): r is PromiseRejectedResult => r.status === "rejected");
  if (failed) throw failed.reason;
  const parts = Object.entries(s.parts).map(([part, etag]) => ({ part: Number(part), etag }));
  await retry(() =>
    send(`${base}/mpu/${encodeURIComponent(s.mpu)}/complete`, {
      method: "POST",
      headers: { ...headers, "Content-Type": "application/json" },
      body: JSON.stringify({ parts }),
    }),
  ).catch((e: unknown) => { if (!already(e)) throw e; });
  await idb("mpu", "readwrite", (st) => st.delete(a.upload));
}

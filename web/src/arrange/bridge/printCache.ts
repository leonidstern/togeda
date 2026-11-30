// Print cache in the page (Leo 2026-11-29, "do recs" 1 and 2 on the speed page): a plug-in chain's print is kept
// in the browser's own files (OPFS `print-cache/`) by everything that makes it: the chain as it plays now
// (plug-ins, settings read from the plug-in, kept values, automation, bypass), the time it starts, its tempo and
// signature, its length, its dry input's samples and an instrument's notes. Export, Commit Track and Render with
// Plug-in all render through BridgeClient.render, so an unchanged chain prints once for all of them. As the
// headless print cache (togeda.ts printPlugins): newest 2 GB; outboard gear is never kept (it plays in real time).
// In the Togeda window the prints the app makes itself (../nativeExport.ts) are kept by the app instead, on disk in
// the project folder's Print Cache (bridge core/NativeExport.h), by printKeyOf's chain key and what went in.

const DIR = "print-cache";
const MAX_BYTES = 2 * 1024 ** 3;
/** Hashed in slices this big, then the slices' digests (SubtleCrypto has no streaming digest). */
const SLICE = 1 << 20;

const enc = new TextEncoder();
const hex = (b: ArrayBuffer) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");

/** Every print made fresh, none kept (localStorage `togeda.freshPrints`, as TOGEDA_FRESH_PRINTS): the app's too. */
export function freshPrints(): boolean {
  try { return localStorage.getItem("togeda.freshPrints") === "1"; } catch { return false; } // no storage: cache on
}

async function dir(): Promise<FileSystemDirectoryHandle | null> {
  if (freshPrints()) return null;
  try { return await (await navigator.storage.getDirectory()).getDirectoryHandle(DIR, { create: true }); } catch { return null; }
}

/** A print's key: the chain's description, then the input's samples and the events, as bytes. */
export async function printKey(what: unknown, parts: (Float32Array | Uint8Array)[]): Promise<string | null> {
  if (!crypto?.subtle) return null;
  const digests: ArrayBuffer[] = [await crypto.subtle.digest("SHA-256", enc.encode(JSON.stringify(what)))];
  for (const p of parts) {
    const bytes = new Uint8Array(p.buffer, p.byteOffset, p.byteLength);
    for (let i = 0; i < bytes.length; i += SLICE) digests.push(await crypto.subtle.digest("SHA-256", bytes.slice(i, i + SLICE)));
    digests.push(await crypto.subtle.digest("SHA-256", enc.encode(`|${bytes.length}`)));
  }
  const all = new Uint8Array(digests.length * 32);
  digests.forEach((d, i) => all.set(new Uint8Array(d), i * 32));
  return hex(await crypto.subtle.digest("SHA-256", all));
}

/** A kept print: its latency and the audio, planar (left `frames`, then right). */
export async function readPrint(key: string, frames: number): Promise<{ latency: number; audio: Float32Array } | null> {
  const d = await dir();
  if (!d) return null;
  try {
    const f = await (await d.getFileHandle(`${key}.f32`)).getFile();
    if (f.size !== (1 + frames * 2) * 4) return null;
    const all = new Float32Array(await f.arrayBuffer());
    return { latency: all[0], audio: all.subarray(1) };
  } catch { return null; }
}

/** Keeps a print (latency first, then the planar audio); trims the cache to its newest 2 GB. Never throws. */
export async function keepPrint(key: string, latency: number, audio: Float32Array): Promise<void> {
  const d = await dir();
  if (!d) return;
  try {
    const fh = await d.getFileHandle(`${key}.f32`, { create: true });
    if (!("createWritable" in fh)) { await d.removeEntry(`${key}.f32`).catch(() => {}); return; }
    const w = await fh.createWritable();
    try {
      await w.write(new Float32Array([latency]));
      await w.write(audio);
      await w.close();
    } catch (e) { await w.abort().catch(() => {}); await d.removeEntry(`${key}.f32`).catch(() => {}); throw e; }
    const files: { name: string; t: number; b: number }[] = [];
    for await (const [name, h] of (d as unknown as { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries()) {
      if (h.kind !== "file") continue;
      const f = await (h as FileSystemFileHandle).getFile();
      files.push({ name, t: f.lastModified, b: f.size });
    }
    files.sort((x, y) => y.t - x.t);
    let sum = 0;
    for (const x of files) { sum += x.b; if (sum > MAX_BYTES) await d.removeEntry(x.name).catch(() => {}); }
  } catch { /* not kept: a full disk, a browser without writable files */ }
}

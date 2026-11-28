// Reads a .dawproject container (a ZIP) straight from the File: only the
// central directory is read up front, and each entry is sliced out when it is
// needed, so a project with a gigabyte of audio never sits in memory. Stored
// entries are plain Blob slices; deflated ones go through the browser's
// DecompressionStream. ZIP64 archives (over 4 GB) are supported.

import { crc32 } from "../zipwrite";

export type ZipEntry = { name: string; method: number; csize: number; usize: number; local: number; crc: number };

/** How much one entry may expand to (the bytes actually produced, not the size it declares): project.xml and other metadata, plug-in settings, audio. */
export const LIMIT_META = 64 * 2 ** 20, LIMIT_PRESET = 16 * 2 ** 20, LIMIT_MEDIA = 4 * 2 ** 30;

const u16 = (v: DataView, o: number) => v.getUint16(o, true);
const u32 = (v: DataView, o: number) => v.getUint32(o, true);
const u64 = (v: DataView, o: number) => Number(v.getBigUint64(o, true));

async function bytes(blob: Blob, start: number, end: number): Promise<DataView> {
  return new DataView(await blob.slice(start, end).arrayBuffer());
}

/** Normalises a path inside the archive or in project.xml for lookups. */
export function normPath(p: string): string {
  return p.replace(/\\/g, "/").replace(/^(\.\/)+/, "").replace(/^\/+/, "");
}

export class Zip {
  private constructor(private blob: Blob, readonly entries: Map<string, ZipEntry>) {}

  static async open(blob: Blob): Promise<Zip> {
    // End of central directory: the last 22 bytes plus up to 64 KiB of comment.
    const tailStart = Math.max(0, blob.size - 22 - 65535);
    const tail = await bytes(blob, tailStart, blob.size);
    let eocd = -1;
    for (let i = tail.byteLength - 22; i >= 0; i--) if (u32(tail, i) === 0x06054b50) { eocd = i; break; }
    if (eocd < 0) throw new Error("not a ZIP file");
    let count = u16(tail, eocd + 10);
    let cdSize = u32(tail, eocd + 12);
    let cdStart = u32(tail, eocd + 16);
    if (cdStart === 0xffffffff || count === 0xffff || cdSize === 0xffffffff) {
      // ZIP64: the locator sits just before the end record.
      const loc = eocd - 20;
      if (loc < 0 || u32(tail, loc) !== 0x07064b50) throw new Error("broken ZIP64 archive");
      const rec = await bytes(blob, u64(tail, loc + 8), u64(tail, loc + 8) + 56);
      if (u32(rec, 0) !== 0x06064b50) throw new Error("broken ZIP64 archive");
      count = u64(rec, 32);
      cdSize = u64(rec, 40);
      cdStart = u64(rec, 48);
    }
    const cd = await bytes(blob, cdStart, cdStart + cdSize);
    const utf8 = new TextDecoder();
    const entries = new Map<string, ZipEntry>();
    for (let at = 0, k = 0; k < count && at + 46 <= cd.byteLength; k++) {
      if (u32(cd, at) !== 0x02014b50) throw new Error("broken ZIP directory");
      const method = u16(cd, at + 10);
      const crc = u32(cd, at + 16);
      let csize = u32(cd, at + 20), usize = u32(cd, at + 24), local = u32(cd, at + 42);
      const nameLen = u16(cd, at + 28), extraLen = u16(cd, at + 30), commentLen = u16(cd, at + 32);
      const name = utf8.decode(new Uint8Array(cd.buffer, cd.byteOffset + at + 46, nameLen));
      // ZIP64 extra field: the 64-bit values, in this order, for those set to all ones.
      for (let e = at + 46 + nameLen; e + 4 <= at + 46 + nameLen + extraLen;) {
        const id = u16(cd, e), len = u16(cd, e + 2);
        if (id === 0x0001) {
          let p = e + 4;
          if (usize === 0xffffffff) { usize = u64(cd, p); p += 8; }
          if (csize === 0xffffffff) { csize = u64(cd, p); p += 8; }
          if (local === 0xffffffff) { local = u64(cd, p); }
        }
        e += 4 + len;
      }
      if (!name.endsWith("/")) entries.set(normPath(name), { name, method, csize, usize, local, crc });
      at += 46 + nameLen + extraLen + commentLen;
    }
    return new Zip(blob, entries);
  }

  /** Finds an entry by path, ignoring case when there is no exact match. */
  find(path: string): ZipEntry | undefined {
    const p = normPath(path);
    const hit = this.entries.get(p);
    if (hit) return hit;
    const lower = p.toLowerCase();
    for (const [k, e] of this.entries) if (k.toLowerCase() === lower) return e;
    return undefined;
  }

  /**
   * An entry's contents, checked against the CRC the archive holds for it (a damaged entry throws, it isn't
   * imported as good). `limit` caps what it may expand to: a deflated entry is cut off the moment its output
   * passes the cap (or the size it declared). A stored entry is a lazy slice of the file, read once to check it.
   */
  async read(e: ZipEntry, limit = LIMIT_MEDIA): Promise<Blob> {
    // Stored (uncompressed) media can't expand past the file it sits in, so it has no cap: a big ZIP64 project's audio
    // opens (Leo 2026-11-28, "do recs"). Deflated media and the smaller limits for presets and metadata stay.
    if (e.method === 0 && limit === LIMIT_MEDIA) limit = Math.max(limit, e.csize);
    if (e.usize > limit) throw new Error(`${e.name}: too large to open here`);
    const head = await bytes(this.blob, e.local, e.local + 30);
    if (u32(head, 0) !== 0x04034b50) throw new Error(`broken ZIP entry ${e.name}`);
    const start = e.local + 30 + u16(head, 26) + u16(head, 28);
    const raw = this.blob.slice(start, start + e.csize);
    if (e.method !== 0 && e.method !== 8) throw new Error(`${e.name}: unsupported ZIP compression (${e.method})`);
    const damaged = () => new Error(`${e.name}: damaged (its checksum doesn't match)`);
    const reader = (e.method === 0 ? raw.stream() : raw.stream().pipeThrough(new DecompressionStream("deflate-raw"))).getReader();
    const cap = Math.min(limit, e.usize), chunks: Uint8Array[] = [];
    let total = 0, crc = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.length;
      if (total > cap) { await reader.cancel().catch(() => {}); throw new Error(`${e.name}: larger than it says, so it wasn't opened`); }
      crc = crc32(value, crc);
      if (e.method === 8) chunks.push(value); // a stored entry stays a slice of the file
    }
    if (crc !== e.crc) throw damaged();
    return e.method === 0 ? raw : new Blob(chunks as BlobPart[]);
  }

  async text(e: ZipEntry): Promise<string> {
    return (await this.read(e, LIMIT_META)).text();
  }
}

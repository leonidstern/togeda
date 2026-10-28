// A Compound File Binary reader (MS-CFB, the container AAF files use),
// reading only the parts it needs from the file: an AAF with its audio
// inside can be gigabytes, so a big stream comes back as a Blob made of
// slices of the file, never copied into memory.

const MAGIC = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const END = 0xfffffffe, FREE = 0xffffffff, NONE = 0xffffffff;
const CHUNK = 1 << 20;

export type Entry = {
  name: string;
  /** 1 storage, 2 stream, 5 root. */
  type: number;
  /** The storage's class id as an AUID string (AAF keeps each object's class here). */
  clsid: string;
  start: number;
  size: number;
  children: Map<string, Entry>;
};

/** An AUID or GUID string from its 16 bytes (Windows GUID layout). */
export function auid(b: Uint8Array, o = 0): string {
  const h = (i: number) => b[o + i].toString(16).padStart(2, "0");
  return `${h(3)}${h(2)}${h(1)}${h(0)}-${h(5)}${h(4)}-${h(7)}${h(6)}-${h(8)}${h(9)}-${h(10)}${h(11)}${h(12)}${h(13)}${h(14)}${h(15)}`;
}

export class Cfb {
  private chunks = new Map<number, Uint8Array>();
  private fat = new Uint32Array(0);
  private miniFat = new Uint32Array(0);
  private mini: Uint8Array | null = null;
  private shift = 9;
  private miniShift = 6;
  private cutoff = 4096;
  root!: Entry;

  private constructor(private file: Blob) {}

  static async open(file: Blob): Promise<Cfb> {
    const c = new Cfb(file);
    await c.load();
    return c;
  }

  private async bytes(at: number, n: number): Promise<Uint8Array> {
    if (at < 0 || at + n > this.file.size) throw new Error("the file is cut short");
    const out = new Uint8Array(n);
    let done = 0;
    while (done < n) {
      const pos = at + done, k = Math.floor(pos / CHUNK);
      let chunk = this.chunks.get(k);
      if (!chunk) {
        chunk = new Uint8Array(await this.file.slice(k * CHUNK, Math.min(this.file.size, (k + 1) * CHUNK)).arrayBuffer());
        if (this.chunks.size >= 64) this.chunks.delete(this.chunks.keys().next().value!);
        this.chunks.set(k, chunk);
      }
      const from = pos - k * CHUNK, take = Math.min(n - done, chunk.length - from);
      out.set(chunk.subarray(from, from + take), done);
      done += take;
    }
    return out;
  }

  private sectorAt = (s: number) => (s + 1) * 2 ** this.shift;

  private chain(start: number, table: Uint32Array): number[] {
    const out: number[] = [];
    for (let s = start; s !== END && s !== FREE && s !== NONE; s = table[s]) {
      if (s >= table.length || out.length > table.length) throw new Error("the file's sector chain is broken");
      out.push(s);
    }
    return out;
  }

  private async load() {
    const head = await this.bytes(0, 512);
    if (!MAGIC.every((b, i) => head[i] === b)) throw new Error("not a compound file");
    const v = new DataView(head.buffer);
    this.shift = v.getUint16(0x1e, true);
    this.miniShift = v.getUint16(0x20, true);
    if (this.shift !== 9 && this.shift !== 12) throw new Error("unknown sector size");
    this.cutoff = v.getUint32(0x38, true);
    const size = 2 ** this.shift, per = size / 4;
    const fatCount = v.getUint32(0x2c, true);
    // The FAT's own sectors: 109 in the header, the rest in the DIFAT chain.
    const fatSectors: number[] = [];
    for (let i = 0; i < 109 && fatSectors.length < fatCount; i++) fatSectors.push(v.getUint32(0x4c + i * 4, true));
    let difat = v.getUint32(0x44, true);
    for (let guard = 0; fatSectors.length < fatCount && difat !== END && difat !== FREE; guard++) {
      if (guard > fatCount) throw new Error("the file's sector table is broken");
      const d = new DataView((await this.bytes(this.sectorAt(difat), size)).buffer);
      for (let i = 0; i < per - 1 && fatSectors.length < fatCount; i++) fatSectors.push(d.getUint32(i * 4, true));
      difat = d.getUint32((per - 1) * 4, true);
    }
    this.fat = new Uint32Array(fatSectors.length * per);
    for (const [i, s] of fatSectors.entries()) {
      const b = await this.bytes(this.sectorAt(s), size);
      this.fat.set(new Uint32Array(b.buffer, b.byteOffset, per), i * per);
    }
    // Directory entries.
    const dir = await this.readChain(v.getUint32(0x30, true), -1);
    const entries: (Entry & { left: number; right: number; child: number })[] = [];
    const dv = new DataView(dir.buffer, dir.byteOffset, dir.byteLength);
    for (let o = 0; o + 128 <= dir.length; o += 128) {
      const len = Math.max(0, dv.getUint16(o + 64, true) - 2);
      let name = "";
      for (let i = 0; i < len; i += 2) name += String.fromCharCode(dv.getUint16(o + i, true));
      const lo = dv.getUint32(o + 120, true), hi = dv.getUint32(o + 124, true);
      entries.push({
        name, type: dir[o + 66], clsid: auid(dir, o + 80), start: dv.getUint32(o + 116, true),
        size: this.shift === 9 ? lo : hi * 2 ** 32 + lo, children: new Map(),
        left: dv.getUint32(o + 68, true), right: dv.getUint32(o + 72, true), child: dv.getUint32(o + 76, true),
      });
    }
    if (!entries.length || entries[0].type !== 5) throw new Error("the file has no root");
    // Each storage's children are a tree of siblings under its child.
    const seen = new Set<number>();
    const walk = (parent: Entry, id: number) => {
      const stack = [id];
      while (stack.length) {
        const i = stack.pop()!;
        if (i === NONE || i >= entries.length || seen.has(i)) continue;
        seen.add(i);
        const e = entries[i];
        parent.children.set(e.name, e);
        stack.push(e.left, e.right);
        if (e.type === 1) walk(e, e.child);
      }
    };
    this.root = entries[0];
    seen.add(0);
    walk(this.root, entries[0].child);
    // Small streams live in the mini stream, under the root.
    const miniStart = v.getUint32(0x3c, true);
    if (miniStart !== END && miniStart !== FREE) {
      const m = await this.readChain(miniStart, -1);
      this.miniFat = new Uint32Array(m.buffer, m.byteOffset, m.byteLength >> 2);
    }
  }

  private async readChain(start: number, size: number): Promise<Uint8Array> {
    const sectors = this.chain(start, this.fat), n = 2 ** this.shift;
    const out = new Uint8Array(size < 0 ? sectors.length * n : size);
    for (const [i, s] of sectors.entries()) {
      if (i * n >= out.length) break;
      const b = await this.bytes(this.sectorAt(s), Math.min(n, out.length - i * n));
      out.set(b, i * n);
    }
    if (size >= 0 && sectors.length * n < size) throw new Error("a stream is cut short");
    return out;
  }

  /** A stream's whole contents (for small streams). */
  async read(e: Entry): Promise<Uint8Array> {
    if (e.type !== 2) throw new Error(`${e.name} is not a stream`);
    if (e.size === 0) return new Uint8Array(0);
    if (e.size >= this.cutoff) return this.readChain(e.start, e.size);
    if (!this.mini) this.mini = await this.readChain(this.root.start, this.root.size);
    const n = 2 ** this.miniShift, out = new Uint8Array(e.size);
    for (const [i, s] of this.chain(e.start, this.miniFat).entries()) {
      if (i * n >= e.size) break;
      const at = s * n, take = Math.min(n, e.size - i * n);
      if (at + take > this.mini.length) throw new Error("a stream is cut short");
      out.set(this.mini.subarray(at, at + take), i * n);
    }
    return out;
  }

  /** A stream as a Blob of slices of the file, without reading it (for big streams). */
  async blob(e: Entry): Promise<Blob> {
    if (e.size < this.cutoff) return new Blob([await this.read(e)]);
    const n = 2 ** this.shift, parts: Blob[] = [];
    let runStart = -1, runEnd = -1, left = e.size;
    for (const s of this.chain(e.start, this.fat)) {
      if (left <= 0) break;
      const at = this.sectorAt(s), take = Math.min(n, left);
      left -= take;
      if (at === runEnd) runEnd += take;
      else {
        if (runStart >= 0) parts.push(this.file.slice(runStart, runEnd));
        runStart = at; runEnd = at + take;
      }
    }
    if (runStart >= 0) parts.push(this.file.slice(runStart, runEnd));
    if (left > 0) throw new Error("a stream is cut short");
    return new Blob(parts);
  }
}

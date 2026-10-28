// Writes a Compound File Binary (MS-CFB version 4, 4096-byte sectors), the
// container an AAF file is. The result is a Blob built from parts: a big
// stream given as a Blob (embedded audio) goes in as it is, in sectors of its
// own, so an export of several GB is never copied into memory.

const SECTOR = 4096, MINI = 64, CUTOFF = 4096, PER = SECTOR / 4;
const END = 0xfffffffe, FREE = 0xffffffff, FATSECT = 0xfffffffd, DIFSECT = 0xfffffffc, NONE = 0xffffffff;

export type WEntry = {
  name: string;
  /** 1 storage, 2 stream. The root is a storage. */
  type: 1 | 2;
  /** A storage's class id, as AUID bytes (AAF keeps each object's class here). */
  clsid?: Uint8Array;
  children?: WEntry[];
  data?: Uint8Array | Blob;
};

type Node = WEntry & { id: number; left: number; right: number; child: number; start: number; size: number; kind: number };

/** CFB orders siblings by name length, then by upper-cased name. */
function compare(a: string, b: string): number {
  if (a.length !== b.length) return a.length - b.length;
  const x = a.toUpperCase(), y = b.toUpperCase();
  return x < y ? -1 : x > y ? 1 : 0;
}

export function writeCfb(root: WEntry): Blob {
  const nodes: Node[] = [];
  const visit = (e: WEntry, kind: number) => {
    const n = e as Node;
    n.id = nodes.length; n.kind = kind; n.left = n.right = n.child = NONE; n.start = END; n.size = 0;
    nodes.push(n);
    for (const c of e.children ?? []) visit(c, c.type);
  };
  visit(root, 5);
  // Each storage's children as a balanced tree (all black is a valid red-black tree).
  for (const n of nodes) {
    const kids = [...(n.children ?? [])].sort((a, b) => compare(a.name, b.name)) as Node[];
    for (let i = 1; i < kids.length; i++) if (compare(kids[i - 1].name, kids[i].name) === 0) throw new Error(`two entries named ${kids[i].name}`);
    const tree = (lo: number, hi: number): number => {
      if (lo > hi) return NONE;
      const m = (lo + hi) >> 1;
      kids[m].left = tree(lo, m - 1); kids[m].right = tree(m + 1, hi);
      return kids[m].id;
    };
    n.child = tree(0, kids.length - 1);
  }

  // Small streams go in the mini stream, the rest in sectors of their own.
  const miniParts: Uint8Array[] = [], miniFat: number[] = [];
  const big: Node[] = [];
  let miniLen = 0;
  for (const n of nodes) {
    if (n.kind !== 2) continue;
    const size = n.data instanceof Blob ? n.data.size : n.data?.length ?? 0;
    n.size = size;
    if (size === 0) { n.start = END; continue; }
    if (size >= CUTOFF) { big.push(n); continue; }
    if (n.data instanceof Blob) throw new Error("a small stream must be bytes");
    const k = Math.ceil(size / MINI), first = miniLen / MINI, pad = new Uint8Array(k * MINI);
    pad.set(n.data!);
    miniParts.push(pad);
    n.start = first;
    for (let i = 0; i < k; i++) miniFat.push(i === k - 1 ? END : first + i + 1);
    miniLen += pad.length;
  }

  // Sectors in order: the mini stream, big streams, directory, mini FAT, FAT, DIFAT.
  const parts: BlobPart[] = [];
  const fat: number[] = [];
  let sectors = 0;
  const place = (bytes: number, data: BlobPart[]): number => {
    const k = Math.max(1, Math.ceil(bytes / SECTOR)), first = sectors;
    for (let i = 0; i < k; i++) fat.push(i === k - 1 ? END : first + i + 1);
    parts.push(...data);
    const pad = k * SECTOR - bytes;
    if (pad) parts.push(new Uint8Array(pad));
    sectors += k;
    return first;
  };
  const rootNode = nodes[0];
  if (miniLen) { rootNode.start = place(miniLen, miniParts); rootNode.size = miniLen; }
  for (const n of big) n.start = place(n.size, [n.data as BlobPart]);

  const dirCount = Math.ceil(nodes.length / (SECTOR / 128)) * (SECTOR / 128);
  const dir = new Uint8Array(dirCount * 128), dv = new DataView(dir.buffer);
  for (let i = 0; i < dirCount; i++) {
    const o = i * 128, n = nodes[i];
    if (!n) { dv.setUint32(o + 68, NONE, true); dv.setUint32(o + 72, NONE, true); dv.setUint32(o + 76, NONE, true); continue; }
    if (n.name.length > 31) throw new Error(`entry name too long: ${n.name}`);
    for (let k = 0; k < n.name.length; k++) dv.setUint16(o + k * 2, n.name.charCodeAt(k), true);
    dv.setUint16(o + 64, (n.name.length + 1) * 2, true);
    dir[o + 66] = n.kind; dir[o + 67] = 1; // black
    dv.setUint32(o + 68, n.left, true); dv.setUint32(o + 72, n.right, true); dv.setUint32(o + 76, n.child, true);
    if (n.clsid) dir.set(n.clsid, o + 80);
    dv.setUint32(o + 116, n.kind === 1 ? 0 : n.start, true);
    dv.setUint32(o + 120, n.kind === 1 ? 0 : n.size % 2 ** 32, true);
    dv.setUint32(o + 124, n.kind === 1 ? 0 : Math.floor(n.size / 2 ** 32), true);
  }
  const dirStart = place(dir.length, [dir]);
  let miniFatStart = END, miniFatSectors = 0;
  if (miniFat.length) {
    const b = new Uint8Array(Math.ceil(miniFat.length / PER) * SECTOR).fill(255), v = new DataView(b.buffer);
    miniFat.forEach((x, i) => v.setUint32(i * 4, x, true));
    miniFatSectors = b.length / SECTOR;
    miniFatStart = place(b.length, [b]);
  }

  // The FAT covers every sector, its own and the DIFAT's included.
  let fatN = 1, difN = 0;
  for (;;) {
    const d = Math.max(0, Math.ceil((fatN - 109) / (PER - 1)));
    const f = Math.ceil((sectors + fatN + d) / PER);
    if (f === fatN && d === difN) break;
    fatN = Math.max(f, fatN); difN = d;
  }
  const fatStart = sectors;
  for (let i = 0; i < fatN; i++) fat.push(FATSECT);
  for (let i = 0; i < difN; i++) fat.push(DIFSECT);
  const fatBytes = new Uint8Array(fatN * SECTOR).fill(255), fv = new DataView(fatBytes.buffer);
  fat.forEach((x, i) => fv.setUint32(i * 4, x, true));
  parts.push(fatBytes);
  sectors += fatN;
  const difStart = sectors;
  if (difN) {
    const b = new Uint8Array(difN * SECTOR).fill(255), v = new DataView(b.buffer);
    for (let i = 109; i < fatN; i++) {
      const k = i - 109, s = Math.floor(k / (PER - 1)), slot = k % (PER - 1);
      v.setUint32(s * SECTOR + slot * 4, fatStart + i, true);
    }
    for (let s = 0; s < difN; s++) v.setUint32(s * SECTOR + (PER - 1) * 4, s === difN - 1 ? END : difStart + s + 1, true);
    parts.push(b);
    sectors += difN;
  }

  const head = new Uint8Array(SECTOR), hv = new DataView(head.buffer);
  head.set([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
  hv.setUint16(0x18, 0x3e, true); hv.setUint16(0x1a, 4, true); hv.setUint16(0x1c, 0xfffe, true);
  hv.setUint16(0x1e, 12, true); hv.setUint16(0x20, 6, true);
  hv.setUint32(0x28, dirCount * 128 / SECTOR, true);
  hv.setUint32(0x2c, fatN, true); hv.setUint32(0x30, dirStart, true); hv.setUint32(0x38, CUTOFF, true);
  hv.setUint32(0x3c, miniFatStart, true); hv.setUint32(0x40, miniFatSectors, true);
  hv.setUint32(0x44, difN ? difStart : END, true); hv.setUint32(0x48, difN, true);
  for (let i = 0; i < 109; i++) hv.setUint32(0x4c + i * 4, i < fatN ? fatStart + i : FREE, true);
  return new Blob([head, ...parts], { type: "application/octet-stream" });
}

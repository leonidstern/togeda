//! Writes a Compound File Binary (MS-CFB version 4, 4096-byte sectors), the container an AAF file is (web aaf/cfbWrite.ts).
//! A big stream (embedded audio) goes out from the entry's own bytes in sectors of its own, never copied again.
use std::io::{self, Write};

const SECTOR: usize = 4096;
const MINI: usize = 64;
const CUTOFF: usize = 4096;
const PER: usize = SECTOR / 4;
/// The sector that holds byte 0x7FFFFF00, the range-lock offset: no data, its FAT entry ENDOFCHAIN (MS-CFB 2.1).
const LOCK: usize = 0x7fffff00 / SECTOR - 1;
const END: u32 = 0xffff_fffe;
const FREE: u32 = 0xffff_ffff;
const FATSECT: u32 = 0xffff_fffd;
const DIFSECT: u32 = 0xffff_fffc;
const NONE: u32 = 0xffff_ffff;

/// An entry to write: a storage (type 1, with `children`) or a stream (type 2, with `data`).
pub struct WEntry {
    pub name: String,
    pub stream: bool,
    /// A storage's class id as AUID bytes (AAF keeps each object's class here).
    pub clsid: Option<[u8; 16]>,
    pub children: Vec<WEntry>,
    pub data: Vec<u8>,
}
impl WEntry {
    pub fn stream(name: impl Into<String>, data: Vec<u8>) -> WEntry { WEntry { name: name.into(), stream: true, clsid: None, children: vec![], data } }
    pub fn storage(name: impl Into<String>, clsid: Option<[u8; 16]>, children: Vec<WEntry>) -> WEntry { WEntry { name: name.into(), stream: false, clsid, children, data: vec![] } }
}

struct Node {
    name: String,
    /// 1 storage, 2 stream, 5 root.
    kind: u8,
    clsid: Option<[u8; 16]>,
    kids: Vec<usize>,
    data: Vec<u8>,
    left: u32, right: u32, child: u32, start: u32, size: u64,
}

/// CFB orders siblings by name length, then by upper-cased name.
fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let (x, y): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    x.len().cmp(&y.len()).then_with(|| a.to_uppercase().cmp(&b.to_uppercase()))
}

/// What goes into a sector, in order.
enum Part {
    Own(Vec<u8>),
    /// `len` bytes of a node's data from `from`.
    Node(usize, usize, usize),
    Zero(usize),
}
enum Src { Node(usize), Own(Vec<u8>) }

struct Layout { parts: Vec<Part>, fat: Vec<u32>, sectors: usize }
impl Layout {
    fn skip_lock(&mut self) {
        if self.sectors != LOCK { return; }
        self.fat.push(END);
        self.parts.push(Part::Zero(SECTOR));
        self.sectors += 1;
    }
    /// `bytes` of `src` in sectors of their own (padded to a whole sector); the first sector's number.
    fn place(&mut self, bytes: usize, src: Src) -> u32 {
        let k = bytes.div_ceil(SECTOR).max(1);
        let (mut first, mut left, mut done) = (None, k, 0usize);
        while left > 0 {
            self.skip_lock();
            if first.is_none() { first = Some(self.sectors); }
            let run = if self.sectors < LOCK { left.min(LOCK - self.sectors) } else { left };
            for i in 0..run {
                let s = self.sectors + i;
                self.fat.push(if i == left - 1 { END } else if s + 1 == LOCK { (LOCK + 1) as u32 } else { (s + 1) as u32 });
            }
            // The bytes of this run: the data inside it, then zeros to the sector's end.
            let (a, b) = (done * SECTOR, (done + run) * SECTOR);
            let data_end = b.min(bytes);
            if data_end > a {
                match &src {
                    Src::Node(n) => self.parts.push(Part::Node(*n, a, data_end)),
                    Src::Own(v) => self.parts.push(Part::Own(v[a..data_end].to_vec())),
                }
            }
            let pad = b - a.max(bytes).min(b);
            if pad > 0 { self.parts.push(Part::Zero(pad)); }
            self.sectors += run; done += run; left -= run;
        }
        first.unwrap() as u32
    }
}

fn put16(b: &mut [u8], o: usize, v: u16) { b[o..o + 2].copy_from_slice(&v.to_le_bytes()); }
fn put32(b: &mut [u8], o: usize, v: u32) { b[o..o + 4].copy_from_slice(&v.to_le_bytes()); }

#[allow(clippy::needless_range_loop)] // the loops index several tables at once
pub fn write_cfb(root: WEntry, out: &mut impl Write) -> io::Result<()> {
    // Flatten: the root is node 0, children follow their parent depth first.
    let mut nodes: Vec<Node> = vec![];
    fn visit(e: WEntry, kind: u8, nodes: &mut Vec<Node>) -> usize {
        let id = nodes.len();
        nodes.push(Node { name: e.name, kind, clsid: e.clsid, kids: vec![], data: e.data, left: NONE, right: NONE, child: NONE, start: END, size: 0 });
        for c in e.children {
            let k = if c.stream { 2 } else { 1 };
            let cid = visit(c, k, nodes);
            nodes[id].kids.push(cid);
        }
        id
    }
    visit(root, 5, &mut nodes);
    // Each storage's children as a balanced tree (all black is a valid red-black tree).
    for i in 0..nodes.len() {
        let mut kids = nodes[i].kids.clone();
        kids.sort_by(|&a, &b| compare(&nodes[a].name, &nodes[b].name));
        for w in kids.windows(2) {
            if compare(&nodes[w[0]].name, &nodes[w[1]].name).is_eq() { return Err(io::Error::other(format!("two entries named {}", nodes[w[1]].name))); }
        }
        fn tree(kids: &[usize], lo: isize, hi: isize, nodes: &mut Vec<Node>) -> u32 {
            if lo > hi { return NONE; }
            let m = (lo + hi) >> 1;
            let id = kids[m as usize];
            let l = tree(kids, lo, m - 1, nodes);
            let r = tree(kids, m + 1, hi, nodes);
            nodes[id].left = l; nodes[id].right = r;
            id as u32
        }
        let c = tree(&kids, 0, kids.len() as isize - 1, &mut nodes);
        nodes[i].child = c;
    }

    // Small streams go in the mini stream, the rest in sectors of their own.
    let mut mini: Vec<u8> = vec![];
    let mut mini_fat: Vec<u32> = vec![];
    let mut big: Vec<usize> = vec![];
    for i in 0..nodes.len() {
        if nodes[i].kind != 2 { continue; }
        let size = nodes[i].data.len();
        nodes[i].size = size as u64;
        if size == 0 { nodes[i].start = END; continue; }
        if size >= CUTOFF { big.push(i); continue; }
        let k = size.div_ceil(MINI);
        let first = mini.len() / MINI;
        mini.extend_from_slice(&nodes[i].data);
        mini.resize((first + k) * MINI, 0);
        nodes[i].start = first as u32;
        for j in 0..k { mini_fat.push(if j == k - 1 { END } else { (first + j + 1) as u32 }); }
    }

    // Sectors in order: the mini stream, big streams, directory, mini FAT, FAT, DIFAT.
    let mut lay = Layout { parts: vec![], fat: vec![], sectors: 0 };
    if !mini.is_empty() {
        let len = mini.len();
        nodes[0].start = lay.place(len, Src::Own(mini));
        nodes[0].size = len as u64;
    }
    for &n in &big {
        let size = nodes[n].data.len();
        nodes[n].start = lay.place(size, Src::Node(n));
    }

    let per_dir = SECTOR / 128;
    let dir_count = nodes.len().div_ceil(per_dir) * per_dir;
    let mut dir = vec![0u8; dir_count * 128];
    for i in 0..dir_count {
        let o = i * 128;
        let Some(n) = nodes.get(i) else { put32(&mut dir, o + 68, NONE); put32(&mut dir, o + 72, NONE); put32(&mut dir, o + 76, NONE); continue };
        let units: Vec<u16> = n.name.encode_utf16().collect();
        if units.len() > 31 { return Err(io::Error::other(format!("entry name too long: {}", n.name))); }
        for (k, u) in units.iter().enumerate() { put16(&mut dir, o + k * 2, *u); }
        put16(&mut dir, o + 64, ((units.len() + 1) * 2) as u16);
        dir[o + 66] = n.kind; dir[o + 67] = 1; // black
        put32(&mut dir, o + 68, n.left); put32(&mut dir, o + 72, n.right); put32(&mut dir, o + 76, n.child);
        if let Some(c) = &n.clsid { dir[o + 80..o + 96].copy_from_slice(c); }
        put32(&mut dir, o + 116, if n.kind == 1 { 0 } else { n.start });
        put32(&mut dir, o + 120, if n.kind == 1 { 0 } else { (n.size % (1 << 32)) as u32 });
        put32(&mut dir, o + 124, if n.kind == 1 { 0 } else { (n.size >> 32) as u32 });
    }
    let dir_start = lay.place(dir.len(), Src::Own(dir));
    let (mut mini_fat_start, mut mini_fat_sectors) = (END, 0usize);
    if !mini_fat.is_empty() {
        let mut b = vec![255u8; mini_fat.len().div_ceil(PER) * SECTOR];
        for (i, x) in mini_fat.iter().enumerate() { put32(&mut b, i * 4, *x); }
        mini_fat_sectors = b.len() / SECTOR;
        let len = b.len();
        mini_fat_start = lay.place(len, Src::Own(b));
    }

    // The FAT covers every sector, its own and the DIFAT's included (and the range-lock sector, if they reach it).
    let sectors = lay.sectors;
    let span = |n: usize| n + if sectors <= LOCK && sectors + n > LOCK { 1 } else { 0 };
    let (mut fat_n, mut dif_n) = (1usize, 0usize);
    loop {
        let d = (fat_n as isize - 109).max(0) as usize;
        let d = d.div_ceil(PER - 1);
        let f = (sectors + span(fat_n + d)).div_ceil(PER);
        if f == fat_n && d == dif_n { break; }
        fat_n = fat_n.max(f); dif_n = d;
    }
    enum Tail { F, D, L }
    let (mut order, mut fat_at, mut dif_at): (Vec<Tail>, Vec<usize>, Vec<usize>) = (vec![], vec![], vec![]);
    for kind in std::iter::repeat_n(true, fat_n).chain(std::iter::repeat_n(false, dif_n)) {
        if lay.sectors == LOCK { order.push(Tail::L); lay.fat.push(END); lay.sectors += 1; }
        order.push(if kind { Tail::F } else { Tail::D });
        lay.fat.push(if kind { FATSECT } else { DIFSECT });
        (if kind { &mut fat_at } else { &mut dif_at }).push(lay.sectors);
        lay.sectors += 1;
    }
    let mut fat_bytes = vec![255u8; fat_n * SECTOR];
    for (i, x) in lay.fat.iter().enumerate() { put32(&mut fat_bytes, i * 4, *x); }
    let mut dif_bytes = vec![255u8; dif_n * SECTOR];
    for i in 109..fat_n {
        let k = i - 109;
        let (s, slot) = (k / (PER - 1), k % (PER - 1));
        put32(&mut dif_bytes, s * SECTOR + slot * 4, fat_at[i] as u32);
    }
    for s in 0..dif_n { put32(&mut dif_bytes, s * SECTOR + (PER - 1) * 4, if s == dif_n - 1 { END } else { dif_at[s + 1] as u32 }); }

    let mut head = vec![0u8; SECTOR];
    head[..8].copy_from_slice(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
    put16(&mut head, 0x18, 0x3e); put16(&mut head, 0x1a, 4); put16(&mut head, 0x1c, 0xfffe);
    put16(&mut head, 0x1e, 12); put16(&mut head, 0x20, 6);
    put32(&mut head, 0x28, (dir_count * 128 / SECTOR) as u32);
    put32(&mut head, 0x2c, fat_n as u32); put32(&mut head, 0x30, dir_start); put32(&mut head, 0x38, CUTOFF as u32);
    put32(&mut head, 0x3c, mini_fat_start); put32(&mut head, 0x40, mini_fat_sectors as u32);
    put32(&mut head, 0x44, if dif_n > 0 { dif_at[0] as u32 } else { END }); put32(&mut head, 0x48, dif_n as u32);
    for i in 0..109 { put32(&mut head, 0x4c + i * 4, if i < fat_n { fat_at[i] as u32 } else { FREE }); }

    out.write_all(&head)?;
    let zeros = vec![0u8; SECTOR];
    for p in &lay.parts {
        match p {
            Part::Own(v) => out.write_all(v)?,
            Part::Node(n, a, b) => out.write_all(&nodes[*n].data[*a..*b])?,
            Part::Zero(n) => { let mut n = *n; while n > 0 { let k = n.min(SECTOR); out.write_all(&zeros[..k])?; n -= k; } }
        }
    }
    let (mut nf, mut nd) = (0, 0);
    for t in &order {
        match t {
            Tail::L => out.write_all(&zeros)?,
            Tail::F => { out.write_all(&fat_bytes[nf * SECTOR..(nf + 1) * SECTOR])?; nf += 1; }
            Tail::D => { out.write_all(&dif_bytes[nd * SECTOR..(nd + 1) * SECTOR])?; nd += 1; }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aaf::cfb::Cfb;

    #[test]
    fn small_and_big_streams_read_back() {
        let big: Vec<u8> = (0..20000u32).map(|i| (i * 7 % 251) as u8).collect();
        let root = WEntry::storage("Root Entry", None, vec![
            WEntry::stream("small", b"hello".to_vec()),
            WEntry::storage("Sub", Some([9; 16]), vec![WEntry::stream("big", big.clone()), WEntry::stream("empty", vec![])]),
        ]);
        let mut out = vec![];
        write_cfb(root, &mut out).unwrap();
        assert_eq!(out.len() % SECTOR, 0);
        let c = Cfb::open(out).unwrap();
        let by = |n: &str| c.entries.iter().position(|e| e.name == n).unwrap();
        assert_eq!(c.read(by("small")).unwrap(), b"hello");
        assert_eq!(c.read(by("big")).unwrap(), big);
        assert_eq!(c.read(by("empty")).unwrap(), Vec::<u8>::new());
    }
}

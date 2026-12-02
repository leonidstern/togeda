//! A Compound File Binary reader (MS-CFB, the container AAF files use; web aaf/cfb.ts). The whole file is held in
//! memory: streams are copied out when asked for.
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;

const MAGIC: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const END: u32 = 0xffff_fffe;
const FREE: u32 = 0xffff_ffff;
const NONE: u32 = 0xffff_ffff;

/// One directory entry. `kind`: 1 storage, 2 stream, 5 root.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub kind: u8,
    /// The storage's class id as an AUID string (AAF keeps each object's class here).
    pub clsid: String,
    start: u32,
    size: u64,
    pub children: HashMap<String, usize>,
}

pub struct Cfb {
    data: Vec<u8>,
    shift: u32,
    mini_shift: u32,
    cutoff: u32,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    mini: Vec<u8>,
    pub entries: Vec<Entry>,
}

/// An AUID or GUID string from its 16 bytes (Windows GUID layout).
pub fn auid(b: &[u8]) -> String {
    if b.len() < 16 { return String::new(); }
    let h = |i: usize| format!("{:02x}", b[i]);
    format!("{}{}{}{}-{}{}-{}{}-{}{}-{}{}{}{}{}{}", h(3), h(2), h(1), h(0), h(5), h(4), h(7), h(6), h(8), h(9), h(10), h(11), h(12), h(13), h(14), h(15))
}

fn u16_at(b: &[u8], o: usize) -> u16 { b.get(o..o + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]])) }
fn u32_at(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])) }

impl Cfb {
    pub fn open(data: Vec<u8>) -> Result<Cfb> {
        if data.len() < 512 || data[..8] != MAGIC { bail!("not a compound file"); }
        let shift = u16_at(&data, 0x1e) as u32;
        let mini_shift = u16_at(&data, 0x20) as u32;
        if shift != 9 && shift != 12 { bail!("unknown sector size"); }
        if mini_shift != 6 { bail!("unknown mini-sector size"); }
        let mut c = Cfb { data, shift, mini_shift, cutoff: 0, fat: vec![], mini_fat: vec![], mini: vec![], entries: vec![] };
        c.cutoff = u32_at(&c.data, 0x38);
        c.load()?;
        Ok(c)
    }

    fn sector(&self, s: u32) -> Result<&[u8]> {
        let n = 1usize << self.shift;
        let at = (s as usize + 1).checked_mul(n).ok_or_else(|| anyhow!("the file is cut short"))?;
        self.data.get(at..at + n).ok_or_else(|| anyhow!("the file is cut short"))
    }

    fn chain(start: u32, table: &[u32]) -> Result<Vec<u32>> {
        let mut out = vec![];
        let mut s = start;
        while s != END && s != FREE && s != NONE {
            if s as usize >= table.len() || out.len() > table.len() { bail!("the file's sector chain is broken"); }
            out.push(s);
            s = table[s as usize];
        }
        Ok(out)
    }

    fn load(&mut self) -> Result<()> {
        let size = 1usize << self.shift;
        let per = size / 4;
        let fat_count = u32_at(&self.data, 0x2c) as usize;
        if fat_count > self.data.len() / size { bail!("the file's sector table is broken"); } // more FAT sectors than the file has sectors
        let mut fat_sectors: Vec<u32> = vec![];
        for i in 0..109 { if fat_sectors.len() >= fat_count { break; } fat_sectors.push(u32_at(&self.data, 0x4c + i * 4)); }
        let mut difat = u32_at(&self.data, 0x44);
        let mut guard = 0;
        while fat_sectors.len() < fat_count && difat != END && difat != FREE {
            guard += 1;
            if guard > fat_count + 1 { bail!("the file's sector table is broken"); }
            let d = self.sector(difat)?.to_vec();
            for i in 0..per - 1 { if fat_sectors.len() >= fat_count { break; } fat_sectors.push(u32_at(&d, i * 4)); }
            difat = u32_at(&d, (per - 1) * 4);
        }
        let mut fat = Vec::with_capacity(fat_sectors.len() * per);
        for s in &fat_sectors { let b = self.sector(*s)?; for i in 0..per { fat.push(u32_at(b, i * 4)); } }
        self.fat = fat;
        // Directory entries.
        let dir = self.read_chain(u32_at(&self.data, 0x30), None)?;
        struct Raw { e: Entry, left: u32, right: u32, child: u32 }
        let mut raw: Vec<Raw> = vec![];
        let mut o = 0;
        while o + 128 <= dir.len() {
            let len = (u16_at(&dir, o + 64) as usize).saturating_sub(2).min(62);
            let units: Vec<u16> = (0..len / 2).map(|i| u16_at(&dir, o + i * 2)).collect();
            let (lo, hi) = (u32_at(&dir, o + 120) as u64, u32_at(&dir, o + 124) as u64);
            raw.push(Raw { e: Entry { name: String::from_utf16_lossy(&units), kind: dir[o + 66], clsid: auid(&dir[o + 80..o + 96]), start: u32_at(&dir, o + 116),
                size: if self.shift == 9 { lo } else { (hi << 32) | lo }, children: HashMap::new() },
                left: u32_at(&dir, o + 68), right: u32_at(&dir, o + 72), child: u32_at(&dir, o + 76) });
            o += 128;
        }
        if raw.is_empty() || raw[0].e.kind != 5 { bail!("the file has no root"); }
        // Each storage's children are a tree of siblings under its child.
        let mut seen = vec![false; raw.len()];
        seen[0] = true;
        let mut work: Vec<(usize, u32)> = vec![(0, raw[0].child)];
        let mut links: Vec<(usize, String, usize)> = vec![];
        while let Some((parent, first)) = work.pop() {
            let mut stack = vec![first];
            while let Some(i) = stack.pop() {
                if i == NONE || i as usize >= raw.len() || seen[i as usize] { continue; }
                let i = i as usize;
                seen[i] = true;
                links.push((parent, raw[i].e.name.clone(), i));
                stack.push(raw[i].left);
                stack.push(raw[i].right);
                if raw[i].e.kind == 1 { work.push((i, raw[i].child)); }
            }
        }
        self.entries = raw.into_iter().map(|r| r.e).collect();
        for (p, name, i) in links { self.entries[p].children.insert(name, i); }
        // Small streams live in the mini stream, under the root.
        let mini_start = u32_at(&self.data, 0x3c);
        if mini_start != END && mini_start != FREE {
            let m = self.read_chain(mini_start, None)?;
            self.mini_fat = (0..m.len() / 4).map(|i| u32_at(&m, i * 4)).collect();
        }
        let root = &self.entries[0];
        if root.size > 0 && root.start != END { let (s, n) = (root.start, root.size as usize); self.mini = self.read_chain(s, Some(n))?; }
        Ok(())
    }

    fn read_chain(&self, start: u32, size: Option<usize>) -> Result<Vec<u8>> {
        let sectors = Self::chain(start, &self.fat)?;
        let n = 1usize << self.shift;
        let want = size.unwrap_or(sectors.len() * n);
        if sectors.len() * n < want { bail!("a stream is cut short"); }
        let mut out = Vec::with_capacity(want);
        for s in sectors {
            if out.len() >= want { break; }
            let b = self.sector(s)?;
            out.extend_from_slice(&b[..(want - out.len()).min(n)]);
        }
        Ok(out)
    }

    /// A stream's whole contents.
    pub fn read(&self, idx: usize) -> Result<Vec<u8>> {
        let e = &self.entries[idx];
        if e.kind != 2 { bail!("{} is not a stream", e.name); }
        if e.size == 0 { return Ok(vec![]); }
        if e.size >= self.cutoff as u64 { return self.read_chain(e.start, Some(e.size as usize)); }
        let (n, size) = (1usize << self.mini_shift, e.size as usize);
        let mut out = Vec::with_capacity(size);
        for s in Self::chain(e.start, &self.mini_fat)? {
            if out.len() >= size { break; }
            let at = s as usize * n;
            let take = (size - out.len()).min(n);
            out.extend_from_slice(self.mini.get(at..at + take).ok_or_else(|| anyhow!("a stream is cut short"))?);
        }
        if out.len() < size { bail!("a stream is cut short"); }
        Ok(out)
    }

    /// A stream's size in bytes.
    pub fn size(&self, idx: usize) -> u64 { self.entries[idx].size }
}

//! Standard MIDI Files: the one reader and writer the editor (import, Export MIDI) and `togeda` (midi-import,
//! midi-export, patterns) share. Times are in beats.
use crate::util::js_round;
use std::collections::BTreeMap;

/// A note of a .mid: pitch, start and length in beats, velocity, channel (0-15).
#[derive(Clone, Debug, PartialEq)]
pub struct SmfNote { pub p: i64, pub t: f64, pub d: f64, pub v: i64, pub ch: i64 }
/// A track of a .mid with notes: its name and notes.
#[derive(Clone, Debug, PartialEq)]
pub struct SmfTrack { pub name: String, pub notes: Vec<SmfNote> }

/// Reads a Standard MIDI File (format 0 or 1): the tracks that hold notes (none is not an error here). A damaged
/// file reads as far as it goes: data bytes are 7-bit, lengths saturate.
pub fn read_smf(b: &[u8]) -> Result<Vec<SmfTrack>, String> {
    if b.len() < 14 || &b[0..4] != b"MThd" { return Err("not a MIDI file (no MThd)".into()); }
    let u32_at = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let division = ((b[12] as u32) << 8) | b[13] as u32;
    if division & 0x8000 != 0 { return Err("this MIDI file counts SMPTE time, not beats: not supported".into()); }
    let per = if division == 0 { 480.0 } else { division as f64 };
    let mut at = 8 + u32_at(4);
    let mut tracks = vec![];
    while at + 8 <= b.len() {
        let len = u32_at(at + 4);
        let (id, start) = (&b[at..at + 4], at + 8);
        let end = b.len().min(start + len);
        at = start + len;
        if id != b"MTrk" { continue; }
        let byte = |o: usize| b.get(o).copied().unwrap_or(0);
        let (mut o, mut tick, mut status, mut name) = (start, 0u64, 0u8, String::new());
        let mut open: BTreeMap<usize, Vec<(u64, i64)>> = Default::default();
        let mut notes: Vec<SmfNote> = vec![];
        let vlq = |o: &mut usize| { let mut n: u64 = 0; loop { let x = byte(*o); *o += 1; n = (n << 7) | (x & 0x7f) as u64; if x & 0x80 == 0 || *o >= end { break; } } n };
        while o < end {
            tick = tick.saturating_add(vlq(&mut o));
            if byte(o) & 0x80 != 0 { status = byte(o); o += 1; } else if status == 0 { break; }
            let (ty, ch) = (status & 0xf0, (status & 0x0f) as usize);
            if status == 0xff {
                let meta = byte(o); o += 1;
                let n = vlq(&mut o) as usize;
                if meta == 0x03 && name.is_empty() { name = String::from_utf8_lossy(&b[o.min(b.len())..o.saturating_add(n).min(b.len())]).replace('\0', "").trim().to_string(); }
                o = o.saturating_add(n);
                if meta == 0x2f { break; }
                status = 0;
            } else if status == 0xf0 || status == 0xf7 { let n = vlq(&mut o) as usize; o = o.saturating_add(n); status = 0; }
            else if ty == 0x90 || ty == 0x80 {
                // Data bytes are 7-bit: a damaged file's byte of 0x80 or more doesn't become pitch 200 or velocity 234.
                let (p, vel) = ((byte(o) & 0x7f) as usize, (byte(o + 1) & 0x7f) as i64);
                o += 2;
                let k = ch * 128 + p;
                if ty == 0x90 && vel != 0 { open.entry(k).or_default().push((tick, vel)); }
                else if let Some(q) = open.get_mut(&k).filter(|q| !q.is_empty()) {
                    let (t0, v) = q.remove(0);
                    notes.push(SmfNote { p: p as i64, t: t0 as f64 / per, d: tick.saturating_sub(t0).max(1) as f64 / per, v, ch: ch as i64 });
                }
            } else if ty == 0xc0 || ty == 0xd0 { o += 1; } else { o += 2; }
        }
        for (k, q) in &open { for (t0, v) in q { notes.push(SmfNote { p: (k % 128) as i64, t: *t0 as f64 / per, d: tick.saturating_sub(*t0).max(1) as f64 / per, v: *v, ch: (k / 128) as i64 }); } }
        if !notes.is_empty() {
            notes.sort_by(|x, y| x.t.total_cmp(&y.t).then(x.p.cmp(&y.p)));
            tracks.push(SmfTrack { name, notes });
        }
    }
    Ok(tracks)
}

const PER: f64 = 960.0;

fn vlq(mut n: u64) -> Vec<u8> {
    let mut v = vec![(n & 0x7f) as u8];
    n >>= 7;
    while n > 0 { v.insert(0, ((n & 0x7f) | 0x80) as u8); n >>= 7; }
    v
}

fn chunk(ev: Vec<u8>) -> Vec<u8> {
    let mut c = b"MTrk".to_vec();
    c.extend((ev.len() as u32).to_be_bytes());
    c.extend(ev);
    c
}

/// A format 1 file at 960 ticks a beat: a tempo track (tempo and signature), then a track per part.
pub fn write_smf(parts: &[SmfTrack], bpm: f64, sig: (u32, u32)) -> Vec<u8> {
    let mut out = b"MThd".to_vec();
    out.extend(6u32.to_be_bytes());
    out.extend([0, 1]);
    out.extend(((parts.len() + 1) as u16).to_be_bytes());
    out.extend((PER as u16).to_be_bytes());
    let us = js_round(60_000_000.0 / bpm.max(1.0)) as u32;
    out.extend(chunk(vec![0, 0xff, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8, 0, 0xff, 0x58, 4, sig.0 as u8, js_round((sig.1 as f64).log2()) as u8, 24, 8, 0, 0xff, 0x2f, 0]));
    for part in parts {
        let mut ev: Vec<(u64, bool, i64, i64, i64)> = vec![];
        for n in &part.notes {
            let a = js_round(n.t * PER).max(0.0);
            let b = js_round((n.t + n.d) * PER).max(a + 1.0);
            ev.push((a as u64, true, n.p, n.v, n.ch));
            ev.push((b as u64, false, n.p, 0, n.ch));
        }
        // An off before an on at the same tick, so a repeated note retriggers.
        ev.sort_by(|x, y| x.0.cmp(&y.0).then((x.1 as u8).cmp(&(y.1 as u8))));
        let name = if part.name.is_empty() { "MIDI" } else { &part.name };
        let mut bytes = vec![0, 0xff, 0x03];
        bytes.extend(vlq(name.len() as u64));
        bytes.extend(name.as_bytes());
        let mut last = 0;
        for e in ev {
            bytes.extend(vlq(e.0 - last));
            bytes.extend([(if e.1 { 0x90 } else { 0x80 }) | (e.4 & 15) as u8, (e.2 & 127) as u8, if e.1 { e.3.clamp(1, 127) as u8 } else { 64 }]);
            last = e.0;
        }
        bytes.extend([0, 0xff, 0x2f, 0]);
        out.extend(chunk(bytes));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_reads_back_with_names_and_channels() {
        let n = |p, t, d, v, ch| SmfNote { p, t, d, v, ch };
        let notes = vec![n(45, 0.0, 1.0, 100, 0), n(52, 1.5, 0.5, 80, 3)];
        let back = read_smf(&write_smf(&[SmfTrack { name: "Bass".into(), notes: notes.clone() }], 96.0, (4, 4))).unwrap();
        assert_eq!(back, vec![SmfTrack { name: "Bass".into(), notes }]);
        assert!(read_smf(&[1, 2, 3]).unwrap_err().contains("not a MIDI file"));
    }

    #[test]
    fn a_file_with_no_notes_reads_as_no_tracks() {
        assert_eq!(read_smf(&write_smf(&[], 120.0, (4, 4))).unwrap(), vec![]);
    }

    #[test]
    fn a_tracks_vlq_and_chunk_lengths_are_right() {
        assert_eq!(vlq(0), vec![0]);
        assert_eq!(vlq(128), vec![0x81, 0]);
        assert_eq!(vlq(960), vec![0x87, 0x40]);
        let f = write_smf(&[SmfTrack { name: "Bass".into(), notes: vec![SmfNote { p: 36, t: 0.0, d: 1.0, v: 100, ch: 0 }, SmfNote { p: 38, t: 1.0, d: 0.5, v: 0, ch: 0 }] }], 120.0, (4, 4));
        assert_eq!(&f[0..4], b"MThd");
        assert_eq!(u16::from_be_bytes([f[10], f[11]]), 2, "a tempo track and one part");
        assert_eq!(u16::from_be_bytes([f[12], f[13]]), 960);
        // 500000 us a beat is 120 BPM
        assert_eq!(&f[14 + 8 + 4..14 + 8 + 7], &[0x07, 0xa1, 0x20]);
        let part = f.windows(4).rposition(|w| w == b"MTrk").unwrap();
        let len = u32::from_be_bytes([f[part + 4], f[part + 5], f[part + 6], f[part + 7]]) as usize;
        assert_eq!(part + 8 + len, f.len(), "the part's length is the rest of the file");
        assert!(f[part + 8..].windows(4).any(|w| w == b"Bass"));
        // a note on 36 at 0 then its off at 960, a note on 38 (velocity 0 reads as 1) at 960
        let ev = &f[part + 8 + 3 + 1 + 4..];
        assert_eq!(&ev[..4], &[0, 0x90, 36, 100]);
    }
}

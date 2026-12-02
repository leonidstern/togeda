//! Small verbs behind the menu bar that draw nothing: Find Track, Move Selected Tracks Up and Down, Save as MIDI File
//! (a Standard MIDI File of MIDI clips, web midiOps.ts exportMid and smf.ts writeSmf). Pure over the song.
use project::tempo::PPQ;
use project::types::{Song, Track};
use std::collections::HashSet;

// ---------- Find Track ----------

/// Find Track (Option+Cmd+F): the track a typed name means. A name starting with the words wins over one holding
/// them; asked again with the same words it goes on to the next match, round to the first. Case is ignored.
pub fn find_track(tracks: &[(String, String)], query: &str, after: Option<&str>) -> Option<String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() { return None; }
    let starts: Vec<&(String, String)> = tracks.iter().filter(|(_, n)| n.to_lowercase().starts_with(&q)).collect();
    let list: Vec<&(String, String)> = if starts.is_empty() { tracks.iter().filter(|(_, n)| n.to_lowercase().contains(&q)).collect() } else { starts };
    let at = after.and_then(|a| list.iter().position(|(id, _)| id == a)).map_or(0, |i| i + 1);
    list.get(at % list.len().max(1)).map(|(id, _)| id.clone())
}

// ---------- Move Selected Tracks Up / Down ----------

/// A track that can be moved among its neighbors: a track or group, never a return, VCA or Main.
fn movable(t: &Track) -> bool { !t.vca && t.kind != "return" }

/// Ardour's Move Selected Tracks Up/Down: each selected track swaps places with the unselected one above or below it,
/// inside its own group. Returns the moves in order as (track, goes before): apply each with `Editor::move_track`.
/// Empty when nothing can move (the first track up, the last down).
pub fn move_tracks(song: &Song, selected: &[String], dir: i32) -> Vec<(String, String)> {
    let Some(first) = song.tracks.iter().find(|t| selected.contains(&t.id) && movable(t)) else { return vec![] };
    let parent = first.parent.clone();
    let mut sibs: Vec<String> = song.tracks.iter().filter(|t| t.parent == parent && movable(t)).map(|t| t.id.clone()).collect();
    let mut idx: Vec<usize> = selected.iter().filter_map(|s| sibs.iter().position(|x| x == s)).collect();
    idx.sort_unstable();
    idx.dedup();
    let blocked = match (idx.first(), idx.last()) { (Some(&a), Some(&b)) => if dir < 0 { a == 0 } else { b == sibs.len() - 1 }, _ => true };
    if blocked { return vec![]; }
    let order: Vec<usize> = if dir < 0 { idx.clone() } else { idx.iter().rev().copied().collect() };
    let mut picked: HashSet<usize> = idx.into_iter().collect();
    let mut out = vec![];
    for i in order {
        let j = i as i32 + dir.signum();
        if j < 0 || j as usize >= sibs.len() || picked.contains(&(j as usize)) { continue; }
        let j = j as usize;
        let (me, other) = (sibs[i].clone(), sibs[j].clone());
        if dir < 0 { out.push((me.clone(), other.clone())); } else { out.push((other.clone(), me.clone())); }
        sibs[i] = other;
        sibs[j] = me;
        picked.remove(&i);
        picked.insert(j);
    }
    out
}

// ---------- Save as MIDI File ----------

/// One note of a part, in beats from the file's start.
struct Note { p: i64, t: f64, d: f64, v: i64 }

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

/// A format 1 file at 960 ticks a beat: a tempo track (tempo and signature), then a part per track.
fn write_smf(parts: &[(String, Vec<Note>)], bpm: f64, sig: (u32, u32)) -> Vec<u8> {
    let mut out = b"MThd".to_vec();
    out.extend(6u32.to_be_bytes());
    out.extend([0, 1]);
    out.extend(((parts.len() + 1) as u16).to_be_bytes());
    out.extend((PPQ as u16).to_be_bytes());
    let us = (60_000_000.0 / bpm.max(1.0)).round() as u32;
    out.extend(chunk(vec![0, 0xff, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8, 0, 0xff, 0x58, 4, sig.0 as u8, (sig.1 as f64).log2().round() as u8, 24, 8, 0, 0xff, 0x2f, 0]));
    for (name, notes) in parts {
        let mut ev: Vec<(u64, bool, i64, i64)> = vec![];
        for n in notes {
            let a = (n.t * PPQ).round().max(0.0);
            let b = ((n.t + n.d) * PPQ).round().max(a + 1.0);
            ev.push((a as u64, true, n.p, n.v));
            ev.push((b as u64, false, n.p, 0));
        }
        // An off before an on at the same tick, so a repeated note retriggers.
        ev.sort_by(|x, y| x.0.cmp(&y.0).then((x.1 as u8).cmp(&(y.1 as u8))));
        let name = if name.is_empty() { "MIDI" } else { name };
        let mut bytes = vec![0, 0xff, 0x03];
        bytes.extend(vlq(name.len() as u64));
        bytes.extend(name.as_bytes());
        let mut last = 0;
        for e in ev {
            bytes.extend(vlq(e.0 - last));
            bytes.extend([if e.1 { 0x90 } else { 0x80 }, (e.2 & 127) as u8, if e.1 { e.3.clamp(1, 127) as u8 } else { 64 }]);
            last = e.0;
        }
        bytes.extend([0, 0xff, 0x2f, 0]);
        out.extend(chunk(bytes));
    }
    out
}

/// The MIDI clips among `ids` (not muted, not take lanes) as a .mid: a part per track with its clips' notes as they
/// play (loops repeated), from the first clip's bar. None when none of them holds notes.
pub fn midi_file(song: &Song, ids: &[String]) -> Option<Vec<u8>> {
    let clips: Vec<_> = song.clips.iter().filter(|c| c.notes.is_some() && c.lane.is_none() && !c.mute && ids.contains(&c.id)).collect();
    if clips.is_empty() { return None; }
    let map = song.tempo.as_ref()?;
    let first = clips.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min);
    let origin = map.tick_of_bar((map.bar_at(first) + 1e-9).floor());
    let fpt = 60.0 / 120.0 / PPQ * song.rate; // a MIDI clip's source is a steady 120 BPM
    let mut parts: Vec<(String, Vec<Note>)> = vec![];
    let mut order: Vec<String> = vec![];
    for c in clips {
        let (o, end) = (c.span.o / fpt, (c.span.o + c.span.n) / fpt);
        let i = match order.iter().position(|t| *t == c.span.t) {
            Some(i) => i,
            None => {
                order.push(c.span.t.clone());
                parts.push((song.tracks.iter().find(|t| t.id == c.span.t).map_or("MIDI", |t| t.name.as_str()).to_string(), vec![]));
                parts.len() - 1
            }
        };
        for n in project::edit::notes_in(c.notes.as_deref().unwrap_or(&[]), c.ml, o, end).into_iter().filter(|n| !n.off && n.t >= o) {
            let tick = c.span.s + n.t - o;
            parts[i].1.push(Note { p: n.p, t: (tick - origin) / PPQ, d: n.d / PPQ, v: n.v });
        }
    }
    Some(write_smf(&parts, map.bpm_at(origin), map.sig_at(origin)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(names: &[&str]) -> Vec<(String, String)> { names.iter().enumerate().map(|(i, n)| (format!("t{i}"), n.to_string())).collect() }

    #[test]
    fn find_track_prefers_a_name_that_starts_with_the_words_and_goes_round() {
        let t = tracks(&["Kick", "Bass Drum", "Snare", "Drum Bus"]);
        assert_eq!(find_track(&t, "dr", None).as_deref(), Some("t3"), "Drum Bus starts with it, Bass Drum only holds it");
        assert_eq!(find_track(&t, "DRUM", None).as_deref(), Some("t3"));
        assert_eq!(find_track(&t, "a", None).as_deref(), Some("t1"), "nothing starts with a lone a? Bass Drum holds it first");
        assert_eq!(find_track(&t, "a", Some("t1")).as_deref(), Some("t2"), "again: the next one");
        assert_eq!(find_track(&t, "a", Some("t2")).as_deref(), Some("t1"), "and round to the first");
        assert_eq!(find_track(&t, "  ", None), None);
        assert_eq!(find_track(&t, "xyz", None), None);
    }

    /// The .mid checks of the TypeScript torture test (web removal step 5): random parts go out and come back with the
    /// same notes (two overlapping notes of one pitch can't be told apart in a .mid: their lengths may swap), and broken
    /// files fail with a plain error, never a panic.
    #[test]
    fn mid_files_of_random_parts_come_back_and_broken_ones_fail_plainly() {
        let mut seed = 20261131u32;
        let mut r = move |lo: i64, hi: i64| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); lo + ((seed >> 8) as i64 % (hi - lo + 1)) };
        for round in 0..200 {
            let parts: Vec<(String, Vec<Note>)> = (0..r(1, 5)).map(|i| (format!("P{i}"), (0..r(0, 300)).map(|_| Note { p: r(0, 127), t: r(0, 2000) as f64 / 8.0, d: r(1, 64) as f64 / 8.0, v: r(1, 127) }).collect())).collect();
            let file = write_smf(&parts, r(40, 240) as f64, ([3, 4, 5, 7][r(0, 3) as usize], [4, 8][r(0, 1) as usize]));
            if parts.iter().all(|(_, ns)| ns.is_empty()) {
                assert!(crate::clip_edit::read_smf(&file).is_err(), "round {round}: a file with no notes says so");
                continue;
            }
            let back = crate::clip_edit::read_smf(&file).unwrap_or_else(|e| panic!("round {round}: {e}"));
            let overlap = |ns: &[(i64, f64, f64, i64)], n: &(i64, f64, f64, i64)| ns.iter().filter(|m| m.0 == n.0 && m.1 < n.1 + n.2 && n.1 < m.1 + m.2).count() > 1;
            let flat = |ns: Vec<(i64, f64, f64, i64)>| {
                let mut v: Vec<String> = ns.iter().map(|n| format!("{},{},{},{}", n.0, n.1, if overlap(&ns, n) { "~".into() } else { n.2.to_string() }, n.3)).collect();
                v.sort();
                v
            };
            let want = flat(parts.iter().flat_map(|(_, ns)| ns.iter().map(|n| (n.p, n.t, n.d, n.v))).collect());
            let got = flat(back.iter().flat_map(|p| p.notes.iter().map(|n| (n.p, n.t, n.d, n.v))).collect());
            assert_eq!(want, got, "round {round}: the notes come back");
        }
        let good = write_smf(&[("x".into(), vec![Note { p: 60, t: 0.0, d: 1.0, v: 100 }])], 120.0, (4, 4));
        let mut read = 0;
        for k in 0..3000 {
            let mut b = good.clone();
            for _ in 0..r(1, 8) { let at = r(0, b.len() as i64 - 1) as usize; b[at] = r(0, 255) as u8; }
            if r(0, 9) < 3 { let n = r(0, b.len() as i64) as usize; b.truncate(n); }
            let got = std::panic::catch_unwind(|| crate::clip_edit::read_smf(&b));
            assert!(got.is_ok(), "broken file {k} panicked: {b:?}");
            if got.unwrap().is_ok() { read += 1; }
        }
        assert!(read > 0, "some broken files still read");
    }

    #[test]
    fn a_tracks_vlq_and_chunk_lengths_are_right() {
        assert_eq!(vlq(0), vec![0]);
        assert_eq!(vlq(128), vec![0x81, 0]);
        assert_eq!(vlq(960), vec![0x87, 0x40]);
        let f = write_smf(&[("Bass".into(), vec![Note { p: 36, t: 0.0, d: 1.0, v: 100 }, Note { p: 38, t: 1.0, d: 0.5, v: 0 }])], 120.0, (4, 4));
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

#[cfg(test)]
mod move_tests {
    use super::*;
    use project::edit::Editor;

    fn editor() -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Moves").unwrap().togeda;
        let mut ed = Editor::open(&file, "t", project::edit::Env::real()).unwrap();
        ed.add_track("B", None, None);
        ed.add_track("C", None, None);
        (dir, ed)
    }
    fn order(ed: &Editor) -> Vec<String> { ed.song().tracks.iter().map(|t| t.id.clone()).collect() }

    #[test]
    fn moving_down_swaps_with_the_track_below_and_the_last_cannot() {
        let (_d, mut ed) = editor();
        let before = order(&ed);
        assert!(before.len() >= 3);
        let top = before[0].clone();
        for (m, b) in move_tracks(&ed.song(), &[top.clone()], 1) { ed.move_track(&m, Some(&b)); }
        let after = order(&ed);
        assert_eq!((after[0].as_str(), after[1].as_str()), (before[1].as_str(), before[0].as_str()));
        let last = after.last().unwrap().clone();
        assert!(move_tracks(&ed.song(), &[last], 1).is_empty(), "the last track has nowhere down");
        assert!(move_tracks(&ed.song(), &[after[0].clone()], -1).is_empty(), "nor the first up");
    }

    #[test]
    fn two_picked_tracks_move_together_past_one_neighbor() {
        let (_d, mut ed) = editor();
        let o = order(&ed);
        let pick = vec![o[1].clone(), o[2].clone()];
        for (m, b) in move_tracks(&ed.song(), &pick, -1) { ed.move_track(&m, Some(&b)); }
        let n = order(&ed);
        assert_eq!((n[0].as_str(), n[1].as_str(), n[2].as_str()), (o[1].as_str(), o[2].as_str(), o[0].as_str()));
    }
}

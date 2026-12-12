//! A selection of time (Pro Tools' Selector, Live's time selection; web main.tsx `st.range`) and the insert line, and
//! the edits that work on them: Cut, Copy, Paste at the insert line, Duplicate, Delete Time and Insert Silence. Pure
//! over `project::edit::Editor` and the song, no window. Positions are ticks; `rows` is the timeline's track order (the
//! tracks that hold clips), which a paste counts tracks down from.
use project::edit::{length_ticks, ticks_to_src, Editor};
use project::types::{Clip, Song, Span};
use std::collections::HashSet;

/// Ticks `s` to `e` on `tracks` (in the timeline's order).
#[derive(Clone, Debug, PartialEq)]
pub struct TimeRange { pub s: f64, pub e: f64, pub tracks: Vec<String> }

/// Where a click left the insert line: a tick on one track.
#[derive(Clone, Debug, PartialEq)]
pub struct Insert { pub tick: f64, pub track: String }

/// The tracks from row `a` to row `b` (either order).
pub fn tracks_between(rows: &[String], a: usize, b: usize) -> Vec<String> {
    let (lo, hi) = (a.min(b), a.max(b).min(rows.len().saturating_sub(1)));
    rows.get(lo..=hi).map(<[String]>::to_vec).unwrap_or_default()
}

/// The arrangement's clips (not take lanes) a range touches: what it selects with it.
pub fn clips_in(song: &Song, r: &TimeRange) -> Vec<String> {
    let on: HashSet<&str> = r.tracks.iter().map(String::as_str).collect();
    song.clips.iter()
        .filter(|c| c.lane.as_deref().is_none_or(str::is_empty) && on.contains(c.span.t.as_str()))
        .filter(|c| c.span.s < r.e && c.end_tick > r.s)
        .map(|c| c.id.clone()).collect()
}

/// What Copy keeps: clips (pieces of them for a range) by where they sit from the copy's start and first row; `row0`
/// is that first row, where Paste Time puts them back.
#[derive(Clone, Debug, Default)]
pub struct Clipboard { pub items: Vec<(Clip, f64, usize)>, pub len: f64, pub row0: usize }

impl Clipboard {
    pub fn is_empty(&self) -> bool { self.items.is_empty() }

    /// A range's pieces, cut at its edges.
    pub fn of_range(ed: &Editor, rows: &[String], r: &TimeRange) -> Clipboard {
        let first = r.tracks.iter().filter_map(|t| rows.iter().position(|x| x == t)).min().unwrap_or(0);
        let items = ed.range_pieces(&r.tracks, r.s, r.e).into_iter().filter_map(|c| {
            let row = rows.iter().position(|x| *x == c.span.t)?;
            let at = c.span.s - r.s;
            Some((c, at, row - first))
        }).collect();
        Clipboard { items, len: r.e - r.s, row0: first }
    }

    /// Whole clips.
    pub fn of_clips(song: &Song, rows: &[String], ids: &[String]) -> Clipboard {
        let pick: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let sel: Vec<&Clip> = song.clips.iter().map(|c| &**c).filter(|c| pick.contains(c.id.as_str())).collect();
        let Some(s) = sel.iter().map(|c| c.span.s).reduce(f64::min) else { return Clipboard::default() };
        let e = sel.iter().map(|c| c.span.s + length_ticks(song, c)).fold(s, f64::max);
        let first = sel.iter().filter_map(|c| rows.iter().position(|x| *x == c.span.t)).min().unwrap_or(0);
        let items = sel.into_iter().filter_map(|c| {
            let row = rows.iter().position(|x| *x == c.span.t)?;
            Some((c.clone(), c.span.s - s, row - first))
        }).collect();
        Clipboard { items, len: e - s, row0: first }
    }

    /// Paste and Fill (Pro Tools' Paste to Fill Selection): the copy again and again from the range's start, each
    /// pass one copy long, until the range ends; a clip across the end is cut short there. First row: the range's
    /// first track. Returns the new clips.
    pub fn paste_fill(&self, ed: &mut Editor, rows: &[String], r: &TimeRange) -> Vec<String> {
        let Some(row) = r.tracks.iter().filter_map(|t| rows.iter().position(|x| x == t)).min() else { return vec![] };
        let stride = self.items.iter().map(|(c, at, _)| at + length_ticks(&ed.song(), c)).fold(self.len, f64::max);
        if self.items.is_empty() || stride < 1.0 { return vec![] }
        let song = ed.song();
        let mut items = vec![];
        let (mut at, mut pass) = (r.s, 0);
        while at < r.e && pass < 1000 {
            for (c, off, dr) in &self.items {
                let Some(t) = rows.get(row + dr) else { continue };
                let s = (at + off).round().max(0.0);
                if s >= r.e { continue; }
                let mut span = Span { t: t.clone(), s, ..c.span.clone() };
                if s + length_ticks(&song, &Clip { span: span.clone(), ..c.clone() }) > r.e {
                    span.n = ticks_to_src(&song, &Clip { span: span.clone(), ..c.clone() }, r.e - s, span.o);
                    if span.n < 1.0 { continue; }
                }
                items.push((c.clone(), span));
            }
            at += stride;
            pass += 1;
        }
        let made = ed.paste_clips(items);
        micro_fades(ed, &made);
        made
    }

    /// Puts the clips in at `tick` from track row `row` down (a copy from a track past the last row stays out).
    /// Returns the new clips.
    pub fn paste(&self, ed: &mut Editor, rows: &[String], tick: f64, row: usize) -> Vec<String> {
        let items = self.items.iter().filter_map(|(c, at, r)| {
            let t = rows.get(row + r)?;
            Some((c.clone(), Span { t: t.clone(), s: (tick + at).round().max(0.0), ..c.span.clone() }))
        }).collect();
        let made = ed.paste_clips(items);
        micro_fades(ed, &made);
        made
    }
}

/// Pasted audio pieces start and end with short fades (#847; `clipverbs::micro_fades`).
fn micro_fades(ed: &mut Editor, ids: &[String]) {
    let rows = crate::clipverbs::micro_fades(&ed.song(), ids);
    if !rows.is_empty() { ed.set_fades(&rows.into_iter().map(|(id, f, xf)| (id, f, xf, None)).collect::<Vec<_>>()); }
}

/// Cut: the range's pieces go to the clipboard and out of their tracks; clips without a range go whole.
pub fn cut(ed: &mut Editor, rows: &[String], range: Option<&TimeRange>, ids: &[String]) -> Clipboard {
    match range {
        Some(r) => {
            let cb = Clipboard::of_range(ed, rows, r);
            ed.clear_range(&r.tracks, r.s, r.e);
            cb
        }
        None => {
            let cb = Clipboard::of_clips(&ed.song(), rows, ids);
            ed.soft_delete(ids);
            cb
        }
    }
}

/// Duplicate a range: its copy goes right after it on the same tracks, and the range moves onto the copy.
/// Returns the copy's time and the clips the paste made (not ones already there).
pub fn duplicate_range(ed: &mut Editor, rows: &[String], r: &TimeRange) -> Option<(TimeRange, Vec<String>)> {
    let cb = Clipboard::of_range(ed, rows, r);
    let row = r.tracks.iter().filter_map(|t| rows.iter().position(|x| x == t)).min()?;
    let made = cb.paste(ed, rows, r.e, row);
    Some((TimeRange { s: r.e, e: r.e + (r.e - r.s), tracks: r.tracks.clone() }, made))
}

/// Live's time commands (Cut Time, Paste Time, Duplicate Time, Delete Time; Pro Tools' Delete Time and Insert
/// Silence): they act on the whole song between s and e, every track, so later music moves (project::edit::range).
/// Cut Time: every track's pieces in [s, e) to the clipboard, then the time out of the song.
pub fn cut_time(ed: &mut Editor, rows: &[String], s: f64, e: f64) -> Clipboard {
    let cb = Clipboard::of_range(ed, rows, &TimeRange { s, e, tracks: rows.to_vec() });
    ed.delete_time(s, e);
    cb
}

/// Paste Time: the copy's length of new time at `tick` (later music moves), then the copy in it on the rows it came
/// from. Returns the new clips.
pub fn paste_time(ed: &mut Editor, rows: &[String], cb: &Clipboard, tick: f64) -> Vec<String> {
    if cb.len <= 0.0 { return vec![]; }
    ed.insert_time(tick, cb.len);
    cb.paste(ed, rows, tick, cb.row0)
}

/// Duplicate Time: [s, e) again right after itself on every track (clips, automation, sections); later music moves.
pub fn duplicate_time(ed: &mut Editor, s: f64, e: f64) { ed.duplicate_time(s, e); }

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Ranges").unwrap().togeda;
        let ed = Editor::open(&file, "t", project::edit::Env::real()).unwrap();
        (dir, ed)
    }
    fn rows(ed: &Editor) -> Vec<String> { ed.song().timeline().tracks.iter().map(|t| t.id.clone()).collect() }

    #[test]
    fn rows_between_either_way() {
        let r: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(tracks_between(&r, 2, 1), vec!["b".to_string(), "c".into()]);
        assert_eq!(tracks_between(&r, 0, 9), r);
    }

    #[test]
    fn copy_and_paste_a_range_lands_where_the_insert_line_is() {
        let (_d, mut ed) = editor();
        let rows = rows(&ed);
        let song = ed.song();
        let c = song.clips.iter().find(|c| c.blob.is_some()).unwrap().clone();
        let row = rows.iter().position(|t| *t == c.span.t).unwrap();
        let r = TimeRange { s: c.span.s, e: c.span.s + 480.0, tracks: vec![c.span.t.clone()] };
        assert_eq!(clips_in(&song, &r), vec![c.id.clone()]);
        let cb = Clipboard::of_range(&ed, &rows, &r);
        assert_eq!((cb.items.len(), cb.len), (1, 480.0));
        let far = song.clips.iter().map(|c| c.end_tick).fold(0.0, f64::max) + 3840.0;
        let made = cb.paste(&mut ed, &rows, far, row);
        assert_eq!(made.len(), 1);
        let n = ed.song().clips.iter().find(|x| x.id == made[0]).unwrap().clone();
        assert_eq!((n.span.s, n.span.t.as_str()), (far, c.span.t.as_str()));
        assert!((n.end_tick - n.span.s - 480.0).abs() < 1.0, "only the range's length");
        // #847: the pasted piece starts and ends with the short fades, stored as its own.
        let f = n.fades.clone().expect("its own fades");
        assert_eq!((f[0].as_f64(), f[1].as_f64()), (Some(crate::clipprops::DEFAULT_FADE_FRAMES), Some(crate::clipprops::DEFAULT_FADE_FRAMES)), "{f}");
    }

    #[test]
    fn duplicate_puts_the_range_after_itself_and_moves_the_range_there() {
        let (_d, mut ed) = editor();
        let rows = rows(&ed);
        let c = ed.song().clips.iter().find(|c| c.blob.is_some()).unwrap().clone();
        let r = TimeRange { s: c.span.s, e: c.span.s + 960.0, tracks: vec![c.span.t.clone()] };
        let n = ed.song().clips.len();
        let (next, _) = duplicate_range(&mut ed, &rows, &r).unwrap();
        assert_eq!((next.s, next.e), (r.e, r.e + 960.0));
        assert!(ed.song().clips.len() > n);
        assert!(!ed.range_pieces(&r.tracks, next.s, next.e).is_empty());
    }

    #[test]
    fn paste_and_fill_repeats_the_copy_across_the_range_and_cuts_the_last_pass_short() {
        let (_d, mut ed) = editor();
        let rows = rows(&ed);
        let song = ed.song();
        let c = song.clips.iter().find(|c| c.blob.is_some() && c.lane.is_none() && c.end_tick - c.span.s > 960.0).unwrap().clone();
        let src = TimeRange { s: c.span.s, e: c.span.s + 480.0, tracks: vec![c.span.t.clone()] };
        let cb = Clipboard::of_range(&ed, &rows, &src);
        let far = song.clips.iter().map(|c| c.end_tick).fold(0.0, f64::max) + 3840.0;
        let target = TimeRange { s: far, e: far + 1200.0, tracks: vec![c.span.t.clone()] };
        let made = cb.paste_fill(&mut ed, &rows, &target);
        assert_eq!(made.len(), 3, "480 + 480 + 240");
        let mut ends: Vec<(f64, f64)> = ed.song().clips.iter().filter(|x| made.contains(&x.id)).map(|x| (x.span.s, x.end_tick)).collect();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(ends[0].0, far);
        assert_eq!(ends[1].0, far + 480.0);
        assert!((ends[2].1 - (far + 1200.0)).abs() < 2.0, "the last pass ends where the range does: {ends:?}");
        assert!(cb.paste_fill(&mut ed, &rows, &TimeRange { tracks: vec![], ..target }).is_empty());
    }
}

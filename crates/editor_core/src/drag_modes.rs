//! Slip and stretch drags (web main.tsx `stretchTo`, drag modes "slip", "stretch-l", "stretch-r"; Pro Tools'
//! Control+Cmd+drag, Ctrl+Shift+drag off a Mac): inside a clip the audio slides under it (the clip's edges, fades and
//! place stay, never past the file's ends); on an edge the dragged edge goes to the pointer and the audio is warped to
//! fit by a new Seg. BPM (an unwarped clip turns Warp on in Complex), as Pro Tools' TCE Trim.
use crate::clipprops::frames_of;
use crate::edit::EditDoc;
use project::edit::{is_warped, map_of, src_to_ticks, ticks_to_src};
use project::types::{Clip, Span, Warp};
use project::{Song, PPQ};

/// Modifier keys that make a drag a slip or a stretch: Control+Cmd on a Mac, Ctrl+Shift elsewhere.
pub fn slip_keys(control: bool, platform: bool, shift: bool, alt: bool) -> bool {
    control && !alt && if cfg!(target_os = "macos") { platform } else { shift }
}

/// What a slip or stretch drag does to a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode { Move, Slip, StretchL, StretchR, /** Option on an edge two clips share: both edges move. */ Roll }

/// Whether a clip can slip or stretch: audio with a file.
pub fn can(c: &Clip) -> bool { c.blob.is_some() && c.notes.is_none() && !c.midi && !c.lock }

/// Whether a clip's contents can slide under it: audio with a file, or a MIDI clip that doesn't loop (Live's
/// Shift+Option-drag slides notes too).
pub fn can_slide(c: &Clip) -> bool { can(c) || (c.midi && !c.lock && c.ml.is_none()) }

/// The clip's span with its audio (or notes) slid `dbeats` later (negative: earlier) under the clip. None when nothing
/// moves.
pub fn slip_span(song: &Song, c: &Clip, dbeats: f64) -> Option<Span> {
    if !can_slide(c) { return None; }
    let dt = (dbeats * PPQ).round();
    let max = frames_of(song, c).map_or(f64::INFINITY, |f| (f - c.span.n).max(0.0));
    let o = (c.span.o - ticks_to_src(song, c, dt, c.span.o)).clamp(0.0, max);
    if o == c.span.o { return None; }
    // A warped clip's length in time depends on where it starts in the file: keep both edges by sizing the source to it.
    let n = if is_warped(c) {
        let n = ticks_to_src(song, c, src_to_ticks(song, c, c.span.n, c.span.o), o);
        frames_of(song, c).map_or(n, |f| n.min((f - o).max(0.0)))
    } else { c.span.n };
    Some(Span { o, n, ..c.span.clone() })
}

/// A stretch: the new span, warp state, Seg. BPM and the length as a percent of what it was.
#[derive(Debug, Clone)]
pub struct Stretch { pub span: Span, pub warp: Warp, pub wb: f64, pub pct: f64 }

/// The clip's tempo: its Seg. BPM when warped, else the project's where it starts (model.ts clipBpm).
fn clip_bpm(song: &Song, c: &Clip) -> f64 { if is_warped(c) { c.wb.unwrap() } else { map_of(song).bpm_at(c.span.s) } }

/// TCE Trim: the dragged edge (`left`: the start) to `edge` ticks, the other edge staying.
pub fn stretch(song: &Song, c: &Clip, left: bool, edge: f64) -> Option<Stretch> {
    if !can(c) { return None; }
    let o = &c.span;
    let l0 = src_to_ticks(song, c, o.n, o.o);
    let end0 = o.s + l0;
    let min = PPQ / 8.0;
    let want = if left { (end0 - edge.max(0.0)).max(min) } else { (edge - o.s).max(min) };
    // Length grows in step with the Seg. BPM (markers scale with it), so one measure at a known tempo tells the tempo.
    let old = c.wb.filter(|b| *b != 0.0);
    let w0 = if is_warped(c) { c.wb.unwrap() } else { old.unwrap_or_else(|| clip_bpm(song, c)) };
    let warp = Warp { on: true, mode: c.warp.as_ref().map_or("complex".into(), |w| w.mode.clone()), transpose: c.warp.as_ref().map_or(0.0, |w| w.transpose), formants: c.warp.as_ref().is_some_and(|w| w.formants) };
    let with = |wb: f64| {
        let mut k = c.clone();
        k.warp = Some(warp.clone());
        k.wb = Some(wb);
        if let Some(old) = old { for m in &mut k.wm { m.b = m.b * wb / old; } }
        k
    };
    let base = src_to_ticks(song, &with(w0), o.n, o.o);
    let wb = (w0 * want / base).clamp(20.0, 999.0);
    let l = src_to_ticks(song, &with(wb), o.n, o.o);
    let span = if left { Span { s: (end0 - l).round().max(0.0), ..o.clone() } } else { o.clone() };
    Some(Stretch { span, warp, wb, pct: (l / l0 * 1000.0).round() / 10.0 })
}

impl EditDoc {
    /// Slips the audio of each clip `dbeats` under it, one Undo step. True when any moved.
    pub fn slip(&mut self, ids: &[String], dbeats: f64) -> bool {
        let song = self.song();
        let moves: Vec<(String, Span)> = ids.iter().filter_map(|id| { let c = song.clips.iter().find(|c| &c.id == id)?; Some((id.clone(), slip_span(&song, c, dbeats)?)) }).collect();
        if moves.is_empty() { return false; }
        self.ed.tx("Slip Clip", |e| for (id, span) in moves { e.set_span(&id, span, false); });
        self.dirty = true;
        true
    }
    /// Stretches one clip's start or end edge to `edge_beats`, one Undo step.
    pub fn stretch(&mut self, id: &str, left: bool, edge_beats: f64) -> bool {
        let song = self.song();
        let Some(st) = song.clips.iter().find(|c| c.id == id).and_then(|c| stretch(&song, c, left, (edge_beats * PPQ).round())) else { return false };
        self.ed.tx("Stretch Clip", |e| { e.set_warp(id, &st.warp, Some(st.wb)); e.set_span(id, st.span, false); });
        self.dirty = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> (tempfile::TempDir, EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Slip").unwrap().togeda;
        (dir, EditDoc::open(&path, "t").unwrap())
    }
    fn audio(s: &Song) -> Clip { (**s.clips.iter().find(|c| c.notes.is_none() && c.blob.is_some() && !c.midi).unwrap()).clone() }

    #[test]
    fn slip_moves_the_audio_not_the_clip() {
        let (_d, mut d) = doc();
        let c = audio(&d.song());
        let before = (c.span.s, c.span.n);
        // Dragged left: the audio earlier, so the clip plays from later in the file.
        let some = slip_span(&d.song(), &c, -1.0);
        if let Some(s) = &some { assert_eq!((s.s, s.n), before); assert!(s.o > c.span.o); }
        let moved = d.slip(&[c.id.clone()], -1.0);
        let after = audio(&d.song());
        assert_eq!(moved, some.is_some());
        assert_eq!((after.span.s, after.span.n), before);
        assert!(after.span.o >= 0.0);
    }

    #[test]
    fn slip_of_a_warped_clip_keeps_both_edges() {
        let (_d, d) = doc();
        let s = d.song();
        let mut c = audio(&s);
        let r = s.rate;
        // Markers at 0, 1 s and 2 s of the file land on beats 0, 1 and 3: the second second is twice as long.
        c.warp = Some(Warp { on: true, mode: "complex".into(), transpose: 0.0, formants: false });
        c.wb = Some(60.0);
        c.wm = vec![project::tempo::WarpMarker { f: 0.0, b: 0.0 }, project::tempo::WarpMarker { f: r, b: 1.0 }, project::tempo::WarpMarker { f: 2.0 * r, b: 3.0 }];
        c.span.o = r;
        c.span.n = r;
        let l0 = src_to_ticks(&s, &c, c.span.n, c.span.o);
        let sp = slip_span(&s, &c, 0.5).expect("slips");
        assert!(sp.o < c.span.o);
        let mut after = c.clone();
        after.span = sp.clone();
        let l1 = src_to_ticks(&s, &after, sp.n, sp.o);
        assert!((l1 - l0).abs() < 4.0, "{l1} vs {l0}");
        assert_eq!(sp.s, c.span.s);
    }

    #[test]
    fn a_midi_clip_slides_its_notes_unless_it_loops() {
        let (_d, d) = doc();
        let s = d.song();
        let mut c = audio(&s);
        c.midi = true;
        c.blob = None;
        c.notes = Some(vec![]);
        c.warp = Some(Warp { on: true, mode: "beats".into(), transpose: 0.0, formants: false });
        c.wb = Some(120.0);
        c.wm = vec![];
        let sp = slip_span(&s, &c, -1.0).expect("notes slide earlier");
        assert!(sp.o > c.span.o);
        assert_eq!(sp.s, c.span.s);
        assert!(stretch(&s, &c, false, c.span.s + 4.0 * PPQ).is_none(), "MIDI clips don't stretch");
        c.ml = Some((0.0, 4.0 * PPQ));
        assert!(slip_span(&s, &c, -1.0).is_none(), "a looping MIDI clip keeps its notes");
    }

    #[test]
    fn slip_never_leaves_the_file() {
        let (_d, d) = doc();
        let s = d.song();
        let mut c = audio(&s);
        c.span.o = 0.0;
        assert!(slip_span(&s, &c, 4.0).is_none(), "earlier than the file's start");
        let max = frames_of(&s, &c).map(|f| f - c.span.n);
        if let Some(max) = max.filter(|m| *m > 0.0) {
            c.span.o = max;
            assert!(slip_span(&s, &c, -4.0).is_none(), "later than the file's end");
        }
    }

    #[test]
    fn stretch_turns_warp_on_and_keeps_the_other_edge() {
        let (_d, mut d) = doc();
        let s = d.song();
        let c = audio(&s);
        let l0 = src_to_ticks(&s, &c, c.span.n, c.span.o);
        let end0 = c.span.s + l0;
        // The end dragged to double the length.
        let st = stretch(&s, &c, false, c.span.s + l0 * 2.0).unwrap();
        assert_eq!(st.span, c.span);
        assert!(st.warp.on && st.warp.mode == "complex");
        assert!((st.pct - 200.0).abs() < 1.0, "{}", st.pct);
        // The start dragged later by a quarter: the end stays.
        let left = stretch(&s, &c, true, c.span.s + l0 * 0.25).unwrap();
        assert!((left.span.s - (c.span.s + l0 * 0.25)).abs() < 2.0 || left.wb == 20.0 || left.wb == 999.0);
        let id = c.id.clone();
        assert!(d.stretch(&id, false, (c.span.s + l0 * 2.0) / PPQ));
        let after = audio(&d.song());
        assert!(is_warped(&after));
        let len = src_to_ticks(&d.song(), &after, after.span.n, after.span.o);
        assert!((len - l0 * 2.0).abs() < 8.0, "{len} vs {}", l0 * 2.0);
        assert_eq!(after.span.s + 0.0, c.span.s);
        let _ = end0;
    }

    #[test]
    fn keys_are_control_plus_cmd_or_shift() {
        assert!(!slip_keys(false, true, true, false));
        assert!(!slip_keys(true, true, true, true));
        assert!(slip_keys(true, true, true, false));
    }
}

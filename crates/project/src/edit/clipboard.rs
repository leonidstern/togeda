//! Cut, Copy and Paste on a range of time (Pro Tools' Edit window; the page's `pasteClips` and `clearRange`): what a
//! range holds comes out as pieces (`range_pieces`), is cleared from its tracks, and pieces go back in at any place,
//! over whatever is there. Protected tracks are skipped, MIDI and audio stay apart. Each call is one commit.
use super::clips::{lane_key, Work};
use super::*;
use std::collections::HashSet;

impl Editor {
    /// Takes the audio and notes between ticks `s` and `e` out of `tracks` (the arrangement, not take lanes); clips
    /// across an edge are trimmed or split there.
    pub fn clear_range(&mut self, tracks: &[String], s: f64, e: f64) { self.clear_range_with(tracks, s, e, true); }
    /// `clear_range`, committing only when asked (Consolidate adds its clip before the one commit).
    pub fn clear_range_with(&mut self, tracks: &[String], s: f64, e: f64, commit: bool) {
        if e <= s { return; }
        let song = self.song();
        let mut work = Work::new(&song.clips);
        work.index(&HashSet::new());
        let mut seen = HashSet::new();
        for t in tracks {
            if self.shut(t) || !seen.insert(lane_key(t, &None)) { continue; }
            self.clear_span(&song, t, &None, s, e, &HashSet::new(), &mut work);
        }
        if commit { self.commit(); }
    }

    /// Puts copies of clips in at the given spans (each clip's sound and notes come along), over what is there.
    /// Returns the new clips.
    pub fn paste_clips(&mut self, items: Vec<(Clip, Span)>) -> Vec<String> {
        if items.is_empty() { return vec![]; }
        self.paste_pieces(items)
    }
}

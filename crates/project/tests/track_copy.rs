//! Copies of tracks (Duplicate Track, Import Tracks, Save as New Project: copy_tracks_from; was
//! web/scripts/track-copy-test.mjs) play their clips where the source plays them, also after Delete Time moved them
//! (those moves live in dt:<id> counters keyed by the source clip's id).
use togeda_project::edit::trackcopy::CopyOpts;
use togeda_project::edit::{Editor, Env, NewClip};

const BAR: f64 = 4.0 * 960.0;
fn at(ed: &Editor, track: &str) -> Vec<f64> { ed.song().clips.iter().filter(|c| c.span.t == track).map(|c| c.span.s / BAR).collect() }

#[test]
fn a_copy_plays_the_fill_where_delete_time_moved_it() {
    let mut src = Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000));
    let drums = src.add_track("Drums", None, None);
    src.add_clip(NewClip::audio(&drums, 8.0 * BAR, &"a".repeat(64), 48000.0, "Fill"), true);
    src.delete_time(2.0 * BAR, 4.0 * BAR);
    assert_eq!(at(&src, &drums), [6.0], "Delete Time moved the fill to bar 6");
    // Duplicate Track copies through a fork of the project (timeline_verbs.rs).
    let scratch = Editor::new(src.doc.fork(), None, "duplicate", Env::fixed_from(1_700_000_000_000.0, 2000));
    let dup = src.copy_tracks_from(&scratch, &CopyOpts { ids: vec![drums.clone()], ..Default::default() });
    assert_eq!(at(&src, &dup.tracks[0]), [6.0], "Duplicate Track: the copy's fill is at bar 6 too");
    let mut dst = Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 3000));
    let made = dst.copy_tracks_from(&src, &CopyOpts { ids: vec![drums.clone()], ..Default::default() });
    assert_eq!(at(&dst, &made.tracks[0]), [6.0], "Import Tracks / Save as New Project: the fill is at bar 6");
}

//! Separate Clip on Grid and at Transients (edit::cutting + Editor::cut_into). No Node needed.
use loro::LoroDoc;
use togeda_project::edit::cutting::{self, Hit};
use togeda_project::edit::{Editor, Env, NewClip};

fn fresh() -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "u1", Env::fixed(1_700_000_000_000.0))
}
const BAR: f64 = 3840.0; // 2 s at 120 BPM

#[test]
fn on_grid_cuts_a_clip_at_every_beat_and_keeps_every_frame() {
    let mut ed = fresh();
    let t = ed.add_track("Drums", None, None);
    ed.add_clip(NewClip::audio(&t, 0.0, "h", 4.0 * 48000.0, "loop"), true); // 2 bars
    let song = ed.song();
    let c = song.clips.iter().find(|c| c.span.t == t).unwrap().clone();
    let lines = cutting::grid_lines(&song, 0.0, 2.0 * BAR, BAR / 4.0);
    assert_eq!(lines.len(), 9, "beats 1 to 9, both edges in");
    let pieces = cutting::pieces_at(&song, [&*c], |_| lines.clone(), None);
    assert_eq!(pieces.len(), 1);
    let ps = &pieces[0].1;
    assert_eq!(ps.len(), 8, "the edges are no cuts");
    assert_eq!(ps[0], (0.0, 24000.0));
    assert_eq!(ps.last().unwrap().1, 4.0 * 48000.0);
    ed.cut_into(&pieces);
    let song = ed.song();
    let mut got: Vec<_> = song.clips.iter().filter(|c| c.span.t == t).map(|c| (c.span.s, c.end_tick)).collect();
    got.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(got.len(), 8);
    assert_eq!(got[1], (BAR / 4.0, BAR / 2.0));
    assert!(got.windows(2).all(|w| w[0].1 == w[1].0), "nothing moves, nothing is lost");
}

#[test]
fn at_transients_cuts_just_before_each_loud_hit_inside_the_range() {
    let mut ed = fresh();
    let t = ed.add_track("Drums", None, None);
    ed.add_clip(NewClip::audio(&t, 0.0, "h", 4.0 * 48000.0, "loop"), true);
    let song = ed.song();
    let c = song.clips.iter().find(|c| c.span.t == t).unwrap().clone();
    let hits = vec![
        Hit { track: t.clone(), tick: BAR / 2.0, db: -6.0 },
        Hit { track: t.clone(), tick: BAR, db: -50.0 }, // too quiet
        Hit { track: t.clone(), tick: 1.5 * BAR, db: -3.0 },
    ];
    let pre = cutting::ticks_for(&song, 0.0, cutting::PRE_HIT);
    let at: Vec<f64> = cutting::cuts(&hits, Some(&t), 0.5, 10.0, 0.0, 2.0 * BAR).into_iter().map(|x| x - pre).collect();
    // A range over bar 2 only keeps the cut at 1.5 bars.
    let pieces = cutting::pieces_at(&song, [&*c], |_| at.clone(), Some((BAR, 2.0 * BAR)));
    assert_eq!(pieces[0].1, vec![(0.0, 144000.0 - 96.0), (144000.0 - 96.0, 192000.0)]);
}

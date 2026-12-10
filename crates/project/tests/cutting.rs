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

#[test]
fn quantize_slices_move_the_same_cuts_on_every_track_and_fill_the_gaps() {
    use togeda_project::edit::quantize::Move;
    let mut ed = fresh();
    let (a, b) = (ed.add_track("Kick", None, None), ed.add_track("Snare", None, None));
    ed.add_clip(NewClip::audio(&a, 0.0, "h", 4.0 * 48000.0, "kick"), true);
    ed.add_clip(NewClip::audio(&b, 0.0, "h2", 4.0 * 48000.0, "snare"), true);
    // A hit 30 ticks late at beat 2 goes onto it; nothing else moves.
    let mv = [Move { from: 990.0, to: 960.0 }, Move { from: 1920.0, to: 1920.0 }];
    let made = ed.slice_audio(&[a.clone(), b.clone()], 0.0, 2.0 * BAR, &mv, true, 240.0);
    assert_eq!(made.len(), 4, "two cuts on each track");
    let song = ed.song();
    for t in [&a, &b] {
        let mut got: Vec<_> = song.clips.iter().filter(|c| &c.span.t == t).map(|c| (c.span.s, c.end_tick, c.xf)).collect();
        got.sort_by(|x, y| x.0.total_cmp(&y.0));
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].0, 0.0);
        assert_eq!(got[0].1, 960.0, "the first piece is trimmed where the moved one now starts");
        assert_eq!(got[1].0, 960.0);
        assert_eq!(got[1].2, Some(240.0), "the cut crossfades");
        assert!(got[2].0 <= 1920.0, "the gap the move left is filled: {got:?}");
        assert_eq!(got[2].1, 2.0 * BAR);
    }
    ed.undo();
    assert_eq!(ed.song().clips.len(), 2, "one Undo step");
}

#[test]
fn quantize_by_warp_markers_pins_each_hit_on_its_line() {
    use togeda_project::edit::quantize::Move;
    let mut ed = fresh();
    let t = ed.add_track("Drums", None, None);
    ed.add_clip(NewClip::audio(&t, 0.0, "h", 4.0 * 48000.0, "loop"), true);
    ed.tx("Quantize Audio", |e| e.pin_hits(&[t.clone()], 0.0, 2.0 * BAR, &[Move { from: 990.0, to: 960.0 }], |_| Some(4.0 * 48000.0)));
    let song = ed.song();
    let c = song.clips.iter().find(|c| c.span.t == t).unwrap();
    assert!(c.warp.as_ref().is_some_and(|w| w.on), "warped first");
    assert_eq!(c.wm.len(), 3, "the range's edges and the hit: {:?}", c.wm);
    let hit = c.wm.iter().find(|m| m.f == (990.0f64 / 960.0 * 24000.0).round()).expect("a marker on the hit");
    assert!((hit.b - 1.0).abs() < 1e-9, "the hit plays on beat 2: {hit:?}");
    assert_eq!((c.span.s, c.end_tick), (0.0, 2.0 * BAR), "the clip keeps its place");
}

#[test]
fn slice_to_midi_track_on_grid_makes_a_kit_track_playing_where_the_audio_was() {
    use togeda_project::edit::kit::{self, Mode, Piece};
    let mut ed = fresh();
    let t = ed.add_track("Drums", None, None);
    ed.add_clip(NewClip::audio(&t, BAR, "h", 2.0 * 48000.0, "loop"), true); // bar 2, one bar long
    let song = ed.song();
    let c = song.clips.iter().find(|c| c.span.t == t).unwrap().clone();
    // Four beats, the second the same audio as the first (so one pad).
    let pieces: Vec<Piece> = [(0.0, 24000.0), (0.0, 24000.0), (48000.0, 72000.0), (72000.0, 96000.0)]
        .iter().map(|&(a, b)| Piece { clip: c.id.clone(), a, b }).collect();
    let plan = kit::plan(&song, &pieces).unwrap();
    assert_eq!(plan.pieces.len(), 3);
    let l = kit::layout(&plan, Mode::Chops, None, None).unwrap();
    assert_eq!(l.pads.iter().map(|p| (p.key, p.name.as_str())).collect::<Vec<_>>(), vec![(36, "Slice 01"), (37, "Slice 02"), (38, "Slice 03")]);
    let hashes: Vec<String> = ["a", "b", "c"].iter().map(|x| x.repeat(64)).collect();
    let (track, key, clip) = ed.place_kit(&l, &hashes, "loop Kit", Some(&t), true, None).unwrap();
    let song = ed.song();
    let tr = song.tracks.iter().find(|x| x.id == track).unwrap();
    assert!(tr.midi);
    let slot = tr.fx.iter().find(|f| f.key == key).unwrap();
    assert!(slot.inst && slot.kit && slot.plugin == kit::SAMPLER_ID);
    let mc = song.clips.iter().find(|x| x.id == clip).unwrap();
    assert_eq!((mc.span.s, mc.end_tick), (BAR, 2.0 * BAR), "on whole bars around the audio");
    let mut notes: Vec<(i64, f64)> = mc.notes.as_ref().unwrap().iter().map(|n| (n.p, n.t)).collect();
    notes.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(notes, vec![(36, 0.0), (36, 0.0), (37, BAR / 2.0), (38, 3.0 * BAR / 4.0)]);
}

#[test]
fn a_cut_past_the_limit_is_refused_with_the_count_and_changes_nothing() {
    // Leo 2026-12-04, "refuse": an hour-long clip on a fine grid made tens of thousands of clips (monkey 2026-12-04).
    let mut ed = fresh();
    let t = ed.add_track("Long", None, None);
    ed.add_clip(NewClip::audio(&t, 0.0, "h", 600.0 * 48000.0, "long"), true); // 300 bars
    let song = ed.song();
    let c = song.clips.iter().find(|c| c.span.t == t).unwrap().clone();
    let lines = cutting::grid_lines(&song, 0.0, 300.0 * BAR, BAR / 16.0);
    let pieces = cutting::pieces_at(&song, [&*c], |_| lines.clone(), None);
    assert_eq!(cutting::piece_count(&pieces), 4800);
    assert_eq!(cutting::too_many(&pieces, "On Grid", "Select less or widen the grid.").as_deref(),
        Some("On Grid would make 4,800 pieces; the limit is 1,000. Select less or widen the grid."));
    let small = cutting::pieces_at(&song, [&*c], |_| lines.iter().copied().take(cutting::MAX_PIECES).collect(), None);
    assert_eq!(cutting::too_many(&small, "On Grid", ""), None, "1,000 pieces is still fine");
    assert_eq!(cutting::thousands(18400), "18,400");
    assert_eq!(cutting::thousands(999), "999");
    // The callers check before cutting: the song is as it was.
    assert_eq!(ed.song().clips.len(), 1);
}

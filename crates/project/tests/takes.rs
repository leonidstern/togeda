//! Take lanes: Copy to Main and Delete on a take's selection (model.ts copyToMain, clearTake). No Node needed.
use loro::LoroDoc;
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
fn take(track: &str, lane: &str, tick: f64, secs: f64, name: &str) -> NewClip {
    NewClip { lane: Some(lane.into()), ..NewClip::audio(track, tick, "h", secs * 48000.0, name) }
}
const BAR: f64 = 3840.0; // 2 s at 120 BPM

#[test]
fn copy_to_main_then_delete_on_the_take_keeps_what_plays() {
    let mut ed = fresh();
    let t = ed.add_track("Vox", None, None);
    let l1 = ed.add_lane(&t, "Take 1", "", "", true);
    let l2 = ed.add_lane(&t, "Take 2", "", "", true);
    ed.add_clip(take(&t, &l1, 0.0, 8.0, "a"), true);
    ed.add_clip(take(&t, &l2, 0.0, 8.0, "b"), true);
    // Bar 2 of Take 2 plays on the track; the rest plays Take 1.
    ed.copy_to_main(&t, BAR, 2.0 * BAR, &l2, true);
    let pieces = |ed: &Editor| {
        let song = ed.song();
        let tr = song.tracks.iter().find(|x| x.id == t).unwrap().clone();
        Editor::comp_pieces(&song, &tr, None).into_iter().map(|(c, s, e)| (c.lane.clone().unwrap(), s, e)).collect::<Vec<_>>()
    };
    assert_eq!(pieces(&ed), vec![(l1.clone(), 0.0, BAR), (l2.clone(), BAR, 2.0 * BAR), (l1.clone(), 2.0 * BAR, 4.0 * BAR)]);
    // Deleting bars 1-2 of Take 2: the comp's part from it stays as the track's own clip.
    let kept = ed.clear_take(&t, &l2, 0.0, 2.0 * BAR, true);
    assert_eq!(kept, vec![(BAR, 2.0 * BAR)]);
    let song = ed.song();
    let own: Vec<_> = song.clips.iter().filter(|c| c.span.t == t && c.lane.is_none()).map(|c| (c.span.s, c.end_tick)).collect();
    assert_eq!(own, vec![(BAR, 2.0 * BAR)]);
    let take2: Vec<_> = song.clips.iter().filter(|c| c.lane.as_deref() == Some(l2.as_str())).map(|c| (c.span.s, c.end_tick)).collect();
    assert_eq!(take2, vec![(2.0 * BAR, 4.0 * BAR)], "Take 2 keeps only what was after the selection");
    // One Undo step brings Take 2 back whole.
    ed.undo().unwrap();
    assert!(ed.song().clips.iter().any(|c| c.lane.as_deref() == Some(l2.as_str()) && c.span.s == 0.0));
}

#[test]
fn a_loop_recording_makes_a_lane_per_pass_and_the_last_whole_one_plays() {
    use togeda_project::edit::TakePass;
    let mut ed = fresh();
    let t = ed.add_track("Vox", None, None);
    let f = 2.0 * 48000.0; // a bar's frames
    // Started half a bar into a 2-bar loop: a short first pass, two whole ones, a short last one.
    let passes = [
        TakePass { tick: BAR / 2.0, offset: 0.0, frames: 1.5 * f, whole: false },
        TakePass { tick: 0.0, offset: 1.5 * f, frames: 2.0 * f, whole: true },
        TakePass { tick: 0.0, offset: 3.5 * f, frames: 2.0 * f, whole: true },
        TakePass { tick: 0.0, offset: 5.5 * f, frames: 0.5 * f, whole: false },
    ];
    let lanes = ed.add_takes(&t, "h", "Vox take 1", "u1", "Recorded from In 1-2", &passes, true);
    assert_eq!(lanes.len(), 4);
    let song = ed.song();
    let tr = song.tracks.iter().find(|x| x.id == t).unwrap().clone();
    assert_eq!(tr.lanes.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Take 1", "Take 2", "Take 3", "Take 4"]);
    let third = song.clips.iter().find(|c| c.lane.as_deref() == Some(lanes[2].as_str())).unwrap();
    assert_eq!((third.span.o, third.name.as_str()), (3.5 * f, "Vox take 3"));
    let plays: Vec<_> = Editor::comp_pieces(&song, &tr, None).into_iter().map(|(c, s, e)| (c.lane.clone().unwrap(), s, e)).collect();
    assert_eq!(plays, vec![(lanes[2].clone(), 0.0, 2.0 * BAR)]);
    // One take, no loop: named as the file, and it plays.
    let mut ed = fresh();
    let t = ed.add_track("Gtr", None, None);
    let one = ed.add_takes(&t, "h", "Gtr take 1", "u1", "Scratch take", &[TakePass { tick: BAR, offset: 0.0, frames: f, whole: true }], true);
    let song = ed.song();
    let tr = song.tracks.iter().find(|x| x.id == t).unwrap().clone();
    assert_eq!(Editor::comp_pieces(&song, &tr, None).len(), 1);
    assert_eq!(song.clips.iter().find(|c| c.lane.as_deref() == Some(one[0].as_str())).unwrap().name, "Gtr take 1");
}

#[test]
fn a_left_trimmed_gain_line_starts_at_the_lines_value() {
    use togeda_project::edit::ClipFields;
    let mut ed = fresh();
    let t = ed.add_track("Vox", None, None);
    let id = ed.add_clip(NewClip::audio(&t, 0.0, "h", 48000.0 * 8.0, "a"), true);
    ed.set_clip(&id, ClipFields { gp: Some(vec![(100.0, 0.0), (200.0, 6.0)]), ..Default::default() });
    let song = ed.song();
    let mut c = (**song.clips.iter().find(|c| c.id == id).unwrap()).clone();
    // Trimmed from the left to frame 150: the line there is 3 dB, and it rises to 6 dB over the next 50 frames.
    c.span.o = 150.0;
    c.span.n -= 150.0;
    let pts = togeda_project::clip_gain_points(&song, &c);
    assert_eq!(pts.len(), 2, "{pts:?}");
    assert_eq!(pts[0], (0.0, 3.0));
    assert_eq!(pts[1].1, 6.0);
    // Untrimmed: both points as they are.
    c.span.o = 0.0;
    assert_eq!(togeda_project::clip_gain_points(&song, &c).iter().map(|p| p.1).collect::<Vec<_>>(), vec![0.0, 6.0]);
}

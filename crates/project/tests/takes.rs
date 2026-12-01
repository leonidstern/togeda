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

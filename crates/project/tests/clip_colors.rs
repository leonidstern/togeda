//! Coloring a time selection across clips (issue 920): splits at the edges, colors only the parts inside,
//! skips locked clips and take lanes, and clears back to the track's color with None.
use std::path::Path;
use togeda_project::edit::{Editor, Env};
use togeda_project::types::{Clip, Span};

const BAR: f64 = 4.0 * 960.0;

fn open(peer: u64) -> Editor {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/demo.togeda");
    let ed = Editor::open(&p, "u1", Env::fixed_from(1_700_000_000_000.0, peer * 1000)).unwrap();
    ed.doc.set_peer_id(peer).unwrap();
    ed
}

fn track_clips(ed: &Editor, track: &str) -> Vec<Clip> {
    let mut list: Vec<Clip> = ed.song().clips.iter().filter(|c| c.span.t == track).map(|c| (**c).clone()).collect();
    list.sort_by(|a, b| a.span.s.total_cmp(&b.span.s));
    list
}

#[test]
fn color_range_splits_and_colors_only_the_middle() {
    let mut ed = open(1);
    let t = ed.add_midi_track("Lead", None, None);
    ed.add_midi_clip(&t, 0.0, 8.0 * BAR, None, &[(60, 0.0, 480.0, 100)], None, true).unwrap();

    let colored = ed.tx("Clip Color", |e| e.color_range(&[t.clone()], 2.0 * BAR, 4.0 * BAR, Some(3)));
    let clips = track_clips(&ed, &t);
    assert_eq!(clips.len(), 3, "bars 1-9 split at bars 3 and 5 gives three clips");
    assert_eq!(clips.iter().map(|c| c.color).collect::<Vec<_>>(), vec![None, Some(3), None]);
    assert_eq!(colored, vec![clips[1].id.clone()]);
    assert_eq!((clips[0].span.s, clips[1].span.s, clips[2].span.s), (0.0, 2.0 * BAR, 4.0 * BAR));

    ed.undo().unwrap();
    let back = track_clips(&ed, &t);
    assert_eq!(back.len(), 1, "one Undo puts the split and color back");
    assert_eq!(back[0].color, None);
}

#[test]
fn color_range_colors_a_clip_fully_inside_without_splitting() {
    let mut ed = open(1);
    let t = ed.add_midi_track("Keys", None, None);
    let id = ed.add_midi_clip(&t, 2.0 * BAR, 2.0 * BAR, None, &[(64, 0.0, 480.0, 100)], None, true).unwrap();

    let colored = ed.color_range(&[t.clone()], 1.0 * BAR, 6.0 * BAR, Some(4));
    let clips = track_clips(&ed, &t);
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].id, id);
    assert_eq!(clips[0].color, Some(4));
    assert_eq!(colored, vec![id]);
}

#[test]
fn color_range_leaves_locked_clips_whole_and_uncolored() {
    let mut ed = open(1);
    let t1 = ed.add_midi_track("Locked Wide", None, None);
    let c1 = ed.add_midi_clip(&t1, 0.0, 8.0 * BAR, None, &[(60, 0.0, 480.0, 100)], None, true).unwrap();
    let t2 = ed.add_midi_track("Locked Inside", None, None);
    let c2 = ed.add_midi_clip(&t2, 2.0 * BAR, 2.0 * BAR, None, &[(60, 0.0, 480.0, 100)], None, true).unwrap();
    ed.set_clip_look(&[c1.clone(), c2.clone()], None, None, Some(true));

    let colored = ed.color_range(&[t1.clone(), t2.clone()], 2.0 * BAR, 4.0 * BAR, Some(2));
    assert!(colored.is_empty());
    let clips1 = track_clips(&ed, &t1);
    let clips2 = track_clips(&ed, &t2);
    assert_eq!(clips1.len(), 1);
    assert_eq!((clips1[0].id.as_str(), clips1[0].color), (c1.as_str(), None));
    assert_eq!(clips2.len(), 1);
    assert_eq!((clips2[0].id.as_str(), clips2[0].color), (c2.as_str(), None));
}

#[test]
fn color_range_none_clears_to_track_color() {
    let mut ed = open(1);
    let t = ed.add_midi_track("Pad", None, None);
    let id = ed.add_midi_clip(&t, 0.0, 8.0 * BAR, None, &[(60, 0.0, 480.0, 100)], None, true).unwrap();
    ed.set_clip_look(&[id], None, Some(Some(3)), None);

    let cleared = ed.color_range(&[t.clone()], 2.0 * BAR, 4.0 * BAR, None);
    let clips = track_clips(&ed, &t);
    assert_eq!(clips.len(), 3);
    assert_eq!(clips.iter().map(|c| c.color).collect::<Vec<_>>(), vec![Some(3), None, Some(3)]);
    assert_eq!(cleared, vec![clips[1].id.clone()]);
}

#[test]
fn color_range_works_on_audio_clips_and_skips_take_lanes() {
    let mut ed = open(1);
    let song = ed.song();
    let src = song.clips.iter()
        .find(|c| c.blob.is_some() && c.lane.is_none() && !c.lock && c.end_tick - c.span.s > 960.0)
        .expect("an unlocked audio clip")
        .clone();
    let audio = ed.add_track("Audio", None, None);
    let aid = ed.copy_clip(&src.id, Span { t: audio.clone(), s: 0.0, ..src.span.clone() }).unwrap();
    ed.set_clip_look(&[aid.clone()], None, Some(None), None);
    let end = ed.song().clips.iter().find(|c| c.id == aid).unwrap().end_tick;
    let (s, e) = ((end / 4.0).round(), (end * 3.0 / 4.0).round());

    let colored = ed.color_range(&[audio.clone()], s, e, Some(5));
    let clips = track_clips(&ed, &audio);
    assert_eq!(clips.len(), 3);
    assert_eq!(clips.iter().map(|c| c.color).collect::<Vec<_>>(), vec![None, Some(5), None]);
    assert_eq!(colored, vec![clips[1].id.clone()]);

    let midi = ed.add_midi_track("Takes", None, None);
    let lane = ed.add_lane(&midi, "Take 1", "u1", "rec", true);
    let take_clip = ed.add_midi_clip(&midi, 0.0, 8.0 * BAR, None, &[(60, 0.0, 480.0, 100)], Some(&lane), true).unwrap();
    assert!(ed.color_range(&[midi.clone()], 2.0 * BAR, 4.0 * BAR, Some(6)).is_empty());
    let take_clips = track_clips(&ed, &midi);
    assert_eq!(take_clips.len(), 1);
    assert_eq!((take_clips[0].id.as_str(), take_clips[0].color), (take_clip.as_str(), None));
}

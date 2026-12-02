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

// Takes edit like Live's and Pro Tools' (model.ts keepComp, Leo 2026-11-08; was web/scripts/takes-edit-test.mjs): a take
// moved, trimmed, given gain, deleted, dragged to another lane or onto the track, and the comp sounds the same. What it
// plays is "which file, which frame" at each beat along the track.
mod keep_comp {
    use super::*;
    use togeda_project::edit::clips::{ClipFields, Move};
    use togeda_project::edit::ticks_to_src;
    use togeda_project::types::Span;
    const PPQ: f64 = 960.0;

    struct Setup { ed: Editor, tr: String, l2: String, t1: String, t2: String, t3: String }
    fn setup() -> Setup {
        let mut ed = fresh();
        let tr = ed.add_track("Vocals", None, None);
        let l1 = ed.add_lane(&tr, "Take 1", "anna", "", true);
        let l2 = ed.add_lane(&tr, "Take 2", "anna", "", true);
        let l3 = ed.add_lane(&tr, "Take 3", "anna", "", true);
        let fr = 48000.0 * 32.0;
        let mk = |ed: &mut Editor, lane: &str, tick: f64, blob: &str, frames: f64| ed.add_clip(NewClip { lane: Some(lane.into()), ..NewClip::audio(&tr, tick, &blob.repeat(64), frames, lane) }, true);
        let t1 = mk(&mut ed, &l1, 0.0, "a", fr);
        let t2 = mk(&mut ed, &l2, 0.0, "b", fr);
        let t3 = mk(&mut ed, &l3, 2.0 * BAR, "c", fr / 4.0);
        ed.copy_to_main(&tr, 2.0 * BAR, 5.0 * BAR, &l2, true);
        ed.copy_to_main(&tr, 3.0 * BAR, 4.0 * BAR, &l3, true);
        Setup { ed, tr, l2, t1, t2, t3 }
    }
    fn heard(ed: &Editor, track: &str) -> Vec<String> {
        let song = ed.song();
        let t = song.tracks.iter().find(|x| x.id == track).unwrap().clone();
        let pieces = Editor::comp_pieces(&song, &t, None);
        let own: Vec<&togeda_project::types::Clip> = song.clips.iter().filter(|c| c.span.t == track && c.lane.is_none()).map(|c| &**c).collect();
        let mut out = vec![];
        let mut tick = PPQ / 2.0;
        while tick < 16.0 * BAR {
            let mut at: Vec<String> = pieces.iter().filter(|(_, s, e)| tick >= *s && tick < *e).map(|(c, _, _)| *c)
                .chain(own.iter().copied().filter(|c| tick >= c.span.s && tick < c.end_tick))
                .map(|c| format!("{}@{}:{}", &c.blob.as_deref().unwrap_or("-")[..1], c.span.o + ticks_to_src(&song, c, tick - c.span.s, c.span.o), c.gain_db)).collect();
            at.sort();
            out.push(if at.is_empty() { "-".into() } else { at.join("+") });
            tick += PPQ;
        }
        out
    }
    fn span(ed: &Editor, id: &str) -> Span { ed.song().clips.iter().find(|c| c.id == id).unwrap().span.clone() }

    #[test]
    fn moving_trimming_gain_and_deleting_a_used_take_keep_the_comp() {
        let mut s = setup();
        let before = heard(&s.ed, &s.tr);
        assert_eq!(before.iter().map(|x| &x[..1]).collect::<std::collections::BTreeSet<_>>().len(), 3, "the comp plays three takes: {before:?}");
        let c = span(&s.ed, &s.t2);
        s.ed.place_clips(vec![Move { id: s.t2.clone(), span: Span { s: c.s + 2.0 * BAR, ..c }, lane: None }], false);
        assert_eq!(heard(&s.ed, &s.tr), before, "moving a used take keeps the comp");
        assert_eq!(span(&s.ed, &s.t2).s, 2.0 * BAR);

        let mut s = setup();
        let c = span(&s.ed, &s.t2);
        let cut = { let song = s.ed.song(); let cl = song.clips.iter().find(|x| x.id == s.t2).unwrap().clone(); ticks_to_src(&song, &cl, 3.0 * BAR, cl.span.o) };
        s.ed.set_span(&s.t2, Span { s: c.s + 3.0 * BAR, o: c.o + cut, n: c.n - cut, ..c }, true);
        assert_eq!(heard(&s.ed, &s.tr), before, "trimming a used take keeps the comp");

        let mut s = setup();
        s.ed.set_clip(&s.t2, ClipFields { gain_db: Some(-6.0), ..Default::default() });
        assert_eq!(heard(&s.ed, &s.tr), before, "gain on a used take keeps the comp");
        let own = s.ed.song().clips.iter().filter(|c| c.lane.is_none()).count();
        s.ed.set_clip(&s.t2, ClipFields { name: Some("Lead".into()), ..Default::default() });
        assert_eq!(s.ed.song().clips.iter().filter(|c| c.lane.is_none()).count(), own, "a rename doesn't copy anything");

        let mut s = setup();
        s.ed.soft_delete(&[s.t2.clone()]);
        assert_eq!(heard(&s.ed, &s.tr), before, "deleting a used take keeps the comp");
    }

    #[test]
    fn a_take_dragged_to_another_lane_or_onto_the_track_keeps_the_rest() {
        let mut s = setup();
        let before = heard(&s.ed, &s.tr);
        let c = span(&s.ed, &s.t1);
        s.ed.place_clips(vec![Move { id: s.t1.clone(), span: Span { s: 6.0 * BAR, ..c }, lane: Some(Some(s.l2.clone())) }], false);
        assert_eq!(heard(&s.ed, &s.tr), before, "a take dragged to another lane keeps the comp");
        assert_eq!(s.ed.song().clips.iter().find(|x| x.id == s.t1).unwrap().lane.as_deref(), Some(s.l2.as_str()));

        let mut s = setup();
        let cl = s.ed.song().clips.iter().find(|x| x.id == s.t3).unwrap().clone();
        let (at, e) = (10.0 * BAR, 10.0 * BAR + cl.end_tick - cl.span.s);
        s.ed.silence_takes(&s.tr, at, e);
        s.ed.place_clips(vec![Move { id: s.t3.clone(), span: Span { s: at, ..cl.span.clone() }, lane: Some(None) }], false);
        let now = heard(&s.ed, &s.tr);
        let idx = |tick: f64| ((tick - PPQ / 2.0) / PPQ).floor() as usize + 1;
        assert!(now[idx(at)..idx(e)].iter().all(|x| x.starts_with("c@") && !x.contains('+')), "a take dropped onto the track plays there alone: {:?}", &now[idx(at)..idx(e)]);
        assert_eq!(now[..idx(at)], before[..idx(at)], "and the rest sounds as before");
    }

    #[test]
    fn copy_to_main_over_the_tracks_own_clips_replaces_them() {
        let mut s = setup();
        s.ed.copy_to_main(&s.tr, 0.0, 16.0 * BAR, &s.l2, true);
        assert!(heard(&s.ed, &s.tr).iter().all(|x| x.starts_with("b@") && !x.contains('+')));
    }
}

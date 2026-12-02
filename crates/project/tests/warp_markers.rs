//! Warp markers (warping step 2; was web/scripts/warp-markers-test.mjs): the warp map, marker edits in the model (start
//! and end keep their beats, only changed keys are written, two people's markers merge), Seg. BPM scaling, splits, undo.
use togeda_project::edit::{length_ticks, Editor, Env, NewClip};
use togeda_project::tempo::{read_markers, WarpMap, WarpMarker, PPQ};
use togeda_project::types::{Clip, Song, Warp};

const RATE: f64 = 48000.0;
fn near(a: f64, b: f64, e: f64) -> bool { (a - b).abs() <= e }
fn wm(f: f64, b: f64) -> WarpMarker { WarpMarker { f, b } }

#[test]
fn the_map_reads_between_and_outside_its_markers_and_keys_read_in_order() {
    let straight = WarpMap::new(&[], 120.0, RATE);
    assert_eq!((straight.beat(48000.0), straight.frame(3.0)), (2.0, 72000.0));
    let ms = [wm(48000.0, 2.0), wm(72000.0, 4.0)];
    let m = WarpMap::new(&ms, 120.0, RATE);
    assert!(near(m.beat(60000.0), 3.0, 1e-6) && near(m.frame(3.0), 60000.0, 1e-6));
    assert!(near(m.beat(24000.0), 1.0, 1e-6) && near(m.beat(96000.0), 5.0, 1e-6) && near(m.frame(-1.0), -24000.0, 1e-6));
    for f in [0.0, 30000.0, 50000.0, 70000.0, 100000.0] { assert!(near(m.frame(m.beat(f)), f, 1e-6)); }
    let read = read_markers([("wm:100", 1.0), ("wm:50", 2.0), ("wm:200", 3.0), ("wm:x", 4.0), ("wm:-5", 1.0), ("gain", 1.0), ("wm:400", f64::INFINITY)].into_iter());
    assert_eq!(read.iter().map(|w| (w.f, w.b)).collect::<Vec<_>>(), vec![(50.0, 2.0), (200.0, 3.0)]);
}

fn warp(mode: &str) -> Warp { Warp { on: true, mode: mode.into(), transpose: 0.0, formants: false } }
fn clip(ed: &Editor, id: &str) -> Clip { (*ed.song().clips.iter().find(|c| c.id == id).unwrap().clone()).clone() }
fn map_beat(s: &Song, c: &Clip, f: f64) -> f64 { WarpMap::new(&c.wm, c.wb.unwrap(), s.rate.max(1.0)).beat(f) }
fn sync(a: &Editor, b: &Editor) {
    b.doc.import(&a.doc.export(loro::ExportMode::updates(&b.doc.oplog_vv())).unwrap()).unwrap();
    a.doc.import(&b.doc.export(loro::ExportMode::updates(&a.doc.oplog_vv())).unwrap()).unwrap();
}

#[test]
fn marker_edits_keep_the_clips_edges_merge_and_split_with_it() {
    let mut anna = Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000));
    anna.doc.set_peer_id(1).unwrap();
    anna.set_tempo(120.0, 0.0);
    let t = anna.add_track("Drums", None, None);
    // A 4-beat loop at 100 BPM (115200 frames), from 1.0 beat into the file, at bar 2.
    let id = anna.add_clip(NewClip { offset: 28800.0, ..NewClip::audio(&t, 4.0 * PPQ, &"a".repeat(64), 4.0 * 28800.0, "Loop") }, true);
    anna.set_warp(&id, &warp("complex"), Some(100.0));
    let s = anna.song();
    assert!(near(length_ticks(&s, &clip(&anna, &id)), 4.0 * PPQ, 1e-6), "warped, 4 beats long");
    anna.set_warp_markers(&id, &[wm(86400.0, 3.0)], Some(400000.0));
    let c = clip(&anna, &id);
    assert!(c.span.s == 4.0 * PPQ && c.span.o == 28800.0 && c.span.n == 115200.0 && near(length_ticks(&anna.song(), &c), 4.0 * PPQ, 1e-6), "a marker on its own beat changes no timing");
    anna.set_warp_markers(&id, &[wm(86400.0, 3.5)], Some(400000.0));
    let c = clip(&anna, &id);
    assert!(c.span.s == 4.0 * PPQ && near(length_ticks(&anna.song(), &c), 4.0 * PPQ, 1.0), "start and end keep their ticks");
    assert!(c.span.o == 28800.0 - 14400.0 && near(map_beat(&anna.song(), &c, c.span.o), 1.0, 1e-4), "the audio slid half a beat: {:?}", c.span);

    anna.set_warp_markers(&id, &[wm(57600.0, 2.5), wm(86400.0, 3.5), wm(115200.0, 4.5)], Some(400000.0));
    let at = |s: &Song, c: &Clip, f: f64| c.span.s + (map_beat(s, c, f) - map_beat(s, c, c.span.o)) * PPQ;
    let (s0, c0) = (anna.song(), clip(&anna, &id));
    let t0: Vec<f64> = [57600.0, 115200.0, 120000.0].iter().map(|&f| at(&s0, &c0, f)).collect();
    anna.set_warp_markers(&id, &[wm(57600.0, 2.5), wm(86400.0, 3.75), wm(115200.0, 4.5)], Some(400000.0));
    let (s1, c1) = (anna.song(), clip(&anna, &id));
    let t1: Vec<f64> = [57600.0, 115200.0, 120000.0].iter().map(|&f| at(&s1, &c1, f)).collect();
    assert!(t0.iter().zip(&t1).all(|(a, b)| near(*a, *b, 1e-3)), "dragging a middle marker moves nothing outside its neighbours: {t0:?} → {t1:?}");
    assert!(near(at(&s1, &c1, 86400.0) - at(&s0, &Clip { span: c1.span.clone(), ..c0.clone() }, 86400.0), 0.25 * PPQ, 1e-3), "and moves the audio between them");
    let m = anna.doc.get_map("clips").get(&id).and_then(|v| v.into_container().ok()).and_then(|c| c.into_map().ok());
    { let m = m.expect("the clip's map");
        let mut keys: Vec<String> = m.keys().map(|k| k.to_string()).filter(|k| k.starts_with("wm:")).collect();
        keys.sort();
        assert_eq!(keys, ["wm:115200", "wm:57600", "wm:86400"], "markers are flat keys wm:<frame>");
    }

    // Seg. BPM ×2 scales every marker: twice as long, same audio at its start.
    let len0 = length_ticks(&anna.song(), &clip(&anna, &id));
    anna.set_warp(&id, &warp("complex"), Some(200.0));
    let c = clip(&anna, &id);
    assert!(near(length_ticks(&anna.song(), &c), 2.0 * len0, 1e-3) && c.wm[1].b == 7.5 && c.span.o == 14400.0, "Seg. BPM ×2");
    anna.set_warp(&id, &warp("complex"), Some(100.0));

    // Two people add different markers at once: both stay.
    let mut ben = Editor::new(loro::LoroDoc::new(), None, "ben", Env::fixed_from(1_700_000_000_000.0, 2000));
    ben.doc.set_peer_id(2).unwrap();
    ben.doc.import(&anna.doc.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
    let ca = clip(&anna, &id);
    let ba = map_beat(&anna.song(), &ca, 40000.0);
    anna.set_warp_markers(&id, &[ca.wm.clone(), vec![wm(40000.0, ba)]].concat(), Some(400000.0));
    let cb = clip(&ben, &id);
    let bb = map_beat(&ben.song(), &cb, 100000.0);
    ben.set_warp_markers(&id, &[cb.wm.clone(), vec![wm(100000.0, bb)]].concat(), Some(400000.0));
    sync(&anna, &ben);
    let both: Vec<f64> = clip(&anna, &id).wm.iter().map(|w| w.f).collect();
    assert!(both.contains(&40000.0) && both.contains(&100000.0) && both.len() == 5, "{both:?}");
    assert_eq!(clip(&ben, &id).wm.iter().map(|w| (w.f, w.b)).collect::<Vec<_>>(), clip(&anna, &id).wm.iter().map(|w| (w.f, w.b)).collect::<Vec<_>>());

    // A split keeps the markers on both pieces; the right piece starts where the left ends.
    let c = clip(&anna, &id);
    let end0 = c.span.s + length_ticks(&anna.song(), &c);
    let right = anna.split(&[id.clone()], 5.5 * PPQ);
    let (s, l, r) = (anna.song(), clip(&anna, &id), clip(&anna, &right[0]));
    assert!(r.wm.len() == l.wm.len() && near(l.span.s + length_ticks(&s, &l), r.span.s, 1.0) && near(r.span.s + length_ticks(&s, &r), end0, 1.0) && l.span.o + l.span.n == r.span.o, "{:?} {:?}", l.span, r.span);
}

#[test]
fn one_undo_takes_back_a_marker_edit_and_its_span() {
    let mut um = Editor::new(loro::LoroDoc::new(), None, "uma", Env::fixed_from(1_700_000_000_000.0, 3000));
    let t = um.add_track("T", None, None);
    let c = um.add_clip(NewClip::audio(&t, 0.0, &"b".repeat(64), 96000.0, "U"), true);
    um.set_warp(&c, &warp("beats"), Some(120.0));
    let span0 = format!("{:?}", clip(&um, &c).span);
    um.set_warp_markers(&c, &[wm(24000.0, 1.5)], Some(96000.0));
    um.undo();
    let after = clip(&um, &c);
    assert!(after.wm.is_empty() && format!("{:?}", after.span) == span0);
    assert_eq!(after.warp.unwrap().mode, "beats", "Beats is a warp mode");
}

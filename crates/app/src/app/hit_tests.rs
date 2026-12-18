//! Hit size apart from drawn size (Leo 2026-12-04, "do recs" 5 of the gaps list): every small mark takes presses over at
//! least `hit` 16 pt centered on it, the nearest mark winning. These tests press 7 pt off each mark in the real window
//! (the fixture's project in a shell) and expect it taken, check the info bar names it there, and list every mark drawn
//! under 16 pt whose zone is narrower. The geometry behind each zone has its own 7 pt tests next to it (editor_core
//! `edit`, `navgrab`, `roll::layout`, `warp_view`, kit `scroll`).
use super::click_tests::open;
use super::*;
use editor_core::hit::{Mark, HIT, REACH};
use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext, VisualTestContext};

/// 7 pt: inside every zone, outside every drawn mark.
const OFF: f32 = 7.0;

fn down(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: point(px(x), px(y)), modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
    cx.run_until_parked();
}
fn up(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: point(px(x), px(y)), modifiers: Modifiers::default(), click_count: 1 });
    cx.run_until_parked();
}
fn over(cx: &mut VisualTestContext, x: f32, y: f32, held: bool) {
    cx.simulate_event(MouseMoveEvent { position: point(px(x), px(y)), pressed_button: held.then_some(MouseButton::Left), modifiers: Modifiers::default() });
    cx.run_until_parked();
}
fn info(cx: &mut VisualTestContext) -> String { cx.update(|_, cx| cx.global::<crate::info::Info>().text().to_string()) }
/// The canvas's top-left corner in the window and a beat's x in the window.
fn origin(t: &Entity<Timeline>, cx: &mut VisualTestContext) -> (f32, f32) { t.read_with(cx, |t, _| { let (ox, oy, _, _) = t.area.get(); (ox, oy) }) }
fn beat_x(t: &Entity<Timeline>, b: f64, cx: &mut VisualTestContext) -> f32 {
    t.read_with(cx, |t, _| { let (ox, _, _, _) = t.area.get(); ox + t.view.lanes_x() + ((b - t.view.x_beats) * t.view.ppb) as f32 })
}

/// A clip's edge, 7 pt past its end over the empty lane: the info bar names the edge and a press takes it.
#[gpui::test]
fn a_clip_edge_takes_a_press_seven_pt_past_it(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    // A clip with nothing after it for two reaches, shown 200 px wide.
    let (ti, s, e) = t.read_with(cx, |t, _| {
        t.data.project.tracks.iter().enumerate().filter(|(_, tr)| !tr.group && !tr.vca).find_map(|(ti, tr)| tr.clips.iter().find(|c| {
            let end = c.start_beats + c.len_beats;
            !tr.clips.iter().any(|o| o.start_beats >= end - 1e-9 && o.start_beats < end + 4.0)
        }).map(|c| (ti, c.start_beats, c.start_beats + c.len_beats)))
    }).expect("a clip with room after it");
    t.update(cx, |t, cx| { t.view.ppb = 200.0 / (e - s); t.view.x_beats = s - 40.0 / t.view.ppb; t.view.y_px = 0.0; cx.notify(); });
    cx.run_until_parked();
    let (_, oy) = origin(&t, cx);
    let y = t.read_with(cx, |t, _| oy + t.row_top(ti) + t.data.rows.track_h_of(ti) / 2.0 + 6.0);
    let x = beat_x(&t, e, cx) + OFF;
    over(cx, x, y, false);
    assert!(info(cx).contains("trim the end"), "the info bar names the edge: {}", info(cx));
    down(cx, x, y);
    assert_eq!(t.read_with(cx, |t, _| t.drag.as_ref().map(|d| d.hit.zone)), Some(Zone::EdgeR), "7 pt past the end trims it");
    up(cx, x, y);
}

/// The loop brace's end, 7 pt past it and 7 pt above the 4 pt brace: the press takes the end.
#[gpui::test]
fn a_loop_end_takes_a_press_seven_pt_off(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    t.update(cx, |t, cx| { t.view.x_beats = 0.0; t.view.ppb = 20.0; t.looped = crate::looping::Loop { on: true, s: 4.0, e: 8.0 }; cx.notify(); });
    cx.run_until_parked();
    let (_, oy) = origin(&t, cx);
    let y = oy + RULER_H - crate::looping::BRACE_MID - OFF;
    let x = beat_x(&t, 8.0, cx) + OFF;
    over(cx, x, y, false);
    assert!(info(cx).starts_with("Play strip"), "the info bar names the brace: {}", info(cx));
    down(cx, x, y);
    assert_eq!(t.read_with(cx, |t, _| t.loop_drag.as_ref().map(|d| d.grab)), Some(crate::looping::Grab::End { other: 4.0 }));
    up(cx, x, y);
}

/// The playhead's triangle, 7 pt beside it: the press holds the playhead and a drag moves it.
#[gpui::test]
fn the_playhead_triangle_takes_a_press_seven_pt_off_and_drags(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    t.update(cx, |t, cx| { t.view.x_beats = 0.0; t.view.ppb = 20.0; t.view.playhead = 8.0; t.stopped_at = 8.0; cx.notify(); });
    cx.run_until_parked();
    let (_, oy) = origin(&t, cx);
    let y = oy + crate::looping::MARKERS_H + crate::navgrab::HEAD_MID;
    let x = beat_x(&t, 8.0, cx).round() + 0.5 + OFF;
    over(cx, x, y, false);
    assert!(info(cx).starts_with("Playhead"), "the info bar names the playhead: {}", info(cx));
    down(cx, x, y);
    assert!(t.read_with(cx, |t, _| t.tb.nav.head), "7 pt off the triangle holds the playhead");
    let to = beat_x(&t, 16.0, cx);
    over(cx, to, y, true);
    assert!((t.read_with(cx, |t, _| t.view.playhead) - 16.0).abs() < 0.5, "it follows the drag");
    up(cx, to, y);
    assert!(!t.read_with(cx, |t, _| t.tb.nav.head));
}

/// A flag of the selected time, 7 pt off its middle: the press takes that end.
#[gpui::test]
fn a_selection_flag_takes_a_press_seven_pt_off(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let first = t.read_with(cx, |t, _| t.data.project.tracks[0].id.clone());
    let r = crate::ranges::TimeRange { s: 8.0 * project::PPQ, e: 16.0 * project::PPQ, tracks: vec![first] };
    doc.update(cx, |d, cx| d.set_range(Some(r), cx));
    t.update(cx, |t, cx| { t.view.x_beats = 0.0; t.view.ppb = 20.0; t.view.playhead = 40.0; cx.notify(); });
    cx.run_until_parked();
    let (_, oy) = origin(&t, cx);
    let y = oy + crate::looping::MARKERS_H + crate::navgrab::FLAG_MID;
    let x = beat_x(&t, 8.0, cx) + crate::navgrab::FLAG_MID - OFF;
    over(cx, x, y, false);
    assert!(info(cx).starts_with("Start of the selected time"), "{}", info(cx));
    down(cx, x, y);
    assert!(t.read_with(cx, |t, _| t.range_drag.is_some()), "7 pt off the start flag takes it");
    up(cx, x, y);
}

/// A track header's bottom edge: the press sizes the track (the lanes' row line used to as well, 7 pt off; now only the
/// header's, where its controls leave the line its few points).
#[gpui::test]
fn a_track_headers_edge_sizes_the_track(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    cx.run_until_parked();
    let (ox, oy) = origin(&t, cx);
    let (x, y) = t.read_with(cx, |t, _| (ox + 40.0, oy + t.row_top(0) + t.data.rows.track_h_of(0) - 1.0));
    over(cx, x, y, false);
    assert!(info(cx).starts_with("Track edge"), "{}", info(cx));
    down(cx, x, y);
    assert!(t.read_with(cx, |t, _| t.height_drag.is_some()), "the header's edge sizes the track");
    up(cx, x, y);
}

/// Leo 2026-12-10, "dont allow to expand track from arrangement, only from track panel": the lanes' row line never
/// sizes a track.
#[gpui::test]
fn a_track_is_sized_only_from_its_header(cx: &mut TestAppContext) {
    let (t, _doc, cx, _dir) = open(cx);
    t.update(cx, |t, cx| { t.view.x_beats = 100_000.0; t.view.y_px = 0.0; cx.notify(); }); // past every clip
    cx.run_until_parked();
    let (ox, oy) = origin(&t, cx);
    let (x, y) = t.read_with(cx, |t, _| (ox + t.view.lanes_x() + 100.0, oy + t.row_top(0) + t.data.rows.track_h_of(0)));
    over(cx, x, y, false);
    assert!(!info(cx).starts_with("Track edge"), "{}", info(cx));
    down(cx, x, y);
    assert!(t.read_with(cx, |t, _| t.height_drag.is_none()), "the lanes' row line doesn't size the track");
    up(cx, x, y);
}

/// The token and the core agree: `hit` in design/tokens.json is editor_core's `HIT`.
#[test]
fn the_hit_token_is_the_cores() {
    assert_eq!(crate::kit::theme::P_HIT, HIT);
    assert_eq!(REACH * 2.0, HIT);
}

/// Every small mark, the size it is drawn at and its zone's reach from its middle (px). Each reach is the constant the
/// hit test uses, so narrowing one fails `no_mark_under_hit_size_lacks_a_widened_zone`.
fn marks() -> Vec<Mark> {
    use crate::kit::theme;
    use editor_core as ec;
    let m = |name, drawn, reach| Mark { name, drawn, reach };
    vec![
        m("fade handle", 6.0, ec::edit::FADE_GRAB),
        m("fade curve diamond", 7.0, ec::edit::DIAMOND_GRAB),
        m("clip edge and trim zone", theme::LINE_W, ec::edit::EDGE_PX),
        m("clip's grab strip (narrow clip)", theme::P_GRAB, ec::edit::NAME_H / 2.0),
        m("clip gain point", 2.0 * theme::P_MARK, ec::gain_env::GRAB_PX),
        m("clip gain line", theme::LINE_W, ec::gain_env::LINE_PX),
        m("loop brace", super::draw::LOOP_STRIP_H, ec::looping::BRACE_MID + ec::hit::REACH - ec::looping::BRACE_MID),
        m("loop brace end", theme::LINE_W, ec::looping::EDGE_GRAB),
        m("selection S/E flag", 7.0, ec::navgrab::FLAG_H - ec::navgrab::FLAG_MID),
        m("playhead triangle", 7.0, ec::hit::REACH),
        m("warp marker", theme::P_FLAG_W, ec::warp_view::GRAB_PX),
        m("Clip View S/E flag", 16.0, 8.0),
        m("automation point", 2.0 * theme::P_MARK, ec::lanes::geo::GRAB),
        m("automation line", theme::LINE_W, ec::lanes::geo::ONLINE),
        m("automation range edge", theme::LINE_W, crate::lanes::state::RANGE_EDGE_PX),
        m("tempo change", 6.0, ec::tempo_track::GRAB),
        m("overview box end", theme::LINE_W, ec::overview::EDGE),
        m("piano roll note edge", theme::LINE_W, ec::roll::layout::EDGE),
        m("piano roll velocity stem", theme::LINE_W, ec::roll::layout::STEM_NEAR),
        m("piano roll lanes' edge", theme::LINE_W, ec::roll::layout::LANE_EDGE),
        m("track edge (divider)", theme::LINE_W, ec::track_layout::EDGE_REACH),
        m("Detail View edge (divider)", theme::LINE_W, theme::P_HIT / 2.0),
        m("Session View mixer and column edges (dividers)", theme::LINE_W, ec::session_view::layout::EDGE / 2.0),
        m("picture window edge", theme::LINE_W, ec::hit::REACH),
        m("scroll bar", crate::kit::scroll::BAR_W, crate::kit::scroll::HIT_W / 2.0),
    ]
}

/// No mark drawn under `hit` 16 pt without a zone at least that wide: the list names each one that lacks it.
#[test]
fn no_mark_under_hit_size_lacks_a_widened_zone() {
    let narrow: Vec<String> = marks().iter().filter(|m| !m.widened()).map(|m| format!("{} (drawn {} pt, zone {} pt)", m.name, m.drawn, 2.0 * m.reach)).collect();
    assert!(narrow.is_empty(), "marks under {HIT} pt with no widened zone: {narrow:#?}");
}

/// A grab distance written as a number under `hit::REACH` in the source is a mark with no widened zone, unless it is
/// one of these (each says what it is instead).
const NOT_ZONES: &[(&str, &str)] = &[
    ("track_layout.rs EDGE_GRAB", "the track edge's core where a clip or a header's control is under it (EDGE_REACH elsewhere)"),
    ("roll/layout.rs LANE_EDGE_CORE", "the lanes' edge's core where a note is under it (LANE_EDGE elsewhere)"),
    ("kit/theme.rs P_GRAB", "a narrow clip's drawn grab strip; its zone is the name bar"),
    ("app/draw.rs GRAB_STRIP", "the same strip, drawn"),
];

/// Lists every `const …GRAB/EDGE/NEAR/GRIP/ONLINE…: f32 = <number>` under `hit::REACH` in the app and editor_core that
/// isn't a known non-zone: a new mark can't land with a small zone.
#[test]
fn every_grab_distance_reaches_half_the_hit_size() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = vec![];
    for dir in [root.join("src"), root.join("../editor_core/src")] {
        for f in walk(&dir) {
            let src = std::fs::read_to_string(&f).unwrap();
            let rel = f.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/");
            for l in src.lines() {
                // `const NAME: f32 = <number>;`, NAME naming a grab distance.
                let Some(rest) = l.split("const ").nth(1) else { continue };
                let Some((name, val)) = rest.split_once(": f32 = ") else { continue };
                let Ok(v) = val.trim_end_matches(';').trim().parse::<f32>() else { continue };
                if !["GRAB", "EDGE", "NEAR", "GRIP", "ONLINE"].iter().any(|k| name.contains(k)) { continue; }
                if name.contains("SCROLL") || v >= REACH { continue; }
                let key = format!("{rel} {name}");
                if !NOT_ZONES.iter().any(|(k, _)| *k == key) { found.push(format!("{key} = {v}")); }
            }
        }
    }
    assert!(found.is_empty(), "grab distances under hit::REACH ({REACH} pt), marks with no widened zone: {found:#?}");
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() { out.extend(walk(&p)); } else if p.extension().is_some_and(|x| x == "rs") { out.push(p); }
    }
    out
}

/// #931: an automation point sitting on a clip's edge takes a press, so hovering it shows the point's cursor and
/// words, not the clip's trim arrow; elsewhere along the same edge with no point, the trim cursor stays.
#[gpui::test]
fn a_point_on_a_clip_edge_shows_the_point_not_the_trim(cx: &mut TestAppContext) {
    let (t, doc, cx, _dir) = open(cx);
    let (ti, track_id, s, e) = t.read_with(cx, |t, _| {
        t.data.project.tracks.iter().enumerate().filter(|(_, tr)| !tr.group && !tr.vca).find_map(|(ti, tr)| {
            tr.clips.iter().min_by(|a, b| a.start_beats.total_cmp(&b.start_beats)).map(|c| (ti, tr.id.clone(), c.start_beats, c.start_beats + c.len_beats))
        })
    }).expect("a track with a clip");
    t.update(cx, |t, cx| { t.view.ppb = (200.0 / (e - s)).max(20.0); t.view.x_beats = s - 40.0 / t.view.ppb; t.view.y_px = 0.0; cx.notify(); });
    cx.run_until_parked();
    let (ox, oy) = origin(&t, cx);
    let (row_top, row_h) = t.read_with(cx, |t, _| (t.row_top(ti), t.data.rows.track_h_of(ti)));
    let x_start = beat_x(&t, s, cx);
    let x_edge = x_start - ox;
    let edge_ys: Vec<f32> = ((row_top as i32)..((row_top + row_h) as i32)).step_by(2).filter_map(|yi| {
        over(cx, x_start, oy + yi as f32, false);
        (t.read_with(cx, |t, _| t.cursor) == gpui::CursorStyle::ResizeLeft).then_some(yi as f32)
    }).collect();
    assert!(edge_ys.len() >= 10, "a ResizeLeft span on the clip's left edge: {edge_ys:?}");
    let y_clear = *edge_ys.last().unwrap();
    // Show the track's Volume lane and write a point at the clip's start tick.
    t.update(cx, |t, cx| { t.lanes.update(cx, |l, cx| { l.show = true; l.pick(&track_id, "vol", "vol"); cx.notify(); }); cx.notify(); });
    doc.update(cx, |d, cx| {
        let song = d.song.clone();
        let e = crate::lanes::plan::add_point(&track_id, "vol", crate::lanes::ops::points(&song, &track_id, "vol"), s * project::PPQ, -6.0);
        assert!(crate::lanes::ops::apply(&mut d.edit, &e), "the point is written");
        d.changed(cx);
    });
    cx.run_until_parked();
    // Hover the clip's left edge: at the point's y the info bar names the point and the cursor is Arrow, not ResizeLeft.
    let y_point = edge_ys.iter().copied().find(|&yi| {
        over(cx, x_start, oy + yi, false);
        info(cx).contains("Volume point")
    }).expect("a y on the clip's left edge where the lane words name the point");
    over(cx, x_start, oy + y_point, false);
    assert_eq!(t.read_with(cx, |t, _| t.cursor), gpui::CursorStyle::Arrow, "a point on the clip edge shows Arrow, not ResizeLeft (info: {})", info(cx));
    // Further down the same edge with no point, ResizeLeft still shows.
    assert!((y_clear - y_point).abs() >= 16.0, "room on the edge away from the point: {y_point} vs {y_clear}");
    over(cx, x_start, oy + y_clear, false);
    assert_eq!(t.read_with(cx, |t, _| t.cursor), gpui::CursorStyle::ResizeLeft, "the same edge away from the point still trims (info: {})", info(cx));
}

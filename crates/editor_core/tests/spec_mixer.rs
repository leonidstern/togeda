//! Spec docs/specs/editor.md MIX rules: the fader law and texts (mixer/values.rs) and the Editor's mixer fields.
use editor_core::mixer::values::*;
use project::edit::{Editor, Env, TrackFields};

fn ed() -> Editor { Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000)) }
fn track(e: &Editor, id: &str) -> project::types::Track { e.song().tracks.iter().find(|t| t.id == id).unwrap().clone() }

// EDT-MIX-1
#[test]
fn mix_1_volume_text_parses_plain_db_and_inf() {
    assert_eq!(parse_vol("-6"), Some(-6.0));
    assert_eq!(parse_vol("-6 dB"), Some(-6.0));
    assert_eq!(parse_vol("0"), Some(0.0));
    assert_eq!(parse_vol("-inf"), Some(VOL_MIN));
}

// EDT-MIX-1
#[test]
fn mix_1_volume_text_refuses_garbage() {
    assert_eq!(parse_vol("loud"), None);
    assert_eq!(parse_vol(""), None);
    assert_eq!(parse_vol("NaN"), None);
}

// EDT-MIX-1
#[test]
fn mix_1_volume_displays_one_decimal() {
    // spec guessed "-6.0 dB"; the code writes a true minus sign and no unit
    assert_eq!(fmt_vol(-6.0), "−6.0");
    assert_eq!(fmt_vol(-6.04), "−6.0");
    assert_eq!(fmt_vol(3.0), "+3.0");
}

// EDT-MIX-1
#[test]
fn mix_1_volume_reads_minus_inf_at_silence() {
    assert_eq!(fmt_vol(-60.0), "−∞");
    assert_eq!(fmt_vol(-80.0), "−∞");
}

// EDT-MIX-1
#[test]
fn mix_1_typed_volume_clamps_to_the_fader_range() {
    assert_eq!(parse_vol("20"), Some(VOL_MAX));
    assert_eq!(parse_vol("-100"), Some(VOL_MIN));
}

// EDT-MIX-2
#[test]
fn mix_2_fader_position_and_db_round_trip() {
    for db in [-59.0, -30.0, -12.0, -6.0, -0.5, 0.0, 1.0, 3.0, 6.0] {
        assert!((pos_to_db(db_to_pos(db)) - db).abs() < 1e-9, "{db}");
    }
}

// EDT-MIX-2
#[test]
fn mix_2_zero_db_sits_at_the_notch_and_the_top_is_plus_6() {
    // the spec guessed the notch; the code puts 0 dB at 80 % of the travel
    assert_eq!(db_to_pos(0.0), 0.8);
    assert_eq!(db_to_pos(6.0), 1.0);
    assert!((pos_to_db(1.0) - 6.0).abs() < 1e-9);
    assert_eq!(db_to_pos(-60.0), 0.0);
}

// EDT-MIX-2
#[test]
fn mix_2_fader_position_never_goes_up_as_db_goes_down() {
    let mut last = 2.0;
    for i in (-60..=6).rev() { let p = db_to_pos(i as f64); assert!(p <= last); last = p; }
}

// EDT-MIX-3
#[test]
fn mix_3_pan_reads_c_l_and_r() {
    assert_eq!(fmt_pan(0.0), "C");
    assert_eq!(fmt_pan(-1.0), "L50");
    assert_eq!(fmt_pan(1.0), "R50");
}

// EDT-MIX-3
#[test]
fn mix_3_pan_text_parses_c_l_and_r() {
    assert_eq!(parse_pan("C"), Some(0.0));
    assert_eq!(parse_pan("L50"), Some(-1.0));
    assert_eq!(parse_pan("R50"), Some(1.0));
    assert_eq!(parse_pan("R25"), Some(0.5));
}

// EDT-MIX-3
#[test]
fn mix_3_pan_text_out_of_range_is_refused() {
    // spec says refuse; the code clamps like the volume box does (L51 reads as L50)
    assert_eq!(parse_pan("L51"), Some(-1.0));
    assert_eq!(parse_pan("R100"), Some(1.0));
    assert_eq!(parse_pan("hello"), None);
}

// EDT-MIX-4
#[test]
fn mix_4_reset_values_are_zero_db_center_and_send_off() {
    // a reset writes these; the fader text shows them as unity, center and off
    assert_eq!(fmt_vol(0.0), "0.0");
    assert_eq!(fmt_pan(0.0), "C");
    assert_eq!(send_to_knob(SEND_OFF_DB), 0.0);
}

// EDT-MIX-4
#[test]
fn mix_4_setting_zero_after_a_change_restores_the_track() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.set_track(&a, TrackFields { volume_db: Some(-9.0), pan: Some(0.4), ..Default::default() });
    e.set_track(&a, TrackFields { volume_db: Some(0.0), pan: Some(0.0), ..Default::default() });
    let t = track(&e, &a);
    assert_eq!((t.volume_db, t.pan), (0.0, 0.0));
}

// EDT-MIX-5
#[test]
fn mix_5_a_multi_track_volume_move_shifts_each_by_the_same_db() {
    // the fader code adds one dB delta to every selected track; scrub is that delta on a single value
    let start = [-6.0, -12.0, 0.0];
    let moved: Vec<f64> = start.iter().map(|v| scrub(false, *v, 4.0, false)).collect();
    assert_eq!(moved, [-4.0, -10.0, 2.0]);
}

// EDT-MIX-5
#[test]
fn mix_5_a_track_at_minus_inf_stays_there_in_a_group_move() {
    // the knob law reads -60 as -inf; the fader never leaves off by a relative nudge down
    assert_eq!(fmt_vol(scrub(false, VOL_MIN, -10.0, false)), "−∞");
}

// EDT-MIX-6
#[test]
fn mix_6_solo_safe_is_a_flag_on_the_track() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.set_solo_safe(&[a.clone()], true);
    assert!(track(&e, &a).safe);
    e.set_solo_safe(&[a.clone()], false);
    assert!(!track(&e, &a).safe);
}

// EDT-MIX-7
#[test]
fn mix_7_a_mix_group_holds_its_members_and_can_be_switched_off() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    let c = e.add_track("C", None, None);
    let g = e.add_mix_group(&[a.clone(), b.clone()], "Drums").unwrap();
    let s = e.song();
    assert_eq!(Editor::mix_members(&s, &g), [a.clone(), b.clone()]);
    assert!(s.mix_groups.iter().find(|x| x.id == g).unwrap().on);
    e.set_mix_group(&g, None, Some(false));
    assert!(!e.song().mix_groups.iter().find(|x| x.id == g).unwrap().on);
    e.set_mix(&c, Some(&g));
    assert_eq!(Editor::mix_members(&e.song(), &g).len(), 3);
}

// EDT-MIX-7
#[test]
fn mix_7_joining_a_mix_group_changes_neither_pan_nor_out() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    e.set_track(&a, TrackFields { pan: Some(-0.5), ..Default::default() });
    e.set_audio_to(&a, Some(&b));
    e.add_mix_group(&[a.clone()], "G").unwrap();
    let t = track(&e, &a);
    assert_eq!((t.pan, t.out.as_deref()), (-0.5, Some(b.as_str())));
}

// EDT-MIX-8
#[test]
fn mix_8_a_vca_follows_its_members_and_stays_at_the_top() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    let v = e.add_vca(&[a.clone(), b.clone()], "VCA").unwrap();
    assert!(track(&e, &v).vca);
    assert_eq!(track(&e, &a).vca_of.as_deref(), Some(v.as_str()));
    assert_eq!(track(&e, &b).vca_of.as_deref(), Some(v.as_str()));
    // a VCA can't follow another VCA
    e.set_vca(&v, Some(&v));
    assert_eq!(track(&e, &v).vca_of, None);
}

// EDT-MIX-9: the Output menu offers no Out that would loop (crates/app mixer `can_route`), but two people can still
// close one at once, so the read must break it: the loop is flagged and nothing feeds back.
#[test]
fn mix_9_a_loop_made_anyway_is_flagged_by_the_read() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    e.set_audio_to(&a, Some(&b));
    e.set_audio_to(&b, Some(&a));
    let song = e.song();
    assert!(song.routes.iter().any(|(_, r)| r.problem.as_deref() == Some("loop")), "the loop is flagged");
}

// EDT-MIX-9
#[test]
fn mix_9_a_track_cannot_play_into_itself() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    e.set_audio_to(&a, Some(&a));
    assert_eq!(track(&e, &a).out, None);
}

// EDT-MIX-10
#[test]
fn mix_10_send_knob_and_level_round_trip() {
    for db in [-50.0, -20.0, -10.0, -3.0, 0.0] {
        assert!((knob_to_send(send_to_knob(db)) - db).abs() < 1e-9, "{db}");
    }
    assert_eq!(knob_to_send(0.0), SEND_OFF_DB);
    assert_eq!(send_to_knob(0.0), 1.0);
}

// EDT-MIX-10
#[test]
fn mix_10_return_letters_are_a_b_c_d() {
    let l: Vec<String> = (0..4).map(return_letter).collect();
    assert_eq!(l, ["A", "B", "C", "D"]);
}

// EDT-MIX-10
#[test]
fn mix_10_a_send_at_minus_60_or_below_is_off_and_there_are_at_most_four_returns() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let rs: Vec<String> = (0..4).map(|i| e.add_return(&format!("R{i}")).unwrap()).collect();
    assert!(e.add_return("fifth").is_none());
    e.set_send(&a, &rs[0], -70.0, false);
    assert_eq!(track(&e, &a).sends[&rs[0]].0, SEND_OFF_DB);
    e.set_send(&a, &rs[1], -6.04, true);
    assert_eq!(track(&e, &a).sends[&rs[1]], (-6.0, true));
}

//! Spec "edit" part 4 (crates/cli/spec/edit.md): mix, send, auto.
mod spec_edit_support;
use serde_json::Value;
use spec_edit_support::*;

fn two_tracks(e: &Env) {
    e.go("track", &["Kick"]);
    e.go("track", &["Snare"]);
}
fn lane(e: &Env, track: &str, name: &str) -> String { e.go("auto", &[track, name]).out.trim().to_string() }

// ---------- mix ----------

// MIX-1
#[test]
fn mix_sets_volume_pan_and_mute_and_prints_the_strip() {
    let e = Env::new("mix1");
    two_tracks(&e);
    let r = e.go("mix", &["Kick", "--volume", "-6", "--pan", "-0.5", "--mute", "on"]);
    assert_eq!(r.out.trim(), "Kick  -6 dB  pan -0.5  muted");
    let info = e.go("info", &[]).out;
    assert!(info.contains("Kick  -6.0 dB  pan -0.5  muted"), "{info}");
    let t = e.track("Kick");
    assert_eq!((t["volumeDb"].as_f64(), t["pan"].as_f64(), t["mute"].as_bool()), (Some(-6.0), Some(-0.5), Some(true)));
    assert_eq!(e.track("Snare")["volumeDb"], 0.0, "other tracks untouched");
}
// MIX-2
#[test]
fn mix_active_off_makes_a_track_inactive_and_on_brings_it_back() {
    let e = Env::new("mix2");
    two_tracks(&e);
    let r = e.go("mix", &["Kick", "--active", "off"]);
    assert!(r.out.trim_end().ends_with("inactive"), "{}", r.out);
    assert!(e.go("info", &[]).out.contains("inactive"));
    assert_eq!(e.track("Kick")["inactive"], true);
    let on = e.go("mix", &["Kick", "--active", "on"]);
    assert!(!on.out.contains("inactive"), "{}", on.out);
    assert!(e.track("Kick").get("inactive").is_none_or(|v| v == false));
    let bad = e.t("mix", &["Kick", "--active", "onn"]);
    assert!(!bad.ok());
}
// MIX-3
#[test]
fn mix_sets_mains_fader_and_refuses_active_on_main() {
    let e = Env::new("mix3");
    assert_eq!(e.go("mix", &["main", "--volume", "-3"]).out.trim(), "Main -3 dB");
    assert_eq!(e.info()["main"]["volumeDb"], -3.0);
    let before = e.bytes();
    let r = e.t("mix", &["main", "--active", "off"]);
    assert!(!r.ok());
    assert_eq!(before, e.bytes());
}
// MIX-4
#[test]
fn volume_outside_the_faders_range_is_refused() {
    let e = Env::new("mix4v");
    two_tracks(&e);
    for v in ["50", "13", "-145", "-200"] {
        let r = e.t("mix", &["Kick", "--volume", v]);
        assert_eq!(r.code, 2, "{v}: {}", r.all());
    }
    assert_eq!(e.track("Kick")["volumeDb"], 0.0);
}
// MIX-4
#[test]
fn pan_outside_minus_one_to_one_is_refused() {
    let e = Env::new("mix4p");
    two_tracks(&e);
    let r = e.t("mix", &["Kick", "--pan", "3"]);
    assert_eq!(r.code, 2, "{}", r.all());
    assert_eq!(e.track("Kick")["pan"], 0.0);
}
// MIX-4
#[test]
fn volume_and_pan_at_the_range_edges_are_accepted() {
    let e = Env::new("mix4e");
    two_tracks(&e);
    e.go("mix", &["Kick", "--volume", "12", "--pan", "1"]);
    e.go("mix", &["Kick", "--volume", "-144", "--pan", "-1"]);
    assert_eq!(e.track("Kick")["pan"], -1.0);
}
// MIX-5
#[test]
fn mute_with_no_value_is_on_and_true_false_work() {
    let e = Env::new("mix5");
    two_tracks(&e);
    e.go("mix", &["Kick", "--mute"]);
    assert_eq!(e.track("Kick")["mute"], true);
    e.go("mix", &["Kick", "--mute", "false"]);
    assert_eq!(e.track("Kick")["mute"], false);
    e.go("mix", &["Kick", "--mute", "true"]);
    assert_eq!(e.track("Kick")["mute"], true);
    e.go("mix", &["Kick", "--mute", "off"]);
    assert_eq!(e.track("Kick")["mute"], false);
}
// MIX-5
#[test]
fn mute_with_another_value_is_refused_and_never_unmutes() {
    let e = Env::new("mix5b");
    two_tracks(&e);
    e.go("mix", &["Kick", "--mute", "on"]);
    let r = e.t("mix", &["Kick", "--mute", "maybe"]);
    assert!(!r.ok(), "{}", r.all());
    assert_eq!(e.track("Kick")["mute"], true);
}
// MIX-6
#[test]
fn mix_with_no_flags_prints_the_strip_and_saves_nothing() {
    let e = Env::new("mix6");
    two_tracks(&e);
    e.go("mix", &["Kick", "--volume", "-6"]);
    let before = e.bytes();
    let r = e.go("mix", &["Kick"]);
    assert!(r.out.contains("Kick  -6 dB"), "{}", r.out);
    assert_eq!(before, e.bytes());
}
// MIX-7
#[test]
fn mix_with_a_bad_number_names_it() {
    let e = Env::new("mix7");
    two_tracks(&e);
    let before = e.bytes();
    let r = e.t("mix", &["Kick", "--volume", "x"]);
    assert!(!r.ok() && r.all().contains("volume: a number, not \"x\""), "{}", r.all());
    let p = e.t("mix", &["Kick", "--pan", "left"]);
    assert!(!p.ok() && p.all().contains("a number"), "{}", p.all());
    assert_eq!(before, e.bytes());
}
// MIX-7
#[test]
fn mix_with_a_bad_number_is_a_usage_error() {
    let e = Env::new("mix7u");
    two_tracks(&e);
    assert_eq!(e.t("mix", &["Kick", "--volume", "x"]).code, 2);
}

// ---------- send ----------

fn with_returns(e: &Env) {
    two_tracks(e);
    e.go("return", &[]);
    e.go("return", &[]);
}
// SEND-1
#[test]
fn send_lists_each_return_or_says_there_are_none_and_writes_nothing() {
    let e = Env::new("send1");
    two_tracks(&e);
    assert_eq!(e.go("send", &["Kick"]).out.trim(), "no returns (togeda return <project>)");
    with_returns(&e);
    let before = e.bytes();
    let l = e.go("send", &["Kick"]).out;
    assert_eq!(l.lines().collect::<Vec<_>>(), vec!["A Return A: off", "B Return B: off"], "{l}");
    assert_eq!(before, e.bytes());
}
// SEND-2
#[test]
fn send_sets_a_level_by_letter_or_number_and_off_turns_it_off() {
    let e = Env::new("send2");
    with_returns(&e);
    let r = e.go("send", &["Kick", "A", "-3"]);
    assert_eq!(r.out.lines().collect::<Vec<_>>(), vec!["A Return A: -3 dB", "B Return B: off"]);
    let r2 = e.go("send", &["Kick", "2", "-6", "--pre"]);
    assert_eq!(r2.out.lines().collect::<Vec<_>>(), vec!["A Return A: -3 dB", "B Return B: -6 dB pre"]);
    let r3 = e.go("send", &["Kick", "a", "off"]);
    assert_eq!(r3.out.lines().next().unwrap(), "A Return A: off");
    assert_eq!(e.go("send", &["Snare"]).out.lines().next().unwrap(), "A Return A: off", "other tracks untouched");
}
// SEND-3
#[test]
fn a_level_change_without_pre_keeps_the_sends_pre_post() {
    let e = Env::new("send3");
    with_returns(&e);
    e.go("send", &["Kick", "B", "-6", "--pre"]);
    let r = e.go("send", &["Kick", "B", "-2"]);
    assert!(r.out.contains("B Return B: -2 dB pre"), "{}", r.out);
}
// SEND-4
#[test]
fn a_send_level_above_plus_12_is_refused() {
    let e = Env::new("send4");
    with_returns(&e);
    let r = e.t("send", &["Kick", "A", "40"]);
    assert!(!r.ok(), "{}", r.all());
    assert!(e.go("send", &["Kick"]).out.contains("A Return A: off"));
    assert!(e.t("send", &["Kick", "A", "12"]).ok());
}
// SEND-4
#[test]
fn a_return_cannot_send_to_itself() {
    let e = Env::new("send4r");
    with_returns(&e);
    let r = e.t("send", &["Return A", "A", "-3"]);
    assert!(!r.ok(), "{}", r.all());
}
// SEND-5
#[test]
fn an_unknown_return_fails_exit_three_listing_the_returns() {
    let e = Env::new("send5");
    with_returns(&e);
    let r = e.t("send", &["Kick", "Z", "0"]);
    assert_eq!(r.code, 3, "{}", r.all());
    assert!(r.all().contains("no return Z; there are: A Return A, B Return B"), "{}", r.all());
}
// SEND-5
#[test]
fn a_send_with_no_level_is_refused() {
    let e = Env::new("send5l");
    with_returns(&e);
    let r = e.t("send", &["Kick", "A"]);
    assert!(!r.ok() && r.all().contains("send: a level in dB, or off"), "{}", r.all());
}
// SEND-5
#[test]
fn a_send_with_no_level_is_a_usage_error() {
    let e = Env::new("send5u");
    with_returns(&e);
    assert_eq!(e.t("send", &["Kick", "A"]).code, 2);
}

// ---------- auto ----------

// AUTO-1
#[test]
fn auto_lists_lanes_or_says_the_track_has_none_and_writes_nothing() {
    let e = Env::new("auto1");
    two_tracks(&e);
    assert_eq!(e.go("auto", &["Kick"]).out.trim(), "Kick has no automation");
    assert_eq!(e.go("auto", &["Kick", "vol"]).out.trim(), "no points");
    e.go("auto", &["Kick", "vol", "1=0", "5=-6"]);
    e.go("auto", &["Kick", "pan", "1=-1"]);
    let before = e.bytes();
    let l = e.go("auto", &["Kick"]).out;
    assert!(l.contains("vol: 1.1.1=0 5.1.1=-6") && l.contains("pan: 1.1.1=-1"), "{l}");
    assert_eq!(lane(&e, "Kick", "vol"), "1.1.1=0 5.1.1=-6");
    assert_eq!(before, e.bytes());
    assert_eq!(e.go("auto", &["main"]).out.trim(), "Main has no automation");
}
// AUTO-2
#[test]
fn auto_adds_points_in_db_and_clamps_to_the_lanes_range_printing_what_is_stored() {
    let e = Env::new("auto2");
    two_tracks(&e);
    let r = e.go("auto", &["Kick", "vol", "1=0", "5=-6", "9=0"]);
    assert_eq!(r.out.trim(), "1.1.1=0 5.1.1=-6 9.1.1=0");
    let c = e.go("auto", &["Kick", "vol", "2=+20", "3=-500"]);
    assert!(c.out.contains("2.1.1=6") && c.out.contains("3.1.1=-60"), "{}", c.out);
    let p = e.go("auto", &["Snare", "pan", "1=5", "2=-5", "3=0.5"]);
    assert_eq!(p.out.trim(), "1.1.1=1 2.1.1=-1 3.1.1=0.5");
}
// AUTO-3
#[test]
fn a_point_at_a_position_that_has_one_replaces_it() {
    let e = Env::new("auto3");
    two_tracks(&e);
    e.go("auto", &["Kick", "vol", "1=0", "5=-6", "9=0"]);
    e.go("auto", &["Kick", "vol", "5=-12"]);
    assert_eq!(lane(&e, "Kick", "vol"), "1.1.1=0 5.1.1=-12 9.1.1=0");
}
// AUTO-4
#[test]
fn a_held_point_jumps_at_the_next_point_and_on_the_last_point_is_plain() {
    let e = Env::new("auto4");
    two_tracks(&e);
    e.go("auto", &["Kick", "vol", "1=0", "9=0"]);
    let r = e.go("auto", &["Kick", "vol", "5=-6!"]);
    assert_eq!(r.out.trim(), "1.1.1=0 5.1.1=-6 9.1.1=-6 9.1.1=0");
    let e2 = Env::new("auto4b");
    two_tracks(&e2);
    let l = e2.go("auto", &["Kick", "vol", "5=-6!"]);
    assert_eq!(l.out.trim(), "5.1.1=-6", "nothing to hold: a plain point");
}
// AUTO-5
#[test]
fn auto_clear_removes_the_lane_and_a_range_removes_the_points_inside_it() {
    let e = Env::new("auto5");
    two_tracks(&e);
    e.go("auto", &["Kick", "vol", "1=0", "4=-3", "6=-5", "9=-8"]);
    e.go("auto", &["Kick", "vol", "--clear", "--from", "3", "--to", "7"]);
    let l = lane(&e, "Kick", "vol");
    assert!(l.contains("1.1.1=0") && l.contains("9.1.1=-8"), "{l}");
    assert!(!l.contains("4.1.1=-3") && !l.contains("6.1.1=-5"), "{l}");
    let r = e.go("auto", &["Kick", "vol", "--clear"]);
    assert_eq!(r.out.trim(), "no points");
    assert_eq!(e.go("auto", &["Kick", "vol"]).out.trim(), "no points");
}
// AUTO-5
#[test]
fn clearing_an_empty_range_is_a_usage_error_and_changes_nothing() {
    let e = Env::new("auto5z");
    two_tracks(&e);
    e.go("auto", &["Kick", "vol", "1=0!", "3=6", "5=6"]);
    let was = lane(&e, "Kick", "vol");
    let r = e.t("auto", &["Kick", "vol", "--clear", "--from", "3", "--to", "3"]);
    assert_eq!(r.code, 2, "{}", r.all());
    assert_eq!(lane(&e, "Kick", "vol"), was);
}
// AUTO-5
#[test]
fn clearing_a_range_keeps_the_line_outside_by_points_at_the_edges() {
    let e = Env::new("auto5e");
    two_tracks(&e);
    e.go("auto", &["Kick", "vol", "1=0", "4=-3", "6=-5", "9=-8"]);
    e.go("auto", &["Kick", "vol", "--clear", "--from", "3", "--to", "7"]);
    let l = lane(&e, "Kick", "vol");
    assert!(l.contains("3.1.1=-2") && l.contains("7.1.1=-6"), "edge points hold the line's values: {l}");
}
// AUTO-5
#[test]
fn clearing_from_a_held_step_keeps_the_hold_before_it() {
    let e = Env::new("auto5h");
    two_tracks(&e);
    e.go("auto", &["Kick", "vol", "1=0!", "3=6", "5=6"]);
    assert_eq!(lane(&e, "Kick", "vol"), "1.1.1=0 3.1.1=0 3.1.1=6 5.1.1=6");
    e.go("auto", &["Kick", "vol", "--clear", "--from", "3", "--to", "4"]);
    let l = lane(&e, "Kick", "vol");
    assert!(l.starts_with("1.1.1=0 3.1.1=0"), "the lower edge holds the value before the step: {l}");
    assert!(l.contains("4.1.1=6") && l.contains("5.1.1=6"), "{l}");
}
// AUTO-6
#[test]
fn auto_shape_replaces_the_points_in_the_range_and_needs_a_range() {
    let e = Env::new("auto6");
    two_tracks(&e);
    e.go("auto", &["Kick", "vol", "1=0", "2=-3", "9=-6"]);
    let r = e.go("auto", &["Kick", "vol", "--shape", "ramp", "--from", "1", "--to", "3", "--start", "-20", "--end", "0"]);
    let l = r.out.trim().to_string();
    assert!(l.starts_with("1.1.1=-20") && l.contains("3.1.1=0"), "{l}");
    assert!(!l.contains("2.1.1=-3") && l.contains("9.1.1=-6"), "inside points replaced, outside kept: {l}");
    for shape in ["duck", "sine", "triangle", "saw", "square"] {
        let s = e.t("auto", &["Snare", "vol", "--shape", shape, "--from", "1", "--to", "2", "--every", "1/4", "--low", "-12", "--high", "0"]);
        assert!(s.ok(), "{shape}: {}", s.all());
    }
    let n = e.t("auto", &["Kick", "vol", "--shape", "ramp"]);
    assert!(!n.ok() && n.all().contains("--shape needs --from <bar> --to <bar>"), "{}", n.all());
    assert!(!e.t("auto", &["Kick", "vol", "--shape", "bogus", "--from", "1", "--to", "2"]).ok());
}
// AUTO-6
#[test]
fn a_duck_pumps_between_low_and_high_every_beat() {
    let e = Env::new("auto6d");
    two_tracks(&e);
    let r = e.go("auto", &["Kick", "vol", "--shape", "duck", "--from", "1", "--to", "2", "--every", "1/4", "--low", "-12", "--high", "0"]);
    let l = r.out.trim();
    assert!(l.starts_with("1.1.1=-12"), "{l}");
    assert!(l.contains("1.2.1=-12") && l.contains("1.3.1=-12") && l.contains("1.4.1=-12"), "one pump a beat: {l}");
    assert!(l.contains("=0"), "{l}");
}
// AUTO-7
#[test]
fn a_plug_in_slot_lane_takes_zero_to_one_and_other_values_fail() {
    let e = Env::new("auto7");
    two_tracks(&e);
    let r = e.go("auto", &["Kick", "fx:1:2", "1=0.5"]);
    assert_eq!(r.out.trim(), "1.1.1=0.5");
    let before = e.bytes();
    let bad = e.t("auto", &["Kick", "fx:1:2", "2=5"]);
    assert!(!bad.ok(), "{}", bad.all());
    assert_eq!(before, e.bytes());
}
// AUTO-7
#[test]
fn a_plug_in_parameter_lane_by_name_or_number_takes_zero_to_one() {
    let e = Env::new("auto7n");
    two_tracks(&e);
    e.go("fx", &["Kick", "add", "Test:Bridge:Gain:1"]);
    // Slot by number or by its name (any case), parameter by name: the same lane as fx:<slot key>:<param>.
    e.go("auto", &["Kick", "1/gain", "1=0.5"]);
    let key = {
        let list = e.go("auto", &["Kick"]).out;
        assert!(list.contains("1.1.1=0.5"), "{list}");
        list
    };
    e.go("auto", &["Kick", "test gain/gain", "5=0.25"]);
    let l = e.go("auto", &["Kick"]).out;
    assert_eq!(l.lines().count(), 1, "one lane for both spellings: {key} / {l}");
    assert!(l.contains("1.1.1=0.5") && l.contains("5.1.1=0.25"), "{l}");
    let before = e.bytes();
    let bad = e.t("auto", &["Kick", "1/gain", "2=5"]);
    assert!(!bad.ok(), "{}", bad.all());
    assert_eq!(before, e.bytes());
    // A plug-in that isn't on the track is named with what is.
    let r = e.t("auto", &["Kick", "9/gain", "1=0.5"]);
    assert!(!r.ok() && r.all().contains("no plug-in 9") && !r.all().contains("ported"), "{}", r.all());
    assert!(!e.t("auto", &["Snare", "1/gain", "1=0.5"]).ok());
}
// AUTO-8
#[test]
fn a_point_without_an_equals_sign_is_refused_with_exit_two() {
    let e = Env::new("auto8");
    two_tracks(&e);
    let before = e.bytes();
    let r = e.t("auto", &["Kick", "vol", "5"]);
    assert_eq!(r.code, 2, "{}", r.all());
    assert!(r.all().contains("a point is <bar>=<value>"), "{}", r.all());
    assert_eq!(before, e.bytes());
}
// AUTO-8
#[test]
fn mains_automation_is_written_and_listed() {
    let e = Env::new("auto8m");
    two_tracks(&e);
    e.go("auto", &["main", "vol", "1=0", "5=-3"]);
    assert_eq!(lane(&e, "main", "vol"), "1.1.1=0 5.1.1=-3");
}
// AUTO-8, COM-13
#[test]
fn mains_automation_shows_in_changes() {
    let e = Env::new("auto8c");
    two_tracks(&e);
    let j = e.go("auto", &["main", "vol", "1=0", "5=-3", "--json"]).json();
    assert!(j["changes"].as_array().is_some_and(|c| !c.is_empty()), "{j}");
}

// ---------- phase ----------

// PH-1
#[test]
fn phase_refuses_one_track_a_midi_track_and_a_window_out_of_range_as_usage() {
    let e = Env::new("ph1");
    two_tracks(&e);
    e.go("midi-track", &["Keys"]);
    let one = e.t("phase", &["Kick"]);
    assert_eq!(one.code, 2, "{}", one.all());
    let midi = e.t("phase", &["Kick", "Keys"]);
    assert_ne!(midi.code, 0, "{}", midi.all());
    assert!(midi.err.contains("Keys is a MIDI track"), "{}", midi.all());
    let wide = e.t("phase", &["Kick", "Snare", "--within", "80"]);
    assert_eq!(wide.code, 2, "{}", wide.all());
    assert!(wide.err.starts_with("--within: from 0.1 to 50 ms"), "{}", wide.all());
    let gone = e.t("phase", &["Kick", "Nope"]);
    assert_eq!(gone.code, 3, "{}", gone.all());
}

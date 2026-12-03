//! Bugs found in the 2026-12-03 hunt: values the CLI clamped or misread instead of refusing, and notes put in the wrong clip.
#[path = "spec_midi_support/mod.rs"]
mod support;
use support::*;

// BARS-2: a note with no clip under it gets its own clip, it isn't pulled into another clip's start.
#[test]
fn bars_add_puts_a_note_before_the_only_clip_in_a_clip_of_its_own() {
    let h = Home::new("bug-bars-place");
    let p = h.project();
    p.midi_track("Keys");
    p.good("midi", &["Keys", "--at", "5", "--bars", "4"]);
    p.good("bars", &["Keys", "1-8", "--add", r#"[{"pitch":"C3","at":0,"length":1}]"#]);
    let j = p.run("bars", &["Keys", "1", "--json"]).json();
    assert_eq!(j["result"].as_array().map(|a| a.len()), Some(1), "the note is in bar 1: {j}");
    assert_eq!(p.clips("Keys").len(), 2);
}

// MIDI-4: velocity is refused outside 1-127, in bars too.
#[test]
fn bars_add_refuses_a_velocity_past_127() {
    let h = Home::new("bug-bars-vel");
    let p = h.project();
    p.midi_track("Keys");
    let o = p.refused("bars", &["Keys", "1", "--add", r#"[{"pitch":"C3","at":0,"length":1,"velocity":200}]"#], 2);
    assert!(o.both().contains("velocity 200 (1-127)"), "{}", o.both());
}

// COPYB-2: the velocity tool's ramp end is --velocity-to, so --to stays the bar.
#[test]
fn copy_bars_with_the_velocity_tool_keeps_to_as_the_bar() {
    let h = Home::new("bug-copyb-to");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1},{"pitch":"D3","at":1,"length":1},{"pitch":"E3","at":2,"length":1}]"#);
    p.good("copy-bars", &["Keys", "1", "--to", "9", "--tool", "velocity", "--from", "40", "--velocity-to", "120"]);
    let j = p.run("bars", &["Keys", "9", "--json"]).json();
    let v: Vec<i64> = j["result"].as_array().unwrap().iter().map(|n| n["velocity"].as_i64().unwrap()).collect();
    assert_eq!(v, [40, 80, 120], "{j}");
}

// COPYB-4: a bare --to is usage.
#[test]
fn copy_bars_with_a_bare_to_is_usage() {
    let h = Home::new("bug-copyb-bare");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    p.refused("copy-bars", &["Keys", "1", "--to"], 2);
}

#[test]
fn tempo_sig_refuses_beats_out_of_range_and_bar_0() {
    let h = Home::new("bug-sig");
    let p = h.project();
    for s in ["5=0/4", "5=99/4", "0=7/8"] { p.refused("tempo", &["--sig", s], 2); }
}

#[test]
fn an_auto_point_with_no_value_is_refused() {
    let h = Home::new("bug-auto-empty");
    let p = h.project();
    p.audio_track("Kick");
    for pt in ["5=", "5=!", "5=-6=3"] { p.refused("auto", &["Kick", "vol", pt], 2); }
}

#[test]
fn transform_refuses_factor_and_strength_out_of_range() {
    let h = Home::new("bug-xf-range");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    let o = p.refused("transform", &[&format!("#{c}"), "stretch", "--factor", "100"], 2);
    assert!(o.both().contains("factor is"), "{}", o.both());
    p.refused("transform", &[&format!("#{c}"), "quantize", "--strength", "5"], 2);
}

#[test]
fn rename_to_an_empty_name_is_usage() {
    let h = Home::new("bug-rename-empty");
    let p = h.project();
    p.audio_track("Kick");
    p.refused("rename", &["Kick", ""], 2);
    p.refused("rename", &["Kick", "  "], 2);
}

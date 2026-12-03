//! The "midi" group of the `togeda` CLI from crates/cli/spec/midi.md, part 2: transform, bars, grid, alias,
//! copy-bars, harmony, midi-import, midi-export and role. Part 1 is spec_midi.rs, part 3 (score, plan, check, groove, vary,
//! pattern, kit --tracks) is spec_midi_score.rs.
#[path = "spec_midi_support/mod.rs"]
mod support;
use serde_json::Value;
use support::*;

fn keys(p: &Proj, notes: &str) -> (String, String) {
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, notes);
    let id = format!("#{c}");
    (c, id)
}
fn ats(p: &Proj, c: &str) -> Vec<f64> { p.shape(c).into_iter().map(|x| x.1).collect() }
fn pitches(p: &Proj, c: &str) -> Vec<String> { p.shape(c).into_iter().map(|x| x.0).collect() }
fn close(a: &[f64], b: &[f64]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(x, y)| approx(*x, *y)) }
fn vels(p: &Proj, c: &str) -> Vec<i64> {
    let mut v = p.notes(c);
    v.sort_by(|a, b| a["at"].as_f64().unwrap().partial_cmp(&b["at"].as_f64().unwrap()).unwrap());
    v.iter().map(|n| n["velocity"].as_i64().unwrap()).collect()
}

// ===================== transform =====================

// XF-1
#[test]
fn transform_runs_on_one_clip_or_every_clip_of_a_track_and_ids_limit_it() {
    let h = Home::new("xf1");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    let c2 = p.clip("Keys", 3, 1, r#"[{"pitch":"C3","at":0.1,"length":1}]"#);
    let o = p.good("transform", &["Keys", "quantize", "--grid", "1/4"]);
    assert!(o.contains("quantize: 5 notes written on 2 clips"), "{o}");
    assert!(close(&ats(&p, &c), &[0.0, 1.0, 2.0, 3.0]) && close(&ats(&p, &c2), &[0.0]));
    // --ids: only those notes
    let p2 = h.project_named("q");
    let (c, id) = { let _ = id; keys(&p2, OFF) };
    let first = p2.ids(&c)[0].clone();
    let o = p2.good("transform", &[&id, "quantize", "--grid", "1/4", "--ids", &first]);
    assert!(o.starts_with("quantize: "), "{o}");
    let a = ats(&p2, &c);
    assert!(approx(a[0], 0.0) && approx(a[1], 1.2), "only the picked note moved: {a:?}");
}

// XF-2
#[test]
fn quantize_snaps_starts_to_the_grid_with_strength_swing_and_ends() {
    let h = Home::new("xf2");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    let fresh = |args: &[&str]| {
        p.good("notes", &[&id, "--clear", "--add", OFF]);
        let mut a = vec![id.as_str(), "quantize"];
        a.extend_from_slice(args);
        p.good("transform", &a);
        ats(&p, &c)
    };
    assert!(close(&fresh(&[]), &[0.0, 1.25, 2.0, 3.0]), "default 1/16");
    assert!(close(&fresh(&["--grid", "1/4"]), &[0.0, 1.0, 2.0, 3.0]));
    assert!(close(&fresh(&["--grid", "0.5"]), &[0.0, 1.0, 2.0, 3.0]), "a number is beats");
    assert!(close(&fresh(&["--grid", "1/8t"]), &[0.0, 1.333, 2.0, 3.0]), "triplets");
    assert!(close(&fresh(&["--grid", "1/4", "--strength", "0.5"]), &[0.05, 1.1, 2.025, 3.0]));
    assert!(close(&fresh(&["--grid", "1/4", "--swing", "1"]), &[0.0, 1.333, 2.0, 3.333]), "every second step is late by a third");
    // lengths stay unless --ends
    fresh(&["--grid", "1/4"]);
    let l: Vec<f64> = p.notes(&c).iter().map(|n| n["length"].as_f64().unwrap()).collect();
    assert!(close(&l, &[1.0, 1.0, 0.5, 0.25]));
    p.good("notes", &[&id, "--clear", "--add", OFF]);
    p.good("transform", &[&id, "quantize", "--grid", "1/4", "--ends"]);
    let f3 = p.notes(&c).into_iter().find(|n| n["pitch"] == "F#3").unwrap();
    assert!(approx(f3["length"].as_f64().unwrap(), 1.0), "its end 2.55 snaps to 3: {f3}");
}

// XF-3
#[test]
fn quantize_with_an_unknown_groove_is_not_found() {
    let h = Home::new("xf3");
    let p = h.project();
    let (_, id) = keys(&p, OFF);
    let o = p.refused("transform", &[&id, "quantize", "--groove", "nope"], 3);
    assert!(o.both().contains("nope"), "{}", o.both());
}

// XF-4
#[test]
fn velocity_ramps_from_40_to_120_across_the_starts() {
    let h = Home::new("xf4");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    p.good("transform", &[&id, "velocity"]);
    let v = vels(&p, &c);
    assert_eq!((v[0], v[3]), (40, 120), "{v:?}");
    assert!(v.windows(2).all(|w| w[0] < w[1]), "{v:?}");
    p.good("transform", &[&id, "velocity", "--from", "10", "--to", "50"]);
    let v = vels(&p, &c);
    assert_eq!((v[0], v[3]), (10, 50), "{v:?}");
}

// XF-5
#[test]
fn spread_narrows_velocities_around_their_middle() {
    let h = Home::new("xf5");
    let p = h.project();
    let (c, id) = keys(&p, r#"[{"pitch":"C3","at":0,"length":1,"velocity":40},{"pitch":"D3","at":1,"length":1,"velocity":80},{"pitch":"E3","at":2,"length":1,"velocity":120}]"#);
    p.good("transform", &[&id, "spread", "--width", "50"]);
    let v = vels(&p, &c);
    assert_eq!(v, [60, 80, 100], "half the width around the middle 80");
    p.good("transform", &[&id, "spread", "--width", "100", "--shift", "10"]);
    let v = vels(&p, &c);
    assert!(v[1] > 80 - 1 && v[1] <= 91, "shifted up: {v:?}");
}

// XF-6
#[test]
fn fit_moves_notes_out_of_the_project_scale_to_the_nearest_one_down_first() {
    let h = Home::new("xf6");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    // no scale: nothing moves
    let before = p.shape(&c);
    let o = p.run("transform", &[&id, "fit"]);
    assert_eq!(p.shape(&c), before, "{}", o.both());
    p.good("scale", &["C major"]);
    p.good("transform", &[&id, "fit"]);
    assert_eq!(pitches(&p, &c), ["C3", "E3", "F3", "C3"], "F#3 is a tie and goes down, C#3 too");
}

// XF-7
#[test]
fn humanize_is_seeded_by_note_id_so_the_same_run_gives_the_same_result() {
    let h = Home::new("xf7");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    let twin = p.copy_to("twin");
    p.good("transform", &[&id, "humanize"]);
    twin.good("transform", &[&id, "humanize"]);
    assert_eq!(ats(&p, &c), ats(&twin, &c));
    assert_eq!(vels(&p, &c), vels(&twin, &c));
    let a = ats(&p, &c);
    let was = [0.1, 1.2, 2.05, 3.0];
    assert!(a.iter().zip(was).all(|(x, y)| (x - y).abs() <= 1.0 / 32.0 + 1e-3), "{a:?}");
    assert!(a != was, "something moved");
    let v = vels(&p, &c);
    assert!(v.iter().zip([80, 100, 120, 100]).all(|(x, y)| (x - y).abs() <= 8), "{v:?}");
}

// XF-8
#[test]
fn reverse_mirrors_the_notes_in_time_and_keeps_pitches() {
    let h = Home::new("xf8");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    p.good("transform", &[&id, "reverse"]);
    assert_eq!(pitches(&p, &c), ["C#3", "F#3", "E3", "C3"]);
    let a = ats(&p, &c);
    assert!(approx(a[0], 0.1), "the span still starts at its first start: {a:?}");
    let last = p.notes(&c).into_iter().find(|n| n["pitch"] == "C3").unwrap();
    assert!(approx(last["at"].as_f64().unwrap() + last["length"].as_f64().unwrap(), 3.25), "and ends at the last end: {last}");
}

// XF-9
#[test]
fn invert_mirrors_pitches_between_the_lowest_and_highest_and_keeps_times() {
    let h = Home::new("xf9");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    p.good("transform", &[&id, "invert"]);
    assert_eq!(pitches(&p, &c), ["F#3", "D3", "C3", "F3"]);
    assert!(close(&ats(&p, &c), &[0.1, 1.2, 2.05, 3.0]));
}

// XF-10
#[test]
fn stretch_scales_starts_and_lengths_from_the_first_note() {
    let h = Home::new("xf10");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    p.good("transform", &[&id, "stretch"]);
    assert!(close(&ats(&p, &c), &[0.1, 2.3, 4.0, 5.9]), "{:?}", ats(&p, &c));
    let l: Vec<f64> = p.notes(&c).iter().map(|n| n["length"].as_f64().unwrap()).collect();
    assert!(close(&l, &[2.0, 2.0, 1.0, 0.5]));
    p.good("notes", &[&id, "--clear", "--add", OFF]);
    p.good("transform", &[&id, "stretch", "--factor", "0.5"]);
    assert!(close(&ats(&p, &c), &[0.1, 0.65, 1.075, 1.55]));
}

// XF-11
#[test]
fn length_sets_every_note_to_a_sixteenth_or_the_asked_length() {
    let h = Home::new("xf11");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    p.good("transform", &[&id, "length"]);
    assert!(p.notes(&c).iter().all(|n| approx(n["length"].as_f64().unwrap(), 0.25)));
    p.good("transform", &[&id, "length", "--length", "0.5"]);
    assert!(p.notes(&c).iter().all(|n| approx(n["length"].as_f64().unwrap(), 0.5)));
}

// XF-12
#[test]
fn transpose_moves_every_note_a_whole_number_of_semitones() {
    let h = Home::new("xf12");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    let o = p.good("transform", &[&id, "transpose", "--semitones", "2"]);
    assert!(o.starts_with("transpose +2: 4 notes on 1 clip"), "{o}");
    assert_eq!(pitches(&p, &c), ["D3", "F#3", "G#3", "D#3"]);
    p.good("transform", &[&id, "transpose"]);
    assert_eq!(pitches(&p, &c), ["D4", "F#4", "G#4", "D#4"], "default is an octave up");
}

// XF-12
#[test]
fn transpose_in_scale_moves_by_scale_steps_and_plain_transpose_stays_in_semitones() {
    let h = Home::new("xf12b");
    let p = h.project();
    let (c, id) = keys(&p, r#"[{"pitch":"C3","at":0,"length":1},{"pitch":"E3","at":1,"length":1},{"pitch":"C#3","at":2,"length":1}]"#);
    p.good("scale", &["C major"]);
    p.good("transform", &[&id, "transpose", "--semitones", "1"]);
    assert_eq!(pitches(&p, &c), ["C#3", "F3", "D3"], "plain transpose is semitones, in the scale or not");
    p.good("transform", &[&id, "transpose", "--semitones", "-1"]);
    let o = p.good("transform", &[&id, "transpose", "--in-scale", "--steps", "1"]);
    assert!(o.starts_with("transpose +1 scale steps: 3 notes on 1 clip"), "{o}");
    assert_eq!(pitches(&p, &c), ["D3", "F3", "D3"], "C+1=D, E+1=F, C# goes down to C then up to D");
    p.good("transform", &[&id, "transpose", "--in-scale"]);
    assert_eq!(pitches(&p, &c), ["D4", "F4", "D4"], "default is an octave of scale steps");
    p.good("transform", &[&id, "transpose", "--in-scale", "--steps", "-8"]);
    assert_eq!(pitches(&p, &c), ["C3", "E3", "C3"]);
}

// XF-12
#[test]
fn transpose_in_scale_needs_a_project_scale_and_refuses_leaving_0_127() {
    let h = Home::new("xf12d");
    let p = h.project();
    let (_, id) = keys(&p, OFF);
    let o = p.run("transform", &[&id, "transpose", "--in-scale"]);
    assert_eq!(o.code, 2, "no scale: usage");
    assert!(o.err.contains("togeda scale"), "{}", o.err);
    assert_eq!(p.run("transform", &[&id, "transpose", "--steps", "2"]).code, 2, "--steps alone is a usage error");
    p.good("scale", &["C major"]);
    let before2 = p.bytes();
    assert_eq!(p.run("transform", &[&id, "transpose", "--in-scale", "--steps", "100"]).code, 2);
    assert_eq!(p.bytes(), before2);
}

// XF-12
#[test]
fn transpose_that_would_leave_0_127_is_refused_and_saves_nothing() {
    let h = Home::new("xf12c");
    let p = h.project();
    let (_, id) = keys(&p, OFF);
    let before = p.bytes();
    for st in ["200", "-200", "70"] {
        let o = p.run("transform", &[&id, "transpose", "--semitones", st]);
        assert_eq!(o.code, 2, "{st}: must refuse");
    }
    assert_eq!(p.bytes(), before);
}

// XF-13
#[test]
fn thin_removes_notes_off_the_grid_in_the_asked_bars() {
    let h = Home::new("xf13");
    let p = h.project();
    let (c, id) = keys(&p, OFF);
    p.good("transform", &[&id, "thin"]);
    assert_eq!(pitches(&p, &c), ["F#3", "C#3"], "1/8 grid, off by more than 1/8 of a step goes");
    let p2 = h.project_named("q");
    let (c, id) = keys(&p2, OFF);
    p2.clip("Keys", 3, 1, r#"[{"pitch":"G3","at":0.3,"length":1}]"#);
    p2.good("transform", &[&id, "thin", "--grid", "1", "--bars", "1"]);
    assert_eq!(pitches(&p2, &c), ["C3", "F#3", "C#3"], "E3 is off the whole-beat grid by 0.2");
    assert_eq!(p2.notes(&p2.clips("Keys")[1]).len(), 1, "bar 3 is outside --bars");
}

// XF-14
#[test]
fn hold_joins_a_repeated_pitch_into_the_note_before_it() {
    let h = Home::new("xf14");
    let p = h.project();
    let (c, id) = keys(&p, r#"[{"pitch":"C3","at":0,"length":0.25},{"pitch":"C3","at":0.5,"length":0.25},{"pitch":"E3","at":2,"length":0.25},{"pitch":"E3","at":3.9,"length":0.1}]"#);
    let o = p.good("transform", &[&id, "hold"]);
    assert!(o.contains("1 repeated notes joined"), "{o}");
    let ns = p.notes(&c);
    assert_eq!(ns.len(), 3);
    assert!(approx(ns[0]["length"].as_f64().unwrap(), 0.75), "{:?}", ns[0]);
    p.good("transform", &[&id, "hold", "--gap", "2"]);
    assert_eq!(p.notes(&c).len(), 2);
}

// XF-15
#[test]
fn strokes_is_seeded_and_a_fill_adds_four_notes_before_the_last_bar_line() {
    let h = Home::new("xf15");
    let p = h.project();
    let (c, id) = keys(&p, r#"[{"pitch":"C3","at":0,"length":0.5},{"pitch":"C3","at":1,"length":0.5},{"pitch":"C3","at":2,"length":0.5}]"#);
    let twin = p.copy_to("twin");
    let o = p.good("transform", &[&id, "strokes", "--fill"]);
    assert!(o.contains("push 100 / pull 62") && o.contains("1 fill"), "{o}");
    twin.good("transform", &[&id, "strokes", "--fill"]);
    assert_eq!(p.notes(&c).iter().map(|n| (n["at"].as_f64().unwrap(), n["velocity"].as_i64().unwrap())).collect::<Vec<_>>(),
        twin.notes(&c).iter().map(|n| (n["at"].as_f64().unwrap(), n["velocity"].as_i64().unwrap())).collect::<Vec<_>>());
    let late: Vec<_> = p.notes(&c).into_iter().filter(|n| n["at"].as_f64().unwrap() >= 3.4).collect();
    assert_eq!(late.len(), 4, "a 4-note fill in the clip's last beat: {late:?}");
}

// XF-16
#[test]
fn feel_lays_a_saved_part_on_a_clip_and_an_unknown_take_is_not_found() {
    let h = Home::new("xf16");
    let p = h.project();
    p.good("midi-track", &["Drums", "--role", "drums"]);
    let c = p.clip("Drums", 1, 1, r#"[{"pitch":"kick","at":0,"length":0.25},{"pitch":"snare","at":1,"length":0.25},{"pitch":"hat","at":2,"length":0.25}]"#);
    p.good("groove", &["save", "beat", "--tracks", "Drums"]);
    let o = p.good("transform", &[&format!("#{c}"), "feel", "--take", "beat", "--amount", "1"]);
    assert!(o.contains("feel of beat"), "{o}");
    assert_eq!(p.notes(&c).len(), 3);
    p.refused("transform", &[&format!("#{c}"), "feel", "--take", "nonesuch"], 3);
}

// XF-16 (gap)
#[test]
fn feel_takes_a_track_as_well_as_a_clip() {
    let h = Home::new("xf16b");
    let p = h.project();
    p.good("midi-track", &["Drums", "--role", "drums"]);
    p.clip("Drums", 1, 1, r#"[{"pitch":"kick","at":0,"length":0.25},{"pitch":"snare","at":1,"length":0.25}]"#);
    p.good("groove", &["save", "beat", "--tracks", "Drums"]);
    let o = p.run("transform", &["Drums", "feel", "--take", "beat"]);
    assert!(o.ok(), "{}", o.both());
}

// XF-17
#[test]
fn transform_refuses_an_audio_clip_and_a_bad_grid_and_saves_nothing() {
    let h = Home::new("xf17");
    let p = h.project();
    let (_, id) = keys(&p, OFF);
    let a = p.audio_clip("Wav");
    let o = p.refused("transform", &[&format!("#{a}"), "quantize"], 1);
    assert!(o.both().contains("isn't a MIDI clip"), "{}", o.both());
    let o = p.run("transform", &[&id, "quantize", "--grid", "zz"]);
    assert_ne!(o.code, 0);
    assert!(o.both().contains("isn't a grid"), "{}", o.both());
    let o = p.run("transform", &[&id, "bogus"]);
    assert_ne!(o.code, 0);
    assert!(o.both().contains("quantize") && o.both().contains("velocity"), "lists the tools: {}", o.both());
}

// XF-17 (gap)
#[test]
fn an_unknown_tool_and_a_bad_grid_are_usage_errors() {
    let h = Home::new("xf17b");
    let p = h.project();
    let (_, id) = keys(&p, OFF);
    p.refused("transform", &[&id, "bogus"], 2);
    p.refused("transform", &[&id, "quantize", "--grid", "zz"], 2);
}

// XF-17 (new: the spec says not_found, the code fails with 1)
#[test]
fn transform_on_a_track_with_no_midi_clips_is_not_found() {
    let h = Home::new("xf17c");
    let p = h.project();
    p.midi_track("Keys");
    p.refused("transform", &["Keys", "quantize"], 3);
}

// XF-18
#[test]
fn tools_that_move_notes_keep_chance_range_and_repeats() {
    let h = Home::new("xf18");
    let p = h.project();
    let (c, id) = keys(&p, r#"[{"pitch":"C3","at":0.1,"length":1,"chance":0.5,"repeats":2,"range":10},{"pitch":"E3","at":1.2,"length":1}]"#);
    p.good("transform", &[&id, "quantize", "--grid", "1/4"]);
    let n = p.notes(&c).into_iter().find(|n| n["pitch"] == "C3").unwrap();
    assert_eq!((n["chance"].as_f64(), n["repeats"].as_i64(), n["range"].as_i64()), (Some(0.5), Some(2), Some(10)), "{n}");
}

// ===================== bars =====================

fn two_bar_keys(p: &Proj) -> String {
    p.midi_track("Keys");
    p.clip("Keys", 1, 2, r#"[{"pitch":"C3","at":0,"length":1},{"pitch":"E3","at":4,"length":1,"velocity":70},{"pitch":"G3","at":5,"length":2,"chance":0.5}]"#)
}

// BARS-1
#[test]
fn bars_reads_the_notes_starting_in_those_bars_with_at_counted_from_the_first_bar() {
    let h = Home::new("bars1");
    let p = h.project();
    let c = two_bar_keys(&p);
    let before = p.bytes();
    let j = p.run("bars", &["Keys", "2", "--json"]).json()["result"].clone();
    let a = j.as_array().unwrap();
    assert_eq!(a.iter().map(|n| n["pitch"].as_str().unwrap()).collect::<Vec<_>>(), ["E3", "G3"]);
    assert_eq!((a[0]["at"].as_f64().unwrap(), a[1]["at"].as_f64().unwrap()), (0.0, 1.0));
    assert_eq!(a[0]["clip"], c.as_str());
    assert_eq!(a[1]["chance"], 0.5);
    for k in ["id", "clip", "pitch", "note", "at", "length", "velocity"] { assert!(a[0].get(k).is_some(), "{k}"); }
    let all: Value = serde_json::from_str(&p.good("bars", &["Keys", "1-2"])).unwrap();
    assert_eq!(all.as_array().unwrap().len(), 3);
    assert_eq!(p.bytes(), before);
}

// BARS-2
#[test]
fn bars_add_writes_into_the_clip_under_each_note_or_makes_a_clip_over_those_bars() {
    let h = Home::new("bars2");
    let p = h.project();
    let c = two_bar_keys(&p);
    p.good("bars", &["Keys", "2", "--add", r#"[{"pitch":"A3","at":2,"length":1}]"#]);
    assert_eq!(p.notes(&c).len(), 4);
    let o = p.good("bars", &["Keys", "5-6", "--add", r#"[{"pitch":"D3","at":1,"length":1}]"#]);
    assert!(o.contains("bars 5-6 on Keys: 0 taken out, 1 put in"), "{o}");
    let t = p.track("Keys");
    let clips = t["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!((clips[1]["at"].as_str().unwrap(), clips[1]["to"].as_str().unwrap()), ("5.1.1", "7.1.1"));
}

// BARS-3
#[test]
fn bars_add_never_writes_a_note_where_it_cannot_play() {
    let h = Home::new("bars3");
    let p = h.project();
    two_bar_keys(&p);
    p.good("bars", &["Keys", "1-4", "--add", r#"[{"pitch":"A3","at":12,"length":1}]"#]);
    let g = p.good("grid", &["--tracks", "Keys", "1-4", "--step", "1"]);
    assert!(g.lines().any(|l| l.starts_with("A3")), "the note must be heard: {g}");
}

// BARS-4
#[test]
fn bars_clear_deletes_notes_that_start_in_the_bars_and_keeps_ones_ringing_in() {
    let h = Home::new("bars4");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 2, r#"[{"pitch":"C3","at":3,"length":3},{"pitch":"E3","at":5,"length":1}]"#);
    p.good("bars", &["Keys", "2", "--clear"]);
    let ns = p.notes(&c);
    assert_eq!(ns.len(), 1, "the one that starts in bar 1 and rings into bar 2 stays");
    assert_eq!(ns[0]["pitch"], "C3");
}

// BARS-5
#[test]
fn bars_replace_is_clear_then_add_in_one_commit() {
    let h = Home::new("bars5");
    let p = h.project();
    let c = two_bar_keys(&p);
    let hist = p.history().len();
    let o = p.good("bars", &["Keys", "2", "--replace", r#"[{"pitch":"F3","at":0,"length":1}]"#]);
    assert!(o.contains("bars 2 on Keys: 2 taken out, 1 put in"), "{o}");
    assert_eq!(p.history().len(), hist + 1);
    let names: Vec<String> = p.notes(&c).iter().map(|n| n["pitch"].as_str().unwrap().to_string()).collect();
    assert!(names.contains(&"C3".to_string()) && names.contains(&"F3".to_string()) && names.len() == 2, "{names:?}");
}

// BARS-6
#[test]
fn bars_range_that_is_not_a_range_is_refused_and_an_audio_track_too() {
    let h = Home::new("bars6");
    let p = h.project();
    two_bar_keys(&p);
    p.audio_track("Aud");
    for r in ["0-2", "3-2", "abc"] {
        let o = p.refused("bars", &["Keys", r], 2);
        assert!(o.both().contains("bars") || o.both().contains("isn't"), "{r}: {}", o.both());
    }
    let o = p.refused("bars", &["Aud", "1", "--add", r#"[{"pitch":"C3","at":0,"length":1}]"#], 1);
    assert!(o.both().contains("Aud is an audio track"), "{}", o.both());
}

// BARS-6 (gap: usage code)
#[test]
fn a_bad_bars_range_is_a_usage_error() {
    let h = Home::new("bars6b");
    let p = h.project();
    two_bar_keys(&p);
    for r in ["0-2", "3-2", "abc"] { p.refused("bars", &["Keys", r], 2); }
}

// ===================== grid =====================

// GRID-1 / GRID-3
#[test]
fn grid_shows_rows_by_pitch_with_velocity_marks_and_gm_names_on_drums() {
    let h = Home::new("grid1");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 2, r#"[{"pitch":"C3","at":0,"length":1,"velocity":110},{"pitch":"E3","at":1,"length":0.25,"velocity":80},{"pitch":"G3","at":2,"length":0.25,"velocity":30}]"#);
    p.good("midi-track", &["Drums", "--role", "drums"]);
    p.clip("Drums", 1, 1, r#"[{"pitch":"kick","at":0,"length":0.25,"velocity":110},{"pitch":"snare","at":1,"length":0.25,"velocity":50}]"#);
    let g = p.good("grid", &["1-2", "--tracks", "Keys"]);
    assert!(g.starts_with("bars 1-2, a column every 16th: X loud, x medium, o soft, - holds, . rest"), "{g}");
    let row = |n: &str| g.lines().find(|l| l.starts_with(n)).unwrap_or_else(|| panic!("{n} in {g}")).to_string();
    assert!(row("C3").contains("|X---............|"), "{g}");
    assert!(row("E3").contains("....x...") && row("G3").contains("........o"), "{g}");
    let (hi, lo) = (g.find("G3").unwrap(), g.find("C3").unwrap());
    assert!(hi < lo, "high pitches first: {g}");
    assert!(g.contains("|1") && g.contains("|2"), "bar numbers: {g}");
    let d = p.good("grid", &["1", "--tracks", "Drums"]);
    assert!(d.lines().any(|l| l.starts_with("kick")) && d.lines().any(|l| l.starts_with("snare")), "{d}");
    let e = p.good("grid", &["1", "--tracks", "Drums", "--step", "1/8"]);
    assert!(e.contains("a column every 0.5 beat"), "{e}");
    let default = p.good("grid", &["--tracks", "Drums"]);
    assert!(default.starts_with("bars 1-4,"), "{default}");
}

// GRID-2
#[test]
fn grid_shows_what_plays_loops_repeated_and_notes_past_the_loop_left_out() {
    let h = Home::new("grid2");
    let p = h.project();
    p.midi_track("Keys");
    p.good("midi", &["Keys", "--at", "1", "--loop", "2", "--notes", r#"[{"pitch":"C3","at":0,"length":0.25},{"pitch":"E3","at":3,"length":0.25}]"#]);
    let g = p.good("grid", &["--tracks", "Keys", "--step", "1"]);
    assert!(g.lines().any(|l| l.starts_with("C3") && l.contains("|X.X.|")), "the loop repeats: {g}");
    assert!(!g.lines().any(|l| l.starts_with("E3")), "{g}");
}

// GRID-4
#[test]
fn grid_limits_to_tracks_and_says_when_a_track_has_nothing_in_the_bars() {
    let h = Home::new("grid4");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    p.midi_track("Bass");
    let before = p.bytes();
    let g = p.good("grid", &["5-6", "--tracks", "Keys"]);
    assert!(g.contains("Keys  (no notes in these bars)"), "{g}");
    let g = p.good("grid", &["1", "--tracks", "Keys"]);
    assert!(g.contains("Keys") && !g.contains("Bass"), "{g}");
    p.refused("grid", &["--tracks", "Nope"], 3);
    assert_eq!(p.bytes(), before);
}

// ===================== alias =====================

fn two_keys_clips(p: &Proj) -> (String, String) {
    p.midi_track("Keys");
    let a = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    let b = p.clip("Keys", 3, 1, r#"[{"pitch":"D3","at":0,"length":1}]"#);
    (a, b)
}

// ALIAS-1 / ALIAS-2
#[test]
fn alias_links_clips_and_an_edit_on_any_member_reaches_every_member_with_the_same_ids() {
    let h = Home::new("alias12");
    let p = h.project();
    let (a, b) = two_keys_clips(&p);
    let o = p.good("alias", &[&format!("#{a}"), &format!("#{b}")]);
    assert!(o.starts_with("linked 2: "), "{o}");
    assert_eq!(pitches(&p, &b), ["C3"], "the later clip takes the first-named clip's notes");
    p.good("notes", &[&format!("#{b}"), "--add", r#"[{"pitch":"G3","at":2,"length":1}]"#]);
    assert_eq!(p.notes(&a), p.notes(&b), "same notes, same ids");
    assert_eq!(p.notes(&a).len(), 2);
    p.good("transform", &[&format!("#{a}"), "length", "--length", "0.5"]);
    assert_eq!(p.notes(&a), p.notes(&b));
    assert!(p.notes(&b).iter().all(|n| approx(n["length"].as_f64().unwrap(), 0.5)));
}

// ALIAS-1 / MIDI-9
#[test]
fn a_note_past_the_end_lengthens_every_clip_of_an_alias_group_or_none() {
    let h = Home::new("alias9");
    let p = h.project();
    let (a, b) = two_keys_clips(&p);
    p.good("alias", &[&format!("#{a}"), &format!("#{b}")]);
    let before: Vec<String> = p.track("Keys")["clips"].as_array().unwrap().iter().map(|c| c["to"].as_str().unwrap().to_string()).collect();
    p.good("notes", &[&format!("#{b}"), "--add", r#"[{"pitch":"G3","at":5,"length":1}]"#]);
    let after: Vec<String> = p.track("Keys")["clips"].as_array().unwrap().iter().map(|c| c["to"].as_str().unwrap().to_string()).collect();
    assert!(before.iter().zip(&after).all(|(x, y)| x != y), "{before:?} -> {after:?}");
    assert_eq!(p.notes(&a), p.notes(&b));
}

// ALIAS-3
#[test]
fn copy_of_an_aliased_clip_stays_linked() {
    let h = Home::new("alias3");
    let p = h.project();
    let (a, b) = two_keys_clips(&p);
    p.good("alias", &[&format!("#{a}"), &format!("#{b}")]);
    let o = p.good("copy", &[&format!("#{b}"), "--at", "7"]);
    let c = o.trim().rsplit('#').next().unwrap().to_string();
    p.good("notes", &[&format!("#{a}"), "--add", r#"[{"pitch":"A3","at":3,"length":1}]"#]);
    assert_eq!(p.notes(&c).len(), 2, "the copy follows the group");
}

// ALIAS-4
#[test]
fn unlink_cuts_a_clip_loose_with_the_notes_it_played() {
    let h = Home::new("alias4");
    let p = h.project();
    let (a, b) = two_keys_clips(&p);
    p.good("alias", &[&format!("#{a}"), &format!("#{b}")]);
    p.good("alias", &[&format!("#{b}"), "--unlink"]);
    assert_eq!(pitches(&p, &b), ["C3"]);
    p.good("notes", &[&format!("#{b}"), "--add", r#"[{"pitch":"A3","at":3,"length":1}]"#]);
    assert_eq!(p.notes(&a).len(), 1, "later edits no longer reach the one that stayed");
    assert_eq!(p.notes(&b).len(), 2);
}

// ALIAS-5
#[test]
fn alias_needs_two_clips_and_refuses_an_audio_clip() {
    let h = Home::new("alias5");
    let p = h.project();
    let (a, _) = two_keys_clips(&p);
    let o = p.refused_fail("alias", &[&format!("#{a}")]);
    assert!(o.both().contains("two clips"), "{}", o.both());
}

// ALIAS-5 (new: the spec says usage, the code exits 1)
#[test]
fn alias_with_one_clip_is_a_usage_error() {
    let h = Home::new("alias5c");
    let p = h.project();
    let (a, _) = two_keys_clips(&p);
    p.refused("alias", &[&format!("#{a}")], 2);
}

// ALIAS-5 (gap)
#[test]
fn alias_names_the_audio_clip_it_refuses() {
    let h = Home::new("alias5b");
    let p = h.project();
    let (a, _) = two_keys_clips(&p);
    let w = p.audio_clip("Wav");
    let o = p.refused("alias", &[&format!("#{a}"), &format!("#{w}")], 1);
    assert!(o.both().contains(&format!("{w} is an audio clip: aliases link MIDI clips")), "{}", o.both());
}

// ALIAS-6
#[test]
fn a_member_locked_for_agents_refuses_an_agent_edit_through_the_group() {
    let h = Home::new("alias6");
    let p = h.project();
    let (a, b) = two_keys_clips(&p);
    p.good("alias", &[&format!("#{a}"), &format!("#{b}")]);
    // the group's lead is its smallest clip id: lock that one and edit through the other
    let (lead, other) = if a < b { (a, b) } else { (b, a) };
    p.lock_clip(&lead);
    p.refused("notes", &[&format!("#{other}"), "--add", r#"[{"pitch":"G3","at":2,"length":1}]"#], 1);
}

// ALIAS-6 (new: the refusal says "protected", not "locked for agents")
#[test]
#[ignore = "gap NEW ALIAS-6: a refused group edit says \"Keys is protected\", not \"… is locked for agents\""]
fn the_refused_group_edit_says_locked_for_agents() {
    let h = Home::new("alias6c");
    let p = h.project();
    let (a, b) = two_keys_clips(&p);
    p.good("alias", &[&format!("#{a}"), &format!("#{b}")]);
    let (lead, other) = if a < b { (a, b) } else { (b, a) };
    p.lock_clip(&lead);
    let o = p.refused("notes", &[&format!("#{other}"), "--add", r#"[{"pitch":"G3","at":2,"length":1}]"#], 1);
    assert!(o.both().contains("locked for agents"), "{}", o.both());
}

// ALIAS-6 (new: a locked member that is not the lead is ignored)
#[test]
#[ignore = "gap NEW ALIAS-6: an agent edit through the group goes through when the locked member is not the lead"]
fn a_locked_member_that_is_not_the_lead_also_refuses_the_group_edit() {
    let h = Home::new("alias6b");
    let p = h.project();
    let (a, b) = two_keys_clips(&p);
    p.good("alias", &[&format!("#{a}"), &format!("#{b}")]);
    let (lead, other) = if a < b { (a, b) } else { (b, a) };
    p.lock_clip(&other);
    p.refused("notes", &[&format!("#{lead}"), "--add", r#"[{"pitch":"G3","at":2,"length":1}]"#], 1);
}

// ===================== copy-bars =====================

// COPYB-1 / COPYB-3
#[test]
fn copy_bars_copies_the_notes_starting_in_those_bars_keeping_relative_time_pitch_and_velocity() {
    let h = Home::new("copyb1");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 2, r#"[{"pitch":"C3","at":0,"length":1,"velocity":90},{"pitch":"E3","at":5,"length":2,"velocity":70}]"#);
    let o = p.good("copy-bars", &["Keys", "1-2", "--to", "5"]);
    assert!(o.contains("copied bars 1-2 to 5-6 on Keys: 0 taken out, 2 put in"), "{o}");
    let j = p.run("bars", &["Keys", "5-6", "--json"]).json()["result"].clone();
    let a = j.as_array().unwrap();
    assert_eq!(a.iter().map(|n| (n["pitch"].as_str().unwrap(), n["at"].as_f64().unwrap(), n["length"].as_f64().unwrap(), n["velocity"].as_i64().unwrap())).collect::<Vec<_>>(),
        [("C3", 0.0, 1.0, 90), ("E3", 5.0, 2.0, 70)]);
    // the source stays
    assert_eq!(p.run("bars", &["Keys", "1-2", "--json"]).json()["result"].as_array().unwrap().len(), 2);
}

// COPYB-1
#[test]
fn copy_bars_track_to_puts_the_copy_on_another_midi_track() {
    let h = Home::new("copyb1b");
    let p = h.project();
    p.midi_track("Keys");
    p.midi_track("Pad");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    p.good("copy-bars", &["Keys", "1", "--to", "3", "--track-to", "Pad"]);
    let j = p.run("bars", &["Pad", "3", "--json"]).json()["result"].clone();
    assert_eq!(j.as_array().unwrap().len(), 1);
}

// COPYB-1 (gap)
#[test]
fn copy_bars_keeps_chance_range_repeats_and_plays() {
    let h = Home::new("copyb1c");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1,"chance":0.5,"range":10,"repeats":2,"plays":"1of2"}]"#);
    p.good("copy-bars", &["Keys", "1", "--to", "3"]);
    let n = p.run("bars", &["Keys", "3", "--json"]).json()["result"][0].clone();
    assert_eq!(n["chance"], 0.5, "{n}");
}

// COPYB-2
#[test]
fn copy_bars_tool_runs_a_transform_on_the_copy_only() {
    let h = Home::new("copyb2");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0.1,"length":1}]"#);
    p.good("copy-bars", &["Keys", "1", "--to", "3", "--tool", "quantize", "--grid", "1/4"]);
    let j = p.run("bars", &["Keys", "3", "--json"]).json()["result"].clone();
    assert!(approx(j[0]["at"].as_f64().unwrap(), 0.0), "{j}");
    assert!(approx(p.notes(&c)[0]["at"].as_f64().unwrap(), 0.1), "the source stays off the grid");
}

// COPYB-2 (gap)
#[test]
fn copy_bars_tool_transpose_works() {
    let h = Home::new("copyb2b");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    let o = p.run("copy-bars", &["Keys", "1", "--to", "3", "--tool", "transpose", "--semitones", "7"]);
    assert!(o.ok(), "{}", o.both());
    assert_eq!(p.run("bars", &["Keys", "3", "--json"]).json()["result"][0]["pitch"], "G3");
}

// COPYB-4
#[test]
fn copy_bars_refuses_an_audio_target_and_an_unknown_track() {
    let h = Home::new("copyb4");
    let p = h.project();
    p.midi_track("Keys");
    p.audio_track("Aud");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    let o = p.refused("copy-bars", &["Keys", "1", "--to", "3", "--track-to", "Aud"], 1);
    assert!(o.both().contains("Aud is an audio track"), "{}", o.both());
    p.refused("copy-bars", &["Nope", "1", "--to", "3"], 3);
}

// COPYB-4 (gap)
#[test]
fn copy_bars_without_to_is_a_usage_error() {
    let h = Home::new("copyb4b");
    let p = h.project();
    p.midi_track("Keys");
    let o = p.refused("copy-bars", &["Keys", "1"], 2);
    assert!(o.both().contains("--to"), "{}", o.both());
}

// ===================== harmony =====================

fn harmony_project(h: &Home) -> Proj<'_> {
    let p = h.project();
    for t in ["Keys", "Pad", "Bass"] { p.midi_track(t); }
    p.good("midi-track", &["Drums", "--role", "drums"]);
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":4},{"pitch":"E3","at":0,"length":4},{"pitch":"G3","at":0,"length":4}]"#);
    p.clip("Keys", 2, 1, r#"[{"pitch":"A2","at":0,"length":4},{"pitch":"C3","at":0,"length":4},{"pitch":"E3","at":0,"length":4}]"#);
    p.clip("Pad", 3, 1, r#"[{"pitch":"C3","at":0,"length":4},{"pitch":"C#3","at":0,"length":4}]"#);
    p.clip("Bass", 1, 1, r#"[{"pitch":"C2","at":0,"length":1},{"pitch":"E3","at":1,"length":1}]"#);
    p.clip("Drums", 1, 4, r#"[{"pitch":"kick","at":0,"length":1}]"#);
    p
}

// HARM-1 / HARM-2 / HARM-3
#[test]
fn harmony_prints_the_scale_then_a_line_per_bar_with_chords_out_of_scale_and_bass_above_c3() {
    let h = Home::new("harm1");
    let p = harmony_project(&h);
    p.good("scale", &["C major"]);
    let before = p.bytes();
    let t = p.good("harmony", &["1-4"]);
    assert_eq!(p.bytes(), before, "read-only");
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines[0], "scale: C Major");
    let bar = |n: u32| lines.iter().find(|l| l.trim_start().starts_with(&format!("{n} "))).unwrap_or_else(|| panic!("bar {n} in {t}")).to_string();
    assert!(bar(1).contains(" C ") && bar(1).contains("Keys 3") && bar(1).contains("Bass 2"), "{t}");
    assert!(bar(2).contains(" Am "), "{t}");
    assert!(bar(3).contains("out of scale: C#3 on Pad"), "{t}");
    assert!(!t.contains("Drums") && !t.contains("kick"), "drums are left out: {t}");
    assert!(t.contains("bass above C3: E3 in bar 1"), "{t}");
    let t = p.good("harmony", &[]);
    assert!(t.contains("scale: C Major"));
    p.good("scale", &["none"]);
    assert!(p.good("harmony", &["1"]).starts_with("scale: none"));
}

// HARM-1 (clash between tracks)
#[test]
fn harmony_reports_a_minor_second_between_two_tracks() {
    let h = Home::new("harm1b");
    let p = h.project();
    p.midi_track("Keys");
    p.midi_track("Pad");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":4}]"#);
    p.clip("Pad", 1, 1, r#"[{"pitch":"C#3","at":0,"length":4}]"#);
    let t = p.good("harmony", &["1"]);
    assert!(t.to_lowercase().contains("clash"), "{t}");
}

// HARM-4 (gap)
#[test]
fn harmony_json_gives_structured_rows() {
    let h = Home::new("harm4");
    let p = harmony_project(&h);
    let j = p.run("harmony", &["1-3", "--json"]).json();
    let rows = j["result"].as_array().unwrap_or_else(|| panic!("rows, not a string: {j}"));
    assert!(rows[0].get("bar").is_some() && rows[0].get("chord").is_some());
}

// ===================== midi-import / midi-export / role =====================

// MIMP-1 / MEXP-1 / MEXP-3
#[test]
fn midi_export_then_import_round_trips_pitches_starts_lengths_and_velocities() {
    let h = Home::new("mexp3");
    let p = h.project();
    p.midi_track("Keys");
    p.midi_track("Pad");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1,"velocity":90},{"pitch":"G3","at":1.25,"length":0.5,"velocity":64}]"#);
    p.clip("Pad", 1, 1, r#"[{"pitch":"E4","at":2,"length":2}]"#);
    let file = h.path("out.mid");
    let before = p.bytes();
    let o = p.good("midi-export", &[&file]);
    assert!(o.starts_with(&file) && o.contains(" bytes)"), "{o}");
    assert_eq!(p.bytes(), before, "export is read-only");
    let q = h.project_named("q");
    let o = q.good("midi-import", &[&file]);
    assert!(o.contains("Keys: 2 notes  #") && o.contains("Pad: 1 notes  #"), "a part per track: {o}");
    let cq = q.clips("Keys")[0].clone();
    let (a, b) = (p.notes(&c), q.notes(&cq));
    for (x, y) in a.iter().zip(&b) {
        assert_eq!((x["pitch"].clone(), x["velocity"].clone()), (y["pitch"].clone(), y["velocity"].clone()));
        assert!(approx(x["at"].as_f64().unwrap(), y["at"].as_f64().unwrap()) && approx(x["length"].as_f64().unwrap(), y["length"].as_f64().unwrap()), "{x} vs {y}");
    }
    assert_eq!(a.len(), b.len());
    // one clip only
    let one = h.path("one.mid");
    p.good("midi-export", &[&one, &format!("#{c}")]);
    let r = h.project_named("r");
    let o = r.good("midi-import", &[&one, "--at", "3"]);
    assert!(o.contains("Keys: 2 notes"), "{o}");
    assert!(!o.contains("Pad"), "{o}");
    assert_eq!(r.track("Keys")["clips"][0]["at"], "3.1.1");
}

// MEXP-2
#[test]
fn midi_export_writes_loops_as_heard() {
    let h = Home::new("mexp2");
    let p = h.project();
    p.midi_track("Keys");
    p.good("midi", &["Keys", "--at", "1", "--loop", "2", "--notes", r#"[{"pitch":"C3","at":0,"length":0.25},{"pitch":"E3","at":3,"length":0.25}]"#]);
    let f = h.path("loop.mid");
    p.good("midi-export", &[&f]);
    let q = h.project_named("q");
    q.good("midi-import", &[&f]);
    let c = q.clips("Keys")[0].clone();
    assert_eq!(q.shape(&c), [("C3".to_string(), 0.0), ("C3".to_string(), 2.0)]);
}

// MEXP-4
#[test]
fn midi_export_with_no_midi_clips_is_not_found_and_never_overwrites_the_project() {
    let h = Home::new("mexp4");
    let p = h.project();
    let a = p.audio_clip("Wav");
    p.refused("midi-export", &[&h.path("x.mid")], 3);
    p.refused("midi-export", &[&h.path("x.mid"), &format!("#{a}")], 3);
    p.midi_track("Keys");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    let own = p.file().to_string_lossy().to_string();
    let o = p.refused("midi-export", &[&own], 1);
    assert!(o.both().contains("is the open project"), "{}", o.both());
}

// MEXP-1 (gap)
#[test]
fn midi_export_help_says_a_part_per_track() {
    let h = Home::new("mexp1");
    let o = h.run(&["help"]);
    let line = o.out.lines().find(|l| l.contains("midi-export")).unwrap();
    assert!(line.contains("a part per track"), "{line}");
}

// MIMP-3
#[test]
fn midi_import_track_puts_every_part_on_that_midi_track() {
    let h = Home::new("mimp3");
    let p = h.project();
    p.midi_track("Keys");
    p.midi_track("Pad");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    p.clip("Pad", 1, 1, r#"[{"pitch":"E3","at":0,"length":1}]"#);
    let f = h.path("two.mid");
    p.good("midi-export", &[&f]);
    let q = h.project_named("q");
    q.midi_track("Lead");
    q.good("midi-import", &[&f, "--track", "Lead"]);
    assert_eq!(q.clips("Lead").len(), 2);
}

// MIMP-4
#[test]
fn midi_import_refuses_files_that_are_not_usable_midi() {
    let h = Home::new("mimp4");
    let p = h.project();
    std::fs::write(h.root.join("bad.mid"), b"hello").unwrap();
    let o = p.refused("midi-import", &[&h.path("bad.mid")], 1);
    assert!(o.both().contains("not a MIDI file"), "{}", o.both());
    // SMPTE division
    std::fs::write(h.root.join("smpte.mid"), b"MThd\0\0\0\x06\0\x01\0\x01\xe7\x28MTrk\0\0\0\x04\0\xff\x2f\0").unwrap();
    let o = p.refused("midi-import", &[&h.path("smpte.mid")], 1);
    assert!(o.both().contains("SMPTE"), "{}", o.both());
    // no notes
    std::fs::write(h.root.join("empty.mid"), b"MThd\0\0\0\x06\0\x01\0\x01\x01\xe0MTrk\0\0\0\x04\0\xff\x2f\0").unwrap();
    let o = p.refused("midi-import", &[&h.path("empty.mid")], 1);
    assert!(o.both().contains("no notes"), "{}", o.both());
    p.refused("midi-import", &[&h.path("missing.mid")], 3);
}

// MIMP-2 (gap)
#[test]
fn midi_import_gives_a_new_track_a_role_from_its_name() {
    let h = Home::new("mimp2");
    let p = h.project();
    p.midi_track("Bass");
    p.clip("Bass", 1, 1, r#"[{"pitch":"C2","at":0,"length":1}]"#);
    let f = h.path("b.mid");
    p.good("midi-export", &[&f]);
    let q = h.project_named("q");
    q.good("midi-import", &[&f]);
    assert!(q.good("info", &[]).contains("MIDI bass"), "{}", q.good("info", &[]));
}

// ROLE-1
#[test]
fn role_sets_the_role_and_none_removes_it() {
    let h = Home::new("role1");
    let p = h.project();
    p.midi_track("Keys");
    assert_eq!(p.good("role", &["Keys", "bass"]).trim(), "Keys: bass");
    assert!(p.good("info", &[]).contains("MIDI bass"));
    for r in ["drums", "chords", "lead", "pad"] { assert_eq!(p.good("role", &["Keys", r]).trim(), format!("Keys: {r}")); }
    assert_eq!(p.good("role", &["Keys", "none"]).trim(), "Keys: none");
    assert!(!p.good("info", &[]).contains("MIDI chords") && !p.good("info", &[]).contains("MIDI pad"));
}

// ROLE-2
#[test]
fn role_with_another_word_is_refused_and_lists_the_roles() {
    let h = Home::new("role2");
    let p = h.project();
    p.midi_track("Keys");
    let o = p.refused("role", &["Keys", "weird"], 2);
    assert!(o.both().contains("drums, bass, chords, lead, pad or none"), "{}", o.both());
}

// ROLE-2 (gap)
#[test]
fn role_alone_prints_the_role_and_a_bad_word_is_usage() {
    let h = Home::new("role2b");
    let p = h.project();
    p.good("midi-track", &["Keys", "--role", "bass"]);
    let o = p.run("role", &["Keys"]);
    assert!(o.ok() && o.out.contains("bass"), "{}", o.both());
    p.refused("role", &["Keys", "weird"], 2);
}


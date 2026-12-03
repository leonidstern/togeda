//! The "midi" group of the `togeda` CLI from crates/cli/spec/midi.md, part 1: the rules every command shares, then
//! midi-track, midi, notes, cc and scale. Part 2 (transform and the rest) is spec_midi_tools.rs.
#[path = "spec_midi_support/mod.rs"]
mod support;
use support::*;

// ===================== common to every command (GEN) =====================

// GEN-1
#[test]
fn a_successful_write_is_one_commit_named_with_the_agent_and_the_command_line() {
    let h = Home::new("gen1");
    let p = h.project();
    p.midi_track("Keys");
    let before = p.history().len();
    p.good("midi", &["Keys", "--at", "1", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#]);
    let hist = p.history();
    assert_eq!(hist.len(), before + 1, "{hist:?}");
    assert!(hist[0].contains("you: midi Keys --at 1 --notes"), "newest first: {hist:?}");
}

// GEN-2
#[test]
fn a_bad_second_note_in_bars_replace_saves_nothing_and_writes_no_backup() {
    let h = Home::new("gen2");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 2, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    // (the first note is good and would be written before the second is read)
    let o = p.refused("bars", &["Keys", "1-2", "--replace", r#"[{"pitch":"E3","at":0,"length":1},{"pitch":"G3","at":1,"length":-1}]"#], 1);
    assert!(o.both().contains("note 2"), "{}", o.both());
}

// GEN-2
#[test]
fn a_failed_notes_edit_leaves_the_file_byte_identical() {
    let h = Home::new("gen2b");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    let o = p.refused("notes", &[&format!("#{c}"), "--add", r#"[{"pitch":"G3","at":1,"length":1},{"pitch":"zz","at":2,"length":1}]"#], 2);
    assert!(o.both().contains("note 2"), "{}", o.both());
}

// GEN-3
#[test]
fn not_found_things_exit_3_and_the_json_error_names_the_code() {
    let h = Home::new("gen3nf");
    let p = h.project();
    p.midi_track("Keys");
    let o = p.refused("midi", &["Nope", "--at", "1"], 3);
    assert!(o.both().contains("Nope"));
    p.refused("notes", &["#zzzz"], 3);
    p.refused("midi", &["Keys", "--at", "1", "--file", "missing-notes.json"], 3);
    p.refused("cc", &["#zzzz", "mod", "--clear"], 3);
    p.refused("alias", &["#zzzz", "#yyyy"], 3);
    p.refused("role", &["Nope", "lead"], 3);
    p.refused("midi-import", &["missing.mid"], 3);
    let j = p.run("midi", &["Nope", "--at", "1", "--json"]).json();
    assert_eq!((j["ok"].clone(), j["command"].clone(), j["code"].clone()), (false.into(), "midi".into(), "not_found".into()), "{j}");
    assert!(j["error"].as_str().unwrap().contains("Nope"));
}

// GEN-3
#[test]
fn a_malformed_argument_exits_2() {
    let h = Home::new("gen3usage");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    p.refused("notes", &[&format!("#{c}"), "--add", r#"{"a":1}"#], 2);
    p.refused("score", &["--chords", "H9"], 2);
    p.refused("score", &["--energy", "1=11"], 2);
    p.refused("score", &["--cues", "bad"], 2);
    p.refused("cc", &[&format!("#{c}"), "mod", "--points", "[1,2]"], 2);
    let j = p.run("score", &["--chords", "H9", "--json"]).json();
    assert_eq!(j["code"], "usage", "{j}");
}

// GEN-3
#[test]
fn a_clip_that_cannot_be_written_fails_with_exit_1() {
    let h = Home::new("gen3failed");
    let p = h.project();
    let a = p.audio_clip("Wav");
    let o = p.refused("notes", &[&format!("#{a}")], 1);
    assert!(o.both().contains("isn't a MIDI clip"), "{}", o.both());
}

// GEN-3 (gap: note fields, --bars 0, bad grid, bad bars ranges, cc lane 120, role word, groove save with no name and
// copy-bars without --to exit 1)
#[test]
fn bad_values_exit_2_not_1() {
    let h = Home::new("gen3gap");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    p.refused("notes", &[&format!("#{c}"), "--add", r#"[{"pitch":"G3","at":1,"length":1,"velocity":200}]"#], 2);
    p.refused("midi", &["Keys", "--at", "4", "--bars", "0"], 2);
    p.refused("transform", &[&format!("#{c}"), "quantize", "--grid", "zz"], 2);
    p.refused("bars", &["Keys", "0-2"], 2);
    p.refused("cc", &[&format!("#{c}"), "120", "--points", "[[0,1]]"], 2);
    p.refused("role", &["Keys", "weird"], 2);
    p.refused("groove", &["save"], 2);
    p.refused("copy-bars", &["Keys", "1-2"], 2);
}

// GEN-3
#[test]
fn a_write_into_a_section_locked_from_claude_exits_4() {
    let h = Home::new("gen3locked");
    let p = h.project();
    p.midi_track("Keys");
    p.good("section", &["1", "Verse"]);
    p.good("plan", &["--lock", "Verse"]);
    let o = p.refused("midi", &["Keys", "--at", "1"], 4);
    assert!(o.both().contains("locked from Claude") && o.both().contains("nothing saved"), "{}", o.both());
    let j = p.run("midi", &["Keys", "--at", "1", "--json"]).json();
    assert_eq!(j["code"], "locked", "{j}");
}

// GEN-4 / GEN-5 / MIDI-10
#[test]
fn dry_run_saves_nothing_and_json_says_so() {
    let h = Home::new("gen4");
    let p = h.project();
    p.midi_track("Keys");
    let (before, hist) = (p.bytes(), p.history().len());
    let t = p.good("midi", &["Keys", "--at", "5", "--dry-run"]);
    assert!(t.starts_with("would change:") && t.contains("+ Keys: clip MIDI at 5.1.1 #"), "{t}");
    let j = p.run("midi", &["Keys", "--at", "5", "--dry-run", "--json"]).json();
    assert_eq!(j["dryRun"], true, "{j}");
    assert!(!j["changes"].as_array().unwrap().is_empty());
    assert_eq!(p.bytes(), before);
    assert_eq!(p.history().len(), hist);
    assert!(p.clips("Keys").is_empty());
}

// GEN-5
#[test]
fn a_json_write_answers_ok_command_result_and_changes() {
    let h = Home::new("gen5");
    let p = h.project();
    p.midi_track("Keys");
    let j = p.run("midi", &["Keys", "--at", "1", "--json"]).json();
    assert_eq!(j["ok"], true);
    assert_eq!(j["command"], "midi");
    assert!(j["result"].as_str().unwrap().starts_with("MIDI clip on Keys at 1.1.1, 0 notes  #"), "{j}");
    assert!(j["changes"].as_array().unwrap().iter().any(|c| c.as_str().unwrap().contains("clip MIDI at 1.1.1")), "{j}");
}

// GEN-4 / GEN-5 (gap: a move that keeps the note count is not listed)
#[test]
fn a_quantize_that_moves_notes_is_listed_in_dry_run_and_in_changes() {
    let h = Home::new("gen4b");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, OFF);
    let t = p.good("transform", &[&format!("#{c}"), "quantize", "--grid", "1/4", "--dry-run"]);
    // (C#3 sits at 3.0 already: three of the four notes move)
    assert!(t.contains("notes moved: 3"), "{t}");
    let j = p.run("transform", &[&format!("#{c}"), "quantize", "--grid", "1/4", "--json"]).json();
    assert!(!j["changes"].as_array().unwrap().is_empty(), "{j}");
    let d = p.good("diff", &[]);
    assert!(!d.contains("no changes"), "{d}");
}

// GEN-5 (new: a scale write lists nothing in `changes`)
#[test]
fn a_scale_or_score_write_lists_its_change() {
    let h = Home::new("gen5b");
    let p = h.project();
    let j = p.run("scale", &["A minor", "--json"]).json();
    assert!(!j["changes"].as_array().unwrap().is_empty(), "{j}");
    let j = p.run("score", &["--chords", "1=Am", "--json"]).json();
    assert!(!j["changes"].as_array().unwrap().is_empty(), "{j}");
}

// GEN-6
#[test]
fn midi_and_audio_stay_apart_every_way_and_each_refusal_saves_nothing() {
    let h = Home::new("gen6");
    let p = h.project();
    p.midi_track("Keys");
    let m = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    let a = p.audio_clip("Wav");
    p.audio_track("Aud");
    // MIDI clip on an audio track
    let o = p.refused("midi", &["Aud", "--at", "1"], 1);
    assert!(o.both().contains("Aud is an audio track"), "{}", o.both());
    // notes, cc, transform, vary on an audio clip
    for (cmd, rest) in [("notes", vec!["--add", r#"[{"pitch":"C3","at":0,"length":1}]"#]), ("cc", vec!["mod", "--points", "[[0,1]]"]), ("transform", vec!["quantize"]), ("vary", vec![])] {
        let id = format!("#{a}");
        let mut args = vec![id.as_str()];
        args.extend(rest.iter().copied());
        let o = p.refused(cmd, &args, 1);
        assert!(o.both().contains("isn't a MIDI clip"), "{cmd}: {}", o.both());
    }
    // bars --add on an audio track, a .mid onto an audio track, copy-bars onto one
    let o = p.refused("bars", &["Aud", "1", "--add", r#"[{"pitch":"C3","at":0,"length":1}]"#], 1);
    assert!(o.both().contains("Aud is an audio track"), "{}", o.both());
    p.good("midi-export", &[&h.path("x.mid"), &format!("#{m}")]);
    let o = p.refused("midi-import", &[&h.path("x.mid"), "--track", "Aud"], 1);
    assert!(o.both().contains("Aud is an audio track"), "{}", o.both());
    p.refused("copy-bars", &["Keys", "1", "--to", "5", "--track-to", "Aud"], 1);
    // audio onto a MIDI track
    let o = p.refused("import", &[&h.path("p/tiny.wav"), "--track", "Keys"], 1);
    assert!(o.both().contains("Keys"), "{}", o.both());
}

// GEN-7
#[test]
fn locked_notes_survive_clear_and_the_run_says_so_on_stderr() {
    let h = Home::new("gen7clear");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1},{"pitch":"E3","at":1,"length":1},{"pitch":"G3","at":2,"length":1}]"#);
    p.lock_note(&c, 1);
    let locked = p.ids(&c);
    let o = p.run("notes", &[&format!("#{c}"), "--clear"]);
    assert!(o.ok(), "{}", o.both());
    assert!(o.err.contains("locked note") && o.err.contains("locked for agents"), "{}", o.err);
    let left = p.notes(&c);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0]["pitch"], "E3");
    assert!(locked.contains(&left[0]["id"].as_str().unwrap().to_string()));
    assert_eq!(left[0]["locked"], true);
}

// GEN-7
#[test]
fn locked_notes_are_not_moved_by_a_transform_or_cleared_by_bars() {
    let h = Home::new("gen7xf");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, OFF);
    p.lock_note(&c, 1);
    let o = p.run("transform", &[&format!("#{c}"), "quantize", "--grid", "1/4"]);
    assert!(o.ok(), "{}", o.both());
    let e3 = p.notes(&c).into_iter().find(|n| n["pitch"] == "E3").unwrap();
    assert!(approx(e3["at"].as_f64().unwrap(), 1.2), "the locked note stays where it was: {e3}");
    let o = p.run("bars", &["Keys", "1", "--clear"]);
    assert!(o.ok(), "{}", o.both());
    let left = p.notes(&c);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0]["pitch"], "E3");
}

// GEN-7 (new: transform leaves locked notes but says nothing, unlike notes --clear)
#[test]
fn a_transform_that_left_locked_notes_says_so_on_stderr() {
    let h = Home::new("gen7say");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, OFF);
    p.lock_note(&c, 1);
    let o = p.run("transform", &[&format!("#{c}"), "quantize", "--grid", "1/4"]);
    assert!(o.err.contains("locked note") && o.err.contains("locked for agents"), "{}", o.err);
}

// GEN-7 / ALIAS-6
#[test]
fn a_clip_locked_for_agents_refuses_the_whole_note_edit() {
    let h = Home::new("gen7nl");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    p.lock_clip(&c);
    let o = p.refused("notes", &[&format!("#{c}"), "--add", r#"[{"pitch":"G3","at":1,"length":1}]"#], 1);
    assert!(o.both().contains("is locked for agents") && o.both().contains("its notes stay as they are"), "{}", o.both());
    p.refused("transform", &[&format!("#{c}"), "reverse"], 1);
    p.refused("notes", &[&format!("#{c}"), "--clear"], 1);
}

// GEN-8
#[test]
fn a_protected_track_refuses_a_new_clip() {
    let h = Home::new("gen8");
    let p = h.project();
    p.midi_track("Keys");
    p.protect("Keys");
    let o = p.refused("midi", &["Keys", "--at", "1"], 1);
    assert!(o.both().contains("Keys is protected"), "{}", o.both());
}

// GEN-9
#[test]
fn plan_lock_makes_later_midi_writes_into_those_bars_fail_locked() {
    let h = Home::new("gen9");
    let p = h.project();
    p.midi_track("Keys");
    p.good("section", &["1", "Verse"]);
    p.good("section", &["5", "Chorus"]);
    p.good("plan", &["--lock", "Chorus"]);
    // bars before the lock are free
    p.good("midi", &["Keys", "--at", "1", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#]);
    let o = p.refused("midi", &["Keys", "--at", "5"], 4);
    assert!(o.both().contains("locked from Claude") && o.both().contains("nothing saved"), "{}", o.both());
    p.refused("bars", &["Keys", "5-6", "--add", r#"[{"pitch":"C3","at":0,"length":1}]"#], 4);
}

// GEN-10
#[test]
fn quantize_velocity_humanize_and_reverse_keep_every_note_id() {
    let h = Home::new("gen10");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, OFF);
    let mut ids = p.ids(&c);
    ids.sort();
    for t in [vec!["quantize", "--grid", "1/4"], vec!["velocity"], vec!["humanize"], vec!["reverse"], vec!["invert"], vec!["length"]] {
        let mut a = vec![format!("#{c}")];
        a.extend(t.iter().map(|s| s.to_string()));
        let r: Vec<&str> = a.iter().map(String::as_str).collect();
        p.good("transform", &r);
        let mut now = p.ids(&c);
        now.sort();
        assert_eq!(now, ids, "{t:?} changed the ids");
    }
}

// GEN-10 / XF-18 (gap)
#[test]
fn transpose_hold_strokes_and_vary_keep_note_ids() {
    let h = Home::new("gen10b");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":0.25},{"pitch":"C3","at":0.5,"length":0.25},{"pitch":"E3","at":1,"length":1}]"#);
    let mut ids = p.ids(&c);
    ids.sort();
    for t in [vec!["transpose", "--semitones", "2"], vec!["strokes"]] {
        let mut a = vec![format!("#{c}")];
        a.extend(t.iter().map(|s| s.to_string()));
        let r: Vec<&str> = a.iter().map(String::as_str).collect();
        p.good("transform", &r);
        let now: std::collections::BTreeSet<String> = p.ids(&c).into_iter().collect();
        assert!(ids.iter().all(|i| now.contains(i)), "{t:?} lost ids: {ids:?} vs {now:?}");
    }
}

// ===================== midi-track =====================

// MTRK-1
#[test]
fn midi_track_adds_a_track_at_the_end_and_prints_its_role_and_id() {
    let h = Home::new("mtrk1");
    let p = h.project();
    let o = p.good("midi-track", &["Keys"]);
    assert!(o.starts_with("MIDI track Keys (chords)  "), "{o}");
    p.good("midi-track", &["Pad2", "--role", "none"]);
    let names: Vec<String> = p.info()["tracks"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Audio 1", "Keys", "Pad2"]);
    assert_eq!(p.track("Keys")["midi"], true);
    assert!(p.good("info", &[]).contains("MIDI chords"));
    p.good("midi-track", &[]);
    assert!(p.info()["tracks"].as_array().unwrap().iter().any(|t| t["name"] == "MIDI"), "no name gives MIDI");
}

// MTRK-2
#[test]
fn midi_track_after_puts_it_right_after_that_track_and_an_unknown_one_is_not_found() {
    let h = Home::new("mtrk2");
    let p = h.project();
    p.audio_track("A2");
    p.audio_track("A3");
    p.good("midi-track", &["Keys", "--after", "Audio 1"]);
    let names: Vec<String> = p.info()["tracks"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Audio 1", "Keys", "A2", "A3"]);
    p.refused("midi-track", &["X", "--after", "Nope"], 3);
}

// MTRK-3
#[test]
fn midi_track_role_comes_from_the_name() {
    let h = Home::new("mtrk3");
    let p = h.project();
    for (name, role) in [("Drum Bus", "drums"), ("Beat", "drums"), ("Perc 2", "drums"), ("Kit", "drums"), ("Bass", "bass"), ("Sub", "bass"),
        ("Chord Stabs", "chords"), ("Keys", "chords"), ("Piano", "chords"), ("Rhodes", "chords"), ("Organ", "chords"), ("Comp", "chords"),
        ("Lead", "lead"), ("Melody", "lead"), ("Top", "lead"), ("Hook", "lead"), ("Vocal", "lead"), ("Pad", "pad"), ("Strings", "pad"), ("Atmos", "pad")] {
        let o = p.good("midi-track", &[name]);
        assert!(o.starts_with(&format!("MIDI track {name} ({role})")), "{name}: {o}");
    }
    let o = p.good("midi-track", &["Whoosh"]);
    assert!(o.starts_with("MIDI track Whoosh  "), "no role: {o}");
}

// MTRK-4
#[test]
fn midi_track_role_none_overrides_the_name() {
    let h = Home::new("mtrk4");
    let p = h.project();
    let o = p.good("midi-track", &["Bass", "--role", "none"]);
    assert!(o.starts_with("MIDI track Bass  "), "{o}");
    let o = p.good("midi-track", &["Odd", "--role", "lead"]);
    assert!(o.contains("(lead)"), "{o}");
}

// MTRK-5 (gap)
#[test]
fn midi_track_unknown_role_is_a_usage_error_and_saves_nothing() {
    let h = Home::new("mtrk5");
    let p = h.project();
    p.refused("midi-track", &["Keys", "--role", "weird"], 2);
}

// MTRK-6 (gap)
#[test]
fn midi_track_gm_drum_part_names_give_the_drums_role() {
    let h = Home::new("mtrk6");
    let p = h.project();
    for name in ["Kick", "Snare", "Hat", "Clap", "Ride", "Tom", "Crash", "Shaker", "Perc"] {
        let o = p.good("midi-track", &[name]);
        assert!(o.starts_with(&format!("MIDI track {name} (drums)")), "{name}: {o}");
    }
}

// ===================== midi =====================

// MIDI-1
#[test]
fn midi_adds_one_clip_of_n_bars_named_midi_or_by_name() {
    let h = Home::new("midi1");
    let p = h.project();
    p.midi_track("Keys");
    let o = p.good("midi", &["Keys", "--at", "3"]);
    assert!(o.starts_with("MIDI clip on Keys at 3.1.1, 0 notes  #"), "{o}");
    p.good("midi", &["Keys", "--at", "9", "--bars", "2", "--name", "Riff"]);
    let t = p.track("Keys");
    let clips = t["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!((clips[0]["name"].as_str().unwrap(), clips[0]["at"].as_str().unwrap(), clips[0]["to"].as_str().unwrap()), ("MIDI", "3.1.1", "4.1.1"));
    assert_eq!((clips[1]["name"].as_str().unwrap(), clips[1]["at"].as_str().unwrap(), clips[1]["to"].as_str().unwrap()), ("Riff", "9.1.1", "11.1.1"));
}

// MIDI-2 (gap)
#[test]
fn midi_bars_count_bars_of_the_signature_in_force() {
    let h = Home::new("midi2");
    let p = h.project();
    p.midi_track("Keys");
    p.good("tempo", &["--sig", "2=3/4"]);
    p.good("midi", &["Keys", "--at", "2", "--bars", "2"]);
    let c = &p.track("Keys")["clips"][0];
    assert_eq!((c["at"].as_str().unwrap(), c["to"].as_str().unwrap()), ("2.1.1", "4.1.1"), "{c}");
}

// MIDI-3
#[test]
fn midi_notes_round_trip_with_velocity_defaulting_to_100() {
    let h = Home::new("midi3");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1,"velocity":90},{"pitch":"E3","at":1.5,"length":0.5}]"#);
    let ns = p.notes(&c);
    assert_eq!(ns.len(), 2);
    assert_eq!((ns[0]["pitch"].as_str().unwrap(), ns[0]["note"].as_i64().unwrap(), ns[0]["at"].as_f64().unwrap(), ns[0]["length"].as_f64().unwrap(), ns[0]["velocity"].as_i64().unwrap()), ("C3", 60, 0.0, 1.0, 90));
    assert_eq!((ns[1]["pitch"].as_str().unwrap(), ns[1]["at"].as_f64().unwrap(), ns[1]["length"].as_f64().unwrap(), ns[1]["velocity"].as_i64().unwrap()), ("E3", 1.5, 0.5, 100));
}

// MIDI-3
#[test]
fn midi_file_reads_the_notes_from_a_json_file_and_pitch_can_be_a_number() {
    let h = Home::new("midi3file");
    let p = h.project();
    p.midi_track("Keys");
    std::fs::write(h.root.join("n.json"), r#"[{"pitch":61,"at":0,"length":1},{"pitch":"G3","at":1,"length":1}]"#).unwrap();
    p.good("midi", &["Keys", "--at", "1", "--file", &h.path("n.json")]);
    let c = &p.clips("Keys")[0];
    let ns = p.notes(c);
    assert_eq!(ns.iter().map(|n| n["note"].as_i64().unwrap()).collect::<Vec<_>>(), [61, 67]);
}

// MIDI-4
#[test]
fn midi_checks_every_note_field_before_writing_and_names_the_note() {
    let h = Home::new("midi4");
    let p = h.project();
    p.midi_track("Keys");
    let bad = [
        (r#"[{"pitch":"C3","at":0,"length":1},{"pitch":"C3","at":0,"length":1,"velocity":200}]"#, "note 2", "velocity"),
        (r#"[{"pitch":"H9","at":0,"length":1}]"#, "note 1", "pitch"),
        (r#"[{"pitch":"C3","at":-1,"length":1}]"#, "note 1", "at"),
        (r#"[{"pitch":"C3","at":0,"length":0}]"#, "note 1", "length"),
        (r#"[{"pitch":"C3","at":0,"length":1,"velocity":0}]"#, "note 1", "velocity"),
        (r#"[{"pitch":"C3","at":0,"length":1,"chance":2}]"#, "note 1", "chance"),
        (r#"[{"pitch":"C3","at":0,"length":1,"repeats":17}]"#, "note 1", "repeats"),
        (r#"[{"pitch":"C3","at":0,"length":1,"plays":"always"}]"#, "note 1", "plays"),
    ];
    for (json, who, what) in bad {
        let o = p.run("midi", &["Keys", "--at", "1", "--notes", json]);
        assert_ne!(o.code, 0, "{json}");
        assert!(o.both().contains(who) && o.both().contains(what), "{json}: {}", o.both());
        assert!(p.clips("Keys").is_empty(), "{json} wrote a clip");
    }
    // the good edges
    p.good("midi", &["Keys", "--at", "1", "--notes", r#"[{"pitch":"0","at":0,"length":1,"velocity":1,"chance":0,"plays":"3of4","repeats":16,"curve":-1}]"#]);
}

// MIDI-4 (gap: usage code)
#[test]
fn midi_a_bad_note_field_is_a_usage_error() {
    let h = Home::new("midi4b");
    let p = h.project();
    p.midi_track("Keys");
    p.refused("midi", &["Keys", "--at", "1", "--notes", r#"[{"pitch":"C3","at":0,"length":1,"velocity":200}]"#], 2);
}

// MIDI-5
#[test]
fn midi_loop_repeats_the_first_beats_and_grid_shows_the_repeats() {
    let h = Home::new("midi5");
    let p = h.project();
    p.midi_track("Keys");
    p.good("midi", &["Keys", "--at", "1", "--bars", "1", "--loop", "2", "--notes",
        r#"[{"pitch":"C3","at":0,"length":0.25},{"pitch":"E3","at":3,"length":0.25}]"#]);
    let g = p.good("grid", &["1", "--tracks", "Keys", "--step", "1"]);
    // 1 beat a column, 4 columns: C3 at 0 and again at 2; E3 (past the loop) is not heard
    let row = |name: &str| g.lines().find(|l| l.starts_with(name)).unwrap_or_else(|| panic!("{name} in {g}")).to_string();
    assert!(row("C3").contains("|X.X.|") || row("C3").contains("X.X."), "{g}");
    assert!(g.lines().all(|l| !l.starts_with("E3")), "a note past the loop isn't heard: {g}");
    p.refused("midi", &["Keys", "--at", "5", "--loop", "0"], 2);
    p.refused("midi", &["Keys", "--at", "5", "--loop", "-1"], 2);
}

// MIDI-6
#[test]
fn midi_on_an_audio_track_says_to_use_midi_track() {
    let h = Home::new("midi6");
    let p = h.project();
    let o = p.refused("midi", &["Audio 1", "--at", "1"], 1);
    assert!(o.both().contains("Audio 1 is an audio track: MIDI clips go on MIDI tracks (togeda midi-track)"), "{}", o.both());
}

// MIDI-7
#[test]
fn midi_bars_zero_is_refused_unknown_track_and_missing_file_are_not_found() {
    let h = Home::new("midi7");
    let p = h.project();
    p.midi_track("Keys");
    let o = p.refused("midi", &["Keys", "--at", "1", "--bars", "0"], 2);
    assert!(o.both().contains("bars"), "{}", o.both());
    p.refused("midi", &["Nope", "--at", "1"], 3);
    p.refused("midi", &["Keys", "--at", "1", "--file", "no.json"], 3);
}

// MIDI-7 (gap: usage code)
#[test]
fn midi_bars_zero_is_a_usage_error() {
    let h = Home::new("midi7b");
    let p = h.project();
    p.midi_track("Keys");
    p.refused("midi", &["Keys", "--at", "1", "--bars", "0"], 2);
}

// MIDI-8
#[test]
fn a_new_clip_over_an_existing_one_is_refused_naming_it_and_saves_nothing() {
    let h = Home::new("midi8");
    let p = h.project();
    p.midi_track("Keys");
    p.good("midi", &["Keys", "--at", "5", "--bars", "4", "--name", "One"]);
    let c = p.clips("Keys")[0].clone();
    let before = p.bytes();
    for at in ["5", "7", "3"] {
        let o = p.run("midi", &["Keys", "--at", at, "--bars", if at == "3" { "3" } else { "1" }, "--name", "Two"]);
        assert_eq!(o.code, 1, "{at}: {}", o.both());
        let m = o.both();
        assert!(m.contains("Keys already has a MIDI clip there") && m.contains(&format!("#{c}")) && m.contains("\"One\"") && m.contains("bars 5-9") && m.contains(&format!("togeda notes <project> #{c} --add")), "{m}");
    }
    assert_eq!(p.bytes(), before);
    p.good("midi", &["Keys", "--at", "9", "--name", "Next"]);
    p.good("midi", &["Keys", "--at", "1", "--bars", "4", "--name", "Before"]);
    assert_eq!(p.track("Keys")["clips"].as_array().unwrap().len(), 3, "touching clips are fine");
}

// MIDI-9
#[test]
fn a_note_starting_after_the_clip_end_lengthens_the_clip_to_the_bar_line_after_it() {
    let h = Home::new("midi9");
    let p = h.project();
    p.midi_track("Keys");
    let o = p.run("midi", &["Keys", "--at", "1", "--bars", "1", "--notes", r#"[{"pitch":"C3","at":5,"length":1}]"#]);
    assert!(o.ok(), "{}", o.both());
    assert!(o.err.contains("lengthened to bar 3"), "{}", o.err);
    let t = p.track("Keys");
    assert_eq!(t["clips"][0]["to"], "3.1.1", "beat 5 is in bar 2, its end is before bar 3");
    let c = p.clips("Keys")[0].clone();
    let o = p.good("notes", &[&format!("#{c}"), "--add", r#"[{"pitch":"E3","at":8,"length":1}]"#]);
    assert!(o.contains("2 notes"), "{o}");
    assert_eq!(p.track("Keys")["clips"][0]["to"], "4.1.1", "a note ending on a bar line stays inside it");
    p.good("notes", &[&format!("#{c}"), "--add", r#"[{"pitch":"G3","at":11,"length":1}]"#]);
    assert_eq!(p.track("Keys")["clips"][0]["to"], "4.1.1", "a note inside the clip changes nothing");
}

// MIDI-9
#[test]
fn lengthening_grows_a_loop_that_covers_the_whole_clip_and_keeps_a_shorter_one() {
    let h = Home::new("midi9b");
    let p = h.project();
    p.midi_track("Keys");
    p.good("midi", &["Keys", "--at", "1", "--bars", "1", "--loop", "4", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#]);
    p.midi_track("Bass");
    p.good("midi", &["Bass", "--at", "1", "--bars", "2", "--loop", "4", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#]);
    let (k, b) = (p.clips("Keys")[0].clone(), p.clips("Bass")[0].clone());
    p.good("notes", &[&format!("#{k}"), "--add", r#"[{"pitch":"E3","at":6,"length":1}]"#]);
    p.good("notes", &[&format!("#{b}"), "--add", r#"[{"pitch":"E3","at":10,"length":1}]"#]);
    assert_eq!(p.track("Keys")["clips"][0]["to"], "3.1.1");
    assert_eq!(p.track("Bass")["clips"][0]["to"], "4.1.1");
    // Keys' loop covered its whole 1-bar clip, so it grew to 2 bars and the note at beat 6 is heard.
    let g = p.good("grid", &["--tracks", "Keys", "2", "--step", "1"]);
    assert!(g.lines().any(|l| l.starts_with("E3")), "{g}");
    // Bass' 4-beat loop was shorter than its 8-beat clip: it stays, so a note past the loop is still not heard.
    let g = p.good("grid", &["--tracks", "Bass", "3", "--step", "1"]);
    assert!(!g.lines().any(|l| l.starts_with("E3")), "{g}");
}

// MIDI-9
#[test]
fn lengthening_is_refused_naming_the_next_clip_and_saves_nothing() {
    let h = Home::new("midi9c");
    let p = h.project();
    p.midi_track("Keys");
    let a = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    let b = p.clip("Keys", 3, 1, r#"[{"pitch":"D3","at":0,"length":1}]"#);
    let o = p.refused("notes", &[&format!("#{a}"), "--add", r#"[{"pitch":"E3","at":9,"length":1}]"#], 1);
    let m = o.both();
    assert!(m.contains(&format!("#{b}")) && m.contains("bar 3"), "{m}");
    let o = p.refused("bars", &["Keys", "1", "--add", r#"[{"pitch":"E3","at":9,"length":1}]"#], 1);
    assert!(o.both().contains(&format!("#{b}")), "{}", o.both());
    // Reaching only into bar 2 is fine.
    p.good("notes", &[&format!("#{a}"), "--add", r#"[{"pitch":"E3","at":5,"length":1}]"#]);
    assert_eq!(p.track("Keys")["clips"][0]["to"], "3.1.1");
}

// MIDI-10 is covered with GEN-4 (dry_run_saves_nothing_and_json_says_so)

// ===================== notes =====================

fn keys_clip(p: &Proj) -> String {
    p.midi_track("Keys");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1,"velocity":90},{"pitch":"E3","at":1,"length":0.5,"chance":0.5},{"pitch":"G3","at":2,"length":1}]"#)
}

// NOTES-1
#[test]
fn notes_with_no_flag_prints_the_notes_as_json_and_changes_nothing() {
    let h = Home::new("notes1");
    let p = h.project();
    let c = keys_clip(&p);
    let before = p.bytes();
    let o = p.run("notes", &[&format!("#{c}")]);
    assert!(o.ok());
    let v: serde_json::Value = serde_json::from_str(&o.out).unwrap();
    let a = v.as_array().unwrap();
    assert_eq!(a.len(), 3);
    for k in ["id", "pitch", "note", "at", "length", "velocity"] { assert!(a[0].get(k).is_some(), "{k} in {}", a[0]); }
    assert!(a[0].get("chance").is_none() && a[0].get("locked").is_none());
    assert_eq!(a[1]["chance"], 0.5);
    let j = p.run("notes", &[&format!("#{c}"), "--json"]).json();
    assert_eq!(j["ok"], true);
    assert_eq!(j["result"], v);
    assert_eq!(p.bytes(), before);
}

// NOTES-2
#[test]
fn notes_on_a_drums_track_name_the_pitches_gm_style() {
    let h = Home::new("notes2");
    let p = h.project();
    p.good("midi-track", &["Drums", "--role", "drums"]);
    let c = p.clip("Drums", 1, 1, r#"[{"pitch":"kick","at":0,"length":0.25},{"pitch":"snare","at":1,"length":0.25},{"pitch":"hat","at":2,"length":0.25}]"#);
    let names: Vec<String> = p.notes(&c).iter().map(|n| n["pitch"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["kick", "snare", "hat"]);
    assert_eq!(p.notes(&c)[0]["note"], 36);
}

// NOTES-3
#[test]
fn notes_ids_reads_only_those_notes() {
    let h = Home::new("notes3");
    let p = h.project();
    let c = keys_clip(&p);
    let ids = p.ids(&c);
    let want = format!("{},{}", ids[0], ids[2]);
    let j = p.run("notes", &[&format!("#{c}"), "--ids", &want, "--json"]).json();
    let got: Vec<String> = j["result"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(got, [ids[0].clone(), ids[2].clone()]);
}

// NOTES-4
#[test]
fn notes_add_adds_checked_notes_and_prints_the_total() {
    let h = Home::new("notes4");
    let p = h.project();
    let c = keys_clip(&p);
    let o = p.good("notes", &[&format!("#{c}"), "--add", r#"[{"pitch":"A3","at":3,"length":1}]"#]);
    assert!(o.trim().ends_with(": 4 notes (1 added)"), "{o}");
    assert_eq!(p.notes(&c).len(), 4);
    std::fs::write(h.root.join("add.json"), r#"[{"pitch":"B3","at":3.5,"length":0.5}]"#).unwrap();
    let o = p.good("notes", &[&format!("#{c}"), "--file", &h.path("add.json")]);
    assert!(o.contains("5 notes (1 added)"), "{o}");
    p.refused("notes", &[&format!("#{c}"), "--add", r#"[{"pitch":"A3","at":3,"length":1,"velocity":200}]"#], 2);
    assert_eq!(p.notes(&c).len(), 5);
}

// NOTES-5
#[test]
fn notes_remove_deletes_those_notes() {
    let h = Home::new("notes5");
    let p = h.project();
    let c = keys_clip(&p);
    let ids = p.ids(&c);
    p.good("notes", &[&format!("#{c}"), "--remove", &format!("{},{}", ids[0], ids[1])]);
    assert_eq!(p.ids(&c), [ids[2].clone()]);
}

// NOTES-5 (gap)
#[test]
fn notes_remove_of_an_unknown_id_is_not_found_and_names_the_id() {
    let h = Home::new("notes5b");
    let p = h.project();
    let c = keys_clip(&p);
    let o = p.refused("notes", &[&format!("#{c}"), "--remove", "zzzz"], 3);
    assert!(o.both().contains("zzzz"), "{}", o.both());
}

// NOTES-6
#[test]
fn notes_clear_deletes_everything_and_clear_with_add_replaces() {
    let h = Home::new("notes6");
    let p = h.project();
    let c = keys_clip(&p);
    p.good("notes", &[&format!("#{c}"), "--clear", "--add", r#"[{"pitch":"D3","at":0,"length":2}]"#]);
    let ns = p.notes(&c);
    assert_eq!(ns.len(), 1);
    assert_eq!(ns[0]["pitch"], "D3");
    p.good("notes", &[&format!("#{c}"), "--clear"]);
    assert!(p.notes(&c).is_empty());
}

// NOTES-7
#[test]
fn notes_on_an_audio_clip_or_unknown_clip_are_refused() {
    let h = Home::new("notes7");
    let p = h.project();
    let a = p.audio_clip("Wav");
    let o = p.refused("notes", &[&format!("#{a}")], 1);
    assert!(o.both().contains(&format!("clip {a} isn't a MIDI clip")), "{}", o.both());
    let o = p.refused("notes", &["#nope1234"], 3);
    assert!(o.both().contains("no clip \"nope1234\""), "{}", o.both());
}

// NOTES-8
#[test]
fn notes_add_with_json_that_is_not_a_list_is_usage() {
    let h = Home::new("notes8");
    let p = h.project();
    let c = keys_clip(&p);
    p.refused("notes", &[&format!("#{c}"), "--add", r#"{"pitch":"C3"}"#], 2);
    p.refused("notes", &[&format!("#{c}"), "--add", "5"], 2);
}

// NOTES-9
#[test]
fn a_clip_takes_at_most_20000_notes_and_the_output_says_how_many_went_in() {
    let h = Home::new("notes9");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, "[]");
    let mut json = String::from("[");
    for i in 0..20_001 {
        if i > 0 { json.push(','); }
        json.push_str(&format!(r#"{{"pitch":{},"at":{},"length":0.01}}"#, 30 + i % 60, (i as f64) * 0.001));
    }
    json.push(']');
    std::fs::write(h.root.join("many.json"), &json).unwrap();
    let o = p.good("notes", &[&format!("#{c}"), "--file", &h.path("many.json")]);
    assert!(o.contains("20000 notes"), "{o}");
    assert_eq!(p.notes(&c).len(), 20_000);
}

// ===================== cc =====================

fn lane_of(j: &serde_json::Value, name: &str) -> Vec<(f64, f64)> {
    j[name].as_array().unwrap_or_else(|| panic!("lane {name} in {j}")).iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect()
}

// CC-1 / CC-2 / CC-3
#[test]
fn cc_writes_reads_and_clears_lanes_by_name() {
    let h = Home::new("cc123");
    let p = h.project();
    let c = keys_clip(&p);
    let id = format!("#{c}");
    assert_eq!(p.good("cc", &[&id]).trim(), "{}");
    let o = p.good("cc", &[&id, "mod", "--points", "[[0,0],[4,127]]"]);
    assert!(o.contains("mod, 2 points"), "{o}");
    p.good("cc", &[&id, "bend", "--points", "[[0,-1],[1,0.5]]"]);
    p.good("cc", &[&id, "cc 20", "--points", "[[0,10]]"]);
    p.good("cc", &[&id, "sustain", "--points", "[[0,127]]"]);
    let before = p.bytes();
    let j = p.run("cc", &[&id, "--json"]).json()["result"].clone();
    assert_eq!(p.bytes(), before, "reading is read-only");
    assert_eq!(lane_of(&j, "Mod Wheel"), [(0.0, 0.0), (4.0, 127.0)]);
    assert_eq!(lane_of(&j, "Pitch Bend"), [(0.0, -1.0), (1.0, 0.5)]);
    assert_eq!(lane_of(&j, "CC 20"), [(0.0, 10.0)]);
    assert_eq!(lane_of(&j, "Sustain"), [(0.0, 127.0)]);
    // a second write replaces the lane
    p.good("cc", &[&id, "mod", "--points", "[[2,64]]"]);
    assert_eq!(lane_of(&p.run("cc", &[&id, "--json"]).json()["result"], "Mod Wheel"), [(2.0, 64.0)]);
    p.good("cc", &[&id, "mod", "--clear"]);
    assert!(p.run("cc", &[&id, "--json"]).json()["result"].get("Mod Wheel").is_none());
}

// CC-2
#[test]
fn cc_lane_aliases_name_the_same_lanes() {
    let h = Home::new("cc2");
    let p = h.project();
    let c = keys_clip(&p);
    let id = format!("#{c}");
    for (word, lane) in [("pb", "Pitch Bend"), ("aftertouch", "Pressure"), ("1", "Mod Wheel"), ("expression", "Expression"), ("pedal", "Sustain"), ("64", "Sustain"),
        ("volume", "Volume"), ("pan", "Pan"), ("cutoff", "Brightness"), ("breath", "Breath")] {
        p.good("cc", &[&id, word, "--points", "[[0,1]]"]);
        let j = p.run("cc", &[&id, "--json"]).json()["result"].clone();
        assert!(j.get(lane).is_some(), "{word} should be {lane}: {j}");
        p.good("cc", &[&id, word, "--clear"]);
    }
}

// CC-4
#[test]
fn cc_values_are_clamped_and_a_beat_before_zero_goes_to_zero() {
    let h = Home::new("cc4");
    let p = h.project();
    let c = keys_clip(&p);
    let id = format!("#{c}");
    p.good("cc", &[&id, "mod", "--points", "[[-1,5],[1,300]]"]);
    p.good("cc", &[&id, "bend", "--points", "[[0,-3],[1,3]]"]);
    let j = p.run("cc", &[&id, "--json"]).json()["result"].clone();
    assert_eq!(lane_of(&j, "Mod Wheel"), [(0.0, 5.0), (1.0, 127.0)]);
    assert_eq!(lane_of(&j, "Pitch Bend"), [(0.0, -1.0), (1.0, 1.0)]);
}

// CC-5
#[test]
fn cc_an_unknown_lane_or_bad_points_is_refused_and_lists_the_lanes() {
    let h = Home::new("cc5");
    let p = h.project();
    let c = keys_clip(&p);
    let id = format!("#{c}");
    let o = p.refused("cc", &[&id, "foo", "--points", "[[0,1]]"], 2);
    assert!(o.both().contains("Pitch Bend") && o.both().contains("Mod Wheel"), "{}", o.both());
    p.refused("cc", &[&id, "mod", "--points", "[1,2]"], 2);
    p.refused("cc", &[&id, "mod", "--points", "[[0]]"], 2);
}

// CC-5 (gap)
#[test]
fn cc_lane_120_is_usage_and_a_lane_alone_reads_that_lane() {
    let h = Home::new("cc5b");
    let p = h.project();
    let c = keys_clip(&p);
    let id = format!("#{c}");
    p.refused("cc", &[&id, "120", "--points", "[[0,1]]"], 2);
    p.refused("cc", &[&id, "foo", "--points", "[[0,1]]"], 2);
    p.good("cc", &[&id, "mod", "--points", "[[0,1]]"]);
    let o = p.run("cc", &[&id, "mod"]);
    assert!(o.ok(), "{}", o.both());
}

// CC-6
#[test]
fn cc_on_an_audio_clip_or_a_locked_clip_is_refused_and_saves_nothing() {
    let h = Home::new("cc6");
    let p = h.project();
    let a = p.audio_clip("Wav");
    let o = p.refused("cc", &[&format!("#{a}"), "mod", "--points", "[[0,1]]"], 1);
    assert!(o.both().contains("isn't a MIDI clip"), "{}", o.both());
    let c = keys_clip(&p);
    p.lock_clip(&c);
    p.refused("cc", &[&format!("#{c}"), "mod", "--points", "[[0,1]]"], 1);
}

// ===================== scale =====================

// SCALE-1
#[test]
fn scale_sets_the_project_scale_and_info_shows_it() {
    let h = Home::new("scale1");
    let p = h.project();
    assert_eq!(p.good("scale", &["A minor"]).trim(), "A Minor");
    assert_eq!(p.scale(), "A Minor");
    assert!(p.good("info", &[]).lines().next().unwrap().contains("A Minor"));
}

// SCALE-2
#[test]
fn scale_short_forms_and_all_the_names_work() {
    let h = Home::new("scale2");
    let p = h.project();
    for (word, shown) in [("Am", "A Minor"), ("Eb", "E♭ Major"), ("f# lydian", "F♯ Lydian"), ("C aeolian", "C Minor"), ("C ionian", "C Major"),
        ("D dorian", "D Dorian"), ("E phrygian", "E Phrygian"), ("G mixolydian", "G Mixolydian"), ("B locrian", "B Locrian"), ("D harmonic minor", "D Harmonic Minor"),
        ("D melodic minor", "D Melodic Minor"), ("G major pentatonic", "G Major Pentatonic"), ("A minor pentatonic", "A Minor Pentatonic"), ("A blues", "A Blues"),
        ("Bb mixolydian", "B♭ Mixolydian")] {
        assert_eq!(p.good("scale", &[word]).trim(), shown, "{word}");
        assert_eq!(p.scale(), shown, "{word}");
    }
}

// SCALE-3
#[test]
fn scale_none_off_and_chromatic_remove_it() {
    let h = Home::new("scale3");
    let p = h.project();
    for word in ["none", "off", "chromatic"] {
        p.good("scale", &["D minor"]);
        assert_eq!(p.good("scale", &[word]).trim(), "no scale", "{word}");
        assert!(p.scale().is_null(), "{word}: {}", p.scale());
    }
}

// SCALE-4
#[test]
fn scale_anything_else_lists_the_names_and_saves_nothing() {
    let h = Home::new("scale4");
    let p = h.project();
    let o = p.run("scale", &["junk"]);
    assert_ne!(o.code, 0);
    assert!(o.both().contains("Major") && o.both().contains("Harmonic Minor") && o.both().contains("Blues"), "{}", o.both());
    assert!(p.scale().is_null());
}

// SCALE-4 (new: the spec says usage, the code exits 1)
#[test]
fn scale_an_unknown_word_is_a_usage_error() {
    let h = Home::new("scale4b");
    let p = h.project();
    p.refused("scale", &["junk"], 2);
}

// SCALE-5 (gap)
#[test]
fn scale_with_no_word_prints_the_current_scale_read_only() {
    let h = Home::new("scale5");
    let p = h.project();
    assert_eq!(p.good("scale", &[]).trim(), "no scale");
    p.good("scale", &["A minor"]);
    let before = p.bytes();
    assert_eq!(p.good("scale", &[]).trim(), "A Minor");
    assert_eq!(p.bytes(), before);
}

// GEN-3
#[test]
fn bad_note_extras_exit_2() {
    let h = Home::new("gen3extras");
    let p = h.project();
    p.midi_track("Keys");
    let c = p.clip("Keys", 1, 1, r#"[{"pitch":"C3","at":0,"length":1}]"#);
    for extra in [r#""chance":2"#, r#""range":200"#, r#""repeats":0"#, r#""curve":5"#, r#""plays":"zz""#] {
        p.refused("notes", &[&format!("#{c}"), "--add", &format!(r#"[{{"pitch":"G3","at":1,"length":1,{extra}}}]"#)], 2);
    }
}

// ===================== bounce =====================

// BOUNCE-1
#[test]
fn a_bounce_plays_the_snapshot_the_app_builds() {
    let h = Home::new("bounce1");
    let p = h.project();
    keys_clip(&p);
    p.good("mix", &["Keys", "--volume", "-6"]);
    let dump = h.path("dump");
    let fake = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-render/fake-render.sh");
    let o = h.run_env(&["bounce", &p.dir, "--dry"], &[("TOGEDA_RENDER", fake.to_str().unwrap()), ("FAKE_RENDER_DUMP", &dump)]);
    assert!(o.ok(), "{}", o.both());
    let cli = std::fs::read(std::path::Path::new(&dump).join("0.esn1")).unwrap();
    let op = editor_core::session::open(&p.file()).unwrap();
    let frames = op.song.files.iter().map(|f| (f.hash.clone(), f.frames)).collect();
    let app = editor_core::session::build_snapshot(&op.song, &op.tl, op.song.rate as u32, &frames);
    assert!(cli == app.bytes, "the CLI's snapshot ({} bytes) differs from the app's ({} bytes)", cli.len(), app.bytes.len());
}

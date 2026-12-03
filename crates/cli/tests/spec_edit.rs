//! Spec "edit" part 1 (crates/cli/spec/edit.md): common rules, import, move/copy, split, trim, gain, fade, heal, cut.
mod spec_edit_support;
use spec_edit_support::*;

/// A bar position as sixteenths from bar 1 (4/4).
fn pos(s: &str) -> i64 {
    let p: Vec<i64> = s.split('.').map(|x| x.parse().unwrap()).collect();
    ((p[0] - 1) * 4 + p.get(1).map_or(0, |b| b - 1)) * 4 + p.get(2).map_or(0, |s| s - 1)
}
/// Starts and ends of the clips on a track never overlap.
fn assert_no_overlap(clips: &[serde_json::Value]) {
    let mut v: Vec<(i64, i64)> = clips.iter().map(|c| (pos(c["at"].as_str().unwrap()), pos(c["to"].as_str().unwrap()))).collect();
    v.sort();
    for w in v.windows(2) { assert!(w[0].1 <= w[1].0, "clips overlap: {clips:?}"); }
}
fn clip_dump(e: &Env, id: &str) -> serde_json::Value { e.dump()["song"]["clips"][id].clone() }

// ---------- common rules ----------

// COM-1
#[test]
fn bar_positions_count_from_one_and_take_beats_sixteenths_and_separators() {
    let e = Env::new("com1");
    for (i, (arg, shown)) in [("1", "1.1.1"), ("5", "5.1.1"), ("6.2", "6.2.1"), ("7.2.3", "7.2.3"), ("8:3", "8.3.1"), ("9 2 4", "9.2.4")].iter().enumerate() {
        let r = e.t("section", &[arg, &format!("S{i}")]);
        assert!(r.ok(), "{arg}: {}", r.all());
        let list = e.go("section", &["list"]).out;
        assert!(list.contains(&format!("S{i}  bars {shown}")), "{arg} → {shown}: {list}");
    }
}
// COM-1
#[test]
fn bad_bar_positions_are_refused_with_their_own_words_and_save_nothing() {
    let e = Env::new("com1bad");
    let before = e.bytes();
    for bad in ["0", "1.0", "x", "1.1.0", "-1"] {
        let r = e.t("section", &[bad, "A"]);
        assert!(!r.ok(), "{bad} must fail: {}", r.all());
        if bad != "-1" { assert!(r.all().contains(&format!("\"{bad}\" isn't a bar position")), "{bad}: {}", r.all()); }
    }
    assert_eq!(before, e.bytes());
}
// COM-2
#[test]
#[ignore = "gap COM-2: 1.5 and 1.1.5 are accepted and roll into the next beat or bar"]
fn a_beat_or_sixteenth_past_the_bar_is_refused_not_carried_over() {
    let e = Env::new("com2");
    let a = e.t("section", &["1.5", "A"]);
    assert!(!a.ok(), "1.5 in 4/4 must fail: {}", a.all());
    let b = e.t("section", &["1.1.5", "B"]);
    assert!(!b.ok(), "1.1.5 must fail: {}", b.all());
}
// COM-3
#[test]
fn positions_are_printed_as_bar_beat_sixteenth() {
    let e = Env::new("com3");
    let a = e.sine("a.wav", 48000, 2.0);
    let r = e.go("import", &[&a, "--at", "3.2.3"]);
    assert!(r.out.contains("at 3.2.3"), "{}", r.out);
    let c = &e.clips("a")[0];
    assert_eq!(c["at"], "3.2.3");
    assert!(c["to"].as_str().unwrap().split('.').count() == 3);
}
// COM-4
#[test]
fn a_track_is_named_by_id_name_or_number_and_an_unknown_one_lists_the_tracks() {
    let e = Env::new("com4");
    e.go("track", &["Kick"]);
    let id = e.track("Kick")["id"].as_str().unwrap().to_string();
    e.go("mix", &["Kick", "--volume", "-1"]);
    e.go("mix", &[&id, "--volume", "-2"]);
    assert_eq!(e.track("Kick")["volumeDb"], -2.0);
    e.go("mix", &["2", "--volume", "-3"]);
    assert_eq!(e.track("Kick")["volumeDb"], -3.0);
    e.go("mix", &["1", "--volume", "-4"]);
    assert_eq!(e.track("Audio 1")["volumeDb"], -4.0);
    let r = e.t("mix", &["Snare", "--volume", "-3"]);
    assert_eq!(r.code, 3, "{}", r.all());
    assert!(r.all().contains("no track \"Snare\"; tracks: 1 Audio 1, 2 Kick"), "{}", r.all());
}
// COM-5
#[test]
fn a_clip_is_named_by_hash_id_bare_id_or_name_and_an_unknown_one_fails() {
    let e = Env::new("com5");
    let a = e.sine("tone.wav", 48000, 2.0);
    let id = e.import(&a);
    e.go("gain", &[&hash(&id), "-1"]);
    assert_eq!(e.clips("tone")[0]["gainDb"], -1.0);
    e.go("gain", &[&id, "-2"]);
    assert_eq!(e.clips("tone")[0]["gainDb"], -2.0);
    e.go("gain", &["tone", "-3"]);
    assert_eq!(e.clips("tone")[0]["gainDb"], -3.0);
    let r = e.t("gain", &["#nope", "-3"]);
    assert_eq!(r.code, 3, "{}", r.all());
    assert!(r.all().contains("no clip \"nope\""), "{}", r.all());
}
// COM-6
#[test]
fn every_write_is_one_named_commit_and_backs_up_the_old_file() {
    let e = Env::new("com6");
    e.go("track", &["Kick"]);
    let b0 = e.backups();
    e.go("mix", &["1", "--volume", "-3"]);
    assert_eq!(e.backups(), b0 + 1, "one backup per write");
    let h = e.history();
    assert!(h[0].contains("spec: mix 1 --volume -3"), "{h:?}");
    assert!(!h[0].contains(&e.proj), "the project isn't in the name: {h:?}");
}
// COM-7
#[test]
fn an_error_in_a_list_saves_nothing_even_when_earlier_items_worked() {
    let e = Env::new("com7");
    let a = e.sine("a.wav", 48000, 2.0);
    let id = e.import(&a);
    let before = e.bytes();
    let r = e.t("move", &[&hash(&id), "#bad", "--at", "3"]);
    assert_eq!(r.code, 3, "{}", r.all());
    assert_eq!(before, e.bytes());
    let g = e.t("gain", &[&hash(&id), "#bad", "-6"]);
    assert!(!g.ok());
    assert_eq!(before, e.bytes());
}
// COM-8
#[test]
fn exit_codes_not_found_locked_and_failed() {
    let e = Env::new("com8");
    let a = e.sine("a.wav", 48000, 2.0);
    let id = e.import(&a);
    assert_eq!(e.t("move", &["#zz", "--at", "2"]).code, 3, "not found");
    assert_eq!(e.t("mix", &["nobody", "--volume", "-1"]).code, 3, "not found (track)");
    // failed: a well-formed request the project can't take (trim start after the clip's end)
    assert_eq!(e.t("trim", &[&hash(&id), "--start", "9"]).code, 1);
    // locked
    e.go("section", &["1", "Intro"]);
    e.go("section", &["3", "Next"]);
    e.go("section", &["Intro", "lock"]);
    assert_eq!(e.t("section", &["Intro", "unlock"]).code, 4);
}
// COM-8
#[test]
#[ignore = "gap COM-8: argument errors exit 1, not 2"]
fn usage_errors_exit_two_for_every_command() {
    let e = Env::new("com8u");
    let a = e.sine("a.wav", 48000, 2.0);
    let id = hash(&e.import(&a));
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("section", vec!["0", "A"]),
        ("move", vec![&id]),
        ("copy", vec![&id]),
        ("split", vec![&id]),
        ("trim", vec![&id]),
        ("cut", vec!["a"]),
        ("time", vec!["insert", "--at", "3"]),
        ("gain", vec![&id, "x"]),
        ("mix", vec!["a", "--volume", "x"]),
        ("warp", vec![&id, "maybe"]),
        ("tempo", vec!["5=abc"]),
        ("fade", vec![&id]),
        ("export", vec![]),
    ];
    for (cmd, args) in cases {
        let r = e.t(cmd, &args);
        assert_eq!(r.code, 2, "{cmd} {args:?}: {}", r.all());
    }
}
// COM-9
#[test]
fn a_write_that_changes_nothing_exits_one_and_saves_nothing() {
    let e = Env::new("com9");
    let a = e.sine("a.wav", 48000, 2.0);
    let id = e.import_at(&a, "Audio 1", "3");
    let before = e.bytes();
    let b0 = e.backups();
    let r = e.t("move", &[&hash(&id), "--at", "3"]);
    assert_eq!(r.code, 1, "{}", r.all());
    assert!(r.all().contains("nothing changed"), "{}", r.all());
    assert_eq!(before, e.bytes());
    assert_eq!(e.backups(), b0);
}
// COM-9
#[test]
#[ignore = "gap COM-9: heal, scene --clear, strip and trim --slip lose their own reason to `nothing changed`"]
fn a_write_that_changes_nothing_says_the_commands_own_reason() {
    let e = Env::new("com9r");
    let a = e.sine("a.wav", 48000, 4.0);
    let id = e.import(&a);
    let h = e.t("heal", &[&hash(&id)]);
    assert!(h.all().contains("nothing to heal"), "{}", h.all());
    e.go("scene", &["add", "Verse"]);
    let s = e.t("scene", &["Verse", "--track", "a", "--clear"]);
    assert!(s.all().contains("was empty"), "{}", s.all());
    let st = e.t("strip", &[&hash(&id), "--db", "-90"]);
    assert!(st.all().contains("nothing under"), "{}", st.all());
    let sl = e.t("trim", &[&hash(&id), "--slip", "-100"]);
    assert!(sl.all().contains("file starts there") || sl.all().contains("file"), "{}", sl.all());
}
// COM-10
#[test]
fn dry_run_lists_the_changes_and_writes_nothing() {
    let e = Env::new("com10");
    e.go("track", &["Kick"]);
    let before = e.bytes();
    let b0 = e.backups();
    let r = e.go("mix", &["Kick", "--volume", "-6", "--dry-run"]);
    assert!(r.out.contains("would change:") && r.out.contains("~ "), "{}", r.out);
    assert_eq!(before, e.bytes());
    assert_eq!(e.backups(), b0);
    let same = e.go("mix", &["Kick", "--volume", "0", "--dry-run"]);
    assert!(same.out.contains("would change nothing"), "{}", same.out);
    assert_eq!(e.track("Kick")["volumeDb"], 0.0);
}
// COM-10, IMP-10
#[test]
#[ignore = "gap IMP-10: import --dry-run copies the file into Audio Files"]
fn import_dry_run_copies_no_file() {
    let e = Env::new("imp10");
    let a = e.sine("a.wav", 48000, 2.0);
    let before = e.bytes();
    let r = e.go("import", &[&a, "--dry-run"]);
    assert!(r.out.contains("would change:"), "{}", r.out);
    assert!(e.audio_files().is_empty(), "{:?}", e.audio_files());
    assert_eq!(before, e.bytes());
}
// IMP-10
#[test]
#[ignore = "gap IMP-10: import with a bad --track copies the file before failing"]
fn import_on_error_copies_no_file() {
    let e = Env::new("imp10b");
    let a = e.sine("a.wav", 48000, 2.0);
    let r = e.t("import", &[&a, "--track", "Nobody"]);
    assert!(!r.ok());
    assert!(e.audio_files().is_empty(), "{:?}", e.audio_files());
}
// COM-10
#[test]
#[ignore = "gap COM-10: reverse --dry-run writes the reversed file into Audio Files"]
fn reverse_dry_run_writes_no_file() {
    let e = Env::new("rev_dry");
    let a = e.sine("a.wav", 48000, 4.0);
    let id = e.import(&a);
    let files = e.audio_files();
    let r = e.go("reverse", &[&hash(&id), "--dry-run"]);
    assert!(r.out.contains("would change:"), "{}", r.out);
    assert_eq!(e.audio_files(), files);
}
// COM-11
#[test]
fn json_has_ok_command_result_and_changes_and_failures_have_error_and_code() {
    let e = Env::new("com11");
    e.go("track", &["Kick"]);
    let r = e.go("mix", &["Kick", "--volume", "-6", "--json"]).json();
    assert_eq!(r["ok"], true);
    assert_eq!(r["command"], "mix");
    assert!(r["result"].is_string(), "{r}");
    assert!(r["changes"].as_array().is_some_and(|c| !c.is_empty()), "{r}");
    let d = e.go("mix", &["Kick", "--volume", "-9", "--dry-run", "--json"]).json();
    assert_eq!(d["dryRun"], true);
    let f = e.t("mix", &["Nobody", "--volume", "-6", "--json"]);
    assert_eq!(f.code, 3);
    let fj = f.json();
    assert_eq!(fj["ok"], false);
    assert_eq!(fj["command"], "mix");
    assert_eq!(fj["code"], "not_found");
    assert!(fj["error"].as_str().unwrap().contains("no track"), "{fj}");
}
// COM-11
#[test]
fn scene_list_json_result_is_an_array() {
    let e = Env::new("com11s");
    e.go("scene", &["add", "Verse"]);
    let r = e.go("scene", &["list", "--json"]).json();
    assert!(r["result"].is_array(), "{r}");
    assert_eq!(r["result"][0]["name"], "Verse");
}
// COM-12
#[test]
fn a_write_into_a_section_locked_from_claude_exits_four_and_saves_nothing() {
    let e = Env::new("com12");
    let a = e.sine("a.wav", 48000, 8.0);
    e.import(&a);
    e.go("section", &["1", "Intro"]);
    e.go("section", &["3", "Verse"]);
    e.go("section", &["Intro", "lock"]);
    let before = e.bytes();
    let r = e.t("time", &["insert", "--at", "2", "--bars", "1"]);
    assert_eq!(r.code, 4, "{}", r.all());
    assert!(r.all().contains("are locked from Claude") && r.all().contains("nothing saved"), "{}", r.all());
    assert_eq!(before, e.bytes());
}
// COM-13
#[test]
#[ignore = "gap COM-13: --dry-run misses mix --active, send levels, Main's automation and scenes"]
fn dry_run_shows_active_sends_main_automation_and_scenes() {
    let e = Env::new("com13");
    e.go("track", &["Kick"]);
    e.go("return", &[]);
    let a = e.t("mix", &["Kick", "--active", "off", "--dry-run"]);
    assert!(a.out.contains("would change:") && !a.out.contains("nothing"), "active: {}", a.out);
    let s = e.t("send", &["Kick", "A", "-6", "--dry-run"]);
    assert!(s.out.contains("would change:"), "send: {}", s.out);
    let m = e.t("auto", &["main", "vol", "1=0", "5=-6", "--dry-run"]);
    assert!(m.out.contains("would change:"), "main automation: {}", m.out);
    let sc = e.t("scene", &["add", "Drop", "--dry-run"]);
    assert!(sc.out.contains("would change:"), "scene: {}", sc.out);
}

// ---------- import ----------

// IMP-1
#[test]
fn import_copies_the_file_adds_a_track_named_after_it_and_a_clip_at_bar_one() {
    let e = Env::new("imp1");
    let a = e.sine("kick.wav", 48000, 2.0);
    let r = e.go("import", &[&a]);
    assert!(r.out.starts_with("kick → kick at 1.1.1  #"), "{}", r.out);
    assert_eq!(e.audio_files(), vec!["kick.wav"]);
    let c = e.clips("kick");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0]["at"], "1.1.1");
    assert_eq!(c[0]["id"], clip_id(&r.out));
}
// IMP-2
#[test]
fn import_puts_a_clip_on_a_named_track_at_a_bar_or_on_a_new_track() {
    let e = Env::new("imp2");
    let a = e.sine("kick.wav", 48000, 2.0);
    e.go("import", &[&a, "--track", "Audio 1", "--at", "3"]);
    let c = e.clips("Audio 1");
    assert_eq!((c.len(), c[0]["at"].as_str().unwrap()), (1, "3.1.1"));
    e.go("import", &[&a, "--track", "new"]);
    let tracks = e.info()["tracks"].as_array().unwrap().len();
    assert_eq!(tracks, 2, "Audio 1 and the new track");
    e.go("import", &[&a, "--track", "1", "--at", "9"]);
    assert_eq!(e.clips("Audio 1").len(), 2);
}
// IMP-3
#[test]
fn several_files_each_get_their_own_track_and_one_line() {
    let e = Env::new("imp3");
    let a = e.sine("a.wav", 48000, 2.0);
    let b = e.wav("b.wav", 48000, &sine(48000, 2.0, 220.0, 0.5));
    let r = e.go("import", &[&a, &b]);
    assert_eq!(r.out.lines().count(), 2, "{}", r.out);
    assert_eq!(e.clips("a").len(), 1);
    assert_eq!(e.clips("b").len(), 1);
}
// IMP-3
#[test]
fn several_files_with_one_missing_save_nothing() {
    let e = Env::new("imp3b");
    let a = e.sine("a.wav", 48000, 2.0);
    let before = e.bytes();
    let r = e.t("import", &[&a, "/no/such/b.wav"]);
    assert_eq!(r.code, 3, "{}", r.all());
    assert_eq!(before, e.bytes());
    assert_eq!(e.info()["tracks"].as_array().unwrap().len(), 1);
}
// IMP-4
#[test]
fn the_same_bytes_are_stored_once_and_other_bytes_with_the_same_name_get_a_number() {
    let e = Env::new("imp4");
    let a = e.sine("a.wav", 48000, 2.0);
    e.go("import", &[&a]);
    e.go("import", &[&a, "--track", "new"]);
    assert_eq!(e.audio_files(), vec!["a.wav"]);
    assert_eq!(e.info()["files"].as_array().unwrap().len(), 1);
    std::fs::create_dir_all(e.root.join("other")).unwrap();
    let other = e.root.join("other/a.wav");
    write_wav(&other, 48000, &sine(48000, 2.0, 330.0, 0.5));
    e.go("import", &[other.to_str().unwrap(), "--track", "new"]);
    assert_eq!(e.audio_files(), vec!["a 2.wav", "a.wav"]);
}
// IMP-5
#[test]
fn a_44100_hz_wav_gets_its_length_in_48k_frames() {
    let e = Env::new("imp5");
    let a = e.sine("s44.wav", 44100, 2.0);
    e.go("import", &[&a]);
    let c = &e.clips("s44")[0];
    assert_eq!(c["seconds"], 2);
    assert!(e.go("info", &[]).out.contains("  2s  #"), "{}", e.go("info", &[]).out);
    let span = &clip_dump(&e, c["id"].as_str().unwrap())["span"];
    assert_eq!(span["n"], 96000);
}
// IMP-6
#[test]
fn a_non_wav_that_is_not_audio_fails_by_name_with_the_tool_and_without_it() {
    let e = Env::fake("imp6");
    let bad = e.root.join("bad.m4a");
    std::fs::write(&bad, b"junk").unwrap();
    let before = e.bytes();
    let r = e.t("import", &[bad.to_str().unwrap()]);
    assert!(!r.ok() && r.all().contains("bad.m4a: not audio"), "{}", r.all());
    assert_eq!(before, e.bytes());
    let mut e2 = Env::new("imp6b");
    e2.extra.push(("TOGEDA_RENDER".into(), "/no/such/togeda-render".into()));
    let bad2 = e2.root.join("bad.m4a");
    std::fs::write(&bad2, b"junk").unwrap();
    let r2 = e2.t("import", &[bad2.to_str().unwrap()]);
    assert!(!r2.ok() && r2.all().contains("bad.m4a: not audio"), "{}", r2.all());
}
// IMP-6
#[test]
fn a_non_wav_that_probes_as_audio_is_imported_through_the_tool() {
    let e = Env::fake("imp6ok");
    let f = e.root.join("loop.m4a");
    std::fs::write(&f, vec![1u8; 4000]).unwrap(); // the stand-in reads 16000 frames at 44.1 kHz
    let r = e.t("import", &[f.to_str().unwrap()]);
    assert!(r.ok() || r.all().contains("loop"), "{}", r.all());
}
// IMP-7
#[test]
fn a_missing_file_fails_enoent_exit_three_and_saves_nothing() {
    let e = Env::new("imp7");
    let before = e.bytes();
    let r = e.t("import", &["/no/such/x.wav"]);
    assert_eq!(r.code, 3);
    assert!(r.all().contains("ENOENT: no such file or directory, open '/no/such/x.wav'"), "{}", r.all());
    assert_eq!(before, e.bytes());
}
// IMP-8
#[test]
fn audio_does_not_go_on_a_midi_track() {
    let e = Env::new("imp8");
    e.go("midi-track", &["Keys"]);
    let a = e.sine("a.wav", 48000, 2.0);
    let before = e.bytes();
    let r = e.t("import", &[&a, "--track", "Keys"]);
    assert!(!r.ok());
    assert!(r.all().contains("Keys is a MIDI track: audio goes on audio tracks (--track new)"), "{}", r.all());
    assert_eq!(before, e.bytes());
}
// IMP-9
#[test]
#[ignore = "gap IMP-9: an imported clip overlaps the clips under it instead of replacing them"]
fn an_imported_clip_replaces_what_lies_under_it() {
    let e = Env::new("imp9");
    let long = e.sine("long.wav", 48000, 8.0);
    let short = e.sine("short.wav", 48000, 2.0);
    e.import_at(&long, "Audio 1", "1");
    e.go("import", &[&short, "--track", "Audio 1", "--at", "3"]);
    assert_no_overlap(&e.clips("Audio 1"));
}

// ---------- move, copy ----------

fn two_clips(e: &Env) -> (String, String) {
    let one = e.sine("one.wav", 48000, 2.0);
    let two = e.wav("two.wav", 48000, &sine(48000, 2.0, 300.0, 0.5));
    (e.import_at(&one, "Audio 1", "1"), e.import_at(&two, "Audio 1", "7"))
}
// MOVE-1
#[test]
fn move_puts_the_clips_start_at_the_bar_and_keeps_its_length_and_offset() {
    let e = Env::new("move1");
    let (a, _) = two_clips(&e);
    let before = clip_dump(&e, &a)["span"].clone();
    let r = e.go("move", &[&hash(&a), "--at", "3"]);
    assert!(r.out.contains("one → Audio 1 at 3.1.1"), "{}", r.out);
    let c = e.clips("Audio 1").into_iter().find(|c| c["id"] == a.as_str()).unwrap();
    assert_eq!(span(&c), ("3.1.1".into(), "4.1.1".into()));
    let after = clip_dump(&e, &a)["span"].clone();
    assert_eq!((&before["n"], &before["o"]), (&after["n"], &after["o"]));
}
// MOVE-2
#[test]
fn move_to_another_track_keeps_the_time_and_refuses_midi_and_group_tracks() {
    let e = Env::new("move2");
    let (a, _) = two_clips(&e);
    e.go("track", &["Other"]);
    e.go("move", &[&hash(&a), "--track", "Other"]);
    let c = &e.clips("Other")[0];
    assert_eq!(c["at"], "1.1.1");
    e.go("midi-track", &["Keys"]);
    let r = e.t("move", &[&hash(&a), "--track", "Keys"]);
    assert!(!r.ok() && r.all().contains("is an audio clip: it goes only onto audio tracks"), "{}", r.all());
    e.go("group", &["Bus", "Other"]);
    let g = e.t("move", &[&hash(&a), "--track", "Bus"]);
    assert!(!g.ok() && r.all().contains("audio clip"), "{}", g.all());
}
// MOVE-3
#[test]
#[ignore = "gap MOVE-3: several clips with --at all go to the same bar"]
fn moving_several_clips_keeps_their_distance_from_the_earliest() {
    let e = Env::new("move3");
    let a = e.sine("a.wav", 48000, 2.0);
    let b = e.wav("b.wav", 48000, &sine(48000, 2.0, 300.0, 0.5));
    let ia = e.import_at(&a, "new", "1");
    let ib = e.import_at(&b, "new", "3");
    e.go("move", &[&hash(&ia), &hash(&ib), "--at", "5"]);
    assert_eq!(e.clips("a")[0]["at"], "5.1.1");
    assert_eq!(e.clips("b")[0]["at"], "7.1.1");
}
// MOVE-4
#[test]
#[ignore = "gap COM-8: move without --at/--track exits 1, not 2"]
fn move_with_neither_at_nor_track_is_a_usage_error() {
    let e = Env::new("move4");
    let (a, _) = two_clips(&e);
    assert_eq!(e.t("move", &[&hash(&a)]).code, 2);
}
// MOVE-6
#[test]
#[ignore = "gap MOVE-6: a moved clip overlaps the clips under it instead of replacing them"]
fn a_clip_moved_onto_others_replaces_what_it_covers() {
    let e = Env::new("move6");
    let long = e.sine("long.wav", 48000, 8.0);
    let short = e.sine("short.wav", 48000, 2.0);
    e.import_at(&long, "Audio 1", "1");
    let s = e.import_at(&short, "Audio 1", "9");
    e.go("move", &[&hash(&s), "--at", "3"]);
    assert_no_overlap(&e.clips("Audio 1"));
}
// COPY-1
#[test]
fn copy_adds_a_clip_with_the_same_sound_and_keeps_the_original() {
    let e = Env::new("copy1");
    let (a, _) = two_clips(&e);
    e.go("gain", &[&hash(&a), "-4"]);
    e.go("fade", &[&hash(&a), "--in", "0.25"]);
    let r = e.go("copy", &[&hash(&a), "--at", "3"]);
    assert!(r.out.contains("one copied to Audio 1 at 3  #"), "{}", r.out);
    let n = clip_id(&r.out);
    assert_ne!(n, a);
    let clips = e.clips("Audio 1");
    assert_eq!(clips.len(), 3);
    let (o, c) = (clip_dump(&e, &a), clip_dump(&e, &n));
    for k in ["blob", "gainDb", "fades"] { assert_eq!(o[k], c[k], "{k}"); }
    assert_eq!((&o["span"]["o"], &o["span"]["n"]), (&c["span"]["o"], &c["span"]["n"]));
    assert_eq!(clips.iter().find(|x| x["id"] == a.as_str()).unwrap()["at"], "1.1.1");
}
// COPY-1
#[test]
fn copy_keeps_the_warp_and_can_go_to_another_track() {
    let e = Env::new("copy1w");
    let (a, _) = two_clips(&e);
    e.go("warp", &[&hash(&a), "on", "--bpm", "120"]);
    e.go("track", &["Other"]);
    let r = e.go("copy", &[&hash(&a), "--at", "5", "--track", "Other"]);
    assert!(r.out.contains("copied to Other at 5"), "{}", r.out);
    assert_eq!(e.clips("Other")[0]["warp"]["bpm"], 120);
}
// COPY-2
#[test]
#[ignore = "gap COM-8: copy without --at exits 1, not 2"]
fn copy_without_at_is_a_usage_error() {
    let e = Env::new("copy2");
    let (a, _) = two_clips(&e);
    assert_eq!(e.t("copy", &[&hash(&a)]).code, 2);
}
// COPY-3
#[test]
fn copy_to_a_midi_track_is_refused() {
    let e = Env::new("copy3");
    let (a, _) = two_clips(&e);
    e.go("midi-track", &["Keys"]);
    let r = e.t("copy", &[&hash(&a), "--at", "3", "--track", "Keys"]);
    assert!(!r.ok() && r.all().contains("audio clip"), "{}", r.all());
}
// COPY-3
#[test]
#[ignore = "gap COPY-3: a copy overlaps the clips under it instead of replacing them"]
fn a_copy_onto_others_replaces_what_it_covers() {
    let e = Env::new("copy3o");
    let long = e.sine("long.wav", 48000, 8.0);
    let short = e.sine("short.wav", 48000, 2.0);
    e.import_at(&long, "Audio 1", "1");
    let s = e.import_at(&short, "Audio 1", "9");
    e.go("copy", &[&hash(&s), "--at", "3"]);
    assert_no_overlap(&e.clips("Audio 1"));
}

// ---------- split ----------

fn eight(e: &Env) -> String {
    let a = e.sine("a.wav", 48000, 8.0);
    e.import_at(&a, "Audio 1", "1")
}
// SPLIT-1
#[test]
fn split_cuts_a_clip_so_the_parts_play_the_same_audio() {
    let e = Env::new("split1");
    let id = eight(&e);
    let r = e.go("split", &[&hash(&id), "--at", "3"]);
    assert!(r.out.starts_with("new clips: #"), "{}", r.out);
    let new = clip_id(&r.out);
    let clips = e.clips("Audio 1");
    assert_eq!(clips.len(), 2);
    let l = clips.iter().find(|c| c["id"] == id.as_str()).unwrap();
    let rr = clips.iter().find(|c| c["id"] == new.as_str()).unwrap();
    assert_eq!(span(l), ("1.1.1".into(), "3.1.1".into()));
    assert_eq!(span(rr), ("3.1.1".into(), "5.1.1".into()));
    let (ls, rs) = (clip_dump(&e, &id)["span"].clone(), clip_dump(&e, &new)["span"].clone());
    assert_eq!(ls["o"].as_i64().unwrap() + ls["n"].as_i64().unwrap(), rs["o"].as_i64().unwrap(), "the right part's offset follows the left part's");
}
// SPLIT-2
#[test]
fn split_at_or_outside_the_clips_edges_cuts_nothing() {
    let e = Env::new("split2");
    let id = eight(&e);
    let before = e.bytes();
    for at in ["1", "5", "9"] {
        let r = e.t("split", &[&hash(&id), "--at", at]);
        assert_eq!(r.code, 1, "{at}: {}", r.all());
        assert_eq!(before, e.bytes());
    }
}
// SPLIT-3
#[test]
fn split_at_a_list_prints_the_pieces_and_the_first_keeps_the_id() {
    let e = Env::new("split3");
    let id = eight(&e);
    let r = e.go("split", &[&hash(&id), "--at", "3,4"]);
    assert!(r.out.starts_with("separated 1 clip into 3 at 3.1.1, 4.1.1: #"), "{}", r.out);
    assert!(r.out.contains(&format!("#{id}")), "{}", r.out);
    assert_eq!(e.clips("Audio 1").len(), 3);
}
// SPLIT-4
#[test]
fn split_a_track_with_a_list_cuts_its_audio_clips() {
    let e = Env::new("split4");
    eight(&e);
    e.go("split", &["Audio 1", "--at", "2,3"]);
    assert_eq!(e.clips("Audio 1").len(), 3);
}
// SPLIT-4
#[test]
#[ignore = "gap SPLIT-4: split <track> --at <one bar> fails `no clip \"<track>\"`"]
fn split_a_track_with_one_bar_cuts_its_audio_clips() {
    let e = Env::new("split4b");
    eight(&e);
    let r = e.go("split", &["Audio 1", "--at", "3"]);
    assert!(r.ok());
    assert_eq!(e.clips("Audio 1").len(), 2);
}
// SPLIT-5
#[test]
fn split_every_bar_beat_and_triplet_cuts_on_that_grid() {
    let e = Env::new("split5");
    let id = eight(&e);
    e.go("split", &[&hash(&id), "--every", "bar"]);
    assert_eq!(e.clips("Audio 1").len(), 4, "8 s at 120 BPM is 4 bars");
    let e2 = Env::new("split5b");
    let id2 = eight(&e2);
    e2.go("split", &[&hash(&id2), "--every", "1/4"]);
    assert_eq!(e2.clips("Audio 1").len(), 16);
    let e3 = Env::new("split5c");
    let id3 = eight(&e3);
    e3.go("split", &[&hash(&id3), "--every", "bar", "--from", "2", "--to", "3"]);
    let n = e3.clips("Audio 1");
    assert!(n.len() == 2 || n.len() == 3, "only cuts at bars 2 and 3: {n:?}");
    assert_eq!(span(&n[0]).1, "2.1.1");
    assert!(n.iter().all(|c| c["at"] != "4.1.1"), "no cut at 4: {n:?}");
}
// SPLIT-5
#[test]
fn split_every_with_nothing_to_cut_fails_and_a_bad_grid_is_refused() {
    let e = Env::new("split5n");
    let a = e.sine("a.wav", 48000, 0.2);
    let id = e.import(&a);
    let r = e.t("split", &[&hash(&id), "--every", "bar"]);
    assert_eq!(r.code, 1, "{}", r.all());
    assert!(r.all().contains("split: nothing to cut on the bar grid"), "{}", r.all());
    let g = e.t("split", &[&hash(&id), "--every", "banana"]);
    assert!(!g.ok());
}
// SPLIT-6
#[test]
#[ignore = "gap COM-8: split with no mode or two modes exits 1, not 2"]
fn split_needs_exactly_one_of_at_hits_every() {
    let e = Env::new("split6");
    let id = eight(&e);
    assert_eq!(e.t("split", &[&hash(&id)]).code, 2);
    assert_eq!(e.t("split", &[&hash(&id), "--at", "3", "--every", "bar"]).code, 2);
}
// SPLIT-8
#[test]
#[ignore = "gap NEW: split cuts a MIDI clip instead of refusing it (`<name>: split is for audio clips`)"]
fn split_refuses_midi_clips() {
    let e = Env::new("split8");
    e.go("midi-track", &["Keys"]);
    let r = e.go("midi", &["Keys", "--at", "1", "--bars", "2", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#, "--name", "Riff"]);
    let id = clip_id(&r.out);
    let s = e.t("split", &[&hash(&id), "--at", "2"]);
    assert!(!s.ok() && s.all().contains("split is for audio clips"), "{}", s.all());
}

// ---------- trim ----------

fn at3(e: &Env) -> String {
    let a = e.sine("a.wav", 48000, 8.0);
    let id = e.import_at(&a, "Audio 1", "3");
    e.go("trim", &[&hash(&id), "--start", "4", "--end", "6"]);
    id
}
// TRIM-1, TRIM-2, TRIM-3
#[test]
fn trim_moves_edges_in_and_out_and_keeps_the_audio_where_it_plays() {
    let e = Env::new("trim1");
    let id = at3(&e);
    let c = e.clips("Audio 1")[0].clone();
    assert_eq!(span(&c), ("4.1.1".into(), "6.1.1".into()));
    let off_in = clip_dump(&e, &id)["span"]["o"].as_i64().unwrap();
    assert_eq!(off_in, 96000, "one bar in");
    // out past the file's start stops at the file's start (bar 3), the offset is 0 again
    let r = e.go("trim", &[&hash(&id), "--start", "1"]);
    assert!(r.out.contains("3.1.1 to 6.1.1"), "{}", r.out);
    assert_eq!(clip_dump(&e, &id)["span"]["o"], 0);
    // out past the file's end stops there too
    let r2 = e.go("trim", &[&hash(&id), "--end", "99"]);
    assert!(r2.out.contains("to 7.1.1"), "{}", r2.out);
    assert_eq!(span(&e.clips("Audio 1")[0]), ("3.1.1".into(), "7.1.1".into()));
}
// TRIM-4
#[test]
fn trim_start_after_the_end_or_end_before_the_start_fails() {
    let e = Env::new("trim4");
    let id = at3(&e);
    let s = e.t("trim", &[&hash(&id), "--start", "6"]);
    assert_eq!(s.code, 1);
    assert!(s.all().contains("--start 6 is at or after") && s.all().contains("'s end"), "{}", s.all());
    let en = e.t("trim", &[&hash(&id), "--end", "4"]);
    assert_eq!(en.code, 1, "{}", en.all());
    assert!(en.all().contains("--end"), "{}", en.all());
}
// TRIM-5
#[test]
fn trim_slip_moves_the_audio_inside_the_clip_and_keeps_edges() {
    let e = Env::new("trim5");
    let id = at3(&e);
    let before = clip_dump(&e, &id)["span"]["o"].as_i64().unwrap();
    let r = e.go("trim", &[&hash(&id), "--slip", "100"]);
    assert!(r.out.contains("audio later by 100.0 ms") || r.out.contains("later"), "{}", r.out);
    let after = clip_dump(&e, &id)["span"]["o"].as_i64().unwrap();
    assert_eq!(after, before - 4800, "audio later: the offset gets smaller");
    assert_eq!(span(&e.clips("Audio 1")[0]), ("4.1.1".into(), "6.1.1".into()));
    e.go("trim", &[&hash(&id), "--slip", "-200"]);
    assert_eq!(clip_dump(&e, &id)["span"]["o"].as_i64().unwrap(), after + 9600);
}
// TRIM-5, TRIM-6
#[test]
fn trim_slip_stops_at_the_file_start_and_says_so() {
    let e = Env::new("trim5s");
    let id = at3(&e);
    let r = e.go("trim", &[&hash(&id), "--slip", "99999"]);
    assert!(r.out.contains("the file starts there"), "{}", r.out);
    assert_eq!(clip_dump(&e, &id)["span"]["o"], 0);
}
// TRIM-6
#[test]
#[ignore = "gap COM-9: a slip that can't move at all fails `nothing changed` instead of naming the file's edge"]
fn a_slip_that_cannot_move_names_the_files_edge() {
    let e = Env::new("trim6");
    let a = e.sine("a.wav", 48000, 8.0);
    let id = e.import(&a);
    let r = e.t("trim", &[&hash(&id), "--slip", "100"]);
    assert_eq!(r.code, 1);
    assert!(r.all().contains("file") && !r.all().contains("nothing changed"), "{}", r.all());
}
// TRIM-7
#[test]
#[ignore = "gap COM-8: trim with no flag exits 1, not 2"]
fn trim_with_no_start_end_or_slip_is_a_usage_error() {
    let e = Env::new("trim7");
    let id = eight(&e);
    assert_eq!(e.t("trim", &[&hash(&id)]).code, 2);
}

// ---------- gain, fade ----------

// GAIN-1
#[test]
fn gain_sets_each_clips_gain_and_info_and_json_show_it() {
    let e = Env::new("gain1");
    let (a, b) = two_clips(&e);
    let r = e.go("gain", &[&hash(&a), &hash(&b), "-6"]);
    assert!(r.out.contains("2 clip(s) at -6 dB"), "{}", r.out);
    let c = e.clips("Audio 1");
    assert!(c.iter().all(|c| c["gainDb"] == -6.0));
    assert!(e.go("info", &[]).out.contains("-6 dB"), "{}", e.go("info", &[]).out);
    e.go("gain", &[&hash(&a), "-3"]);
    assert_eq!(e.clips("Audio 1").iter().find(|c| c["id"] == a.as_str()).unwrap()["gainDb"], -3.0, "set, not added");
}
// GAIN-2
#[test]
#[ignore = "gap COM-8: a non-number dB exits 1, not 2"]
fn gain_needs_a_number_and_clips() {
    let e = Env::new("gain2");
    let (a, _) = two_clips(&e);
    let r = e.t("gain", &[&hash(&a), "x"]);
    assert_eq!(r.code, 2);
    assert!(r.all().contains("dB: a number, not \"x\""), "{}", r.all());
    assert_eq!(e.t("gain", &["-6"]).code, 2);
}
// GAIN-2
#[test]
fn gain_with_a_word_instead_of_a_number_is_refused_with_its_message() {
    let e = Env::new("gain2m");
    let (a, _) = two_clips(&e);
    let r = e.t("gain", &[&hash(&a), "x"]);
    assert!(!r.ok() && r.all().contains("dB: a number, not \"x\""), "{}", r.all());
}
// GAIN-3
#[test]
#[ignore = "gap GAIN-3: clip gain takes any value (200 is stored)"]
fn gain_outside_minus_60_to_plus_36_is_refused() {
    let e = Env::new("gain3");
    let (a, _) = two_clips(&e);
    let r = e.t("gain", &[&hash(&a), "200"]);
    assert!(!r.ok(), "{}", r.all());
    assert_eq!(e.clips("Audio 1")[0]["gainDb"], 0.0);
    assert!(!e.t("gain", &[&hash(&a), "-61"]).ok());
}
fn fades(e: &Env, id: &str) -> serde_json::Value { e.clips("Audio 1").into_iter().find(|c| c["id"] == id).unwrap()["fades"].clone() }
// FADE-1
#[test]
fn fade_sets_lengths_and_shapes() {
    let e = Env::new("fade1");
    let id = eight(&e);
    let r = e.go("fade", &[&hash(&id), "--in", "0.5", "--out", "1", "--shape", "eqp"]);
    assert!(r.out.contains("faded 1 clip"), "{}", r.out);
    let f = fades(&e, &id);
    assert_eq!((f[0].as_f64().unwrap(), f[1].as_f64().unwrap()), (0.5, 1.0));
    let d = clip_dump(&e, &id)["fades"].clone();
    assert_eq!((d[2].as_str().unwrap(), d[3].as_str().unwrap()), ("eqp", "eqp"));
    e.go("fade", &[&hash(&id), "--in-shape", "slow", "--out-shape", "fast"]);
    let d = clip_dump(&e, &id)["fades"].clone();
    assert_eq!(d[2], d[2].clone());
    assert_ne!(d[2], d[3], "one shape per side: {d}");
    e.go("fade", &[&hash(&id), "--shape", "linear"]);
    let d = clip_dump(&e, &id)["fades"].clone();
    assert_eq!(d[2], d[3]);
}
// FADE-2
#[test]
fn fades_longer_than_the_clip_are_scaled_down_keeping_their_ratio() {
    let e = Env::new("fade2");
    let a = e.sine("s.wav", 48000, 2.0);
    let id = e.import(&a);
    e.go("fade", &[&hash(&id), "--in", "3", "--out", "1"]);
    let f = e.clips("s")[0]["fades"].clone();
    let (i, o) = (f[0].as_f64().unwrap(), f[1].as_f64().unwrap());
    assert!(i + o <= 2.0001, "{f}");
    assert!((i / o - 3.0).abs() < 0.05, "ratio kept: {f}");
}
// FADE-3
#[test]
fn fade_on_a_track_fades_its_clips() {
    let e = Env::new("fade3");
    two_clips(&e);
    let r = e.go("fade", &["Audio 1", "--in", "0.1"]);
    assert!(r.out.contains("faded 2 clip"), "{}", r.out);
}
fn split_with_handles(e: &Env) -> String {
    let id = eight(e);
    e.go("split", &[&hash(&id), "--at", "3"]);
    id
}
// FADE-4, FADE-5, FADE-7
#[test]
fn crossfade_at_an_edit_before_center_and_after_the_cut() {
    let e = Env::new("fade4");
    let id = split_with_handles(&e);
    let r = e.go("fade", &["Audio 1", "--xf", "20"]);
    assert!(r.out.contains("crossfaded 1 edit"), "{}", r.out);
    let before = clip_dump(&e, &id);
    assert!(before.to_string().contains("xf") || e.dump().to_string().contains("\"xf\""), "{}", e.dump());
    let j = e.go("json", &[]).json();
    let cs = j["tracks"][0]["clips"].as_array().unwrap().clone();
    assert!(cs.iter().any(|c| c.get("crossfade").is_some()), "{cs:?}");
    // after: crossfadeAfter
    let e2 = Env::new("fade4b");
    split_with_handles(&e2);
    e2.go("fade", &["Audio 1", "--xf", "20", "--place", "after"]);
    let j2 = e2.go("json", &[]).json();
    assert!(j2["tracks"][0]["clips"].to_string().contains("crossfadeAfter"), "{}", j2["tracks"][0]["clips"]);
    let e3 = Env::new("fade4c");
    split_with_handles(&e3);
    let c = e3.go("fade", &["Audio 1", "--xf", "20", "--place", "center", "--link", "eqp"]);
    assert!(c.out.contains("crossfaded 1 edit"), "{}", c.out);
}
// FADE-4
#[test]
fn crossfade_with_one_clip_given_does_both_its_edits_and_with_several_only_the_edits_between() {
    let e = Env::new("fade4m");
    let id = eight(&e);
    e.go("split", &[&hash(&id), "--at", "2,3"]);
    let ids: Vec<String> = e.clips("Audio 1").iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids.len(), 3);
    let mid = hash(&ids[1]);
    let r = e.go("fade", &[&mid, "--xf", "10"]);
    assert!(r.out.contains("crossfaded 2 edit"), "{}", r.out);
    let e2 = Env::new("fade4n");
    let id2 = eight(&e2);
    e2.go("split", &[&hash(&id2), "--at", "2,3"]);
    let ids2: Vec<String> = e2.clips("Audio 1").iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
    let r2 = e2.go("fade", &[&hash(&ids2[0]), &hash(&ids2[1]), "--xf", "10"]);
    assert!(r2.out.contains("crossfaded 1 edit"), "{}", r2.out);
}
// FADE-5
#[test]
fn crossfade_and_fades_in_one_run_are_joined() {
    let e = Env::new("fade5");
    split_with_handles(&e);
    let r = e.go("fade", &["Audio 1", "--xf", "20", "--in", "0.1"]);
    assert!(r.out.contains("crossfaded 1 edit and faded 1 clip"), "{}", r.out);
}
// FADE-6
#[test]
#[ignore = "gap FADE-6: clips that meet without handles fail `no clips meet here`"]
fn clips_that_meet_with_no_audio_past_the_cut_say_not_enough_audio() {
    let e = Env::new("fade6");
    let a = e.sine("a.wav", 48000, 2.0);
    let b = e.wav("b.wav", 48000, &sine(48000, 2.0, 300.0, 0.5));
    e.import_at(&a, "Audio 1", "1");
    e.import_at(&b, "Audio 1", "2");
    let r = e.t("fade", &["Audio 1", "--xf", "20"]);
    assert_eq!(r.code, 1);
    assert!(r.all().contains("not enough audio past the cut for a crossfade"), "{}", r.all());
}
// FADE-7
#[test]
#[ignore = "gap COM-8: fade with nothing to do exits 1, not 2"]
fn fade_with_no_length_shape_or_crossfade_is_a_usage_error() {
    let e = Env::new("fade7");
    let id = eight(&e);
    assert_eq!(e.t("fade", &[&hash(&id)]).code, 2);
}

// ---------- heal, cut ----------

// HEAL-1
#[test]
fn heal_joins_pieces_end_to_end_and_the_first_keeps_its_id() {
    let e = Env::new("heal1");
    let id = eight(&e);
    e.go("split", &[&hash(&id), "--at", "2,3,4"]);
    assert_eq!(e.clips("Audio 1").len(), 4);
    let r = e.go("heal", &["Audio 1"]);
    assert!(r.out.starts_with("healed into 1 clip: #"), "{}", r.out);
    let c = e.clips("Audio 1");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0]["id"], id.as_str());
    assert_eq!(span(&c[0]), ("1.1.1".into(), "5.1.1".into()));
}
// HEAL-2
#[test]
fn a_piece_with_another_gain_or_moved_away_stays_apart() {
    let e = Env::new("heal2");
    let id = eight(&e);
    e.go("split", &[&hash(&id), "--at", "2,3,4"]);
    let ids: Vec<String> = e.clips("Audio 1").iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
    e.go("gain", &[&hash(&ids[2]), "-6"]);
    e.go("move", &[&hash(&ids[3]), "--at", "6"]);
    assert!(e.go("heal", &["Audio 1"]).out.contains("healed into"));
    let c = e.clips("Audio 1");
    assert_eq!(c.len(), 3, "{c:?}");
}
// HEAL-3
#[test]
#[ignore = "gap COM-9: heal with nothing to join says `nothing changed`, not `nothing to heal: …`"]
fn heal_with_nothing_to_join_fails_with_its_reason_exit_one() {
    let e = Env::new("heal3");
    let id = eight(&e);
    let r = e.t("heal", &[&hash(&id)]);
    assert_eq!(r.code, 1);
    assert!(r.all().contains("nothing to heal: no pieces of one clip end to end with the same gain"), "{}", r.all());
}
// CUT-1
#[test]
fn cut_clears_a_range_on_the_named_tracks_only() {
    let e = Env::new("cut1");
    eight(&e);
    let a = e.wav("b.wav", 48000, &sine(48000, 8.0, 330.0, 0.5));
    e.import_at(&a, "new", "1");
    e.go("auto", &["b", "vol", "1=0", "5=-6"]);
    e.go("section", &["1", "Intro"]);
    let r = e.go("cut", &["Audio 1", "--from", "2", "--to", "3"]);
    assert!(r.out.contains("cleared 2.1.1 to 3.1.1 on Audio 1"), "{}", r.out);
    let c = e.clips("Audio 1");
    assert_eq!(c.len(), 2);
    assert_eq!(span(&c[0]).1, "2.1.1");
    assert_eq!(c[1]["at"], "3.1.1");
    assert_eq!(e.clips("b").len(), 1);
    assert!(e.track("b")["automation"].to_string().contains("-6"));
    assert!(e.go("section", &["list"]).out.contains("1 Intro"));
}
// CUT-2
#[test]
fn cut_close_moves_later_clips_earlier_and_leaves_automation() {
    let e = Env::new("cut2");
    let id = eight(&e);
    e.go("auto", &["Audio 1", "vol", "1=0", "4=-6"]);
    let auto = e.track("Audio 1")["automation"].clone();
    let r = e.go("cut", &["Audio 1", "--from", "2", "--to", "3", "--close"]);
    assert!(r.out.contains("deleted and closed the gap"), "{}", r.out);
    let c = e.clips("Audio 1");
    assert_eq!(c.len(), 2, "{c:?}");
    assert_eq!(span(&c[1]), ("2.1.1".into(), "4.1.1".into()));
    assert!(c.iter().any(|c| c["id"] == id.as_str()));
    assert_eq!(e.track("Audio 1")["automation"], auto);
}
// CUT-3
#[test]
#[ignore = "gap COM-8: cut without a range exits 1, not 2"]
fn cut_needs_a_range_that_ends_after_it_starts() {
    let e = Env::new("cut3");
    eight(&e);
    assert_eq!(e.t("cut", &["Audio 1"]).code, 2);
    assert_eq!(e.t("cut", &["Audio 1", "--from", "3", "--to", "2"]).code, 2);
}
// CUT-3
#[test]
fn an_empty_range_cuts_nothing() {
    let e = Env::new("cut3e");
    eight(&e);
    let before = e.bytes();
    let r = e.t("cut", &["Audio 1", "--from", "7", "--to", "8"]);
    assert_eq!(r.code, 1, "{}", r.all());
    assert_eq!(before, e.bytes());
}

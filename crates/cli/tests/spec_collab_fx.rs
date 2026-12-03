//! Spec tests for the collab group's `fx` and `offer` commands (crates/cli/spec/collab.md: FX-1..13, OFR-1..15).
//! Built-in test plug-ins by id (Test:Bridge:Gain:1, Test:Bridge:Synth:1) need no plug-in host.
#[path = "common/collab.rs"]
mod h;
use h::Env;

const GAIN: &str = "Test:Bridge:Gain:1";

fn lines(o: &h::Out) -> Vec<String> { o.out.lines().map(|l| l.to_string()).collect() }

// ---------- fx ----------

// FX-1
#[test]
fn fx_lists_slots_with_name_vendor_key_and_bypass_or_says_there_are_none() {
    let e = Env::new("fx1");
    let p = e.project("P");
    assert_eq!(e.must(&["fx", &p, "Audio 1"]).out.trim(), "Audio 1 has no plug-ins");
    assert_eq!(e.must(&["fx", &p, "main"]).out.trim(), "Main has no plug-ins");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    e.must(&["fx", &p, "Audio 1", "bypass", "1", "on"]);
    let l = lines(&e.must(&["fx", &p, "Audio 1"]));
    assert_eq!(l.len(), 1);
    assert!(l[0].starts_with("1 Test Gain  DAW Bridge Test  bypassed  ["), "{}", l[0]);
    assert!(l[0].ends_with(']'));
}

// FX-1
#[ignore = "gap FX-1 (G16): fx --json returns the text list, not a structure"]
#[test]
fn fx_json_returns_a_list_of_slot_objects() {
    let e = Env::new("fx1b");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    let r = e.must(&["--json", "fx", &p, "Audio 1"]).result();
    let s = &r[0];
    assert_eq!(s["n"], 1);
    assert_eq!(s["name"], "Test Gain");
    assert_eq!(s["vendor"], "DAW Bridge Test");
    assert_eq!(s["bypass"], false);
    assert!(s["key"].is_string() && s.get("rack").is_some() && s.get("instrument").is_some() && s.get("preset").is_some() && s.get("format").is_some(), "{s}");
}

// FX-1
#[ignore = "gap FX-1 (G28): an instrument slot isn't marked as one in the list"]
#[test]
fn an_instrument_slot_is_marked_in_the_list() {
    let e = Env::new("fx1c");
    let p = e.project("P");
    e.must(&["midi-track", &p, "Keys"]);
    e.must(&["fx", &p, "Keys", "add", "Test:Bridge:Synth:1"]);
    let o = e.must(&["fx", &p, "Keys"]);
    assert!(o.out.contains("instrument"), "{}", o.out);
}

// FX-2, FX-6
#[test]
fn add_puts_a_plug_in_last_or_at_a_place_and_move_reorders_and_a_far_place_goes_last() {
    let e = Env::new("fx2");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    let first = e.must(&["--json", "fx", &p, "Audio 1"]).result().as_str().unwrap().to_string();
    let key1 = first.rsplit('[').next().unwrap().to_string();
    let o = e.must(&["fx", &p, "Audio 1", "add", GAIN, "--at", "1"]);
    let l = lines(&o);
    assert_eq!(l.len(), 2, "add prints the list");
    assert!(l[1].ends_with(&key1), "the first plug-in moved to 2: {o:?}", o = o.out);
    // move 1 to a place past the end: goes last
    e.must(&["fx", &p, "Audio 1", "move", "1", "9"]);
    let l = lines(&e.must(&["fx", &p, "Audio 1"]));
    assert!(l[0].ends_with(&key1), "{l:?}");
    e.must(&["fx", &p, "Audio 1", "move", "1", "2"]);
    let l = lines(&e.must(&["fx", &p, "Audio 1"]));
    assert!(l[1].ends_with(&key1), "{l:?}");
}

// FX-2, FX-11
#[test]
fn add_of_an_unknown_plug_in_exits_3_and_saves_nothing() {
    let e = Env::new("fx2b");
    let p = e.project("P");
    let before = e.bytes(&p);
    let o = e.run(&["fx", &p, "Audio 1", "add", "Nonesuch"]);
    assert_eq!(o.code, 3, "{}", o.all());
    assert!(o.err.contains("no plug-in \"Nonesuch\": togeda plugins lists them"), "{}", o.err);
    assert_eq!(e.bytes(&p), before);
}

// FX-3
#[test]
fn an_instrument_on_an_audio_track_is_refused_but_a_midi_track_takes_it() {
    let e = Env::new("fx3");
    let p = e.project("P");
    e.must(&["midi-track", &p, "Keys"]);
    let before = e.bytes(&p);
    let o = e.run(&["fx", &p, "Audio 1", "add", "Test:Bridge:Synth:1"]);
    assert_eq!(o.code, 1);
    assert!(o.all().contains("Test Synth is an instrument: put it on a MIDI track"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
    assert!(e.run(&["fx", &p, "Keys", "add", "Test:Bridge:Synth:1"]).ok());
}

// FX-4
#[test]
fn remove_takes_a_plug_in_out_and_a_macro_mapped_to_it_loses_its_mapping() {
    let e = Env::new("fx4");
    let p = e.project("P");
    for _ in 0..2 { e.must(&["fx", &p, "Audio 1", "add", GAIN]); }
    e.must(&["fx", &p, "Audio 1", "rack", "1", "2", "--name", "Duo"]);
    e.must(&["fx", &p, "Audio 1", "macro", "Duo", "1", "--map", "1/gain"]);
    assert!(e.must(&["fx", &p, "Audio 1", "macro", "Duo"]).out.contains("Test Gain/gain"));
    e.must(&["fx", &p, "Audio 1", "remove", "1"]);
    assert_eq!(lines(&e.must(&["fx", &p, "Audio 1"])).len(), 1);
    assert_eq!(e.must(&["fx", &p, "Audio 1", "macro", "Duo"]).out.trim(), "Duo has no macros mapped");
}

// FX-5
#[test]
fn bypass_on_and_off_switch_a_slot_and_the_same_state_again_changes_nothing() {
    let e = Env::new("fx5");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    assert!(e.must(&["fx", &p, "Audio 1", "bypass", "1", "on"]).out.contains("bypassed"));
    let before = e.bytes(&p);
    let o = e.run(&["fx", &p, "Audio 1", "bypass", "1", "on"]);
    assert_eq!(o.code, 1);
    assert!(o.all().contains("nothing changed"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
    assert!(!e.must(&["fx", &p, "Audio 1", "bypass", "1", "off"]).out.contains("bypassed"));
}

// FX-5
#[ignore = "gap FX-5 (G14): bypass <n> <anything but off> bypasses; bypass <n> alone bypasses too"]
#[test]
fn bypass_with_any_other_word_or_none_is_a_usage_error_and_changes_nothing() {
    let e = Env::new("fx5b");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    let before = e.bytes(&p);
    assert_eq!(e.run(&["fx", &p, "Audio 1", "bypass", "1", "maybe"]).code, 2);
    assert_eq!(e.run(&["fx", &p, "Audio 1", "bypass", "1"]).code, 2);
    assert_eq!(e.bytes(&p), before);
}

// FX-7, FX-8
#[test]
fn param_sets_the_stored_value_by_id_and_show_lists_it() {
    let e = Env::new("fx7");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    e.must(&["fx", &p, "Audio 1", "param", "1", "gain", "0.5"]);
    let o = e.must(&["fx", &p, "Audio 1", "show", "1"]);
    assert!(o.out.starts_with("Test Gain (DAW Bridge Test)"), "{}", o.out);
    assert!(o.out.contains("gain  0.5"), "{}", o.out);
}

// FX-7
#[ignore = "gap FX-7 (G15): param clamps values outside 0-1 silently (2 becomes 1)"]
#[test]
fn param_outside_0_to_1_is_refused() {
    let e = Env::new("fx7b");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    let before = e.bytes(&p);
    let o = e.run(&["fx", &p, "Audio 1", "param", "1", "gain", "2"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// FX-9, FX-10
#[test]
fn rack_groups_slots_and_macros_map_list_and_turn_their_parameters() {
    let e = Env::new("fx9");
    let p = e.project("P");
    for _ in 0..2 { e.must(&["fx", &p, "Audio 1", "add", GAIN]); }
    let o = e.must(&["fx", &p, "Audio 1", "rack", "1", "2", "--name", "Duo"]);
    assert_eq!(o.out.trim(), "2 plug-ins in a rack (Duo)");
    assert_eq!(e.must(&["fx", &p, "Audio 1", "macro", "Duo"]).out.trim(), "Duo has no macros mapped");
    let o = e.must(&["fx", &p, "Audio 1", "macro", "Duo", "1", "--map", "1/gain", "--min", "0.2", "--max", "0.8", "--name", "Drive"]);
    assert!(o.out.trim().starts_with("1 Drive ") && o.out.trim().ends_with(": Test Gain/gain 0.2..0.8"), "{}", o.out);
    assert!(e.must(&["fx", &p, "Audio 1", "macro", "Duo"]).out.contains("1 Drive"));
    let o = e.must(&["fx", &p, "Audio 1", "macro", "Duo", "1", "1"]);
    assert!(o.out.contains("Drive 1:"), "{}", o.out);
    assert!(e.must(&["fx", &p, "Audio 1", "show", "1"]).out.contains("gain  0.8"));
    e.must(&["fx", &p, "Audio 1", "macro", "Duo", "1", "0"]);
    assert!(e.must(&["fx", &p, "Audio 1", "show", "1"]).out.contains("gain  0.2"));
}

// FX-10
#[test]
fn macro_with_a_slot_not_in_the_rack_or_an_unknown_rack_is_refused() {
    let e = Env::new("fx10");
    let p = e.project("P");
    for _ in 0..3 { e.must(&["fx", &p, "Audio 1", "add", GAIN]); }
    e.must(&["fx", &p, "Audio 1", "rack", "1", "2", "--name", "Duo"]);
    let before = e.bytes(&p);
    let o = e.run(&["fx", &p, "Audio 1", "macro", "Duo", "1", "--map", "3/gain"]);
    assert_eq!(o.code, 1);
    assert!(o.all().contains("isn't in Duo"), "{}", o.all());
    let o = e.run(&["fx", &p, "Audio 1", "macro", "Nope"]);
    assert_eq!(o.code, 3);
    assert!(o.all().contains("Duo"), "the error lists the racks: {}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// FX-10
#[ignore = "gap NEW: a macro outside 1-8 exits 1, not 2"]
#[test]
fn macro_outside_1_to_8_is_a_usage_error() {
    let e = Env::new("fx10b");
    let p = e.project("P");
    for _ in 0..2 { e.must(&["fx", &p, "Audio 1", "add", GAIN]); }
    e.must(&["fx", &p, "Audio 1", "rack", "1", "2", "--name", "Duo"]);
    assert_eq!(e.run(&["fx", &p, "Audio 1", "macro", "Duo", "9", "0.5"]).code, 2);
}

// FX-9
#[ignore = "gap NEW: rack with no slots exits 1, not 2"]
#[test]
fn rack_with_no_slots_is_a_usage_error() {
    let e = Env::new("fx9b");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    assert_eq!(e.run(&["fx", &p, "Audio 1", "rack"]).code, 2);
}

// FX-9
#[ignore = "gap FX-9 (G17): neither fx nor json shows which plug-ins are in a rack"]
#[test]
fn fx_shows_rack_membership() {
    let e = Env::new("fx9c");
    let p = e.project("P");
    for _ in 0..2 { e.must(&["fx", &p, "Audio 1", "add", GAIN]); }
    e.must(&["fx", &p, "Audio 1", "rack", "1", "2", "--name", "Duo"]);
    let o = e.must(&["fx", &p, "Audio 1"]);
    assert!(o.out.matches("Duo").count() >= 2, "{}", o.out);
}

// FX-11
#[test]
fn fx_errors_name_the_track_or_slot_and_what_exists() {
    let e = Env::new("fx11");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    let o = e.run(&["fx", &p, "nope"]);
    assert_eq!(o.code, 3);
    assert!(o.err.contains("no track \"nope\"; tracks: 1 Audio 1"), "{}", o.err);
    let o = e.run(&["fx", &p, "Audio 1", "remove", "9"]);
    assert_eq!(o.code, 3);
    assert!(o.err.contains("no plug-in 9 on Audio 1; it has: 1 Test Gain"), "{}", o.err);
}

// FX-11
#[ignore = "gap FX-11 (G5): an unknown fx action exits 3 (\"no plug-in  on ...\"), not 2"]
#[test]
fn an_unknown_fx_action_is_a_usage_error() {
    let e = Env::new("fx11b");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    assert_eq!(e.run(&["fx", &p, "Audio 1", "zap"]).code, 2);
}

// FX-12
#[test]
fn each_fx_write_is_one_commit_and_dry_run_lists_the_change_and_saves_nothing() {
    let e = Env::new("fx12");
    let p = e.project("P");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    e.must(&["fx", &p, "Audio 1", "bypass", "1", "on"]);
    let h = e.history(&p);
    let l: Vec<&str> = h.lines().collect();
    assert!(l[0].contains("you: fx \"Audio 1\" bypass 1 on"), "{h}");
    assert!(l[1].contains(&format!("you: fx \"Audio 1\" add {GAIN}")), "{h}");
    let before = e.bytes(&p);
    let o = e.must(&["fx", &p, "Audio 1", "remove", "1", "--dry-run"]);
    assert!(o.out.starts_with("would change:") && o.out.contains("- Audio 1: plug-in Test Gain"), "{}", o.out);
    assert_eq!(e.bytes(&p), before);
}

// ---------- offer ----------

/// A project with a half-second... a two second clip "take1" at 0.5, plus take2 (half level), take3 (a fifth, 8 s).
fn fixture(name: &str) -> (Env, String, String) {
    let e = Env::new(name);
    let p = e.project("P");
    let t1 = e.wav("take1.wav", 0.5, 2.0);
    e.wav("take2.wav", 0.25, 2.0);
    e.wav("take3.wav", 0.1, 8.0);
    e.must(&["import", &p, &t1, "--track", "Audio 1"]);
    let clip = e.clip_id(&p, "take1");
    (e, p, clip)
}

fn clip_gain(e: &Env, p: &str) -> f64 {
    let j: serde_json::Value = serde_json::from_str(&e.song(p)).unwrap();
    j["tracks"][0]["clips"][0]["gainDb"].as_f64().unwrap()
}

// OFR-1, OFR-2, OFR-3
#[test]
fn offer_adds_original_first_matches_levels_and_changes_nothing_that_plays() {
    let (e, p, clip) = fixture("ofr1");
    let hear_before = e.song(&p);
    let o = e.must(&["offer", &p, &clip, &e.path("take2.wav"), &e.path("take3.wav"), "--why", "brighter"]);
    let l = lines(&o);
    assert_eq!(l[0], "take1: 3 sounds");
    assert_eq!(l[1].trim(), "1 Original  (plays now)");
    assert_eq!(l[2].trim(), "2 take2  brighter  matched +6 dB");
    assert!(l[3].trim().starts_with("3 take3") && l[3].contains("matched +14 dB"), "{}", l[3]);
    assert!(o.out.contains("Nothing heard changed"), "{}", o.out);
    // what plays is the same song: same file, same gain
    assert_eq!(clip_gain(&e, &p), 0.0);
    assert!(e.song(&p).contains("\"gainDb\": 0"), "{hear_before}");
    assert!(std::path::Path::new(&p).join("Audio Files").join("take2.wav").exists());
}

// OFR-2
#[test]
fn no_match_leaves_levels_unmatched() {
    let (e, p, clip) = fixture("ofr2");
    let o = e.must(&["offer", &p, &clip, &e.path("take2.wav"), "--no-match"]);
    assert!(!o.out.contains("matched"), "{}", o.out);
}

// OFR-3
#[test]
fn name_and_why_go_to_the_options_in_order_and_the_default_name_is_the_file_name() {
    let (e, p, clip) = fixture("ofr3");
    let o = e.must(&["offer", &p, &clip, &e.path("take2.wav"), &e.path("take3.wav"), "--name", "soft", "--name", "loud", "--why", "one", "--why", "two"]);
    let l = lines(&o);
    assert!(l[2].contains("soft") && l[2].contains("one"), "{}", l[2]);
    assert!(l[3].contains("loud") && l[3].contains("two"), "{}", l[3]);
    let o = e.must(&["offer", &p, &clip, &e.path("take2.wav")]);
    assert!(o.out.contains("take2"), "{}", o.out);
}

// OFR-4
#[test]
fn cut_offers_seconds_of_a_file_named_by_its_stretch_and_a_malformed_value_fails() {
    let (e, p, clip) = fixture("ofr4");
    let o = e.must(&["offer", &p, &clip, "--cut", &format!("{}@1-3", e.path("take3.wav"))]);
    assert!(o.out.contains("take3 1-3 s"), "{}", o.out);
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, &clip, "--cut", &e.path("take3.wav")]);
    assert!(!o.ok(), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-4
#[ignore = "gap OFR-4 (G20): --cut past the file's end is accepted (1-99 s of an 8 s file)"]
#[test]
fn cut_past_the_end_of_the_file_is_refused() {
    let (e, p, clip) = fixture("ofr4b");
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, &clip, "--cut", &format!("{}@1-99", e.path("take3.wav"))]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-4
#[ignore = "gap OFR-4 (G4): a malformed --cut exits 1, not 2"]
#[test]
fn a_malformed_cut_is_a_usage_error() {
    let (e, p, clip) = fixture("ofr4c");
    assert_eq!(e.run(&["offer", &p, &clip, "--cut", &e.path("take3.wav")]).code, 2);
}

// OFR-5
#[test]
fn more_than_8_options_are_refused_and_nothing_is_saved() {
    let (e, p, clip) = fixture("ofr5");
    let eight: Vec<String> = (1..=8).map(|i| { let n = format!("n{i}.wav"); e.wav(&n, 0.25, 0.5) }).collect();
    let mut a = vec!["offer", p.as_str(), clip.as_str()];
    a.extend(eight.iter().map(|s| s.as_str()));
    let o = e.must(&a);
    assert!(o.out.starts_with("take1: 9 sounds"), "{}", o.out);
    let extra = e.wav("n9.wav", 0.25, 0.5);
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, &clip, &extra]);
    assert_eq!(o.code, 1);
    assert!(o.all().contains("at most 8 sounds to try a place"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-6
#[test]
fn replace_drops_every_option_except_original_and_the_one_playing() {
    let (e, p, clip) = fixture("ofr6");
    e.must(&["offer", &p, &clip, &e.path("take2.wav"), &e.path("take3.wav"), "--name", "a", "--name", "b"]);
    e.must(&["offer", &p, &clip, "--keep", "a"]);
    let n = e.wav("n1.wav", 0.25, 0.5);
    let o = e.must(&["offer", &p, &clip, &n, "--name", "c", "--replace"]);
    let l = lines(&o);
    assert_eq!(l[0], "take1: 3 sounds", "{}", o.out);
    assert!(l[1].contains("Original") && l[2].contains(" a ") && l[2].contains("plays now"), "{}", o.out);
    assert!(l[3].contains(" c"), "{}", o.out);
}

// OFR-7
#[test]
fn bars_are_kept_and_a_malformed_range_is_refused() {
    let (e, p, clip) = fixture("ofr7");
    assert!(e.run(&["offer", &p, &clip, &e.path("take2.wav"), "--bars", "17-24"]).ok());
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, &clip, &e.path("take3.wav"), "--bars", "x-y"]);
    assert!(!o.ok() && o.all().contains("--bars <from>-<to>, like 17-24"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-7
#[ignore = "gap OFR-7 (G4): a malformed --bars exits 1, not 2"]
#[test]
fn a_malformed_bars_range_is_a_usage_error() {
    let (e, p, clip) = fixture("ofr7b");
    assert_eq!(e.run(&["offer", &p, &clip, &e.path("take2.wav"), "--bars", "x-y"]).code, 2);
}

// OFR-8
#[test]
fn list_prints_the_options_and_which_plays_now_and_says_when_there_are_none() {
    let (e, p, clip) = fixture("ofr8");
    let before = e.bytes(&p);
    let o = e.must(&["offer", &p, &clip, "--list"]);
    assert!(o.out.contains("no sounds to try"), "{}", o.out);
    e.must(&["offer", &p, &clip, &e.path("take2.wav")]);
    let before2 = e.bytes(&p);
    let o = e.must(&["offer", &p, &clip, "--list"]);
    assert!(o.out.contains("1 Original  (plays now)") && o.out.contains("2 take2"), "{}", o.out);
    assert_eq!(e.bytes(&p), before2, "a read");
    let _ = before;
}

// OFR-9
#[test]
fn keep_makes_an_option_play_with_the_gain_that_keeps_its_loudness_and_original_goes_back() {
    let (e, p, clip) = fixture("ofr9");
    e.must(&["offer", &p, &clip, &e.path("take2.wav"), &e.path("take3.wav")]);
    let o = e.must(&["offer", &p, &clip, "--keep", "take3"]);
    assert_eq!(o.out.trim(), "take1: take3 plays now");
    let g = clip_gain(&e, &p);
    assert!((g - 14.0).abs() < 0.1, "{g}");
    assert!(e.history(&p).contains("you: offer"), "{}", e.history(&p));
    let o = e.must(&["offer", &p, &clip, "--keep", "original"]);
    assert_eq!(o.out.trim(), "take1: Original plays now");
    assert_eq!(clip_gain(&e, &p), 0.0);
    e.must(&["offer", &p, &clip, "--keep", "2"]);
    assert!((clip_gain(&e, &p) - 6.0).abs() < 0.1);
}

// OFR-9, OFR-13
#[test]
fn keep_of_an_unknown_option_names_the_ones_there_and_saves_nothing() {
    let (e, p, clip) = fixture("ofr9b");
    e.must(&["offer", &p, &clip, &e.path("take2.wav")]);
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, &clip, "--keep", "zzz"]);
    assert!(!o.ok());
    assert!(o.all().contains("no sound \"zzz\"; 1 Original, 2 take2"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-9, OFR-13
#[ignore = "gap OFR-9 (G5): offer --keep of an unknown option and offer of no place exit 1, not 3"]
#[test]
fn offer_not_found_errors_exit_3() {
    let (e, p, clip) = fixture("ofr9c");
    e.must(&["offer", &p, &clip, &e.path("take2.wav")]);
    assert_eq!(e.run(&["offer", &p, &clip, "--keep", "zzz"]).code, 3);
    assert_eq!(e.run(&["offer", &p, "#nonexist", &e.path("take2.wav")]).code, 3);
    assert_eq!(e.run(&["offer", &p, "nope", &e.path("take2.wav")]).code, 3);
}

// OFR-10
#[test]
fn clear_removes_the_options_and_what_plays_stays() {
    let (e, p, clip) = fixture("ofr10");
    e.must(&["offer", &p, &clip, &e.path("take3.wav")]);
    e.must(&["offer", &p, &clip, "--keep", "take3"]);
    let o = e.must(&["offer", &p, &clip, "--clear"]);
    assert_eq!(o.out.trim(), "take1: sounds to try cleared (what plays stays)");
    assert!(e.must(&["offer", &p, &clip, "--list"]).out.contains("no sounds to try"));
    assert!((clip_gain(&e, &p) - 14.0).abs() < 0.1, "what plays stays");
}

// OFR-10
#[ignore = "gap OFR-10 (G21): --clear with nothing offered still saves and says cleared"]
#[test]
fn clear_with_nothing_to_clear_fails_as_nothing_changed() {
    let (e, p, clip) = fixture("ofr10b");
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, &clip, "--clear"]);
    assert_eq!(o.code, 1, "{}", o.all());
    assert!(o.all().contains("nothing changed"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-11
#[test]
fn plug_in_settings_are_offered_with_state_and_kept_in_the_project_and_files_are_refused() {
    let (e, p, _) = fixture("ofr11");
    e.must(&["fx", &p, "Audio 1", "add", GAIN]);
    let s1 = e.write("s1.state", "{\"a\":1}");
    let s2 = e.write("s2.state", "{\"a\":2}");
    let o = e.must(&["offer", &p, "Audio 1/1", "--state", &s1, "--state", &s2, "--name", "low", "--name", "high"]);
    assert!(o.out.starts_with("Audio 1 Test Gain: 2 sounds"), "{}", o.out);
    let l = e.must(&["offer", &p, "Audio 1/1", "--list"]);
    assert!(l.out.contains("1 low") && l.out.contains("2 high"), "{}", l.out);
    let k = e.must(&["offer", &p, "Audio 1/1", "--keep", "high"]);
    assert_eq!(k.out.trim(), "Audio 1 Test Gain: high plays now");
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, "Audio 1/1", &e.path("take2.wav")]);
    assert!(!o.ok() && o.all().contains("is a plug-in: offer its settings with --patch, --preset, --state or --now, not files"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-12
#[test]
fn a_midi_clip_takes_no_audio() {
    let (e, p, _) = fixture("ofr12");
    e.must(&["midi-track", &p, "Keys"]);
    let m = e.must(&["midi", &p, "Keys", "--at", "2", "--bars", "1", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#]);
    let clip = format!("#{}", m.out.split('#').nth(1).unwrap().split_whitespace().next().unwrap());
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, &clip, &e.path("take2.wav")]);
    assert!(!o.ok() && o.all().contains("is a MIDI clip: offer sounds for its instrument"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-12
#[ignore = "gap NEW: offer of audio to a MIDI clip exits 1, not 2"]
#[test]
fn a_midi_clip_offer_is_a_usage_error() {
    let (e, p, _) = fixture("ofr12b");
    e.must(&["midi-track", &p, "Keys"]);
    let m = e.must(&["midi", &p, "Keys", "--at", "2", "--bars", "1", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#]);
    let clip = format!("#{}", m.out.split('#').nth(1).unwrap().split_whitespace().next().unwrap());
    assert_eq!(e.run(&["offer", &p, &clip, &e.path("take2.wav")]).code, 2);
}

// OFR-13
#[test]
fn a_missing_file_exits_3_and_no_place_or_no_sounds_fail_with_nothing_saved() {
    let (e, p, clip) = fixture("ofr13");
    let before = e.bytes(&p);
    let o = e.run(&["offer", &p, &clip, &e.path("missing.wav")]);
    assert_eq!(o.code, 3);
    assert!(o.all().contains("no file"), "{}", o.all());
    let o = e.run(&["offer", &p, "nope", &e.path("take2.wav")]);
    assert!(!o.ok() && o.all().contains("offer: no place \"nope\""), "{}", o.all());
    let o = e.run(&["offer", &p, &clip]);
    assert!(!o.ok() && o.all().contains("which sounds?"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
}

// OFR-13
#[ignore = "gap OFR-13 (G4): offer with no sounds exits 1, not 2"]
#[test]
fn offer_with_no_sounds_is_a_usage_error() {
    let (e, p, clip) = fixture("ofr13b");
    assert_eq!(e.run(&["offer", &p, &clip]).code, 2);
}

// OFR-14
#[ignore = "gap OFR-14 (G19): offer --dry-run copies new files into Audio Files and doesn't list the options as changes"]
#[test]
fn offer_dry_run_copies_no_file_and_lists_the_new_options() {
    let (e, p, clip) = fixture("ofr14");
    let files = |e: &Env, p: &str| -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(std::path::Path::new(p).join("Audio Files")).unwrap().map(|x| x.unwrap().file_name().to_string_lossy().to_string()).collect();
        v.sort();
        let _ = e;
        v
    };
    let before_files = files(&e, &p);
    let before = e.bytes(&p);
    let o = e.must(&["--json", "offer", &p, &clip, &e.path("take2.wav"), "--dry-run"]);
    assert_eq!(files(&e, &p), before_files);
    assert_eq!(e.bytes(&p), before);
    assert!(o.changes().iter().any(|c| c.contains("take2")), "{:?}", o.changes());
}

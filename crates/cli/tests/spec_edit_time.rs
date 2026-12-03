//! Spec "edit" part 2 (crates/cli/spec/edit.md): time, tempo, section, scene, warp.
mod spec_edit_support;
use serde_json::Value;
use spec_edit_support::*;

fn pos(s: &str) -> i64 {
    let p: Vec<i64> = s.split('.').map(|x| x.parse().unwrap()).collect();
    ((p[0] - 1) * 4 + p.get(1).map_or(0, |b| b - 1)) * 4 + p.get(2).map_or(0, |s| s - 1)
}
fn assert_no_overlap(clips: &[Value]) {
    let mut v: Vec<(i64, i64)> = clips.iter().map(|c| (pos(c["at"].as_str().unwrap()), pos(c["to"].as_str().unwrap()))).collect();
    v.sort();
    for w in v.windows(2) { assert!(w[0].1 <= w[1].0, "clips overlap: {clips:?}"); }
}
/// A second WAV with other bytes.
fn other(e: &Env, name: &str) -> String { e.wav(name, 48000, &sine(48000, 8.0, 330.0, 0.5)) }
/// Track "a" with an 8 s (4 bar) clip at bar 1; returns its id.
fn a_clip(e: &Env) -> String {
    let w = e.sine("a.wav", 48000, 8.0);
    e.import(&w)
}
fn section_lines(e: &Env) -> Vec<String> { e.go("section", &["list"]).out.lines().map(|s| s.to_string()).collect() }
fn auto_line(e: &Env, track: &str) -> String { e.go("auto", &[track]).out.trim().to_string() }

// ---------- time ----------

fn time_setup(e: &Env) {
    // A: 1-5 with automation; B: one bar at 6; sections at 1 and 4; a comment at 4.
    let a = e.sine("a.wav", 48000, 8.0);
    e.import_at(&a, "new", "1");
    let b = e.wav("b.wav", 48000, &sine(48000, 2.0, 220.0, 0.5));
    e.import_at(&b, "new", "6");
    e.go("auto", &["a", "vol", "1=0", "4=-3", "6=-6"]);
    e.go("section", &["1", "Intro"]);
    e.go("section", &["4", "Verse"]);
    e.go("comment", &["a note", "--track", "a", "--at", "4"]);
}
// TIME-1
#[test]
fn time_insert_bars_moves_everything_from_there_and_splits_a_clip_across_it() {
    let e = Env::new("time1");
    time_setup(&e);
    let r = e.go("time", &["insert", "--at", "3", "--bars", "2"]);
    assert!(r.out.contains("inserted 2 bars at 3.1.1"), "{}", r.out);
    let a = e.clips("a");
    assert_eq!(a.len(), 2, "{a:?}");
    assert_eq!(span(&a[0]), ("1.1.1".into(), "3.1.1".into()));
    assert_eq!(a[1]["at"], "5.1.1");
    assert_eq!(e.clips("b")[0]["at"], "8.1.1");
    let al = auto_line(&e, "a");
    assert!(al.contains("1.1.1=0") && al.contains("6.1.1=-3") && al.contains("8.1.1=-6"), "{al}");
    let s = section_lines(&e).join("\n");
    assert!(s.contains("Intro  bars 1.1.1-6.1.1") && s.contains("Verse  bars 6.1.1"), "{s}");
    let c = e.go("comments", &[]).json();
    assert_eq!(c[0]["where"]["from"], "6.1.1");
}
// TIME-2
#[test]
fn time_insert_seconds_inserts_that_much_time() {
    let e = Env::new("time2");
    a_clip(&e);
    let r = e.go("time", &["insert", "--at", "2.3", "--seconds", "1"]);
    assert!(r.out.contains("inserted 1 s at 2.3.1"), "{}", r.out);
    let c = e.clips("a");
    assert_eq!(c.len(), 2);
    assert_eq!(c[1]["at"], "3.1.1", "1 s is two beats: beat 3 of bar 2 plus 2 beats");
}
// TIME-3
#[test]
fn time_delete_takes_a_range_out_and_moves_later_material_earlier() {
    let e = Env::new("time3");
    time_setup(&e);
    let r = e.go("time", &["delete", "--from", "3", "--to", "5"]);
    assert!(r.out.contains("deleted 3.1.1 to 5.1.1"), "{}", r.out);
    let a = e.clips("a");
    assert_eq!(a.len(), 1);
    assert_eq!(span(&a[0]), ("1.1.1".into(), "3.1.1".into()));
    assert_eq!(e.clips("b")[0]["at"], "4.1.1");
    let al = auto_line(&e, "a");
    assert!(al.contains("1.1.1=0") && al.contains("4.1.1=-6") && !al.contains("=-3"), "automation in the range goes, later moves: {al}");
    let s = section_lines(&e).join("\n");
    assert!(s.contains("Verse  bars 3.1.1"), "a section starting inside moves to the start: {s}");
}
// TIME-4
#[test]
#[ignore = "gap TIME-4: time insert/delete leave tempo and signature changes where they were"]
fn tempo_changes_after_the_point_move_with_the_time() {
    let e = Env::new("time4");
    a_clip(&e);
    e.go("tempo", &["7=140"]);
    e.go("time", &["insert", "--at", "3", "--bars", "2"]);
    let l = e.go("tempo", &[]).out;
    assert!(l.contains("9.1.1: 140 BPM"), "{l}");
}
// TIME-5
#[test]
#[ignore = "gap COM-8: time without --bars/--seconds, with --to before --from or another verb exits 1, not 2"]
fn time_with_missing_or_bad_arguments_is_a_usage_error() {
    let e = Env::new("time5");
    a_clip(&e);
    assert_eq!(e.t("time", &["insert", "--at", "3"]).code, 2);
    assert_eq!(e.t("time", &["delete", "--from", "4", "--to", "3"]).code, 2);
    assert_eq!(e.t("time", &["foo"]).code, 2);
}
// TIME-5
#[test]
fn time_with_missing_or_bad_arguments_changes_nothing() {
    let e = Env::new("time5s");
    a_clip(&e);
    let before = e.bytes();
    assert!(!e.t("time", &["insert", "--at", "3"]).ok());
    assert!(!e.t("time", &["delete", "--from", "4", "--to", "3"]).ok());
    assert!(!e.t("time", &["foo"]).ok());
    assert_eq!(before, e.bytes());
}
// TIME-6
#[test]
fn time_inside_a_section_locked_from_claude_exits_four() {
    let e = Env::new("time6");
    a_clip(&e);
    e.go("section", &["1", "Intro"]);
    e.go("section", &["3", "Verse"]);
    e.go("section", &["Intro", "lock"]);
    let before = e.bytes();
    assert_eq!(e.t("time", &["delete", "--from", "1", "--to", "2"]).code, 4);
    assert_eq!(before, e.bytes());
}

// ---------- tempo ----------

// TEMPO-1
#[test]
fn tempo_sets_bar_ones_tempo_and_keeps_decimals_as_typed() {
    let e = Env::new("tempo1");
    assert!(e.go("tempo", &["100"]).out.contains("100 BPM"));
    assert!(e.go("tempo", &[]).out.starts_with("bar 1: 100 BPM, 4/4"));
    assert!(e.go("tempo", &["99.5"]).out.contains("99.5 BPM"));
    assert!(e.go("tempo", &[]).out.starts_with("bar 1: 99.5 BPM, 4/4"));
}
// TEMPO-2
#[test]
#[ignore = "gap TEMPO-2: tempo 0 sets 20 BPM and 2000 sets 999 without a word"]
fn a_tempo_outside_20_to_999_is_refused_not_clamped() {
    let e = Env::new("tempo2");
    for bad in ["0", "19", "1000", "2000"] {
        let r = e.t("tempo", &[bad]);
        assert_eq!(r.code, 2, "{bad}: {}", r.all());
        assert!(r.all().contains("20") && r.all().contains("999"), "{}", r.all());
    }
    assert!(e.go("tempo", &[]).out.starts_with("bar 1: 120 BPM"));
}
// TEMPO-3
#[test]
fn tempo_with_no_values_lists_the_map_and_writes_nothing() {
    let e = Env::new("tempo3");
    e.go("tempo", &["7=140", "9=~90", "--sig", "5=3/4"]);
    let before = e.bytes();
    let b0 = e.backups();
    let l = e.go("tempo", &[]).out;
    assert_eq!(l.lines().collect::<Vec<_>>(), vec!["bar 1: 120 BPM, 4/4", "7.1.1: 140 BPM", "9.1.1: ramps to 90 BPM", "bar 5: 3/4"], "{l}");
    assert_eq!(before, e.bytes());
    assert_eq!(e.backups(), b0);
}
// TEMPO-4
#[test]
fn tempo_steps_ramps_replacements_and_bar_one_in_one_run() {
    let e = Env::new("tempo4");
    e.go("tempo", &["1=100", "7=140", "9=~90"]);
    let l = e.go("tempo", &[]).out;
    assert!(l.contains("bar 1: 100 BPM") && l.contains("7.1.1: 140 BPM") && l.contains("9.1.1: ramps to 90 BPM"), "{l}");
    e.go("tempo", &["7=150"]);
    let l = e.go("tempo", &[]).out;
    assert!(l.contains("7.1.1: 150 BPM") && !l.contains("140"), "a change at a bar that has one replaces it: {l}");
    assert_eq!(l.lines().filter(|x| x.starts_with("7.1.1")).count(), 1);
}
// TEMPO-5
#[test]
fn signatures_go_on_whole_bars_and_bar_one_changes_the_projects() {
    let e = Env::new("tempo5");
    e.go("tempo", &["--sig", "5=7/8,9=4/4"]);
    let l = e.go("tempo", &[]).out;
    assert!(l.contains("bar 5: 7/8") && l.contains("bar 9: 4/4"), "{l}");
    e.go("tempo", &["--sig", "1=3/4"]);
    assert!(e.go("tempo", &[]).out.starts_with("bar 1: 120 BPM, 3/4"));
    assert!(!e.t("tempo", &["--sig", "5=7/3"]).ok(), "a denominator must be 1, 2, 4, 8, 16 or 32");
}
// TEMPO-5
#[test]
fn in_one_run_signatures_go_in_before_tempo_points() {
    let e = Env::new("tempo5o");
    e.go("tempo", &["7=150", "--sig", "5=3/4"]);
    let l = e.go("tempo", &[]).out;
    assert!(l.contains("7.1.1: 150 BPM"), "{l}");
}
// TEMPO-6
#[test]
#[ignore = "gap TEMPO-6: after --sig 5=7/8 a change set as 9=140 sits at 9.4.1, not on bar 9"]
fn a_tempo_change_stays_on_its_bar_line_when_a_signature_change_comes_before_it() {
    let e = Env::new("tempo6");
    e.go("tempo", &["9=140"]);
    e.go("tempo", &["--sig", "5=7/8"]);
    let l = e.go("tempo", &[]).out;
    assert!(l.contains("9.1.1: 140 BPM"), "{l}");
}
// TEMPO-7
#[test]
fn tempo_clear_removes_every_change_but_keeps_bar_one_and_new_values_follow() {
    let e = Env::new("tempo7");
    e.go("tempo", &["100"]);
    e.go("tempo", &["7=140", "--sig", "5=3/4"]);
    e.go("tempo", &["--clear"]);
    assert_eq!(e.go("tempo", &[]).out.trim(), "bar 1: 100 BPM, 4/4");
    e.go("tempo", &["11=90", "--clear"]);
    let l = e.go("tempo", &[]).out;
    assert!(l.contains("bar 1: 100 BPM") && l.contains("11.1.1: 90 BPM"), "{l}");
}
// TEMPO-7
#[test]
#[ignore = "gap NEW: `tempo --clear 11=90` takes the point as the flag's value and says nothing changed (`11=90 --clear` works)"]
fn tempo_clear_before_a_new_point_still_sets_the_point() {
    let e = Env::new("tempo7b");
    e.go("tempo", &["--clear", "11=90"]);
    assert!(e.go("tempo", &[]).out.contains("11.1.1: 90 BPM"));
}
// TEMPO-8, WARP-6
#[test]
fn a_tempo_change_keeps_an_unwarped_clips_seconds_and_a_warped_clips_bars() {
    let e = Env::new("tempo8");
    let w = e.sine("a.wav", 48000, 8.0);
    let u = e.import_at(&w, "new", "2");
    let o = other(&e, "b.wav");
    let wp = e.import_at(&o, "new", "2");
    e.go("warp", &[&hash(&wp), "on", "--bpm", "120"]);
    assert_eq!(span(&e.clips("a")[0]), ("2.1.1".into(), "6.1.1".into()));
    e.go("tempo", &["60"]);
    let un = e.clips("a").into_iter().find(|c| c["id"] == u.as_str()).unwrap();
    assert_eq!(span(&un), ("2.1.1".into(), "4.1.1".into()), "unwarped keeps its 8 seconds: 2 bars at 60 BPM");
    let wc = e.clips("b").into_iter().find(|c| c["id"] == wp.as_str()).unwrap();
    assert_eq!(span(&wc), ("2.1.1".into(), "6.1.1".into()), "warped keeps its bars");
}
// TEMPO-9
#[test]
fn a_malformed_tempo_point_or_signature_is_refused_with_the_form() {
    let e = Env::new("tempo9");
    let before = e.bytes();
    let r = e.t("tempo", &["5=abc"]);
    assert!(!r.ok() && r.all().contains("\"5=abc\": <bar>=<bpm>"), "{}", r.all());
    assert!(!e.t("tempo", &["--sig", "x"]).ok());
    assert_eq!(before, e.bytes());
}
// TEMPO-9
#[test]
#[ignore = "gap COM-8: malformed tempo points exit 1, not 2"]
fn a_malformed_tempo_point_is_a_usage_error() {
    let e = Env::new("tempo9u");
    assert_eq!(e.t("tempo", &["5=abc"]).code, 2);
    assert_eq!(e.t("tempo", &["--sig", "x"]).code, 2);
}

// ---------- section ----------

/// Clips 1-5 on a and 5-9 on b; sections Intro 1, Verse 3, Chorus 5.
fn sections(e: &Env) {
    let a = e.sine("a.wav", 48000, 8.0);
    e.import_at(&a, "new", "1");
    let b = other(e, "b.wav");
    e.import_at(&b, "new", "5");
    e.go("section", &["1", "Intro"]);
    e.go("section", &["3", "Verse"]);
    e.go("section", &["5", "Chorus"]);
}
// SEC-1
#[test]
fn section_adds_one_with_a_note_after_the_at_sign_or_the_name_section() {
    let e = Env::new("sec1");
    a_clip(&e);
    let r = e.go("section", &["1", "Verse @dark, sparse"]);
    assert!(r.out.contains("at 1"), "{}", r.out);
    let l = e.go("section", &["list"]).out;
    assert!(l.contains("1 Verse  bars 1.1.1") && l.contains("@dark, sparse"), "{l}");
    e.go("section", &["3"]);
    assert!(e.go("section", &["list"]).out.contains("2 Section  bars 3.1.1"), "no name is Section");
}
// SEC-1
#[test]
#[ignore = "gap NEW: a section added with no name prints `section  at 3` (empty name) instead of `section Section at 3`"]
fn a_section_with_no_name_prints_section_as_its_name() {
    let e = Env::new("sec1n");
    a_clip(&e);
    assert!(e.go("section", &["3"]).out.contains("section Section at 3"));
}
// SEC-2
#[test]
fn section_list_shows_ranges_notes_locks_and_no_sections_when_there_are_none() {
    let e = Env::new("sec2");
    assert_eq!(e.go("section", &[]).out.trim(), "no sections");
    sections(&e);
    e.go("section", &["Verse", "note", "brighter"]);
    e.go("section", &["Chorus", "lock"]);
    let before = e.bytes();
    let l = e.go("section", &[]).out;
    assert!(l.contains("1 Intro  bars 1.1.1-3.1.1"), "{l}");
    assert!(l.contains("2 Verse  bars 3.1.1-5.1.1") && l.contains("@brighter"), "{l}");
    assert!(l.contains("3 Chorus  bars 5.1.1-9.1.1") && l.contains("(locked from Claude)"), "the last ends where the audio does: {l}");
    assert_eq!(before, e.bytes());
    assert_eq!(e.go("section", &["list"]).out, l);
}
// SEC-3
#[test]
fn sections_are_named_by_name_without_case_or_by_number_and_unknown_ones_fail() {
    let e = Env::new("sec3");
    sections(&e);
    assert!(e.go("section", &["verse", "note", "x"]).out.contains("Verse @x"));
    assert!(e.go("section", &["2", "note", "y"]).out.contains("Verse @y"));
    let r = e.t("section", &["Nobody", "note", "x"]);
    assert_eq!(r.code, 3);
    assert!(r.all().contains("no section Nobody; there are: 1 Intro, 2 Verse, 3 Chorus"), "{}", r.all());
}
// SEC-4
#[test]
fn section_note_sets_and_clears_the_note() {
    let e = Env::new("sec4");
    sections(&e);
    assert!(e.go("section", &["Verse", "note", "brighter"]).out.contains("Verse @brighter"));
    assert!(e.go("section", &["Verse", "note"]).out.contains("Verse: no note"));
    assert!(!e.go("section", &["list"]).out.contains("@"));
}
// SEC-5
#[test]
fn section_lock_locks_from_claude_and_unlock_is_refused() {
    let e = Env::new("sec5");
    sections(&e);
    assert!(e.go("section", &["Verse", "lock"]).out.contains("Verse is locked from Claude"));
    let u = e.t("section", &["Verse", "unlock"]);
    assert_eq!(u.code, 4, "{}", u.all());
    assert!(e.go("section", &["list"]).out.contains("(locked from Claude)"));
}
// SEC-6, SEC-11
#[test]
fn duplicate_puts_a_copy_after_the_section_and_moves_later_material() {
    let e = Env::new("sec6");
    sections(&e);
    e.go("section", &["Verse", "note", "dark"]);
    let r = e.go("section", &["Verse", "duplicate"]);
    assert_eq!(r.out.lines().next().unwrap(), "duplicated Verse");
    assert_eq!(r.out.lines().skip(1).collect::<Vec<_>>(), vec!["1 Intro  bar 1.1.1", "2 Verse  bar 3.1.1", "3 Verse  bar 5.1.1", "4 Chorus  bar 7.1.1"], "{}", r.out);
    assert_eq!(e.clips("b")[0]["at"], "7.1.1");
    let a = e.clips("a");
    assert!(a.iter().any(|c| c["at"] == "5.1.1"), "the copy of Verse's audio: {a:?}");
    assert!(e.go("section", &["list"]).out.matches("@dark").count() == 2, "the copy has the note too");
}
// SEC-7, SEC-11
#[test]
fn delete_takes_the_sections_time_out_of_the_whole_project() {
    let e = Env::new("sec7");
    sections(&e);
    let r = e.go("section", &["Verse", "delete"]);
    assert!(r.out.starts_with("deleted Verse"), "{}", r.out);
    assert_eq!(e.clips("b")[0]["at"], "3.1.1");
    assert_eq!(e.go("section", &["list"]).out.lines().count(), 2);
    assert!(e.go("section", &["list"]).out.contains("2 Chorus  bars 3.1.1"));
}
// SEC-8, SEC-9
#[test]
fn move_and_copy_go_before_a_section_at_a_bar_or_to_the_end() {
    let e = Env::new("sec8");
    sections(&e);
    let m = e.go("section", &["Chorus", "move", "--to", "2"]);
    assert!(m.out.starts_with("moved Chorus"), "{}", m.out);
    let names: Vec<String> = section_lines(&e).iter().map(|l| l.split_whitespace().nth(1).unwrap().to_string()).collect();
    assert_eq!(names, vec!["Intro", "Chorus", "Verse"], "--to 2 is section 2 with 3 sections");
    let c = e.go("section", &["Intro", "copy", "--to", "end"]);
    assert!(c.out.starts_with("copied Intro"), "{}", c.out);
    let l = section_lines(&e);
    assert_eq!(l.len(), 4, "the original stays: {l:?}");
    assert!(l[3].contains("Intro"));
    let b = e.go("section", &["Verse", "copy", "--to", "20"]);
    assert!(b.out.contains("copied Verse"), "a number past the count of sections is a bar: {}", b.out);
    assert!(section_lines(&e).iter().any(|l| l.contains("Verse  bars 20.1.1")), "{:?}", section_lines(&e));
}
// SEC-8
#[test]
fn move_into_itself_or_without_to_is_refused() {
    let e = Env::new("sec8b");
    sections(&e);
    let before = e.bytes();
    let r = e.t("section", &["Verse", "move", "--to", "4"]);
    assert!(!r.ok() && r.all().contains("--to is inside Verse"), "{}", r.all());
    assert!(!e.t("section", &["Verse", "move"]).ok());
    assert_eq!(before, e.bytes());
}
// SEC-8
#[test]
#[ignore = "gap COM-8: section move without --to exits 1, not 2"]
fn move_without_to_is_a_usage_error() {
    let e = Env::new("sec8u");
    sections(&e);
    assert_eq!(e.t("section", &["Verse", "move"]).code, 2);
}
// SEC-9
#[test]
#[ignore = "gap SEC-9: section C move --to 1 when C is section 1 rewrites its clips (new ids) and exits 0"]
fn moving_a_section_to_where_it_is_changes_nothing() {
    let e = Env::new("sec9");
    let a = e.sine("a.wav", 48000, 8.0);
    e.import_at(&a, "new", "1");
    e.go("section", &["1", "C"]);
    e.go("section", &["3", "A"]);
    let before = e.bytes();
    let r = e.t("section", &["C", "move", "--to", "1"]);
    assert_eq!(r.code, 1, "{}", r.all());
    assert_eq!(before, e.bytes());
}
// SEC-10
#[test]
#[ignore = "gap SEC-10: duplicate adds no edge points, so the copy's curve and the curve round it change"]
fn duplicate_keeps_automations_shape_in_the_copy() {
    let e = Env::new("sec10");
    let a = e.sine("a.wav", 48000, 8.0);
    e.import(&a);
    e.go("section", &["1", "Intro"]);
    e.go("section", &["3", "Verse"]);
    e.go("section", &["5", "End"]);
    e.go("auto", &["a", "vol", "2=-3", "6=-9"]);
    e.go("section", &["Verse", "duplicate"]);
    let l = auto_line(&e, "a");
    assert!(l.contains("3.1.1=-4.5") && l.contains("5.1.1=-7.5"), "the original's edges: {l}");
    assert!(l.contains("7.1.1=-7.5"), "the material after keeps its own curve: {l}");
}

// ---------- scene ----------

/// Clip 1-5 on "Audio 1", a MIDI track Keys with a 4 bar clip, sections Intro 1 and Verse 3.
fn scene_setup(e: &Env) -> String {
    let w = e.sine("a.wav", 48000, 8.0);
    let id = e.import_at(&w, "Audio 1", "1");
    e.go("midi-track", &["Keys"]);
    e.go("midi", &["Keys", "--at", "1", "--bars", "4", "--notes", r#"[{"pitch":"C3","at":0,"length":1}]"#, "--name", "Riff"]);
    e.go("section", &["1", "Intro"]);
    e.go("section", &["3", "Verse"]);
    id
}
fn scenes(e: &Env) -> Vec<Value> { e.go("scene", &["list", "--json"]).json()["result"].as_array().unwrap().clone() }
// SCENE-1
#[test]
fn scene_list_says_no_scenes_or_lists_slots_and_empty_scenes() {
    let e = Env::new("scene1");
    assert_eq!(e.go("scene", &[]).out.trim(), "no scenes");
    assert_eq!(e.go("scene", &["list"]).out.trim(), "no scenes");
    scene_setup(&e);
    e.go("scene", &["add", "Empty"]);
    e.go("scene", &["from-sections"]);
    let before = e.bytes();
    let l = e.go("scene", &["list"]).out;
    assert!(l.contains("1 Empty  (empty)"), "{l}");
    assert!(l.contains("2 Intro  Audio 1: a #") && l.contains(" · Keys: Riff #"), "{l}");
    let j = scenes(&e);
    assert_eq!(j[1]["name"], "Intro");
    assert_eq!(j[1]["slots"][0]["track"], "Audio 1");
    assert!(j[1]["slots"][0]["clip"].is_string() && j[1]["slots"][0]["name"] == "a");
    assert_eq!(before, e.bytes());
}
// SCENE-2
#[test]
fn from_sections_adds_a_scene_per_section_after_the_existing_ones() {
    let e = Env::new("scene2");
    scene_setup(&e);
    e.go("scene", &["add", "X"]);
    let r = e.go("scene", &["from-sections"]);
    assert!(r.out.starts_with("made 2 scene"), "{}", r.out);
    let j = scenes(&e);
    assert_eq!(j.iter().map(|s| s["name"].as_str().unwrap()).collect::<Vec<_>>(), vec!["X", "Intro", "Verse"]);
    for s in &j[1..] { assert_eq!(s["slots"].as_array().unwrap().len(), 2, "an audio and a MIDI slot: {s}"); }
}
// SCENE-3
#[test]
fn scenes_are_added_at_a_place_renamed_and_deleted_by_name_or_number() {
    let e = Env::new("scene3");
    assert!(e.go("scene", &["add", "Drop"]).out.contains("scene Drop added (1)"));
    e.go("scene", &["add", "First", "--at", "1"]);
    let n: Vec<String> = scenes(&e).iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(n, vec!["First", "Drop"]);
    e.go("scene", &["rename", "drop", "Chorus"]);
    assert_eq!(scenes(&e)[1]["name"], "Chorus");
    e.go("scene", &["delete", "1"]);
    assert_eq!(scenes(&e).len(), 1);
    e.go("scene", &["delete", "CHORUS"]);
    assert_eq!(e.go("scene", &[]).out.trim(), "no scenes");
}
// SCENE-4
#[test]
fn a_slot_takes_a_copy_of_a_clip_and_replaces_what_was_there() {
    let e = Env::new("scene4");
    let id = scene_setup(&e);
    e.go("scene", &["add", "X"]);
    let r = e.go("scene", &["X", "--track", "Audio 1", "--clip", &hash(&id)]);
    assert!(r.out.contains("Audio 1 in X: a #"), "{}", r.out);
    let first = scenes(&e)[0]["slots"][0]["clip"].as_str().unwrap().to_string();
    assert_ne!(first, id, "a copy");
    e.go("scene", &["X", "--track", "Audio 1", "--clip", &hash(&id), "--loop", "off"]);
    let s = scenes(&e);
    assert_eq!(s[0]["slots"].as_array().unwrap().len(), 1, "replaced, not added");
    assert_eq!(e.clips("Audio 1").len(), 1, "the arrangement clip stays");
}
// SCENE-4
#[test]
fn a_slot_refuses_audio_on_a_midi_track_and_midi_on_an_audio_track() {
    let e = Env::new("scene4k");
    let id = scene_setup(&e);
    let midi = e.clips("Keys")[0]["id"].as_str().unwrap().to_string();
    e.go("scene", &["add", "X"]);
    let r = e.t("scene", &["X", "--track", "Keys", "--clip", &hash(&id)]);
    assert!(!r.ok() && r.all().contains("Keys can't take that clip in X"), "{}", r.all());
    assert!(!e.t("scene", &["X", "--track", "Audio 1", "--clip", &hash(&midi)]).ok());
}
// SCENE-5
#[test]
fn clear_empties_a_slot() {
    let e = Env::new("scene5");
    let id = scene_setup(&e);
    e.go("scene", &["add", "X"]);
    e.go("scene", &["X", "--track", "Audio 1", "--clip", &hash(&id)]);
    let r = e.go("scene", &["X", "--track", "Audio 1", "--clear"]);
    assert!(r.out.contains("Audio 1 in X cleared"), "{}", r.out);
    assert_eq!(scenes(&e)[0]["slots"].as_array().unwrap().len(), 0);
    let before = e.bytes();
    let again = e.t("scene", &["X", "--track", "Audio 1", "--clear"]);
    assert_eq!(again.code, 1, "{}", again.all());
    assert_eq!(before, e.bytes());
}
// SCENE-5
#[test]
#[ignore = "gap COM-9: clearing an empty slot says `nothing changed`, not `<t> in <s> was empty`"]
fn clearing_an_empty_slot_says_it_was_empty() {
    let e = Env::new("scene5e");
    scene_setup(&e);
    e.go("scene", &["add", "X"]);
    let r = e.t("scene", &["X", "--track", "Audio 1", "--clear"]);
    assert_eq!(r.code, 1);
    assert!(r.all().contains("Audio 1 in X was empty"), "{}", r.all());
}
// SCENE-6
#[test]
fn to_arrangement_puts_the_scenes_clips_on_the_timeline_at_the_bar() {
    let e = Env::new("scene6");
    scene_setup(&e);
    e.go("scene", &["from-sections"]);
    let r = e.go("scene", &["Intro", "--to-arrangement", "--at", "3"]);
    assert!(r.out.contains("Intro at 3.1.1: 2 clips on the timeline"), "{}", r.out);
    assert!(e.clips("Audio 1").iter().any(|c| c["at"] == "3.1.1"));
    assert!(e.clips("Keys").iter().any(|c| c["at"] == "3.1.1"));
}
// SCENE-6
#[test]
#[ignore = "gap SCENE-6: --to-arrangement leaves the clip under the pasted ones in place (overlapping)"]
fn to_arrangement_clears_what_lay_under_the_pasted_clips() {
    let e = Env::new("scene6c");
    scene_setup(&e);
    e.go("scene", &["from-sections"]);
    e.go("scene", &["Intro", "--to-arrangement", "--at", "3"]);
    assert_no_overlap(&e.clips("Audio 1"));
    assert_no_overlap(&e.clips("Keys"));
    assert_eq!(e.clips("Audio 1").iter().find(|c| c["at"] == "1.1.1").map(span).unwrap().1, "3.1.1");
}
// SCENE-7
#[test]
fn an_unknown_scene_fails_exit_three_listing_the_scenes() {
    let e = Env::new("scene7");
    e.go("scene", &["add", "X"]);
    let r = e.t("scene", &["delete", "nope"]);
    assert_eq!(r.code, 3, "{}", r.all());
    assert!(r.all().contains("no scene \"nope\": 1 X"), "{}", r.all());
    assert_eq!(e.t("scene", &["rename", "nope", "Y"]).code, 3);
}

// ---------- warp ----------

fn warp_of(e: &Env, id: &str) -> Value { e.clips("a").into_iter().find(|c| c["id"] == id).unwrap()["warp"].clone() }
// WARP-1
#[test]
fn warp_on_with_the_clips_own_tempo_turns_warp_on() {
    let e = Env::new("warp1");
    let id = a_clip(&e);
    let r = e.go("warp", &[&hash(&id), "on", "--bpm", "120"]);
    assert!(r.out.contains("a: Warp on (complex, its tempo 120)"), "{}", r.out);
    let w = warp_of(&e, &id);
    assert_eq!((&w["mode"], &w["bpm"], &w["transpose"]), (&Value::from("complex"), &Value::from(120), &Value::from(0)));
}
// WARP-2, WARP-3
#[test]
fn warp_on_needs_a_tempo_and_off_keeps_it_for_the_next_on() {
    let e = Env::new("warp2");
    let id = a_clip(&e);
    let before = e.bytes();
    let r = e.t("warp", &[&hash(&id), "on"]);
    assert!(!r.ok() && r.all().contains("say its tempo with --bpm"), "{}", r.all());
    assert_eq!(before, e.bytes());
    e.go("warp", &[&hash(&id), "on", "--bpm", "100"]);
    let off = e.go("warp", &[&hash(&id), "off"]);
    assert!(off.out.contains("a: Warp off"), "{}", off.out);
    assert!(warp_of(&e, &id).is_null());
    let on = e.go("warp", &[&hash(&id), "on"]);
    assert!(on.out.contains("its tempo 100"), "{}", on.out);
}
// WARP-4
#[test]
fn a_new_warp_takes_the_mode_transpose_and_formants_it_is_given() {
    let e = Env::new("warp4");
    let id = a_clip(&e);
    let r = e.go("warp", &[&hash(&id), "on", "--bpm", "120", "--mode", "beats", "--transpose", "3", "--formants"]);
    assert!(r.out.contains("beats") && r.out.contains("+3"), "{}", r.out);
    let w = warp_of(&e, &id);
    assert_eq!((w["mode"].as_str().unwrap(), w["transpose"].as_i64().unwrap()), ("beats", 3));
    assert_eq!(e.dump()["song"]["clips"][&id]["warp"][3], true, "warp is [on, mode, transpose, formants]");
}
// WARP-4
#[test]
#[ignore = "gap WARP-4: warp on resets mode to complex and formants to off unless given"]
fn warp_changes_only_what_is_given_and_keeps_the_rest() {
    let e = Env::new("warp4k");
    let id = a_clip(&e);
    e.go("warp", &[&hash(&id), "on", "--bpm", "120", "--mode", "repitch"]);
    e.go("warp", &[&hash(&id), "on", "--transpose", "1"]);
    let w = warp_of(&e, &id);
    assert_eq!((w["mode"].as_str().unwrap(), w["transpose"].as_i64().unwrap()), ("repitch", 1));
}
// WARP-5
#[test]
fn a_bad_warp_mode_is_refused_and_saves_nothing() {
    let e = Env::new("warp5m");
    let id = a_clip(&e);
    let before = e.bytes();
    let r = e.t("warp", &[&hash(&id), "on", "--bpm", "120", "--mode", "weird"]);
    assert!(!r.ok() && r.all().contains("--mode complex, repitch or beats"), "{}", r.all());
    assert_eq!(before, e.bytes());
}
// WARP-5
#[test]
#[ignore = "gap WARP-5: --transpose 100 is accepted (Live's range is -48..+48)"]
fn transpose_outside_48_semitones_is_refused() {
    let e = Env::new("warp5t");
    let id = a_clip(&e);
    let r = e.t("warp", &[&hash(&id), "on", "--bpm", "120", "--transpose", "100"]);
    assert!(!r.ok(), "{}", r.all());
    assert!(!e.t("warp", &[&hash(&id), "on", "--bpm", "120", "--transpose", "-49"]).ok());
    assert!(e.t("warp", &[&hash(&id), "on", "--bpm", "120", "--transpose", "-48"]).ok());
}
// WARP-7
#[test]
fn warp_without_on_or_off_says_to_end_with_one() {
    let e = Env::new("warp7");
    let id = a_clip(&e);
    let r = e.t("warp", &[&hash(&id)]);
    assert!(!r.ok() && r.all().contains("warp: end with on or off"), "{}", r.all());
}
// WARP-7
#[test]
#[ignore = "gap COM-8: warp without on/off exits 1, not 2"]
fn warp_without_on_or_off_is_a_usage_error() {
    let e = Env::new("warp7u");
    let id = a_clip(&e);
    assert_eq!(e.t("warp", &[&hash(&id)]).code, 2);
}

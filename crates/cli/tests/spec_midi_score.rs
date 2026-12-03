//! The "midi" group of the `togeda` CLI from crates/cli/spec/midi.md, part 3: score, plan, check, groove, vary, pattern
//! and kit --tracks. Part 1 is spec_midi.rs, part 2 (transform and the note tools) is spec_midi_tools.rs.
#[path = "spec_midi_support/mod.rs"]
mod support;
use serde_json::Value;
use support::*;

fn ats(p: &Proj, c: &str) -> Vec<f64> { p.shape(c).into_iter().map(|x| x.1).collect() }
fn pitches(p: &Proj, c: &str) -> Vec<String> { p.shape(c).into_iter().map(|x| x.0).collect() }
fn close(a: &[f64], b: &[f64]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(x, y)| approx(*x, *y)) }

// ===================== score =====================

const SCORE: &str = r#"{"chords":"1=Am 3=F","sections":[{"name":"Verse","bars":"1-2","energy":3},{"name":"Chorus","bars":"3-4","energy":7}],
 "parts":{"Bass":{"bars":"1-4","pattern":{"at":[0,1,2,3],"pitch":"root","length":0.5}},
 "Keys":{"bars":"1-4","notes":[{"at":0,"length":2,"pitch":"chord"}]},
 "Lead":{"track":"Top","bars":"1","pattern":{"at":[0],"pitch":"C4","length":1}}}}"#;

// SCORE-1 / SCORE-2
#[test]
fn score_writes_reads_adds_cues_to_and_clears_the_plan() {
    let h = Home::new("score12");
    let p = h.project();
    let o = p.good("score", &["--chords", "1=Am 3=F", "--energy", "1=2 5-8=build 9=8", "--cues", "1.75s,4.25s=land"]);
    assert!(o.contains("chords: 1=Am 3=F") && o.contains("energy: 1=2 5-8=build 9=8") && o.contains("cues: 1.75s (1.4.5), 4.25s=land (3.1.5)"), "{o}");
    let j = p.run("score", &["--json"]).json()["result"].clone();
    assert_eq!(j["chords"][0], serde_json::json!({"bar": 1, "chord": "Am"}));
    assert_eq!(j["energy"][1], serde_json::json!({"from": 5, "to": 8, "level": "build"}));
    assert_eq!(j["cues"][1], serde_json::json!({"label": "land", "at": 4.25}));
    let before = p.bytes();
    let t = p.good("score", &[]);
    assert_eq!(p.bytes(), before, "reading is read-only");
    assert!(t.contains("chords: 1=Am 3=F"), "{t}");
    // chords without bars go one a bar
    p.good("score", &["--chords", "F Bb Am"]);
    assert!(p.good("score", &[]).contains("chords: 1=F 2=Bb 3=Am"));
    // --add-cues adds, and a duplicate within a millisecond is dropped
    p.good("score", &["--add-cues", "6s"]);
    let _ = p.run("score", &["--add-cues", "6.0004s"]);
    let t = p.good("score", &[]);
    assert!(t.contains("1.75s") && t.contains("6s"), "{t}");
    assert_eq!(t.matches("6s").count(), 1, "no duplicate: {t}");
    p.good("score", &["--clear"]);
    assert!(p.good("score", &[]).contains("no score plan yet"));
}

// SCORE-3
#[test]
fn score_a_bad_chord_energy_or_cue_is_usage_and_names_it() {
    let h = Home::new("score3");
    let p = h.project();
    let o = p.refused("score", &["--chords", "H9"], 2);
    assert!(o.both().contains("H9"), "{}", o.both());
    let o = p.refused("score", &["--energy", "1=11"], 2);
    assert!(o.both().contains("1=11"), "{}", o.both());
    let o = p.refused("score", &["--cues", "bad"], 2);
    assert!(o.both().contains("bad"), "{}", o.both());
}

// SCORE-4
#[test]
fn score_cue_track_writes_the_cues_as_c3_notes_on_a_muted_track() {
    let h = Home::new("score4");
    let p = h.project();
    p.refused("score", &["--cue-track"], 2);
    p.good("score", &["--cues", "1.75s,4.25s=land"]);
    let o = p.good("score", &["--cue-track"]);
    assert!(o.contains("Cues track: 2 cues (muted)"), "{o}");
    let t = p.track("Cues");
    assert_eq!((t["midi"].clone(), t["mute"].clone()), (true.into(), true.into()));
    let c = t["clips"][0]["id"].as_str().unwrap().to_string();
    let ns = p.notes(&c);
    assert_eq!(ns.len(), 2);
    assert!(ns.iter().all(|n| n["pitch"] == "C3"));
    // twice: replaces its clips
    p.good("score", &["--cue-track"]);
    assert_eq!(p.clips("Cues").len(), 1);
}

// SCORE-4 (locked notes)
#[test]
fn score_cue_track_is_refused_when_the_cues_track_has_locked_notes() {
    let h = Home::new("score4b");
    let p = h.project();
    p.good("score", &["--cues", "1.75s"]);
    p.good("score", &["--cue-track"]);
    let c = p.clips("Cues")[0].clone();
    p.lock_note(&c, 0);
    let o = p.refused_fail("score", &["--cue-track"]);
    assert!(o.both().contains("locked for agents"), "{}", o.both());
}

// SCORE-5
#[test]
fn score_cues_picture_without_a_picture_names_the_fix() {
    let h = Home::new("score5");
    let p = h.project();
    let o = p.refused("score", &["--cues", "picture"], 1);
    assert!(o.both().contains("no picture") && o.both().contains("togeda picture"), "{}", o.both());
}

// SCORE-6 / SCORE-7 / SCORE-8
#[test]
fn score_file_renders_parts_into_one_clip_per_track_and_fills_the_plan_and_sections() {
    let h = Home::new("score6");
    let p = h.project();
    std::fs::write(h.root.join("s.json"), SCORE).unwrap();
    let f = h.path("s.json");
    let o = p.good("score", &["--file", &f]);
    assert!(o.starts_with("4 bars, 3 tracks:"), "{o}");
    assert!(o.contains("  Bass: 16 notes  #") && o.contains("  Keys: 3 notes  #") && o.contains("  Top: 1 notes  #"), "{o}");
    for t in ["Bass", "Keys", "Top"] { assert!(o.contains(&format!("new MIDI track {t}")), "{o}"); }
    // `track` renames the target; role from the name
    let info = p.good("info", &[]);
    assert!(info.contains("Bass  MIDI bass") && info.contains("Keys  MIDI chords") && info.contains("Top  MIDI lead"), "{info}");
    assert!(info.contains("sections: 1.1.1 Verse · 3.1.1 Chorus"), "{info}");
    let plan = p.good("score", &[]);
    assert!(plan.contains("chords: 1=Am 3=F"), "{plan}");
    // pitch root and chord follow the file's chords
    let bass = p.clips("Bass")[0].clone();
    let b = pitches(&p, &bass);
    assert_eq!((b[0].as_str(), b[8].as_str()), ("A1", "F1"), "{b:?}");
    let keys = p.clips("Keys")[0].clone();
    assert_eq!(pitches(&p, &keys), ["A2", "C3", "E3"]);
    // a second run replaces each track's clips, --keep adds beside them
    p.good("score", &["--file", &f]);
    assert_eq!(p.clips("Bass").len(), 1);
    p.good("score", &["--file", &f, "--keep"]);
    assert_eq!(p.clips("Bass").len(), 2);
}

// SCORE-8
#[test]
fn score_file_rest_removes_notes_in_the_span() {
    let h = Home::new("score8");
    let p = h.project();
    let f = h.path("r.json");
    std::fs::write(&f, r#"{"parts":{"Bass":{"bars":"1-2","pattern":{"at":[0,1,2,3],"pitch":"C2","length":0.5},"rest":["1.3-2.1"]}}}"#).unwrap();
    p.good("score", &["--file", &f]);
    let c = p.clips("Bass")[0].clone();
    assert!(close(&ats(&p, &c), &[0.0, 1.0, 4.0, 5.0, 6.0, 7.0]), "{:?}", ats(&p, &c));
}

// SCORE-9 (gap)
#[test]
#[ignore = "gap MTRK-6/SCORE-9: a drum part named Kick gets no drums role and plays C3"]
fn a_score_drum_part_gets_its_gm_note_and_the_drums_role() {
    let h = Home::new("score9");
    let p = h.project();
    let f = h.path("d.json");
    std::fs::write(&f, r#"{"parts":{"Kick":{"bars":"1","pattern":{"at":[0,2],"length":0.25}}}}"#).unwrap();
    p.good("score", &["--file", &f]);
    assert!(p.good("info", &[]).contains("Kick  MIDI drums"));
    let c = p.clips("Kick")[0].clone();
    assert_eq!(p.notes(&c)[0]["note"], 36);
}

// SCORE-10
#[test]
fn score_file_without_parts_or_a_missing_file_or_locked_notes_is_refused() {
    let h = Home::new("score10");
    let p = h.project();
    std::fs::write(h.root.join("bad.json"), r#"{"x":1}"#).unwrap();
    let o = p.refused("score", &["--file", &h.path("bad.json")], 1);
    assert!(o.both().contains("parts"), "{}", o.both());
    p.refused("score", &["--file", &h.path("nope.json")], 3);
    // a part whose track holds locked notes
    p.midi_track("Bass");
    let c = p.clip("Bass", 1, 1, r#"[{"pitch":"C2","at":0,"length":1}]"#);
    p.lock_note(&c, 0);
    let f = h.path("s.json");
    std::fs::write(&f, SCORE).unwrap();
    p.refused("score", &["--file", &f], 1);
    p.good("score", &["--file", &f, "--keep"]);
}

// ===================== plan =====================

fn planned(h: &Home) -> Proj<'_> {
    let p = h.project();
    p.good("section", &["1", "Verse"]);
    p.good("section", &["3", "Chorus"]);
    p
}

// PLAN-1 / PLAN-2
#[test]
fn plan_prints_bpm_and_sections_and_note_writes_a_sections_note() {
    let h = Home::new("plan12");
    let p = planned(&h);
    let o = p.good("plan", &["--note", "Verse=dark, dry"]);
    assert!(o.contains("120 BPM"), "{o}");
    let before = p.bytes();
    let t = p.good("plan", &[]);
    assert!(t.contains("120 BPM") && t.contains("Verse (bars 1-2)"), "{t}");
    assert_eq!(p.bytes(), before);
    let j = p.run("plan", &["--json"]).json()["result"].clone();
    assert_eq!(j["bpm"], 120);
    assert_eq!(j["sections"][0]["name"], "Verse");
    assert!(t.contains("Verse (bars 1-2): dark, dry"), "{t}");
    assert!(p.good("section", &["list"]).contains("dark, dry"));
    let o = p.refused("plan", &["--note", "Nope=x"], 2);
    assert!(o.both().contains("Verse") && o.both().contains("Chorus"), "lists them: {}", o.both());
}

// PLAN-3
#[test]
fn plan_lock_locks_sections_from_claude_and_bars_with_no_section_are_refused() {
    let h = Home::new("plan3");
    let p = planned(&h);
    p.good("plan", &["--lock", "Chorus"]);
    let t = p.good("plan", &[]);
    assert!(t.contains("Chorus") && t.contains("LOCKED from Claude"), "{t}");
    assert!(!t.contains("Verse (bars 1-2) · LOCKED") && !t.contains("Verse (bars 1-2): ") || !t.contains("Verse (bars 1-2) · LOCKED from Claude"), "{t}");
    assert!(p.run("plan", &["--json"]).json()["result"]["sections"][1]["locked"] == true);
    // a bar by number
    let q = h.project_named("q");
    q.good("section", &["5", "Bridge"]);
    q.good("plan", &["--lock", "9-16"]);
    let j = q.run("plan", &["--json"]).json()["result"].clone();
    assert!(j["sections"][0]["locked"] == true || !j["locked"].as_array().unwrap().is_empty(), "{j}");
    // bars before the first section
    let r = h.project_named("r");
    r.good("section", &["9", "Late"]);
    r.refused_fail("plan", &["--lock", "1-4"]);
}

// PLAN-4
#[test]
fn plan_mark_and_phrase_are_refused_naming_what_to_do_instead() {
    let h = Home::new("plan4");
    let p = planned(&h);
    let o = p.refused("plan", &["--mark", "x"], 2);
    assert!(o.both().contains("togeda comment"), "{}", o.both());
    p.refused("plan", &["--phrase", "x"], 2);
}

// PLAN-5 (gap)
#[test]
#[ignore = "gap PLAN-5: plan still prints and writes tension, and --tension is accepted"]
fn plan_has_no_tension_and_refuses_the_tension_and_line_flags() {
    let h = Home::new("plan5");
    let p = planned(&h);
    p.good("score", &["--energy", "1=3 3=7"]);
    let t = p.good("plan", &[]);
    assert!(!t.to_lowercase().contains("tension"), "{t}");
    p.refused("plan", &["--tension", "1=2"], 2);
    p.refused("plan", &["--line", "x"], 2);
}

// ===================== check =====================

fn scored(h: &Home) -> Proj<'_> {
    let p = h.project();
    let f = h.path("s.json");
    std::fs::write(&f, SCORE).unwrap();
    p.good("score", &["--file", &f]);
    p
}

// CHECK-1
#[test]
fn check_rules_say_all_kept_or_list_what_broke() {
    let h = Home::new("check1");
    let p = h.project();
    p.midi_track("Bass");
    p.midi_track("Lead");
    p.clip("Bass", 1, 1, r#"[{"pitch":"A1","at":0,"length":1}]"#);
    p.clip("Lead", 1, 1, r#"[{"pitch":"G2","at":0,"length":1},{"pitch":"C4","at":1,"length":1}]"#);
    let before = p.bytes();
    let o = p.good("check", &["--rules", "bass below C2\nno Lead in bars 4-8"]);
    assert!(o.contains("rules: bass below C2 · no Lead in bars 4-8") && o.contains("all kept"), "{o}");
    let o = p.good("check", &["--rules", "lead below C3"]);
    assert!(o.contains("broken (1):") && o.contains("\"lead below C3\": C4 on Lead in bar 1"), "{o}");
    let o = p.good("check", &["--rules", "max 1 notes a beat\nno Bass in bars 1-1"]);
    assert!(o.contains("\"no Bass in bars 1-1\": A1 on Bass in bar 1"), "{o}");
    assert_eq!(p.bytes(), before, "check never writes");
    // the rules come from the Notes when --rules isn't given
    p.good("brief", &["--add", "lead below C3"]);
    assert!(p.good("check", &[]).contains("broken (1):"));
}

// CHECK-1 (in scale)
#[test]
fn check_in_scale_needs_a_scale_and_reports_notes_outside_it() {
    let h = Home::new("check1b");
    let p = h.project();
    p.midi_track("Keys");
    p.clip("Keys", 1, 1, r#"[{"pitch":"C#3","at":0,"length":1}]"#);
    let o = p.good("check", &["--rules", "in scale"]);
    assert!(o.contains("no scale set"), "{o}");
    p.good("scale", &["C major"]);
    let o = p.good("check", &["--rules", "in scale"]);
    assert!(o.contains("broken (1):") && o.contains("C#3 on Keys"), "{o}");
}

// CHECK-2
#[test]
fn check_with_a_score_plan_adds_plan_lines_and_off_the_plan_notes() {
    let h = Home::new("check2");
    let p = scored(&h);
    let o = p.good("check", &[]);
    assert!(o.contains("score plan:") && o.contains("chords: 4 of 4 bars follow the plan"), "{o}");
    assert!(o.contains("energy by section") && o.contains("notes a bar by section") && o.contains("register:"), "{o}");
    let j = p.run("check", &["--json"]).json()["result"].clone();
    assert!(j["plan"]["lines"].as_array().unwrap().len() > 3, "{j}");
    assert!(j["together"].is_array());
}

// CHECK-3
#[test]
fn check_against_another_project_never_writes_either() {
    let h = Home::new("check3");
    let p = scored(&h);
    let q = h.project_named("q");
    q.midi_track("Bass");
    q.clip("Bass", 1, 1, r#"[{"pitch":"A1","at":0,"length":1}]"#);
    let (bp, bq) = (p.bytes(), q.bytes());
    let o = p.run("check", &["--against", &q.dir, "--repeats", "2"]);
    assert!(o.ok(), "{}", o.both());
    assert_eq!((p.bytes(), q.bytes()), (bp, bq));
}

// CHECK-4
#[test]
fn check_with_no_rules_and_no_plan_says_what_to_add() {
    let h = Home::new("check4");
    let p = h.project();
    let o = p.good("check", &[]);
    assert!(o.contains("no rules in the brief") && o.contains("no score plan"), "{o}");
    let j = p.run("check", &["--json"]).json()["result"].clone();
    assert_eq!((j["rules"].clone(), j["broken"].clone()), (serde_json::json!([]), serde_json::json!([])), "{j}");
}

// CHECK-5
#[test]
fn check_mix_fails_naming_that_it_is_not_ported_and_saves_nothing() {
    let h = Home::new("check5");
    let p = scored(&h);
    let o = p.refused("check", &["--mix", &h.path("x.wav")], 1);
    assert!(o.both().contains("isn't ported"), "{}", o.both());
}

// CHECK-5 (new: with no rules and no plan --mix is ignored)
#[test]
#[ignore = "gap NEW CHECK-5: check --mix is ignored (exit 0) when the project has no score plan"]
fn check_mix_fails_even_when_there_are_no_rules() {
    let h = Home::new("check5c");
    let p = h.project();
    p.refused("check", &["--mix", &h.path("x.wav")], 1);
}

// ===================== groove =====================

// GROOVE-1 / GROOVE-2 / GROOVE-3
#[test]
fn groove_save_keeps_a_part_list_shows_it_and_remove_deletes_it() {
    let h = Home::new("groove1");
    let p = h.project();
    p.good("midi-track", &["Drums", "--role", "drums"]);
    p.clip("Drums", 1, 2, r#"[{"pitch":"kick","at":0,"length":0.25},{"pitch":"snare","at":1,"length":0.25},{"pitch":"kick","at":4,"length":0.25}]"#);
    assert!(p.good("groove", &["list"]).contains("no saved parts yet"));
    let before = p.bytes();
    let o = p.good("groove", &["save", "beat", "--tracks", "Drums", "--bars", "1-2"]);
    assert!(o.starts_with("beat: 3 notes over 2 bars from Drums kept"), "{o}");
    assert_eq!(p.bytes(), before, "the project is not changed");
    let file = h.root.join("patterns").join("saved").join("beat.json");
    let j: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!((j["kind"].clone(), j["bars"].clone()), ("drums".into(), 2.into()), "{j}");
    assert_eq!(j["notes"][0][0], 36, "GM notes");
    assert!(j["feel"]["offset"].as_array().unwrap().len() == 16, "per-16th feel: {j}");
    let t = p.good("groove", &["list"]);
    assert!(t.lines().any(|l| l.starts_with("beat ")) && t.contains("drums"), "{t}");
    p.good("groove", &["remove", "beat", "--dry-run"]);
    assert!(file.exists(), "--dry-run deletes nothing");
    p.good("groove", &["remove", "beat"]);
    assert!(!file.exists());
}

// GROOVE-3 (gap)
#[test]
#[ignore = "gap GROOVE-3: removing a part that isn't there exits 0"]
fn groove_remove_of_a_missing_name_is_not_found() {
    let h = Home::new("groove3");
    let p = h.project();
    p.refused("groove", &["remove", "nothing"], 3);
}

// GROOVE-4
#[test]
fn groove_save_needs_tracks_and_notes_and_a_known_track() {
    let h = Home::new("groove4");
    let p = h.project();
    p.midi_track("Bass");
    p.clip("Bass", 1, 1, r#"[{"pitch":"C2","at":0,"length":1}]"#);
    p.refused("groove", &["save", "x"], 2);
    p.refused("groove", &["save", "x", "--tracks", "Nope"], 3);
    p.refused("groove", &["save", "x", "--tracks", "Bass", "--bars", "50-60"], 3);
    p.refused("groove", &[], 1);
}

// GROOVE-4 (gap)
#[test]
#[ignore = "gap GEN-3 (GROOVE-4): no name or verb exits 1, not 2"]
fn groove_with_no_name_or_verb_is_usage() {
    let h = Home::new("groove4b");
    let p = h.project();
    p.refused("groove", &["save"], 2);
    p.refused("groove", &[], 2);
}

// ===================== vary =====================

fn vary_clip(p: &Proj) -> (String, String) {
    p.good("midi-track", &["Drums", "--role", "drums"]);
    let c = p.clip("Drums", 1, 2, r#"[{"pitch":"kick","at":0,"length":0.25},{"pitch":"snare","at":1,"length":0.25},{"pitch":"kick","at":2,"length":0.25},{"pitch":"snare","at":3,"length":0.25},{"pitch":"hat","at":0.5,"length":0.25},{"pitch":"hat","at":1.5,"length":0.25},{"pitch":"hat","at":2.5,"length":0.25},{"pitch":"hat","at":3.5,"length":0.25},{"pitch":"kick","at":4,"length":0.25},{"pitch":"snare","at":5,"length":0.25}]"#);
    let id = format!("#{c}");
    (c, id)
}

// VARY-1 / VARY-2
#[test]
fn vary_rewrites_the_clip_deterministically_for_the_same_flags_and_seed() {
    let h = Home::new("vary12");
    let p = h.project();
    let (c, id) = vary_clip(&p);
    let twin = p.copy_to("twin");
    let o = p.good("vary", &[&id, "--busier", "0.5", "--seed", "3"]);
    assert!(o.contains(": 10 notes → "), "{o}");
    twin.good("vary", &[&id, "--busier", "0.5", "--seed", "3"]);
    let key = |q: &Proj| q.notes(&c).iter().map(|n| (n["note"].as_i64().unwrap(), n["at"].as_f64().unwrap(), n["velocity"].as_i64().unwrap())).collect::<Vec<_>>();
    assert_eq!(key(&p), key(&twin));
    assert!(p.notes(&c).len() > 10, "busier adds notes");
    let q = h.project_named("q");
    let (c, id) = vary_clip(&q);
    q.good("vary", &[&id, "--sparser", "0.7", "--seed", "1"]);
    assert!(q.notes(&c).len() < 10, "sparser drops notes");
}

// VARY-2
#[test]
fn vary_bar_changes_only_that_bar() {
    let h = Home::new("vary2");
    let p = h.project();
    let (c, id) = vary_clip(&p);
    let bar1: Vec<_> = p.notes(&c).into_iter().filter(|n| n["at"].as_f64().unwrap() < 4.0).map(|n| (n["note"].as_i64().unwrap(), n["at"].as_f64().unwrap())).collect();
    p.good("vary", &[&id, "--busier", "1", "--bar", "2", "--seed", "5"]);
    let now: Vec<_> = p.notes(&c).into_iter().filter(|n| n["at"].as_f64().unwrap() < 4.0).map(|n| (n["note"].as_i64().unwrap(), n["at"].as_f64().unwrap())).collect();
    let mut a = bar1;
    let mut b = now;
    a.sort_by(|x, y| x.partial_cmp(y).unwrap());
    b.sort_by(|x, y| x.partial_cmp(y).unwrap());
    assert_eq!(a, b, "bar 1 is untouched");
}

// VARY-3 (gap)
#[test]
#[ignore = "gap VARY-3: vary clears and re-adds all notes; locked notes stay and are added again as copies"]
fn vary_leaves_locked_notes_as_they_are_without_copies() {
    let h = Home::new("vary3");
    let p = h.project();
    let (c, id) = vary_clip(&p);
    p.lock_note(&c, 1);
    let locked: Vec<_> = p.notes(&c).into_iter().filter(|n| n.get("locked").is_some()).collect();
    assert_eq!(locked.len(), 1);
    p.good("vary", &[&id, "--busier", "1", "--seed", "2"]);
    let now = p.notes(&c);
    let same: Vec<_> = now.iter().filter(|n| n["at"] == locked[0]["at"] && n["note"] == locked[0]["note"]).collect();
    assert_eq!(same.len(), 1, "no copy of the locked note: {now:?}");
}

// VARY-4
#[test]
fn vary_refuses_an_audio_clip() {
    let h = Home::new("vary4");
    let p = h.project();
    let a = p.audio_clip("Wav");
    let o = p.refused("vary", &[&format!("#{a}"), "--busier", "0.5"], 1);
    assert!(o.both().contains("isn't a MIDI clip"), "{}", o.both());
}

// VARY-4 (gap)
#[test]
#[ignore = "gap VARY-4: an unknown --accents value is accepted silently"]
fn vary_an_unknown_accents_value_is_usage() {
    let h = Home::new("vary4b");
    let p = h.project();
    let (_, id) = vary_clip(&p);
    p.refused("vary", &[&id, "--accents", "sideways"], 2);
}

// VARY-4 (new: an out-of-range amount is accepted too)
#[test]
#[ignore = "gap NEW VARY-4: a value out of range (--busier 7) is accepted"]
fn vary_a_value_out_of_range_is_usage() {
    let h = Home::new("vary4c");
    let p = h.project();
    let (_, id) = vary_clip(&p);
    p.refused("vary", &[&id, "--busier", "7"], 2);
}

// ===================== pattern =====================

fn saved_beat(h: &Home) -> Proj<'_> {
    let p = h.project();
    p.good("midi-track", &["Drums", "--role", "drums"]);
    p.clip("Drums", 1, 1, r#"[{"pitch":"kick","at":0,"length":0.25},{"pitch":"hat","at":0.5,"length":0.25},{"pitch":"snare","at":1,"length":0.25},{"pitch":"hat","at":1.5,"length":0.25}]"#);
    p.good("groove", &["save", "beat", "--tracks", "Drums"]);
    p
}

// PAT-1
#[test]
fn pattern_puts_a_saved_part_into_a_new_clip_and_names_match_case_insensitively() {
    let h = Home::new("pat1");
    let p = saved_beat(&h);
    let o = p.good("pattern", &["BEAT", "--at", "5"]);
    assert!(o.starts_with("beat on Drums at 5.1.1, 1 bar, 4 notes  #"), "{o}");
    let c = p.clips("Drums")[1].clone();
    assert_eq!(p.notes(&c).len(), 4);
}

// PAT-2
#[test]
fn pattern_a_pitched_saved_part_follows_the_plans_chords() {
    let h = Home::new("pat2");
    let p = h.project();
    p.midi_track("Bass");
    p.clip("Bass", 1, 1, r#"[{"pitch":"C2","at":0,"length":1},{"pitch":"G2","at":2,"length":1}]"#);
    p.good("groove", &["save", "line", "--tracks", "Bass"]);
    p.good("score", &["--chords", "1=F"]);
    let o = p.good("pattern", &["line", "--at", "5"]);
    assert!(o.contains("follows the plan's chords"), "{o}");
    let c = p.clips("Bass")[1].clone();
    assert_eq!(pitches(&p, &c)[0], "F2", "the root moves to the plan's chord: {:?}", pitches(&p, &c));
}

// PAT-2 (gap)
#[test]
#[ignore = "gap PAT-2: \"follows the plan's chords\" is printed when --chords was given instead of a plan"]
fn pattern_says_it_follows_the_plans_chords_only_when_the_plan_is_used() {
    let h = Home::new("pat2b");
    let p = h.project();
    p.midi_track("Bass");
    p.clip("Bass", 1, 1, r#"[{"pitch":"C2","at":0,"length":1}]"#);
    p.good("groove", &["save", "line", "--tracks", "Bass"]);
    let o = p.good("pattern", &["line", "--chords", "1=F", "--at", "5"]);
    assert!(!o.contains("follows the plan's chords"), "{o}");
}

// PAT-3
#[test]
fn pattern_drums_go_onto_one_sound_drum_tracks_and_say_what_was_left_out() {
    let h = Home::new("pat3");
    let p = saved_beat(&h);
    let q = h.project_named("q");
    q.midi_track("Kick");
    q.good("midi-track", &["Snare", "--role", "drums"]);
    let o = q.good("pattern", &["beat"]);
    assert!(o.contains("beat on Kick at 1.1.1") && o.contains("beat on Snare at 1.1.1"), "{o}");
    assert!(o.contains("left out: hat"), "{o}");
    assert_eq!(q.notes(&q.clips("Kick")[0]).len(), 1);
    // no matching tracks: a track named by kind, or --track
    let r = h.project_named("r");
    let o = r.good("pattern", &["beat"]);
    assert!(o.contains("beat on Drums at 1.1.1"), "{o}");
    let s = h.project_named("s");
    s.midi_track("Perc Bus");
    let o = s.good("pattern", &["beat", "--track", "Perc Bus"]);
    assert!(o.contains("beat on Perc Bus"), "{o}");
    let _ = p;
}

// PAT-5
#[test]
fn pattern_an_unknown_name_is_not_found_and_gmd_names_say_to_fill() {
    let h = Home::new("pat5");
    let p = h.project();
    let o = p.refused("pattern", &["nothing"], 3);
    assert!(o.both().contains("togeda patterns"), "{}", o.both());
    let o = p.refused("pattern", &["gmd-xx"], 3);
    assert!(o.both().contains("togeda patterns fill groove-midi"), "{}", o.both());
}

// ===================== kit --tracks =====================

// KITT-4 / KITT-5
#[test]
fn kit_tracks_refuses_audio_and_unknown_tracks_and_a_missing_render_saves_nothing() {
    let h = Home::new("kitt4");
    let p = h.project();
    p.midi_track("UI Tap");
    p.midi_track("UI Row");
    p.audio_track("Aud");
    p.clip("UI Tap", 1, 1, r#"[{"pitch":"C3","at":0,"length":0.25}]"#);
    let o = p.refused("kit", &["--tracks", "UI Tap,Aud"], 1);
    assert!(o.both().contains("Aud: only MIDI tracks"), "{}", o.both());
    p.refused("kit", &["--tracks", "UI Tap,Nope"], 3);
    let o = p.run_env("kit", &["--tracks", "UI Tap,UI Row"], &[("TOGEDA_RENDER", "/nonexistent/togeda-render")]);
    assert_eq!(o.code, 3, "{}", o.both());
    assert!(o.both().contains("no togeda-render") && o.both().contains("cmake --build"), "{}", o.both());
    assert!(p.clips("UI Row").is_empty() && p.info()["tracks"].as_array().unwrap().len() == 4, "nothing saved");
}

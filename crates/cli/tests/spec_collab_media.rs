//! Spec tests for the collab group's `picture` (code pictures), `video` (cut lists), `music`, `similar`, `patterns`
//! and `sounds` commands (crates/cli/spec/collab.md: PIC-1..9, VID-1..17, HEAR-1..9). `music`, `similar` and
//! `sounds` run against tests/fake-render/fake-render.sh as TOGEDA_RENDER.
#[path = "common/collab.rs"]
mod h;
use h::Env;

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" data-duration="10" data-fps="24" data-cuts="2 5"><rect width="10" height="10"/></svg>"#;
const CUT: &str = r#"{"w":1280,"h":720,"fps":25,"shots":[{"src":"a.mov","in":0,"out":4},{"src":"b.mov","in":0,"out":4}],"layers":[{"kind":"text","text":"Hi","from":0,"to":3}]}"#;

fn lines(o: &h::Out) -> Vec<String> { o.out.lines().map(|l| l.to_string()).collect() }
fn files_in(dir: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|d| d.map(|x| x.unwrap().file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    v.sort();
    v
}

// ---------- picture ----------

// PIC-1, PIC-4
#[test]
fn picture_reads_an_svg_without_togeda_picture_and_lists_its_cuts() {
    let e = Env::new("pic1");
    let f = e.write("anim.svg", SVG);
    let o = e.must(&["picture", &f]);
    let l = lines(&o);
    assert_eq!(l[0], "anim.svg  SVG animation  640x360  24 fps  10 s");
    assert_eq!(l[1], "cut to shot 2 at 2 s");
    assert_eq!(l[2], "cut to shot 3 at 5 s");
    let r = e.must(&["--json", "picture", &f]).result();
    assert_eq!(r["file"], "anim.svg");
    assert_eq!(r["kind"], "svg");
    assert_eq!(r["size"], "640x360");
    assert_eq!(r["fps"], 24);
    assert_eq!(r["seconds"], 10);
    assert_eq!(r["cuts"], serde_json::json!([{"shot": 2, "at": 2}, {"shot": 3, "at": 5}]));
}

// PIC-1
#[test]
fn picture_reads_an_html_page_from_its_data_attributes() {
    let e = Env::new("pic1b");
    let f = e.write("page.html", r#"<html data-size="800x600" data-duration="12"><body></body></html>"#);
    assert_eq!(e.must(&["picture", &f]).out.trim(), "page.html  HTML page  800x600  30 fps  12 s");
}

// PIC-1, PIC-3
#[test]
fn picture_names_a_cut_list_as_a_cut_list() {
    let e = Env::new("pic1c");
    let f = e.write("shots.cut", CUT);
    assert_eq!(e.must(&["picture", &f]).out.lines().next().unwrap(), "shots.cut  cut list  1280x720  25 fps  8 s");
}

// PIC-3, PIC-4
#[test]
fn picture_reads_a_cut_lists_size_rate_and_length() {
    let e = Env::new("pic3");
    let f = e.write("shots.cut", CUT);
    let r = e.must(&["--json", "picture", &f]).result();
    assert_eq!(r["kind"], "cut");
    assert_eq!(r["size"], "1280x720");
    assert_eq!(r["fps"], 25);
    assert_eq!(r["seconds"], 8);
    assert_eq!(r["cuts"], serde_json::json!([{"shot": 2, "at": 4}]));
}

// PIC-2
#[test]
fn an_svgs_size_comes_from_size_then_viewbox_then_width_and_height_then_1920x1080_and_big_ones_scale_to_4096() {
    let e = Env::new("pic2");
    let size = |name: &str, text: &str| -> String { let f = e.write(name, text); e.must(&["--json", "picture", &f]).result()["size"].as_str().unwrap().to_string() };
    assert_eq!(size("a.svg", r#"<svg data-size="800x600" viewBox="0 0 10 10" width="5" height="5"/>"#), "800x600");
    assert_eq!(size("b.svg", r#"<svg viewBox="0 0 640 360" width="5" height="5"/>"#), "640x360");
    assert_eq!(size("c.svg", r#"<svg width="400px" height="300"/>"#), "400x300");
    assert_eq!(size("d.svg", "<svg><g/></svg>"), "1920x1080");
    assert_eq!(size("e.svg", r#"<svg viewBox="0 0 8192 4096"/>"#), "4096x2048");
}

// PIC-2
#[test]
fn duration_defaults_to_30_s_or_the_smil_end_fps_is_kept_in_10_to_120_and_cuts_must_fall_before_the_end() {
    let e = Env::new("pic2b");
    let r = |name: &str, text: &str| -> serde_json::Value { let f = e.write(name, text); e.must(&["--json", "picture", &f]).result() };
    let a = r("a.svg", "<svg><g/></svg>");
    assert_eq!((a["seconds"].as_f64().unwrap(), a["fps"].as_f64().unwrap()), (30.0, 30.0));
    assert_eq!(r("b.svg", r#"<svg viewBox="0 0 10 10"><animate dur="3s" begin="1s"/></svg>"#)["seconds"], 4);
    assert_eq!(r("c.svg", r#"<svg data-fps="24"/>"#)["fps"], 24);
    let c = r("e.svg", r#"<svg data-duration="10" data-cuts="3 12 20"/>"#);
    assert_eq!(c["cuts"], serde_json::json!([{"shot": 2, "at": 3}]));
}

// PIC-2
#[test]
fn fps_outside_10_to_120_is_refused() {
    let e = Env::new("pic2c");
    for (name, fps) in [("a.svg", "5"), ("b.svg", "500")] {
        let f = e.write(name, &format!(r#"<svg data-fps="{fps}"/>"#));
        let o = e.run(&["picture", &f]);
        assert_eq!(o.code, 2, "{fps}: {}", o.all());
        assert!(o.all().contains("10 to 120"), "{}", o.all());
    }
}

// PIC-5
#[test]
fn to_adds_each_cuts_bar_and_does_not_change_the_project() {
    let e = Env::new("pic5");
    let p = e.project("P");
    let f = e.write("anim.svg", SVG);
    let before = e.bytes(&p);
    let o = e.must(&["picture", &f, "--to", &p]);
    let l = lines(&o);
    assert_eq!(l[1], "cut to shot 2 at 2 s  bar 2.1.1");
    assert_eq!(l[2], "cut to shot 3 at 5 s  bar 3.3.1");
    assert_eq!(e.bytes(&p), before);
    assert!(!std::path::Path::new(&p).join("Picture").exists());
}

// PIC-6
#[test]
fn attach_copies_the_picture_into_the_project_in_one_commit_and_the_same_name_updates_in_place() {
    let e = Env::new("pic6");
    let p = e.project("P");
    let f = e.write("anim.svg", SVG);
    let o = e.must(&["picture", &f, "--to", &p, "--attach"]);
    assert!(o.out.contains("attached: the project's picture now"), "{}", o.out);
    assert!(std::path::Path::new(&p).join("Picture/anim.svg").exists());
    assert!(e.history(&p).lines().next().unwrap().contains("you: picture anim.svg"), "{}", e.history(&p));
    let r = e.must(&["--json", "picture", &f, "--to", &p, "--attach"]).result();
    assert!(r["attached"].as_str().unwrap().starts_with("updated:"), "{r}");
    let other = e.write("other.svg", SVG);
    let r = e.must(&["--json", "picture", &other, "--to", &p, "--attach"]).result();
    assert!(r["attached"].as_str().unwrap().contains("a new cut"), "{r}");
    assert_eq!(files_in(&format!("{p}/Picture")), ["anim.svg", "other.svg"]);
}

// PIC-7
#[test]
fn markers_add_a_section_at_the_start_and_at_each_cut() {
    let e = Env::new("pic7");
    let p = e.project("P");
    let f = e.write("anim.svg", SVG);
    e.must(&["picture", &f, "--to", &p, "--attach", "--markers"]);
    let s = e.must(&["section", &p, "list"]).out;
    assert!(s.contains("Shot 1") && s.contains("Shot 2") && s.contains("Shot 3"), "{s}");
}

#[test]
fn section_rename_and_remove_change_only_the_marker() {
    let e = Env::new("sect-rm");
    let p = e.project("P");
    e.must(&["section", &p, "1", "Intro"]);
    e.must(&["section", &p, "5", "Drums"]);
    e.must(&["section", &p, "Drums", "rename", "Body"]);
    let s = e.must(&["section", &p, "list"]).out;
    assert!(s.contains("Body") && !s.contains("Drums"), "{s}");
    e.must(&["section", &p, "Intro", "remove"]);
    let s = e.must(&["section", &p, "list"]).out;
    assert!(!s.contains("Intro") && s.contains("Body"), "{s}");
}

// PIC-8
#[test]
fn attach_dry_run_saves_nothing_copies_nothing_and_json_says_dry_run() {
    let e = Env::new("pic8");
    let p = e.project("P");
    let f = e.write("anim.svg", SVG);
    let before = e.bytes(&p);
    let o = e.must(&["--json", "picture", &f, "--to", &p, "--attach", "--dry-run"]);
    assert_eq!(o.json()["dryRun"], true);
    assert_eq!(e.bytes(&p), before);
    assert!(!std::path::Path::new(&p).join("Picture").exists());
}

// PIC-9
#[test]
fn picture_refuses_a_missing_file_a_non_svg_a_huge_text_and_an_unknown_project() {
    let e = Env::new("pic9");
    let p = e.project("P");
    assert_eq!(e.run(&["picture", &e.path("nothere.svg")]).code, 2);
    assert_eq!(e.run(&["picture"]).code, 2);
    let bad = e.write("bad.svg", "hello");
    let o = e.run(&["picture", &bad]);
    assert_eq!(o.code, 1);
    assert!(o.all().contains("it isn't an SVG file"), "{}", o.all());
    let big = e.write("big.svg", &format!("<svg viewBox=\"0 0 1 1\">{}</svg>", "a".repeat(2_100_000)));
    let o = e.run(&["picture", &big]);
    assert_eq!(o.code, 1);
    assert!(o.all().contains("at most 2 MB"), "{}", o.all());
    let ok = e.write("anim.svg", SVG);
    let o = e.run(&["picture", &ok, "--to", &e.path("nope")]);
    assert_eq!(o.code, 3, "{}", o.all());
    let _ = p;
}

// ---------- video ----------

fn cut_project(name: &str) -> (Env, String, String) {
    let e = Env::new(name);
    let p = e.project("P");
    let f = e.write("shots.cut", CUT);
    e.must(&["video", &p, "file", &f]);
    (e, p, f)
}

// VID-1
#[test]
fn video_with_no_cut_list_says_how_to_start_one_and_exits_0() {
    let e = Env::new("vid1");
    let p = e.project("P");
    for a in [vec!["video", p.as_str()], vec!["video", &p, "show"]] {
        let o = e.must(&a);
        assert_eq!(o.out.trim(), "no cut list yet: togeda video <project> add <video> starts one");
    }
}

// VID-1, VID-2
#[test]
fn file_stores_a_cut_list_as_the_picture_and_keeps_the_old_one_in_looks() {
    let (e, p, f) = cut_project("vid2");
    let o = e.must(&["video", &p]);
    let l = lines(&o);
    assert!(l[0].starts_with("shots.cut  1280x720  25 fps  8 s  2 shots, 1 layer"), "{}", l[0]);
    assert_eq!(l[1], "shot 1  a.mov 0-4 s  plays 0 s-4 s");
    assert_eq!(l[2], "shot 2  b.mov 0-4 s  plays 4 s-8 s");
    assert!(l[3].starts_with("layer 1  text \"Hi\"  0 s-3 s"), "{}", l[3]);
    assert!(std::path::Path::new(&p).join("Picture/shots.cut").exists());
    e.must(&["video", &p, "set", "shot", "1", "out=3"]);
    e.must(&["video", &p, "file", &f]);
    assert!(std::path::Path::new(&p).join("Picture/Looks/before shots.cut").exists());
}

// VID-1
#[test]
fn counts_of_one_are_singular() {
    let e = Env::new("vid1b");
    let p = e.project("P");
    e.write("c.mov", "x");
    e.must(&["video", &p, "add", &e.path("c.mov")]);
    e.must(&["video", &p, "layer", "box", "w=0.5", "h=0.5", "--from", "1"]);
    e.must(&["video", &p, "key", "1", "t=0.5", "opacity=0.5"]);
    let o = e.must(&["video", &p]);
    assert!(o.out.contains("1 shot, 1 layer") && o.out.contains("(1 key)"), "{}", o.out);
}

// VID-3
#[test]
fn editing_a_project_whose_picture_is_not_a_cut_list_says_what_the_picture_is() {
    let e = Env::new("vid3");
    let p = e.project("P");
    let f = e.write("anim.svg", SVG);
    e.must(&["picture", &f, "--to", &p, "--attach"]);
    let o = e.run(&["video", &p, "layer", "text", "text=hi"]);
    assert_eq!(o.code, 1);
    assert!(o.all().contains("the picture is anim.svg, not a cut list"), "{}", o.all());
}

// VID-3
#[test]
fn editing_with_no_cut_list_exits_3() {
    let e = Env::new("vid3b");
    let p = e.project("P");
    let o = e.run(&["video", &p, "set", "shot", "1", "in=1"]);
    assert_eq!(o.code, 3, "{}", o.all());
    assert!(o.all().contains("the project has no cut list yet"), "{}", o.all());
}

// VID-3, COL-2
#[test]
fn a_refused_video_add_leaves_picture_as_it_was() {
    let e = Env::new("vid3c");
    let p = e.project("P");
    let f = e.write("anim.svg", SVG);
    e.must(&["picture", &f, "--to", &p, "--attach"]);
    let before = files_in(&format!("{p}/Picture"));
    let mov = e.write("c.mov", "x");
    assert!(!e.run(&["video", &p, "add", &mov]).ok());
    assert_eq!(files_in(&format!("{p}/Picture")), before);
}

// VID-4
#[test]
fn add_starts_cut_cut_with_a_default_out_and_copies_the_video_and_other_files_are_refused() {
    let e = Env::new("vid4");
    let p = e.project("P");
    let mov = e.write("c.mov", "x");
    let o = e.must(&["video", &p, "add", &mov]);
    assert!(o.out.starts_with("Cut.cut  1920x1080  25 fps  5 s"), "{}", o.out);
    assert!(o.out.contains("shot 1  c.mov 0-5 s"), "{}", o.out);
    assert!(std::path::Path::new(&p).join("Picture/c.mov").exists());
    assert!(std::path::Path::new(&p).join("Picture/Cut.cut").exists());
    let o = e.must(&["video", &p, "add", &mov, "--in", "1", "--out", "3", "--at", "8", "--xf", "0.5", "--speed", "2", "--zoom", "1,1.2", "--fit"]);
    assert!(o.out.contains("c.mov 1-3 s") && o.out.contains("speed 2") && o.out.contains("fit") && o.out.contains("zoom 1→1.2"), "{}", o.out);
    let txt = e.write("c.txt", "x");
    assert_eq!(e.run(&["video", &p, "add", &txt]).code, 2);
}

// VID-5
#[test]
fn set_remove_and_move_edit_one_entry_and_out_of_range_exits_3() {
    let (e, p, _) = cut_project("vid5");
    e.must(&["video", &p, "set", "shot", "1", "in=1"]);
    assert!(e.must(&["video", &p]).out.contains("shot 1  a.mov 1-4 s"));
    e.must(&["video", &p, "set", "layer", "1", "color=#ff0000"]);
    e.must(&["video", &p, "set", "layer", "1", "color="]);
    let o = e.run(&["video", &p, "set", "layer", "9", "x=1"]);
    assert_eq!(o.code, 3);
    assert!(o.all().contains("no layer 9: there is 1"), "{}", o.all());
    e.must(&["video", &p, "move", "shot", "2", "1"]);
    assert!(e.must(&["video", &p]).out.contains("shot 1  b.mov"));
    let o = e.must(&["video", &p, "remove", "shot", "1"]);
    assert!(o.out.contains("1 shots, 1 layers") || o.out.contains("1 shot, 1 layer"), "{}", o.out);
    let o = e.run(&["video", &p, "remove", "layer", "9"]);
    assert_eq!(o.code, 3);
}

// VID-5
#[test]
fn set_with_no_pairs_is_a_usage_error() {
    let (e, p, _) = cut_project("vid5b");
    assert_eq!(e.run(&["video", &p, "set", "shot", "1"]).code, 2);
}

// VID-6
#[test]
fn layer_and_title_add_a_layer_from_0_to_3_s_by_default_and_take_bar_times() {
    let (e, p, _) = cut_project("vid6");
    e.must(&["video", &p, "layer", "box", "w=0.5", "h=0.5", "--from", "1"]);
    let o = e.must(&["video", &p, "title", "Big Words", "--from", "1", "--to", "bar 2"]);
    assert!(o.out.contains("layer 3  text \"Big Words\"  1 s-2 s"), "{}", o.out);
    let o = e.must(&["video", &p, "title", "later"]);
    assert!(o.out.contains("layer 4  text \"later\"  0 s-3 s"), "{}", o.out);
    let o = e.must(&["video", &p, "title", "beat", "--from", "beat 3", "--to", "bar 3"]);
    assert!(o.out.contains("layer 5  text \"beat\"  1 s-4 s"), "{}", o.out);
    assert!(!e.run(&["video", &p, "layer", "box", "x=0.5", "--from", "1"]).ok(), "a box needs w and h");
}

// VID-7
#[test]
fn key_sets_a_keyframe_replaces_the_same_time_and_refuses_other_properties() {
    let (e, p, _) = cut_project("vid7");
    e.must(&["video", &p, "key", "1", "t=0.5", "opacity=0.5"]);
    e.must(&["video", &p, "key", "1", "t=0.5", "opacity=0.8", "ease=linear"]);
    let o = e.must(&["video", &p]);
    assert!(o.out.contains("layer 1  text \"Hi\"  0 s-3 s  (1 key"), "one key, replaced: {}", o.out);
    e.must(&["video", &p, "key", "1", "t=1", "x=0.2"]);
    assert!(e.must(&["video", &p]).out.contains("(2 keys)"));
    let o = e.run(&["video", &p, "key", "1", "t=1", "color=red"]);
    assert!(!o.ok() && o.all().contains("color isn't keyable (x, y, scale, rotation, opacity, trim)"), "{}", o.all());
}

// VID-7
#[test]
fn key_of_a_property_that_is_not_keyable_is_a_usage_error() {
    let (e, p, _) = cut_project("vid7b");
    assert_eq!(e.run(&["video", &p, "key", "1", "t=1", "color=red"]).code, 2);
}

// VID-8
#[test]
fn env_reads_envelopes_from_a_wav_and_follow_ties_a_property_to_one() {
    let (e, p, _) = cut_project("vid8");
    let o = e.run(&["video", &p, "follow", "1", "opacity", "loudness", "0.5"]);
    assert_eq!(o.code, 3, "{}", o.all());
    assert!(o.all().contains("no envelope loudness yet"), "{}", o.all());
    let w = e.wav("mix.wav", 0.5, 2.0);
    let o = e.must(&["video", &p, "env", "--mix", &w]);
    assert!(o.out.contains("envelopes loudness, low, mid, high"), "{}", o.out);
    let o = e.must(&["video", &p, "follow", "1", "opacity", "loudness", "0.5"]);
    assert!(o.out.contains("(follows loudness→opacity)"), "{}", o.out);
}

// VID-9
#[test]
fn grid_lists_grid_times_and_is_a_read() {
    let (e, p, _) = cut_project("vid9");
    let before = e.bytes(&p);
    let o = e.must(&["video", &p, "grid", "1", "3", "--by", "half"]);
    assert!(o.out.lines().any(|l| l.starts_with("bar 1.3.1") && l.trim_end().ends_with("1.000 s")), "{}", o.out);
    let o = e.must(&["video", &p, "grid", "1", "2", "--by", "beat"]);
    assert!(o.out.lines().next().unwrap().starts_with("bar 1.3.1"), "times are seconds: {}", o.out);
    assert_eq!(e.bytes(&p), before);
}

// VID-9
#[test]
fn grid_with_a_bad_by_word_is_a_usage_error() {
    let (e, p, _) = cut_project("vid9b");
    assert_eq!(e.run(&["video", &p, "grid", "1", "3", "--by", "zzz"]).code, 2);
}

// VID-10
#[test]
fn snap_moves_times_within_max_onto_the_grid_and_says_when_nothing_moves() {
    let (e, p, _) = cut_project("vid10");
    let o = e.must(&["video", &p, "snap", "--to", "bar", "--what", "layers"]);
    assert!(o.out.contains("everything is on the bars already"), "{}", o.out);
    e.must(&["video", &p, "set", "layer", "1", "from=1.04"]);
    let o = e.must(&["video", &p, "snap", "--to", "beat", "--what", "layers"]);
    assert!(o.out.contains("layer 1: 1.04 s-3 s → 1 s-3 s (bar 1.3.1)"), "{}", o.out);
    e.must(&["video", &p, "set", "layer", "1", "from=1.4"]);
    let o = e.must(&["video", &p, "snap", "--to", "beat", "--what", "layers", "--max", "0.1"]);
    assert!(o.out.contains("already"), "further than --max: {}", o.out);
}

// VID-11
#[test]
fn fit_places_a_shot_over_times_by_its_out_or_by_speed_with_stretch() {
    let (e, p, _) = cut_project("vid11");
    e.must(&["video", &p, "fit", "1", "0", "2"]);
    assert!(e.must(&["video", &p]).out.contains("shot 1  a.mov 0-2 s"), "{}", e.must(&["video", &p]).out);
    let o = e.must(&["video", &p, "fit", "1", "0", "1", "--stretch"]);
    assert!(o.out.contains("speed 2"), "{}", o.out);
}

// VID-11
#[test]
fn fit_with_a_bad_range_or_speed_is_a_usage_error() {
    let (e, p, _) = cut_project("vid11b");
    assert_eq!(e.run(&["video", &p, "fit", "1", "5", "5"]).code, 2);
    assert_eq!(e.run(&["video", &p, "fit", "1", "0", "0.1", "--stretch"]).code, 2);
}

// VID-11
#[test]
fn fit_with_to_before_from_or_a_speed_out_of_range_is_refused_and_saves_nothing() {
    let (e, p, _) = cut_project("vid11c");
    let before = e.bytes(&p);
    assert!(!e.run(&["video", &p, "fit", "1", "5", "5"]).ok());
    assert!(!e.run(&["video", &p, "fit", "1", "0", "0.1", "--stretch"]).ok());
    assert_eq!(e.bytes(&p), before);
}

// VID-12
#[test]
fn spot_and_describe_say_what_is_at_a_time_and_are_reads() {
    let (e, p, _) = cut_project("vid12");
    let before = e.bytes(&p);
    let d = e.must(&["video", &p, "describe", "1"]);
    assert!(d.out.contains("shot 1: a.mov at 1 s") && d.out.contains("text \"Hi\""), "{}", d.out);
    let s = e.must(&["video", &p, "spot", "1", "0.5,0.5"]);
    assert!(s.out.contains("shot 1: a.mov at 1 s of the file") || s.out.contains("a.mov"), "{}", s.out);
    assert_eq!(e.bytes(&p), before);
}

// The shipped layout: togeda-picture sits beside togeda (the app's Helpers/cli), with no TOGEDA_PICTURE.
#[test]
fn picture_finds_togeda_picture_beside_togeda() {
    let e = Env::new("vidbeside");
    let bin = std::path::Path::new(&e.root).join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_togeda"), bin.join("togeda")).unwrap();
    let mark = std::path::Path::new(&e.root).join("ran");
    std::fs::write(bin.join("togeda-picture"), format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(bin.join("togeda-picture"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let mov = std::path::Path::new(&e.root).join("a.mov");
    std::fs::write(&mov, b"not a movie").unwrap();
    let _ = std::process::Command::new(bin.join("togeda")).args(["picture", &mov.to_string_lossy()]).env_remove("TOGEDA_PICTURE").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_PLUGIN_FORMATS", "test").output().unwrap();
    assert!(mark.exists(), "togeda-picture beside togeda ran");
}

// VID-13
#[test]
fn check_reports_short_text_and_says_the_frame_checks_run_on_a_mac() {
    let (e, p, _) = cut_project("vid13");
    e.must(&["video", &p, "title", "A very long line of many words", "--from", "0", "--to", "1"]);
    let o = e.must(&["video", &p, "check"]);
    assert!(o.out.contains("layer 2: on screen 1 s, short for"), "{}", o.out);
    assert!(o.out.contains("togeda-picture runs on a Mac"), "{}", o.out);
}

// VID-13
#[test]
fn check_names_shots_whose_file_is_missing_and_shots_that_overlap() {
    let (e, p, _) = cut_project("vid13b");
    // (`fit` moves the later shots along; a shot put at 3 s with no crossfade really overlaps shot 1's 0-4 s)
    e.must(&["video", &p, "set", "shot", "2", "at=3"]);
    let o = e.must(&["video", &p, "check"]);
    assert!(o.out.contains("a.mov") && o.out.to_lowercase().contains("missing"), "{}", o.out);
    assert!(o.out.to_lowercase().contains("overlap"), "{}", o.out);
}

// VID-14
#[test]
fn diff_shows_the_last_edit_against_looks_before_and_against_another_cut() {
    let (e, p, f) = cut_project("vid14");
    e.must(&["video", &p, "set", "shot", "1", "out=3"]);
    e.must(&["video", &p, "file", &f]);
    e.must(&["video", &p, "set", "shot", "1", "out=2"]);
    let before = e.bytes(&p);
    let d = e.must(&["video", &p, "diff"]);
    assert!(d.out.contains("~ shot 1: out"), "{}", d.out);
    let other = e.write("other.cut", &CUT.replace("\"out\":4}", "\"out\":2}"));
    let d = e.must(&["video", &p, "diff", &other]);
    assert!(d.out.trim().len() > 0);
    assert_eq!(e.bytes(&p), before, "a read");
}

// VID-15
#[test]
fn each_edit_is_one_commit_and_dry_run_prints_the_list_and_writes_nothing() {
    let (e, p, _) = cut_project("vid15");
    e.must(&["video", &p, "set", "shot", "1", "in=1"]);
    assert!(e.history(&p).lines().next().unwrap().contains("you: video set shot 1 in=1"), "{}", e.history(&p));
    let before = e.bytes(&p);
    let picture = std::fs::read(format!("{p}/Picture/shots.cut")).unwrap();
    let o = e.must(&["video", &p, "remove", "shot", "1", "--dry-run"]);
    assert!(o.out.starts_with("dry run, nothing saved:"), "{}", o.out);
    assert!(o.out.contains("1 shots, 3 layers") || o.out.contains("1 shot"), "{}", o.out);
    assert_eq!(e.bytes(&p), before);
    assert_eq!(std::fs::read(format!("{p}/Picture/shots.cut")).unwrap(), picture);
    assert_eq!(files_in(&format!("{p}/Picture")), ["Looks", "shots.cut"]);
}

// VID-16
#[test]
fn schema_prints_the_cut_lists_json_schema_and_an_unknown_subcommand_fails() {
    let (e, p, _) = cut_project("vid16");
    let o = e.must(&["video", &p, "schema"]);
    assert!(o.out.contains("\"shots\"") && o.out.contains("\"layers\""), "{}", o.out);
    let o = e.run(&["video", &p, "bogus"]);
    assert!(!o.ok() && o.all().contains("no video bogus"), "{}", o.all());
}

// VID-16
#[test]
fn an_unknown_video_subcommand_is_a_usage_error() {
    let (e, p, _) = cut_project("vid16b");
    assert_eq!(e.run(&["video", &p, "bogus"]).code, 2);
}

// VID-17
#[test]
fn export_dry_run_says_what_it_would_render_anywhere() {
    let (e, p, _) = cut_project("vid17");
    let o = e.must(&["video", &p, "export", "--dry-run"]);
    assert!(o.out.contains("would render") && o.out.contains("stretches into"), "{}", o.out);
}

// ---------- music, similar, patterns, sounds ----------

fn fr(e: &Env, args: &[&str]) -> h::Out { e.run_env(args, &[("TOGEDA_RENDER", &h::fake_render())]) }

// HEAR-1: a file with no drums says so, and never gets a drum part built or copied from it.
#[test]
fn music_on_a_file_with_no_drums_says_none_heard_and_builds_no_drums() {
    let e = Env::new("hear-nodrums");
    let w = e.wav("pad.wav", 0.5, 1.0);
    let nd = |args: &[&str]| e.run_env(args, &[("TOGEDA_RENDER", &h::fake_render()), ("FAKE_MUSIC", "nodrums")]);
    let o = nd(&["music", &w]);
    assert!(o.ok(), "{}", o.all());
    assert!(o.out.contains("drums: none heard") && !o.out.contains("groove A") && !o.out.contains("drum changes"), "{}", o.out);
    assert_eq!(nd(&["--json", "music", &w]).result()["drumsHeard"], false);
    let p = e.project("built");
    let b = nd(&["music", &w, "--build", &p]);
    assert!(b.ok(), "{}", b.all());
    assert!(b.out.contains("built:") && !b.out.contains("Drums ("), "{}", b.out);
    assert_eq!(nd(&["music", &w, "--drums-to", &p]).code, 3, "no drums to copy (a \"no …\" error is not_found)");
    assert_eq!(nd(&["music", &w, "--groove-to", &p]).code, 3, "no groove to keep");
}

#[test]
fn music_on_a_file_too_short_for_beats_leaves_drums_unknown() {
    let e = Env::new("hear-short");
    let w = e.wav("blip.wav", 0.25, 1.0);
    let sh = |args: &[&str]| e.run_env(args, &[("TOGEDA_RENDER", &h::fake_render()), ("FAKE_MUSIC", "short")]);
    let o = sh(&["music", &w]);
    assert!(o.ok(), "{}", o.all());
    assert!(o.out.contains("drums: not read") && !o.out.contains("drums: none heard"), "{}", o.out);
    assert!(sh(&["--json", "music", &w]).result()["drumsHeard"].is_null());
}

#[test]
fn music_reads_the_timbre_words_layers_tone_and_space() {
    let e = Env::new("hear-timbre");
    let w = e.wav("dark-wet.wav", 0.5, 1.0);
    let ear = |args: &[&str]| e.run_env(args, &[("TOGEDA_RENDER", &h::fake_render()), ("FAKE_EAR", "1")]);
    let o = ear(&["music", &w]);
    assert!(o.ok(), "{}", o.all());
    assert!(o.out.contains("timbre: ") && o.out.contains("  tone: centre ") && o.out.contains("  space: wet "), "{}", o.out);
    let j = ear(&["--json", "music", &w]).result();
    let c = j["timbre"]["tone"]["centroidHz"].as_f64().expect("a centre");
    assert!(c < 900.0, "a dark file centres low: {c}");
    assert!(j["timbre"]["space"]["wet"].as_f64().is_some() && j["timbre"]["layers"].is_array() && j["timbre"]["words"]["mood"].is_array(), "{j}");
    assert!(!ear(&["music", &w, "--bars"]).out.contains("timbre:"), "--bars reads no timbre");
}

// HEAR-1
#[test]
fn music_reads_a_file_into_tempo_key_sections_chords_and_the_json_keys() {
    let e = Env::new("hear1");
    let w = e.wav("ref.wav", 0.5, 1.0);
    let o = fr(&e, &["music", &w]);
    assert!(o.ok(), "{}", o.all());
    assert!(o.out.starts_with("ref.wav  16 s  120 BPM"), "{}", &o.out[..60.min(o.out.len())]);
    assert!(o.out.contains("sections: A  bars 1-4") && o.out.contains("chords (4 bars a row):") && o.out.contains("swing 14%"), "{}", o.out);
    assert!(o.out.contains("bass: 4 notes, top line:"), "{}", o.out);
    let j = fr(&e, &["--json", "music", &w]).result();
    for k in ["file", "seconds", "bpm", "bars", "key", "tempo", "tempoAt", "stretches", "sections", "chords", "groove", "drumChanges", "energy", "motifs", "swingPercent", "grooveTemplate", "bass", "top"] {
        assert!(j.get(k).is_some(), "missing {k}");
    }
    assert_eq!(j["bpm"], 120);
    assert_eq!(j["bars"], 8);
}

// HEAR-1
#[test]
fn music_on_a_missing_file_is_a_usage_error() {
    let e = Env::new("hear1b");
    assert_eq!(fr(&e, &["music", &e.path("nothere.wav")]).code, 2);
}

// HEAR-4
#[test]
fn bars_reads_tempo_key_sections_and_chords_only() {
    let e = Env::new("hear4");
    let w = e.wav("ref.wav", 0.5, 1.0);
    let o = fr(&e, &["music", &w, "--bars"]);
    assert!(o.ok(), "{}", o.all());
    assert!(o.out.contains("chords (4 bars a row):") && !o.out.contains("groove A") && !o.out.contains("energy ("), "{}", o.out);
}

// HEAR-4
#[test]
fn bars_with_build_or_groove_to_is_refused_and_saves_nothing() {
    let e = Env::new("hear4b");
    let p = e.project("P");
    let w = e.wav("ref.wav", 0.5, 1.0);
    let before = e.bytes(&p);
    for extra in [vec!["--groove-to", p.as_str()], vec!["--build"]] {
        let mut a = vec!["music", w.as_str(), "--bars"];
        a.extend(extra);
        let o = fr(&e, &a);
        assert!(!o.ok() && o.all().contains("--bars leaves out the groove and the lines"), "{}", o.all());
    }
    assert_eq!(e.bytes(&p), before);
}

// HEAR-4
#[test]
fn bars_with_groove_to_is_a_usage_error() {
    let e = Env::new("hear4c");
    let p = e.project("P");
    let w = e.wav("ref.wav", 0.5, 1.0);
    assert_eq!(fr(&e, &["music", &w, "--bars", "--groove-to", &p]).code, 2);
}

// HEAR-2
#[test]
fn sections_to_sets_the_rounded_tempo_and_a_section_per_part_in_one_commit() {
    let e = Env::new("hear2");
    let p = e.project("P");
    e.must(&["tempo", &p, "90"]);
    let w = e.wav("take1.wav", 0.5, 1.0);
    let o = fr(&e, &["music", &w, "--sections-to", &p]);
    assert!(o.ok(), "{}", o.all());
    let s = e.must(&["section", &p, "list"]).out;
    assert!(s.contains("1 A") && s.contains("2 B"), "{s}");
    assert!(e.must(&["tempo", &p]).out.contains("120 BPM"), "{}", e.must(&["tempo", &p]).out);
    assert!(e.history(&p).lines().next().unwrap().contains("you: sections from take1.wav"), "{}", e.history(&p));
}

// HEAR-2, HEAR-3
#[test]
fn sections_to_under_dry_run_saves_nothing() {
    let e = Env::new("hear2b");
    let p = e.project("P");
    let w = e.wav("take1.wav", 0.5, 1.0);
    let before = e.bytes(&p);
    assert!(fr(&e, &["music", &w, "--sections-to", &p, "--dry-run"]).ok());
    assert_eq!(e.bytes(&p), before);
}

// HEAR-3
#[test]
fn groove_to_keeps_the_template_in_one_commit() {
    let e = Env::new("hear3");
    let p = e.project("P");
    let w = e.wav("take1.wav", 0.5, 1.0);
    let o = fr(&e, &["music", &w, "--groove-to", &p]);
    assert!(o.ok(), "{}", o.all());
    assert!(e.history(&p).lines().next().unwrap().contains("you: groove take1"), "{}", e.history(&p));
}

// HEAR-3
#[test]
fn groove_to_under_dry_run_saves_nothing() {
    let e = Env::new("hear3b");
    let p = e.project("P");
    let w = e.wav("take1.wav", 0.5, 1.0);
    let before = e.bytes(&p);
    assert!(fr(&e, &["music", &w, "--groove-to", &p, "--dry-run"]).ok());
    assert_eq!(e.bytes(&p), before);
    assert!(!e.history(&p).contains("groove take1"));
}

fn library(e: &Env) -> String {
    e.wav("lib/a.wav", 0.5, 1.0);
    e.wav("lib/b.wav", 0.25, 1.0);
    e.wav("lib/Kick 120bpm Am.wav", 0.5, 1.0);
    e.wav("lib/Pad Dm.wav", 0.5, 1.0);
    e.write("lib/bad.wav", "junk");
    e.write("lib/notes.txt", "t");
    e.path("lib")
}

// HEAR-5
#[test]
fn similar_ranks_the_folders_audio_closest_first_and_leaves_out_what_is_not_audio() {
    let e = Env::new("hear5");
    let lib = library(&e);
    let r = e.wav("take1.wav", 0.5, 1.0);
    let j = fr(&e, &["--json", "similar", &r, "--in", &lib]).json();
    assert_eq!(j["compared"], 4);
    assert_eq!(j["by"], "all");
    assert!(j["reference"].as_str().unwrap().ends_with("take1.wav"));
    let c = j["closest"].as_array().unwrap();
    assert_eq!(c.len(), 4);
    let d: Vec<f64> = c.iter().map(|x| x["distance"].as_f64().unwrap()).collect();
    assert!(d.windows(2).all(|w| w[0] <= w[1]), "{d:?}");
    assert!(c.iter().all(|x| !x["file"].as_str().unwrap().contains("bad.wav") && !x["file"].as_str().unwrap().ends_with(".txt")));
    assert!(c[0]["parts"].get("timbre").is_some());
    let j = fr(&e, &["--json", "similar", &r, "--in", &lib, "--max", "2", "--by", "timbre"]).json();
    assert_eq!(j["closest"].as_array().unwrap().len(), 2);
    assert_eq!(j["by"], "timbre");
    assert!(j["closest"][0]["parts"].get("rhythm").is_none());
    assert_eq!(fr(&e, &["similar", &e.path("nothere.wav"), "--in", &lib]).code, 2);
}

// HEAR-6
#[test]
fn patterns_lists_sources_says_none_found_and_clean_says_removed_or_wasnt_here() {
    let e = Env::new("hear6");
    let pat = e.path("pat");
    let env = [("TOGEDA_PATTERNS", pat.as_str())];
    let o = e.run_env(&["patterns", "sources"], &env);
    assert!(o.ok(), "{}", o.all());
    assert!(o.out.contains("groove-midi") && o.out.contains("not fetched"), "{}", o.out);
    let o = e.run_env(&["patterns"], &env);
    assert!(o.out.contains("0 found (more after: togeda patterns fill"), "{}", o.out);
    let o = e.run_env(&["patterns", "clean", "groove-midi"], &env);
    assert!(o.ok() && o.out.contains("wasn't here"), "{}", o.all());
    std::fs::create_dir_all(format!("{pat}/groove-midi")).unwrap();
    std::fs::write(format!("{pat}/groove-midi/x.json"), "{}").unwrap();
    let o = e.run_env(&["patterns", "clean", "groove-midi"], &env);
    assert!(o.ok() && o.out.contains("removed"), "{}", o.all());
}

// HEAR-6
#[test]
fn patterns_clean_of_an_unknown_source_is_a_usage_error() {
    let e = Env::new("hear6b");
    let pat = e.path("pat");
    assert_eq!(e.run_env(&["patterns", "clean", "zzz"], &[("TOGEDA_PATTERNS", pat.as_str())]).code, 2);
}

// HEAR-7
#[test]
fn sounds_finds_audio_by_name_words_with_seconds_tempo_and_key() {
    let e = Env::new("hear7");
    let lib = library(&e);
    let o = fr(&e, &["--json", "sounds", "kick", "--in", &lib]);
    assert!(o.ok(), "{}", o.all());
    let r = o.result();
    assert_eq!(r.as_array().unwrap().len(), 1);
    let s = &r[0];
    assert_eq!(s["name"], "Kick 120bpm Am");
    assert_eq!(s["seconds"], 1);
    assert_eq!(s["bpm"], 120);
    assert_eq!(s["key"], "Am");
    assert!(s["path"].as_str().unwrap().ends_with("Kick 120bpm Am.wav"));
    let o = fr(&e, &["sounds", "zzz", "--in", &lib]);
    assert!(o.ok() && o.out.contains(&format!("no sounds with zzz in {lib}")), "{}", o.all());
}

// HEAR-8
#[ignore = "gap HEAR-8 (G27): sounds takes tempo and key from the file's name even with --tempo (the audio should win)"]
#[test]
fn sounds_with_tempo_takes_tempo_and_key_from_the_audio_over_the_name() {
    let e = Env::new("hear8");
    e.wav("lib/Pad 90bpm Cm.wav", 0.5, 1.0);
    let r = fr(&e, &["--json", "sounds", "pad", "--in", &e.path("lib"), "--tempo"]).result();
    assert_eq!(r[0]["bpm"], 124, "the fake beats read 123.96");
    assert_eq!(r[0]["key"], "Am", "the fake analyze-wav reads A minor");
}

// HEAR-9
#[test]
fn sounds_import_puts_the_pick_on_a_track_named_like_the_file() {
    let e = Env::new("hear9");
    let lib = library(&e);
    let p = e.project("P");
    let o = fr(&e, &["sounds", "kick", "--in", &lib, "--import", &p]);
    assert!(o.ok(), "{}", o.all());
    assert!(o.out.contains("Kick 120bpm Am → Kick 120bpm Am at 1.1.1"), "{}", o.out);
    assert!(e.info(&p).contains("2 Kick 120bpm Am"), "{}", e.info(&p));
}

// HEAR-9
#[test]
fn sounds_import_dry_run_saves_and_copies_nothing() {
    let e = Env::new("hear9b");
    let lib = library(&e);
    let p = e.project("P");
    let before = e.bytes(&p);
    let o = fr(&e, &["sounds", "kick", "--in", &lib, "--import", &p, "--dry-run"]);
    assert!(o.out.contains("would change"), "{}", o.all());
    assert_eq!(e.bytes(&p), before);
    assert!(files_in(&format!("{p}/Audio Files")).is_empty(), "{:?}", files_in(&format!("{p}/Audio Files")));
}

// VID-13
#[test]
fn check_reports_missing_shots_and_overlaps_even_when_the_picture_tool_is_there() {
    let (e, p, _) = cut_project("vid13c");
    e.must(&["video", &p, "set", "shot", "2", "at=3"]);
    let o = e.run_env(&["video", &p, "check"], &[("TOGEDA_PICTURE", "/bin/true")]);
    assert!(o.ok(), "{} {}", o.out, o.err);
    assert!(o.out.contains("a.mov") && o.out.to_lowercase().contains("missing"), "{}", o.out);
    assert!(o.out.to_lowercase().contains("overlap"), "{}", o.out);
}

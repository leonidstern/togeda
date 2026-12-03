//! crates/cli/spec/project.md, part 2: alt, fold, schema, guide, agent-brief, brief, batch, selection, show, track,
//! rename, delete, color, return, route, group, vca, mix-group, tidy. Part 1 (global rules, help, new, info, json,
//! version, history, diff) is spec_project.rs. Rules the code breaks today are `#[ignore = "gap …"]`.
#[path = "spec_project_common/mod.rs"]
mod common;
use common::*;
use serde_json::Value;

fn fixture(name: &str) -> String { format!("{}/../fixtures/parity/{name}", env!("CARGO_MANIFEST_DIR")) }
fn track_json(sb: &Sb, p: &str, name: &str) -> Value {
    sb.info(p)["tracks"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("no track {name}")).clone()
}
fn meta_of(sb: &Sb, p: &str, name: &str) -> Value {
    sb.dump(p)["song"]["structure"].as_array().unwrap().iter().find(|s| s["meta"]["name"] == name).unwrap_or_else(|| panic!("no node {name}"))["meta"].clone()
}

// ---------------------------------------------------------------- alt

// ALT-1
#[test]
fn alt_lists_main_and_the_alternatives_sorted_or_says_there_are_none() {
    let sb = Sb::new("alt1");
    let p = sb.new_project("p");
    let none = sb.run(&["alt", &p]).ok();
    assert!(none.out.contains("Main  ") && none.out.contains("no alternatives yet: togeda alt") && none.out.contains("new \"<name>\""), "{}", none.all());
    sb.run(&["alt", &p, "new", "zeta"]).ok();
    sb.run(&["alt", &p, "new", "alpha"]).ok();
    for args in [vec!["alt", p.as_str()], vec!["alt", p.as_str(), "list"]] {
        let out = sb.run(&args).ok().out;
        let l: Vec<&str> = out.lines().collect();
        assert!(l[0].starts_with("Main  ") && l[1..3].iter().any(|x| x.starts_with("alpha  ")) && l[1..3].iter().any(|x| x.starts_with("zeta  ")), "{out}");
        assert_eq!(l[3], "(--alt \"<name>\" on any command works in one)");
    }
    let j = sb.run(&["alt", &p, "--json"]).ok().result();
    let j = j.as_array().unwrap();
    assert_eq!(j.len(), 2);
    for k in ["name", "file", "project"] { assert!(j[0].get(k).is_some(), "{k}"); }
}

// ALT-1
#[test]
#[ignore = "gap NEW: `alt` lists the alternatives newest first, not sorted by name"]
fn alt_lists_the_alternatives_sorted_by_name() {
    let sb = Sb::new("alt1b");
    let p = sb.new_project("p");
    sb.run(&["alt", &p, "new", "zeta"]).ok();
    sb.run(&["alt", &p, "new", "alpha"]).ok();
    let out = sb.run(&["alt", &p]).ok().out;
    let l: Vec<&str> = out.lines().collect();
    assert!(l[1].starts_with("alpha  ") && l[2].starts_with("zeta  "), "{out}");
    let j = sb.run(&["alt", &p, "--json"]).ok().result();
    assert_eq!(j[0]["name"], "alpha");
}

// ALT-2
#[test]
fn alt_new_copies_the_main_with_history_and_versions_and_a_note() {
    let sb = Sb::new("alt2");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["version", &p, "base"]).ok();
    let r = sb.run(&["alt", &p, "new", "v2"]).ok();
    assert!(r.out.contains("made the alternative \"v2\"") && r.out.contains("--alt \"v2\""), "{}", r.all());
    for f in ["Alternatives/v2/v2.togeda", "Alternatives/v2/Backups", "Alternatives/v2/.togeda-alt.json"] { assert!(sb.path(&format!("p/{f}")).exists(), "{f}"); }
    let note: Value = serde_json::from_str(&std::fs::read_to_string(sb.path("p/Alternatives/v2/.togeda-alt.json")).unwrap()).unwrap();
    let (main, alt) = (sb.info(&p), sb.run(&["info", &p, "--alt", "v2", "--json"]).ok().result());
    assert_eq!(note["altOf"], main["project"]);
    assert_eq!(note["project"], alt["project"]);
    assert_ne!(alt["project"], main["project"], "its own project id");
    assert_eq!(alt["tracks"], main["tracks"].clone().as_array().map(|_| alt["tracks"].clone()).unwrap());
    let h = sb.run(&["history", &p, "--alt", "v2"]).ok().out;
    assert!(h.contains("you: track Kick"), "the history came along: {h}");
    assert!(!sb.path("p/Alternatives/v2/Audio Files").exists(), "audio stays in the Main's folder");
    let again = sb.run(&["alt", &p, "new", "v2"]).ok();
    assert!(again.out.contains("\"v2 2\""), "a taken name becomes `v2 2` and says so: {}", again.all());
    assert!(sb.path("p/Alternatives/v2 2/v2 2.togeda").exists());
}

// ALT-2
#[test]
#[ignore = "gap NEW: `alt new` doesn't copy the Main's saved versions"]
fn alt_new_copies_the_mains_versions() {
    let sb = Sb::new("alt2b");
    let p = sb.new_project("p");
    sb.run(&["version", &p, "base"]).ok();
    sb.run(&["alt", &p, "new", "v2"]).ok();
    assert!(sb.run(&["versions", &p, "--alt", "v2"]).ok().out.contains("base"));
}

// ALT-3
#[test]
fn edits_with_alt_change_only_that_alternative() {
    let sb = Sb::new("alt3");
    let p = sb.new_project("p");
    sb.run(&["alt", &p, "new", "v2"]).ok();
    let main_before = std::fs::read(sb.file(&p)).unwrap();
    sb.run(&["track", &p, "Only", "--alt", "v2"]).ok();
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), main_before);
    assert_eq!(sb.tracks(&p), ["Audio 1"]);
    assert_eq!(sb.run(&["info", &p, "--alt", "v2", "--json"]).ok().result()["tracks"].as_array().unwrap().len(), 2);
}

// ALT-4
#[test]
fn alt_rename_moves_the_folder_the_file_and_the_note_and_is_refused_while_the_window_has_it_open() {
    let sb = Sb::new("alt4");
    let p = sb.new_project("p");
    sb.run(&["alt", &p, "new", "v2"]).ok();
    {
        let _win = FakeWindow::start(&sb.path("p/Alternatives/v2"), true, |_, _| Some("ok".into()));
        let r = sb.run_env(&["alt", &p, "rename", "v2", "v3"], &[("TOGEDA_NO_WINDOW", "")]);
        assert_ne!(r.code, 0, "{}", r.all());
        assert!(sb.path("p/Alternatives/v2/v2.togeda").exists(), "nothing renamed");
    }
    let r = sb.run(&["alt", &p, "rename", "v2", "v3"]).ok();
    assert!(r.out.contains("renamed to \"v3\""), "{}", r.all());
    assert!(sb.path("p/Alternatives/v3/v3.togeda").exists() && !sb.path("p/Alternatives/v2").exists());
    let note: Value = serde_json::from_str(&std::fs::read_to_string(sb.path("p/Alternatives/v3/.togeda-alt.json")).unwrap()).unwrap();
    assert_eq!(note["name"], "v3");
    sb.run(&["info", &p, "--alt", "v3"]).ok();
}

// ALT-5
#[test]
fn alt_without_its_words_is_usage() {
    let sb = Sb::new("alt5");
    let p = sb.new_project("p");
    sb.run(&["alt", &p, "new"]).code(2);
    sb.run(&["alt", &p, "rename", "x"]).code(2);
}

// ALT-5
#[test]
#[ignore = "gap ALT-5: an unknown alt op (`delete`) exits 1, not 2"]
fn alt_with_an_unknown_op_is_usage() {
    let sb = Sb::new("alt5b");
    let p = sb.new_project("p");
    sb.run(&["alt", &p, "delete"]).code(2);
}

// ---------------------------------------------------------------- fold

fn fold_setup(sb: &Sb) -> (String, String) {
    let main = sb.new_project("Beat");
    let v2 = sb.p("Beat v2");
    sb.run(&["new", &v2, "--force"]).ok();
    let (a, b) = (sb.wav("a.wav", 1.0, 100), sb.wav("b.wav", 0.5, 40));
    sb.run(&["import", &main, &a]).ok();
    sb.run(&["import", &v2, &a, &b]).ok();
    (main, v2)
}

// FOLD-1, FOLD-2
#[test]
fn fold_moves_a_project_in_as_an_alternative_and_the_rest_goes_to_the_trash() {
    let sb = Sb::new("fold1");
    let (main, v2) = fold_setup(&sb);
    let r = sb.run(&["fold", &main, &v2]).ok();
    assert!(r.out.starts_with("Folded into Beat:"), "{}", r.all());
    assert!(r.out.contains("Beat v2 → alternative \"v2\"") && r.out.contains("1 sound moved") && r.out.contains("1 already there") && r.out.contains("the rest of its folder is in the Trash"), "{}", r.all());
    assert!(sb.path("Beat/Alternatives/v2/v2.togeda").exists());
    assert!(sb.path("Beat/Audio Files/a.wav").exists() && sb.path("Beat/Audio Files/b.wav").exists(), "the missing sound moved in, the other was already there");
    assert!(!sb.path("Beat v2").exists(), "the old folder is gone from its place");
    assert!(sb.path(".Trash/Beat v2").exists(), "…and in the Trash, never deleted");
    assert_eq!(sb.run(&["info", &main, "--alt", "v2", "--json"]).ok().result()["name"], "Beat v2");
}

// FOLD-2
#[test]
fn fold_with_json_lists_what_it_did() {
    let sb = Sb::new("fold2");
    let (main, v2) = fold_setup(&sb);
    let r = sb.run(&["fold", &main, &v2, "--json"]).ok().result();
    let x = &r[0];
    assert_eq!(x["name"], "v2");
    assert_eq!(x["audio"], serde_json::json!({ "moved": 1, "same": 1 }));
    for k in ["from", "project", "bounced", "picture", "alts", "trash"] { assert!(x.get(k).is_some(), "{k}"); }
}

// FOLD-3
#[test]
fn fold_dry_only_says_what_it_would_do() {
    let sb = Sb::new("fold3");
    let (main, v2) = fold_setup(&sb);
    let files = tree(&sb.root);
    let r = sb.run(&["fold", &main, &v2, "--dry"]).ok();
    assert!(r.out.starts_with("Would fold into Beat:") && r.out.contains("to move") && r.out.contains("Nothing moved."), "{}", r.all());
    assert_eq!(tree(&sb.root), files);
}

// FOLD-3, G-11
#[test]
#[ignore = "gap FOLD-3: `fold … --dry-run` folds for real and answers dryRun: true"]
fn fold_with_the_global_dry_run_moves_nothing() {
    let sb = Sb::new("fold3b");
    let (main, v2) = fold_setup(&sb);
    let files = tree(&sb.root);
    let r = sb.run(&["fold", &main, &v2, "--dry-run"]).ok();
    assert!(r.out.contains("Would fold into") && r.out.contains("Nothing moved."), "{}", r.all());
    assert_eq!(tree(&sb.root), files);
}

// FOLD-4
#[test]
fn fold_refuses_fewer_than_two_projects_the_main_itself_and_an_alternative() {
    let sb = Sb::new("fold4");
    let (main, _v2) = fold_setup(&sb);
    sb.run(&["fold", &main]).code(2);
    let files = tree(&sb.root);
    sb.run(&["fold", &main, &main]).code(1);
    sb.run(&["alt", &main, "new", "alt"]).ok();
    let alt = sb.p("Beat/Alternatives/alt");
    let files2 = tree(&sb.root);
    assert_ne!(files, files2);
    sb.run(&["fold", &main, &alt]).code(1);
    assert_eq!(tree(&sb.root), files2, "nothing moved");
}

// FOLD-4
#[test]
fn fold_refuses_a_project_the_window_has_open() {
    let sb = Sb::new("fold4b");
    let (main, v2) = fold_setup(&sb);
    let _win = FakeWindow::start(&sb.path("Beat v2"), true, |_, _| Some("ok".into()));
    let r = sb.run_env(&["fold", &main, &v2], &[("TOGEDA_NO_WINDOW", "")]);
    assert_ne!(r.code, 0, "{}", r.all());
    assert!(sb.path("Beat v2/Beat v2.togeda").exists(), "nothing moved");
}

// G-34, FOLD-4
#[test]
#[ignore = "gap NEW: `fold <main> <missing>` takes the project in the current folder instead of failing not_found"]
fn fold_with_an_unknown_other_project_is_not_found() {
    let sb = Sb::new("fold4c");
    let main = sb.new_project("Beat");
    sb.run(&["new", &sb.p("cwd")]).ok();
    let r = sb.run(&["fold", &main, "Nope", "--dry"]);
    assert_eq!(r.code, 3, "{}", r.all());
}

// ---------------------------------------------------------------- schema

// SCH-1
#[test]
fn schema_prints_plan_error_or_video_and_refuses_no_word_or_an_unknown_one() {
    let sb = Sb::new("sch1");
    for w in ["plan", "error", "video"] {
        let r = sb.run(&["schema", w]).ok();
        let j = r.json();
        assert!(j.is_object(), "{w}");
    }
    assert_eq!(sb.run(&["schema", "error"]).ok().json()["$schema"], "https://json-schema.org/draft/2020-12/schema");
    sb.run(&["schema"]).code(2);
    let r = sb.run(&["schema", "nope"]).code(3);
    assert!(r.err.contains("plan|error|video"), "names the known ones: {}", r.all());
}

// SCH-2
#[test]
fn the_error_schema_code_enum_has_the_five_codes_in_order() {
    let sb = Sb::new("sch2");
    let j = sb.run(&["schema", "error"]).ok().json();
    assert_eq!(j["properties"]["code"]["enum"], serde_json::json!(["usage", "not_found", "locked", "busy", "failed"]));
    let d = j["properties"]["code"]["description"].as_str().unwrap();
    for w in ["usage (exit 2)", "not_found (exit 3)", "locked (exit 4)", "busy (exit 5)", "failed (exit 1)"] { assert!(d.contains(w), "{w}"); }
}

// SCH-2
#[test]
#[ignore = "gap SCH-2: the error schema still says locks are \"in the Plan row\""]
fn the_error_schema_does_not_mention_the_removed_plan_row() {
    let sb = Sb::new("sch2b");
    let out = sb.run(&["schema", "error"]).ok().out;
    assert!(!out.contains("Plan row"), "{out}");
    assert!(out.contains("locked from Claude on their sections"));
}

// ---------------------------------------------------------------- guide, agent-brief

// GUIDE-1, GUIDE-2
#[test]
fn guide_prints_the_skill_without_front_matter_and_lists_its_sections() {
    let sb = Sb::new("guide1");
    let g = sb.run(&["guide"]).ok().out;
    assert!(g.starts_with("# "), "no front matter: {}", &g[..40.min(g.len())]);
    assert!(!g.starts_with("---"));
    let secs = sb.run(&["guide", "--sections"]).ok().out;
    let heads: Vec<&str> = secs.lines().collect();
    assert!(heads.len() >= 5);
    for h in &heads { assert!(g.lines().any(|l| l == format!("## {h}")), "{h}"); }
    let in_guide = g.lines().filter(|l| l.starts_with("## ")).count();
    assert_eq!(in_guide, heads.len());
}

// GUIDE-3
#[test]
fn guide_with_words_prints_the_sections_whose_heading_has_them_in_any_case() {
    let sb = Sb::new("guide3");
    let a = sb.run(&["guide", "check your"]).ok().out;
    let b = sb.run(&["guide", "CHECK YOUR"]).ok().out;
    assert_eq!(a, b);
    assert!(a.starts_with("## Check your work"), "{a}");
    assert_eq!(a.lines().filter(|l| l.starts_with("## ")).count(), 1);
}

// GUIDE-3
#[test]
#[ignore = "gap GUIDE-3: `guide <unknown>` exits 0"]
fn guide_with_an_unknown_word_is_usage() {
    let sb = Sb::new("guide3b");
    let r = sb.run(&["guide", "zzzz"]).code(2);
    assert!(r.err.contains("no section with \"zzzz\"; togeda guide --sections lists them"), "{}", r.all());
}

// GUIDE-3
#[test]
fn guide_with_an_unknown_word_says_which_and_how_to_list_them() {
    let sb = Sb::new("guide3c");
    let r = sb.run(&["guide", "zzzz"]);
    let all = format!("{}{}", r.out, r.err);
    assert!(all.contains("no section with \"zzzz\"; togeda guide --sections lists them"), "{}", r.all());
}

// ABRIEF-1, ABRIEF-2, ABRIEF-3
#[test]
fn agent_brief_is_slim_by_default_full_with_the_flag_or_env_and_needs_no_project() {
    let sb = Sb::new("abrief");
    let before = tree(&sb.root);
    let slim = sb.run(&["agent-brief"]).ok().out;
    let head = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/data/brief_slim_head.txt")).unwrap();
    assert!(slim.starts_with(head.trim_end()), "starts with the slim head");
    for part in ["## Asked from a comment", "## How things are written", "togeda guide <section>", "togeda help <command>"] { assert!(slim.contains(part), "{part}"); }
    assert!(slim.contains("togeda new <folder>") || slim.contains("new <folder>"), "every command's usage");
    let full = sb.run(&["agent-brief", "--full"]).ok().out;
    let by_env = sb.run_env(&["agent-brief"], &[("TOGEDA_BRIEF", "full")]).ok().out;
    assert_eq!(full, by_env);
    assert!(full.len() > slim.len() * 2, "{} vs {}", full.len(), slim.len());
    assert!(full.contains("## Check your work"), "the whole guide");
    assert_eq!(tree(&sb.root), before, "touches no files");
}

// ---------------------------------------------------------------- brief

// BRIEF-1, BRIEF-2
#[test]
fn brief_reads_replaces_appends_and_reads_a_file() {
    let sb = Sb::new("brief");
    let p = sb.new_project("p");
    assert_eq!(sb.run(&["brief", &p]).ok().out.trim(), "no notes yet");
    assert_eq!(sb.run(&["brief", &p, "first"]).ok().out.trim(), "first");
    assert_eq!(sb.run(&["brief", &p]).ok().out.trim(), "first");
    assert_eq!(sb.run(&["brief", &p, "--add", "second"]).ok().out.trim(), "first\nsecond");
    assert_eq!(sb.dump(&p)["song"]["notes"], "first\nsecond");
    std::fs::write(sb.path("n.txt"), "from a file").unwrap();
    assert_eq!(sb.run(&["brief", &p, "--file", &sb.p("n.txt")]).ok().out.trim(), "from a file");
    sb.run(&["brief", &p, "--file", &sb.p("missing.txt")]).code(3);
    assert_eq!(sb.run(&["brief", &p]).ok().out.trim(), "from a file");
}

// BRIEF-3
#[test]
fn brief_with_the_same_text_is_nothing_changed() {
    let sb = Sb::new("brief3");
    let p = sb.new_project("p");
    sb.run(&["brief", &p, "same"]).ok();
    let r = sb.run(&["brief", &p, "same"]).code(1);
    assert!(r.err.contains("nothing changed"), "{}", r.all());
}

// BRIEF-4
#[test]
#[ignore = "gap BRIEF-4: `brief --dry-run` says \"would change nothing\"; Notes are missing from the change lines"]
fn brief_with_dry_run_lists_the_notes_change() {
    let sb = Sb::new("brief4");
    let p = sb.new_project("p");
    let r = sb.run(&["brief", &p, "hello", "--dry-run"]).ok();
    assert!(r.out.contains("~ notes"), "{}", r.all());
    assert_eq!(sb.run(&["brief", &p]).ok().out.trim(), "no notes yet");
}

// ---------------------------------------------------------------- batch

// BATCH-1, BATCH-2
#[test]
fn batch_runs_lines_from_lines_stdin_or_a_file_and_skips_blanks_and_comments() {
    let sb = Sb::new("batch1");
    let p = sb.new_project("p");
    let r = sb.run(&["batch", &p, "--lines", "track A\n\n# a comment\ntrack \"B C\"\ntrack Hi\\ Hat"]).ok();
    assert_eq!(r.out.lines().filter(|l| l.starts_with("track ")).count(), 3, "{}", r.all());
    assert_eq!(sb.tracks(&p), ["Audio 1", "A", "B C", "Hi Hat"]);
    let s = sb.run_stdin(&["batch", &p], "track FromStdin\n").ok();
    assert!(s.out.contains("track FromStdin"));
    let d = sb.run_stdin(&["batch", &p, "-"], "track Dash\n").ok();
    assert!(d.out.contains("track Dash"));
    std::fs::write(sb.path("lines.txt"), "track FromFile\n").unwrap();
    sb.run(&["batch", &p, &sb.p("lines.txt")]).ok();
    assert_eq!(sb.tracks(&p), ["Audio 1", "A", "B C", "Hi Hat", "FromStdin", "Dash", "FromFile"]);
}

// BATCH-2
#[test]
fn batch_prints_each_lines_output_in_order_and_with_json_an_array_and_changes() {
    let sb = Sb::new("batch2");
    let p = sb.new_project("p");
    let plain = sb.run(&["batch", &p, "--lines", "track A\ninfo\ntrack B"]).ok().out;
    let (a, i, b) = (plain.find("track A").unwrap(), plain.find("1 Audio 1").unwrap(), plain.find("track B").unwrap());
    assert!(a < i && i < b, "{plain}");
    let j = sb.run(&["batch", &p, "--lines", "track C\nrename C D", "--json"]).ok().json();
    let res = j["result"].as_array().unwrap();
    assert_eq!(res.len(), 2);
    assert!(res[0].as_str().unwrap().starts_with("track C") && res[1].as_str().unwrap() == "track D");
    assert!(j["changes"].as_array().is_some_and(|c| !c.is_empty()), "{j}");
}

// BATCH-3
#[test]
fn batch_is_one_commit_named_with_its_lines_and_cut_at_the_name_limit() {
    let sb = Sb::new("batch3");
    let p = sb.new_project("p");
    sb.run(&["batch", &p, "--lines", "track A\ntrack B\ninfo"]).ok();
    sb.run(&["batch", &p, "--lines", "track Solo"]).ok();
    let h = sb.history(&p);
    assert!(h.iter().any(|l| l.ends_with("you: batch of 3: track A; track B; info")), "{h:?}");
    assert!(h.iter().any(|l| l.contains("you: ") && l.contains("track Solo")), "{h:?}");
    assert_eq!(h.len(), 3, "each batch is one commit: {h:?}");
    let many: String = (0..60).map(|i| format!("track {}{i}\n", "n".repeat(40))).collect();
    sb.run(&["batch", &p, "--lines", &many]).ok();
    let top = sb.history(&p).remove(0);
    let name = top.split_once("  ").unwrap().1;
    assert!(name.starts_with("you: batch of 60: track ") && name.ends_with("; …"), "{name}");
    assert!(name.chars().count() <= 1250);
}

// BATCH-4
#[test]
fn a_failing_line_fails_the_whole_batch_with_its_own_code_and_saves_nothing() {
    let sb = Sb::new("batch4");
    let p = sb.new_project("p");
    let before = std::fs::read(sb.file(&p)).unwrap();
    let r = sb.run(&["batch", &p, "--lines", "track Fine\ncolor Nope 3\ntrack Never"]);
    assert_ne!(r.code, 0);
    assert!(r.err.starts_with("line 2 (color Nope 3): ") && r.err.contains("(nothing saved)"), "{}", r.all());
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    let u = sb.run(&["batch", &p, "--lines", "track Fine\nbogus x"]).code(2);
    assert!(u.err.contains("line 2") && u.err.contains("no command \"bogus\""), "{}", u.all());
    sb.run(&["batch", &p, "--lines", "batch track X"]).code(2);
    sb.run(&["batch", &p, "--lines", "new somewhere"]).code(2);
    assert_eq!(sb.tracks(&p), ["Audio 1"]);
}

// BATCH-4
#[test]
#[ignore = "gap NEW: a failing batch line loses its error's code (not_found exits 1, not 3)"]
fn a_failing_batch_line_keeps_its_errors_own_code() {
    let sb = Sb::new("batch4b");
    let p = sb.new_project("p");
    sb.run(&["batch", &p, "--lines", "track Fine\ncolor Nope 3"]).code(3);
    sb.run(&["batch", &p, "--lines", "track Fine\ncolor Audio\\ 1 99"]).code(2);
}

// BATCH-5
#[test]
fn a_batch_of_reads_saves_nothing() {
    let sb = Sb::new("batch5");
    let p = sb.new_project("p");
    let (before, files) = (std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p")));
    sb.run(&["batch", &p, "--lines", "info\nversions\nhistory"]).ok();
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    assert_eq!(tree(&sb.path("p")), files, "no backup, no lock left");
}

// BATCH-6
#[test]
#[ignore = "gap BATCH-6: a batch whose writes change nothing exits 0"]
fn a_batch_whose_writes_change_nothing_fails_like_a_single_command() {
    let sb = Sb::new("batch6");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "E"]).ok();
    let r = sb.run(&["batch", &p, "--lines", "rename E E"]).code(1);
    assert!(r.err.contains("nothing changed"), "{}", r.all());
}

// BATCH-7
#[test]
fn batch_with_dry_run_runs_every_line_and_saves_nothing() {
    let sb = Sb::new("batch7");
    let p = sb.new_project("p");
    let (before, files) = (std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p")));
    let j = sb.run(&["batch", &p, "--lines", "track Q\ntrack R", "--dry-run", "--json"]).ok().json();
    assert_eq!(j["dryRun"], true);
    assert_eq!(j["result"].as_array().unwrap().len(), 2);
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    assert_eq!(tree(&sb.path("p")), files);
}

// ---------------------------------------------------------------- selection, show

const SELECTION: &str = r#"{"playhead":"5.1.1","playing":true,"tracks":["Kick","Snare"],"range":{"from":"3","to":"5","tracks":["Kick"]},"clips":[{"name":"Loop","track":"Kick","from":"1","to":"3","id":"abc"}],"notes":{"count":2,"clip":"abc","notes":[{"pitch":"C3","at":0},{"pitch":"D3","at":1}]}}"#;

fn answering(sel: &'static str) -> impl Fn(&str, &[u8]) -> Option<String> + Send + 'static {
    move |ext, bytes| match ext {
        "ask" => {
            let ask: Value = serde_json::from_slice(bytes).unwrap();
            Some(match ask["op"].as_str().unwrap() {
                "selection" => sel.to_string(),
                "show" => serde_json::json!({ "shown": { "from": ask["from"], "to": ask["to"].as_str().unwrap_or(ask["from"].as_str().unwrap()), "track": ask["track"] }, "playing": ask["play"] }).to_string(),
                _ => "unknown".into(),
            })
        }
        _ => Some("ok".into()),
    }
}

// SEL-1, SEL-4
#[test]
fn selection_asks_the_window_and_prints_what_is_selected() {
    let sb = Sb::new("sel1");
    let p = sb.new_project("p");
    let before = std::fs::read(sb.file(&p)).unwrap();
    let win = FakeWindow::start(&sb.path("p"), true, answering(SELECTION));
    let r = sb.run_env(&["selection", &p], &[("TOGEDA_NO_WINDOW", "")]).ok();
    let l: Vec<&str> = r.out.lines().collect();
    assert_eq!(l[0], "playhead 5.1.1 (playing)", "{}", r.all());
    assert_eq!(l[1], "tracks: Kick, Snare");
    assert_eq!(l[2], "range: 3 to 5 on Kick");
    assert_eq!(l[3], "clip Loop on Kick, 1-3  #abc");
    assert_eq!(l[4], "2 notes selected in #abc: C3@0 D3@1");
    assert!(win.log().contains(&"ask".to_string()));
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before, "read only");
}

// SEL-1
#[test]
fn selection_with_nothing_selected_says_so_on_line_two() {
    let sb = Sb::new("sel1b");
    let p = sb.new_project("p");
    let _win = FakeWindow::start(&sb.path("p"), true, answering(r#"{"playhead":"1.1.1","playing":false,"tracks":[]}"#));
    let r = sb.run_env(&["selection", &p], &[("TOGEDA_NO_WINDOW", "")]).ok();
    assert_eq!(r.out.trim(), "playhead 1.1.1\nnothing selected");
}

// SEL-2
#[test]
fn selection_with_json_gives_the_windows_answer_keys_in_its_order() {
    let sb = Sb::new("sel2");
    let p = sb.new_project("p");
    let _win = FakeWindow::start(&sb.path("p"), true, answering(SELECTION));
    let r = sb.run_env(&["selection", &p, "--json"], &[("TOGEDA_NO_WINDOW", "")]).ok();
    assert!(r.out.contains(r#""result":{"playhead":"5.1.1","playing":true,"tracks":["Kick","Snare"],"range":"#), "{}", r.all());
}

// SEL-3
#[test]
fn selection_with_no_window_says_to_open_the_project_in_the_app() {
    let sb = Sb::new("sel3");
    let p = sb.new_project("p");
    let r = sb.run(&["selection", &p]).code(1);
    assert!(r.err.contains("the project isn't open in the Togeda app here: open it there first"), "{}", r.all());
}

// SEL-3
#[test]
#[ignore = "gap SEL-3: the older-page message exits 5 (busy) though retrying won't help until Restart"]
fn selection_with_an_older_page_says_to_click_restart_and_exits_1() {
    let sb = Sb::new("sel3b");
    let p = sb.new_project("p");
    let _win = FakeWindow::start(&sb.path("p"), false, answering(SELECTION));
    let r = sb.run_env(&["selection", &p], &[("TOGEDA_NO_WINDOW", "")]).code(1);
    assert!(r.err.contains("click Restart"), "{}", r.all());
}

// SEL-3
#[test]
fn selection_with_an_older_page_says_to_click_restart() {
    let sb = Sb::new("sel3c");
    let p = sb.new_project("p");
    let _win = FakeWindow::start(&sb.path("p"), false, answering(SELECTION));
    let r = sb.run_env(&["selection", &p], &[("TOGEDA_NO_WINDOW", "")]);
    assert_ne!(r.code, 0);
    assert!(r.err.contains("click Restart"), "{}", r.all());
}

// SHOW-1, SHOW-3
#[test]
fn show_asks_the_window_to_select_bars_and_prints_what_was_shown() {
    let sb = Sb::new("show1");
    let p = sb.new_project("p");
    let before = std::fs::read(sb.file(&p)).unwrap();
    let _win = FakeWindow::start(&sb.path("p"), true, answering(SELECTION));
    let env = [("TOGEDA_NO_WINDOW", "")];
    assert_eq!(sb.run_env(&["show", &p, "17-25"], &env).ok().out.trim(), "shown 17 to 25");
    assert_eq!(sb.run_env(&["show", &p, "9", "--track", "Kick", "--play"], &env).ok().out.trim(), "shown 9 to 9 on Kick, playing");
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before, "read only");
    let none = sb.run(&["show", &p, "3"]).code(1);
    assert!(none.err.contains("isn't open in the Togeda app here"), "{}", none.all());
}

// SHOW-2
#[test]
#[ignore = "gap SHOW-2: `show` without bars exits 1, not 2"]
fn show_without_bars_is_usage() {
    let sb = Sb::new("show2");
    let p = sb.new_project("p");
    sb.run(&["show", &p]).code(2);
}

// ---------------------------------------------------------------- track, rename, delete, color

// TRK-1
#[test]
fn track_adds_an_audio_track_at_the_end_or_after_another_and_defaults_to_audio() {
    let sb = Sb::new("trk1");
    let p = sb.new_project("p");
    let r = sb.run(&["track", &p, "Kick"]).ok();
    assert!(r.out.starts_with("track Kick  "), "{}", r.all());
    sb.run(&["track", &p, "Snare"]).ok();
    sb.run(&["track", &p, "Hat", "--after", "Audio 1"]).ok();
    assert_eq!(sb.tracks(&p), ["Audio 1", "Hat", "Kick", "Snare"]);
    assert!(sb.run(&["track", &p]).ok().out.starts_with("track Audio  "));
    assert_eq!(sb.tracks(&p).last().unwrap(), "Audio");
    assert_eq!(track_json(&sb, &p, "Hat")["kind"], "audio");
}

// TRK-2
#[test]
#[ignore = "gap TRK-2: duplicate track names are made"]
fn a_taken_track_name_gets_a_number() {
    let sb = Sb::new("trk2");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["track", &p, "Kick"]).ok();
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick", "Kick 2"]);
}

// TRK-3
#[test]
fn track_after_an_unknown_track_is_not_found() {
    let sb = Sb::new("trk3");
    let p = sb.new_project("p");
    let r = sb.run(&["track", &p, "X", "--after", "nope"]).code(3);
    assert!(r.err.contains("no track \"nope\""), "{}", r.all());
    assert_eq!(sb.tracks(&p), ["Audio 1"]);
}

// REN-1
#[test]
fn rename_renames_a_track_or_a_clip() {
    let sb = Sb::new("ren1");
    let p = sb.new_project("p");
    let w = sb.wav("a.wav", 1.0, 100);
    sb.run(&["import", &p, &w, "--track", "Audio 1"]).ok();
    sb.run(&["track", &p, "Kick"]).ok();
    assert_eq!(sb.run(&["rename", &p, "Kick", "Kick In"]).ok().out.trim(), "track Kick In");
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick In"]);
    let clip = track_json(&sb, &p, "Audio 1")["clips"][0]["id"].as_str().unwrap().to_string();
    let r = sb.run(&["rename", &p, &format!("#{clip}"), "Take 1"]).ok();
    assert_eq!(r.out.trim(), "clip Take 1");
    assert_eq!(track_json(&sb, &p, "Audio 1")["clips"][0]["name"], "Take 1");
}

// REN-2
#[test]
fn rename_with_project_sets_the_projects_name_and_keeps_folder_and_file() {
    let sb = Sb::new("ren2");
    let p = sb.new_project("p");
    assert_eq!(sb.run(&["rename", &p, "New Name", "--project"]).ok().out.trim(), "project New Name");
    assert_eq!(sb.info(&p)["name"], "New Name");
    assert_eq!(sb.dump(&p)["song"]["meta"]["name"], "New Name");
    assert!(sb.path("p/p.togeda").exists());
}

// REN-3
#[test]
#[ignore = "gap REN-3: `rename <p> <track>` with no new name renames the track to an empty name"]
fn rename_without_a_new_name_is_usage() {
    let sb = Sb::new("ren3");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["rename", &p, "Kick"]).code(2);
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick"]);
}

// REN-4
#[test]
fn rename_to_the_same_name_is_nothing_changed() {
    let sb = Sb::new("ren4");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    let r = sb.run(&["rename", &p, "Kick", "Kick"]).code(1);
    assert!(r.err.contains("nothing changed"), "{}", r.all());
}

// REN-4, TRK-2
#[test]
#[ignore = "gap TRK-2: duplicate track names are made (rename onto a taken name too)"]
fn rename_onto_a_taken_track_name_gets_a_number() {
    let sb = Sb::new("ren4b");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["track", &p, "Snare"]).ok();
    sb.run(&["rename", &p, "Snare", "Kick"]).ok();
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick", "Kick 2"]);
}

// REN-5
#[test]
fn tracks_are_found_by_exact_name_and_by_one_based_number() {
    let sb = Sb::new("ren5");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["track", &p, "Snare"]).ok();
    sb.run(&["rename", &p, "2", "Kick 2nd"]).ok();
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick 2nd", "Snare"]);
    let id = track_json(&sb, &p, "Snare")["id"].as_str().unwrap().to_string();
    sb.run(&["rename", &p, &id, "Snare by id"]).ok();
    sb.run(&["rename", &p, "Snare by id", "Snare"]).ok();
    sb.run(&["rename", &p, "9", "X"]).code(3);
}

// REN-5
#[test]
#[ignore = "gap REN-5: track names are case-sensitive (\"kick\" not found)"]
fn a_track_is_found_by_a_name_that_matches_in_any_case_when_only_one_does() {
    let sb = Sb::new("ren5b");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["rename", &p, "kick", "Kick In"]).ok();
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick In"]);
}

// DEL-1
#[test]
fn delete_removes_a_track_softly_and_its_clips_no_longer_show() {
    let sb = Sb::new("del1");
    let p = sb.new_project("p");
    let w = sb.wav("a.wav", 1.0, 100);
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["import", &p, &w, "--track", "Kick"]).ok();
    assert_eq!(sb.run(&["delete", &p, "Kick"]).ok().out.trim(), "track Kick deleted");
    assert_eq!(sb.tracks(&p), ["Audio 1"]);
    let node = sb.dump(&p)["song"]["structure"].as_array().unwrap().iter().find(|s| s["meta"]["name"] == "Kick").unwrap().clone();
    assert!(node["meta"]["deleted"].is_object(), "kept in the doc as deleted: {node}");
    assert!(sb.run(&["info", &p]).ok().out.lines().all(|l| !l.contains("1s")), "its clip is gone from info");
}

// DEL-2
#[test]
fn delete_with_clip_ids_removes_those_clips() {
    let sb = Sb::new("del2");
    let p = sb.new_project("p");
    let (a, b) = (sb.wav("a.wav", 1.0, 100), sb.wav("b.wav", 1.0, 60));
    sb.run(&["import", &p, &a, &b, "--track", "Audio 1"]).ok();
    let ids: Vec<String> = track_json(&sb, &p, "Audio 1")["clips"].as_array().unwrap().iter().map(|c| format!("#{}", c["id"].as_str().unwrap())).collect();
    assert_eq!(ids.len(), 2);
    let r = sb.run(&["delete", &p, &ids[0], &ids[1]]).ok();
    assert_eq!(r.out.trim(), "2 clip(s) deleted");
    assert!(track_json(&sb, &p, "Audio 1")["clips"].as_array().unwrap().is_empty());
}

// DEL-3
#[test]
fn delete_refuses_a_clip_or_a_track_holding_notes_locked_for_agents() {
    let sb = Sb::new("del3");
    std::fs::copy(fixture("midi.togeda"), sb.path("m.togeda")).unwrap();
    let f = sb.p("m.togeda");
    let before = std::fs::read(&f).unwrap();
    let c = sb.run(&["delete", &f, "#AIilAwrySC2-niLD"]).code(1);
    assert!(c.err.contains("locked for agents"), "{}", c.all());
    let t = sb.run(&["delete", &f, "Lead"]).code(1);
    assert!(t.err.contains("locked for agents"), "{}", t.all());
    assert_eq!(std::fs::read(&f).unwrap(), before, "nothing deleted");
    sb.run(&["delete", &f, "#FJFwWWpDYxlUWGWO"]).ok();
}

// DEL-4
#[test]
#[ignore = "gap DEL-4: `delete <p>` with no target looks for a track named \"\" and says not_found (exit 3), not usage"]
fn delete_without_a_target_is_usage() {
    let sb = Sb::new("del4");
    let p = sb.new_project("p");
    sb.run(&["delete", &p]).code(2);
    assert_eq!(sb.tracks(&p), ["Audio 1"]);
}

// COL-1, COL-2
#[test]
fn color_sets_a_tracks_color_slot_and_refuses_bad_values() {
    let sb = Sb::new("col");
    let p = sb.new_project("p");
    sb.run(&["track", &p, "Kick"]).ok();
    sb.run(&["color", &p, "Kick", "3"]).ok();
    let r = sb.run(&["color", &p, "Kick", "4"]).ok();
    assert_eq!(r.out.trim(), "Kick  color 4");
    assert_eq!(meta_of(&sb, &p, "Kick")["color"], 4);
    sb.run(&["color", &p, "Kick", "11"]).ok();
    sb.run(&["color", &p, "Kick", "12"]).code(2);
    sb.run(&["color", &p, "Kick", "-1"]).code(2);
    sb.run(&["color", &p, "Kick", "red"]).code(2);
    sb.run(&["color", &p, "Nope", "1"]).code(3);
    sb.run(&["color", &p, "Kick", "11"]).code(1);
}

// ---------------------------------------------------------------- return, route

// RET-1
#[test]
fn return_adds_a_return_track_up_to_four() {
    let sb = Sb::new("ret1");
    let p = sb.new_project("p");
    for _ in 0..4 { assert_eq!(sb.run(&["return", &p]).ok().out.trim(), "return added"); }
    assert_eq!(sb.info(&p)["returns"].as_array().unwrap().len(), 4);
    assert_eq!(sb.tracks(&p), ["Audio 1"], "returns are not in the track list");
}

// RET-2
#[test]
#[ignore = "gap RET-2: a 5th return fails with \"nothing changed (a protected track, or the same value)\""]
fn a_fifth_return_says_four_is_the_most() {
    let sb = Sb::new("ret2");
    let p = sb.new_project("p");
    for _ in 0..4 { sb.run(&["return", &p]).ok(); }
    let r = sb.run(&["return", &p]).code(1);
    assert!(r.err.contains("4 returns already (the most)"), "{}", r.all());
}

// RET-2
#[test]
fn a_fifth_return_is_refused_and_nothing_is_saved() {
    let sb = Sb::new("ret2b");
    let p = sb.new_project("p");
    for _ in 0..4 { sb.run(&["return", &p]).ok(); }
    let before = std::fs::read(sb.file(&p)).unwrap();
    sb.run(&["return", &p]).code(1);
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
}

// RET-3
#[test]
#[ignore = "gap RET-3: every return is named \"Return\""]
fn each_return_gets_its_own_name() {
    let sb = Sb::new("ret3");
    let p = sb.new_project("p");
    for _ in 0..3 { sb.run(&["return", &p]).ok(); }
    let names: Vec<String> = sb.info(&p)["returns"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Return A", "Return B", "Return C"]);
}

fn routed(sb: &Sb) -> String {
    let p = sb.new_project("p");
    for n in ["Kick", "Snare"] { sb.run(&["track", &p, n]).ok(); }
    p
}

// ROUTE-1, ROUTE-2
#[test]
fn route_prints_where_a_track_plays_and_output_sets_it() {
    let sb = Sb::new("route1");
    let p = routed(&sb);
    assert_eq!(sb.run(&["route", &p, "Kick"]).ok().out.trim(), "Kick → Main");
    assert_eq!(sb.run(&["route", &p, "Kick", "--output", "Snare"]).ok().out.trim(), "Kick → Snare");
    assert_eq!(sb.run(&["route", &p, "Kick"]).ok().out.trim(), "Kick → Snare");
    assert_eq!(sb.run(&["route", &p, "Kick", "--output", "main"]).ok().out.trim(), "Kick → Main");
    sb.run(&["return", &p]).ok();
    let r = sb.run(&["route", &p, "Kick", "--output", "Return"]).ok();
    assert!(r.out.contains("Kick → Return"), "{}", r.all());
}

// ROUTE-1
#[test]
#[ignore = "gap ROUTE-1: a group member's route says \"→ Main\" though it plays into its group"]
fn a_group_members_route_says_its_group() {
    let sb = Sb::new("route1b");
    let p = routed(&sb);
    sb.run(&["group", &p, "Drums", "Kick,Snare"]).ok();
    assert_eq!(sb.run(&["route", &p, "Kick"]).ok().out.trim(), "Kick → Drums");
}

// ROUTE-2
#[test]
#[ignore = "gap ROUTE-2: `route --output` doesn't take return letters A-D as `send` does"]
fn route_output_takes_a_return_letter() {
    let sb = Sb::new("route2");
    let p = routed(&sb);
    sb.run(&["return", &p]).ok();
    let r = sb.run(&["route", &p, "Kick", "--output", "A"]).ok();
    assert!(r.out.contains("Kick → Return"), "{}", r.all());
}

// ROUTE-3
#[test]
fn a_track_cannot_play_into_itself_and_a_return_has_no_output_to_set() {
    let sb = Sb::new("route3");
    let p = routed(&sb);
    sb.run(&["return", &p]).ok();
    let before = std::fs::read(sb.file(&p)).unwrap();
    let s = sb.run(&["route", &p, "Kick", "--output", "Kick"]).code(1);
    assert!(s.err.contains("can't play into itself"), "{}", s.all());
    let r = sb.run(&["route", &p, "Return", "--output", "Kick"]).code(1);
    assert!(r.err.contains("no Output to set"), "{}", r.all());
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
}

// ROUTE-3
#[test]
#[ignore = "gap ROUTE-3: a VCA's Output can be set"]
fn a_vcas_output_cannot_be_set() {
    let sb = Sb::new("route3b");
    let p = routed(&sb);
    sb.run(&["vca", &p, "Bus", "Kick"]).ok();
    sb.run(&["route", &p, "Bus", "--output", "Snare"]).code(1);
}

// ROUTE-4
#[test]
#[ignore = "gap ROUTE-4: feedback loops (Kick → Snare → Kick) are accepted"]
fn a_routing_loop_is_refused_and_nothing_is_saved() {
    let sb = Sb::new("route4");
    let p = routed(&sb);
    sb.run(&["route", &p, "Kick", "--output", "Snare"]).ok();
    let before = std::fs::read(sb.file(&p)).unwrap();
    sb.run(&["route", &p, "Snare", "--output", "Kick"]).code(1);
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
}

// ROUTE-5
#[test]
fn an_unknown_route_target_is_not_found_and_the_same_output_again_changes_nothing() {
    let sb = Sb::new("route5");
    let p = routed(&sb);
    sb.run(&["route", &p, "Kick", "--output", "Nope"]).code(3);
    sb.run(&["route", &p, "Nope", "--output", "Snare"]).code(3);
    sb.run(&["route", &p, "Kick", "--output", "Snare"]).ok();
    let r = sb.run(&["route", &p, "Kick", "--output", "Snare"]).code(1);
    assert!(r.err.contains("nothing changed"), "{}", r.all());
}

// ---------------------------------------------------------------- group

// GRP-1, GRP-2
#[test]
fn group_puts_tracks_inside_a_new_group_track_and_ungroup_puts_them_back() {
    let sb = Sb::new("grp1");
    let p = routed(&sb);
    sb.run(&["track", &p, "Bass"]).ok();
    assert_eq!(sb.run(&["group", &p, "Drums", "Kick,Snare"]).ok().out.trim(), "group Drums: Kick, Snare");
    let out = sb.run(&["info", &p]).ok().out;
    assert!(out.contains("2 Drums  group"), "the group is at the first track's place: {out}");
    assert!(out.contains("Kick  in Drums") && out.contains("Snare  in Drums"), "{out}");
    assert!(!out.contains("Bass  in Drums"));
    assert_eq!(sb.run(&["route", &p, "Drums"]).ok().out.trim(), "Drums → Main");
    // groups nest
    sb.run(&["group", &p, "All", "Drums,Bass"]).ok();
    assert!(sb.run(&["info", &p]).ok().out.contains("Drums  group"), "still a group");
    sb.run(&["group", &p, "--ungroup", "All"]).ok();
    assert_eq!(sb.run(&["group", &p, "--ungroup", "Drums"]).ok().out.trim(), "Drums ungrouped");
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick", "Snare", "Bass"]);
    assert!(!sb.run(&["info", &p]).ok().out.contains(" in "));
}

// GRP-2
#[test]
fn ungroup_of_something_that_is_not_a_group_is_refused() {
    let sb = Sb::new("grp2");
    let p = routed(&sb);
    let r = sb.run(&["group", &p, "--ungroup", "Kick"]).code(1);
    assert!(r.err.contains("isn't a group track"), "{}", r.all());
}

// GRP-3
#[test]
fn group_with_an_unknown_track_is_not_found_and_nothing_is_grouped() {
    let sb = Sb::new("grp3");
    let p = routed(&sb);
    let before = std::fs::read(sb.file(&p)).unwrap();
    sb.run(&["group", &p, "G", "Kick,Nope"]).code(3);
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
}

// GRP-3
#[test]
#[ignore = "gap GRP-3: group without its words exits 1 and the message lacks \"usage:\""]
fn group_without_a_name_or_list_is_usage() {
    let sb = Sb::new("grp3b");
    let p = routed(&sb);
    let r = sb.run(&["group", &p, "Drums"]).code(2);
    assert!(r.err.starts_with("usage:"), "{}", r.all());
    sb.run(&["group", &p]).code(2);
}

// GRP-4
#[test]
#[ignore = "gap NEW: a return in a group's list is not refused with exit 1 (not_found alone, or ignored next to real tracks)"]
fn a_return_cannot_be_grouped() {
    let sb = Sb::new("grp4");
    let p = routed(&sb);
    sb.run(&["return", &p]).ok();
    let before = std::fs::read(sb.file(&p)).unwrap();
    sb.run(&["group", &p, "G", "Return"]).code(1);
    sb.run(&["group", &p, "G", "Return,Kick"]).code(1);
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before, "nothing saved");
}

// GRP-4
#[test]
#[ignore = "gap NEW: a VCA can be put in a group (`group G Bus,Snare` succeeds)"]
fn a_vca_cannot_be_grouped() {
    let sb = Sb::new("grp4b");
    let p = routed(&sb);
    sb.run(&["vca", &p, "Bus", "Kick"]).ok();
    let before = std::fs::read(sb.file(&p)).unwrap();
    sb.run(&["group", &p, "G", "Bus,Snare"]).code(1);
    sb.run(&["group", &p, "G", "Bus"]).code(1);
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before, "nothing saved");
}

// ---------------------------------------------------------------- vca

// VCA-1
#[test]
fn vca_adds_a_fader_only_track_over_the_members_and_mix_moves_it() {
    let sb = Sb::new("vca1");
    let p = routed(&sb);
    assert_eq!(sb.run(&["vca", &p, "Bus", "Kick,Snare"]).ok().out.trim(), "VCA Bus over Kick, Snare");
    sb.run(&["mix", &p, "Bus", "--volume", "-6"]).ok();
    assert_eq!(track_json(&sb, &p, "Bus")["volumeDb"], -6.0);
    assert_eq!(track_json(&sb, &p, "Kick")["volumeDb"], 0.0, "members keep their own faders");
    let m = sb.dump(&p)["song"]["structure"].as_array().unwrap().iter().find(|s| s["meta"]["name"] == "Bus").unwrap().clone();
    assert_eq!(m["meta"]["vca"], true);
    assert_eq!(meta_of(&sb, &p, "Kick")["vcaOf"], m["id"]);
}

// VCA-2
#[test]
fn a_vca_over_a_return_or_another_vca_is_refused() {
    let sb = Sb::new("vca2");
    let p = routed(&sb);
    sb.run(&["return", &p]).ok();
    sb.run(&["vca", &p, "Bus", "Kick"]).ok();
    let before = std::fs::read(sb.file(&p)).unwrap();
    sb.run(&["vca", &p, "X", "Return"]).code(1);
    sb.run(&["vca", &p, "X", "Bus"]).code(1);
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
}

// VCA-2
#[test]
#[ignore = "gap VCA-2: vca without its words exits 1 and the message lacks \"usage:\""]
fn vca_without_its_words_is_usage() {
    let sb = Sb::new("vca2b");
    let p = routed(&sb);
    sb.run(&["vca", &p, "Bus"]).code(2);
    sb.run(&["vca", &p]).code(2);
}

// VCA-3
#[test]
#[ignore = "gap NEW: deleting a VCA leaves its members' `vcaOf` pointing at it"]
fn deleting_a_vca_leaves_members_at_their_faders_and_no_vca_of() {
    let sb = Sb::new("vca3");
    let p = routed(&sb);
    sb.run(&["vca", &p, "Bus", "Kick,Snare"]).ok();
    sb.run(&["delete", &p, "Bus"]).ok();
    assert_eq!(track_json(&sb, &p, "Kick")["volumeDb"], 0.0);
    assert!(meta_of(&sb, &p, "Kick").get("vcaOf").is_none_or(|v| v.is_null()), "{}", meta_of(&sb, &p, "Kick"));
    assert!(meta_of(&sb, &p, "Snare").get("vcaOf").is_none_or(|v| v.is_null()));
}

// ---------------------------------------------------------------- mix-group

// MG-1, MG-2
#[test]
fn mix_group_makes_a_group_and_delete_removes_it_keeping_its_tracks() {
    let sb = Sb::new("mg1");
    let p = routed(&sb);
    assert_eq!(sb.run(&["mix-group", &p, "Vox", "Kick,Snare"]).ok().out.trim(), "mix group Vox: Kick, Snare");
    let m = |n: &str| meta_of(&sb, &p, n);
    assert!(m("Kick")["mix"].is_string() && m("Kick")["mix"] == m("Snare")["mix"], "one shared group id");
    assert_eq!(sb.run(&["mix-group", &p, "--delete", "Vox"]).ok().out.trim(), "mix group Vox deleted (its tracks stay)");
    assert_eq!(sb.tracks(&p), ["Audio 1", "Kick", "Snare"]);
    assert!(m("Kick").get("mix").is_none_or(|v| v.is_null()), "{}", m("Kick"));
}

// MG-2
#[test]
fn deleting_an_unknown_mix_group_is_not_found_and_lists_the_groups() {
    let sb = Sb::new("mg2");
    let p = routed(&sb);
    sb.run(&["mix-group", &p, "Vox", "Kick"]).ok();
    let r = sb.run(&["mix-group", &p, "--delete", "Nope"]).code(3);
    assert!(r.err.contains("no mix group \"Nope\"") && r.err.contains("Vox"), "{}", r.all());
}

// MG-3
#[test]
#[ignore = "gap MG-3: a taken name makes a second group of the same name"]
fn a_mix_group_name_already_used_is_refused_or_joined_never_doubled() {
    let sb = Sb::new("mg3");
    let p = routed(&sb);
    sb.run(&["mix-group", &p, "Vox", "Kick"]).ok();
    let _ = sb.run(&["mix-group", &p, "Vox", "Snare"]);
    let r = sb.run(&["mix-group", &p, "--delete", "Nope"]).code(3);
    assert_eq!(r.err.matches("Vox").count(), 1, "only one group of that name: {}", r.all());
}

// MG-4
#[test]
#[ignore = "gap MG-4: mix-group without its words exits 1 and the message lacks \"usage:\""]
fn mix_group_without_its_words_is_usage() {
    let sb = Sb::new("mg4");
    let p = routed(&sb);
    sb.run(&["mix-group", &p]).code(2);
    sb.run(&["mix-group", &p, "Vox"]).code(2);
}

// MG-5
#[test]
fn a_track_is_in_one_mix_group_at_most_adding_it_to_another_moves_it() {
    let sb = Sb::new("mg5");
    let p = routed(&sb);
    sb.run(&["mix-group", &p, "Vox", "Kick,Snare"]).ok();
    let shared = meta_of(&sb, &p, "Kick")["mix"].clone();
    sb.run(&["mix-group", &p, "Drm", "Kick"]).ok();
    let (k, s) = (meta_of(&sb, &p, "Kick")["mix"].clone(), meta_of(&sb, &p, "Snare")["mix"].clone());
    assert_eq!(s, shared, "Snare stays in Vox");
    assert_ne!(k, shared, "Kick moved to the new group");
}

// ---------------------------------------------------------------- tidy

fn tidy_project(sb: &Sb) -> String {
    let p = sb.new_project("p");
    for n in ["Whoosh A", "Whoosh B", "Whoosh C", "UI Tap", "UI Row", "Bass"] { sb.run(&["track", &p, n]).ok(); }
    p
}

// TIDY-1
#[test]
fn tidy_dry_prints_the_plan_and_writes_nothing() {
    let sb = Sb::new("tidy1");
    let p = tidy_project(&sb);
    let (before, files) = (std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p")));
    let r = sb.run(&["tidy", &p, "--dry"]).ok();
    assert!(r.out.contains("Whooshes (group): Whoosh A, Whoosh B, Whoosh C"), "{}", r.all());
    assert!(r.out.contains("UI (group): UI Tap, UI Row"), "{}", r.all());
    assert!(r.out.contains("kept: Audio 1, Bass"), "{}", r.all());
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    assert_eq!(tree(&sb.path("p")), files);
    let q = sb.new_project("q");
    let none = sb.run(&["tidy", &q, "--dry"]).ok();
    assert_eq!(none.out.trim(), "nothing to tidy: no one-shots for a kit and no tracks that share a name");
}

// TIDY-2
#[test]
fn tidy_puts_tracks_that_share_a_family_into_closed_groups_in_one_commit() {
    let sb = Sb::new("tidy2");
    let p = tidy_project(&sb);
    let r = sb.run(&["tidy", &p, "--no-kit"]).ok();
    assert!(r.out.starts_with("tidy: 7 tracks → 4"), "{}", r.all());
    assert!(r.out.contains("Whooshes (group)") && r.out.contains("kept: "), "{}", r.all());
    let info = sb.run(&["info", &p]).ok().out;
    assert!(info.contains("Whooshes  group (folded)") && info.contains("UI  group (folded)"), "closed groups: {info}");
    assert!(info.contains("Whoosh A  in Whooshes") && info.contains("UI Row  in UI"), "{info}");
    assert!(info.contains("Bass  0.0 dB") && !info.contains("Bass  in "), "Bass is kept");
    let h = sb.history(&p);
    assert_eq!(h.iter().filter(|l| l.contains("tidy")).count(), 1, "{h:?}");
}

// TIDY-4
#[test]
fn a_second_tidy_finds_nothing_says_so_and_saves_nothing() {
    let sb = Sb::new("tidy4");
    let p = tidy_project(&sb);
    sb.run(&["tidy", &p, "--no-kit"]).ok();
    let (before, files) = (std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p")));
    let r = sb.run(&["tidy", &p, "--no-kit"]).ok();
    assert!(r.out.contains("nothing to tidy"), "{}", r.all());
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    assert_eq!(tree(&sb.path("p")), files, "no backup either");
}

// TIDY-5
#[test]
fn tidy_with_dry_run_lists_the_new_group_tracks_and_saves_nothing() {
    let sb = Sb::new("tidy5");
    let p = tidy_project(&sb);
    let (before, files) = (std::fs::read(sb.file(&p)).unwrap(), tree(&sb.path("p")));
    let r = sb.run(&["tidy", &p, "--no-kit", "--dry-run"]).ok();
    assert!(r.out.contains("would change:") && r.out.contains("+ track Whooshes") && r.out.contains("+ track UI"), "{}", r.all());
    assert_eq!(std::fs::read(sb.file(&p)).unwrap(), before);
    assert_eq!(tree(&sb.path("p")), files);
}

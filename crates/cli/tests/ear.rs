//! `match-groove` and `words` through the built `togeda`, with a stand-in togeda-render that answers `music` with a
//! recorded groove (tests/fake-render/fake-render.sh, always: its numbers are asserted).
use std::path::{Path, PathBuf};
use std::process::Command;

fn togeda(args: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_togeda"));
    c.args(args).env("TOGEDA_NO_WINDOW", "1").env("TOGEDA_AUTOSERVE", "0").env("TOGEDA_PLUGIN_FORMATS", "test").env("TOGEDA_NO_SERVE", "1").env("TOGEDA_AGENT", "test");
    for (k, v) in env { c.env(k, v); }
    let out = c.output().expect("togeda runs");
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).trim().to_string())
}
fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("togeda-cli-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn render() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-render/fake-render.sh").to_string_lossy().to_string()
}

#[cfg(unix)]
#[test]
fn match_groove_reads_music_and_keeps_a_profile_groove() {
    let d = scratch("ear");
    let p = d.join("Ear").to_string_lossy().to_string();
    assert!(togeda(&["new", &p], &[]).0);
    let notes = r#"[{"pitch":"kick","at":0,"length":0.25},{"pitch":"snare","at":1,"length":0.25},{"pitch":"kick","at":2,"length":0.25},{"pitch":"hat","at":0.5,"length":0.2}]"#;
    for a in [vec!["midi-track", p.as_str(), "Drum Kit"], vec!["midi-track", &p, "Bass"], vec!["midi", &p, "Drum Kit", "--at", "1", "--bars", "1", "--notes", notes],
        vec!["midi", &p, "Bass", "--at", "1", "--bars", "2", "--notes", r#"[{"pitch":"C1","at":0,"length":2}]"#]] {
        let (ok, out) = togeda(&a, &[]);
        assert!(ok, "{out}");
    }
    let wav = d.join("ref.wav");
    std::fs::write(&wav, b"x").unwrap();
    let taste = d.join("taste");
    std::fs::create_dir_all(&taste).unwrap();
    let r = render();
    let env = [("TOGEDA_RENDER", r.as_str()), ("TOGEDA_TASTE_DIR", taste.to_str().unwrap())];

    let (ok, out) = togeda(&["match-groove", &p, wav.to_str().unwrap()], &env);
    assert!(ok, "{out}");
    assert!(out.starts_with("drums against ref.wav: kick "), "{out}");
    assert!(out.contains("bass: ") && out.contains("its swing 14%") && out.contains("most different bars: "), "{out}");
    let (ok, out) = togeda(&["match-groove", &p, "/no/such.wav"], &env);
    assert!(!ok && out.contains("usage: togeda match-groove"), "{out}");
    let (ok, out) = togeda(&["match-groove", &p, "--like", "Nope"], &env);
    assert!(!ok && out.contains("no taste profile \"Nope\""), "{out}");

    // --like <profile> --keep: the profile's first song with a groove, its template saved as a groove of the project.
    // A drumless song listed first is skipped: its rows are empty and it has no template.
    let pad = d.join("pad-nodrums.wav");
    std::fs::write(&pad, b"x").unwrap();
    std::fs::write(taste.join("Mine.json"), format!(r#"{{"name":"Mine","made":"x","songs":[{{"file":"{}","title":"pad","measures":{{}},"added":"x","via":"file"}},{{"file":"{}","title":"ref","measures":{{}},"added":"x","via":"file"}}]}}"#, pad.display(), wav.display())).unwrap();
    let (ok, out) = togeda(&["match-groove", &p, "--like", "Mine", "--keep"], &env);
    assert!(ok, "{out}");
    assert!(out.starts_with("step chances against Mine: ") && out.contains("groove \"Mine\" kept in the project"), "{out}");
    let (ok, out) = togeda(&["__dump", &p], &[]);
    assert!(ok && out.contains("\"grooves\"") && out.contains("\"Mine\""), "{out}");

    // words: nothing to hear when no example is new and no section's vibe words have examples.
    let (ok, out) = togeda(&["words", &p], &env);
    assert!(ok && out.starts_with("no words shown by example yet"), "{out}");
    std::fs::write(taste.join("words.json"), r#"[{"word":"dark","project":"other","from":1,"to":2,"x":{},"at":1}]"#).unwrap();
    let (ok, out) = togeda(&["words", &p], &env);
    assert!(ok && out == "no new examples here, and no section's vibe words have examples (1 word known: dark)", "{out}");
    // A section's note is its vibe words: "Verse @dark" is compared with dark's examples.
    let (ok, out) = togeda(&["section", &p, "1", "Verse @dark"], &env);
    assert!(ok, "{out}");
    let (ok, out) = togeda(&["words", &p], &env);
    assert!(ok && out.contains("Verse (bars 1-2), \"dark\": sounds like your \"dark\""), "{out}");
    // A bar range marked as a word's example is heard (a dry bounce, then the ear).
    assert!(togeda(&["plan", &p, "--means", "dark=1-2"], &env).0);
    let (ok, out) = togeda(&["words", &p], &env);
    assert!(ok && out.contains("measured \"dark\" from bars 1-2"), "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

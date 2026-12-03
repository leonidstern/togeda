//! Spec docs/specs/editor.md BROWSE rules: browse.rs's listings, names, durations, preview timing and error words.
use editor_core::browse::*;
use serde_json::json;


// EDT-BROWSE-2
#[test]
fn browse_2_a_file_name_splits_at_its_last_dot() {
    assert_eq!(split_ext("Kick 01.wav"), ("Kick 01", "wav"));
    assert_eq!(split_ext("a.b.flac"), ("a.b", "flac"));
}

// EDT-BROWSE-2
#[test]
fn browse_2_a_dotfile_or_a_name_without_a_dot_has_no_extension() {
    assert_eq!(split_ext(".hidden"), (".hidden", ""));
    assert_eq!(split_ext("README"), ("README", ""));
    assert_eq!(split_ext(""), ("", ""));
}

// EDT-BROWSE-3
#[test]
fn browse_3_durations_read_as_minutes_and_seconds() {
    assert_eq!(fmt_seconds(65.0), "1:05");
    assert_eq!(fmt_seconds(600.0), "10:00");
    assert_eq!(fmt_seconds(59.9), "0:59");
}

// EDT-BROWSE-3
#[test]
fn browse_3_a_short_sound_shows_tenths() {
    // the spec said m:ss only; the code shows tenths under ten seconds
    assert_eq!(fmt_seconds(4.2), "0:04.2");
}

// EDT-BROWSE-4
#[test]
fn browse_4_preview_in_tempo_waits_for_the_next_beat() {
    let map = project::tempo::TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
    // 120 bpm at 48 kHz: a beat is 24000 frames; 6000 frames in, 18000 to go
    let d = to_next_beat(&map, 6000.0);
    assert!((d - 18000.0).abs() < 1.0, "{d}");
}

// EDT-BROWSE-4
#[test]
fn browse_4_exactly_on_a_beat_starts_at_once() {
    let map = project::tempo::TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
    assert!(to_next_beat(&map, 24000.0) < 1.0);
}

// EDT-BROWSE-4
#[test]
fn browse_4_a_preview_on_the_beat_says_so_and_ends_after_its_length() {
    let p = Playing { key: "k".into(), title: "Kick".into(), at_ms: 1000.0, delay_s: 0.5, secs: 2.0 };
    assert!(p.on_beat());
    assert_eq!(bar_line(Some(&p), None, true), "Kick · on the beat");
    assert_eq!(p.progress(1000.0), 0.0);
    assert!(!p.over(3000.0));
    assert!(p.over(3500.0));
}

// EDT-BROWSE-4
#[test]
fn browse_4_the_bar_names_what_a_click_would_play_or_what_to_do() {
    assert_eq!(bar_line(None, Some("Snare"), true), "Snare");
    assert_eq!(bar_line(None, None, true), "Click a file to hear it");
    assert_eq!(bar_line(None, None, false), "Preview is off");
}

// EDT-BROWSE-5
#[test]
fn browse_5_a_library_error_is_words() {
    assert_eq!(library_error(Some(401)), "Sign in to see your library.");
    for s in [None, Some(500), Some(404)] {
        let w = library_error(s);
        assert_eq!(w, "Couldn't load your library.");
        assert!(!w.chars().any(|c| c.is_ascii_digit()), "no raw code");
    }
}

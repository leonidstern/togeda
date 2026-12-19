//! Spec "edit" part 3 (crates/cli/spec/edit.md): reverse, consolidate, normalize, strip, hits, split --hits,
//! quantize-audio and export --dawproject. Commands that need togeda-render use the stand-in in tests/fake-render.
mod spec_edit_support;
use serde_json::Value;
use spec_edit_support::*;

/// The samples of a WAV file as floats (16-bit PCM or 32-bit float), and its (format tag, bits, rate).
fn read_wav(path: &std::path::Path) -> (Vec<f32>, (u16, u16, u32)) {
    let b = std::fs::read(path).unwrap();
    let (mut i, mut fmt, mut bits, mut rate) = (12usize, 0u16, 0u16, 0u32);
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let n = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        if id == b"fmt " {
            fmt = u16::from_le_bytes(b[i + 8..i + 10].try_into().unwrap());
            rate = u32::from_le_bytes(b[i + 12..i + 16].try_into().unwrap());
            bits = u16::from_le_bytes(b[i + 22..i + 24].try_into().unwrap());
        } else if id == b"data" {
            let d = &b[i + 8..(i + 8 + n).min(b.len())];
            let s = if fmt == 3 { d.chunks_exact(4).map(|x| f32::from_le_bytes(x.try_into().unwrap())).collect() } else { d.chunks_exact(2).map(|x| i16::from_le_bytes(x.try_into().unwrap()) as f32 / 32768.0).collect() };
            return (s, (fmt, bits, rate));
        }
        i += 8 + n + (n & 1);
    }
    panic!("no data chunk in {}", path.display());
}
fn audio_path(e: &Env, name: &str) -> std::path::PathBuf { std::path::Path::new(&e.proj).join("Audio Files").join(name) }
fn span_of(e: &Env, id: &str) -> Value { e.dump()["song"]["clips"][id]["span"].clone() }
/// A ramp that never repeats inside a second, so a reversal is visible in the samples.
fn ramp(rate: u32, secs: f64) -> Vec<i16> { (0..(rate as f64 * secs) as usize).map(|i| ((i as i64 * 7) % 20000 - 10000) as i16).collect() }
fn gated_wav(e: &Env) -> String { e.wav("gated.wav", 48000, &gated(48000, 8.0, &[(1.0, 3.0), (5.0, 6.0)], 0.5)) }
fn clicks_wav(e: &Env, name: &str, hz: f64) -> String {
    let c = clicks(48000, 8.0, 0.5);
    let t = sine(48000, 8.0, hz, 0.4);
    e.wav(name, 48000, &c.iter().zip(t.iter()).map(|(a, b)| a.saturating_add(*b / 2)).collect::<Vec<_>>())
}

// ---------- reverse ----------

// REV-1
#[test]
fn reverse_writes_a_32_bit_float_48k_file_the_clip_plays_at_the_same_place_and_length() {
    let e = Env::new("rev1");
    let w = e.wav("ramp.wav", 48000, &ramp(48000, 8.0));
    let id = e.import_at(&w, "new", "2");
    let before = e.clips("ramp")[0].clone();
    let r = e.go("reverse", &[&hash(&id)]);
    assert!(r.out.contains("reversed 1 clip: ramp #"), "{}", r.out);
    let (s, (fmt, bits, rate)) = read_wav(&audio_path(&e, "ramp Reversed.wav"));
    assert_eq!((fmt, bits, rate), (3, 32, 48000));
    let (orig, _) = read_wav(&audio_path(&e, "ramp.wav"));
    assert_eq!(s.len(), orig.len(), "the whole file: the clip's part plus up to 2 s each side");
    for k in [0usize, 1, 1000, 123456, orig.len() - 1] { assert!((s[k] - orig[orig.len() - 1 - k]).abs() < 1e-4, "sample {k}"); }
    let after = e.clips("ramp")[0].clone();
    assert_eq!((&before["at"], &before["to"], &before["seconds"]), (&after["at"], &after["to"], &after["seconds"]));
    assert_eq!(after["id"], id.as_str());
}
// REV-2
#[test]
fn pieces_of_one_file_share_one_reversed_file() {
    let e = Env::new("rev2");
    let w = e.wav("ramp.wav", 48000, &ramp(48000, 8.0));
    e.import_at(&w, "new", "1");
    e.go("split", &["ramp", "--at", "3"]);
    let r = e.go("reverse", &["ramp"]);
    assert!(r.out.contains("reversed 2 clips: ramp #"), "{}", r.out);
    let n = e.audio_files().iter().filter(|f| f.contains("Reversed")).count();
    assert_eq!(n, 1, "{:?}", e.audio_files());
}
// REV-3
#[test]
fn reversing_twice_plays_the_original_samples_again() {
    let e = Env::new("rev3");
    let w = e.wav("ramp.wav", 48000, &ramp(48000, 4.0));
    let id = e.import(&w);
    e.go("reverse", &[&hash(&id)]);
    e.go("reverse", &[&hash(&id)]);
    let files = e.audio_files();
    let (orig, _) = read_wav(&audio_path(&e, "ramp.wav"));
    let second = files.iter().find(|f| f.contains("Reversed 2")).unwrap_or_else(|| panic!("{files:?}"));
    let (s, _) = read_wav(&audio_path(&e, second));
    assert_eq!(s.len(), orig.len());
    for k in [0usize, 7, 5000, orig.len() - 1] { assert!((s[k] - orig[k]).abs() < 1e-4, "sample {k}"); }
}

// ---------- consolidate (stand-in bounce) ----------

fn pieces(e: &Env) -> String {
    let w = e.sine("a.wav", 48000, 8.0);
    let id = e.import(&w);
    e.go("split", &[&hash(&id), "--at", "2,3,4"]);
    id
}
// CONS-1
#[test]
fn consolidate_replaces_a_tracks_clips_with_one_named_after_the_first() {
    let e = Env::fake("cons1");
    let id = pieces(&e);
    let r = e.go("consolidate", &["a"]);
    assert!(r.out.starts_with("a: 4 clips from 1.1.1 to 5.1.1 → #"), "{}", r.out);
    assert!(r.out.contains("(Audio Files/a Consolidated.wav)"), "{}", r.out);
    assert!(audio_path(&e, "a Consolidated.wav").exists());
    let c = e.clips("a");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0]["name"], "a");
    assert_ne!(c[0]["id"], id.as_str());
    assert_eq!(span(&c[0]), ("1.1.1".into(), "5.1.1".into()));
}
// CONS-2
#[test]
fn clips_across_the_range_edges_keep_their_outside_parts() {
    let e = Env::fake("cons2");
    let w = e.sine("a.wav", 48000, 8.0);
    e.import(&w);
    let r = e.go("consolidate", &["a", "--from", "2", "--to", "3"]);
    assert!(r.out.starts_with("a: 1 clip from 2.1.1 to 3.1.1 → #") || r.out.starts_with("a: 1 clips from 2.1.1 to 3.1.1 → #"), "{}", r.out);
    let mut c = e.clips("a");
    c.sort_by_key(|x| x["at"].as_str().unwrap().split('.').map(|p| p.parse::<i64>().unwrap()).collect::<Vec<_>>());
    assert_eq!(c.len(), 3, "{c:?}");
    assert_eq!(span(&c[0]), ("1.1.1".into(), "2.1.1".into()));
    assert_eq!(span(&c[1]), ("2.1.1".into(), "3.1.1".into()));
    assert_eq!(span(&c[2]), ("3.1.1".into(), "5.1.1".into()));
}
// CONS-3
#[test]
fn consolidate_refuses_midi_group_and_empty_tracks_naming_the_track() {
    let e = Env::fake("cons3");
    let w = e.sine("a.wav", 48000, 4.0);
    e.import(&w);
    e.go("midi-track", &["Keys"]);
    e.go("track", &["Empty"]);
    e.go("group", &["Bus", "a"]);
    let before = e.bytes();
    for t in ["Keys", "Empty", "Bus"] {
        let r = e.t("consolidate", &[t]);
        assert!(!r.ok() && r.all().contains(t), "{t}: {}", r.all());
    }
    assert_eq!(before, e.bytes());
}

// ---------- normalize ----------

// NORM-1
#[test]
fn normalize_sets_clip_gain_so_the_peak_reaches_minus_one_dbfs() {
    let e = Env::new("norm1");
    let w = gated_wav(&e);
    let id = e.import(&w);
    let r = e.go("normalize", &[&hash(&id)]);
    assert!(r.out.contains("gated  clip gain +5.0 dB (peaks at -1 dBFS)"), "{}", r.out);
    assert_eq!(e.clips("gated")[0]["gainDb"], 5.0);
    let r2 = e.go("normalize", &["gated", "--peak", "-6"]);
    assert!(r2.out.contains("(peaks at -6 dBFS)"), "{}", r2.out);
    assert_eq!(e.clips("gated")[0]["gainDb"], 0.0, "set from the peak, not added to the old gain");
}
// NORM-2
#[test]
fn normalize_loudest_changes_every_clip_by_the_same_amount() {
    let e = Env::new("norm2");
    let loud = e.wav("loud.wav", 48000, &sine(48000, 2.0, 440.0, 0.5));
    let soft = e.wav("soft.wav", 48000, &sine(48000, 2.0, 330.0, 0.25));
    let a = e.import(&loud);
    let b = e.import(&soft);
    e.go("normalize", &[&hash(&a), &hash(&b), "--loudest"]);
    let ga = e.clips("loud")[0]["gainDb"].as_f64().unwrap();
    let gb = e.clips("soft")[0]["gainDb"].as_f64().unwrap();
    assert_eq!(ga, gb, "the balance stays");
    assert!((ga - 5.0).abs() < 0.2, "the loudest (-6 dBFS) reaches -1: {ga}");
}
// NORM-3
#[test]
fn normalize_peak_outside_minus_60_to_0_is_refused_exit_two() {
    let e = Env::new("norm3");
    let w = gated_wav(&e);
    let id = e.import(&w);
    let before = e.bytes();
    for p in ["3", "-70"] {
        let r = e.t("normalize", &[&hash(&id), "--peak", p]);
        assert_eq!(r.code, 2, "{p}: {}", r.all());
        assert!(r.all().contains("--peak: -60 to 0 dBFS"), "{}", r.all());
    }
    assert_eq!(before, e.bytes());
}
// NORM-4
#[test]
fn normalize_of_silent_clips_fails() {
    let e = Env::new("norm4");
    let w = e.wav("silent.wav", 48000, &vec![0i16; 96000]);
    let id = e.import(&w);
    let before = e.bytes();
    let r = e.t("normalize", &[&hash(&id)]);
    assert_eq!(r.code, 1);
    assert!(r.all().contains("those clips are silent: nothing to normalize"), "{}", r.all());
    assert_eq!(before, e.bytes());
}

// ---------- strip ----------

// STRIP-1, STRIP-2
#[test]
fn strip_keeps_the_loud_stretches_with_pre_and_post_and_the_first_piece_keeps_the_id() {
    let e = Env::new("strip1");
    let w = gated_wav(&e);
    let id = e.import(&w);
    let r = e.go("strip", &[&hash(&id)]);
    assert!(r.out.starts_with("stripped 4.8 s of silence (under -48 dB): 2 clips left: #"), "{}", r.out);
    assert!(r.out.contains(&format!("#{id}")), "{}", r.out);
    let c = e.clips("gated");
    assert_eq!(c.len(), 2);
    assert_eq!(c[0]["id"], id.as_str());
    assert_eq!(span(&c[0]), ("1.2.4".into(), "2.3.1".into()), "1 s minus 10 ms to 3 s plus 80 ms");
    assert_eq!(span(&c[1]), ("3.2.4".into(), "4.1.1".into()), "5 s minus 10 ms to 6 s plus 80 ms");
    let s0 = span_of(&e, &id);
    assert!((s0["o"].as_i64().unwrap() - 47520).abs() < 1000, "{s0}");
    assert!((s0["n"].as_i64().unwrap() - 100320).abs() < 1000, "{s0}");
}
// STRIP-1
#[test]
fn strip_joins_short_gaps_and_drops_short_bits() {
    let e = Env::new("strip1b");
    let w = gated_wav(&e);
    let id = e.import(&w);
    // a 2.5 s join keeps the two stretches (2 s apart) in one clip; a 1.5 s minimum drops the 1 s stretch
    e.go("strip", &[&hash(&id), "--silence", "2500"]);
    assert_eq!(e.clips("gated").len(), 1);
    let e2 = Env::new("strip1c");
    let w2 = gated_wav(&e2);
    let id2 = e2.import(&w2);
    e2.go("strip", &[&hash(&id2), "--min", "1500"]);
    let c = e2.clips("gated");
    assert_eq!(c.len(), 1, "{c:?}");
    assert_eq!(c[0]["at"], "1.2.4");
}
// STRIP-3
#[test]
fn strip_separate_cuts_at_the_edges_and_keeps_everything() {
    let e = Env::new("strip3");
    let w = gated_wav(&e);
    let id = e.import(&w);
    let r = e.go("strip", &[&hash(&id), "--separate"]);
    assert!(r.out.starts_with("separated 1 clip into "), "{}", r.out);
    let c = e.clips("gated");
    assert!(c.len() >= 4, "{c:?}");
    assert_eq!(c.first().unwrap()["at"], "1.1.1");
    assert_eq!(c.last().unwrap()["to"], "5.1.1");
}
// STRIP-4
#[test]
fn strip_with_nothing_quiet_enough_changes_nothing() {
    let e = Env::new("strip4");
    let w = e.sine("loud.wav", 48000, 2.0);
    let id = e.import(&w);
    let before = e.bytes();
    let r = e.t("strip", &[&hash(&id)]);
    assert_eq!(r.code, 1, "{}", r.all());
    assert_eq!(before, e.bytes());
}
// STRIP-4
#[test]
fn strip_with_nothing_under_the_threshold_says_so() {
    let e = Env::new("strip4m");
    let w = e.sine("loud.wav", 48000, 2.0);
    let id = e.import(&w);
    let r = e.t("strip", &[&hash(&id)]);
    assert!(r.all().contains("nothing under -48 dB to strip"), "{}", r.all());
}
// STRIP-4
#[test]
fn strip_from_to_works_only_inside_those_bars() {
    let e = Env::new("strip4r");
    let w = gated_wav(&e);
    let id = e.import(&w);
    e.go("strip", &[&hash(&id), "--from", "3", "--to", "4"]);
    let c = e.clips("gated");
    assert_eq!(c[0]["at"], "1.1.1", "material before the range stays: {c:?}");
    assert_eq!(c.last().unwrap()["to"], "5.1.1", "and after it: {c:?}");
    assert!(c.len() >= 2, "{c:?}");
}

// ---------- hits, split --hits (stand-in onsets: 12 fixed hits in a file) ----------

// HITS-1
#[test]
fn hits_lists_each_hit_by_bar_and_seconds_and_a_hit_on_the_first_frame_counts() {
    let e = Env::fake("hits1");
    let w = clicks_wav(&e, "kit.wav", 300.0);
    e.import(&w);
    let before = e.bytes();
    let r = e.go("hits", &["kit"]);
    let lines: Vec<&str> = r.out.lines().collect();
    assert_eq!(lines[0], "kit: 12 hits (sensitivity 50%)", "{}", r.out);
    assert!(lines[1].starts_with("  1.1.1  0.000 s  "), "{}", lines[1]);
    assert!(lines[1].ends_with(" dB"));
    assert_eq!(lines.len(), 13);
    assert_eq!(before, e.bytes(), "read-only");
    let s = e.go("hits", &["kit", "--sensitivity", "80"]);
    assert!(s.out.starts_with("kit: 12 hits (sensitivity 80%)"), "{}", s.out);
}
// HITS-1
#[test]
fn hits_with_lead_lists_only_the_lead_track() {
    let e = Env::fake("hits1l");
    let a = clicks_wav(&e, "kick.wav", 300.0);
    let b = clicks_wav(&e, "snare.wav", 500.0);
    e.import(&a);
    e.import(&b);
    let r = e.go("hits", &["kick", "snare", "--lead", "kick"]);
    assert_eq!(r.out.lines().filter(|l| l.contains("hits (")).count(), 1, "{}", r.out);
    assert!(r.out.starts_with("kick: "), "{}", r.out);
}
// HITS-2
#[test]
fn hits_without_the_render_tool_fails_exit_three() {
    let mut e = Env::new("hits2");
    e.extra.push(("TOGEDA_RENDER".into(), "/no/such/togeda-render".into()));
    let w = clicks_wav(&e, "kit.wav", 300.0);
    e.import(&w);
    let r = e.t("hits", &["kit"]);
    assert_eq!(r.code, 3, "{}", r.all());
}
// HITS-2
#[test]
fn hits_json_gives_a_hits_array() {
    let e = Env::fake("hits2j");
    let w = clicks_wav(&e, "kit.wav", 300.0);
    e.import(&w);
    let j = e.go("hits", &["kit", "--json"]).json();
    let h = j["result"]["hits"].as_array().unwrap_or_else(|| panic!("{j}"));
    assert_eq!(h.len(), 12);
    for k in ["track", "bar", "seconds", "db"] { assert!(h[0].get(k).is_some(), "{k}: {}", h[0]); }
}
// SPLIT-7
#[test]
fn split_hits_cuts_two_ms_before_each_hit_and_moves_nothing() {
    let e = Env::fake("split7");
    let w = clicks_wav(&e, "kit.wav", 300.0);
    let id = e.import(&w);
    let r = e.go("split", &["kit", "--hits"]);
    assert!(r.out.starts_with("separated 1 clip into 12 at 11 hits: #"), "{}", r.out);
    let c = e.clips("kit");
    assert_eq!(c.len(), 12);
    assert_eq!(c[0]["id"], id.as_str());
    let mut offs: Vec<i64> = c.iter().map(|c| span_of(&e, c["id"].as_str().unwrap())["o"].as_i64().unwrap()).collect();
    offs.sort();
    assert_eq!(offs[1], 5800 - 96, "2 ms (96 frames) before the second hit");
    let spans: Vec<(i64, i64)> = c.iter().map(|c| { let s = span_of(&e, c["id"].as_str().unwrap()); (s["o"].as_i64().unwrap(), s["n"].as_i64().unwrap()) }).collect();
    let mut sorted = spans.clone();
    sorted.sort();
    for w in sorted.windows(2) { assert_eq!(w[0].0 + w[0].1, w[1].0, "nothing lost or moved: {sorted:?}"); }
    assert_eq!(sorted.last().map(|x| x.0 + x.1), Some(384000));
}
// SPLIT-7
#[test]
fn split_hits_add_and_remove_fix_hits_by_hand() {
    let e = Env::fake("split7b");
    let w = clicks_wav(&e, "kit.wav", 300.0);
    e.import(&w);
    e.go("split", &["kit", "--hits", "--remove", "2"]);
    assert_eq!(e.clips("kit").len(), 11, "the hit at 2.000 s (bar 2) is gone");
    let e2 = Env::fake("split7c");
    let w2 = clicks_wav(&e2, "kit.wav", 300.0);
    e2.import(&w2);
    e2.go("split", &["kit", "--hits", "--add", "3"]);
    assert_eq!(e2.clips("kit").len(), 13, "a hit added at bar 3 (4.000 s)");
}
// SPLIT-7
#[test]
fn split_hits_lead_must_be_one_of_the_tracks_and_sensitivity_is_clamped() {
    let e = Env::fake("split7d");
    let a = clicks_wav(&e, "kick.wav", 300.0);
    let b = clicks_wav(&e, "snare.wav", 500.0);
    e.import(&a);
    e.import(&b);
    let before = e.bytes();
    let r = e.t("split", &["kick", "--hits", "--lead", "nobody"]);
    assert!(!r.ok());
    assert_eq!(before, e.bytes());
    let l = e.t("split", &["kick", "snare", "--hits", "--lead", "kick", "--sensitivity", "500"]);
    assert!(l.ok(), "{}", l.all());
    assert_eq!(e.clips("kick").len(), e.clips("snare").len(), "a kit stays in phase: the lead's hits cut both");
}

// ---------- quantize-audio ----------

// QA-1, QA-4
#[test]
fn quantize_audio_cuts_every_track_in_the_same_places() {
    let e = Env::fake("qa1");
    let a = clicks_wav(&e, "kick.wav", 300.0);
    let b = clicks_wav(&e, "snare.wav", 500.0);
    e.import(&a);
    e.import(&b);
    let r = e.go("quantize-audio", &["kick", "snare", "--grid", "1/8"]);
    assert!(r.out.starts_with("quantized ") && r.out.contains(" hits of 24 found on kick, snare ("), "{}", r.out);
    assert!(r.out.trim_end().ends_with("cut in the same places on each"), "{}", r.out);
    let (ca, cb) = (e.clips("kick"), e.clips("snare"));
    assert!(ca.len() > 2);
    let starts = |c: &Vec<Value>| c.iter().map(|x| x["at"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(starts(&ca), starts(&cb));
}
// QA-2
#[test]
fn quantize_audio_keeps_the_outer_edges_of_the_range() {
    let e = Env::fake("qa2");
    let a = clicks_wav(&e, "kick.wav", 300.0);
    e.import(&a);
    e.go("quantize-audio", &["kick", "--grid", "1/8"]);
    let c = e.clips("kick");
    assert_eq!(c.first().unwrap()["at"], "1.1.1", "the first piece starts where the audio did: {c:?}");
    assert_eq!(c.last().unwrap()["to"], "5.1.1");
    assert!(c.iter().all(|x| x["seconds"].as_f64().unwrap() > 0.0), "no empty pieces: {c:?}");
    assert!(c.iter().all(|x| !x["at"].as_str().unwrap().starts_with("0.")), "nothing before bar 1: {c:?}");
}
// QA-3
#[test]
fn quantize_audio_warp_places_warp_markers_and_turns_warp_on_in_beats_mode() {
    let e = Env::fake("qa3");
    let a = clicks_wav(&e, "kick.wav", 300.0);
    let id = e.import(&a);
    let r = e.go("quantize-audio", &["kick", "--grid", "1/8", "--warp"]);
    assert!(r.out.trim_end().ends_with("with warp markers"), "{}", r.out);
    let c = e.clips("kick");
    assert_eq!(c.len(), 1, "no cuts");
    assert_eq!(c[0]["id"], id.as_str());
    assert_eq!(c[0]["warp"]["mode"], "beats");
    assert_eq!(c[0]["warp"]["bpm"], 120);
}
// QA-5
#[test]
fn quantize_audio_refuses_a_bad_grid_an_unknown_lead_and_midi_tracks() {
    let e = Env::fake("qa5");
    let a = clicks_wav(&e, "kick.wav", 300.0);
    e.import(&a);
    e.go("midi-track", &["Keys"]);
    let before = e.bytes();
    let g = e.t("quantize-audio", &["kick", "--grid", "foo"]);
    assert!(!g.ok() && g.all().contains("--grid foo: 1/4, 1/8, 1/16, 1/32 or a triplet like 1/16t"), "{}", g.all());
    assert!(!e.t("quantize-audio", &["kick", "--lead", "nobody"]).ok());
    let m = e.t("quantize-audio", &["Keys"]);
    assert!(!m.ok() && m.all().contains("quantize"), "{}", m.all());
    assert_eq!(before, e.bytes());
}
// QA-5
#[test]
fn quantize_audio_with_a_bad_grid_is_a_usage_error() {
    let e = Env::fake("qa5u");
    let a = clicks_wav(&e, "kick.wav", 300.0);
    e.import(&a);
    assert_eq!(e.t("quantize-audio", &["kick", "--grid", "foo"]).code, 2);
}

// ---------- export --dawproject ----------

fn contains(hay: &[u8], needle: &str) -> bool { hay.windows(needle.len()).any(|w| w == needle.as_bytes()) }
fn dawp_project(e: &Env) {
    let w = e.sine("kick.wav", 48000, 2.0);
    e.import_at(&w, "new", "3");
    e.go("auto", &["kick", "vol", "1=0", "5=-6"]);
}
// DAWP-1
#[test]
fn export_dawproject_writes_a_zip_into_bounced_files_and_prints_a_summary() {
    let e = Env::fake("dawp1");
    dawp_project(&e);
    let r = e.go("export", &["--dawproject"]);
    let v: Value = serde_json::from_str(r.out.trim()).unwrap_or_else(|_| panic!("{}", r.out));
    let file = std::path::Path::new(&e.proj).join("Bounced Files/Spec.dawproject");
    assert_eq!(v["file"], file.to_string_lossy().as_ref());
    assert_eq!(v["audioFiles"], 1);
    assert_eq!(v["plugins"], 0);
    assert_eq!(v["automationLanes"], 1);
    assert!(v["report"].is_array());
    let z = std::fs::read(&file).unwrap();
    assert_eq!(&z[..2], b"PK");
    for n in ["project.xml", "metadata.xml", "audio/kick.wav"] { assert!(contains(&z, n), "{n}"); }
}
// DAWP-2
#[test]
fn export_dawproject_with_the_path_before_the_flag_writes_there() {
    let e = Env::fake("dawp2");
    dawp_project(&e);
    let out = e.root.join("out.dawproject");
    e.go("export", &[out.to_str().unwrap(), "--dawproject"]);
    assert!(out.exists());
}
// DAWP-2
#[test]
fn export_dawproject_with_the_path_after_the_flag_writes_there() {
    let e = Env::fake("dawp2b");
    dawp_project(&e);
    let out = e.root.join("out.dawproject");
    e.go("export", &["--dawproject", out.to_str().unwrap()]);
    assert!(out.exists());
}
// DAWP-3
#[test]
fn export_dawproject_refuses_from_and_to_because_it_is_the_whole_project() {
    let e = Env::fake("dawp3");
    dawp_project(&e);
    let part = e.root.join("part.dawproject");
    for flag in ["--from", "--to"] {
        let r = e.t("export", &[part.to_str().unwrap(), "--dawproject", flag, "5"]);
        assert_eq!(r.code, 2, "{}", r.all());
        assert!(r.all().contains("a DAWproject is the whole project"), "{}", r.all());
    }
    assert!(!part.exists());
}
// DAWP-5
#[test]
fn export_dawproject_is_read_only() {
    let e = Env::fake("dawp5");
    dawp_project(&e);
    let before = e.bytes();
    let h = e.history();
    e.go("export", &["--dawproject"]);
    assert_eq!(before, e.bytes());
    assert_eq!(h, e.history());
}
// DAWP-5
#[test]
fn export_dawproject_without_the_render_tool_exits_three() {
    let mut e = Env::new("dawp5n");
    dawp_project(&e);
    e.extra.push(("TOGEDA_RENDER".into(), "/no/such/togeda-render".into()));
    assert_eq!(e.t("export", &["--dawproject"]).code, 3);
}
// DAWP-6
#[test]
fn export_dawproject_to_an_unwritable_path_fails_with_the_system_words() {
    let e = Env::fake("dawp6");
    dawp_project(&e);
    std::fs::write(e.root.join("afile"), b"x").unwrap();
    let r = e.t("export", &[e.root.join("afile/x.dawproject").to_str().unwrap(), "--dawproject"]);
    assert!(!r.ok());
    assert!(r.all().to_lowercase().contains("os error"), "{}", r.all());
}
// DAWP-6
#[test]
fn export_without_a_format_is_a_usage_error() {
    let e = Env::fake("dawp6u");
    dawp_project(&e);
    assert_eq!(e.t("export", &[]).code, 2);
}
// DAWP-7
#[test]
fn export_dawproject_json_result_is_the_object() {
    let e = Env::fake("dawp7");
    dawp_project(&e);
    let j = e.go("export", &["--dawproject", "--json"]).json();
    assert!(j["result"].is_object(), "{j}");
    assert_eq!(j["result"]["audioFiles"], 1);
}

// ---------- bounce and export under a name (#950) ----------

fn bounced(e: &Env, name: &str) -> std::path::PathBuf { std::path::Path::new(&e.proj).join("Bounced Files").join(name) }
// NAME-1
#[test]
fn a_bounce_named_with_a_bare_name_goes_into_bounced_files_as_a_wav() {
    let e = Env::fake("name1");
    dawp_project(&e);
    let v = e.go("bounce", &["Final Mix"]).json();
    let want = bounced(&e, "Final Mix.wav");
    assert_eq!(v["file"], want.to_string_lossy().as_ref());
    assert!(want.exists());
    assert!(!std::path::Path::new(&e.proj).join("Final Mix").exists());
}
// NAME-1
#[test]
fn a_bounce_named_with_out_is_the_same_as_the_name_given_first() {
    let e = Env::fake("name1b");
    dawp_project(&e);
    let v = e.go("bounce", &["--out", "Final Mix.wav"]).json();
    assert_eq!(v["file"], bounced(&e, "Final Mix.wav").to_string_lossy().as_ref());
    assert!(!bounced(&e, "Spec - mix.wav").exists());
}
// NAME-1
#[test]
fn a_bounce_named_after_a_flag_that_takes_no_value_still_takes_the_name() {
    let e = Env::fake("name1c");
    dawp_project(&e);
    e.go("bounce", &["--dry", "Final Mix"]);
    assert!(bounced(&e, "Final Mix.wav").exists());
}
// NAME-2
#[test]
fn stems_under_a_name_go_into_a_folder_of_that_name_in_bounced_files() {
    let e = Env::fake("name2");
    dawp_project(&e);
    e.go("bounce", &["--stems", "Stems for Ann"]);
    let dir = bounced(&e, "Stems for Ann");
    assert!(dir.is_dir(), "{}", dir.display());
    assert!(std::fs::read_dir(&dir).unwrap().count() >= 1);
}
// NAME-3
#[test]
fn a_taken_name_is_refused_and_replace_writes_over_it() {
    let e = Env::fake("name3");
    dawp_project(&e);
    e.go("bounce", &["Final Mix"]);
    let file = bounced(&e, "Final Mix.wav");
    std::fs::write(&file, b"old").unwrap();
    let r = e.t("bounce", &["Final Mix"]);
    assert_eq!(r.code, 2, "{}", r.all());
    assert!(r.all().contains("Bounced Files/Final Mix.wav is taken") && r.all().contains("--replace"), "{}", r.all());
    assert_eq!(std::fs::read(&file).unwrap(), b"old");
    e.go("bounce", &["Final Mix", "--replace"]);
    assert_ne!(std::fs::read(&file).unwrap(), b"old");
}
// NAME-1
#[test]
fn a_dawproject_export_under_a_bare_name_goes_into_bounced_files() {
    let e = Env::fake("name4");
    dawp_project(&e);
    let v = e.go("export", &["--dawproject", "For Bitwig"]).json();
    assert_eq!(v["file"], bounced(&e, "For Bitwig.dawproject").to_string_lossy().as_ref());
    let r = e.t("export", &["--dawproject", "--out", "For Bitwig"]);
    assert_eq!(r.code, 2, "{}", r.all());
}
// NAME-1
#[cfg(target_os = "macos")]
#[test]
fn an_m4a_export_under_a_name_after_the_flag_goes_into_bounced_files() {
    let e = Env::fake("name5");
    dawp_project(&e);
    let r = e.t("export", &["--m4a", "Final Mix"]);
    // The stand-in render's WAV may not encode; the name is what matters: no default-named file.
    assert!(!bounced(&e, "Spec - mix.m4a").exists(), "{}", r.all());
    if r.ok() { assert!(bounced(&e, "Final Mix.m4a").exists(), "{}", r.all()); }
}
// NAME-4
#[test]
fn a_guarded_run_bounces_under_a_bare_name_but_not_outside_the_project() {
    let mut e = Env::fake("name6");
    dawp_project(&e);
    e.extra.push(("TOGEDA_GUARD".into(), e.proj.clone()));
    e.extra.push(("TOGEDA_ASK".into(), "bounce it as Final Mix".into()));
    e.go("bounce", &["Final Mix"]);
    assert!(bounced(&e, "Final Mix.wav").exists());
    let far = e.root.join("Desktop/Final Mix.wav");
    let r = e.t("bounce", &["--out", far.to_str().unwrap()]);
    assert!(!r.ok());
    assert!(r.all().contains("Bounced Files") && r.all().contains("togeda bounce . \"Final Mix\""), "{}", r.all());
    assert!(!far.exists());
}

// ---------- import: time stamps and names (the app's path) ----------

/// A 4 s mono WAV at 48 kHz, sounding throughout, with a BWF time stamp `secs` after midnight.
fn stamped(e: &Env, name: &str, secs: u64) -> String {
    let mut bext = vec![0u8; 602];
    bext[338..346].copy_from_slice(&(secs * 48_000).to_le_bytes());
    let b = togeda_project::audio::pcm_wav(1, 48_000, 16, 4 * 48_000, &[(b"bext", bext)], |i| if i % 2 == 1 { 0x20 } else { 0 });
    let p = e.root.join(name);
    std::fs::write(&p, b).unwrap();
    p.to_string_lossy().to_string()
}
// IMP-11
#[test]
fn a_stamped_wav_lands_at_its_time_unless_at_is_given() {
    let e = Env::new("imp11");
    let w = stamped(&e, "Dialog.wav", 2);
    let r = e.go("import", &[&w]);
    assert!(r.out.contains("Dialog → Dialog at 2.1.1"), "2 s at 120 BPM is bar 2: {}", r.out);
    assert!(r.out.trim_end().ends_with("Placed the file at its time stamp, from 00:00:02."), "{}", r.out);
    let r = e.go("import", &[&w, "--track", "new", "--at", "3"]);
    assert!(r.out.contains("at 3.1.1") && !r.out.contains("time stamp"), "{}", r.out);
}
// IMP-12
#[test]
fn a_trimmed_one_shot_keeps_its_name_and_nothing_half_written_is_left() {
    let e = Env::new("imp12");
    let rate = 48_000usize;
    let b = togeda_project::audio::pcm_wav(1, rate as u32, 16, (20 * rate) as u32, &[], |i| if (5 * rate..5 * rate + rate / 10).contains(&(i / 2)) && i % 2 == 1 { 0x40 } else { 0 });
    let p = e.root.join("Click.wav");
    std::fs::write(&p, b).unwrap();
    let r = e.go("import", &[p.to_str().unwrap()]);
    assert!(r.out.starts_with("Click → Click at "), "{}", r.out);
    assert_eq!(e.audio_files(), vec!["Click.wav".to_string()], "the original's name, no part files");
}

// Grid cuts refuse past 1,000 pieces (Leo 2026-12-04, "refuse"; monkey 2026-12-04)
#[test]
fn split_every_past_the_limit_is_refused_and_changes_nothing() {
    let e = Env::new("splitmax");
    let w = e.sine("long.wav", 8000, 140.0); // 70 bars at 120 BPM
    e.import(&w);
    let before = e.bytes();
    let r = e.t("split", &["long", "--every", "1/32"]);
    assert!(!r.ok(), "{}", r.all());
    assert!(r.all().contains("would make 2,240 pieces; the limit is 1,000."), "{}", r.all());
    assert_eq!(e.bytes(), before, "nothing written");
    e.go("split", &["long", "--every", "bar"]);
    assert_eq!(e.clips("long").len(), 70);
}

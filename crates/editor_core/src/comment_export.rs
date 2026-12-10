//! Export Comments (web comment-export.ts, the CLI's `comments --csv|--mid`): the open comments as a spreadsheet, or
//! as markers in a Standard MIDI File that Pro Tools (memory locations), Cubase and Logic import. Both start at bar 1
//! with the project's tempo and signature. With a picture, the CSV has the timecode too (and where a pin on the
//! picture is), and the MIDI file the timecode of the project's start as an SMPTE offset (Logic and Cubase read it; Pro
//! Tools spots the file there). No window; the app writes the bytes into Bounced Files.
pub use project::comment_export::*;

#[cfg(test)]
mod tc_tests {
    #[test]
    fn a_project_without_a_picture_has_no_timecode_for_its_clips() {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let ed = project::edit::Editor::new(doc, None, "ben", project::edit::Env::fixed(0.0));
        let song = ed.song();
        assert_eq!(super::tick_tc(&song, 0.0), None);
        assert_eq!(super::tc_tick(&song, "01:00:00:00"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::PPQ;
    use serde_json::json;

    fn project() -> (tempfile::TempDir, crate::edit::EditDoc) {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Viewer: Demo").unwrap().togeda;
        (dir, crate::edit::EditDoc::open(&file, "Anna").unwrap())
    }

    #[test]
    fn the_spreadsheet_lists_open_comments_in_timeline_order() {
        let (_d, mut doc) = project();
        let t = doc.song().tracks[0].clone();
        let bar = |n: f64| n * 4.0 * PPQ;
        let a = doc.ed.add_comment(&json!({"k":"time","s":bar(8.0),"e":bar(10.0),"track":t.id}), "Too, \"loud\"", &[], None).unwrap();
        doc.ed.add_comment(&json!({"k":"song"}), "Great", &[], None);
        let done = doc.ed.add_comment(&json!({"k":"time","s":bar(1.0),"e":null,"track":null}), "done", &[], None).unwrap();
        doc.ed.resolve_comment(&done);
        doc.ed.reply(&a, "Fixed", &[]);
        let (song, threads) = (doc.ed.song(), doc.ed.threads());
        assert_eq!(count(&threads, false), 2);
        let text = String::from_utf8(csv(&song, &threads, false)).unwrap();
        let lines: Vec<&str> = text.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert!(lines[0].starts_with("Number,Status,Start (Bars)"));
        assert!(lines[1].starts_with("1,Open,Whole project,,,,,Anna,Great"), "{}", lines[1]);
        assert!(lines[2].starts_with("2,Open,9.1.1,"), "{}", lines[2]);
        assert!(text.contains("\"Too, \"\"loud\"\"\""), "quoted cells");
        assert!(text.contains("Anna: Fixed"));
        assert!(!text.contains(",done,"), "resolved ones stay out");
        assert!(String::from_utf8(csv(&song, &threads, true)).unwrap().contains("Resolved"));
    }

    #[test]
    fn the_midi_file_has_one_marker_per_comment() {
        let (_d, mut doc) = project();
        doc.ed.add_comment(&json!({"k":"time","s":3840.0,"e":null,"track":null}), "Here", &[], None);
        doc.ed.add_comment(&json!({"k":"song"}), "All", &[], None);
        let (song, threads) = (doc.ed.song(), doc.ed.threads());
        let b = midi(&song, &threads, false);
        assert_eq!(&b[..4], b"MThd");
        let s = String::from_utf8_lossy(&b).to_string();
        assert!(s.contains("1 Anna: All (whole project)") && s.contains("2 Anna: Here"), "{s:?}");
        assert!(s.contains("Comments"));
        assert_eq!(u32::from_be_bytes(b[18..22].try_into().unwrap()) as usize, b.len() - 22);
    }

    /// With a picture (its first frame 01:00:01:00 at 24 fps, 3 s into the project), the CSV has timecode columns and
    /// pins' places, and the .mid starts at 00:59:58:00; without one, neither.
    #[test]
    fn with_a_picture_both_carry_its_timecode() {
        let doc = loro::LoroDoc::new();
        let meta = doc.get_map("meta");
        meta.insert("bpm", 120).unwrap();
        meta.insert("rate", 48000).unwrap();
        doc.commit();
        let mut ed = project::edit::Editor::new(doc, None, "ben", project::edit::Env::fixed(0.0));
        ed.add_comment(&json!({"k":"time","s":0.0,"e":null,"track":null}), "Door slam late", &[], None);
        // 10 s to 12 s at 120 BPM, a box on the frame.
        ed.add_comment(&json!({"k":"time","s":19200.0,"e":23040.0,"track":null,"piece":{"k":"spot","x":0.25,"y":0.5,"w":0.1,"h":0.2}}), "Logo", &[], None);
        let plain = (ed.song(), ed.threads());
        let text = String::from_utf8(csv(&plain.0, &plain.1, false)).unwrap();
        assert!(!text.contains("Timecode") && !text.contains("Picture X"));
        let mid = midi(&plain.0, &plain.1, false);
        assert!(!mid.windows(2).any(|w| w == [0xff, 0x54]), "no SMPTE offset");
        ed.add_video_version(&json!({ "id": "v1", "name": "film.mp4", "size": 1, "dur": 120, "w": 1920, "h": 1080, "tc": 86424, "by": "ben" }), Some((24.0, false)));
        ed.set_video_at(3.0);
        let (song, threads) = (ed.song(), ed.threads());
        assert_eq!(start_tc(&song).map(|x| x.0).as_deref(), Some("00:59:58:00"));
        let text = String::from_utf8(csv(&song, &threads, false)).unwrap();
        let rows: Vec<Vec<&str>> = text.trim_start_matches('\u{feff}').trim_end().split("\r\n").map(|r| r.split(',').collect()).collect();
        let col = |n: &str| rows[0].iter().position(|c| *c == n).unwrap();
        assert_eq!((rows[1][col("Start (Timecode)")], rows[1][col("End (Timecode)")]), ("00:59:58:00", ""));
        assert_eq!((rows[2][col("Start (Timecode)")], rows[2][col("End (Timecode)")]), ("01:00:08:00", "01:00:10:00"));
        assert_eq!((rows[2][col("Picture X")], rows[2][col("Picture Height")]), ("0.25", "0.2"));
        assert_eq!(rows[1][col("Picture X")], "");
        let mid = midi(&song, &threads, false);
        let at = mid.windows(3).position(|w| w == [0xff, 0x54, 5]).expect("an SMPTE offset");
        assert_eq!(&mid[at + 3..at + 8], &[0, 59, 58, 0, 0], "00:59:58:00 at 24 fps");
    }

    #[test]
    fn write_puts_the_file_in_bounced_files() {
        let (d, mut doc) = project();
        doc.ed.add_comment(&json!({"k":"song"}), "Hi", &[], None);
        let (song, threads) = (doc.ed.song(), doc.ed.threads());
        let (p, n) = write(d.path(), "Demo", &song, &threads, false, false).unwrap();
        assert_eq!(n, 1);
        assert!(p.ends_with("Bounced Files/Demo Comments.csv") && std::fs::read(&p).unwrap().len() > 20);
    }

    #[test]
    fn files_go_into_bounced_files() {
        assert_eq!(path_in(std::path::Path::new("/p/Song"), "Song", true), std::path::PathBuf::from("/p/Song/Bounced Files/Song Comments.mid"));
    }
}

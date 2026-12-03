//! Comparing two cuts of the picture, frame by frame (web arrange/conform.ts compareCuts). It works on frame
//! fingerprints (16 x 9 brightness per frame, 0..255: the app's `print_of`), so the files are read once and nothing
//! leaves the computer. For each stretch of the new cut it finds the stretch of the old cut it shows: from a frame in
//! the middle it looks for the old frames that look the same, then walks out frame by frame while they still agree.
//! What's left over is looked at the same way until every frame of the new cut is a run or new picture. Old frames no
//! run shows were taken out. The runs that keep their order are the cut's spine; the others moved. Brightness is
//! evened out first, so a regrade between cuts still matches. `project::edit::conform` applies the result.
pub use project::edit::conform::{compare_cuts, Comparison, Prints, Run, PRINT};

/// One line of the Conform sheet: what changed, where in the new cut it is (`at`, frames), and what kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Change { pub kind: Kind, pub at: i64, pub text: String }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Shift, Added, Removed, Moved }

/// "2 s 6 f", "12 frames".
pub fn fmt_len(frames: i64, fps: f64) -> String {
    let n = crate::panels::timecode::nominal(fps).max(1);
    let (s, f) = (frames / n, frames % n);
    if s > 0 { format!("{s} s{}", if f > 0 { format!(" {f} f") } else { String::new() }) } else { format!("{f} frame{}", if f == 1 { "" } else { "s" }) }
}

/// The sheet's lines (pictureEdit.ts changesOf): shifts of the spine, new picture, moved shots and taken-out picture,
/// each with the timecode of the old and the new cut in full. `tc_old` and `tc_new` are the first frames' timecodes.
pub fn changes_of(c: &Comparison, rate: crate::panels::timecode::Rate, tc_old: f64, tc_new: f64, from_label: &str) -> Vec<Change> {
    use crate::panels::timecode::frames_to_tc;
    let fps = rate.fps;
    let new_tc = |f: i64| frames_to_tc(tc_new + f as f64, rate);
    let old_tc = |f: i64| frames_to_tc(tc_old + f as f64, rate);
    let mut out = vec![];
    let mut was = 0;
    for run in c.runs.iter().filter(|r| !r.moved) {
        let by = run.n0 - run.o0;
        if by != was {
            out.push(Change { kind: Kind::Shift, at: run.n0, text: format!("From {} the picture is {} {} than in {from_label}, where it was at {}", new_tc(run.n0), fmt_len(by.abs(), fps), if by > 0 { "later" } else { "earlier" }, old_tc(run.o0)) });
        }
        was = by;
    }
    for (n0, len) in &c.added { out.push(Change { kind: Kind::Added, at: *n0, text: format!("New picture at {}, {}", new_tc(*n0), fmt_len(*len, fps)) }); }
    for run in c.runs.iter().filter(|r| r.moved) {
        out.push(Change { kind: Kind::Moved, at: run.n0, text: format!("Moved: {} from {} in {from_label} to {}", fmt_len(run.len, fps), old_tc(run.o0), new_tc(run.n0)) });
    }
    for (o0, len) in &c.removed {
        // Listed where it was cut out: after the run that showed the frames before it.
        let before = c.runs.iter().rfind(|r| !r.moved && r.o0 + r.len <= *o0);
        out.push(Change { kind: Kind::Removed, at: before.map_or(0, |b| b.n0 + b.len), text: format!("Taken out: {} of {from_label} at {}", fmt_len(*len, fps), old_tc(*o0)) });
    }
    out.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| (a.kind != Kind::Removed).cmp(&(b.kind != Kind::Removed))));
    out
}

/// What the Conform sheet shows and what Conform applies: the cuts' names, the picture's rate and where it played
/// (`at`, seconds: Spot Video after the comparison makes it stale), the comparison and its lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Report { pub from_label: String, pub to_label: String, pub to_id: String, pub fps: f64, pub at: f64, pub comparison: Comparison, pub changes: Vec<Change> }

/// A cut's name in the list of cuts (model.ts versionLabel): "v3" when its file name says so ("Reel 1 v3.mov", "cut_ver02"),
/// else "Cut n" by its place in the list (`i` from 0).
pub fn version_label(name: &str, i: usize) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let b: Vec<char> = stem.chars().collect();
    for at in 0..b.len() {
        if !(b[at] == 'v' || b[at] == 'V') || (at > 0 && b[at - 1].is_alphanumeric() && b[at - 1].is_ascii()) { continue; }
        let word: String = b[at + 1..].iter().take(6).collect::<String>().to_lowercase();
        let skip = if word.starts_with("ersion") { 7 } else if word.starts_with("er") { 3 } else { 1 };
        for skip in [skip, 1] {
            let mut j = at + skip;
            if b.get(j).is_some_and(|c| " _.-".contains(*c)) { j += 1; }
            let digits: String = b[j.min(b.len())..].iter().take_while(|c| c.is_ascii_digit()).collect();
            if (1..=4).contains(&digits.len()) { return format!("v{}", digits.parse::<u32>().unwrap_or(0)); }
        }
    }
    format!("Cut {}", i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::timecode::RATES;

    /// A made-up shot: each frame has its own pattern (a moving bar), so frames differ from each other but a shot played
    /// again looks the same. `seed` makes the shot, `i` the frame in it.
    fn frame(seed: u32, i: u32) -> [f32; PRINT] {
        let mut p = [0f32; PRINT];
        let mut h = seed.wrapping_mul(2654435761).wrapping_add(12345);
        for (k, v) in p.iter_mut().enumerate() {
            h = h.wrapping_mul(1664525).wrapping_add(1013904223);
            let base = ((h >> 16) % 200) as f32 + 20.0;
            // Slow motion inside the shot: a bar sweeping across.
            let (x, y) = ((k % 16) as u32, (k / 16) as u32);
            *v = if x == (i / 3) % 16 && y < 9 { (base + 40.0).min(255.0) } else { base };
        }
        p
    }
    /// shots: (seed, frames). Returns the prints of a cut made of them.
    fn cut(shots: &[(u32, u32)]) -> Vec<(i64, [f32; PRINT])> {
        let mut out = vec![];
        let mut n = 0i64;
        for (seed, len) in shots { for i in 0..*len { out.push((n, frame(*seed, i))); n += 1; } }
        out
    }
    fn go(old: &[(u32, u32)], new: &[(u32, u32)]) -> Comparison { compare_cuts(&cut(old), &cut(new), 24.0, &[]).unwrap() }

    #[test]
    fn a_cut_is_named_by_its_file() {
        assert_eq!(version_label("Reel 1 v3.mov", 0), "v3");
        assert_eq!(version_label("film_ver02.mp4", 0), "v2");
        assert_eq!(version_label("Final-version 12.mov", 4), "v12");
        assert_eq!(version_label("movie.mov", 1), "Cut 2");
        assert_eq!(version_label("have2.mov", 0), "Cut 1");
    }

    #[test]
    fn the_same_cut_is_unchanged() {
        let c = go(&[(1, 48), (2, 48), (3, 48)], &[(1, 48), (2, 48), (3, 48)]);
        assert!(c.unchanged(), "{c:?}");
        assert_eq!((c.old_frames, c.new_frames), (144, 144));
    }

    #[test]
    fn a_shot_added_at_the_front_pushes_everything_later() {
        let c = go(&[(1, 48), (2, 48)], &[(9, 24), (1, 48), (2, 48)]);
        assert!(!c.unchanged());
        assert_eq!(c.added, vec![(0, 24)]);
        assert!(c.removed.is_empty());
        assert!(c.runs.iter().all(|r| !r.moved));
        assert_eq!(c.runs.iter().map(|r| r.n0 - r.o0).collect::<Vec<_>>(), vec![24]); // both shots shift alike: one run
    }

    #[test]
    fn a_shot_taken_out_is_removed_and_the_rest_comes_up() {
        let c = go(&[(1, 48), (2, 48), (3, 48)], &[(1, 48), (3, 48)]);
        assert_eq!(c.removed, vec![(48, 48)]);
        assert!(c.added.is_empty());
        let by: Vec<i64> = c.runs.iter().map(|r| r.n0 - r.o0).collect();
        assert_eq!(by, vec![0, -48]);
    }

    #[test]
    fn a_shot_that_swapped_places_is_moved() {
        let c = go(&[(1, 48), (2, 24), (3, 48)], &[(2, 24), (1, 48), (3, 48)]);
        assert!(c.added.is_empty() && c.removed.is_empty(), "{c:?}");
        let moved: Vec<&Run> = c.runs.iter().filter(|r| r.moved).collect();
        assert_eq!(moved.len(), 1, "{c:?}");
        // The spine keeps the most frames in order: the 48-frame shots stay, the short one moved.
        assert_eq!((moved[0].n0, moved[0].o0, moved[0].len), (0, 48, 24));
    }

    #[test]
    fn a_regrade_still_matches() {
        let old = cut(&[(1, 40), (2, 40)]);
        // The whole new cut is 20 levels brighter: brightness is evened out first.
        let new: Vec<_> = old.iter().map(|(i, p)| (*i, p.map(|v| (v + 20.0).min(255.0)))).collect();
        let c = compare_cuts(&old, &new, 24.0, &[]).unwrap();
        assert!(c.unchanged(), "{c:?}");
    }

    #[test]
    fn the_sheet_lists_each_change_with_both_timecodes() {
        let c = go(&[(1, 48), (2, 24), (3, 48)], &[(9, 12), (1, 48), (3, 48)]);
        let r = RATES[1].2; // 24 fps
        let lines = changes_of(&c, r, 86400.0, 86400.0, "v1");
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert!(text.contains(&"New picture at 01:00:00:00, 12 frames"), "{text:?}");
        assert!(text.iter().any(|t| t.starts_with("Taken out: 1 s of v1 at 01:00:02:00")), "{text:?}");
        assert!(text.iter().any(|t| t.starts_with("From 01:00:00:12 the picture is 12 frames later than in v1")), "{text:?}");
        assert_eq!(fmt_len(30, 24.0), "1 s 6 f");
        assert_eq!(fmt_len(1, 24.0), "1 frame");
    }

    #[test]
    fn a_flash_frame_is_new_picture_not_a_match() {
        // A white frame in the middle of a shot (the 2-pop's flash) is a change, not a match.
        let mut a = cut(&[(1, 30)]);
        a[15].1 = [255.0; PRINT];
        let b = cut(&[(1, 30)]);
        let c = compare_cuts(&b, &a, 24.0, &[]).unwrap();
        assert!(!c.unchanged(), "{c:?}");
        assert!(c.added.iter().any(|(n0, len)| *n0 <= 15 && 15 < n0 + len && *len <= 4), "{c:?}");
    }

    #[test]
    fn a_flash_in_a_short_stretch_is_the_only_new_frame() {
        // Cut marks around frames 12..19 make it a stretch of its own; only the flash at 15 is new, not all seven.
        let mut a = cut(&[(1, 30)]);
        a[15].1 = [255.0; PRINT];
        let c = compare_cuts(&cut(&[(1, 30)]), &a, 24.0, &[12.0 / 24.0, 19.0 / 24.0]).unwrap();
        assert_eq!(c.added, vec![(15, 1)], "{c:?}");
    }

    fn flat(levels: &[f32]) -> Vec<(i64, [f32; PRINT])> { levels.iter().enumerate().map(|(i, v)| (i as i64, [*v; PRINT])).collect() }

    #[test]
    fn runs_that_touch_join_only_when_the_frames_still_match() {
        // Old frame 3 is taken out; the cut mark at new frame 3 splits the matching into two runs a frame apart.
        let c = compare_cuts(&flat(&[0.0, 128.0, 255.0, 128.0, 255.0, 128.0, 0.0]), &flat(&[0.0, 128.0, 255.0, 255.0, 128.0, 0.0]), 24.0, &[3.0 / 24.0]).unwrap();
        assert_eq!(c.removed, vec![(3, 1)], "{c:?}");
    }

    #[test]
    fn lining_up_cut_marks_never_moves_a_run_off_its_picture() {
        // Two white frames are taken out at the end; the black frames that stay keep their audio.
        let c = compare_cuts(&flat(&[0.0, 0.0, 255.0, 255.0, 255.0]), &flat(&[0.0, 0.0, 255.0]), 24.0, &[]).unwrap();
        assert_eq!(c.removed, vec![(3, 2)], "{c:?}");
    }

    #[test]
    fn runs_never_point_past_the_old_picture() {
        let flat = |levels: &[f32]| -> Vec<(i64, [f32; PRINT])> { levels.iter().enumerate().map(|(i, v)| (i as i64, [*v; PRINT])).collect() };
        let c = compare_cuts(&flat(&[128.0, 0.0, 0.0, 255.0, 255.0]), &flat(&[0.0, 0.0, 255.0]), 24.0, &[]).unwrap();
        assert!(c.runs.iter().all(|r| r.o0 >= 0 && r.o0 + r.len <= c.old_frames), "{c:?}");
    }
}

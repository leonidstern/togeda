//! Sections (web canvas.ts `pill`, `markerAt`, `madeUpName`; main.tsx `sectionTime`, the ruler's section menu): a
//! section is its marker up to the next one, drawn as a pill in the ruler's top strip. Beats here, ticks in the doc.

/// A name another DAW made up ("Untitled", "Marker 3", "Locator") isn't drawn: the pill's number says as much.
pub fn made_up_name(name: &str) -> bool {
    let mut s = name.trim().to_lowercase();
    for w in ["untitled", "new"] { if let Some(r) = s.strip_prefix(w) { s = r.trim_start().to_string(); break; } }
    for w in ["memory location", "marker", "locator", "cue", "section"] { if let Some(r) = s.strip_prefix(w) { s = r.trim_start().to_string(); break; } }
    s.chars().all(|c| c.is_ascii_digit())
}

/// A section's pill: where it starts, how wide it is, its number (the first nine carry it: that key jumps there) and
/// its name, and the padlock while it is locked to its time.
#[derive(Clone, Debug, PartialEq)]
pub struct Pill { pub x: f32, pub w: f32, pub num: String, pub name: String, pub lock: bool, pub lock_w: f32, pub num_w: f32 }

/// The pill of section `i` named `name` at `x`; `width` measures text in the strip's size.
pub fn pill(i: usize, name: &str, lock: bool, x: f32, mut width: impl FnMut(&str) -> f32) -> Pill {
    let name = if made_up_name(name) { String::new() } else { name.to_string() };
    let num = if i < 9 || name.is_empty() { (i + 1).to_string() } else { String::new() };
    let num_w = if num.is_empty() { 0.0 } else { width(&num) + if name.is_empty() { 0.0 } else { 5.0 } };
    let lock_w = if lock { 9.0 } else { 0.0 };
    Pill { x, w: lock_w + num_w + width(&name) + 12.0, num, name, lock, lock_w, num_w }
}

/// What the notes band and the Sections list show for a section: "Locked from Claude" first when it is, then its note
/// for agents (what was typed after "@" in its name).
pub fn note_text(note: Option<&str>, locked: bool) -> String {
    match (locked, note) {
        (true, Some(n)) => format!("Locked from Claude · {n}"),
        (true, None) => "Locked from Claude".into(),
        (false, Some(n)) => n.to_string(),
        (false, None) => String::new(),
    }
}

/// The pill under `x` (the one drawn on top, so the later one), if any.
pub fn at(pills: &[Pill], x: f32) -> Option<usize> {
    pills.iter().rposition(|p| x >= p.x - 2.0 && x <= p.x + 1.0 + p.w)
}

/// Section `i`'s time in beats: its marker to the next one; the last one ends at the project's end on a whole bar
/// (at least one bar). None when it has no length.
pub fn time(starts: &[f64], i: usize, song_end: f64, bar: f64) -> Option<(f64, f64)> {
    let s = *starts.get(i)?;
    let e = match starts.get(i + 1) {
        Some(&e) => e,
        None => ((song_end.max(s + 1e-6) / bar) - 1e-9).ceil() * bar,
    };
    (e > s).then_some((s, e))
}

/// Move Section Earlier or Later: where its time goes (the start of the one before, or the end of the one after).
pub fn move_to(starts: &[f64], i: usize, later: bool, song_end: f64, bar: f64) -> Option<f64> {
    if later { time(starts, i + 1, song_end, bar).map(|(_, e)| e) } else { i.checked_sub(1).and_then(|j| starts.get(j).copied()) }
}

/// Section `i` dragged in the Sections list onto section `j` (web Browser `reorder`, main.tsx `moveSection`): where its
/// time goes, `j`'s start (dropped above it) or end (below it). A move needs a place outside its own time, a copy
/// (Option-drag) one not inside it. None when nothing would change.
pub fn drop_to(starts: &[f64], i: usize, j: usize, after: bool, copy: bool, song_end: f64, bar: f64) -> Option<f64> {
    let to = if after { time(starts, j, song_end, bar)?.1 } else { *starts.get(j)? };
    let (s, e) = time(starts, i, song_end, bar)?;
    let blocked = if copy { to > s && to < e } else { i == j || (to >= s && to <= e) };
    (!blocked).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_up_names_hide_behind_the_number() {
        for n in ["Marker 3", "untitled", "Untitled Marker 12", "Locator", "  ", "7", "New Section 2", "Memory Location 4"] {
            assert!(made_up_name(n), "{n}");
        }
        for n in ["Verse", "Marker of doom", "Chorus 2", "Cue the drums"] { assert!(!made_up_name(n), "{n}"); }
        let w = |s: &str| s.len() as f32 * 6.0;
        let p = pill(0, "Verse", false, 100.0, w);
        assert_eq!((p.num.as_str(), p.name.as_str(), p.w), ("1", "Verse", 6.0 + 5.0 + 30.0 + 12.0));
        let p = pill(11, "Marker 12", true, 0.0, w);
        assert_eq!((p.num.as_str(), p.name.as_str(), p.w), ("12", "", 9.0 + 12.0 + 12.0));
        assert_eq!(pill(11, "Bridge", false, 0.0, w).num, "", "past the ninth only the name");
    }

    #[test]
    fn a_note_says_locked_first() {
        assert_eq!(note_text(Some("dark"), true), "Locked from Claude · dark");
        assert_eq!(note_text(None, true), "Locked from Claude");
        assert_eq!(note_text(Some("dark"), false), "dark");
        assert_eq!(note_text(None, false), "");
    }

    #[test]
    fn pills_hit_the_top_one_and_sections_end_on_a_bar() {
        let w = |s: &str| s.len() as f32 * 6.0;
        let ps = vec![pill(0, "Intro", false, 0.0, w), pill(1, "Verse", false, 20.0, w)];
        assert_eq!(at(&ps, 25.0), Some(1));
        assert_eq!(at(&ps, 5.0), Some(0));
        assert_eq!(at(&ps, 200.0), None);
        let starts = [0.0, 16.0, 32.0];
        assert_eq!(time(&starts, 1, 50.0, 4.0), Some((16.0, 32.0)));
        assert_eq!(time(&starts, 2, 50.0, 4.0), Some((32.0, 52.0)), "the last ends on the bar after the project");
        assert_eq!(time(&starts, 2, 10.0, 4.0), Some((32.0, 36.0)), "at least a bar");
        assert_eq!(move_to(&starts, 1, false, 50.0, 4.0), Some(0.0));
        assert_eq!(move_to(&starts, 1, true, 50.0, 4.0), Some(52.0));
        assert_eq!(move_to(&starts, 0, false, 50.0, 4.0), None);
        assert_eq!(move_to(&starts, 2, true, 50.0, 4.0), None);
    }

    #[test]
    fn a_section_dropped_on_another_goes_before_or_after_it() {
        let starts = [0.0, 16.0, 32.0];
        assert_eq!(drop_to(&starts, 2, 0, false, false, 48.0, 4.0), Some(0.0), "above the first");
        assert_eq!(drop_to(&starts, 0, 2, true, false, 48.0, 4.0), Some(48.0), "below the last");
        assert_eq!(drop_to(&starts, 1, 0, true, false, 48.0, 4.0), None, "where it is already");
        assert_eq!(drop_to(&starts, 1, 1, false, false, 48.0, 4.0), None);
        // A copy may go right before or after itself.
        assert_eq!(drop_to(&starts, 1, 1, true, true, 48.0, 4.0), Some(32.0));
        assert_eq!(drop_to(&starts, 1, 0, true, true, 48.0, 4.0), Some(16.0));
    }
}

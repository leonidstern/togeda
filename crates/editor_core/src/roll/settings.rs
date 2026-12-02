//! A MIDI clip's Settings tab beside the piano roll (web ui/Bottom.tsx `MidiProps`, Live's Clip View for MIDI): its
//! loop (Live's Loop button, Position and Length; source ticks as the clip keeps them, `ml`), Lock for Agents, the
//! alias and the notes' count line. The clip's Start, End and Length go through `clipprops`, as an audio clip's.
use project::types::Note;
use project::PPQ;

/// Loop turned on: from where the clip's notes start showing (`o`, source ticks), one bar long or the clip if shorter.
pub fn loop_on(o: f64, len: f64, bar: f64) -> (f64, f64) { (o.max(0.0), len.min(bar).max(PPQ / 4.0)) }

/// Loop's start typed as a position (`at`: timeline ticks): the same length from there, never before the source's start.
pub fn loop_moved(lp: (f64, f64), at: f64, shift: f64) -> (f64, f64) { ((at - shift).max(0.0).round(), lp.1) }

/// Loop's length typed (ticks): never shorter than a sixteenth.
pub fn loop_sized(lp: (f64, f64), len: f64) -> (f64, f64) { (lp.0, len.max(PPQ / 4.0).round()) }

/// The line under the settings: how many notes, how many of them locked, and what they play.
pub fn count_line(notes: &[Note]) -> String {
    if notes.is_empty() { return "No notes yet: double-click the grid to add one. · plays a test tone".into(); }
    let n = notes.len();
    let lk = notes.iter().filter(|x| x.lk).count();
    let locked = if lk > 0 { format!(", {lk} locked for agents") } else { String::new() };
    format!("{n} note{}{locked} · plays a test tone", if n == 1 { "" } else { "s" })
}

/// An alias clip's line: the clips its edits also change.
pub fn alias_line(others: usize) -> String {
    match others { 0 => "Alias: no other clips linked".into(), 1 => "Alias: edits also change 1 other clip".into(), n => format!("Alias: edits also change {n} other clips") }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(lk: bool) -> Note { Note { id: "a".into(), p: 60, t: 0.0, d: 240.0, v: 100, lk, c: None, r: None, off: false, op: None } }

    #[test]
    fn loop_starts_one_bar_long_where_the_clip_shows() {
        assert_eq!(loop_on(960.0, 4.0 * 3840.0, 3840.0), (960.0, 3840.0));
        assert_eq!(loop_on(0.0, 1920.0, 3840.0), (0.0, 1920.0), "a clip shorter than a bar loops whole");
    }

    #[test]
    fn typed_loop_values_keep_the_other_one() {
        assert_eq!(loop_moved((0.0, 3840.0), 7680.0, 3840.0), (3840.0, 3840.0));
        assert_eq!(loop_moved((0.0, 3840.0), 0.0, 3840.0), (0.0, 3840.0), "never before the source's start");
        assert_eq!(loop_sized((480.0, 3840.0), 10.0), (480.0, 240.0));
    }

    #[test]
    fn lines_say_the_count_and_the_alias() {
        assert_eq!(count_line(&[n(false), n(true)]), "2 notes, 1 locked for agents · plays a test tone");
        assert_eq!(count_line(&[n(false)]), "1 note · plays a test tone");
        assert!(count_line(&[]).starts_with("No notes yet"));
        assert_eq!(alias_line(2), "Alias: edits also change 2 other clips");
    }
}

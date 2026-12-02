//! The project's shared Notes (web arrange/ui/Collab.tsx Notes, model.ts notes/spliceNotes): one text everyone edits,
//! kept in the project's `notes` text. Typing becomes the smallest splice, so what a collaborator typed meanwhile
//! stays; Undo skips it (origin `notes`). Nothing here draws.
use project::edit::Editor;

/// Where `old` became `new`: UTF-16 position, units removed, text put in (the common start and end are left alone).
pub fn splice_of(old: &str, new: &str) -> Option<(usize, usize, String)> {
    if old == new { return None; }
    let (o, n): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let mut a = 0;
    while a < o.len() && a < n.len() && o[a] == n[a] { a += 1; }
    let (mut eo, mut en) = (o.len(), n.len());
    while eo > a && en > a && o[eo - 1] == n[en - 1] { eo -= 1; en -= 1; }
    let at: usize = o[..a].iter().map(|c| c.len_utf16()).sum();
    let del: usize = o[a..eo].iter().map(|c| c.len_utf16()).sum();
    Some((at, del, n[a..en].iter().collect()))
}

/// The text as lines: at least one, and a text ending in a newline has an empty last line.
pub fn lines(text: &str) -> Vec<String> { text.split('\n').map(str::to_string).collect() }

/// Pasted text with every kind of line break as "\n" (Windows "\r\n" and old Mac "\r" included).
pub fn normalize_breaks(text: &str) -> String { text.replace("\r\n", "\n").replace('\r', "\n") }

/// A line of the Notes with `pasted` put over the byte range `sel`: the lines that result (at least one) and the byte
/// offset of the caret in the last of them (right after the pasted text).
pub fn paste_lines(line: &str, sel: std::ops::Range<usize>, pasted: &str) -> (Vec<String>, usize) {
    let sel = sel.start.min(line.len())..sel.end.min(line.len());
    let pasted = normalize_breaks(pasted);
    let mut out: Vec<String> = pasted.split('\n').map(str::to_string).collect();
    out[0].insert_str(0, &line[..sel.start]);
    let last = out.last_mut().unwrap();
    let caret = last.len();
    last.push_str(&line[sel.end..]);
    (out, caret)
}

/// Writes `next` as the person's typing since the doc's text was drawn: only the part that changed, quietly
/// (Undo skips it). Returns whether anything was written. The caller saves and tells the panels.
pub fn write(ed: &mut Editor, next: &str) -> bool {
    let cur = ed.song().notes.clone();
    let Some((at, del, ins)) = splice_of(&cur, next) else { return false };
    ed.quiet("notes", |e| e.splice_song_notes(at, del, &ins));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_text_keeps_its_lines() {
        assert_eq!(paste_lines("a", 1..1, "x\r\ny\nz"), (vec!["ax".to_string(), "y".into(), "z".into()], 1));
        assert_eq!(paste_lines("abcd", 1..3, "X\nY"), (vec!["aX".to_string(), "Yd".into()], 1));
        assert_eq!(paste_lines("ab", 0..0, "one"), (vec!["oneab".to_string()], 3));
        assert_eq!(normalize_breaks("a\rb\r\nc"), "a\nb\nc");
    }

    #[test]
    fn splices() {
        assert_eq!(splice_of("abc", "abc"), None);
        assert_eq!(splice_of("abc", "abXc"), Some((2, 0, "X".into())));
        assert_eq!(splice_of("abc", "ac"), Some((1, 1, String::new())));
        assert_eq!(splice_of("", "hi"), Some((0, 0, "hi".into())));
        // Positions count UTF-16 units, as the page's text fields do.
        assert_eq!(splice_of("a😀b", "a😀Xb"), Some((3, 0, "X".into())));
        assert_eq!(lines("a\n\nb"), ["a", "", "b"]);
        assert_eq!(lines(""), [""]);
    }

    fn open(peer: u64) -> Editor {
        let dir = tempfile::tempdir().unwrap();
        let file = crate::fixture::make_project(dir.path(), "Notes").unwrap().togeda;
        let ed = Editor::open(&file, "u", project::edit::Env::fixed_from(1_700_000_000_000.0, peer * 1000)).unwrap();
        ed.doc.set_peer_id(peer).unwrap();
        ed
    }

    #[test]
    fn typing_merges_and_undo_skips_it() {
        let mut a = open(1);
        let mut b = open(2);
        // Each starts from the same text (a snapshot of A).
        assert!(write(&mut a, "Lyrics:\nverse"));
        b.import(&a.export_snapshot()).unwrap();
        assert_eq!(b.song().notes, "Lyrics:\nverse");
        // Both type at once, in different places; neither loses the other's words.
        write(&mut a, "Lyrics:\nverse one");
        write(&mut b, "Credits\nLyrics:\nverse");
        a.import(&b.export_snapshot()).unwrap();
        b.import(&a.export_snapshot()).unwrap();
        assert_eq!(a.song().notes, "Credits\nLyrics:\nverse one");
        assert_eq!(b.song().notes, a.song().notes);
        // Undo never takes the notes back.
        assert!(a.undo().is_none());
        assert_eq!(a.song().notes, "Credits\nLyrics:\nverse one");
        // Long text stops at 20,000 units.
        write(&mut a, &"x".repeat(25_000));
        assert_eq!(a.song().notes.len(), 20_000);
    }
}

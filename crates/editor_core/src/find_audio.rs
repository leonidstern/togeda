//! Find Missing Audio… (Leo 2026-12-02, deeper recs 10): the search lives in `project::find_audio`, shared with
//! `togeda find-audio`; this is the window's side of it.
pub use project::find_audio::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_moved_file_of_a_project_is_missed_then_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let song = crate::fixture::make_project(dir.path(), "Demo").unwrap();
        let doc = crate::edit::EditDoc::open(&song.togeda, "t").unwrap();
        let dirs = crate::trackcopy::audio_dirs(&doc.path);
        assert!(missing(&doc.song(), &dirs).is_empty(), "a project with all its files misses none");
        let first = std::fs::read_dir(&dirs[0]).unwrap().flatten().next().unwrap().path();
        std::fs::create_dir_all(dir.path().join("Elsewhere")).unwrap();
        std::fs::rename(&first, dir.path().join("Elsewhere").join("renamed take.wav")).unwrap();
        let gone = missing(&doc.song(), &dirs);
        assert_eq!(gone.len(), 1, "a moved file is missed");
        let stop = AtomicBool::new(false);
        let f = find(&gone, &dir.path().join("Elsewhere"), dirs[0].parent().unwrap(), &stop, &|_, _| {}).unwrap();
        assert_eq!((f.copied.len(), f.left.len()), (1, 0), "and found again by its bytes");
        assert!(missing(&doc.song(), &dirs).is_empty());
        assert_eq!(found_line(&f, "Elsewhere"), "Found 1 file in Elsewhere and copied it into Audio Files.");
    }
}

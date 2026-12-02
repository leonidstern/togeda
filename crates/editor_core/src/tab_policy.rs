//! Which project tabs stay loaded, and what the window keeps of its tabs between launches (CLAUDE.md "Project tabs";
//! the old app's Studio.mm `TogedaTabs`, `TogedaFrontTab` and its memory-pressure source). Plain functions, so they
//! test without a window.
use serde_json::{Value, json};
use std::path::PathBuf;

/// What the policy needs to know of one tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabState {
    /// Its project is loaded (not asleep).
    pub loaded: bool,
    /// An export, Commit Track, Render with Plug-in, kit or import is running in it.
    pub busy: bool,
    /// When it was last in front (a counter, higher is newer).
    pub used: u64,
}

/// The tabs that go to sleep so at most `keep_back` loaded tabs besides the front one stay awake, least recently used
/// first. The front tab and a tab with a job running never sleep (and don't count against `keep_back`: the job
/// holds it awake).
pub fn to_sleep(tabs: &[TabState], front: usize, keep_back: usize) -> Vec<usize> {
    let mut idle: Vec<usize> = (0..tabs.len())
        .filter(|&i| i != front && tabs[i].loaded && !tabs[i].busy)
        .collect();
    idle.sort_by_key(|&i| std::cmp::Reverse(tabs[i].used));
    idle.into_iter().skip(keep_back).collect()
}

/// Loaded tabs besides the front that stay at a memory warning (the old app slept all behind tabs at critical).
pub fn pressure_keep(critical: bool) -> usize {
    if critical { 0 } else { 1 }
}

/// The open tabs as the next launch reads them.
pub fn saved(files: &[PathBuf], front: usize) -> Value {
    json!({ "files": files.iter().map(|f| f.to_string_lossy()).collect::<Vec<_>>(), "front": front })
}

/// The tabs saved by `saved`: the files that still exist and the front one's place among them (0 when it is gone).
pub fn restore(
    v: &Value,
    exists: impl Fn(&std::path::Path) -> bool,
) -> Option<(Vec<PathBuf>, usize)> {
    let all: Vec<PathBuf> = v
        .get("files")?
        .as_array()?
        .iter()
        .filter_map(|f| f.as_str().map(PathBuf::from))
        .collect();
    let front = v.get("front").and_then(|f| f.as_u64()).unwrap_or(0) as usize;
    let front_file = all.get(front).cloned();
    let files: Vec<PathBuf> = all.into_iter().filter(|f| exists(f)).collect();
    if files.is_empty() {
        return None;
    }
    let at = front_file
        .and_then(|f| files.iter().position(|x| *x == f))
        .unwrap_or(0);
    Some((files, at))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(loaded: bool, busy: bool, used: u64) -> TabState {
        TabState { loaded, busy, used }
    }

    #[test]
    fn sleeps_least_recent_first_and_keeps_front_and_busy() {
        let tabs = [
            t(true, false, 5),
            t(true, false, 1),
            t(true, true, 2),
            t(true, false, 4),
            t(false, false, 0),
            t(true, false, 3),
        ];
        // Front is 0; busy 2 never sleeps; idle by recency: 3 (4), 5 (3), 1 (1).
        assert_eq!(to_sleep(&tabs, 0, 2), vec![1]);
        assert_eq!(to_sleep(&tabs, 0, 1), vec![5, 1]);
        assert_eq!(to_sleep(&tabs, 0, pressure_keep(true)), vec![3, 5, 1]);
        assert!(!to_sleep(&tabs, 0, 0).contains(&2) && !to_sleep(&tabs, 0, 0).contains(&0));
    }

    #[test]
    fn saved_tabs_round_trip() {
        let files = vec![
            PathBuf::from("/a/One.togeda"),
            PathBuf::from("/a/Two.togeda"),
            PathBuf::from("/a/Three.togeda"),
        ];
        let v = saved(&files, 1);
        assert_eq!(restore(&v, |_| true), Some((files.clone(), 1)));
        // A project that is gone drops out; the front follows its file.
        assert_eq!(
            restore(&v, |p| p != std::path::Path::new("/a/One.togeda")),
            Some((files[1..].to_vec(), 0))
        );
        // The front's own file is gone: the first one is.
        assert_eq!(
            restore(&v, |p| p != std::path::Path::new("/a/Two.togeda")),
            Some((vec![files[0].clone(), files[2].clone()], 0))
        );
        assert_eq!(restore(&v, |_| false), None);
    }
}

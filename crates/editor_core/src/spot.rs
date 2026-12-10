//! The place handed from one window to the next when Togeda opens another project file in a new window (a clean copy
//! made by Put Online): the playhead, the view, the loop and playing, so the same bar plays in each. The app opens one
//! project a window; the next one takes this once.
use std::path::{Path, PathBuf};

fn same(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(a) == canon(b)
}

/// Where the playhead, the view and the loop stand, handed from one window to the next when Togeda opens another
/// alternative (the app opens one project a window): the same bar plays in each (web main.tsx switchProject's `spot`).
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub to: PathBuf,
    pub playhead: f64,
    pub x_beats: f64,
    pub y_px: f64,
    pub ppb: f64,
    pub playing: bool,
    /// The loop as `looping::Loop::to_json`.
    pub looped: serde_json::Value,
}

const KEY: &str = "alt-spot";

impl Spot {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "to": self.to, "playhead": self.playhead, "x": self.x_beats, "y": self.y_px, "ppb": self.ppb,
            "playing": self.playing, "loop": self.looped })
    }
    fn from_json(v: &serde_json::Value) -> Option<Spot> {
        let f = |k: &str| v.get(k).and_then(|x| x.as_f64());
        Some(Spot { to: PathBuf::from(v.get("to")?.as_str()?), playhead: f("playhead")?, x_beats: f("x")?, y_px: f("y")?, ppb: f("ppb")?,
            playing: v.get("playing").and_then(|x| x.as_bool()).unwrap_or(false), looped: v.get("loop").cloned().unwrap_or_default() })
    }
    /// Kept for the next window, which opens `to`.
    pub fn hand_over(&self) { crate::prefs::set(KEY, self.to_json()); }
    /// What the last window handed over for `file`, once; anything meant for another project is dropped.
    pub fn take(file: &Path) -> Option<Spot> {
        let v = crate::prefs::get(KEY)?;
        if v.is_null() { return None; }
        crate::prefs::set(KEY, serde_json::Value::Null);
        Spot::from_json(&v).filter(|s| same(&s.to, file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spot_is_handed_over_once_and_only_to_its_project() {
        let s = Spot { to: PathBuf::from("/tmp/x/Main.togeda"), playhead: 12.5, x_beats: 4.0, y_px: 30.0, ppb: 16.0, playing: true, looped: serde_json::json!({"a": 1}) };
        assert_eq!(Spot::from_json(&s.to_json()), Some(s.clone()));
        // `take` reads the person's prefs file: only the parts that need no disk are checked here.
        assert!(Spot::from_json(&serde_json::json!({ "to": "/a" })).is_none());
    }
}

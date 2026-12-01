//! Launched Session clips (engine.ts `local.launch`, web/src/arrange/launcher.ts): each launched clip's loop passes
//! are pieces on its track's timeline, and the frames the Session takes over on a track are cut out of its
//! arrangement clips (with declicks on the new edges). Launches are one person's, so they come in with the input
//! (`SnapshotInput::launch`, `cuts`), never from the project.
use serde::Deserialize;

/// One loop pass of a launched audio clip: `length` transport frames at `start`, from source frame `offset`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct LaunchPiece {
    pub track: String,
    pub start: f64,
    pub length: f64,
    #[serde(default)] pub blob: Option<String>,
    pub offset: f64,
    #[serde(default)] pub ch: Option<i32>,
    #[serde(default)] pub gain_db: f64,
    /// Written as the clip's creation stamp (engine.ts passes `order`).
    #[serde(default)] pub order: f64,
    /// Warped (and MIDI) pieces aren't ported: they are listed in `Built::gaps`.
    #[serde(default)] pub warped: bool,
}

/// Frames of the arrangement clip [start, start + length) left after a cut `(from, to)` on its track.
pub fn uncut(start: f64, length: f64, cut: Option<(f64, f64)>) -> Vec<(f64, f64)> {
    let end = start + length;
    let Some((from, to)) = cut.filter(|(f, t)| *t > start && *f < end) else { return vec![(start, end)] };
    let mut out = vec![];
    if from > start { out.push((start, from)); }
    if to < end { out.push((to, end)); }
    out
}

#[cfg(test)]
mod tests {
    use super::uncut;
    #[test]
    fn cuts() {
        assert_eq!(uncut(0.0, 100.0, None), vec![(0.0, 100.0)]);
        assert_eq!(uncut(0.0, 100.0, Some((40.0, f64::INFINITY))), vec![(0.0, 40.0)]);
        assert_eq!(uncut(0.0, 100.0, Some((200.0, 300.0))), vec![(0.0, 100.0)]);
        assert_eq!(uncut(50.0, 100.0, Some((0.0, f64::INFINITY))), Vec::<(f64, f64)>::new());
    }
}

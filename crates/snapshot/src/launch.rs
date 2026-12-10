//! Launched Session clips (engine.ts `local.launch`, crates/editor_core/src/session_view/launcher.rs): each launched clip's loop passes
//! are pieces on its track's timeline, and the frames the Session takes over on a track are cut out of its
//! arrangement clips (with declicks on the new edges). Launches are one person's, so they come in with the input
//! (`SnapshotInput::launch`, `cuts`), never from the project.
use serde::Deserialize;

/// One loop pass of a launched audio clip: `length` transport frames at `start`, from source frame `offset`.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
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
    /// A warped audio piece plays its render (`warp`, `wb` and `wm` as the Session clip holds them), made by the
    /// app from `blob` like an arrangement clip's; `offset` is the source frame the pass starts at.
    #[serde(default)] pub warped: bool,
    #[serde(default)] pub warp: Option<crate::warp::WarpIn>,
    #[serde(default)] pub wb: Option<f64>,
    #[serde(default)] pub wm: Vec<(f64, f64)>,
    /// A launched MIDI clip's pass (engine.ts `p.notes`): its notes as if a MIDI clip sat on the timeline from
    /// the piece's start, from source tick `src_tick`; `notes` are the pass's notes in source ticks (loop expanded).
    #[serde(default)] pub midi: bool,
    #[serde(default)] pub src_tick: f64,
    #[serde(default)] pub notes: Vec<crate::input::NoteIn>,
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

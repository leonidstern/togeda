//! Track headers in the arrangement: drag to reorder (the line shows where the track lands), the track's height by its
//! bottom edge (web main.tsx `setTrackHeight`, `heightEdge`; per person, 36 to 200 px) and Group Tracks.
use std::collections::HashMap;
use std::sync::Mutex;

pub const MIN_H: f32 = 36.0;
pub const MAX_H: f32 = 200.0;
/// How near a track's bottom edge, in px, a press grabs it.
pub const EDGE_GRAB: f32 = 3.0;
/// Where no other part takes the press (a header's control, a clip), the edge takes it `hit::REACH` either side (Leo
/// 2026-12-04, hit size); `edge_at_within`.
pub const EDGE_REACH: f32 = crate::hit::REACH;

pub fn clamp_h(h: f32) -> f32 { h.round().clamp(MIN_H, MAX_H) }

/// The slot a dragged track would drop into: before track `k` (k = n: at the end), by the pointer's y against each
/// row's middle. `rows` are (top, height) in track order.
pub fn drop_slot(rows: &[(f32, f32)], y: f32) -> usize {
    rows.iter().position(|(top, h)| y < top + h * 0.5).unwrap_or(rows.len())
}
/// The y of the line that shows slot `k` (the top of track k, or the bottom of the last).
pub fn slot_y(rows: &[(f32, f32)], k: usize) -> f32 {
    match rows.get(k) { Some((top, _)) => *top, None => rows.last().map_or(0.0, |(t, h)| t + h) }
}
/// What to hand `Editor::move_track` for track `from` dropped in slot `k`: Some(before) (None before = to the end),
/// or None when the drop leaves it where it is.
pub fn move_to(ids: &[String], from: usize, k: usize) -> Option<Option<String>> {
    if k == from || k == from + 1 { return None; }
    Some(ids.get(k).cloned())
}

/// The track whose bottom edge a press at `y` is on (within EDGE_GRAB), with its height.
pub fn edge_at(rows: &[(f32, f32)], y: f32) -> Option<(usize, f32)> { edge_at_within(rows, y, EDGE_GRAB) }
/// `edge_at` within `reach` px, the nearest edge winning.
pub fn edge_at_within(rows: &[(f32, f32)], y: f32, reach: f32) -> Option<(usize, f32)> {
    rows.iter().enumerate().map(|(i, (top, h))| (i, (y - (top + h)).abs())).filter(|d| d.1 <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| (i, rows[i].1))
}

/// This person's track heights by track id (a track without one is as tall as its inserts need). Kept in
/// editor-prefs.json under `track_heights`, read once.
static HEIGHTS: Mutex<Option<HashMap<String, f32>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<String, f32>) -> R) -> R {
    let mut g = HEIGHTS.lock().unwrap();
    let m = g.get_or_insert_with(|| {
        crate::prefs::get("track_heights").and_then(|v| v.as_object().cloned())
            .map(|o| o.into_iter().filter_map(|(k, v)| Some((k, v.as_f64()? as f32))).collect()).unwrap_or_default()
    });
    f(m)
}
/// A track's own height, when someone set one.
pub fn height_of(id: &str) -> Option<f32> { with(|m| m.get(id).copied()) }
/// Sets (`Some`, clamped) or clears (`None`: back to its standard height) these tracks' heights; `keep` writes them to
/// the prefs file (a drag keeps them only when it ends).
pub fn set_heights(ids: &[String], h: Option<f32>, keep: bool) {
    with(|m| {
        for id in ids { match h { Some(h) => { m.insert(id.clone(), clamp_h(h)); } None => { m.remove(id); } } }
        if keep { crate::prefs::set("track_heights", serde_json::json!(m)); }
    });
}
/// The tracks this person hid in a project (the Tracks list), by its id (prefs `hidden:id:<id>`, `prefs::project_key`;
/// older builds and the old window's `daw.hidden.<project>` kept `hidden:<path>`, read once).
pub fn hidden_of(id: Option<&str>, file: &std::path::Path) -> std::collections::BTreeSet<String> {
    crate::prefs::get_project("hidden", id, file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}
/// Keeps them for the next open (none: the key goes).
pub fn keep_hidden(id: Option<&str>, file: &std::path::Path, ids: &std::collections::BTreeSet<String>) {
    let k = crate::prefs::project_key("hidden", id, file);
    if ids.is_empty() { crate::prefs::remove(&k); } else { crate::prefs::set(&k, serde_json::json!(ids)); }
}
/// Heights in a table, for tests.
#[cfg(test)]
pub fn forget() { with(|m| m.clear()); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_stay_between_the_limits() {
        assert_eq!((clamp_h(10.0), clamp_h(64.4), clamp_h(900.0)), (36.0, 64.0, 200.0));
    }

    #[test]
    fn slots_and_moves() {
        let rows = [(0.0, 64.0), (64.0, 64.0), (128.0, 100.0)];
        assert_eq!(drop_slot(&rows, 10.0), 0);
        assert_eq!(drop_slot(&rows, 40.0), 1);
        assert_eq!(drop_slot(&rows, 500.0), 3);
        assert_eq!(slot_y(&rows, 2), 128.0);
        assert_eq!(slot_y(&rows, 3), 228.0);
        let ids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(move_to(&ids, 0, 0), None);
        assert_eq!(move_to(&ids, 0, 1), None, "just below itself is where it is");
        assert_eq!(move_to(&ids, 0, 2), Some(Some("c".into())));
        assert_eq!(move_to(&ids, 0, 3), Some(None), "to the end");
        assert_eq!(move_to(&ids, 2, 0), Some(Some("a".into())));
    }

    #[test]
    fn the_bottom_edge_is_grabbed_within_three_px() {
        let rows = [(0.0, 64.0), (64.0, 64.0)];
        assert_eq!(edge_at(&rows, 66.0), Some((0, 64.0)));
        assert_eq!(edge_at(&rows, 40.0), None);
        assert_eq!(edge_at(&rows, 128.0), Some((1, 64.0)));
    }
}

//! Lane edits written to the project: the planned `LaneEdit` through `Editor::edit_auto` as one named undo step, the Read
//! switch, and what the picker offers. `apply` is for code without a window (tests, tools); the window writes through
//! `Doc::write` (`commit`), whose Changed event resends the snapshot and saves.
use super::plan::LaneEdit;
use super::values::{fx_target, name};
use crate::edit::EditDoc;
use crate::panels::state::Doc;
use gpui::{App, Entity};
use project::edit::Editor;
use project::types::{AutoLane, AutoPt};
use project::Song;

/// Writes `e` inside an open step. False when the lane would pass its point limit or it holds
/// written ranges (see `Editor::edit_auto`).
pub fn run(ed: &mut Editor, e: &LaneEdit) -> bool { ed.edit_auto(&e.node, &e.target, &e.remove, &e.put) }

/// One named undo step.
pub fn apply(doc: &mut EditDoc, e: &LaneEdit) -> bool {
    if e.is_empty() { return false; }
    let ok = doc.ed.tx(e.name, |ed| run(ed, e));
    if ok { doc.dirty = true; }
    ok
}
pub fn apply_read(doc: &mut EditDoc, node: &str, target: &str, read: bool) -> bool {
    let ok = doc.ed.tx(if read { "Automation Read" } else { "Automation Off" }, |ed| ed.set_auto_read(node, target, read));
    if ok { doc.dirty = true; }
    ok
}
/// In the window: through the shared `Doc`, so the timeline, the panels and the snapshot follow.
pub fn commit(doc: &Entity<Doc>, e: &LaneEdit, cx: &mut App) {
    if e.is_empty() { return; }
    doc.update(cx, |d, cx| { d.write(e.name, cx, |ed| run(ed, e)); });
}
pub fn commit_read(doc: &Entity<Doc>, node: &str, target: &str, read: bool, cx: &mut App) {
    let name = if read { "Automation Read" } else { "Automation Off" };
    doc.update(cx, |d, cx| { d.write(name, cx, |ed| ed.set_auto_read(node, target, read)); });
}

pub fn lane<'a>(song: &'a Song, node: &str, target: &str) -> Option<&'a AutoLane> {
    song.auto_lanes.iter().find(|l| l.node == node && l.target == target)
}
pub fn points<'a>(song: &'a Song, node: &str, target: &str) -> &'a [AutoPt] {
    lane(song, node, target).map_or(&[], |l| &l.pts)
}
/// A lane that drives its control now: reading, with points (motion rec 23: the control shows it in the accent).
pub fn automated(song: &Song, node: &str, target: &str) -> bool { lane(song, node, target).is_some_and(|l| l.read && !l.pts.is_empty()) }
/// The strip and header keys ("vol:<id>", "pan:<id>", Main as "vol:master") whose lanes drive them now.
pub fn automated_keys(song: &Song, ids: impl Iterator<Item = String>) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    for id in ids {
        for k in ["vol", "pan"] { if automated(song, &id, k) { out.insert(format!("{k}:{id}")); } }
    }
    if main_node(song).is_some_and(|m| automated(song, m, "vol")) { out.insert(format!("vol:{}", crate::mixer::MAIN_ID)); }
    out
}
/// Whether the lane plays (Read is the default for a lane that has no switch yet).
pub fn reads(song: &Song, node: &str, target: &str) -> bool { lane(song, node, target).is_none_or(|l| l.read) }

/// The track a lane's node names: a track, a return or Main (its node is the project's `master_id`).
fn node_track<'a>(song: &'a Song, node: &str) -> Option<&'a project::types::Track> {
    song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).find(|t| t.id == node)
}
/// Main's lane node (its track id in the project), when the project has a Main.
pub fn main_node(song: &Song) -> Option<&str> { song.main.as_ref().map(|m| m.id.as_str()) }
/// The key Main's lane picks are kept under: its node, or "main" in a project with no Main node yet (an old one), so
/// Song Tempo (not stored on Main) still shows there.
pub fn main_key(song: &Song) -> &str { main_node(song).unwrap_or("main") }

/// What a lane shows with no points: the track's fader, its pan or the plug-in parameter's kept value.
pub fn static_value(song: &Song, node: &str, target: &str) -> f64 {
    let Some(t) = node_track(song, node) else { return 0.0 };
    match target {
        "vol" => t.volume_db,
        "pan" => t.pan,
        t_ => super::values::parse_fx(t_).and_then(|(slot, param)| t.fx.iter().find(|f| f.key == slot)?.params.get(&param).copied()).unwrap_or(0.0),
    }
}

/// The lanes a track's picker lists: Volume, Pan (not on Main), then each plug-in's parameters the project knows (kept values) and any
/// plug-in lane that already has points: (target, label).
pub fn options(song: &Song, node: &str) -> Vec<(String, String)> {
    let mut out = vec![("vol".to_string(), "Volume".to_string())];
    // Main's Song Tempo (Leo 2026-12-04, tempo on Main as Live): the project's tempo map, drawn and edited by the
    // timeline (timeline_tempo.rs), not an automation lane.
    let main = main_key(song) == node;
    if main { out.push((crate::tempo_track::LANE.to_string(), "Song Tempo".to_string())); }
    if !main { out.push(("pan".to_string(), "Pan".to_string())); }
    let Some(t) = node_track(song, node) else { return out };
    let label = |slot: &project::types::FxSlot, param: &str| format!("{} {}", slot.name, param);
    for f in &t.fx {
        for param in f.params.keys() { out.push((fx_target(&f.key, param), label(f, param))); }
    }
    for l in song.auto_lanes.iter().filter(|l| l.node == node && l.target.starts_with("fx:")) {
        if out.iter().any(|o| o.0 == l.target) { continue; }
        let slot = super::values::parse_fx(&l.target).and_then(|(s, _)| t.fx.iter().find(|f| f.key == s));
        out.push((l.target.clone(), slot.map_or_else(|| name(&l.target), |s| label(s, &name(&l.target)))));
    }
    out
}

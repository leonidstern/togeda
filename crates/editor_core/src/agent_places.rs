//! Where an agent's edit changed the project (web agentEdits.ts editPlaces / editAdds): per track, the bars of each
//! clip it made, moved or changed (notes count as their clip), joined where they touch; a track's own settings (fader,
//! plug-ins) give all of its clips, marked `whole` (Listen plays them, no pin goes there). And which tracks and
//! plug-ins it added, for "Muted while Claude works".
use loro::{event::Diff, Container, ContainerID, ContainerTrait, ValueOrContainer};
use project::edit::agent_edits::AgentEdit;
use project::edit::Editor;
use std::collections::HashMap;

pub use project::edit::agent_edits::EditPlace;

/// Each piece's diff, against the project just before it.
fn each(ed: &Editor, e: &AgentEdit, mut f: impl FnMut(&ContainerID, &Diff)) {
    for p in &e.pieces {
        let to = loro::Frontiers::from(loro::ID::new(p.peer, p.counter + p.len - 1));
        if let Ok(d) = ed.doc.diff(&p.deps, &to) { for (c, d) in d.iter() { f(c, d); } }
    }
}

/// Container id of each track's own data map, with the track's id.
fn track_maps(ed: &Editor) -> HashMap<ContainerID, String> {
    let tree = ed.doc.get_tree("structure");
    let mut out = HashMap::new();
    for n in tree.nodes() {
        if tree.is_node_deleted(&n).unwrap_or(true) { continue; }
        let Ok(m) = tree.get_meta(n) else { continue };
        let id = match m.get("id") { Some(ValueOrContainer::Value(v)) => v.as_string().map(|s| s.to_string()), _ => None };
        out.insert(m.id(), id.unwrap_or_else(|| n.to_string()));
    }
    out
}

/// Where the edit changed the music, in whole bars (ticks), per track: a changed MIDI clip counts as the whole clip.
pub fn edit_places(ed: &Editor, e: &AgentEdit) -> Vec<EditPlace> {
    project::edit::agent_edits::edit_places(&ed.doc, &ed.song(), e, false)
}

/// What of the edit can be heard (not only names, colors, order): the Chat's Listen and Before / After.
pub fn edit_sounds(ed: &Editor, e: &AgentEdit) -> project::edit::agent_edits::Sounds { project::edit::agent_edits::edit_sounds(&ed.doc, &ed.song(), e) }

/// The mix boxes an edit set: (track, "vol" | "pan") (motion rec 25).
pub fn edit_settings(ed: &Editor, e: &AgentEdit) -> Vec<(String, &'static str)> { project::edit::agent_edits::edit_settings(&ed.doc, e) }

/// Tracks and plug-ins an edit added: track ids, and plug-ins on tracks that were there ("<track>|<slot key>").
pub fn edit_adds(ed: &Editor, e: &AgentEdit) -> (Vec<String>, Vec<String>) {
    let tracks_by_map = track_maps(ed);
    let tree_id = ed.doc.get_tree("structure").id();
    let (mut tracks, mut slots): (Vec<String>, Vec<String>) = (vec![], vec![]);
    each(ed, e, |cid, d| {
        match d {
            Diff::Tree(t) if *cid == tree_id => {
                for it in t.diff.iter() {
                    if let loro::TreeExternalDiff::Create { .. } = it.action {
                        let id = ed.doc.get_tree("structure").get_meta(it.target).ok().and_then(|m| match m.get("id") { Some(ValueOrContainer::Value(v)) => v.as_string().map(|s| s.to_string()), _ => None }).unwrap_or_else(|| it.target.to_string());
                        if !tracks.contains(&id) { tracks.push(id); }
                    }
                }
            }
            Diff::Map(m) => {
                let Some(t) = tracks_by_map.get(cid) else { return };
                for (k, v) in m.updated.iter() {
                    if let (Some(key), Some(ValueOrContainer::Container(Container::Map(_)))) = (k.strip_prefix("fx:"), v) { slots.push(format!("{t}|{key}")); }
                }
            }
            _ => {}
        }
    });
    slots.retain(|x| !tracks.contains(&x.split('|').next().unwrap_or("").to_string()));
    (tracks, slots)
}

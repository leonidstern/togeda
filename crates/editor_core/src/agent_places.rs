//! Where an agent's edit changed the project (web agentEdits.ts editPlaces / editAdds): per track, the bars of each
//! clip it made, moved or changed (notes count as their clip), joined where they touch; a track's own settings (fader,
//! plug-ins) give all of its clips, marked `whole` (Listen plays them, no pin goes there). And which tracks and
//! plug-ins it added, for "Muted while Claude works".
use loro::{event::Diff, Container, ContainerID, ContainerTrait, ValueOrContainer};
use project::edit::agent_edits::AgentEdit;
use project::edit::Editor;
use project::tempo::TempoMap;
use project::Song;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct EditPlace { pub track: String, pub s: f64, pub e: f64, pub whole: bool }

/// The bars a place is on: the whole bars it touches.
fn bars(map: &TempoMap, s: f64, e: f64) -> (f64, f64) {
    (map.tick_of_bar((map.bar_at(s) + 1e-9).floor()), map.tick_of_bar((map.bar_at(e) - 1e-9).ceil()))
}

fn map_of(song: &Song) -> TempoMap {
    match &song.tempo {
        Some(m) => TempoMap::new(m.bpm0, &m.points, song.rate, m.sig0, &m.sigs),
        None => TempoMap::new(song.bpm, &[], song.rate, (4, 4), &[]),
    }
}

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

/// Where the edit changed the music, in whole bars (ticks), per track.
pub fn edit_places(ed: &Editor, e: &AgentEdit) -> Vec<EditPlace> {
    let song = ed.song();
    let clips = ed.doc.get_map("clips");
    let clips_id = clips.id();
    let mut by_cid: HashMap<ContainerID, String> = HashMap::new();
    for (k, v) in clips.keys().filter_map(|k| clips.get(&k).map(|v| (k, v))) {
        if let ValueOrContainer::Container(c) = v { by_cid.insert(c.id(), k.to_string()); }
    }
    let tracks = track_maps(ed);
    let mut out: Vec<EditPlace> = vec![];
    let whole_clip = |id: &str, out: &mut Vec<EditPlace>| {
        if let Some(c) = song.clips.iter().find(|c| c.id == id) { out.push(EditPlace { track: c.span.t.clone(), s: c.span.s, e: crate::clipprops::end_tick(&song, c), whole: false }); }
    };
    let mut done: Vec<String> = vec![];
    each(ed, e, |cid, d| {
        let Diff::Map(m) = d else { return };
        if *cid == clips_id { for k in m.updated.keys() { whole_clip(k, &mut out); } return; }
        if let Some(id) = by_cid.get(cid) { whole_clip(id, &mut out); return; }
        // A track's own settings: the bars its clips play in (Main and returns play everything: no bars of their own).
        if let Some(t) = tracks.get(cid) {
            if done.contains(t) || !song.tracks.iter().any(|x| x.id == *t) { return; }
            done.push(t.clone());
            let cs: Vec<_> = song.clips.iter().filter(|c| c.span.t == *t && c.lane.is_none()).collect();
            if !cs.is_empty() {
                let s = cs.iter().map(|c| c.span.s).fold(f64::MAX, f64::min);
                let en = cs.iter().map(|c| crate::clipprops::end_tick(&song, c)).fold(0.0, f64::max);
                out.push(EditPlace { track: t.clone(), s, e: en, whole: true });
            }
        }
    });
    let map = map_of(&song);
    let mut v: Vec<EditPlace> = out.into_iter().map(|x| { let (s, e) = bars(&map, x.s, x.e); EditPlace { s, e, ..x } }).filter(|x| x.e > x.s).collect();
    v.sort_by(|a, b| a.track.cmp(&b.track).then(a.s.partial_cmp(&b.s).unwrap_or(std::cmp::Ordering::Equal)));
    let mut joined: Vec<EditPlace> = vec![];
    for x in v {
        match joined.last_mut() {
            Some(l) if l.track == x.track && x.s <= l.e => { l.e = l.e.max(x.e); if !x.whole { l.whole = false; } }
            _ => joined.push(x),
        }
    }
    joined
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_round_outward() {
        let m = TempoMap::new(120.0, &[], 48000.0, (4, 4), &[]);
        let bar = m.tick_of_bar(1.0);
        let (s, e) = bars(&m, bar * 0.5 + 10.0, bar + 5.0);
        assert_eq!((s, e), (0.0, bar * 2.0));
        assert_eq!(bars(&m, bar, bar * 2.0), (bar, bar * 2.0));
    }
}

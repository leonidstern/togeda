//! Where an agent's edit changed the music (agentEdits.ts `editPlaces`): per track, the bars (timeline ticks, whole
//! bars) of the notes it wrote or took out, of each clip it made, moved or changed otherwise, or, for a track's own
//! settings (fader, pan, mute, plug-ins), all the bars its clips play in. `togeda tui` tints those bars.
use loro::event::Diff;
use loro::{ContainerID, ContainerTrait, Frontiers, Index, LoroDoc, LoroValue, ValueOrContainer, ID};
use std::collections::HashMap;
use togeda_project::edit::agent_edits::AgentEdit;
use togeda_project::types::Song;

#[derive(Clone, Debug, PartialEq)]
pub struct Place { pub track: String, pub s: f64, pub e: f64, pub whole: bool }

fn number(v: &LoroValue) -> Option<f64> {
    match v { LoroValue::I64(x) => Some(*x as f64), LoroValue::Double(x) => Some(*x), _ => None }
}

pub fn edit_places(doc: &LoroDoc, song: &Song, e: &AgentEdit) -> Vec<Place> {
    let clips = doc.get_map("clips");
    let clips_id = clips.id();
    // Each clip's container, by its id.
    let mut by_cid: HashMap<ContainerID, String> = HashMap::new();
    for k in clips.keys() {
        if let Some(ValueOrContainer::Container(c)) = clips.get(&k) { by_cid.insert(c.id(), k.to_string()); }
    }
    let clip_of = |id: &str| song.clips.iter().find(|c| c.id == id).cloned();
    let mut out: Vec<Place> = vec![];
    let whole = |out: &mut Vec<Place>, id: &str| { if let Some(c) = clip_of(id) { out.push(Place { track: c.span.t.clone(), s: c.span.s, e: c.end_tick, whole: false }); } };
    let mut done: std::collections::HashSet<String> = std::collections::HashSet::new();
    let tree = doc.get_tree("structure");
    for p in &e.pieces {
        let to = Frontiers::from(ID::new(p.peer, p.counter + p.len - 1));
        let Ok(diff) = doc.diff(&p.deps, &to) else { continue };
        for (cid, d) in diff.iter() {
            let Diff::Map(m) = d else { continue };
            if *cid == clips_id { for k in m.updated.keys() { whole(&mut out, k); } continue; }
            let c = by_cid.get(cid).and_then(|id| clip_of(id));
            let Some(c) = c else {
                // A track's own settings: the bars its clips play in, so Listen and the card's place have something.
                let Some(path) = doc.get_path_to_container(cid) else { continue };
                let (Some((_, Index::Key(root))), Some((_, Index::Node(node)))) = (path.first(), path.get(1)) else { continue };
                if root.as_ref() != "structure" { continue; }
                let node_s = node.to_string();
                let t = match tree.get_meta(*node).ok().and_then(|m| m.get("id")) { Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(), _ => node_s };
                // Main and returns play everything: no bars of their own
                if done.contains(&t) || !(song.tracks.iter().chain(song.returns.iter()).any(|x| x.id == t)) { continue; }
                done.insert(t.clone());
                let cs: Vec<_> = song.clips.iter().filter(|c| c.span.t == t && c.lane.is_none()).collect();
                if !cs.is_empty() {
                    out.push(Place { track: t, s: cs.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min), e: cs.iter().map(|c| c.end_tick).fold(f64::NEG_INFINITY, f64::max), whole: true });
                }
                continue;
            };
            for (k, v) in m.updated.iter() {
                let list = match v { Some(ValueOrContainer::Value(LoroValue::List(l))) => Some(l), _ => None };
                if let (true, Some(l), true) = (k.starts_with("n:"), list, c.notes.is_some()) {
                    let (t, len) = (l.get(1).and_then(number).unwrap_or(0.0), l.get(2).and_then(number).unwrap_or(0.0));
                    out.push(Place { track: c.span.t.clone(), s: crate::midi::on_timeline(song, &c, t), e: crate::midi::on_timeline(song, &c, t + len), whole: false });
                } else { whole(&mut out, &c.id); }
            }
        }
    }
    // Whole bars, joined where they touch on a track.
    let map = crate::midi::map(song);
    let mut bars: Vec<Place> = out.into_iter().map(|x| Place { track: x.track, s: map.tick_of_bar((map.bar_at(x.s) + 1e-9).floor()), e: map.tick_of_bar((map.bar_at(x.e) - 1e-9).ceil()), whole: x.whole })
        .filter(|x| x.e > x.s).collect();
    bars.sort_by(|a, b| a.track.encode_utf16().cmp(b.track.encode_utf16()).then(a.s.partial_cmp(&b.s).unwrap_or(std::cmp::Ordering::Equal)));
    let mut joined: Vec<Place> = vec![];
    for x in bars {
        match joined.last_mut() {
            Some(l) if l.track == x.track && x.s <= l.e => { l.e = l.e.max(x.e); if !x.whole { l.whole = false; } }
            _ => joined.push(x),
        }
    }
    joined
}

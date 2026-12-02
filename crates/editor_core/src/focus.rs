//! The tracks I'm touching play with a short lead in Native (Leo 2026-11-29, live edits; web main.tsx's focus
//! timer and client.ts `focus`): the selected track, the one my controller plays and any with its plug-in window
//! open, and every track their sound goes through on the way to Main (its Output or group, the returns it sends to,
//! Main), so a knob, preset, note or fader there is heard almost at once instead of 300 ms later (live edits 2).
use project::types::Song;
use std::collections::{BTreeSet, HashMap};

/// The tracks a change on `touched` is heard through: themselves and every one they play or send into, down to Main
/// (engine.ts `downstream`). Sorted, so an unchanged focus compares equal.
pub fn downstream<'a>(song: &Song, touched: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let main = song.main.as_ref().map(|m| m.id.as_str());
    let route: HashMap<&str, Option<&str>> = song.routes.iter().map(|(id, r)| (id.as_str(), r.to.as_deref())).collect();
    let by_id: HashMap<&str, &project::types::Track> = song.tracks.iter().chain(song.returns.iter()).map(|t| (t.id.as_str(), t)).collect();
    let mut out = BTreeSet::new();
    let mut todo: Vec<&str> = touched.into_iter().collect();
    while let Some(t) = todo.pop() {
        if !out.insert(t.to_string()) { continue; }
        if Some(t) == main { continue; }
        let Some(track) = by_id.get(t) else { continue };
        // Its Output (or the group it is in); none: Main.
        match route.get(t).copied().flatten() {
            Some(to) => todo.push(to),
            None => todo.extend(main),
        }
        todo.extend(track.sends.keys().map(String::as_str).filter(|r| by_id.contains_key(r)));
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use project::types::{Route, Track};

    fn track(id: &str, kind: &str) -> Track { Track { id: id.into(), kind: kind.into(), ..Default::default() } }

    #[test]
    fn a_touched_track_leads_with_what_it_plays_into() {
        let mut song = project::open_song(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        let mut bass = track("bass", "audio");
        bass.sends.insert("verb".into(), (-6.0, false));
        song.tracks = vec![bass, track("keys", "audio"), track("grp", "audio")];
        song.returns = vec![track("verb", "return")];
        song.main = Some(track("master", "master"));
        song.routes = vec![
            ("bass".into(), Route { to: Some("grp".into()), wanted: None, problem: None }),
            ("keys".into(), Route { to: None, wanted: None, problem: None }),
            ("grp".into(), Route { to: None, wanted: None, problem: None }),
        ];
        assert_eq!(downstream(&song, ["bass"]), vec!["bass", "grp", "master", "verb"]);
        assert_eq!(downstream(&song, ["keys"]), vec!["keys", "master"]);
        assert!(downstream(&song, std::iter::empty()).is_empty());
        assert_eq!(downstream(&song, ["gone"]), vec!["gone"]); // a track not in the song is only itself
    }
}

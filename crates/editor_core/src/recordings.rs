//! The browser's Recordings (web browser.ts `recordings`): jams from the Session app (one clip per player, id
//! `jam<started, hex>t<player>`) and takes recorded in this project (a track's take lanes).
use project::Song;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct JamPlayer { pub clip: String, pub name: String, pub frames: f64 }
#[derive(Clone, Debug, PartialEq)]
pub struct Jam { pub key: String, /** ms since 1970 */ pub started: f64, pub players: Vec<JamPlayer>, pub frames: f64 }
#[derive(Clone, Debug, PartialEq)]
pub struct Take { pub key: String, pub name: String, pub by: String, /** ms */ pub at: f64, pub frames: f64, pub clips: Vec<String> }

/// `jam<hex>t<n>` split into the start (hex) and the player.
fn jam_id(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix("jam")?;
    let (hex, n) = rest.split_once('t')?;
    (!hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).then_some((hex, n))
}

/// Newest first, as the web lists them.
pub fn recordings(song: &Song) -> (Vec<Jam>, Vec<Take>) {
    let mut jams: BTreeMap<String, Jam> = BTreeMap::new();
    for c in song.clips.iter().filter(|c| c.blob.is_some()) {
        let Some((hex, _)) = jam_id(&c.id) else { continue };
        let j = jams.entry(hex.to_string()).or_insert_with(|| {
            let n = u64::from_str_radix(hex, 16).unwrap_or(0) as f64;
            Jam { key: hex.to_string(), started: if n < 1e11 { n * 1000.0 } else { n }, players: vec![], frames: 0.0 }
        });
        j.players.push(JamPlayer { clip: c.id.clone(), name: if c.name.is_empty() { "Player".into() } else { c.name.clone() }, frames: c.span.n });
        j.frames = j.frames.max(c.span.n);
    }
    let mut takes = vec![];
    for t in &song.tracks {
        for l in &t.lanes {
            let own: Vec<_> = song.clips.iter().filter(|c| c.span.t == t.id && c.lane.as_deref() == Some(l.id.as_str())).collect();
            if own.is_empty() { continue; }
            takes.push(Take {
                key: format!("{}/{}", t.id, l.id), name: format!("{} · {}", t.name, l.name), by: l.by.clone(),
                at: own.iter().map(|c| c.ct).fold(f64::MAX, f64::min), frames: own.iter().map(|c| c.span.n).sum(),
                clips: own.iter().map(|c| c.id.clone()).collect(),
            });
        }
    }
    let mut jams: Vec<Jam> = jams.into_values().collect();
    jams.sort_by(|a, b| b.started.total_cmp(&a.started));
    takes.sort_by(|a, b| b.at.total_cmp(&a.at));
    (jams, takes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jam_ids_split() {
        assert_eq!(jam_id("jam65f1a2b0t2"), Some(("65f1a2b0", "2")));
        assert_eq!(jam_id("clip1"), None);
        assert_eq!(jam_id("jamt1"), None);
        assert_eq!(jam_id("jamzzt1"), None);
    }
}

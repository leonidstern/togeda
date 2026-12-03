//! Update Kit (web main.tsx updateKit, kitTracks.ts padAgain, kitPrint.ts printSources; Leo 2026-11-30, sound groups
//! rec 2): a kit made from tracks prints its source tracks again, from a beat before their first pad to 6 s after
//! the last, and each pad is cut again at the same place into a new file; notes and pad levels stay. Sources deleted
//! since keep their pads as they were. Pure: the app prints and keeps the files (timeline_kit.rs).
use project::edit::kit as k;
use project::types::{Song, Track};
use serde_json::{json, Value};

/// A pad cut starts this many frames before its hit, as Combine into Kit cut it.
pub const PRE: f64 = 48.0;
/// Frames (48 kHz) printed after the last pad's hit and length, so a ringing pad isn't cut short.
pub const AFTER: f64 = 6.0 * 48000.0;

/// One pad of a kit made from tracks: its key, the source track and where its hit was (ticks), how long the pad is
/// (frames), its level and name, and its file.
#[derive(Clone, Debug, PartialEq)]
pub struct Source { pub key: i64, pub track: String, pub tick: f64, pub frames: f64, pub gain_db: f64, pub name: String, pub hash: String }

/// The kit's sources (`kitFrom`), in its order.
pub fn sources(t: &Track) -> Vec<Source> {
    t.kit_from.iter().filter_map(|v| Some(Source {
        key: v.get("key")?.as_f64()? as i64, track: v.get("track")?.as_str()?.into(), tick: v.get("tick")?.as_f64()?,
        frames: v.get("frames")?.as_f64()?, gain_db: v.get("gainDb").and_then(Value::as_f64).unwrap_or(0.0),
        name: v.get("name")?.as_str()?.into(), hash: v.get("hash")?.as_str()?.into(),
    })).collect()
}

/// What Update Kit prints.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub track: String, pub slot: String, pub name: String,
    /// The source tracks still here, and those deleted since (their pads stay as they were).
    pub ids: Vec<String>, pub gone: Vec<String>,
    /// The print: from tick `s` to tick `e`, plus `tail` frames.
    pub s: f64, pub e: f64, pub tail: f64,
    pub from: Vec<Source>,
}

/// Why `kit` can't be updated, or the plan.
pub fn plan(song: &Song, kit: &str) -> Result<Plan, String> {
    let t = song.tracks.iter().find(|t| t.id == kit).ok_or("That track is gone.")?;
    let slot = t.fx.iter().find(|s| s.kit).ok_or_else(|| format!("{} has no kit.", t.name))?;
    let from = sources(t);
    if from.is_empty() { return Err(format!("{} wasn't made from tracks, so there's nothing to print again.", t.name)); }
    let (mut ids, mut gone) = (vec![], vec![]);
    for k in &from {
        if ids.contains(&k.track) || gone.contains(&k.track) { continue; }
        if song.tracks.iter().any(|x| x.id == k.track) { ids.push(k.track.clone()) } else { gone.push(k.track.clone()) }
    }
    if ids.is_empty() { return Err(format!("{}'s source tracks are gone, so there's nothing to print again.", t.name)); }
    let here = from.iter().filter(|k| ids.contains(&k.track));
    let s = (here.clone().map(|k| k.tick).fold(f64::INFINITY, f64::min) - project::PPQ).max(0.0);
    let e = here.clone().map(|k| k.tick).fold(0.0, f64::max);
    let tail = here.map(|k| k.frames).fold(0.0, f64::max) + AFTER;
    Ok(Plan { track: t.id.clone(), slot: slot.key.clone(), name: t.name.clone(), ids, gone, s, e, tail, from })
}

/// A pad cut again from its source's print (`at`: the print's first frame in the song, `hit`: the pad's hit, both
/// 48 kHz frames): from just before the hit, as long as the pad was.
pub fn pad_again(chs: &[Vec<f32>], at: f64, hit: f64, frames: f64) -> Vec<Vec<f32>> {
    let len = chs.first().map_or(0, Vec::len);
    let a = ((hit - at - PRE).max(0.0) as usize).min(len);
    let b = ((a as f64 + frames.max(0.0)) as usize).min(len);
    chs.iter().map(|c| c[a..b].to_vec()).collect()
}

/// Puts the new pad files in (inside one Undo step): `made` is (pad key, new file) for each pad printed again. The
/// kit's state keeps every pad at its level.
pub fn place(ed: &mut project::edit::Editor, p: &Plan, made: &[(i64, String)]) -> Result<(), String> {
    let from: Vec<Source> = p.from.iter().map(|k| match made.iter().find(|(key, _)| *key == k.key) {
        Some((_, h)) => Source { hash: h.clone(), ..k.clone() },
        None => k.clone(),
    }).collect();
    let zones: Vec<k::Zone> = from.iter().map(|k| k::Zone { key: k.key, hash: k.hash.clone(), gain_db: k.gain_db }).collect();
    let state = k::state(&zones)?;
    let list: Vec<Value> = from.iter().map(|k| json!({ "key": k.key, "track": k.track, "tick": k.tick, "frames": k.frames, "gainDb": k.gain_db, "name": k.name, "hash": k.hash })).collect();
    ed.set_kit_from(&p.track, &list);
    if !ed.set_kit(&p.track, &p.slot, &state, false) { return Err(format!("Couldn't change {}.", p.name)); }
    Ok(())
}

/// The status line after an update.
pub fn done_text(p: &Plan, printed: usize) -> String {
    let kept: Vec<&str> = p.from.iter().filter(|k| p.gone.contains(&k.track)).map(|k| k.name.as_str()).collect();
    format!("{}: {printed} pad{} printed again{}.", p.name, if printed == 1 { "" } else { "s" },
        if kept.is_empty() { String::new() } else { format!("; {} kept as they were (source deleted)", kept.join(", ")) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kit_doc() -> (tempfile::TempDir, crate::edit::EditDoc, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Kit").unwrap().togeda;
        let mut d = crate::edit::EditDoc::open(&path, "t").unwrap();
        let ts: Vec<String> = d.song().tracks.iter().filter(|t| !t.group && !t.vca).map(|t| t.id.clone()).collect();
        let (kit, src) = (ts[0].clone(), ts[1].clone());
        let fx = project::edit::NewFx { key: "kit1".into(), plugin: "AU:aumu:samp:appl".into(), name: "AUSampler".into(), vendor: "Apple".into(), format: "AU".into(), inst: true };
        assert!(d.ed.add_fx(&kit, &fx, false));
        let zones = [k::Zone { key: 36, hash: "a".repeat(64), gain_db: -3.0 }, k::Zone { key: 38, hash: "b".repeat(64), gain_db: 0.0 }];
        assert!(d.ed.set_kit(&kit, "kit1", &k::state(&zones).unwrap(), false));
        d.ed.set_kit_from(&kit, &[
            json!({ "key": 36, "track": src, "tick": 1920.0, "frames": 4800.0, "gainDb": -3.0, "name": "Kick", "hash": "a".repeat(64) }),
            json!({ "key": 38, "track": "gone-track", "tick": 3840.0, "frames": 9600.0, "gainDb": 0.0, "name": "Snare", "hash": "b".repeat(64) }),
        ]);
        d.ed.commit();
        (dir, d, kit, src)
    }

    #[test]
    fn update_prints_the_sources_still_here_and_keeps_the_others() {
        let (_d, mut doc, kit, src) = kit_doc();
        let song = doc.ed.song();
        let p = plan(&song, &kit).unwrap();
        assert_eq!((p.ids.clone(), p.gone.clone()), (vec![src.clone()], vec!["gone-track".to_string()]));
        assert_eq!((p.s, p.e), (1920.0 - project::PPQ, 1920.0));
        assert_eq!(p.tail, 4800.0 + AFTER);
        doc.ed.tx("Update Kit", |e| place(e, &p, &[(36, "c".repeat(64))]).unwrap());
        let t = doc.ed.song().tracks.iter().find(|t| t.id == kit).unwrap().clone();
        let from = sources(&t);
        assert_eq!((from[0].hash.clone(), from[0].gain_db, from[1].hash.clone()), ("c".repeat(64), -3.0, "b".repeat(64)));
        let zones = crate::kitpads::kit_zones(t.fx.iter().find(|s| s.kit).unwrap().state.as_deref().unwrap());
        assert_eq!(zones.iter().map(|z| (z.key, z.hash.chars().next().unwrap(), z.gain_db)).collect::<Vec<_>>(), [(36, 'c', -3.0), (38, 'b', 0.0)]);
        assert!(done_text(&p, 1).contains("Snare kept as they were"));
    }

    #[test]
    fn a_kit_not_made_from_tracks_says_so_and_pads_cut_at_their_hit() {
        let (_d, doc, kit, _) = kit_doc();
        let song = doc.ed.song();
        let other = song.tracks.iter().find(|t| t.id != kit && !t.group && !t.vca).unwrap();
        assert!(plan(&song, &other.id).unwrap_err().contains("has no kit"));
        let chs = vec![(0..100).map(|i| i as f32).collect::<Vec<_>>()];
        let pad = pad_again(&chs, 0.0, 60.0, 10.0);
        assert_eq!(pad[0], (12..22).map(|i| i as f32).collect::<Vec<_>>(), "48 frames before the hit");
        assert_eq!(pad_again(&chs, 0.0, 10.0, 500.0)[0].len(), 100, "clamped to the print");
    }
}

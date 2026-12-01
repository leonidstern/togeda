//! Sound options (web arrange/offers.ts; Leo 2026-11-30, "do recs" 1-6 on the sound options page): an agent offers a
//! few sounds for one place (`togeda offer`) and you step through them while the project plays, then Keep one. Three
//! places, one list each:
//!  - a plug-in slot: settings (the card's sound line, surf.rs source Claude);
//!  - a kit pad: a file for that pad (kitcard);
//!  - a clip: other audio for the same spot, the original first ("2 of 4" on its name bar, the ‹ name › line in the
//!    Clip View). Its place, length on the timeline, fades and name stay; only the audio changes.
//!
//! Each step plays only for this person (the snapshot the app plays is built with that option in, never written);
//! Keep writes it as one Undo step, Back plays what was there. Clip and pad options carry a level (`db`) against the
//! original that `togeda offer` measured, so they play equally loud; Keep keeps that level.
use crate::kitpads::{self, kit_zones};
use project::edit::{Editor, OfferAudio};
use project::types::{Clip, FxSlot, Song, Track};
use serde_json::Value;
use std::collections::BTreeMap;

/// At most this many options a place, besides the original.
pub const MAX_OFFERS: usize = 8;
/// Plug-in settings an agent offered show as this folder on the card's line.
pub const OFFER_FOLDER: &str = "Claude";

/// One offered sound (model.ts `SoundOffer`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offer {
    pub id: String, pub name: String, pub by: String, pub why: Option<String>,
    /// A plug-in's settings: inline (`st`) or by hash (`sh`), and the parameter values (`p`).
    pub st: Option<String>, pub sh: Option<String>, pub p: BTreeMap<String, f64>,
    /// The kit pad it is for (a slot's offers hold plug-in settings and pads' files together).
    pub pad: Option<i64>,
    /// A clip's or pad's file, where in it (frames), Seg. BPM, channel, warp markers and level against the original.
    pub b: Option<String>, pub o: f64, pub wb: Option<f64>, pub ch: Option<i64>, pub wm: Vec<(f64, f64)>, pub db: f64,
    pub bars: Option<(f64, f64)>,
}

/// The offers a list value holds (the reader's checked JSON).
pub fn parse(v: Option<&Value>) -> Vec<Offer> {
    let Some(a) = v.and_then(Value::as_array) else { return vec![] };
    a.iter().filter_map(|x| {
        let s = |k: &str| x.get(k).and_then(Value::as_str).map(str::to_string);
        let f = |k: &str| x.get(k).and_then(Value::as_f64);
        Some(Offer {
            id: s("id")?, name: s("name")?, by: s("by").unwrap_or_default(), why: s("why"),
            st: s("st"), sh: s("sh"),
            p: x.get("p").and_then(Value::as_object).map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect()).unwrap_or_default(),
            pad: x.get("pad").and_then(Value::as_i64),
            b: s("b"), o: f("o").unwrap_or(0.0), wb: f("wb"), ch: x.get("ch").and_then(Value::as_i64),
            wm: x.get("wm").and_then(Value::as_array).map(|w| w.iter().filter_map(|m| Some((m.get("f")?.as_f64()?, m.get("b")?.as_f64()?))).collect()).unwrap_or_default(),
            db: f("db").unwrap_or(0.0),
            bars: x.get("bars").and_then(Value::as_array).and_then(|b| Some((b.first()?.as_f64()?, b.get(1)?.as_f64()?))),
        })
    }).collect()
}

/// Where a list of options is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Clip(String),
    Pad { track: String, key: String, pad: i64 },
    Fx { track: String, key: String },
}

pub fn slot_of<'a>(song: &'a Song, track: &str, key: &str) -> Option<(&'a Track, &'a FxSlot)> {
    let t = song.tracks.iter().chain(song.returns.iter()).chain(song.main.iter()).find(|t| t.id == track)?;
    Some((t, t.fx.iter().find(|s| s.key == key)?))
}

/// The options at a place, in order (a clip's and a pad's original first).
pub fn offers_at(song: &Song, p: &Place) -> Vec<Offer> {
    match p {
        Place::Clip(id) => song.clips.iter().find(|c| &c.id == id).map(|c| parse(c.offers.as_ref())).unwrap_or_default(),
        Place::Pad { track, key, pad } => slot_of(song, track, key).map(|(_, s)| parse(s.offers.as_ref()).into_iter().filter(|x| x.pad == Some(*pad)).collect()).unwrap_or_default(),
        Place::Fx { track, key } => slot_of(song, track, key).map(|(_, s)| parse(s.offers.as_ref()).into_iter().filter(|x| x.pad.is_none()).collect()).unwrap_or_default(),
    }
}

/// The option that plays now: a clip's `offerOn`, a pad's `padOn`; for a plug-in, the one its preset names.
pub fn on_at(song: &Song, p: &Place) -> Option<String> {
    let list = offers_at(song, p);
    if list.is_empty() { return None; }
    match p {
        Place::Clip(id) => {
            let on = song.clips.iter().find(|c| &c.id == id).and_then(|c| c.offer_on.clone());
            Some(on.filter(|o| list.iter().any(|x| &x.id == o)).unwrap_or_else(|| list[0].id.clone()))
        }
        Place::Pad { track, key, pad } => {
            let id = slot_of(song, track, key).and_then(|(_, s)| s.pad_on.as_ref()?.get(pad.to_string())?.as_str().map(str::to_string));
            Some(id.filter(|i| list.iter().any(|x| &x.id == i)).unwrap_or_else(|| list[0].id.clone()))
        }
        Place::Fx { track, key } => {
            let r = slot_of(song, track, key)?.1.preset.as_ref()?;
            let (name, folder) = (r.get("name")?.as_str()?, r.get("folder").and_then(Value::as_str));
            (r.get("factory").and_then(Value::as_bool) == Some(true) && folder == Some(OFFER_FOLDER)).then(|| list.iter().find(|x| x.name == name).map(|x| x.id.clone())).flatten()
        }
    }
}

/// "2 of 4" for a clip with options (on its name bar); None without them.
pub fn clip_label(song: &Song, clip: &str) -> Option<String> {
    let p = Place::Clip(clip.to_string());
    let list = offers_at(song, &p);
    if list.len() < 2 { return None; }
    let on = on_at(song, &p)?;
    Some(format!("{} of {}", list.iter().position(|x| x.id == on)? + 1, list.len()))
}

/// The fields a clip gets for option `x`, from what it plays now (`on`): trims since carry over, in x's own frames
/// (offers.ts `clipAudioFor`). A warped clip's beat is wb_on frames-per-beat apart from x's, so trims and length scale.
pub fn clip_audio_for(c: &Clip, on: Option<&Offer>, x: &Offer) -> Option<OfferAudio> {
    let warped = c.warp.as_ref().is_some_and(|w| w.on);
    let wb_on = on.and_then(|o| o.wb).or(c.wb);
    let wb_x = x.wb.or(c.wb);
    let r = match (warped, wb_on, wb_x) { (true, Some(a), Some(b)) if a != 0.0 && b != 0.0 => a / b, _ => 1.0 };
    let d = on.map_or(0.0, |o| c.span.o - o.o); // trimmed since it was offered, in on's frames
    Some(OfferAudio {
        id: x.id.clone(), blob: x.b.clone()?, o: (x.o + d * r).max(0.0), n: c.span.n * r,
        wb: x.wb.or(c.wb), ch: x.ch, wm: x.wm.clone(),
        gain_db: ((c.gain_db - on.map_or(0.0, |o| o.db) + x.db) * 10.0).round() / 10.0,
    })
}

/// Option `id` of clip `clip` as the audio it plays (for the heard snapshot, or for Keep).
pub fn clip_option(song: &Song, clip: &str, id: &str) -> Option<OfferAudio> {
    let c = song.clips.iter().find(|c| c.id == clip)?;
    let p = Place::Clip(clip.to_string());
    let list = offers_at(song, &p);
    let x = list.iter().find(|o| o.id == id)?;
    let on_id = on_at(song, &p);
    let on = list.iter().find(|o| Some(&o.id) == on_id.as_ref());
    clip_audio_for(c, on, x)
}

/// A kit's state with pad `pad` playing option `id` (its file, its level against the original), and the zone's new gain.
pub fn pad_option_state(song: &Song, track: &str, key: &str, pad: i64, id: &str) -> Option<String> {
    let (_, slot) = slot_of(song, track, key)?;
    let p = Place::Pad { track: track.into(), key: key.into(), pad };
    let list = offers_at(song, &p);
    let x = list.iter().find(|o| o.id == id)?;
    let on_id = on_at(song, &p);
    let on = list.iter().find(|o| Some(&o.id) == on_id.as_ref());
    let mut zones = kit_zones(slot.state.as_deref()?);
    let z = zones.iter_mut().find(|z| z.key == pad)?;
    z.hash = x.b.clone()?;
    z.gain_db = ((z.gain_db - on.map_or(0.0, |o| o.db) + x.db).clamp(kitpads::LEVEL_MIN, kitpads::LEVEL_MAX) * 10.0).round() / 10.0;
    project::edit::kit::state(&zones).ok()
}

/// Puts option `id` in at a clip or pad for good (Keep, `togeda offer --keep`); the words for the step, or None
/// when nothing changed. Plug-in settings are kept by surf.rs. No commit.
pub fn use_offer(ed: &mut Editor, song: &Song, place: &Place, id: &str) -> Option<String> {
    match place {
        Place::Clip(cid) => {
            let f = clip_option(song, cid, id)?;
            let name = song.clips.iter().find(|c| &c.id == cid)?.name.clone();
            let x_name = offers_at(song, place).into_iter().find(|o| o.id == id)?.name;
            ed.set_offer_audio(cid, &f);
            Some(format!("{name}: {x_name}"))
        }
        Place::Pad { track, key, pad } => {
            let st = pad_option_state(song, track, key, *pad, id)?;
            let x = offers_at(song, place).into_iter().find(|o| o.id == id)?;
            let (t, _) = slot_of(song, track, key)?;
            ed.set_pad_on(track, key, *pad, Some(id));
            ed.set_kit(track, key, &st, false);
            if let Some(z) = kit_zones(&st).iter().find(|z| z.key == *pad) { ed.set_kit_from_gain(track, *pad, z.gain_db); }
            Some(format!("{} pad {pad}: {}", t.name, x.name))
        }
        Place::Fx { .. } => None,
    }
}

/// "2 of 4" for every clip that has options (the name bar's right end), by clip id.
pub fn tags(song: &Song) -> std::collections::HashMap<String, String> {
    song.clips.iter().filter(|c| c.offers.is_some()).filter_map(|c| Some((c.id.clone(), clip_label(song, &c.id)?))).collect()
}

/// Puts the sounds this person tries on clips into a snapshot input (`song_rate` frames a second to the input's).
/// The clip keeps its place on the timeline, length, fades and name; only the audio changes.
pub fn apply_tries(input: &mut snapshot::SnapshotInput, song_rate: f64, tries: &[(String, OfferAudio)]) {
    let k = input.rate / song_rate.max(1.0);
    for (id, f) in tries {
        let Some(c) = input.clips.iter_mut().find(|c| &c.id == id) else { continue };
        c.blob = Some(f.blob.clone());
        c.span.o = (f.o * k).round();
        c.span.n = (f.n * k).round().max(1.0);
        c.ch = f.ch.map(|n| n as i32);
        c.gain_db = f.gain_db;
        if c.warp.is_some() { c.wb = f.wb; c.wm = f.wm.iter().map(|(fr, b)| (fr * k, *b)).collect(); }
    }
}

/// What a place is called in words ("Hat Loop", "Drums Kit pad 38", "Keys Omnisphere").
pub fn place_name(song: &Song, p: &Place) -> String {
    match p {
        Place::Clip(id) => song.clips.iter().find(|c| &c.id == id).map(|c| c.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "a clip".into()),
        Place::Pad { track, key, pad } => format!("{} pad {pad}", slot_of(song, track, key).map_or("a kit", |(t, _)| t.name.as_str())),
        Place::Fx { track, key } => slot_of(song, track, key).map_or("a track plug-in".into(), |(t, s)| format!("{} {}", t.name, s.name)),
    }
}

/// The step a ‹ › press goes to from `on` (wraps), as an index into the list.
pub fn step_index(len: usize, on: usize, dir: i32) -> usize { if len == 0 { 0 } else { (on as i64 + dir as i64).rem_euclid(len as i64) as usize } }

/// Every file the offers of this project name (clips' and pads'), so the app has their frames before they are heard.
pub fn files_of(song: &Song) -> Vec<String> {
    let mut out: Vec<String> = song.clips.iter().flat_map(|c| parse(c.offers.as_ref())).filter_map(|o| o.b).collect();
    for t in song.tracks.iter().chain(song.returns.iter()) {
        for s in &t.fx { out.extend(parse(s.offers.as_ref()).into_iter().filter_map(|o| o.b)); }
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    /// mix.togeda's first audio clip with two offered sounds on it.
    fn song() -> (Song, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Offers").unwrap().togeda;
        let mut s = (*crate::edit::EditDoc::open(&path, "t").unwrap().song()).clone();
        let mut c = (**s.clips.iter().find(|c| c.notes.is_none()).expect("an audio clip")).clone();
        c.name = "Hat Loop".into();
        c.gain_db = -2.0;
        c.wb = Some(120.0);
        c.warp = None;
        c.span.o = 1000.0;
        c.span.n = 48000.0;
        c.offer_on = None;
        c.offers = Some(json!([
            {"id": "a", "name": "Original", "by": "x", "at": 0, "b": "a".repeat(64), "o": 1000, "wb": 120},
            {"id": "b", "name": "Brighter", "by": "x", "at": 0, "b": "b".repeat(64), "o": 500, "wb": 100, "db": 3},
        ]));
        let id = c.id.clone();
        s.clips.push(Arc::new(c));
        let n = s.clips.len();
        s.clips.swap(0, n - 1);
        (s, id)
    }

    #[test]
    fn offers_parse_and_the_label_counts_them() {
        let (mut s, id) = song();
        let o = offers_at(&s, &Place::Clip(id.clone()));
        assert_eq!((o.len(), o[1].name.as_str(), o[1].db, o[1].wb), (2, "Brighter", 3.0, Some(100.0)));
        assert_eq!(clip_label(&s, &id).as_deref(), Some("1 of 2"));
        let mut c = (*s.clips[0]).clone();
        c.offer_on = Some("b".into());
        s.clips[0] = Arc::new(c);
        assert_eq!(clip_label(&s, &id).as_deref(), Some("2 of 2"));
        assert_eq!(clip_label(&s, "nope"), None);
        assert_eq!(files_of(&s).len(), 2);
    }

    #[test]
    fn a_clip_option_keeps_its_place_and_plays_as_loud() {
        let (s, id) = song();
        let c = s.clips[0].clone();
        let list = offers_at(&s, &Place::Clip(id.clone()));
        let f = clip_audio_for(&c, Some(&list[0]), &list[1]).unwrap();
        // Unwarped: the trim since (0) carries over, the length stays, the level is the original's plus the option's 3 dB.
        assert_eq!((f.o, f.n, f.gain_db, f.wb), (500.0, 48000.0, 1.0, Some(100.0)));
        assert_eq!(clip_option(&s, &id, "b").unwrap().blob, "b".repeat(64));
        // Warped: a beat of the original is 120/100 frames-per-beat of the option's: length and trim scale.
        let mut w = (*c).clone();
        w.warp = Some(project::types::Warp { on: true, mode: "complex".into(), transpose: 0.0, formants: false });
        w.span.o = 1200.0; // trimmed 200 since it was offered
        let f = clip_audio_for(&w, Some(&list[0]), &list[1]).unwrap();
        assert!((f.n - 48000.0 * 1.2).abs() < 1e-6 && (f.o - (500.0 + 200.0 * 1.2)).abs() < 1e-6);
        // An option without a file plays nothing.
        assert!(clip_audio_for(&c, None, &Offer { id: "z".into(), ..Default::default() }).is_none());
    }

    #[test]
    fn a_pad_option_swaps_the_file_and_matches_the_level() {
        let (mut s, _) = song();
        let hash = |c: char| c.to_string().repeat(64);
        let state = project::edit::kit::state(&[project::edit::kit::Zone { key: 38, hash: hash('1'), gain_db: -1.0 }]).unwrap();
        let t = s.tracks.iter_mut().find(|t| !t.group && !t.vca).unwrap();
        t.fx = vec![FxSlot { key: "k".into(), plugin: "AU:aumu:samp:appl".into(), kit: true, state: Some(state), pads: Some(Default::default()),
            offers: Some(json!([{"id": "o1", "name": "Tight", "by": "x", "at": 0, "pad": 38, "b": hash('2'), "db": -2}, {"id": "o2", "name": "Open", "by": "x", "at": 0, "pad": 42, "b": hash('3')}])), ..Default::default() }];
        let (tid, p) = (t.id.clone(), Place::Pad { track: t.id.clone(), key: "k".into(), pad: 38 });
        assert_eq!(offers_at(&s, &p).len(), 1, "only this pad's options");
        // The original isn't in the list: the first option is "on" until another is picked.
        assert_eq!(on_at(&s, &p).as_deref(), Some("o1"));
        let st = pad_option_state(&s, &tid, "k", 38, "o1").unwrap();
        let z = &kit_zones(&st)[0];
        assert_eq!((z.hash.clone(), z.gain_db), (hash('2'), -1.0 - (-2.0) + -2.0));
        assert!(pad_option_state(&s, &tid, "k", 38, "nope").is_none());
    }

    #[test]
    fn a_tried_clip_plays_the_option_in_the_snapshot_and_nothing_else_changes() {
        let (s, id) = song();
        let tl = s.timeline();
        let frames: std::collections::HashMap<String, f64> = [("b".repeat(64), 96000.0)].into();
        let mut input = crate::session::snapshot_input(&s, &tl, 48000, &frames, |_| {});
        let before = input.clips.iter().find(|c| c.id == id).unwrap().clone();
        let f = clip_option(&s, &id, "b").unwrap();
        apply_tries(&mut input, s.rate, &[(id.clone(), f)]);
        let c = input.clips.iter().find(|c| c.id == id).unwrap();
        assert_eq!((c.blob.clone(), c.span.o, c.gain_db), (Some("b".repeat(64)), 500.0 * 48000.0 / s.rate, 1.0));
        assert_eq!((c.span.t.clone(), c.span.s, c.fades.is_some()), (before.span.t.clone(), before.span.s, before.fades.is_some()), "place and fades stay");
        assert_eq!(input.files.get(&"b".repeat(64)), Some(&96000.0), "the app already knows how long the option is");
    }

    #[test]
    fn stepping_wraps() {
        assert_eq!((step_index(4, 3, 1), step_index(4, 0, -1), step_index(0, 0, 1)), (0, 3, 0));
    }
}

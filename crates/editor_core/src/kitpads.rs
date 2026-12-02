//! A kit's pads, read back from its state (web sampler.ts `kitZones`, kitTracks.ts `kitPads`, `setPadLevel`,
//! `trackHits`, model.ts `quietPads`; Leo 2026-11-30, "do pad grid" on the kit card designs, then "recs"). A kit is
//! AUSampler with Togeda's own state: one zone a key, each zone one pad file by sha256 (project::edit::kit writes it).
//! Pads are named as Combine into Kit named them (`kitFrom`), else by their file ("Loop Kick" in "Loop Kit" is
//! "Kick"). Mute and solo are slot keys (`padMute`, `padSolo`) shared by everyone; the snapshot's `quiet_pitches`
//! make the engine skip those notes.
use base64::Engine as _;
use project::edit::kit as k;
use project::types::{FxSlot, Song, Track};
use std::collections::BTreeSet;

/// AUSampler plays a zone this far under the file at velocity 127 (measured on the Mac, 2026-11-30).
pub const KIT_GAIN_DB: f64 = 7.3;
const AUDIO_REF: &str = "togeda-audio:";

/// A pad: its key, file, level and name; `from` is the track it was made from (a kit made from tracks).
#[derive(Clone, Debug, PartialEq)]
pub struct KitPad { pub key: i64, pub hash: String, pub gain_db: f64, pub name: String, pub from: Option<String> }

fn tag(line: &str, name: &str) -> Option<String> {
    let l = line.trim();
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    l.strip_prefix(&open)?.strip_suffix(&close).map(|s| s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">"))
}
fn depth(line: &str) -> usize { line.chars().take_while(|c| *c == '\t').count() }

/// A kit's zones back from its state (our own XML): key, file and level, in key order; empty when it isn't one.
pub fn kit_zones(state: &str) -> Vec<k::Zone> {
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(state.trim()) else { return vec![] };
    let Ok(xml) = String::from_utf8(bytes) else { return vec![] };
    let lines: Vec<&str> = xml.lines().collect();
    let mut refs: std::collections::BTreeMap<String, String> = Default::default();
    let mut zones: Vec<(String, f64, i64)> = vec![]; // (waveform "Sample:n", gain, key)
    let mut i = 0;
    while i < lines.len() {
        let Some(key) = tag(lines[i], "key") else { i += 1; continue };
        let d = depth(lines[i]);
        if key == "file-references" {
            // the dict after it: <key>Sample:n</key><string>togeda-audio:hash</string>
            let mut j = i + 2;
            while j < lines.len() && depth(lines[j]) > d {
                if let (Some(sk), Some(sv)) = (tag(lines[j], "key"), lines.get(j + 1).and_then(|l| tag(l, "string"))) { refs.insert(sk, sv); j += 1; }
                j += 1;
            }
            i = j;
            continue;
        }
        if key == "Zones" {
            let mut j = i + 2;
            let (mut wave, mut gain, mut min) = (0i64, 0.0, 0i64);
            let mut open = false;
            while j < lines.len() && depth(lines[j]) > d {
                let l = lines[j];
                if depth(l) == d + 1 && l.trim() == "<dict>" { open = true; wave = 0; gain = 0.0; min = 0; }
                else if depth(l) == d + 1 && l.trim() == "</dict>" && open { zones.push((format!("Sample:{wave}"), gain, min)); open = false; }
                else if let Some(zk) = tag(l, "key").filter(|_| depth(l) == d + 2) {
                    let v = lines.get(j + 1).map(|x| x.trim()).unwrap_or("");
                    let num = |t: &str| tag(t, "integer").or_else(|| tag(t, "real")).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                    match zk.as_str() { "waveform" => wave = num(v) as i64, "gain" => gain = num(v), "min key" => min = num(v) as i64, _ => {} }
                    j += 1;
                }
                j += 1;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    let mut out: Vec<k::Zone> = zones.into_iter().filter_map(|(w, g, key)| {
        let hash = refs.get(&w)?.strip_prefix(AUDIO_REF)?.to_string();
        (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
            .then(|| k::Zone { key, hash, gain_db: ((g - KIT_GAIN_DB) * 10.0).round() / 10.0 })
    }).collect();
    out.sort_by_key(|z| z.key);
    out
}

/// The pads of a kit: named as Combine into Kit named them, else by their file.
pub fn kit_pads(song: &Song, track: &Track, slot: &FxSlot) -> Vec<KitPad> {
    let base = track.name.strip_suffix(" Kit").unwrap_or(&track.name).to_string();
    kit_zones(slot.state.as_deref().unwrap_or("")).into_iter().map(|z| {
        let from = track.kit_from.iter().find(|f| f.get("key").and_then(|v| v.as_i64()) == Some(z.key));
        let file = song.files.iter().find(|f| f.hash == z.hash).map(|f| f.name.trim_end_matches(".wav").trim_end_matches(".WAV").to_string()).unwrap_or_else(|| format!("Pad {}", z.key));
        let name = from.and_then(|f| f.get("name").and_then(|v| v.as_str()).map(str::to_string))
            .unwrap_or_else(|| if !base.is_empty() && file.starts_with(&format!("{base} ")) { file[base.len() + 1..].to_string() } else { file });
        KitPad { key: z.key, hash: z.hash, gain_db: z.gain_db, name, from: from.and_then(|f| f.get("track").and_then(|v| v.as_str()).map(str::to_string)) }
    }).collect()
}

/// A pad's level range on the card's knob and what the engine takes (-60 to +12 dB).
pub const LEVEL_MIN: f64 = -60.0;
pub const LEVEL_MAX: f64 = 12.0;
/// The knob's own range (agents go lower).
pub const KNOB_LO: f64 = -30.0;
pub const KNOB_HI: f64 = 12.0;
pub fn level_to_v(db: f64) -> f64 { (db.clamp(KNOB_LO, KNOB_HI) - KNOB_LO) / (KNOB_HI - KNOB_LO) }
pub fn level_from_v(v: f64) -> f64 { ((KNOB_LO + v.clamp(0.0, 1.0) * (KNOB_HI - KNOB_LO)) * 10.0).round() / 10.0 }
/// "+3.0 dB", "−6.0 dB".
pub fn db_text(db: f64) -> String { format!("{}{:.1} dB", if db > 0.0 { "+" } else if db < 0.0 { "−" } else { "" }, db.abs()) }

/// The kit's state with pad `key` at `db`; None when the pad isn't in it.
pub fn state_with_level(state: &str, key: i64, db: f64) -> Option<(String, f64)> {
    let mut zones = kit_zones(state);
    let z = zones.iter_mut().find(|z| z.key == key)?;
    z.gain_db = db.clamp(LEVEL_MIN, LEVEL_MAX);
    z.gain_db = (z.gain_db * 10.0).round() / 10.0;
    let at = z.gain_db;
    k::state(&zones).ok().map(|s| (s, at))
}

/// One pad's level (AUSampler's zone gain), the kit's state written again, `kitFrom` too. One edit; no commit.
pub fn set_pad_level(ed: &mut project::edit::Editor, track: &str, slot: &FxSlot, key: i64, db: f64) -> bool {
    let Some((st, at)) = state_with_level(slot.state.as_deref().unwrap_or(""), key, db) else { return false };
    ed.set_kit_from_gain(track, key, at);
    ed.set_kit(track, &slot.key, &st, false)
}

/// The notes a kit doesn't play: its muted pads, and with any solo on, every pad not soloed (model.ts `quietPads`).
pub fn quiet_pitches(slot: &FxSlot) -> Vec<u8> {
    let Some(p) = slot.pads.as_ref().filter(|_| slot.kit && !slot.bypass) else { return vec![] };
    if p.mute.is_empty() && p.solo.is_empty() { return vec![]; }
    (0u8..128).filter(|n| { let n = *n as i64; p.mute.contains(&n) || (!p.solo.is_empty() && !p.solo.contains(&n)) }).collect()
}

/// Whether pad `key` is quiet now (muted, or something else is soloed).
pub fn is_quiet(slot: &FxSlot, key: i64) -> bool {
    slot.pads.as_ref().is_some_and(|p| p.mute.contains(&key) || (!p.solo.is_empty() && !p.solo.contains(&key)))
}

/// A note starting this long ago still lights its pad, when it is shorter (ticks).
pub const FLASH: f64 = project::PPQ / 6.0;

/// The pads whose notes sound at tick `at` on the kit's track (pads light while their notes play, as Live's).
pub fn lit_pads(song: &Song, track: &str, at: f64) -> BTreeSet<i64> {
    let fpt = 0.5 / project::PPQ * song.rate;
    let mut on = BTreeSet::new();
    for c in song.clips.iter().filter(|c| c.span.t == track && c.lane.is_none() && !c.mute) {
        let Some(notes) = &c.notes else { continue };
        let (o, n) = (c.span.o / fpt, c.span.n / fpt);
        if at < c.span.s || at > c.span.s + c.span.n { continue; }
        // Only what could sound now: from the clip's start to its end, loop repeated.
        for x in project::edit::notes_in_range(notes, c.ml, o, o + n) {
            if x.off { continue; }
            // Ticks of the 120 BPM source become frames; the clip plays at the project's tempo when warped, which is
            // close enough for a light.
            let start = c.span.s + (x.t.max(o) - o) * fpt;
            let end = c.span.s + ((x.t + x.d).min(o + n) - o) * fpt;
            if at >= start && at < end.max(start + FLASH * fpt) { on.insert(x.p); }
        }
    }
    on
}

/// General MIDI's drum for a key, as a heading on an empty pad.
pub fn drum_name(p: i64) -> Option<&'static str> {
    Some(match p { 35 => "Kick 2", 36 => "Kick", 37 => "Rim", 38 => "Snare", 39 => "Clap", 40 => "Snare 2", 41 => "Floor Tom", 42 => "Hat", 43 => "Tom 3", 44 => "Pedal Hat", 45 => "Low Tom", 46 => "Open Hat", 47 => "Tom 2", 48 => "Tom 2",
        49 => "Crash", 50 => "Tom 1", 51 => "Ride", 52 => "China", 53 => "Ride Bell", 54 => "Tambourine", 55 => "Splash", 56 => "Cowbell", 57 => "Crash 2", 62 => "Conga High", 64 => "Conga Low", 70 => "Shaker", _ => return None })
}

/// Pads in view, 4 across, the lowest key bottom left (Live, MPCs).
pub const PAGE: i64 = 16;
pub const ROW: i64 = 4;
pub const TOP: i64 = 128 - PAGE;
/// The first key in view: the kit's own place, else where its first pad is.
pub fn first_view(pads: &[KitPad]) -> i64 {
    let first = pads.first().map_or(36, |p| p.key);
    let at = if first >= 36 && pads.iter().all(|p| p.key < 52) { 36 } else { first - first % ROW };
    at.clamp(0, TOP)
}
/// Moves the view to `to`, whole rows.
pub fn view_at(to: i64) -> i64 { (to - to.rem_euclid(ROW)).clamp(0, TOP) }

#[cfg(test)]
mod tests {
    use super::*;

    fn kit(zones: &[(i64, char, f64)]) -> String {
        k::state(&zones.iter().map(|(key, h, g)| k::Zone { key: *key, hash: h.to_string().repeat(64), gain_db: *g }).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn zones_come_back_as_written_with_their_level() {
        let st = kit(&[(42, 'c', -3.0), (38, 'b', 0.0)]);
        let z = kit_zones(&st);
        assert_eq!(z.iter().map(|z| (z.key, z.hash.chars().next().unwrap(), z.gain_db)).collect::<Vec<_>>(), vec![(38, 'b', 0.0), (42, 'c', -3.0)]);
        assert!(kit_zones("not base64 !").is_empty());
    }

    #[test]
    fn a_level_goes_into_the_state_and_is_read_back_clamped() {
        let st = kit(&[(36, 'a', 0.0), (38, 'b', 0.0)]);
        let (s2, at) = state_with_level(&st, 38, -4.25).unwrap();
        assert_eq!(at, -4.3);
        let z = kit_zones(&s2);
        assert_eq!((z[0].gain_db, z[1].gain_db), (0.0, -4.3));
        assert_eq!(state_with_level(&st, 38, -99.0).unwrap().1, -60.0);
        assert!(state_with_level(&st, 40, 0.0).is_none());
        assert_eq!(level_from_v(level_to_v(-6.0)), -6.0);
        assert_eq!(db_text(-6.0), "−6.0 dB");
    }

    #[test]
    fn mute_and_solo_make_quiet_pitches() {
        let mut s = FxSlot { kit: true, pads: Some(project::types::Pads { mute: vec![38], solo: vec![] }), ..Default::default() };
        assert_eq!(quiet_pitches(&s), vec![38]);
        s.pads = Some(project::types::Pads { mute: vec![], solo: vec![36, 42] });
        let q = quiet_pitches(&s);
        assert!(!q.contains(&36) && !q.contains(&42) && q.contains(&38) && q.len() == 126);
        assert!(is_quiet(&s, 38) && !is_quiet(&s, 36));
        s.pads = Some(project::types::Pads { mute: vec![36], solo: vec![36] });
        assert!(quiet_pitches(&s).contains(&36), "a muted pad stays quiet even soloed");
        s.bypass = true;
        assert!(quiet_pitches(&s).is_empty());
    }

    #[test]
    fn the_view_starts_on_the_first_page_for_a_kit_and_moves_in_rows() {
        let pad = |key| KitPad { key, hash: String::new(), gain_db: 0.0, name: String::new(), from: None };
        assert_eq!(first_view(&[pad(36), pad(42)]), 36);
        assert_eq!(first_view(&[pad(60), pad(63)]), 60);
        assert_eq!(first_view(&[]), 36);
        assert_eq!(view_at(41), 40);
        assert_eq!(view_at(500), TOP);
        assert_eq!(view_at(-5), 0);
    }

    /// A project with a kit on its first audio track (the kit's state, two pads), opened through the editor.
    fn kit_doc() -> (tempfile::TempDir, crate::edit::EditDoc, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::fixture::make_project(dir.path(), "Kit").unwrap().togeda;
        let mut d = crate::edit::EditDoc::open(&path, "t").unwrap();
        let t = d.song().tracks.iter().find(|t| !t.group && !t.vca).unwrap().id.clone();
        let fx = project::edit::NewFx { key: "kit1".into(), plugin: "AU:aumu:samp:appl".into(), name: "AUSampler".into(), vendor: "Apple".into(), format: "AU".into(), inst: true };
        assert!(d.ed.add_fx(&t, &fx, false));
        assert!(d.ed.set_kit(&t, "kit1", &kit(&[(36, 'a', 0.0), (38, 'b', 0.0)]), true));
        (dir, d, t)
    }

    #[test]
    fn pad_mute_and_solo_are_slot_keys_that_reach_the_snapshot_and_undo() {
        let (_dir, mut d, t) = kit_doc();
        assert!(d.ed.tx("Mute Pad", |e| e.set_pad_switch(&t, "kit1", 38, false, true)));
        assert!(!d.ed.tx("again", |e| e.set_pad_switch(&t, "kit1", 38, false, true)), "already muted: nothing changes");
        let song = d.song();
        let slot = song.tracks.iter().find(|x| x.id == t).unwrap().fx.iter().find(|s| s.key == "kit1").unwrap();
        assert_eq!(slot.pads.as_ref().unwrap().mute, vec![38]);
        let input = crate::session::snapshot_input(&song, &d.timeline(), 48000, &Default::default(), |_| {});
        assert_eq!(input.tracks.iter().find(|x| x.id == t).unwrap().quiet_pitches, vec![38]);
        assert!(d.ed.tx("Solo Pad", |e| e.set_pad_switch(&t, "kit1", 36, true, true)));
        let song = d.song();
        let q = &crate::session::snapshot_input(&song, &d.timeline(), 48000, &Default::default(), |_| {}).tracks.iter().find(|x| x.id == t).unwrap().quiet_pitches.clone();
        assert!(!q.contains(&36) && q.contains(&38) && q.contains(&37));
        d.undo();
        d.undo();
        let song = d.song();
        assert_eq!(song.tracks.iter().find(|x| x.id == t).unwrap().fx.iter().find(|s| s.key == "kit1").unwrap().pads.as_ref().unwrap().mute, Vec::<i64>::new());
    }

    #[test]
    fn a_pad_level_is_one_undo_step_and_survives_a_reload() {
        let (_dir, mut d, t) = kit_doc();
        let slot = d.song().tracks.iter().find(|x| x.id == t).unwrap().fx.iter().find(|s| s.key == "kit1").unwrap().clone();
        assert!(d.ed.tx("Pad Level", |e| set_pad_level(e, &t, &slot, 38, -6.0)));
        let song = d.song();
        let tr = song.tracks.iter().find(|x| x.id == t).unwrap();
        let pads = kit_pads(&song, tr, tr.fx.iter().find(|s| s.key == "kit1").unwrap());
        assert_eq!(pads.iter().map(|p| (p.key, p.gain_db)).collect::<Vec<_>>(), vec![(36, 0.0), (38, -6.0)]);
        d.undo();
        let song = d.song();
        let tr = song.tracks.iter().find(|x| x.id == t).unwrap();
        assert_eq!(kit_pads(&song, tr, tr.fx.iter().find(|s| s.key == "kit1").unwrap())[1].gain_db, 0.0);
    }

    #[test]
    fn keeping_a_surfed_sound_writes_the_preset_line_and_the_before_surfing_in_one_step() {
        let (_dir, mut d, t) = kit_doc();
        let before = d.ed.song().tracks.iter().find(|x| x.id == t).unwrap().fx[0].clone();
        let r = crate::surf::factory_ref("Warm Pad", "t", "Pads");
        let was = crate::surf::Start::of(&before).was_value();
        assert!(d.ed.tx("Load Preset “Warm Pad”", |e| e.set_surfed(&t, "kit1", Some(&r), project::edit::Was::Set(&was))));
        let slot = d.song().tracks.iter().find(|x| x.id == t).unwrap().fx[0].clone();
        assert_eq!(slot.preset.as_ref().unwrap()["name"], "Warm Pad");
        assert!(slot.was.is_some());
        assert_eq!(crate::surf::was_item(&Default::default(), &t, &slot), Some(crate::surf::Item::Was { folder: String::new() }));
        d.undo();
        let slot = d.song().tracks.iter().find(|x| x.id == t).unwrap().fx[0].clone();
        assert!(slot.preset.is_none() && slot.was.is_none());
    }
}

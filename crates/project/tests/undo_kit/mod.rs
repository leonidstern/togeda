//! What the undo tests share (undo_everything.rs, undo_interleaved.rs): fixtures, the project as text, and one
//! random edit of every kind the editor makes as one Undo step.
#![allow(dead_code)]

pub use std::path::Path;
pub use loro::LoroDoc;
use serde_json::json;
use togeda_project::canon::canonical;
use togeda_project::edit::auto::AutoPut;
use togeda_project::edit::notes2::NoteEdit;
use togeda_project::edit::undo::canon;
pub use togeda_project::edit::{ClipFields, Editor, Env, Move, NewClip, NewFx, NewSlotClip, RackFields, TempoPut, TrackFields};
use togeda_project::tempo::PPQ;
pub use togeda_project::types::{Song, Span};

pub const BAR: f64 = 4.0 * PPQ;
pub const BLOB: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// mulberry32: a failure says its seed and reruns the same.
pub struct Rng(pub u32);
impl Rng {
    pub fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
    pub fn int(&mut self, lo: i64, hi: i64) -> i64 { lo + (self.f() * (hi - lo + 1) as f64).floor() as i64 }
    pub fn pick<T: Clone>(&mut self, xs: &[T]) -> Option<T> { if xs.is_empty() { None } else { Some(xs[(self.f() * xs.len() as f64) as usize].clone()) } }
    pub fn chance(&mut self, p: f64) -> bool { self.f() < p }
}

pub fn env_num(k: &str, d: u64) -> u64 { std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d) }

pub fn fixture(name: &str, peer: u64) -> Editor {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity").join(format!("{name}.togeda"));
    let ed = Editor::open(&p, "u1", Env::fixed_from(1_700_000_000_000.0, peer * 1_000_000)).unwrap();
    ed.doc.set_peer_id(peer).unwrap();
    ed
}
pub fn fresh(peer: u64) -> Editor {
    let doc = LoroDoc::new();
    doc.set_peer_id(peer).unwrap();
    let meta = doc.get_map("meta");
    meta.insert("bpm", 120).unwrap();
    meta.insert("rate", 48000).unwrap();
    doc.commit();
    Editor::new(doc, None, "u1", Env::fixed_from(1_700_000_000_000.0, peer * 1_000_000))
}

/// The project as two texts: the reader's song and the whole document.
#[derive(Clone, PartialEq)]
pub struct State { pub song: String, pub doc: String }
pub fn state(ed: &Editor) -> State {
    // A root container shows in the document once code asks for it, even empty: an empty root is no change.
    let mut doc = ed.doc.get_deep_value();
    if let loro::LoroValue::Map(m) = &mut doc {
        let kept: std::collections::HashMap<String, loro::LoroValue> = m.iter()
            // Delete Time / Insert Silence counters (`dt:<id>`, Loro counters) stay as a root at 0 after an Undo: the same as none.
            .filter(|(k, v)| !(k.starts_with("dt:") && matches!(v, loro::LoroValue::Double(x) if *x == 0.0)))
            .filter(|(_, v)| !matches!(v, loro::LoroValue::Map(x) if x.is_empty()) && !matches!(v, loro::LoroValue::List(x) if x.is_empty()) && !matches!(v, loro::LoroValue::String(x) if x.is_empty()))
            .map(|(k, v)| (k.clone(), v.clone())).collect();
        doc = loro::LoroValue::from(kept);
    }
    let mut song = canonical(&ed.song());
    if let Some(serde_json::Value::Object(m)) = song.get_mut("shifts") { m.retain(|_, v| v.as_f64() != Some(0.0)); }
    State { song: serde_json::to_string(&song).unwrap(), doc: canon(&doc) }
}

/// Where two texts first differ, with a little around it.
pub fn first_diff(a: &str, b: &str) -> String {
    let i = a.bytes().zip(b.bytes()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let lo = i.saturating_sub(120);
    let cut = |s: &str| s.get(lo..(i + 120).min(s.len())).unwrap_or("").to_string();
    format!("at byte {i}:\n  want …{}…\n  got  …{}…", cut(a), cut(b))
}
pub fn same(want: &State, got: &State) -> Result<(), String> {
    if want.song != got.song { return Err(format!("song {}", first_diff(&want.song, &got.song))); }
    if want.doc != got.doc { return Err(format!("document {}", first_diff(&want.doc, &got.doc))); }
    Ok(())
}

pub fn tracks(s: &Song, midi: Option<bool>) -> Vec<String> {
    s.tracks.iter().filter(|t| !t.group && !t.vca && midi.is_none_or(|m| t.midi == m)).map(|t| t.id.clone()).collect()
}
pub fn clips(s: &Song, midi: bool) -> Vec<String> {
    s.clips.iter().filter(|c| c.notes.is_some() == midi && s.tracks.iter().any(|t| t.id == c.span.t)).map(|c| c.id.clone()).collect()
}
pub fn plug(r: &mut Rng) -> NewFx {
    let k = format!("fx{}", r.int(0, 1_000_000));
    NewFx { key: k.clone(), plugin: format!("AU:{k}"), name: k.to_uppercase(), vendor: "Apple".into(), format: "AU".into(), inst: false }
}

/// One random edit as one Undo step. Returns its name.
pub fn edit(ed: &mut Editor, r: &mut Rng) -> &'static str {
    let s = ed.song();
    let all = tracks(&s, None);
    let audio = tracks(&s, Some(false));
    let midi_tracks = tracks(&s, Some(true));
    let audio_clips = clips(&s, false);
    let midi_clips = clips(&s, true);
    let tick = |r: &mut Rng| (r.int(0, 32 * 4) as f64) * PPQ;
    match r.int(0, 33) {
        0 => { ed.tx("Add Track", |e| e.add_track(&format!("T{}", r.int(0, 999)), Some(r.int(0, 11)), None)); "add track" }
        1 => { ed.tx("Add MIDI Track", |e| e.add_midi_track(&format!("M{}", r.int(0, 999)), None, None)); "add midi track" }
        2 => { ed.tx("Add Return", |e| e.add_return(&format!("R{}", r.int(0, 9)))); "add return" }
        3 => {
            let Some(t) = r.pick(&all) else { return "none" };
            let f = TrackFields { name: r.chance(0.3).then(|| format!("N{}", r.int(0, 99))), volume_db: r.chance(0.6).then(|| r.int(-60, 6) as f64 / 2.0),
                pan: r.chance(0.5).then(|| r.int(-10, 10) as f64 / 10.0), mute: r.chance(0.3).then(|| r.chance(0.5)), color: r.chance(0.3).then(|| r.int(0, 11)) };
            ed.tx("Track", |e| e.set_track(&t, f));
            "set track"
        }
        4 => {
            let (Some(t), Some(ret)) = (r.pick(&all), r.pick(&s.returns.iter().map(|x| x.id.clone()).collect::<Vec<_>>())) else { return "none" };
            let (db, pre) = (r.int(-40, 0) as f64, r.chance(0.3));
            ed.tx("Send", |e| e.set_send(&t, &ret, db, pre));
            "set send"
        }
        5 => {
            let (Some(a), Some(b)) = (r.pick(&audio), r.pick(&audio)) else { return "none" };
            let to = (a != b && r.chance(0.7)).then_some(b);
            ed.tx("Output", |e| e.set_audio_to(&a, to.as_deref()));
            "set output"
        }
        6 => { let Some(t) = r.pick(&all) else { return "none" }; ed.tx("Delete Track", |e| e.delete_track(&t)); "delete track" }
        7 => {
            let (Some(a), b) = (r.pick(&all), r.pick(&all)) else { return "none" };
            ed.tx("Move Track", |e| e.move_track(&a, b.as_deref().filter(|b| *b != a)));
            "move track"
        }
        8 => {
            let ids: Vec<String> = all.iter().filter(|_| r.chance(0.4)).cloned().collect();
            if ids.is_empty() { return "none" }
            ed.tx("Group Tracks", |e| e.group_tracks(&ids, "Group", r.chance(0.5)));
            "group tracks"
        }
        9 => {
            let Some(g) = r.pick(&s.tracks.iter().filter(|t| t.group).map(|t| t.id.clone()).collect::<Vec<_>>()) else { return "none" };
            ed.tx("Ungroup", |e| e.ungroup(&g));
            "ungroup"
        }
        10 => {
            let ids: Vec<String> = audio.iter().filter(|_| r.chance(0.4)).cloned().collect();
            if ids.is_empty() { return "none" }
            ed.tx("VCA", |e| e.add_vca(&ids, "VCA"));
            "add vca"
        }
        11 => {
            let ids: Vec<String> = all.iter().filter(|_| r.chance(0.5)).cloned().collect();
            let on = r.chance(0.5);
            match r.int(0, 2) {
                0 => ed.tx("Inactive", |e| e.set_inactive(&ids, on)),
                1 => ed.tx("Solo Safe", |e| e.set_solo_safe(&ids, on)),
                _ => ed.tx("Timebase", |e| e.set_timebase(&ids, if on { "time" } else { "bars" })),
            }
            "track flags"
        }
        12 | 13 => {
            let Some(t) = r.pick(&audio) else { return "none" };
            let at = tick(r);
            let frames = r.int(1, 8) as f64 * 24_000.0;
            ed.tx("Add Clip", |e| {
                e.add_file(BLOB, "fuzz.wav", 480_000.0, None, false);
                e.add_clip(NewClip::audio(&t, at, BLOB, frames, "Fuzz"), false)
            });
            "add clip"
        }
        14 => {
            let Some(t) = r.pick(&midi_tracks) else { return "none" };
            let at = tick(r);
            let notes: Vec<(i64, f64, f64, i64)> = (0..r.int(0, 12)).map(|_| (r.int(36, 84), r.int(0, 15) as f64 * PPQ / 4.0, r.int(1, 8) as f64 * PPQ / 4.0, r.int(1, 127))).collect();
            ed.tx("Add MIDI Clip", |e| e.add_midi_clip(&t, at, BAR * r.int(1, 4) as f64, Some("Phrase"), &notes, None, false));
            "add midi clip"
        }
        15 | 16 => {
            let pool = if r.chance(0.5) { &audio_clips } else { &midi_clips };
            let Some(id) = r.pick(pool) else { return "none" };
            let c = s.clips.iter().find(|c| c.id == id).unwrap();
            let same_kind = if c.notes.is_some() { &midi_tracks } else { &audio };
            let t = if r.chance(0.3) { r.pick(same_kind).unwrap_or(c.span.t.clone()) } else { c.span.t.clone() };
            let span = Span { t, s: (c.span.s + r.int(-8, 8) as f64 * PPQ).max(0.0), o: c.span.o, n: c.span.n };
            let copy = r.chance(0.3);
            ed.tx("Move Clip", |e| e.place_clips(vec![Move { id, span, lane: None }], copy));
            "move clip"
        }
        17 => {
            let Some(id) = r.pick(&[audio_clips.clone(), midi_clips.clone()].concat()) else { return "none" };
            let c = s.clips.iter().find(|c| c.id == id).unwrap();
            let at = c.span.s + r.int(1, 7) as f64 * PPQ / 2.0;
            ed.tx("Split", |e| e.split(&[id], at));
            "split"
        }
        18 => {
            let ids: Vec<String> = [audio_clips.clone(), midi_clips.clone()].concat().into_iter().filter(|_| r.chance(0.3)).collect();
            if ids.is_empty() { return "none" }
            ed.tx("Duplicate", |e| e.duplicate(&ids));
            "duplicate"
        }
        19 => {
            let ids: Vec<String> = [audio_clips.clone(), midi_clips.clone()].concat().into_iter().filter(|_| r.chance(0.3)).collect();
            if ids.is_empty() { return "none" }
            ed.tx("Delete", |e| e.soft_delete(&ids));
            "delete clips"
        }
        20 => {
            let Some(id) = r.pick(&audio_clips) else { return "none" };
            let f = ClipFields { gain_db: r.chance(0.7).then(|| r.int(-24, 6) as f64), name: r.chance(0.3).then(|| format!("C{}", r.int(0, 99))), ..Default::default() };
            ed.tx("Clip Gain", |e| e.set_clip(&id, f));
            "clip gain"
        }
        21 => {
            let Some(id) = r.pick(&audio_clips) else { return "none" };
            let fades = json!({"in": r.int(0, 4800), "out": r.int(0, 4800)});
            let xf = r.chance(0.3).then(|| r.int(0, 2400) as f64);
            ed.tx("Fades", |e| e.set_fades(&[(id, fades, xf, None)]));
            "fades"
        }
        22 => {
            let ids: Vec<String> = [audio_clips.clone(), midi_clips.clone()].concat().into_iter().filter(|_| r.chance(0.3)).collect();
            let (mute, lock, color) = (r.chance(0.5).then(|| r.chance(0.5)), r.chance(0.5).then(|| r.chance(0.5)), r.chance(0.3).then(|| r.chance(0.5).then(|| r.int(0, 11))));
            ed.tx("Clip Look", |e| e.set_clip_look(&ids, mute, color, lock));
            "clip look"
        }
        23 | 24 => {
            let Some(id) = r.pick(&midi_clips) else { return "none" };
            let c = s.clips.iter().find(|c| c.id == id).unwrap();
            let have: Vec<_> = c.notes.as_ref().map(|n| n.to_vec()).unwrap_or_default();
            let remove: Vec<String> = have.iter().filter(|_| r.chance(0.2)).map(|n| n.id.clone()).collect();
            let mut put: Vec<NoteEdit> = vec![];
            for n in have.iter().filter(|n| !remove.contains(&n.id)) {
                if !r.chance(0.3) { continue }
                let mut e = NoteEdit::of(n);
                e.p = (n.p + r.int(-5, 5)).clamp(0, 127) as f64;
                e.v = r.int(1, 127) as f64;
                put.push(e);
            }
            for _ in 0..r.int(0, 4) {
                put.push(NoteEdit { id: None, p: r.int(36, 84) as f64, t: r.int(0, 15) as f64 * PPQ / 4.0, d: r.int(1, 8) as f64 * PPQ / 4.0, v: r.int(1, 127) as f64, ..Default::default() });
            }
            ed.tx("Edit Notes", |e| { e.edit_notes_full(&id, &put, &remove, false, false); });
            "edit notes"
        }
        25 => {
            let Some(t) = r.pick(&all) else { return "none" };
            let target = if r.chance(0.6) { "vol" } else { "pan" };
            let lane = s.auto_lanes.iter().find(|l| l.node == t && l.target == target);
            let remove: Vec<String> = lane.map(|l| l.pts.iter().filter(|_| r.chance(0.3)).map(|p| p.id.clone()).collect()).unwrap_or_default();
            let put: Vec<AutoPut> = (0..r.int(0, 4)).map(|_| AutoPut { id: None, tick: tick(r), v: if target == "vol" { r.int(-40, 6) as f64 } else { r.int(-10, 10) as f64 / 10.0 }, sub: None }).collect();
            ed.tx("Automation", |e| { e.edit_auto(&t, target, &remove, &put); });
            "automation"
        }
        26 => {
            let Some(t) = r.pick(&all) else { return "none" };
            let p = plug(r);
            ed.tx("Add Plug-in", |e| { e.add_fx(&t, &p, false); });
            "add plug-in"
        }
        27 => {
            let slots: Vec<(String, String)> = s.tracks.iter().flat_map(|t| t.fx.iter().map(|f| (t.id.clone(), f.key.clone()))).collect();
            let Some((t, k)) = r.pick(&slots) else { return "none" };
            // Card parameters as the device panel writes them (Leo 2026-12-07, Omnisphere's Part Levels): each gesture is
            // one step whatever it touches.
            let param = |r: &mut Rng| ["gain", "Part 1 Level", "Part 2 Level", "cutoff"][r.int(0, 3) as usize];
            match r.int(0, 8) {
                0 => { let b = r.chance(0.5); ed.tx("Bypass", |e| e.set_fx_bypass(&t, &k, b)); }
                1 => { let v = r.f(); ed.tx("Knob", |e| e.set_fx_param(&t, &k, "gain", v, false)); }
                // A knob, row or switch let go (knob_end, set_param): committed inside its step.
                5 => { let (p, v) = (param(r), r.f()); ed.tx("Omnisphere: Part Level", |e| e.set_fx_param(&t, &k, p, v, true)); }
                // An XY's two values, or A/B's swap of several.
                6 => {
                    let moves: Vec<(&str, f64)> = (0..r.int(2, 4)).map(|_| (param(r), r.f())).collect();
                    ed.tx("Omnisphere: B", |e| { let n = moves.len(); for (i, (p, v)) in moves.iter().enumerate() { e.set_fx_param(&t, &k, p, *v, i + 1 == n); } });
                }
                // A read of the plug-in's own window: new settings and the kept values that follow them.
                7 => {
                    let hash = format!("{:064x}", r.int(0, 1_000_000));
                    let params: std::collections::BTreeMap<String, f64> = (0..r.int(0, 3)).map(|_| (param(r).to_string(), r.f())).collect();
                    let plugin = s.tracks.iter().chain(s.returns.iter()).chain(s.main.iter()).find(|x| x.id == t).and_then(|x| x.fx.iter().find(|f| f.key == k)).map(|f| f.plugin.clone()).unwrap_or_default();
                    ed.tx("Omnisphere", |e| { e.set_fx_window_state(&t, &k, &plugin, Some(&hash), &serde_json::Value::Null, &params); });
                }
                // A drag's moves written as they go, then let go: still one step.
                8 => { let p = param(r); let vs: Vec<f64> = (0..r.int(2, 6)).map(|_| r.f()).collect(); ed.tx("Knob Drag", |e| { let n = vs.len(); for (i, v) in vs.iter().enumerate() { e.set_fx_param(&t, &k, p, *v, i + 1 == n); } }); }
                2 => { let i = r.int(0, 3) as usize; ed.tx("Move Plug-in", |e| e.place_fx(&t, &k, i, false)); }
                3 => { ed.tx("Remove Plug-in", |e| e.remove_units(&t, &[k])); }
                _ => {
                    let keys: Vec<String> = s.tracks.iter().find(|x| x.id == t).unwrap().fx.iter().filter(|_| r.chance(0.5)).map(|f| f.key.clone()).collect();
                    ed.tx("Group Plug-ins", |e| e.group_fx(&t, &keys));
                }
            }
            "plug-in"
        }
        28 => {
            let racks: Vec<(String, String)> = s.tracks.iter().flat_map(|t| t.racks.iter().map(|k| (t.id.clone(), k.id.clone()))).collect();
            let Some((t, k)) = r.pick(&racks) else { return "none" };
            if r.chance(0.3) { ed.tx("Ungroup Rack", |e| e.ungroup_fx(&t, &k)); return "ungroup rack" }
            let f = RackFields { name: r.chance(0.5).then(|| format!("Rack {}", r.int(0, 9))), bypass: r.chance(0.5).then(|| r.chance(0.5)), ..Default::default() };
            ed.tx("Rack", |e| e.set_rack(&t, &k, f));
            "rack"
        }
        29 => {
            let markers: Vec<String> = s.markers.iter().map(|m| m.id.clone()).collect();
            match (r.int(0, 2), r.pick(&markers)) {
                (0, _) | (_, None) => { let at = (r.int(0, 32) as f64) * BAR; ed.tx("Add Section", |e| e.add_marker(at, "Verse")); }
                (1, Some(m)) => { let at = (r.int(0, 32) as f64) * BAR; ed.tx("Move Section", |e| e.set_marker(&m, Some(at), Some("Chorus"), None)); }
                (_, Some(m)) => { ed.tx("Delete Section", |e| e.delete_marker(&m)); }
            }
            "section"
        }
        30 => {
            let points: Vec<String> = s.tempo_points.iter().map(|p| p.id.clone()).collect();
            let remove: Vec<String> = points.iter().filter(|_| r.chance(0.3)).cloned().collect();
            let put = if r.chance(0.7) { vec![TempoPut { id: None, tick: Some((r.int(1, 32) as f64) * BAR), bpm: Some(r.int(60, 180) as f64), ramp: Some(r.chance(0.3)) }] } else { vec![] };
            ed.tx("Tempo", |e| { let _ = e.edit_tempo(&put, &remove); });
            "tempo"
        }
        31 => {
            let put = vec![(None, (r.int(1, 16) as f64), r.pick(&[3.0, 4.0, 5.0, 7.0]).unwrap(), r.pick(&[4u32, 8]).unwrap())];
            let remove: Vec<String> = s.sig_changes.iter().filter(|_| r.chance(0.3)).map(|x| x.id.clone()).collect();
            ed.tx("Meter", |e| e.edit_sigs(&put, &remove));
            "meter"
        }
        32 => {
            let at = (r.int(0, 16) as f64) * BAR;
            let len = (r.int(1, 4) as f64) * BAR;
            if r.chance(0.5) { ed.tx("Insert Silence", |e| e.insert_time(at, len)); "insert time" } else { ed.tx("Delete Time", |e| e.delete_time(at, at + len)); "delete time" }
        }
        _ => {
            let scenes: Vec<String> = s.session.scenes.iter().map(|x| x.id.clone()).collect();
            match (r.int(0, 2), r.pick(&scenes), r.pick(&audio)) {
                (0, _, _) | (_, None, _) => { ed.tx("Add Scene", |e| e.add_scene("Scene", None, false)); }
                (1, Some(sc), Some(t)) => {
                    ed.tx("Slot Clip", |e| { e.add_file(BLOB, "fuzz.wav", 480_000.0, None, false); e.add_slot_clip(NewSlotClip::audio(&t, &sc, BLOB, 96_000.0, "Loop"), false) });
                }
                (_, Some(sc), _) => { ed.tx("Delete Scene", |e| e.delete_scenes(&[sc])); }
            }
            "scene"
        }
    }
}

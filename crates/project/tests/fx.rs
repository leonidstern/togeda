//! The plug-in chain's writes (edit/fx.rs, model.ts "Plug-in slots"): add, bypass, fold, reorder, racks, swap, delete,
//! macros, and that each is one undo step that two replicas merge. mix.togeda: Kick has EQ and Comp in a rack, then a
//! Limiter; Vox has three loose plug-ins.
use std::path::Path;
use togeda_project::edit::{Editor, Env, NewFx, RackFields};
use togeda_project::types::Track;

const KICK: &str = "9@16607850090080060497";
const VOX: &str = "51@16607850090080060497";

fn open(peer: u64) -> Editor {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda");
    let ed = Editor::open(&p, "u1", Env::fixed_from(1_700_000_000_000.0, peer * 1000)).unwrap();
    ed.doc.set_peer_id(peer).unwrap();
    ed
}
fn track(ed: &Editor, id: &str) -> Track { ed.song().tracks.iter().find(|t| t.id == id).unwrap().clone() }
fn keys(ed: &Editor, id: &str) -> Vec<String> { track(ed, id).fx.iter().map(|s| s.key.clone()).collect() }
fn plug(key: &str, inst: bool) -> NewFx { NewFx { key: key.into(), plugin: format!("AU:{key}"), name: key.to_uppercase(), vendor: "Apple".into(), format: "AU".into(), inst } }

#[test]
fn add_goes_last_and_an_instrument_first() {
    let mut ed = open(1);
    ed.tx("Add Plug-in", |e| e.add_fx(VOX, &plug("rev", false), true));
    assert_eq!(keys(&ed, VOX), ["51eq", "51comp", "51lim", "rev"]);
    let s = track(&ed, VOX).fx.into_iter().find(|s| s.key == "rev").unwrap();
    assert_eq!((s.plugin.as_str(), s.name.as_str(), s.vendor.as_str(), s.format.as_str(), s.bypass, s.by.as_str()), ("AU:rev", "REV", "Apple", "AU", false, "u1"));
    ed.add_fx(VOX, &plug("synth", true), true);
    assert_eq!(keys(&ed, VOX)[0], "synth");
    assert!(track(&ed, VOX).fx[0].inst);
    ed.undo();
    ed.undo();
    assert_eq!(keys(&ed, VOX), ["51eq", "51comp", "51lim"]);
}

#[test]
fn midi_devices_play_first_and_stay_ahead_of_the_instrument() {
    // DEV-12: a MIDI device goes before the instrument, after the MIDI devices already there; a new instrument or a
    // drag never puts one behind it.
    let mut ed = open(1);
    ed.add_fx(VOX, &plug("synth", true), true);
    ed.add_fx(VOX, &plug("arp", false), false);
    assert!(ed.set_fx_note_fx(VOX, "arp", true));
    assert_eq!(keys(&ed, VOX), ["arp", "synth", "51eq", "51comp", "51lim"]);
    assert!(togeda_project::edit::is_note_fx(&track(&ed, VOX).fx[0]));
    ed.add_fx(VOX, &plug("chord", false), false);
    ed.set_fx_note_fx(VOX, "chord", true);
    assert_eq!(keys(&ed, VOX), ["arp", "chord", "synth", "51eq", "51comp", "51lim"]);
    ed.place_fx(VOX, "arp", 4, true);
    assert_eq!(&keys(&ed, VOX)[..3], ["chord", "arp", "synth"]);
    ed.remove_units(VOX, &["synth".to_string()]);
    ed.add_fx(VOX, &plug("piano", true), true);
    assert_eq!(&keys(&ed, VOX)[..3], ["chord", "arp", "piano"]);
    // A unit moved, Option-dragged or pasted past the instrument settles back ahead of it too.
    ed.place_unit(VOX, "arp", 4);
    assert_eq!(&keys(&ed, VOX)[..3], ["chord", "arp", "piano"]);
    let copy = ed.unit_copy(VOX, "chord").unwrap();
    let pasted = ed.paste_unit(VOX, &copy, 5).unwrap();
    assert_eq!(&keys(&ed, VOX)[..4], ["chord", "arp", pasted.as_str(), "piano"]);
}

#[test]
fn a_device_moves_knobs_it_is_mapped_to_and_their_kept_values_stay() {
    // DEV-13: `mod:<output>:<slot>:<param>` on the device's slot; a read of the moved plug-in never keeps a moved value.
    use togeda_project::edit::{mod_maps, FxParam, ModMap};
    let mut ed = open(1);
    ed.set_fx_param(VOX, "51eq", "freq", 0.25, true);
    assert!(ed.set_fx_mod(VOX, "51comp", "wobble", "51eq", "freq", Some(0.5), true));
    assert!(!ed.set_fx_mod(VOX, "51comp", "wobble", "51comp", "ratio", Some(0.5), true), "not its own knobs");
    assert!(!ed.set_fx_mod(VOX, "51comp", "wobble", "nope", "freq", Some(0.5), true));
    ed.set_fx_mod(VOX, "51comp", "wobble", "51eq", "freq", Some(3.0), true);
    let comp = track(&ed, VOX).fx.into_iter().find(|s| s.key == "51comp").unwrap();
    assert_eq!(mod_maps(&comp), vec![ModMap { output: "wobble".into(), slot: "51eq".into(), param: "freq".into(), depth: 1.0 }]);
    let eq = track(&ed, VOX).fx.into_iter().find(|s| s.key == "51eq").unwrap();
    let moved = [FxParam { id: "freq".into(), v: 0.9, ..Default::default() }];
    ed.set_fx_state(VOX, "51eq", &eq.plugin, "", &moved);
    assert_eq!(track(&ed, VOX).fx.iter().find(|s| s.key == "51eq").unwrap().params.get("freq"), Some(&0.25));
    assert!(ed.set_fx_mod(VOX, "51comp", "wobble", "51eq", "freq", None, true));
    assert!(mod_maps(&track(&ed, VOX).fx.into_iter().find(|s| s.key == "51comp").unwrap()).is_empty());
}

#[test]
fn bypass_fold_and_param() {
    let mut ed = open(1);
    ed.set_fx_bypass(VOX, "51comp", true);
    ed.set_fx_folded(VOX, "51eq", true);
    ed.set_fx_param(VOX, "51lim", "gain", 0.75, true);
    let t = track(&ed, VOX);
    assert!(t.fx[1].bypass && t.fx[0].folded && !t.fx[2].bypass);
    assert_eq!(t.fx[2].params.get("gain"), Some(&0.75));
    ed.set_fx_folded(VOX, "51eq", false);
    assert!(!track(&ed, VOX).fx[0].folded);
}

#[test]
fn a_rack_s_own_plus_puts_a_slot_in_at_its_end() {
    let mut ed = open(1);
    // The Limiter after the rack (EQ, Comp), put in by the rack's last "+": it joins, in its place.
    ed.place_fx(KICK, "9@lim", 2, false);
    ed.set_fx_rack(KICK, "9@lim", Some("68ITZswU-DBlgqaw"), true);
    assert_eq!(keys(&ed, KICK), ["9@eq", "9@comp", "9@lim"]);
    assert!(track(&ed, KICK).fx.iter().all(|s| s.rack.as_deref() == Some("68ITZswU-DBlgqaw")));
    ed.set_fx_rack(KICK, "9@lim", None, true);
    assert!(track(&ed, KICK).fx[2].rack.is_none());
}

#[test]
fn place_moves_a_slot_into_and_out_of_a_rack() {
    let mut ed = open(1);
    // The Limiter between EQ and Comp joins their rack.
    ed.place_unit(KICK, "9@lim", 1);
    let t = track(&ed, KICK);
    assert_eq!(keys(&ed, KICK), ["9@eq", "9@lim", "9@comp"]);
    assert!(t.fx.iter().all(|s| s.rack.as_deref() == Some("68ITZswU-DBlgqaw")));
    // Out in front, it leaves the rack.
    ed.place_unit(KICK, "9@lim", 0);
    assert_eq!(keys(&ed, KICK), ["9@lim", "9@eq", "9@comp"]);
    assert!(track(&ed, KICK).fx[0].rack.is_none());
    // A rack moves whole.
    ed.place_unit(KICK, "rack:68ITZswU-DBlgqaw", 1);
    assert_eq!(keys(&ed, KICK), ["9@lim", "9@eq", "9@comp"]);
    ed.move_unit(KICK, "rack:68ITZswU-DBlgqaw", -1);
    assert_eq!(keys(&ed, KICK), ["9@eq", "9@comp", "9@lim"]);
    ed.place_fx(VOX, "51lim", 0, true);
    assert_eq!(keys(&ed, VOX), ["51lim", "51eq", "51comp"]);
}

#[test]
fn group_ungroup_and_rack_fields() {
    let mut ed = open(1);
    let id = ed.group_fx(VOX, &["51lim".into(), "51eq".into()]).unwrap();
    let t = track(&ed, VOX);
    assert_eq!(keys(&ed, VOX), ["51eq", "51lim", "51comp"]);
    assert_eq!(t.racks.len(), 1);
    assert_eq!((t.racks[0].id.as_str(), t.racks[0].name.as_str()), (id.as_str(), "Rack"));
    ed.set_rack(VOX, &id, RackFields { name: Some(" Vocal Chain ".into()), bypass: Some(true), folded: Some(true), show_macros: Some(true), macro_count: Some(12), ..Default::default() });
    let r = track(&ed, VOX).racks[0].clone();
    assert_eq!((r.name.as_str(), r.bypass, r.folded, r.show_macros, r.macro_count), ("Vocal Chain", true, true, true, 8));
    ed.ungroup_fx(VOX, &id);
    let t = track(&ed, VOX);
    assert!(t.racks.is_empty() && t.fx.iter().all(|s| s.rack.is_none()));
    assert_eq!(keys(&ed, VOX), ["51eq", "51lim", "51comp"]);
}

#[test]
fn swap_keeps_place_rack_and_switch() {
    let mut ed = open(1);
    ed.set_fx_bypass(KICK, "9@comp", true);
    ed.swap_fx(KICK, "9@comp", &plug("glue", false));
    let t = track(&ed, KICK);
    assert_eq!(keys(&ed, KICK), ["9@eq", "glue", "9@lim"]);
    assert!(t.fx[1].bypass && t.fx[1].rack.as_deref() == Some("68ITZswU-DBlgqaw") && t.fx[1].params.is_empty());
}

#[test]
fn delete_units_and_a_rack_with_its_plugins() {
    let mut ed = open(1);
    ed.tx("Delete", |e| e.remove_units(KICK, &["rack:68ITZswU-DBlgqaw".into()]));
    let t = track(&ed, KICK);
    assert_eq!(keys(&ed, KICK), ["9@lim"]);
    assert!(t.racks.is_empty());
    ed.undo();
    assert_eq!(keys(&ed, KICK), ["9@eq", "9@comp", "9@lim"]);
    ed.remove_units(VOX, &["51comp".into()]);
    assert_eq!(keys(&ed, VOX), ["51eq", "51lim"]);
}

#[test]
fn macros_map_once_and_take_the_value() {
    let mut ed = open(1);
    let r = "68ITZswU-DBlgqaw";
    // Macro 3 (index 2) already turns EQ's freq: mapping it again takes it off.
    ed.map_macro(KICK, r, 2, "9@eq", "freq", 0.3, true);
    assert!(track(&ed, KICK).racks[0].macros[2].maps.is_empty());
    ed.map_macro(KICK, r, 4, "9@comp", "attack", 0.3, true);
    let m = &track(&ed, KICK).racks[0].macros[4];
    assert_eq!((m.v, m.maps.len()), (0.3, 1));
    // To another macro: it moves there, and that macro's first mapping takes the value.
    ed.map_macro(KICK, r, 5, "9@comp", "attack", 0.9, true);
    let rk = track(&ed, KICK).racks[0].clone();
    assert!(rk.macros[4].maps.is_empty() && rk.macros[5].maps.len() == 1 && rk.macros[5].v == 0.9);
    ed.set_macro(KICK, r, 5, 0.5, true);
    ed.set_macro_name(KICK, r, 5, Some("Tone"));
    let rk = track(&ed, KICK).racks[0].clone();
    assert_eq!((rk.macros[5].v, rk.macros[5].name.as_deref()), (0.5, Some("Tone")));
    ed.unmap_macro(KICK, r, 5, "9@comp", "attack");
    assert!(track(&ed, KICK).racks[0].macros[5].maps.is_empty());
}

#[test]
fn two_people_reorder_and_bypass_merge() {
    let mut a = open(1);
    let mut b = open(2);
    a.place_unit(VOX, "51lim", 0);
    b.set_fx_bypass(VOX, "51lim", true);
    a.import(&b.export_snapshot()).unwrap();
    b.import(&a.export_snapshot()).unwrap();
    for e in [&a, &b] {
        assert_eq!(keys(e, VOX), ["51lim", "51eq", "51comp"]);
        assert!(track(e, VOX).fx[0].bypass);
    }
}

#[test]
fn a_knob_drag_is_one_undo_step() {
    let mut ed = open(1);
    // The live part of a drag changes nothing in the project; the end writes the value once.
    ed.set_fx_param(VOX, "51lim", "gain", 0.75, true);
    ed.set_fx_param(VOX, "51lim", "gain", 0.75, true); // the same value again writes nothing
    assert_eq!(track(&ed, VOX).fx[2].params.get("gain"), Some(&0.75));
    ed.undo();
    assert_eq!(track(&ed, VOX).fx[2].params.get("gain"), None, "one undo takes the whole drag back");
}

// ---------- presets and macro values (edit/presets.rs) ----------
use togeda_project::edit::presets::{preset_of, same_preset};

const SH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn a_rack_preset_loads_as_a_new_rack_with_its_macros_in_one_step() {
    let mut ed = open(1);
    let r = "68ITZswU-DBlgqaw";
    ed.map_macro(KICK, r, 5, "9@comp", "attack", 0.4, true);
    ed.set_macro_name(KICK, r, 5, Some("Tone"));
    let body = preset_of(&track(&ed, KICK), &format!("rack:{r}")).unwrap();
    assert_eq!(body.slots.len(), 2);
    assert_eq!(body.rack.as_ref().unwrap().macros[5].maps[0].slot, 1, "mappings name plug-ins by their place");
    // The JSON is the web's body (peer.rs reads it back from a project's `preset`).
    let j = serde_json::to_value(&body).unwrap();
    assert!(j["rack"]["showMacros"].is_boolean() && j["slots"][0]["look"].is_object());
    let before = keys(&ed, VOX);
    let pref = serde_json::json!({"id": "p1", "name": "Punch", "by": "u1", "base": body});
    let unit = ed.tx("Load Preset Punch", |e| e.place_preset(VOX, &body, 1, None, Some(&pref))).unwrap();
    let t = track(&ed, VOX);
    assert_eq!(t.fx.len(), before.len() + 2);
    assert!(unit.starts_with("rack:"));
    let rack = t.racks.iter().find(|x| format!("rack:{}", x.id) == unit).unwrap();
    assert_eq!(rack.macros[5].name.as_deref(), Some("Tone"));
    let m = &rack.macros[5].maps;
    assert_eq!(m.len(), 1);
    let new_comp = t.fx.iter().find(|s| s.key == m[0].slot).unwrap();
    assert_eq!((new_comp.rack.as_deref(), new_comp.plugin.as_str()), (Some(rack.id.as_str()), body.slots[1].plugin.as_str()));
    assert_eq!(rack.preset.as_ref().unwrap()["name"], "Punch");
    // it landed between the first and second plug-in
    assert_eq!(t.fx[0].key, "51eq");
    assert!(t.fx[1].rack.is_some() && t.fx[2].rack.is_some() && t.fx[3].key == "51comp");
    ed.undo();
    assert_eq!(keys(&ed, VOX), before);
    assert!(track(&ed, VOX).racks.is_empty());
}

#[test]
fn a_plugin_preset_replaces_a_slot_and_the_same_plugin_keeps_its_key() {
    let mut ed = open(1);
    let mut body = preset_of(&track(&ed, VOX), "51comp").unwrap();
    body.slots[0].sh = Some(SH.into());
    body.slots[0].params.insert("attack".into(), 0.25);
    // A different plug-in's preset swaps the slot (new key) and keeps its place.
    let mut other = body.clone();
    other.slots[0].plugin = "AU:other".into();
    let k = ed.tx("Load", |e| e.place_preset(VOX, &other, 1, Some("51comp"), None)).unwrap();
    assert_eq!(keys(&ed, VOX).len(), 3);
    assert_eq!(keys(&ed, VOX)[1], k);
    // The comp's own plug-in replaces it with a new key (nothing to take over in place)...
    let again = ed.tx("Load", |e| e.place_preset(VOX, &body, 1, Some(&k), None)).unwrap();
    assert_ne!(again, k);
    // ...and the same plug-in with settings goes in place.
    let k2 = ed.tx("Load", |e| e.place_preset(VOX, &body, 1, Some(&again), None)).unwrap();
    assert_eq!(k2, again, "same plug-in: same key");
    let s = track(&ed, VOX).fx.into_iter().find(|s| s.key == k2).unwrap();
    assert_eq!((s.state_hash.as_deref(), s.params.get("attack")), (Some(SH), Some(&0.25)));
}

#[test]
fn loading_a_rack_preset_keeps_the_plugins_automation_lanes_in_one_step() {
    use togeda_project::edit::auto::AutoPut;
    let mut ed = open(1);
    let r = "68ITZswU-DBlgqaw";
    let body = preset_of(&track(&ed, KICK), &format!("rack:{r}")).unwrap();
    let pt = |tick: f64, v: f64| AutoPut { id: None, tick, v, sub: None };
    assert!(ed.edit_auto(KICK, "fx:9@comp:attack", &[], &[pt(0.0, 0.2), pt(480.0, 0.8)]));
    assert!(ed.set_auto_read(KICK, "fx:9@comp:attack", false));
    assert!(ed.edit_auto(KICK, "fx:9@lim:gain", &[], &[pt(0.0, 0.5)]));
    let unit = ed.tx("Load", |e| e.place_preset(KICK, &body, 0, Some(&format!("rack:{r}")), None)).unwrap();
    let t = track(&ed, KICK);
    let rack = unit.strip_prefix("rack:").unwrap();
    let new_comp = t.fx.iter().find(|s| s.rack.as_deref() == Some(rack) && s.plugin == body.slots[1].plugin).unwrap().key.clone();
    let s = ed.song();
    let lane = s.auto_lanes.iter().find(|l| l.node == KICK && l.target == format!("fx:{new_comp}:attack")).expect("lane followed");
    assert_eq!((lane.pts.iter().map(|p| p.v).collect::<Vec<_>>(), lane.read), (vec![0.2, 0.8], false));
    assert!(!s.auto_lanes.iter().any(|l| l.target.starts_with("fx:9@comp:")), "no lane left on the removed slot");
    assert!(s.auto_lanes.iter().any(|l| l.target == "fx:9@lim:gain"), "an untouched plug-in keeps its lane");
    ed.undo();
    let s = ed.song();
    assert!(s.auto_lanes.iter().any(|l| l.target == "fx:9@comp:attack" && l.pts.len() == 2), "one undo puts it back");
}

#[test]
fn changed_ignores_values_the_project_never_touched() {
    let ed = open(1);
    let t = track(&ed, KICK);
    let now = preset_of(&t, "rack:68ITZswU-DBlgqaw").unwrap();
    let mut saved = now.clone();
    assert!(same_preset(&now, &saved));
    saved.slots[0].params.insert("never".into(), 0.5);
    assert!(same_preset(&now, &saved));
    saved.rack.as_mut().unwrap().macros[0].v = 0.9;
    assert!(!same_preset(&now, &saved));
}

#[test]
fn turning_a_macro_moves_what_it_maps_in_one_undo_step() {
    let mut ed = open(1);
    let r = "68ITZswU-DBlgqaw";
    ed.map_macro(KICK, r, 5, "9@comp", "attack", 0.4, true);
    ed.map_macro(KICK, r, 5, "9@eq", "gain", 0.1, true);
    ed.tx("Turn Macro 6", |e| e.set_macro_value(KICK, r, 5, 0.75));
    let t = track(&ed, KICK);
    assert_eq!(t.racks[0].macros[5].v, 0.75);
    let p = |k: &str, id: &str| t.fx.iter().find(|s| s.key == k).unwrap().params.get(id).copied();
    assert_eq!((p("9@comp", "attack"), p("9@eq", "gain")), (Some(0.75), Some(0.75)));
    ed.undo();
    let t = track(&ed, KICK);
    assert_eq!(t.racks[0].macros[5].v, 0.4);
}

#[test]
fn a_window_read_writes_the_hash_and_moved_values_once() {
    use std::collections::BTreeMap;
    let mut ed = open(1);
    ed.set_fx_param(VOX, "51lim", "gain", 0.25, true);
    let plugin = track(&ed, VOX).fx.iter().find(|s| s.key == "51lim").unwrap().plugin.clone();
    let hash = "a".repeat(64);
    let info = serde_json::json!([{"id": "gain", "name": "Gain", "unit": "dB", "text": "3 dB"}]);
    let moved = BTreeMap::from([("gain".to_string(), 0.75), ("never_kept".to_string(), 0.5)]);
    assert!(ed.tx("Omni: settings", |e| e.set_fx_window_state(VOX, "51lim", &plugin, Some(&hash), &info, &moved)));
    let s = track(&ed, VOX).fx.into_iter().find(|s| s.key == "51lim").unwrap();
    assert_eq!((s.state_hash.as_deref(), s.params.get("gain"), s.params.contains_key("never_kept"), s.info.as_ref()), (Some(hash.as_str()), Some(&0.75), false, Some(&info)));
    // The same read again changes nothing; another plug-in's slot is left alone.
    assert!(!ed.tx("again", |e| e.set_fx_window_state(VOX, "51lim", &plugin, Some(&hash), &info, &BTreeMap::new())));
    assert!(!ed.set_fx_window_state(VOX, "51lim", "AU:other", Some(&"b".repeat(64)), &info, &moved));
}

#[test]
fn a_slot_copies_and_moves_to_another_track() {
    let mut ed = open(1);
    // Option-drag: VOX's comp lands first on KICK; VOX keeps it.
    let k = ed.tx("Copy", |e| e.copy_unit_to(VOX, "51comp", KICK, 0, false)).unwrap();
    assert_eq!(keys(&ed, VOX), ["51eq", "51comp", "51lim"]);
    assert_eq!(keys(&ed, KICK)[0], k);
    let c = track(&ed, KICK).fx.into_iter().find(|s| s.key == k).unwrap();
    assert!(c.rack.is_none() && c.by == "u1");
    // A plain drag moves it: gone from VOX, one undo puts both back.
    let m = ed.tx("Move", |e| e.copy_unit_to(VOX, "51eq", KICK, 1, true)).unwrap();
    assert_eq!(keys(&ed, VOX), ["51comp", "51lim"]);
    assert_eq!(keys(&ed, KICK)[1], m);
    ed.undo();
    assert_eq!(keys(&ed, VOX), ["51eq", "51comp", "51lim"]);
    assert_eq!(keys(&ed, KICK).len(), 4);
    // Option-drag within one chain: a copy beside it.
    let c = ed.tx("Copy", |e| e.copy_unit_to(VOX, "51eq", VOX, 1, false)).unwrap();
    assert_eq!(keys(&ed, VOX), ["51eq", c.as_str(), "51comp", "51lim"]);
}

#[test]
fn a_rack_copies_with_its_plug_ins_and_a_new_id() {
    let mut ed = open(1);
    let n = ed.tx("Copy Rack", |e| e.copy_unit_to(KICK, "rack:68ITZswU-DBlgqaw", VOX, 3, false)).unwrap();
    assert!(n.starts_with("rack:") && n != "rack:68ITZswU-DBlgqaw");
    let t = track(&ed, VOX);
    assert_eq!(t.fx.len(), 5);
    assert_eq!(t.fx.iter().filter(|s| s.rack.as_deref() == Some(&n[5..])).count(), 2);
    assert_eq!(t.racks.iter().filter(|r| r.id == n[5..]).count(), 1);
    assert_eq!(track(&ed, KICK).fx.len(), 3, "the original stays");
    // Moving it takes the rack off KICK.
    ed.tx("Move Rack", |e| e.copy_unit_to(KICK, "rack:68ITZswU-DBlgqaw", VOX, 0, true));
    assert_eq!(keys(&ed, KICK), ["9@lim"]);
    assert_eq!(track(&ed, VOX).fx.len(), 7);
}

// ---------- merges (web/scripts/fx-merge-test.mjs (deleted with the web editor)) ----------

fn sync(a: &mut Editor, b: &mut Editor) {
    a.import(&b.export_snapshot()).unwrap();
    b.import(&a.export_snapshot()).unwrap();
}
fn slot(ed: &Editor, key: &str) -> Option<togeda_project::types::FxSlot> { track(ed, VOX).fx.into_iter().find(|s| s.key == key) }

#[test]
fn two_people_turning_different_knobs_keep_both() {
    let (mut a, mut b) = (open(1), open(2));
    a.set_fx_param(VOX, "51lim", "gain", 0.25, true);
    b.set_fx_param(VOX, "51lim", "freq", 0.75, true);
    sync(&mut a, &mut b);
    for e in [&a, &b] {
        let s = slot(e, "51lim").unwrap();
        assert_eq!((s.params.get("gain"), s.params.get("freq")), (Some(&0.25), Some(&0.75)));
    }
}

#[test]
fn two_settings_blobs_leave_one_hash_on_both_sides() {
    let (mut a, mut b) = (open(1), open(2));
    let (h1, h2) = ("a".repeat(64), "b".repeat(64));
    let plugin = slot(&a, "51lim").unwrap().plugin;
    // An inline state first: the first hash replaces it (no blob left beside a hash).
    assert!(a.set_fx_window_state(VOX, "51lim", &plugin, Some(&h1), &serde_json::Value::Null, &Default::default()));
    assert!(b.set_fx_window_state(VOX, "51lim", &plugin, Some(&h2), &serde_json::Value::Null, &Default::default()));
    sync(&mut a, &mut b);
    let (sa, sb) = (slot(&a, "51lim").unwrap(), slot(&b, "51lim").unwrap());
    assert_eq!(sa.state_hash, sb.state_hash, "both sides agree");
    assert!(sa.state_hash == Some(h1.clone()) || sa.state_hash == Some(h2.clone()), "one of the two wins: {:?}", sa.state_hash);
    assert!(sa.state.is_none() && sb.state.is_none());
}

#[test]
fn an_old_projects_look_in_project_is_ignored_and_dropped_on_the_next_look_write() {
    // Use Look in Project was removed (Leo 2026-12-03): a slot that still has `lookFile` opens fine, the key is read
    // as nothing (not even `extra`, so copies don't carry it) and the slot's next Configure write takes it out.
    let mut ed = open(1);
    let d = ed.doc.get_tree("structure").get_meta(loro::TreeID::try_from(VOX).unwrap()).unwrap();
    let m = match d.get("fx:51lim") { Some(loro::ValueOrContainer::Container(loro::Container::Map(m))) => m, _ => panic!("slot map") };
    m.insert("lookFile", "name = \"Old\"\nsize = [2, 3]\n").unwrap();
    ed.doc.commit();
    let s = slot(&ed, "51lim").unwrap();
    assert!(!s.extra.contains_key("lookFile"));
    ed.set_fx_look(VOX, "51lim", None, Some(Some(&["p1".to_string()])));
    assert!(m.get("lookFile").is_none(), "dropped on the next look write");
    assert_eq!(slot(&ed, "51lim").unwrap().look.knobs, Some(vec!["p1".to_string()]));
}

#[test]
fn a_hash_that_is_not_one_is_ignored_and_a_hash_replaces_an_inline_state() {
    let mut ed = open(1);
    let plugin = slot(&ed, "51lim").unwrap().plugin;
    ed.set_fx_window_state(VOX, "51lim", &plugin, Some(&"c".repeat(64)), &serde_json::Value::Null, &Default::default());
    // Garbage written under `sh` (a collaborator's malformed update) reads as no hash.
    let d = ed.doc.get_tree("structure").get_meta(loro::TreeID::try_from(VOX).unwrap()).unwrap();
    let m = match d.get("fx:51lim") { Some(loro::ValueOrContainer::Container(loro::Container::Map(m))) => m, _ => panic!("slot map") };
    m.insert("sh", "not-a-hash").unwrap();
    ed.doc.commit();
    assert_eq!(slot(&ed, "51lim").unwrap().state_hash, None);
    // An inline save (a kit's state) is kept next to no hash: set_kit clears `sh`.
    assert!(ed.set_kit(VOX, "51lim", "{\"zones\":[]}", true));
    let s = slot(&ed, "51lim").unwrap();
    assert_eq!((s.state.as_deref(), s.state_hash), (Some("{\"zones\":[]}"), None));
}

#[test]
fn a_slot_one_person_removed_stays_removed_when_the_other_edits_it() {
    let (mut a, mut b) = (open(1), open(2));
    a.remove_units(VOX, &["51comp".to_string()]);
    b.set_fx_bypass(VOX, "51comp", true);
    b.set_fx_param(VOX, "51comp", "ratio", 0.5, true);
    sync(&mut a, &mut b);
    for e in [&a, &b] {
        assert!(slot(e, "51comp").is_none(), "gone on both");
        assert_eq!(keys(e, VOX), ["51eq", "51lim"]);
    }
}

#[test]
fn an_older_one_value_chain_moves_to_slot_maps_on_the_first_edit() {
    let mut ed = open(1);
    let tree = ed.doc.get_tree("structure");
    let id = tree.create(None).unwrap();
    let d = tree.get_meta(id).unwrap();
    for (k, v) in [("kind", "audio"), ("name", "Old")] { d.insert(k, v).unwrap(); }
    let legacy = serde_json::json!([
        { "key": "o1", "plugin": "AU:a", "name": "A", "vendor": "V", "format": "AU", "bypass": true, "state": "AAAA", "by": "u0" },
        { "key": "o2", "plugin": "AU:b", "name": "B", "vendor": "V", "format": "AU", "bypass": false, "state": null, "by": "u0" },
    ]);
    d.insert("fx", togeda_project::edit::lv(&legacy)).unwrap();
    ed.doc.commit();
    let t = id.to_string();
    // Read as it is: names and bypass.
    let s = track(&ed, &t);
    assert_eq!(s.fx.iter().map(|x| (x.key.as_str(), x.bypass)).collect::<Vec<_>>(), [("o1", true), ("o2", false)]);
    // The first edit moves them to slot maps, keeping bypass and state, and adds the new one after them.
    assert!(ed.add_fx(&t, &plug("n", false), true));
    let s = track(&ed, &t);
    assert_eq!(s.fx.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["o1", "o2", "n"]);
    assert!(s.fx[0].bypass && s.fx[0].state.as_deref() == Some("AAAA") && !s.fx[1].bypass);
    let d = ed.doc.get_tree("structure").get_meta(id).unwrap();
    assert!(d.get("fx").is_none() || matches!(togeda_project::edit::getv(&d, "fx"), Some(loro::LoroValue::Null)), "no `fx` list is left");
    for k in ["fx:o1", "fx:o2", "fx:n"] { assert!(d.get(k).is_some(), "{k} is a slot map now"); }
}

#[test]
fn settings_too_big_for_one_message_are_refused_and_the_old_ones_stay() {
    let mut ed = open(1);
    assert!(ed.set_kit(VOX, "51lim", "small", true));
    let big = "x".repeat(togeda_project::edit::kit::MAX_FX_STATE + 1);
    assert!(!ed.set_kit(VOX, "51lim", &big, true));
    assert_eq!(slot(&ed, "51lim").unwrap().state.as_deref(), Some("small"));
}

#[test]
fn a_device_hears_another_track_as_its_sidechain_and_the_chain_agrees() {
    // Slot key `sc`: the track whose audio (before its plug-ins) a user device reads as `sidechain`; one per chain.
    use togeda_project::edit::{fx_side, side_of};
    let mut ed = open(1);
    assert!(ed.set_fx_side(VOX, "51comp", Some(KICK), true));
    assert_eq!(side_of(&track(&ed, VOX)).as_deref(), Some(KICK));
    assert!(!ed.set_fx_side(VOX, "51comp", Some(VOX), true), "not its own track");
    assert!(!ed.set_fx_side(VOX, "51comp", Some("nope"), true), "only a track or return");
    assert!(ed.set_fx_side(VOX, "51eq", Some(KICK), true));
    let vox = track(&ed, VOX);
    assert_eq!(vox.fx.iter().filter_map(fx_side).collect::<Vec<_>>(), [KICK, KICK]);
    assert!(ed.set_fx_side(VOX, "51eq", None, true));
    assert!(side_of(&track(&ed, VOX)).is_none() && track(&ed, VOX).fx.iter().all(|s| fx_side(s).is_none()), "none on one is none on all");
}

#[test]
fn a_user_device_in_a_bypassed_rack_does_not_take_a_midi_tracks_notes() {
    use togeda_project::edit::device_hears_notes;
    use togeda_project::types::{FxRack, FxSlot};
    let dev = FxSlot { plugin: "Togeda:Device".into(), rack: Some("r1".into()), ..Default::default() };
    let mut t = Track { midi: true, fx: vec![dev], racks: vec![FxRack { id: "r1".into(), name: "Rack".into(), bypass: false, folded: false, show_macros: false, show_devices: false, macro_count: 0, macros: vec![], preset: None, extra: Default::default() }], ..Default::default() };
    assert!(device_hears_notes(&t), "a playing device hears the notes");
    t.racks[0].bypass = true;
    assert!(!device_hears_notes(&t), "its rack bypassed, the track keeps the test tone");
}

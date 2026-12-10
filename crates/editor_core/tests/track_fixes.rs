//! Track headers, mixer and device chain: Duplicate Track, new tracks' names and colors, groups and Move Left/Right.
use project::edit::trackcopy::{CopyOpts, DUPLICATE};
use project::edit::auto::AutoPut;
use project::edit::{Editor, Env, NewFx};

fn ed() -> Editor { Editor::new(loro::LoroDoc::new(), None, "anna", Env::fixed_from(1_700_000_000_000.0, 1000)) }

fn fx(key: &str) -> NewFx {
    NewFx { key: key.into(), plugin: "Test:Bridge:Gain:1".into(), name: "Gain".into(), vendor: "Test".into(), format: "test".into(), inst: false }
}

/// Duplicate Track as the app does it (timeline_verbs.rs TrackCmd::Duplicate).
fn duplicate(e: &mut Editor, id: &str) -> String {
    let scratch = Editor::new(e.doc.fork(), None, "duplicate", Env::fixed_from(1_700_000_000_000.0, 2000));
    let c = e.copy_tracks_from(&scratch, &CopyOpts { ids: vec![id.to_string()], after: Some(id.to_string()), suffix: DUPLICATE.into(), ..Default::default() });
    c.tracks[0].clone()
}

#[test]
fn a_duplicated_track_keeps_its_plug_in_automation() {
    let mut e = ed();
    let t = e.add_track("Synth", None, None);
    e.add_fx(&t, &fx("slot1"), true);
    let lane = editor_core::lanes::values::fx_target("slot1", "gain");
    e.edit_auto(&t, &lane, &[], &[AutoPut { id: None, tick: 0.0, v: 0.2, sub: None }, AutoPut { id: None, tick: 3840.0, v: 0.9, sub: None }]);
    let song = e.song();
    assert_eq!(editor_core::chains::fx_automation(&song, &t).len(), 1, "the original's slot plays its lane");

    let copy = duplicate(&mut e, &t);
    let song = e.song();
    let copy_t = song.tracks.iter().find(|x| x.id == copy).unwrap();
    assert_eq!(copy_t.fx.len(), 1, "the copy has the plug-in");
    let auto = editor_core::chains::fx_automation(&song, &copy);
    assert!(auto.contains_key(&copy_t.fx[0].key),
        "the copy's plug-in should play the lane; lanes point at {:?} but the copy's slot is {}", auto.keys().collect::<Vec<_>>(), copy_t.fx[0].key);
}

#[test]
fn a_duplicated_track_keeps_its_device_modulation() {
    let mut e = ed();
    let t = e.add_track("Synth", None, None);
    e.add_fx(&t, &fx("lfo"), true);
    e.add_fx(&t, &fx("filter"), true);
    assert!(e.set_fx_mod(&t, "lfo", "wobble", "filter", "cutoff", Some(0.5), true));

    let copy = duplicate(&mut e, &t);
    let song = e.song();
    let c = song.tracks.iter().find(|x| x.id == copy).unwrap();
    let keys: Vec<&str> = c.fx.iter().map(|s| s.key.as_str()).collect();
    let maps: Vec<_> = c.fx.iter().flat_map(project::edit::mod_maps).collect();
    assert_eq!(maps.len(), 1);
    assert!(keys.contains(&maps[0].slot.as_str()),
        "the copy's LFO should move the copy's filter; it maps to slot {} but the copy's slots are {keys:?}", maps[0].slot);
}

#[test]
fn a_duplicated_track_plays_to_the_same_output_track() {
    // Bass plays into a bus track (Output: "Bass Bus"); its duplicate should play there too, as in Live, Logic and Pro Tools.
    let mut e = ed();
    let bus = e.add_track("Bass Bus", None, None);
    let bass = e.add_track("Bass", None, None);
    e.set_audio_to(&bass, Some(&bus));
    assert_eq!(e.song().tracks.iter().find(|t| t.id == bass).unwrap().out.as_deref(), Some(bus.as_str()));

    let copy = duplicate(&mut e, &bass);
    let song = e.song();
    let c = song.tracks.iter().find(|t| t.id == copy).unwrap();
    assert_eq!(c.out.as_deref(), Some(bus.as_str()), "the copy plays to Main instead of Bass Bus");
}

#[test]
fn a_duplicated_track_keeps_its_input_from_another_track() {
    // Resample: "Print" records from the Synth track (Input: Synth). Its duplicate should record from Synth too.
    let mut e = ed();
    let synth = e.add_track("Synth", None, None);
    let print = e.add_track("Print", None, None);
    e.set_audio_from(&print, Some(&synth));
    let copy = duplicate(&mut e, &print);
    let song = e.song();
    let c = song.tracks.iter().find(|t| t.id == copy).unwrap();
    assert_eq!(c.input.as_deref(), Some(synth.as_str()), "the copy's Input is None");
}

#[test]
fn new_tracks_never_take_a_retired_color() {
    // project::KEPT: "The slots new tracks take, in order, and the color menus offer: every slot but the retired ones."
    // Slots 3 and 9 are retired and paint as slot 1, so a third new track looks like the first one.
    let mut e = ed();
    for i in 1..=12 { e.add_track(&format!("Audio {i}"), None, None); }
    let song = e.song();
    let bad: Vec<(String, i64)> = song.tracks.iter().filter(|t| !project::KEPT.contains(&t.color)).map(|t| (t.name.clone(), t.color)).collect();
    assert!(bad.is_empty(), "new tracks with a retired color: {bad:?}");
}

#[test]
fn new_returns_never_take_a_retired_color() {
    let mut e = ed();
    for n in ["Return", "Return", "Return", "Return"] { e.add_return(n); }
    let song = e.song();
    let bad: Vec<(usize, i64)> = song.returns.iter().enumerate().filter(|(_, t)| !project::KEPT.contains(&t.color)).map(|(i, t)| (i, t.color)).collect();
    assert!(bad.is_empty(), "returns (index, color) with a retired color: {bad:?}");
}

#[test]
fn dragging_a_group_deep_into_nested_groups_never_hides_its_tracks() {
    // Groups nest at most MAX_DEPTH deep: Move Into Group and Cmd+G refuse deeper, but a header drag (move_track
    // before a deeply nested track) doesn't check, and the tracks past the depth vanish from the project.
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let mut top = a.clone();
    for i in 0..8 {
        match e.group_tracks(std::slice::from_ref(&top), &format!("G{i}"), false) { Some(g) => top = g, None => break }
    }
    let depth_a = e.song().tracks.iter().find(|t| t.id == a).unwrap().depth;
    let b = e.add_track("B", None, None);
    let h = e.group_tracks(std::slice::from_ref(&b), "H", false).unwrap();
    let before = e.song().tracks.len();
    e.move_track(&h, Some(&a));
    let song = e.song();
    assert!(song.tracks.iter().any(|t| t.id == b),
        "track B disappeared after dragging its group before A (A at depth {depth_a}); {} tracks before, {} after", before, song.tracks.len());
}

#[test]
fn move_right_on_a_plug_in_before_a_rack_moves_it_past_the_rack_not_into_it() {
    // Header insert menu › Move Right (timeline_inserts.rs) and the card's Move Right (panels/devices.rs move_by) both
    // call move_unit: one whole unit along, so the rack beside it is stepped over, not joined.
    let mut e = ed();
    let t = e.add_track("Gtr", None, None);
    for k in ["a", "b", "c"] { e.add_fx(&t, &fx(k), true); }
    let rack = e.group_fx(&t, &["b".to_string(), "c".to_string()]).unwrap();
    let song = e.song();
    let tr = song.tracks.iter().find(|x| x.id == t).unwrap();
    let i = tr.fx.iter().position(|s| s.key == "a").unwrap();
    assert_eq!(i, 0);
    // As the app does it:
    e.move_unit(&t, "a", 1);
    let song = e.song();
    let tr = song.tracks.iter().find(|x| x.id == t).unwrap();
    let order: Vec<(String, Option<String>)> = tr.fx.iter().map(|s| (s.key.clone(), s.rack.clone())).collect();
    assert_eq!(tr.fx.iter().find(|s| s.key == "a").unwrap().rack, None, "the plug-in went into the rack: {order:?} (rack {rack})");
    assert_eq!(tr.fx.last().unwrap().key, "a", "past the rack: {order:?}");
}

#[test]
fn a_duplicated_track_keeps_its_session_view_clips() {
    // Session View is the mixer (Tab); Live's Duplicate copies a track's clip slots too.
    let mut e = ed();
    let t = e.add_track("Drums", None, None);
    let scene = e.add_scene("Verse", None, true);
    e.add_slot_clip(project::edit::NewSlotClip::audio(&t, &scene, &"a".repeat(64), 96000.0, "Beat"), true).unwrap();
    assert_eq!(e.song().session.clips.iter().filter(|c| c.track == t).count(), 1);
    let copy = duplicate(&mut e, &t);
    let n = e.song().session.clips.iter().filter(|c| c.track == copy).count();
    assert_eq!(n, 1, "the copy's Session View slots are empty");
}

#[test]
fn cmd_g_sums_a_track_that_once_played_straight_to_main() {
    // A group member set to Output › Main gets out = "master" (Main even inside a group). After Ungroup that key stays,
    // and a later Cmd+G puts the track in the new group while it still bypasses it: the group's fader, mute and
    // plug-ins don't touch it, though its header sits indented under the group.
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    let g1 = e.group_tracks(&[a.clone(), b.clone()], "Group 1", false).unwrap();
    e.set_audio_to(&a, None); // Output › Main
    e.ungroup(&g1);
    let g2 = e.group_tracks(&[a.clone(), b.clone()], "Group 2", false).unwrap();
    let song = e.song();
    let route = |id: &str| song.routes.iter().find(|(t, _)| t == id).and_then(|(_, r)| r.to.clone());
    assert_eq!(route(&b).as_deref(), Some(g2.as_str()));
    assert_eq!(route(&a).as_deref(), Some(g2.as_str()), "A sits in Group 2 but plays straight to Main");
}

#[test]
fn a_group_member_playing_straight_to_main_says_so_on_its_header() {
    let mut e = ed();
    let a = e.add_track("A", None, None);
    let b = e.add_track("B", None, None);
    e.group_tracks(&[a.clone(), b.clone()], "Drums", false).unwrap();
    e.set_audio_to(&a, None); // Output › Main: past its group
    let song = e.song();
    let t = song.tracks.iter().find(|t| t.id == a).unwrap();
    let tail: Vec<String> = editor_core::inserts::tail(&song, t).into_iter().map(|l| l.name).collect();
    assert!(tail.iter().any(|l| l.contains("Main")), "A's header looks summed into Drums; its tail lines: {tail:?}");
}

#[test]
fn new_tracks_and_groups_take_the_first_free_number() {
    // New Audio Track after a delete, Cmd+G after an Ungroup: never a second "Audio 6" or "Group 2".
    let mut e = ed();
    for n in ["Bass", "Keys", "Audio 4"] { e.add_track(n, None, None); }
    assert_eq!(project::edit::new_track_name(&e.song(), false), "Audio 5");
    assert_eq!(project::edit::new_track_name(&e.song(), true), "MIDI 1");
    let a = e.add_track("A", None, None);
    e.group_tracks(&[a], "Group 2", false).unwrap();
    assert_eq!(project::edit::new_group_name(&e.song()), "Group 3");
}

#[test]
fn new_returns_are_named_by_their_letter() {
    let mut e = ed();
    for want in ["Return A", "Return B", "Return C", "Return D"] {
        let n = project::edit::free_return_name(&e.song());
        assert_eq!(n, want);
        e.add_return(&n);
    }
}

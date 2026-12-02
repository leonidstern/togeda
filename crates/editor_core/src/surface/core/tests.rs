use super::*;
use crate::surface::file::{Controller, O11};
use applink::msg::Param;

fn o11() -> Surface { Surface::new(Controller::parse(O11, None).unwrap(), "o11") }
fn param(id: &str, name: &str, v: f64, steps: i64) -> Param { Param { i: 0, id: id.into(), name: name.into(), unit: String::new(), v, text: String::new(), steps, def: None } }
fn note(id: &str, p: i64, t: f64, d: f64, v: i64) -> Note { Note { id: id.into(), p, t, d, v, lk: false, c: None, r: None, off: false, op: None } }
const CC: u8 = 0xBE; // CC on channel 15
const ON: u8 = 0x9E;

fn map() -> SlotMap {
    let mut knobs = vec![None; 16];
    knobs[0] = Some("cut".to_string());
    knobs[1] = Some("oct".to_string());
    let mut keys = vec![None; 16];
    keys[0] = Some("type".to_string());
    keys[1] = Some("sync".to_string());
    keys[15] = Some(DEVICE_ON.to_string());
    SlotMap { knobs, keys, user: false }
}

#[test]
fn a_knob_turns_the_setting_live_and_commits_once_it_rests() {
    let mut s = o11();
    let ps = vec![param("cut", "Cutoff", 0.5, 0), param("oct", "Octave", 0.5, 4)];
    let m = map();
    let ctx = Ctx { device: Some(DeviceCtx { track: "t1", slot: "s1", name: "Diva", on: true, params: &ps, map: &m }), clip: None };
    let a = s.message(&[CC, 21, 66], 0.0, &ctx); // two detents up
    assert_eq!(a[0], Act::Param { track: "t1".into(), slot: "s1".into(), id: "cut".into(), v: 0.5 + 2.0 / 128.0, commit: false });
    assert!(matches!(&a[1], Act::Status(t) if t.starts_with("Cutoff: ")));
    // The next turn goes on from where the run is, not from the host's older value.
    let a = s.message(&[CC, 21, 65], 100.0, &ctx);
    assert!(matches!(a[0], Act::Param { v, commit: false, .. } if (v - (0.5 + 3.0 / 128.0)).abs() < 1e-9));
    assert!(s.tick(300.0, &ctx).is_empty() && s.settling());
    let a = s.tick(600.0, &ctx);
    assert!(matches!(a[..], [Act::Param { commit: true, .. }]));
    assert!(!s.settling());
}

#[test]
fn a_touched_knob_waits_and_its_release_commits() {
    let mut s = o11();
    let ps = vec![param("cut", "Cutoff", 0.5, 0)];
    let m = map();
    let ctx = Ctx { device: Some(DeviceCtx { track: "t1", slot: "s1", name: "Diva", on: true, params: &ps, map: &m }), clip: None };
    assert_eq!(s.message(&[CC, 41, 127], 0.0, &ctx)[0], Act::Touch { knob: 0, on: true });
    s.message(&[CC, 21, 63], 0.0, &ctx);
    assert!(s.tick(5_000.0, &ctx).is_empty(), "a finger still on it");
    let a = s.message(&[CC, 41, 0], 5_000.0, &ctx);
    assert!(matches!(a[..], [Act::Touch { on: false, .. }, Act::Param { commit: true, .. }]));
}

#[test]
fn a_setting_in_steps_moves_a_step_every_two_detents() {
    let mut s = o11();
    let ps = vec![param("cut", "Cutoff", 0.5, 0), param("oct", "Octave", 0.5, 4)];
    let m = map();
    let ctx = Ctx { device: Some(DeviceCtx { track: "t1", slot: "s1", name: "Diva", on: true, params: &ps, map: &m }), clip: None };
    let a = s.message(&[CC, 22, 65], 0.0, &ctx);
    assert!(matches!(a[0], Act::Param { v, .. } if v == 0.5), "half a step stays");
    let a = s.message(&[CC, 22, 65], 10.0, &ctx);
    assert!(matches!(a[0], Act::Param { v, .. } if v == 0.75));
}

#[test]
fn keys_flip_cycle_and_turn_the_plugin_off_and_light() {
    let mut s = o11();
    let ps = vec![param("type", "Filter Type", 0.75, 4), param("sync", "Sync", 0.0, 1)];
    let m = map();
    let ctx = Ctx { device: Some(DeviceCtx { track: "t1", slot: "s1", name: "Diva", on: true, params: &ps, map: &m }), clip: None };
    assert!(matches!(&s.message(&[ON, 36, 100], 0.0, &ctx)[0], Act::Param { id, v, commit: true, .. } if id == "type" && *v == 1.0));
    assert!(matches!(&s.message(&[ON, 37, 100], 0.0, &ctx)[0], Act::Param { id, v, .. } if id == "sync" && *v == 1.0));
    assert!(matches!(&s.message(&[ON, 51, 100], 0.0, &ctx)[0], Act::Param { id, v, .. } if id == DEVICE_ON && *v == 0.0));
    assert!(s.message(&[ON, 40, 100], 0.0, &ctx).is_empty(), "nothing on key 5");
    assert!(s.message(&[0x90, 36, 100], 0.0, &ctx).is_empty(), "another channel is played, not ours");
    let c = s.colours(&ctx);
    assert_eq!((c[0], c[1], c[2], c[15]), (CHOICES[3], HALF_WHITE, OFF, GREEN));
    let l = s.lights(&ctx);
    assert_eq!(l.len(), 16);
    assert_eq!(l[0], vec![ON, 36, CHOICES[3]]);
    assert!(s.lights(&ctx).is_empty(), "only changes go out");
    s.relight();
    assert_eq!(s.lights(&ctx).len(), 16);
    assert_eq!(next_value(1.0, 4), 0.0);
}

#[test]
fn steps_turn_on_and_off_on_release() {
    let mut s = o11();
    let notes = vec![note("a", 64, 240.0, 240.0, 90)];
    let clip = ClipCtx { id: "c1", notes: &notes, start: 0.0, len: 3840.0 * 2.0, playhead: Some(500.0) };
    let ctx = Ctx { device: None, clip: Some(clip) };
    assert!(matches!(&s.message(&[CC, 102, 127], 0.0, &ctx)[..], [Act::Layout(Layout::Steps), Act::Status(_)]));
    // Step 1 is empty: a press then its release puts a note at the last pitch.
    s.message(&[ON, 36, 100], 0.0, &ctx);
    let a = s.message(&[ON, 36, 0], 10.0, &ctx);
    assert!(matches!(&a[..], [Act::Notes { put, remove, what, .. }] if put.len() == 1 && put[0].t == 0.0 && put[0].p == 60.0 && remove.is_empty() && what == "Step 1 On"));
    // Step 2 has a note: off.
    s.message(&[ON, 37, 100], 0.0, &ctx);
    let a = s.message(&[0x8E, 37, 0], 10.0, &ctx);
    assert!(matches!(&a[..], [Act::Notes { put, remove, .. }] if put.is_empty() && remove == &["a".to_string()]));
    let c = s.colours(&ctx);
    assert_eq!((c[0], c[1], c[2], c[15]), (DIM, GREEN, WHITE, DIM), "playhead on step 3");
}

#[test]
fn a_knob_moves_its_steps_notes_and_writes_once() {
    let mut s = o11();
    let notes = vec![note("a", 64, 240.0, 240.0, 90)];
    let clip = ClipCtx { id: "c1", notes: &notes, start: 0.0, len: 3840.0, playhead: None };
    let ctx = Ctx { device: None, clip: Some(clip) };
    s.set_layout(Layout::Steps, &ctx);
    s.message(&[CC, 22, 66], 0.0, &ctx);
    s.message(&[CC, 22, 65], 50.0, &ctx);
    assert!(s.settling());
    let a = s.tick(500.0, &ctx);
    assert!(matches!(&a[..], [Act::Notes { put, remove, what, .. }] if put[0].p == 67.0 && remove == &["a".to_string()] && what == "Transpose Step"));
    assert_eq!(s.pitch, 67.0, "the next step gets the pitch used last");
    // Ctrl held: velocity.
    s.message(&[CC, 103, 127], 0.0, &ctx);
    s.message(&[CC, 22, 63], 0.0, &ctx);
    let a = s.settle(&ctx);
    assert!(matches!(&a[..], [Act::Notes { put, what, .. }] if put[0].v == 88.0 && what == "Step Velocity"));
    s.message(&[CC, 103, 0], 0.0, &ctx);
    // A knob turned while its key is held keeps the step on at the release.
    s.message(&[ON, 37, 100], 0.0, &ctx);
    s.message(&[CC, 22, 65], 0.0, &ctx);
    assert!(s.message(&[ON, 37, 0], 0.0, &ctx).is_empty());
}

#[test]
fn pages_loop_end_and_shred() {
    let mut s = o11();
    let notes = vec![note("a", 64, 3840.0 + 480.0, 240.0, 90)];
    let clip = ClipCtx { id: "c1", notes: &notes, start: 0.0, len: 3840.0 * 2.0, playhead: None };
    let ctx = Ctx { device: None, clip: Some(clip) };
    s.set_layout(Layout::Steps, &ctx);
    s.message(&[CC, 106, 127], 0.0, &ctx);
    assert_eq!(s.bar, 1);
    s.message(&[CC, 106, 127], 0.0, &ctx);
    assert_eq!(s.bar, 1, "no bar past the clip's end");
    assert_eq!(s.colours(&ctx)[2], GREEN);
    s.message(&[CC, 107, 127], 0.0, &ctx);
    s.message(&[CC, 104, 127], 0.0, &ctx);
    let a = s.message(&[ON, 39, 100], 0.0, &ctx);
    assert!(matches!(&a[0], Act::Loop { len, .. } if *len == (16.0 + 4.0) * STEP));
    s.message(&[CC, 107, 0], 0.0, &ctx);
    s.message(&[CC, 104, 0], 0.0, &ctx);
    s.message(&[CC, 108, 127], 0.0, &ctx);
    let a = s.message(&[ON, 38, 100], 0.0, &ctx);
    assert!(matches!(&a[..], [Act::Notes { put, remove, what, .. }] if put.len() == 1 && remove == &["a".to_string()] && what == "Shred Steps"));
    // In the device layout the arrows pick the plug-in before or after.
    s.set_layout(Layout::Device, &ctx);
    assert_eq!(s.message(&[CC, 105, 127], 0.0, &ctx), vec![Act::Pick(-1)]);
    assert_eq!(bars(1.0), 1);
}

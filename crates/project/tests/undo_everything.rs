//! Undo everything (after Ardour's undo tests, which compare a session with a saved copy after an undo; Leo 2026-12-04,
//! pick 4 of the Ardour test gaps): random edits of every kind the editor makes (tracks, routing, groups, clips, fades,
//! notes, automation, plug-ins, racks, markers, tempo, meter, time, Session View), each one Undo step. After every step
//! the project is remembered; then Undo walks back one step at a time and each must give back exactly the project as it
//! was before that step, down to the start, and Redo walks forward to the end the same way. Two views of the project
//! are compared: the reader's song (what the app and the engine use) and the whole Loro document.
//!
//! Also checked on the way: an edit that leaves the project as it was makes no Undo step, and an edit that changes it
//! makes exactly one.
//!
//! `UNDO_SEED` and `UNDO_ROUNDS` (default 6 projects x 120 steps) rerun a failure; it says its seed and step.
mod undo_kit;
use undo_kit::*;

const STEPS: usize = 120; // under MAX_STEPS (200), so Undo can walk all the way back

/// `tag` names the project and the settings that rerun it (`UNDO_SEED`, `UNDO_ROUNDS`).
fn run(tag: &str, mut ed: Editor, seed: u32) {
    let mut r = Rng(seed);
    let start = state(&ed);
    let mut states = vec![start.clone()];
    let mut names = vec![];
    let mut tries = 0;
    while names.len() < STEPS && tries < STEPS * 4 {
        tries += 1;
        let before = ed.undo.steps().0.len();
        let what = edit(&mut ed, &mut r);
        let now = state(&ed);
        let made = ed.undo.steps().0.len() - before;
        let changed = now != *states.last().unwrap();
        match (changed, made) {
            (false, 0) => continue,
            (true, 1) => { states.push(now); names.push(what); }
            (true, 0) => panic!("{tag}: \"{what}\" changed the project but made no Undo step ({} steps): {}", before, same(states.last().unwrap(), &now).unwrap_err()),
            // An Undo step that does nothing: Undo seems dead for a press, and Redo after it skipped the next step too
            // (Loro keeps no redo for an empty step). Found here first: Make Active, Solo Safe off and Clip Mute off
            // deleted keys that weren't there.
            (false, n) => panic!("{tag}: \"{what}\" changed nothing but made {n} Undo step(s)"),
            (true, n) => panic!("{tag}: \"{what}\" made {n} Undo steps"),
        }
    }
    assert!(names.len() >= STEPS / 2, "{tag}: only {} edits took", names.len());
    for k in (0..names.len()).rev() {
        assert!(ed.undo().is_some(), "{tag}: Undo of step {k} (\"{}\") did nothing", names[k]);
        if let Err(e) = same(&states[k], &state(&ed)) {
            panic!("{tag}: Undo of step {k} (\"{}\") didn't give back the project before it: {e}", names[k]);
        }
    }
    assert!(ed.undo().is_none(), "{tag}: Undo went past the first edit");
    if let Err(e) = same(&start, &state(&ed)) { panic!("{tag}: not back at the start: {e}"); }
    for k in 0..names.len() {
        assert!(ed.redo().is_some(), "{tag}: Redo of step {k} (\"{}\") did nothing", names[k]);
        if let Err(e) = same(&states[k + 1], &state(&ed)) {
            panic!("{tag}: Redo of step {k} (\"{}\") didn't give back the project after it: {e}", names[k]);
        }
    }
    assert!(ed.redo().is_none(), "{tag}: Redo went past the last edit");
}

#[test]
fn undo_walks_every_kind_of_edit_back_to_the_start_and_redo_to_the_end() {
    let seed0 = env_num("UNDO_SEED", 0x5eed_0001) as u32;
    let rounds = env_num("UNDO_ROUNDS", 1);
    assert!(rounds >= 1, "UNDO_ROUNDS must be 1 or more");
    let projects = ["bare", "demo", "midi", "mix", "tempo", "automation", "takes-session"];
    let tag = |p: &str, round: u64| format!("{p} (rerun with UNDO_SEED={seed0} UNDO_ROUNDS={})", round + 1);
    for round in 0..rounds {
        for (i, p) in projects.iter().enumerate() {
            let seed = seed0.wrapping_add((round as u32) * 1000 + i as u32);
            run(&tag(p, round), fixture(p, 7 + i as u64), seed);
        }
        let seed = seed0.wrapping_add((round as u32) * 1000 + 99);
        run(&tag("new project", round), fresh(99), seed);
    }
}

/// Spot off on a clip that isn't spotted makes no Undo step; on then off, Undo brings the spot back (the fuzz's
/// random edits don't reach Spot).
#[test]
fn spot_off_writes_only_what_changes() {
    let mut ed = fixture("demo", 5);
    let id = ed.song().clips.iter().find(|c| !c.spot && c.notes.is_none()).expect("an audio clip").id.clone();
    let steps = |ed: &Editor| ed.undo.steps().0.len();
    let before = steps(&ed);
    ed.tx("Spot", |e| e.set_clip_spot(&[id.clone()], false));
    assert_eq!(steps(&ed), before, "Spot off on a clip that isn't spotted made an Undo step");
    ed.tx("Spot", |e| e.set_clip_spot(&[id.clone()], true));
    ed.tx("Spot", |e| e.set_clip_spot(&[id.clone()], false));
    let spot = |ed: &Editor| ed.song().clips.iter().find(|c| c.id == id).unwrap().spot;
    assert_eq!((steps(&ed), spot(&ed)), (before + 2, false));
    ed.undo();
    assert!(spot(&ed), "Undo of Spot off brings the spot back");
}

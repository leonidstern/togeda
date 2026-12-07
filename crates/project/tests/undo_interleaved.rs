//! Undo and Redo mixed in with edits, as people really use them (Leo 2026-12-06, "yes" to property tests for undo):
//! undo_everything.rs walks all the way back and then all the way forward; here proptest picks a project and a
//! random run of edits, Undos (one or several in a row) and Redos in any order, and after every press the project
//! must be exactly the one a plain history list says: Undo goes back one entry, Redo forward one, and a new edit
//! after an Undo throws the entries ahead away (Redo then does nothing). Compared as in undo_everything: the reader's
//! song and the whole Loro document. A failing run is shrunk to the fewest presses that still fail, and kept in
//! proptest-regressions/ so it reruns first.
//!
//! `PROPTEST_CASES` (default 24 here) sets how many runs; the nightly's torture step gives it more.
mod undo_kit;
use proptest::prelude::*;
use undo_kit::*;

#[derive(Clone, Debug)]
enum Press {
    /// One random edit of any kind (undo_kit::edit), from this seed.
    Edit(u32),
    Undo,
    /// Several Undos in a row (an Undo History click).
    UndoMany(u8),
    Redo,
}

fn press() -> impl Strategy<Value = Press> {
    prop_oneof![
        5 => any::<u32>().prop_map(Press::Edit),
        2 => Just(Press::Undo),
        1 => (2u8..6).prop_map(Press::UndoMany),
        2 => Just(Press::Redo),
    ]
}

const PROJECTS: [&str; 7] = ["bare", "demo", "midi", "mix", "tempo", "automation", "takes-session"];

fn open(p: usize) -> Editor { if p < PROJECTS.len() { fixture(PROJECTS[p], 40 + p as u64) } else { fresh(60) } }

/// Runs the presses; Err names the first press whose project isn't the history list's.
fn check(project: usize, presses: &[Press]) -> Result<(), String> {
    let mut ed = open(project);
    // The history list: every project state an edit made, and where Undo and Redo have taken us in it.
    let mut hist = vec![state(&ed)];
    let mut at = 0usize;
    let undo = |ed: &mut Editor, at: &mut usize, i: usize| -> Result<(), String> {
        let did = ed.undo().is_some();
        if *at == 0 {
            return if did { Err(format!("press {i}: Undo did something with nothing to undo")) } else { Ok(()) };
        }
        if !did { return Err(format!("press {i}: Undo did nothing with {at} step(s) to undo")); }
        *at -= 1;
        Ok(())
    };
    for (i, p) in presses.iter().enumerate() {
        match p {
            Press::Edit(seed) => {
                let before = ed.undo.steps().0.len();
                let what = edit(&mut ed, &mut Rng(*seed));
                let now = state(&ed);
                let made = ed.undo.steps().0.len().saturating_sub(before);
                if now == hist[at] {
                    if made != 0 { return Err(format!("press {i}: \"{what}\" changed nothing but made {made} Undo step(s)")); }
                    continue;
                }
                if made != 1 { return Err(format!("press {i}: \"{what}\" changed the project but made {made} Undo steps")); }
                hist.truncate(at + 1);
                hist.push(now);
                at += 1;
                if ed.redo().is_some() { return Err(format!("press {i}: Redo still did something after a new edit (\"{what}\")")); }
                if let Err(e) = same(&hist[at], &state(&ed)) { return Err(format!("press {i}: the project moved after a Redo with nothing to redo: {e}")); }
            }
            Press::Undo => undo(&mut ed, &mut at, i)?,
            Press::UndoMany(n) => for _ in 0..*n { undo(&mut ed, &mut at, i)?; },
            Press::Redo => {
                let did = ed.redo().is_some();
                match (did, at + 1 < hist.len()) {
                    (true, true) => at += 1,
                    (false, false) => {}
                    (true, false) => return Err(format!("press {i}: Redo did something with nothing to redo")),
                    (false, true) => return Err(format!("press {i}: Redo did nothing with {} step(s) to redo", hist.len() - 1 - at)),
                }
            }
        }
        if let Err(e) = same(&hist[at], &state(&ed)) {
            return Err(format!("press {i} ({p:?}) left a project that isn't history entry {at} of {}: {e}", hist.len() - 1));
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: env_num("PROPTEST_CASES", 24) as u32,
        ..ProptestConfig::default()
    })]

    // 80 presses stay under MAX_STEPS (200), so Undo never runs out of kept steps.
    #[test]
    fn undo_and_redo_mixed_with_edits_follow_the_history(project in 0..=PROJECTS.len(), presses in prop::collection::vec(press(), 1..80)) {
        if let Err(e) = check(project, &presses) {
            let name = PROJECTS.get(project).copied().unwrap_or("new project");
            prop_assert!(false, "{name}: {e}");
        }
    }
}

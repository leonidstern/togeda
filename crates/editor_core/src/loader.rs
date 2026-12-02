//! The project loader's numbers (web/src/arrange/openWait.ts and ui/loaderMotion.ts): how many of the project's
//! plug-ins have loaded, the second line's words, when the wait is over, and the Slab's four motions.
//! The Slab's box is 20 x 12 units (x 0..20, y 4..16 as in slabMotion.js); a motion says, for a column x, from which
//! y down the Slab is lit.
use crate::chains::Chains;
use project::Song;

/// Longest the loader waits for plug-ins (a plug-in that hangs has its own timeouts; this is the last word).
pub const WAIT_MS: u64 = 60_000;
/// Longest it waits for the app to answer at all.
pub const READY_MS: u64 = 5_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress { pub done: usize, pub total: usize, pub name: String }

/// The plug-ins the project plays through the app and how many are done loading (anything but "loading": ok,
/// failed, missing...), with the name of one still loading. A track past the engine's links plays dry: not counted.
/// A slot the app hasn't answered for yet counts as loading.
pub fn progress(song: &Song, chains: &Chains) -> Progress {
    let mut p = Progress::default();
    // Safe mode loads nothing: nothing to wait for (web openWait.ts).
    if chains.safe { return p; }
    for t in song.main.iter().chain(song.returns.iter()).chain(song.tracks.iter()) {
        if t.fx.is_empty() || chains.unlinked.contains(&t.id) { continue; }
        for s in &t.fx {
            p.total += 1;
            match chains.slot(&t.id, &s.key) {
                Some(st) if st.status != "loading" => p.done += 1,
                _ => if p.name.is_empty() { p.name = if s.name.is_empty() { s.plugin.clone() } else { s.name.clone() }; },
            }
        }
    }
    p
}

/// The loader's second line: "Loading plug-ins: 7 of 17 (Omnisphere)".
pub fn text(p: Option<&Progress>) -> String {
    match p {
        Some(p) if p.total > 0 => format!("Loading plug-ins: {} of {}{}", (p.done + 1).min(p.total), p.total, if p.name.is_empty() { String::new() } else { format!(" ({})", p.name) }),
        _ => String::new(),
    }
}

/// The bar's fill, 0..1.
pub fn fraction(p: &Progress) -> f32 { if p.total == 0 { 0.0 } else { p.done as f32 / p.total as f32 } }

/// The wait is over: every plug-in loaded or given up, the app isn't there (`app`: connected; `failed`: it said no),
/// or WAIT_MS passed.
pub fn finished(p: Option<&Progress>, app: bool, failed: bool, elapsed_ms: u64) -> bool {
    if elapsed_ms > WAIT_MS { return true; }
    match p {
        Some(p) => p.done >= p.total,
        None => failed || (!app && elapsed_ms > READY_MS),
    }
}

pub const TOP: f32 = 4.4;
pub const BOT: f32 = 16.0;
/// The arch's center and radius: the cut in the Slab's lower edge (SLAB path `A5.6 5.6` ending at x 4.77 and 15.23).
pub const ARCH: (f32, f32, f32) = (10.0, 14.0, 5.6);
/// How long one motion plays.
pub const TURN_MS: u64 = 2400;
pub const TURNS: [&str; 4] = ["together", "playhead", "meter", "speaker"];

/// The Slab's lower edge in column `x` (0..20): 16, or the arch's top inside it.
pub fn bottom(x: f32) -> f32 {
    let dx = (x - ARCH.0).abs();
    if dx < 5.23 { ARCH.1 - (ARCH.2 * ARCH.2 - dx * dx).sqrt() } else { BOT }
}

/// The loader's levels (slabMotion.js `wave`): one every 0.1 s, 0.5..1.
fn wave(phase: f32, t: f32) -> f32 {
    let i = t * 10.0;
    (0.5 + 0.42 * ((i * 1.13 + phase).sin() * 0.7 + (i * 0.31 + phase * 0.7).sin() * 0.3).abs()).min(1.0)
}

/// From which y down column `x` is lit at `t_ms` into the whole show, None when it isn't. Motions take turns in
/// TURNS' order, TURN_MS each; every one starts and ends on the plain Slab.
pub fn lit_from(t_ms: u64, x: f32) -> Option<f32> {
    let turn = ((t_ms / TURN_MS) % 4) as usize;
    let u = (t_ms % TURN_MS) as f32 / TURN_MS as f32; // 0..1 inside the turn
    let hump = (u * std::f32::consts::PI).sin(); // 0 at both ends
    let h = BOT - TOP;
    match TURNS[turn] {
        // The whole Slab fills from below and empties again.
        "together" => (hump > 0.01).then(|| BOT - h * hump),
        // The left part up to a moving line lights.
        "playhead" => (x <= 20.0 * u).then_some(TOP),
        // Two channels of levels, the left half and the right.
        "meter" => {
            let v = wave(if x < 10.0 { 0.0 } else { 0.9 }, u * 2.4) * hump.sqrt();
            (v > 0.01).then(|| TOP + (1.0 - v) * h)
        }
        // A band grows out from the arch and fades back.
        _ => ((x - ARCH.0).abs() < 10.0 * hump).then_some(TOP),
    }
}

/// With reduced motion the Slab stands still, as the meter at rest.
pub fn still(x: f32) -> Option<f32> { Some(TOP + 0.4 * (BOT - TOP)).filter(|_| x >= 0.0) }

#[cfg(test)]
mod tests {
    use super::*;
    use project::types::{FxSlot, Track};
    use applink::msg::SlotStatus;

    fn st(key: &str, status: &str) -> SlotStatus {
        SlotStatus { key: key.into(), plugin: "p".into(), name: None, status: status.into(), error: None, warning: None, latency: None, editor: None }
    }
    fn slot(key: &str, plugin: &str) -> FxSlot { FxSlot { key: key.into(), plugin: plugin.into(), ..Default::default() } }
    fn song() -> Song {
        let mut s = project::open_song(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/parity/mix.togeda")).unwrap();
        s.main = None;
        s.returns.clear();
        s.tracks = vec![
            Track { id: "a".into(), fx: vec![slot("a1", "Omnisphere"), slot("a2", "Verb")], ..Default::default() },
            Track { id: "b".into(), fx: vec![slot("b1", "EQ")], ..Default::default() },
            Track { id: "c".into(), ..Default::default() },
        ];
        s
    }

    #[test]
    fn safe_mode_waits_for_nothing() {
        let s = song();
        let mut c = Chains::default();
        c.safe = true;
        let _ = c.plan(&s, &Default::default(), &|_| true, "p", "P", 48000.0);
        let p = progress(&s, &c);
        assert_eq!((p.done, p.total, p.name.as_str()), (0, 0, ""));
        assert!(finished(Some(&p), true, false, 10));
    }

    #[test]
    fn counts_plug_ins_and_names_one_still_loading() {
        let s = song();
        let mut c = Chains::default();
        let _ = c.plan(&s, &Default::default(), &|_| false, "p", "P", 48000.0);
        let p = progress(&s, &c);
        assert_eq!((p.done, p.total, p.name.as_str()), (0, 3, "Omnisphere"));
        assert_eq!(text(Some(&p)), "Loading plug-ins: 1 of 3 (Omnisphere)");
        c.on_status("a", vec![st("a1", "ok"), st("a2", "loading")]);
        c.on_status("b", vec![st("b1", "missing")]);
        let p = progress(&s, &c);
        assert_eq!((p.done, p.total, p.name.as_str()), (2, 3, "Verb"));
        assert_eq!(text(Some(&p)), "Loading plug-ins: 3 of 3 (Verb)");
        assert!((fraction(&p) - 2.0 / 3.0).abs() < 1e-6);
        c.on_status("a", vec![st("a1", "ok"), st("a2", "failed")]);
        assert!(finished(Some(&progress(&s, &c)), true, false, 1000));
    }

    #[test]
    fn a_project_without_plug_ins_is_done_once_the_app_answers() {
        let p = Progress::default();
        assert!(finished(Some(&p), true, false, 10));
        assert_eq!(text(Some(&p)), "");
        assert_eq!(fraction(&p), 0.0);
    }

    #[test]
    fn waits_for_the_app_but_not_forever() {
        assert!(!finished(None, false, false, 100));
        assert!(finished(None, false, false, READY_MS + 1));
        assert!(finished(None, false, true, 100), "the app said no");
        let loading = Progress { done: 0, total: 2, name: "x".into() };
        assert!(!finished(Some(&loading), true, false, 59_000));
        assert!(finished(Some(&loading), true, false, WAIT_MS + 1));
    }

    #[test]
    fn motions_start_and_end_on_the_plain_slab() {
        for turn in 0..4u64 {
            for x in [1.0, 10.0, 19.0] {
                assert_eq!(lit_from(turn * TURN_MS, x), None, "turn {turn} x {x} starts plain");
            }
        }
        assert!(lit_from(TURN_MS + TURN_MS / 2, 5.0).is_some() && lit_from(TURN_MS + TURN_MS / 2, 15.0).is_none(), "the playhead's middle");
        let top = lit_from(TURN_MS / 2, 10.0).unwrap();
        assert!((top - TOP).abs() < 0.01, "together is full at its middle");
        assert!(bottom(10.0) < 9.0 && bottom(2.0) == BOT);
    }
}

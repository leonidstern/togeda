//! The project loader's numbers (web/src/arrange/openWait.ts (deleted with the web editor) and ui/loaderMotion.ts): how many of the project's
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

/// The wait is over: the engine answered and can play (rec 4, Leo 2026-12-05: the project shows then, and each track
/// still loading says so in its header, `track_loading`), the app isn't there (`app`: connected; `failed`: it said
/// no), or READY_MS passed without it.
pub fn finished(p: Option<&Progress>, app: bool, failed: bool, elapsed_ms: u64) -> bool {
    match p {
        Some(_) => true,
        None => failed || (!app && elapsed_ms > READY_MS) || elapsed_ms > WAIT_MS,
    }
}

/// Whether track `t`'s plug-ins are still loading (a slot the app hasn't answered for counts), for its header's status
/// slot: "Loading…" (rec 4). A track past the engine's links plays dry and isn't loading; nor is anything in safe mode.
pub fn track_loading(t: &project::types::Track, chains: &Chains) -> bool {
    if chains.safe || t.fx.is_empty() || chains.unlinked.contains(&t.id) { return false; }
    t.fx.iter().any(|s| chains.slot(&t.id, &s.key).is_none_or(|st| st.status == "loading"))
}

/// Whether any of the project's plug-ins are still loading (`progress` short of its total).
pub fn loading(p: &Progress) -> bool { p.done < p.total }

pub const TOP: f32 = 4.4;
pub const BOT: f32 = 16.0;
/// The arch's center and radius: the cut in the Slab's lower edge (SLAB path `A5.6 5.6` ending at x 4.77 and 15.23).
pub const ARCH: (f32, f32, f32) = (10.0, 14.0, 5.6);
/// The Slab's four motions, in the order they take turns, and how long each plays (slabMotion.js: Together 1 s,
/// Playhead 1.7 s, the meter 2.9 s, Speaker 2 s), back to back.
pub const TURNS: [(&str, u64); 4] = [("together", 1000), ("playhead", 1700), ("meter", 2900), ("speaker", 2000)];
const HT: f32 = BOT - TOP;
/// One screen pixel in Slab units (the loader draws 28 units in 104 px).
pub const PX: f32 = 28.0 / 104.0;

/// The Slab's lower edge in column `x` (0..20): 16, or the arch's top inside it.
pub fn bottom(x: f32) -> f32 {
    let dx = (x - ARCH.0).abs();
    if dx < 5.23 { ARCH.1 - (ARCH.2 * ARCH.2 - dx * dx).sqrt() } else { BOT }
}

/// How a shape is colored: the unlit Slab's grey, lit white, or a cut in the page's color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint { Dim, Lit, Cut }

/// One filled shape of a frame, in Slab units (x 0..20, y 4..16; the peak marks sit just outside), drawn in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape { pub pts: Vec<(f32, f32)>, pub paint: Paint, pub alpha: f32 }

/// The Slab's outline (slabMotion.js SLAB: `M0 4.4H20V16H15.23A5.6 5.6 0 1 0 4.77 16H0Z`), the arch as 40 steps.
pub fn slab() -> Vec<(f32, f32)> {
    let (cx, cy, r) = ARCH;
    let a0 = (BOT - cy).atan2(15.23 - cx);
    let a1 = -std::f32::consts::PI - a0;
    let mut p = vec![(0.0, TOP), (20.0, TOP), (20.0, BOT)];
    for i in 0..=40 { let a = a0 + (a1 - a0) * i as f32 / 40.0; p.push((cx + r * a.cos(), cy + r * a.sin())); }
    p.push((0.0, BOT));
    p
}

fn circle(cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
    (0..64).map(|i| { let a = i as f32 / 64.0 * std::f32::consts::TAU; (cx + r * a.cos(), cy + r * a.sin()) }).collect()
}
fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> { vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)] }

/// `poly` cut to the box x0..x1, y0..y1 (Sutherland-Hodgman; the box is convex, the Slab needn't be).
pub fn clip(poly: &[(f32, f32)], x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> {
    let mut out = poly.to_vec();
    let edges: [(Box<dyn Fn((f32, f32)) -> bool>, Box<dyn Fn((f32, f32), (f32, f32)) -> (f32, f32)>); 4] = [
        (Box::new(move |p| p.0 >= x0), Box::new(move |a, b| (x0, a.1 + (b.1 - a.1) * (x0 - a.0) / (b.0 - a.0)))),
        (Box::new(move |p| p.0 <= x1), Box::new(move |a, b| (x1, a.1 + (b.1 - a.1) * (x1 - a.0) / (b.0 - a.0)))),
        (Box::new(move |p| p.1 >= y0), Box::new(move |a, b| (a.0 + (b.0 - a.0) * (y0 - a.1) / (b.1 - a.1), y0))),
        (Box::new(move |p| p.1 <= y1), Box::new(move |a, b| (a.0 + (b.0 - a.0) * (y1 - a.1) / (b.1 - a.1), y1))),
    ];
    for (inside, cut) in edges.iter() {
        let src = std::mem::take(&mut out);
        for i in 0..src.len() {
            let (a, b) = (src[(i + src.len() - 1) % src.len()], src[i]);
            match (inside(a), inside(b)) {
                (true, true) => out.push(b),
                (true, false) => out.push(cut(a, b)),
                (false, true) => { out.push(cut(a, b)); out.push(b); }
                _ => {}
            }
        }
        if out.is_empty() { break; }
    }
    out
}

/// CSS's cubic-bezier(x1, y1, x2, y2) at progress `u`.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, u: f32) -> f32 {
    let f = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..30 { let m = (lo + hi) / 2.0; if f(x1, x2, m) < u { lo = m } else { hi = m } }
    f(y1, y2, (lo + hi) / 2.0)
}
#[derive(Clone, Copy)]
enum Ease { Linear, In, Out, Css(f32, f32, f32, f32) }
fn ease(e: Ease, u: f32) -> f32 {
    match e { Ease::Linear => u, Ease::In => bezier(0.42, 0.0, 1.0, 1.0, u), Ease::Out => bezier(0.0, 0.0, 0.58, 1.0, u), Ease::Css(a, b, c, d) => bezier(a, b, c, d, u) }
}
/// Web Animations' keyframes: (offset, value, easing to the next) at progress `u`.
fn kf(u: f32, k: &[(f32, f32, Ease)]) -> f32 {
    if u <= k[0].0 { return k[0].1; }
    for w in k.windows(2) {
        let ((o0, v0, e), (o1, v1, _)) = (w[0], w[1]);
        if u <= o1 { return if o1 <= o0 { v1 } else { v0 + (v1 - v0) * ease(e, (u - o0) / (o1 - o0)) }; }
    }
    k[k.len() - 1].1
}
use Ease::Linear as L;

/// The loader's levels (slabMotion.js `wave`): one every 0.1 s for 3 s, the last the first again.
pub fn wave(phase: f32) -> Vec<f32> {
    let mut lv: Vec<f32> = (0..30).map(|i| {
        let i = i as f32;
        (0.5 + 0.42 * ((i * 1.13 + phase).sin() * 0.7 + (i * 0.31 + phase * 0.7).sin() * 0.3).abs()).min(1.0)
    }).collect();
    lv.push(lv[0]);
    lv
}
/// Peak hold (slabMotion.js `peaks`): 0.4 s, then a fall of 0.05 a step, over two rounds so a loop joins up.
pub fn peaks(lv: &[f32]) -> Vec<f32> {
    let (mut p, mut hold, mut out) = (0.0f32, 0, vec![]);
    for round in 0..2 {
        for &v in lv {
            if v >= p { p = v; hold = 4; } else if hold > 0 { hold -= 1; } else { p = v.max(p - 0.05); }
            if round == 1 { out.push(p); }
        }
    }
    out
}
const STEPS: usize = 24;
const SETTLE: f32 = 400.0;
const ONCE_T: f32 = 100.0 + STEPS as f32 * 100.0 + SETTLE;
/// A level's keyframes: from the plain Slab (1) through 2.4 s of levels and back to 1.
fn level(u: f32, lv: &[f32]) -> f32 {
    let mut k = vec![(0.0, 1.0, L)];
    for (i, v) in lv.iter().take(STEPS).enumerate() { k.push(((100.0 + i as f32 * 100.0) / ONCE_T, *v, L)); }
    if let Some(last) = k.last_mut() { last.2 = Ease::Css(0.3, 0.7, 0.2, 1.0); }
    k.push((1.0, 1.0, L));
    kf(u, &k)
}
/// What only shows while the meter moves (its center line, the peak marks) fades in and out.
fn shown(u: f32) -> f32 { kf(u, &[(0.0, 0.0, L), (100.0 / ONCE_T, 1.0, L), ((ONCE_T - SETTLE) / ONCE_T, 1.0, L), (1.0, 0.0, L)]) }

/// The meter's shapes with both channels at levels `v` and peaks `p` (0..1), the extras at `extra` opacity.
fn meter_at(v: [f32; 2], p: [f32; 2], extra: f32) -> Vec<Shape> {
    let s = slab();
    let mut out = vec![Shape { pts: s.clone(), paint: Paint::Dim, alpha: 1.0 }];
    for (i, x) in [(0usize, 0.0f32), (1, 10.0)] {
        out.push(Shape { pts: clip(&s, x, 4.0 + (1.0 - v[i]) * HT, x + 10.0, 20.0), paint: Paint::Lit, alpha: 1.0 });
    }
    if extra > 0.0 {
        out.push(Shape { pts: rect(10.0 - PX / 2.0, 4.0, 10.0 + PX / 2.0, 16.4), paint: Paint::Cut, alpha: extra });
        for (i, x) in [(0usize, -1.76f32), (1, 20.64)] {
            let y = TOP + (1.0 - p[i]) * HT;
            out.push(Shape { pts: rect(x, y, x + 1.12, y + PX), paint: Paint::Lit, alpha: extra });
        }
    }
    out
}

/// The Slab at `t_ms` into the show: the motions back to back in TURNS' order, each ending on the plain Slab.
pub fn frame(t_ms: u64) -> Vec<Shape> {
    let cycle: u64 = TURNS.iter().map(|t| t.1).sum();
    let mut t = t_ms % cycle;
    let mut turn = 0;
    while t >= TURNS[turn].1 { t -= TURNS[turn].1; turn += 1; }
    let u = t as f32 / TURNS[turn].1 as f32;
    let s = slab();
    match TURNS[turn].0 {
        // The two halves start apart and meet with a small bump; once met, the whole Slab stands in for them.
        "together" => {
            if u > 0.85 { return vec![Shape { pts: s, paint: Paint::Lit, alpha: 1.0 }]; }
            let go = Ease::Css(0.55, 0.0, 0.35, 1.0);
            let a = kf(u, &[(0.0, 0.3, go), (0.55, 1.0, L)]);
            // They overlap a little only once they have met at full strength: half see-through, the overlap would
            // show as a brighter stripe.
            let r0 = if u < 0.55 { 10.25 } else { 9.75 };
            [(-1.0f32, -4.0f32, 10.25f32), (1.0, r0, 24.0)].into_iter().map(|(d, x0, x1)| {
                let dx = kf(u, &[(0.0, 3.0 * d, go), (0.55, 0.0, Ease::Out), (0.7, 0.6 * d, Ease::In), (0.85, 0.0, L)]);
                Shape { pts: clip(&s, x0, 0.0, x1, 20.0).into_iter().map(|(x, y)| (x + dx, y)).collect(), paint: Paint::Lit, alpha: a }
            }).collect()
        }
        // A playhead crosses the Slab and lights it as it goes.
        "playhead" => {
            let w = kf(u, &[(0.0, 0.0, L), (0.82, 1.0, L)]);
            let x = (20.0 - PX) * w;
            vec![
                Shape { pts: s.clone(), paint: Paint::Dim, alpha: 1.0 },
                Shape { pts: clip(&s, 0.0, 0.0, 20.0 * w, 20.0), paint: Paint::Lit, alpha: 1.0 },
                Shape { pts: rect(x, 4.0, x + PX, 16.0), paint: Paint::Lit, alpha: kf(u, &[(0.0, 1.0, L), (0.82, 1.0, L), (0.92, 0.0, L)]) },
            ]
        }
        // A stereo meter with peak marks beside the Slab.
        "meter" => {
            let lv = [wave(0.0), wave(0.9)];
            let pv = [peaks(&lv[0]), peaks(&lv[1])];
            meter_at([level(u, &lv[0]), level(u, &lv[1])], [level(u, &pv[0]), level(u, &pv[1])], shown(u))
        }
        // The arch moves like a speaker cone: four kicks at 120 BPM.
        _ => {
            let (hit, back) = (Ease::Css(0.2, 0.9, 0.3, 1.0), Ease::Css(0.3, 0.0, 0.3, 1.0));
            let mut k = vec![];
            for b in 0..4 {
                let o = b as f32 * 0.25;
                k.extend([(o, 1.0, hit), (o + 0.025, 1.22 - b as f32 * 0.04, back), (o + 0.18, 1.0, L)]);
            }
            k.push((1.0, 1.0, L));
            vec![
                // The hole runs on past the Slab's foot (only the page is there), so no edge shows along it.
                Shape { pts: rect(0.0, TOP, 20.0, BOT), paint: Paint::Lit, alpha: 1.0 },
                Shape { pts: clip(&circle(ARCH.0, ARCH.1, ARCH.2 * kf(u, &k)), 0.0, 4.0, 20.0, 20.0), paint: Paint::Cut, alpha: 1.0 },
            ]
        }
    }
}

/// With reduced motion the meter stands still (slabMotion.js `stillMeter`).
pub fn still() -> Vec<Shape> { meter_at([0.6, 0.6], [0.66, 0.66], 1.0) }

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

    /// Rec 4 (Leo 2026-12-05, "do recs"): the loader goes as soon as the engine can play; each track still loading
    /// says so in its header until its plug-ins answer.
    #[test]
    fn the_project_shows_once_the_engine_answers_and_tracks_say_they_load() {
        let s = song();
        let mut c = Chains::default();
        let _ = c.plan(&s, &Default::default(), &|_| false, "p", "P", 48000.0);
        let p = progress(&s, &c);
        assert!(loading(&p) && finished(Some(&p), true, false, 10), "plug-ins still loading, the project shows");
        assert!(track_loading(&s.tracks[0], &c) && track_loading(&s.tracks[1], &c), "both tracks with plug-ins load");
        assert!(!track_loading(&s.tracks[2], &c), "a track without plug-ins never does");
        c.on_status("a", vec![st("a1", "ok"), st("a2", "loading")]);
        c.on_status("b", vec![st("b1", "missing")]);
        assert!(track_loading(&s.tracks[0], &c), "one slot still loading");
        assert!(!track_loading(&s.tracks[1], &c), "missing is an answer");
        c.on_status("a", vec![st("a1", "ok"), st("a2", "ok")]);
        assert!(!track_loading(&s.tracks[0], &c) && !loading(&progress(&s, &c)));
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
        assert!(!finished(None, true, false, 59_000), "connected, waiting for the engine's answer");
        assert!(finished(None, true, false, WAIT_MS + 1));
    }

    #[test]
    fn motions_take_turns_and_end_on_the_plain_slab() {
        let plain = slab();
        // Each turn's last moment is the plain Slab, lit (Together) or dim with nothing over it.
        let lit_all = |f: &[Shape]| f.iter().any(|s| s.paint == Paint::Lit && s.pts == plain && s.alpha == 1.0);
        assert!(lit_all(&frame(999)), "together ends on the whole Slab");
        let ph = frame(1000 + 1699);
        assert!(ph.iter().all(|s| s.paint != Paint::Lit || s.alpha < 0.01 || s.pts.iter().all(|p| p.0 <= 20.0 + 1e-3)));
        // The meter's levels start full and its extras start hidden.
        let m0 = frame(2700);
        assert!(m0.iter().filter(|s| s.paint == Paint::Cut).all(|s| s.alpha < 0.01));
        // The speaker's hole is the arch at rest at both ends.
        let sp = frame(5600);
        assert_eq!(sp.len(), 2);
        // The cycle comes round.
        assert_eq!(frame(0), frame(7600));
        assert!(bottom(10.0) < 9.0 && bottom(2.0) == BOT);
        // A clip of the Slab to its left half stays inside it.
        assert!(clip(&plain, 0.0, 0.0, 10.0, 20.0).iter().all(|p| p.0 <= 10.0 + 1e-4 && p.1 >= TOP - 1e-4));
        assert_eq!(still().len(), 6);
    }
}

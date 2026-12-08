//! A device's Inside window, live (Leo 2026-12-08, options 2 and 3 of the look-inside page): what the engine taps
//! while the window is open, kept per slot, and what the window asks of the engine (Listen Here, Bypass Block, the
//! picked block). The engine's taps ride the slot's levels (Bridge::flushLevels `k`, DeviceHost.cpp `takeTaps`).

use std::collections::{HashMap, VecDeque};

/// Columns a scope keeps: one per engine block (128 frames), about a third of a second at 48 kHz.
pub const SCOPE_LEN: usize = 128;

/// What the window asks of the engine for one slot. Block indices are the device's (`Inside::nodes`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    pub listen: Option<usize>,
    /// The bypassed block and the input slot it passes (None: silence).
    pub bypass: Option<(usize, Option<usize>)>,
    pub pick: Option<usize>,
}

impl Ask {
    /// The engine's message for it; `open` false resets the slot (the window closed).
    pub fn msg(&self, track: &str, key: &str, open: bool) -> applink::msg::ClientMsg {
        let i = |x: Option<usize>| if open { x.map_or(-1, |v| v as i64) } else { -1 };
        applink::msg::ClientMsg::Inside {
            track: track.into(),
            key: key.into(),
            listen: i(self.listen),
            bypass: i(self.bypass.map(|b| b.0)),
            through: i(self.bypass.and_then(|b| b.1)),
            pick: i(self.pick),
            tap: open,
        }
    }
}

/// One slot's taps: each block's newest peak, and the picked block's inputs and output as scopes (lowest, highest
/// per engine block; None for a block it didn't run).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taps {
    pub peaks: Vec<f32>,
    pub ins: Vec<VecDeque<Option<(f32, f32)>>>,
    pub out: VecDeque<Option<(f32, f32)>>,
    /// Each block's values now (the numbers beside its math, its picture); empty from an older engine.
    pub now: Vec<Now>,
    /// Bumped on every block taken, for redraws.
    pub tick: u64,
}

/// One block's output and inputs at the end of the engine's last block, with its output the block before (which
/// way an LFO's dot runs). None: it didn't run since (a voice that's quiet).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now { pub out: Option<f32>, pub was: Option<f32>, pub ins: Vec<Option<f32>> }

impl Taps {
    /// One block's taps as DeviceHost writes them: [n, peaks…, k, (lo, hi)…, out lo, out hi, m, then per block: k,
    /// out, inputs…] (null for NaN).
    pub fn take_block(&mut self, raw: &[Option<f32>]) {
        let at = |i: usize| raw.get(i).copied().flatten();
        let Some(n) = at(0).map(|v| v.max(0.0) as usize) else { return };
        if raw.len() < n + 4 { return; }
        let peaks: Vec<f32> = (0..n).map(|i| at(1 + i).unwrap_or(0.0)).collect();
        // Peaks hold a little and fall, so a cord's weight doesn't flicker block to block.
        self.peaks.resize(n, 0.0);
        for (p, new) in self.peaks.iter_mut().zip(peaks) { *p = new.max(*p * 0.8); }
        let k = at(1 + n).map_or(0, |v| v.max(0.0) as usize);
        let pair = |i: usize| match (at(i), at(i + 1)) { (Some(a), Some(b)) => Some((a, b)), _ => None };
        if self.ins.len() != k { self.ins = vec![VecDeque::new(); k]; }
        for (j, q) in self.ins.iter_mut().enumerate() { push(q, pair(2 + n + 2 * j)); }
        push(&mut self.out, pair(2 + n + 2 * k));
        let mut i = 4 + n + 2 * k;
        if let Some(m) = at(i).map(|v| v.max(0.0) as usize) {
            i += 1;
            if self.now.len() != m { self.now.resize(m, Now::default()); }
            for b in self.now.iter_mut() {
                let ki = at(i).map_or(0, |v| v.max(0.0) as usize);
                let was = b.out;
                *b = Now { out: at(i + 1), was, ins: (0..ki).map(|j| at(i + 2 + j)).collect() };
                i += 2 + ki;
            }
        }
        self.tick += 1;
    }
}

fn push(q: &mut VecDeque<Option<(f32, f32)>>, v: Option<(f32, f32)>) {
    q.push_back(v);
    while q.len() > SCOPE_LEN { q.pop_front(); }
}

/// Every open Inside window's taps, by (track, slot key).
#[derive(Debug, Default)]
pub struct Store {
    pub slots: HashMap<(String, String), Taps>,
}

impl Store {
    /// The engine's "levels" for one track: the slots that carry taps.
    pub fn take(&mut self, track: &str, slots: &[serde_json::Value]) {
        for s in slots {
            let (Some(key), Some(k)) = (s.get("key").and_then(|v| v.as_str()), s.get("k").and_then(|v| v.as_array())) else { continue };
            let t = self.slots.entry((track.to_string(), key.to_string())).or_default();
            for block in k {
                let Some(a) = block.as_array() else { continue };
                let raw: Vec<Option<f32>> = a.iter().map(|x| x.as_f64().map(|v| v as f32)).collect();
                t.take_block(&raw);
            }
        }
    }
    pub fn get(&self, track: &str, key: &str) -> Option<&Taps> { self.slots.get(&(track.to_string(), key.to_string())) }
    /// The window closed: its taps go.
    pub fn forget(&mut self, track: &str, key: &str) { self.slots.remove(&(track.to_string(), key.to_string())); }
}

/// Is any sound moving through a block: a peak over −80 dBFS.
pub fn live(peak: f32) -> bool { peak > 1e-4 }

/// A cord's weight from its block's peak, 0..1 on a dB scale from −60 dBFS to 0 (Grid's cords thicken with level).
pub fn weight(peak: f32) -> f32 {
    if !live(peak) { return 0.0; }
    ((20.0 * peak.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_of_taps_gives_peaks_and_the_picked_blocks_scopes() {
        let mut t = Taps::default();
        // Two blocks, the picked one with two inputs.
        t.take_block(&[Some(2.0), Some(0.5), Some(0.25), Some(2.0), Some(-0.5), Some(0.5), Some(-6.0), Some(-6.0), Some(-0.25), Some(0.25)]);
        assert_eq!(t.peaks, vec![0.5, 0.25]);
        assert_eq!(t.ins.len(), 2);
        assert_eq!(t.ins[1].back(), Some(&Some((-6.0, -6.0))));
        assert_eq!(t.out.back(), Some(&Some((-0.25, 0.25))));
        assert_eq!(t.tick, 1);
    }

    #[test]
    fn each_blocks_values_now_follow_the_scopes() {
        let mut t = Taps::default();
        let mut raw = vec![Some(2.0), Some(0.5), Some(0.25), Some(0.0), Some(0.0), Some(0.0)];
        raw.extend([Some(2.0), Some(2.0), Some(0.5), Some(0.5), Some(0.0), Some(0.0), None]);
        t.take_block(&raw);
        assert_eq!(t.now, vec![Now { out: Some(0.5), was: None, ins: vec![Some(0.5), Some(0.0)] }, Now { out: None, was: None, ins: vec![] }]);
        raw[8] = Some(0.4);
        t.take_block(&raw);
        assert_eq!(t.now[0].was, Some(0.5));
        assert_eq!(t.now[0].out, Some(0.4));
    }

    #[test]
    fn a_pick_that_did_not_run_is_a_gap_in_its_scope() {
        let mut t = Taps::default();
        t.take_block(&[Some(1.0), Some(0.1), Some(0.0), None, None]);
        assert_eq!(t.out.back(), Some(&None));
        assert!(t.ins.is_empty());
    }

    #[test]
    fn peaks_fall_slowly_and_scopes_keep_a_third_of_a_second() {
        let mut t = Taps::default();
        t.take_block(&[Some(1.0), Some(1.0), Some(0.0), Some(0.0), Some(1.0)]);
        t.take_block(&[Some(1.0), Some(0.0), Some(0.0), Some(0.0), Some(1.0)]);
        assert!((t.peaks[0] - 0.8).abs() < 1e-6);
        for _ in 0..300 { t.take_block(&[Some(1.0), Some(0.0), Some(0.0), Some(0.0), Some(1.0)]); }
        assert_eq!(t.out.len(), SCOPE_LEN);
    }

    #[test]
    fn the_engines_levels_feed_only_slots_with_taps() {
        let mut s = Store::default();
        let slots: Vec<serde_json::Value> = serde_json::from_str(r#"[{"key":"a","w":[]},{"key":"b","w":[],"k":[[1,0.5,0,null,null],null]}]"#).unwrap();
        s.take("t1", &slots);
        assert!(s.get("t1", "a").is_none());
        assert_eq!(s.get("t1", "b").unwrap().peaks, vec![0.5]);
        s.forget("t1", "b");
        assert!(s.get("t1", "b").is_none());
    }

    #[test]
    fn a_closed_window_resets_every_ask() {
        let a = Ask { listen: Some(2), bypass: Some((1, Some(0))), pick: Some(3) };
        assert_eq!(a.msg("t", "k", true), applink::msg::ClientMsg::Inside { track: "t".into(), key: "k".into(), listen: 2, bypass: 1, through: 0, pick: 3, tap: true });
        assert_eq!(a.msg("t", "k", false), applink::msg::ClientMsg::Inside { track: "t".into(), key: "k".into(), listen: -1, bypass: -1, through: -1, pick: -1, tap: false });
    }

    #[test]
    fn cords_thicken_with_level() {
        assert_eq!(weight(0.0), 0.0);
        assert!((weight(1.0) - 1.0).abs() < 1e-6);
        assert!(weight(0.1) > weight(0.01));
    }
}

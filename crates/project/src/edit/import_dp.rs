//! Writes a DAWproject import needs beyond the everyday edits: a plug-in slot with its settings, a clip's warp from
//! the file's warp map, and a lane's name and range (web model.ts `importProject`).
use super::*;
use crate::tempo::WarpMarker;

impl Editor {
    /// A plug-in slot at the end of `track`'s chain with its settings inline (`state`, base64) and the parameter values
    /// the file held (kept only when there are no settings, which hold them already). False when refused.
    pub fn import_fx(&mut self, track: &str, s: &NewFx, bypass: bool, state: Option<&str>, params: &std::collections::BTreeMap<String, f64>) -> bool {
        if !self.add_fx(track, s, false) { return false; }
        let Some(m) = self.fx_node(track).and_then(|d| Self::fx_map(&d, &s.key)) else { return false };
        if bypass { m.insert("bypass", true).unwrap(); }
        if let Some(st) = state.filter(|x| !x.is_empty() && x.len() <= super::kit::MAX_FX_STATE) { m.insert("state", st).unwrap(); }
        else { for (k, v) in params { m.insert(&format!("p:{k}"), lnum(*v)).unwrap(); } }
        self.commit();
        true
    }
    /// Turns Warp on for a clip with the file's own markers (source frame → its beat from the clip's start) and a Seg. BPM.
    pub fn import_warp(&mut self, id: &str, mode: &str, wb: f64, wm: &[WarpMarker]) {
        let Some(m) = self.clip(id) else { return };
        m.insert("warp", llist(vec![LoroValue::Bool(true), LoroValue::from(mode), lnum(0.0), LoroValue::Bool(false)])).unwrap();
        m.insert("wb", lnum(wb.clamp(20.0, 999.0))).unwrap();
        for w in wm.iter().take(crate::tempo::MAX_MARKERS) { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
        self.commit();
    }
    /// A plug-in lane's name and range, so it shows as the file's parameter (the lane's points come from `edit_auto`).
    pub fn set_lane_meta(&mut self, node: &str, target: &str, name: &str, plugin: &str, base: f64) {
        let Some(n) = self.node(node) else { return };
        let d = self.data(n);
        d.insert(&format!("auto:{target}"), lobj(vec![("read", LoroValue::Bool(true)), ("name", LoroValue::from(name)), ("plugin", LoroValue::from(plugin)),
            ("unit", LoroValue::from("")), ("steps", lnum(0.0)), ("lo", lnum(0.0)), ("hi", lnum(1.0)), ("base", lnum(base))])).unwrap();
        self.commit();
    }
}

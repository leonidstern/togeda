//! Automation points and Warp on a clip as the agents' commands write them (model.ts editAuto, setWarp).
use super::*;

pub const AUTO_PTS_MAX: usize = 10_000;
pub fn auto_clamp(target: &str, v: f64) -> f64 {
    match target { "pan" => v.clamp(-1.0, 1.0), "vol" => v.clamp(-60.0, 6.0), _ => v.clamp(0.0, 1.0) }
}

/// A point to put: `id` None is a new one.
#[derive(Clone)]
pub struct AutoPut { pub id: Option<String>, pub tick: f64, pub v: f64, pub sub: Option<f64> }

impl Editor {
    /// Takes points out and puts new ones in on one lane (one commit). False when the track is protected, too many points,
    /// or the lane has written ranges (their settling isn't ported).
    pub fn edit_auto(&mut self, node: &str, target: &str, remove: &[String], put: &[AutoPut]) -> bool {
        if self.shut(node) { return false; }
        let Some(n) = self.node(node) else { return false };
        let song = self.song();
        let before = song.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(0, |l| l.pts.len());
        if before + put.iter().filter(|p| p.id.is_none()).count() > AUTO_PTS_MAX + remove.len() { return false; }
        let r = format!("{node}/{target}");
        if self.doc.get_map("autoWr").keys().any(|k| matches!(getv(&self.doc.get_map("autoWr"), &k), Some(LoroValue::List(l)) if matches!(l.first(), Some(LoroValue::String(s)) if s.as_str() == r))) { return false; }
        let pts = self.doc.get_map("autoPts");
        for id in remove { if pts.get(id).is_some() { pts.delete(id).unwrap(); } }
        for p in put {
            let id = p.id.clone().unwrap_or_else(|| self.new_id());
            let at = p.tick.max(0.0);
            let at = js_round(at) - self.shift_of(&id);
            pts.insert(&id, llist(vec![LoroValue::from(r.as_str()), lnum(at), lnum(auto_clamp(target, p.v)), lnum(p.sub.unwrap_or(0.0).clamp(0.0, 3.0))])).unwrap();
        }
        let d = self.data(n);
        if d.get(&format!("auto:{target}")).is_none() { d.insert(&format!("auto:{target}"), lobj(vec![("read", LoroValue::Bool(true))])).unwrap(); }
        self.commit();
        true
    }
    /// Warp on a clip: its state and, with `wb`, its own tempo (the markers follow it).
    pub fn set_warp(&mut self, id: &str, warp: &Warp, wb: Option<f64>) {
        if self.free(&[id.to_string()]).is_empty() { return; }
        let song = self.song();
        let wm: (Option<f64>, Vec<crate::tempo::WarpMarker>) = song.clips.iter().find(|c| c.id == id).map(|c| (c.wb, c.wm.clone())).unwrap_or((None, vec![]));
        self.keep_takes(&[id.to_string()]);
        let Some(m) = self.clip(id) else { return };
        m.insert("warp", llist(vec![LoroValue::Bool(warp.on), LoroValue::from(warp.mode.as_str()), lnum(warp.transpose), LoroValue::Bool(warp.formants)])).unwrap();
        if let Some(wb) = wb {
            let next = wb.clamp(20.0, 999.0);
            if let Some(old) = wm.0.filter(|o| *o != 0.0) { for w in &wm.1 { m.insert(&format!("wm:{}", w.f), lnum(w.b * next / old)).unwrap(); } }
            m.insert("wb", lnum(next)).unwrap();
        }
        self.commit();
    }
}

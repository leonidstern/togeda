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
    /// `edit_auto` with a written range (model.ts editAuto's `range`): the lane's earlier ranges and the points they hide
    /// are settled first (settleAuto), then the points go in and the range `[s, e]` names them, so what someone else writes
    /// there at the same time doesn't show through. False when the track is protected or the lane would pass AUTO_PTS_MAX.
    pub fn edit_auto_range(&mut self, node: &str, target: &str, remove: &[String], put: &[AutoPut], range: Option<(f64, f64)>) -> bool {
        if self.shut(node) { return false; }
        let Some(n) = self.node(node) else { return false };
        let song = self.song();
        let before = song.auto_lanes.iter().find(|l| l.node == node && l.target == target).map_or(0, |l| l.pts.len());
        if before + put.iter().filter(|p| p.id.is_none()).count() > AUTO_PTS_MAX + remove.len() { return false; }
        let r = format!("{node}/{target}");
        let pts = self.doc.get_map("autoPts");
        let wr = self.doc.get_map("autoWr");
        let num = |v: Option<&LoroValue>| -> f64 { match v { Some(LoroValue::I64(i)) => *i as f64, Some(LoroValue::Double(d)) => *d, _ => f64::NAN } };
        // The lane's written ranges (id, from, to, the points they keep).
        let mut ranges: Vec<(String, f64, f64, Vec<String>)> = vec![];
        for k in wr.keys() {
            if let Some(LoroValue::List(l)) = getv(&wr, &k) {
                if matches!(l.first(), Some(LoroValue::String(s)) if s.as_str() == r) {
                    let keep = match l.get(3) { Some(LoroValue::List(ks)) => ks.iter().filter_map(|x| if let LoroValue::String(s) = x { Some(s.to_string()) } else { None }).collect(), _ => vec![] };
                    ranges.push((k.to_string(), num(l.get(1)), num(l.get(2)), keep));
                }
            }
        }
        // Settled: the points a range hides go, and the ranges.
        let mut hidden: Vec<String> = vec![];
        for k in pts.keys() {
            if let Some(LoroValue::List(l)) = getv(&pts, &k) {
                if !matches!(l.first(), Some(LoroValue::String(s)) if s.as_str() == r) { continue; }
                let at = num(l.get(1)) + self.shift_of(&k);
                let id = k.to_string();
                if ranges.iter().any(|x| at >= x.1 && at <= x.2 && !x.3.contains(&id) && !ranges.iter().any(|o| o.0 > x.0 && o.3.contains(&id))) { hidden.push(id); }
            }
        }
        for id in &hidden { if pts.get(id).is_some() { pts.delete(id).unwrap(); } }
        for x in &ranges { wr.delete(&x.0).unwrap(); }
        for id in remove { if pts.get(id).is_some() { pts.delete(id).unwrap(); } }
        let mut ids: Vec<LoroValue> = vec![];
        for p in put {
            let id = p.id.clone().unwrap_or_else(|| self.new_id());
            let at = p.tick.max(0.0);
            let at = js_round(at) - self.shift_of(&id);
            pts.insert(&id, llist(vec![LoroValue::from(r.as_str()), lnum(at), lnum(auto_clamp(target, p.v)), lnum(p.sub.unwrap_or(0.0).clamp(0.0, 3.0))])).unwrap();
            ids.push(LoroValue::from(id.as_str()));
        }
        let wid = if range.is_some() { self.new_id() } else { String::new() };
        if let Some(range) = range { wr.insert(&wid, llist(vec![LoroValue::from(r.as_str()), lnum(range.0), lnum(range.1), llist(ids)])).unwrap(); }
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

//! Heal and Reverse (model.ts `heal`, `reverseClip`): two clip verbs whose result is one write each.
use super::*;

impl Editor {
    /// Pro Tools' Heal Separation: clips that are pieces of one recording lying end to end again (same file, the
    /// second starting where the first stops, same gain and warp) become one clip. Returns the clips left (empty when
    /// nothing was joined). One commit.
    pub fn heal(&mut self, ids: &[String]) -> Vec<String> {
        let ids = self.free(ids);
        let song = self.song();
        let mut sel: Vec<Clip> = song.clips.iter().filter(|c| ids.contains(&c.id) && !c.lock).map(|c| (**c).clone()).collect();
        sel.sort_by(|a, b| (a.span.t.clone() + a.lane.as_deref().unwrap_or("")).cmp(&(b.span.t.clone() + b.lane.as_deref().unwrap_or(""))).then(a.span.s.partial_cmp(&b.span.s).unwrap()));
        let (mut out, mut joined) = (vec![], 0);
        let mut i = 0;
        while i < sel.len() {
            let mut a = sel[i].clone();
            out.push(a.id.clone());
            while i + 1 < sel.len() {
                let b = sel[i + 1].clone();
                let end = a.span.s + length_ticks(&song, &a);
                let same_warp = format!("{:?}", a.warp) == format!("{:?}", b.warp) && a.wb == b.wb;
                let fits = b.span.t == a.span.t && b.lane == a.lane && b.blob == a.blob && b.ch == a.ch && b.gain_db == a.gain_db
                    && b.mute == a.mute && !a.midi && !b.midi
                    && same_warp
                    && (b.span.s - end).abs() <= 1.0 && (b.span.o - (a.span.o + a.span.n)).abs() <= 1.0;
                if !fits { break; }
                let Some(m) = self.clip(&a.id) else { break };
                // Each piece carries the whole clip's line (a split copies it): the joined clip takes the points
                // up to the cut from a and from the cut on from b.
                let cut = a.span.o + a.span.n;
                if !a.gp.is_empty() || !b.gp.is_empty() {
                    let mut pts: Vec<(f64, f64)> = a.gp.iter().filter(|p| p.0 < cut).chain(b.gp.iter().filter(|p| p.0 >= cut)).copied().collect();
                    pts.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
                    m.insert("gp", llist(pts.iter().map(|(f, db)| llist(vec![lnum(*f), lnum(*db)])).collect())).unwrap();
                    a.gp = pts;
                }
                a.span = Span { n: b.span.o + b.span.n - a.span.o, ..a.span.clone() };
                m.insert("span", self.stored(&a.id, &a.span)).unwrap();
                if a.fades.is_some() || b.fades.is_some() {
                    let g = |c: &Clip, i: usize| c.fades.as_ref().and_then(|f| f.get(i)).cloned();
                    let f = Value::Array(vec![g(&a, 0).unwrap_or(Value::from(0)), g(&b, 1).unwrap_or(Value::from(0)), g(&a, 2).unwrap_or(Value::from("lin")), g(&b, 3).unwrap_or(Value::from("lin"))]);
                    m.insert("fades", lv(&f)).unwrap();
                    a.fades = Some(f);
                }
                for w in &b.wm { m.insert(&format!("wm:{}", w.f), lnum(w.b)).unwrap(); }
                let (by, at) = (self.user.clone(), self.now());
                if let Some(mb) = self.clip(&b.id) { mb.insert("deleted", lobj(vec![("by", LoroValue::from(by.as_str())), ("at", lnum(at))])).unwrap(); }
                joined += 1;
                i += 1;
            }
            i += 1;
        }
        if joined == 0 { return vec![]; }
        self.commit();
        out
    }

    /// Reverse: the clip plays `blob` (its audio backwards) from frame `o`, as long as before. Fades swap ends, the gain
    /// line and warp markers come mirrored (`gp`, `wm`, in the new file's frames), a crossfade into it is dropped.
    pub fn reverse_clip(&mut self, id: &str, blob: &str, o: f64, gp: &[(f64, f64)], wm: &[(f64, f64)]) {
        if self.free(&[id.to_string()]).is_empty() { return; }
        let song = self.song();
        let Some(c) = song.clips.iter().find(|c| c.id == id).cloned() else { return };
        self.keep_takes(&[id.to_string()]);
        let Some(m) = self.clip(id) else { return };
        m.insert("blob", blob).unwrap();
        let _ = m.delete("ch");
        let _ = m.delete("pv");
        m.insert("span", self.stored(id, &Span { o, ..c.span.clone() })).unwrap();
        if let Some(Value::Array(f)) = &c.fades {
            let g = |i: usize| f.get(i).cloned().unwrap_or(Value::from(0));
            m.insert("fades", lv(&Value::Array(vec![g(1), g(0), g(3), g(2)]))).unwrap();
        }
        let _ = m.delete("xf");
        if gp.is_empty() { let _ = m.delete("gp"); } else { m.insert("gp", llist(gp.iter().map(|(f, db)| llist(vec![lnum(*f), lnum(*db)])).collect())).unwrap(); }
        for w in &c.wm { let _ = m.delete(&format!("wm:{}", w.f)); }
        for (f, b) in wm { m.insert(&format!("wm:{f}"), lnum(*b)).unwrap(); }
        self.commit();
    }
}

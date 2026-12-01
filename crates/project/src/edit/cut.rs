//! Strip Silence and Separate (model.ts `cutInto`): each clip becomes the pieces given, in source frames of its
//! file, in order and inside the clip; what lies between them goes. One commit.
use super::*;

const DEFAULT_FADE_FRAMES: f64 = 192.0;

impl Editor {
    /// `pieces`: clip id, its pieces (source frames). Returns the clips there are now.
    pub fn cut_into(&mut self, pieces: &[(String, Vec<(f64, f64)>)]) -> Vec<String> {
        let pieces: Vec<&(String, Vec<(f64, f64)>)> = pieces.iter().filter(|(id, _)| !self.free(&[id.clone()]).is_empty()).collect();
        let song = self.song();
        // A clip named twice takes its first list.
        let mut by_id: std::collections::HashMap<&str, &Vec<(f64, f64)>> = std::collections::HashMap::new();
        for (id, ps) in pieces.iter().copied() { by_id.entry(id.as_str()).or_insert(ps); }
        let mut out = vec![];
        let mut changed = false;
        for c in &song.clips {
            let Some(ps) = by_id.get(c.id.as_str()) else { continue };
            let (o, end) = (c.span.o, c.span.o + c.span.n);
            let keep: Vec<(f64, f64)> = ps.iter().map(|(a, e)| (o.max(js_round(*a)), end.min(js_round(*e)))).filter(|(a, e)| e > a).collect();
            if keep.len() == 1 && keep[0].0 == o && keep[0].1 == end { out.push(c.id.clone()); continue; }
            changed = true;
            if keep.is_empty() {
                let (by, at) = (self.user.clone(), self.now());
                if let Some(m) = self.clip(&c.id) { m.insert("deleted", lobj(vec![("by", LoroValue::from(by.as_str())), ("at", lnum(at))])).unwrap(); }
                continue;
            }
            let fades_for = |a: f64, e: f64| -> Option<Value> {
                let Some(Value::Array(f)) = &c.fades else { return None };
                if a != o && e != end { return None; }
                Some(Value::Array(vec![
                    if a == o { f[0].clone() } else { Value::from(DEFAULT_FADE_FRAMES) },
                    if e == end { f[1].clone() } else { Value::from(DEFAULT_FADE_FRAMES) },
                    if a == o { f[2].clone() } else { Value::from("lin") },
                    if e == end { f[3].clone() } else { Value::from("lin") },
                ]))
            };
            for (i, (a, e)) in keep.iter().enumerate() {
                let tick = c.span.s + src_to_ticks(&song, c, a - o, c.span.o);
                let f = fades_for(*a, *e);
                if i == 0 {
                    let span = Span { s: js_round(tick), o: *a, n: e - a, t: c.span.t.clone() };
                    let m = self.clip(&c.id).unwrap();
                    m.insert("span", self.stored(&c.id, &span)).unwrap();
                    match &f { Some(f) => m.insert("fades", lv(f)).unwrap(), None => m.delete("fades").unwrap() }
                    if *a != o { m.delete("xf").unwrap(); m.delete("xs").unwrap(); }
                    out.push(c.id.clone());
                    continue;
                }
                let id = self.add_clip(NewClip { track: c.span.t.clone(), tick, blob: c.blob.clone(), frames: e - a, name: c.name.clone(), offset: *a, lane: c.lane.clone(), ch: c.ch }, false);
                self.copy_sound(&id, c, false);
                if let (Some(f), Some(m)) = (&f, self.clip(&id)) { m.insert("fades", lv(f)).unwrap(); }
                out.push(id);
            }
        }
        if changed { self.commit(); }
        out
    }
}

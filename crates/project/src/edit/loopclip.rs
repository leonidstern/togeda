//! Logic's loop pointer (model.ts loopClip, repeatSpans): a clip repeats end to end up to a tick, the last repeat cut
//! short. The repeats carry `lg` (the clip they repeat), so a second drag replaces them instead of piling more on. Used
//! by the loop pointer and `togeda loop --pick`.
use super::clips::NewClip;
use super::*;
use serde_json::{json, Value};
use std::collections::HashSet;

/// Most repeats a loop makes (model.ts MAX_REPEATS).
pub const MAX_REPEATS: usize = 256;

/// Where the repeats of `src` up to tick `end` go: start ticks and source frames, the last cut short.
pub fn repeat_spans(song: &Song, src: &Clip, end: f64) -> Vec<(f64, f64)> {
    let mut out = vec![];
    let len = length_ticks(song, src);
    let mut s = src.span.s + len;
    while s < end - 1.0 && len > 0.0 && out.len() < MAX_REPEATS {
        let n = if s + len <= end { src.span.n } else { ticks_to_src(song, src, end - s, src.span.o) };
        if n <= 0.0 { break; }
        out.push((s, n));
        s += len;
    }
    out
}

impl Editor {
    /// Clip `id` repeats end to end up to tick `end`. The repeats it had before are replaced; an end at or before the
    /// clip's own leaves it alone. Returns the repeats' ids.
    pub fn loop_clip(&mut self, id: &str, end: f64) -> Vec<String> {
        if self.free(&[id.to_string()]).is_empty() { return vec![]; }
        let song = self.song();
        let Some(src) = song.clips.iter().find(|c| c.id == id).map(|c| (**c).clone()) else { return vec![] };
        let at = self.now();
        let user = self.user.clone();
        for c in song.clips.iter().filter(|c| c.lg.as_deref() == Some(id)) {
            if let Some(m) = self.clip(&c.id) { m.insert("deleted", lobj(vec![("by", LoroValue::from(user.as_str())), ("at", lnum(at))])).unwrap(); }
        }
        let mut out: Vec<String> = vec![];
        for (s, n) in repeat_spans(&song, &src, end) {
            let r = self.add_clip(NewClip { track: src.span.t.clone(), tick: s, blob: src.blob.clone(), frames: n, name: src.name.clone(), offset: src.span.o, lane: src.lane.clone(), ch: src.ch }, false);
            // A repeat cut short has no fade-out; none crossfades into the one before.
            let mut like = src.clone();
            like.xf = None;
            if n < src.span.n {
                if let Some(Value::Array(f)) = &src.fades {
                    let f0 = f.first().and_then(|x| x.as_f64()).unwrap_or(0.0).min(n);
                    like.fades = Some(json!([f0, 0, f.get(2).cloned().unwrap_or(Value::Null), f.get(3).cloned().unwrap_or(Value::Null)]));
                }
            }
            self.copy_sound(&r, &like, true);
            if let Some(m) = self.clip(&r) { m.insert("lg", id).unwrap(); }
            out.push(r);
        }
        let mut keep: HashSet<String> = out.iter().cloned().collect();
        keep.insert(id.to_string());
        self.clear_under_keep(&out, &keep);
        self.commit();
        out
    }
}

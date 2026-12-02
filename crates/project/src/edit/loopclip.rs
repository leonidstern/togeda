//! Logic's loop pointer (model.ts loopClip, repeatSpans): a clip repeated end to end up to a tick, the last repeat cut
//! short. The repeats carry `lg` (the clip they repeat), so a second drag replaces them instead of piling more on.
use super::clips::NewClip;
use super::*;
use loro::LoroValue;

/// Most repeats one drag makes.
pub const MAX_REPEATS: usize = 256;

/// Where the repeats of `c` up to tick `end` go: start tick and source frames, the last cut short.
pub fn repeat_spans(song: &Song, c: &Clip, end: f64) -> Vec<(f64, f64)> {
    let len = length_ticks(song, c);
    let mut out = vec![];
    let mut s = c.span.s + len;
    while len > 0.0 && s < end - 1.0 && out.len() < MAX_REPEATS {
        let n = if s + len <= end { c.span.n } else { ticks_to_src(song, c, end - s, c.span.o) };
        if n <= 0.0 { break; }
        out.push((s, n));
        s += len;
    }
    out
}

impl Editor {
    /// The clip repeated up to tick `end`; the repeats it had are replaced. A repeat cut short has no fade-out and no
    /// crossfade into it. Returns the repeats' ids. One commit.
    pub fn loop_clip(&mut self, id: &str, end: f64) -> Vec<String> {
        if self.free(&[id.to_string()]).is_empty() { return vec![]; }
        let song = self.song();
        let Some(src) = song.clips.iter().find(|c| c.id == id).cloned() else { return vec![] };
        if src.lock || src.blob.is_none() || src.notes.is_some() { return vec![]; }
        let at = self.now();
        for c in song.clips.iter().filter(|c| c.lg.as_deref() == Some(id)) {
            if let Some(m) = self.clip(&c.id) { m.insert("deleted", lobj(vec![("by", LoroValue::from(self.user.as_str())), ("at", lnum(at))])).unwrap(); }
        }
        let mut out = vec![];
        for (s, n) in repeat_spans(&song, &src, end) {
            let r = self.add_clip(NewClip { track: src.span.t.clone(), tick: s, blob: src.blob.clone(), frames: n, name: src.name.clone(), offset: src.span.o, lane: src.lane.clone(), ch: src.ch }, false);
            self.copy_sound(&r, &src, true);
            let Some(m) = self.clip(&r) else { continue };
            m.insert("lg", id).unwrap();
            m.delete("xf").ok();
            if n < src.span.n {
                if let Some(serde_json::Value::Array(a)) = &src.fades {
                    let mut a = a.clone();
                    if a.len() > 1 { a[1] = serde_json::json!(0); }
                    m.insert("fades", lv(&serde_json::Value::Array(a))).unwrap();
                }
            }
            out.push(r);
        }
        if !out.is_empty() { self.clear_under_clips(&out); }
        self.commit();
        out
    }
}

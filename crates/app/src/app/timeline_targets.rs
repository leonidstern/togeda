//! The timeline's parts by name, for `shots` steps by name (crate::targets): every clip's parts, every track's header
//! and lane, Main's header and lane, and the ruler's bar lines, where they are drawn now (window points).
//!
//! Names: `clip:<name>` (its name bar's left end: a press there picks it, a drag from there puts its start where it
//! lands), `clip:<name>|name` (the whole name bar), `clip:<name>|body`, `|left`, `|right`
//! (the trim edges), `|fadein`, `|fadeout` (the fade handles), `|xfade` (the shared handle of the crossfade into it), `|loop` (the loop
//! corner); `track:<name>` (a free
//! spot in the header), `track:<name>|foot` (the line under it), `lane:<name>` (the lane's part on screen), `take:<name>/<n>` (its nth open take lane); `picture`, `picture|lane` (the picture track's header and filmstrip); `bar:<n>` (the bar number on the ruler), `ruler:loop` (the loop band), `drop area`
//! and `drop area header` (under the last track: its lanes' part and its headers' part). Clips with the same name
//! are told apart by `#2`, counted in track order, then by start.
use super::*;
use crate::targets::Target;

impl Timeline {
    pub(crate) fn targets(&self, cx: &App) -> Vec<Target> {
        let (ax, ay, aw, ah) = self.area.get();
        let mut out = Vec::new();
        if aw <= 0.0 || ah <= 0.0 { return out; }
        let v = self.view;
        let (left, right) = (ax + v.lanes_x(), ax + aw);
        let top = ay + v.top();
        // The tracks end where Main's block starts (it stays at the bottom when they don't all fit).
        let main_y = top + self.main_top();
        let bottom = main_y.min(ay + ah);
        let x_of = |beat: f64| left + ((beat - v.x_beats) * v.ppb) as f32;
        // The lanes scroll across: a clip's name past their left edge is scrolled away, not cut (monkey 2026-12-10). Noted
        // here, as the timeline's parts are, since its canvas may not be drawn again for the frame `shots` reads.
        crate::targets::scroll_box((left, ay, right - left, ah));
        // The picture track's row under the ruler: `picture` a free spot in its header (a press picks it, D2),
        // `picture|lane` its filmstrip.
        if self.notes.pic_h > 0.0 {
            let y = ay + RULER_H;
            out.push(Target::new("picture", "track", ax + 6.0, y + 4.0, 10.0, 10.0));
            out.push(Target::new("picture|lane", "lane", left, y, right - left, self.notes.pic_h));
        }
        let heads = self.data.heads.lock().map(|h| h.clone()).unwrap_or_default();
        let rows = &self.data.rows;
        for (ti, t) in self.data.project.tracks.iter().enumerate() {
            let y = top + rows.top(ti) - v.y_px;
            let h = rows.track_h_of(ti);
            // A row scrolled away, or under Main.
            let (vy0, vy1) = (y.max(top), (y + h).min(bottom));
            if vy1 - vy0 < 2.0 { continue; }
            // `track:<name>` is a free spot in the header's top-left corner, left of the name (a press there picks the
            // track; the header's middle holds Out's picker).
            out.push(Target::new(format!("track:{}", t.name), "track", ax + 6.0, vy0 + 4.0, 10.0, (vy1 - vy0 - 8.0).clamp(1.0, 10.0)));
            out.push(Target::new(format!("lane:{}", t.name), "lane", left, vy0, right - left, vy1 - vy0));
            // Its open take lanes, counted from 1 (`take:Vocals/2`; `@take:Vocals/2|5` is bar 5 on it).
            for k in 0..rows.lanes_of(ti) {
                let ly = y + h + k as f32 * rows.lane_h();
                let (ly0, ly1) = (ly.max(top), (ly + rows.lane_h()).min(bottom));
                if ly1 - ly0 >= 2.0 { out.push(Target::new(format!("take:{}/{}", t.name, k + 1), "lane", left, ly0, right - left, ly1 - ly0)); }
            }
            // The line under the header: a drag there sizes the track.
            if y + h > top + 2.0 && y + h < bottom - 1.0 {
                out.push(Target::new(format!("track:{}|foot", t.name), "edge", ax, y + h - 1.5, header_w(), 3.0));
            }
            for c in &t.clips {
                let (x0, x1) = (x_of(c.start_beats), x_of(c.start_beats + c.len_beats));
                let (vx0, vx1) = (x0.max(left), x1.min(right));
                if vx1 - vx0 < 2.0 { continue; }
                let head = heads.get(&c.id).copied().unwrap_or(edit::NAME_H);
                let name = format!("clip:{}", c.name);
                let part = |p: &str| format!("{name}|{p}");
                // The name bar's own part on screen (inside the clip's edges, so a press there moves it).
                let edge = edit::EDGE_PX.min((x1 - x0) / 3.0);
                let (nx0, nx1) = (vx0.max(x0 + edge), vx1.min(x1 - edge));
                let name_y = y + 1.0;
                if y + head > vy0 && name_y < vy1 && nx1 > nx0 {
                    let (ty, th) = (name_y.max(vy0), (y + head).min(vy1) - name_y.max(vy0));
                    // `clip:<name>` is where a hand grabs it to place it: the name bar's left end, so a drag to a bar
                    // puts the clip's start there. `|name` is the whole name bar on screen.
                    out.push(Target::new(name.clone(), "clip", nx0, ty, (nx1 - nx0).min(6.0), th));
                    out.push(Target::new(part("name"), "clip", nx0, ty, nx1 - nx0, th));
                }
                if y + h - 2.0 > (y + head).max(vy0) {
                    let by0 = (y + head + 2.0).max(vy0);
                    out.push(Target::new(part("body"), "clip", nx0.min(vx1), by0, (nx1 - nx0).max(1.0), (y + h - 2.0).min(vy1) - by0));
                }
                // Edges and fade handles only where they are on screen: one scrolled under the headers or off a row
                // would be a press on whatever covers it (a Mute button, monkey 2026-12-04).
                let mut part_at = |p: &str, kind: &'static str, x: f32, py: f32, w: f32, ph: f32| {
                    let (cx_, cy_) = (x + w / 2.0, py + ph / 2.0);
                    if cx_ >= left && cx_ <= right && cy_ >= vy0 && cy_ <= vy1 { out.push(Target::new(part(p), kind, x, py, w, ph)); }
                };
                // An edge grabs along the clip's height: its middle on screen when the row is cut off.
                let mid = ((y + head).max(vy0) + (y + h).min(vy1)) / 2.0;
                part_at("left", "edge", x0, mid - 4.0, (edge * 0.5).max(1.0), 8.0);
                part_at("right", "edge", x1 - (edge * 0.5).max(1.0), mid - 4.0, (edge * 0.5).max(1.0), 8.0);
                if let Some(([fin, fout], _)) = &c.fades {
                    let hy = y + edit::fade_handle_y(head);
                    if c.xfade.is_none() { part_at("fadein", "fade", x0 + (*fin * v.ppb) as f32 - 1.0, hy - 1.0, 2.0, 2.0); }
                    if !c.xf_tail { part_at("fadeout", "fade", x1 - (*fout * v.ppb) as f32 - 1.0, hy - 1.0, 2.0, 2.0); }
                }
                // The crossfade into it: its one shared handle where the curves cross (#849).
                if let Some(xf) = &c.xfade {
                    let (b, _) = edit::xfade_handle(xf);
                    let (_, hy) = edit::xfade_handle_px(xf, 0.0, 1.0, head, h - 2.0);
                    part_at("xfade", "fade", x_of(b) - 1.0, y + hy - 1.0, 2.0, 2.0);
                }
                if c.hash.is_some() && !t.midi && x1 - x0 >= edit::LOOP_MIN {
                    part_at("loop", "clip", x1 - edge - edit::LOOP_GRAB + 2.0, y + 1.0, edit::LOOP_GRAB - 4.0, head - 2.0);
                }
            }
        }
        // The drop area between the last track and the returns and Main: `drop area|5` is bar 5 there.
        if let Some((t, h)) = rows.drop_zone(v.y_px, self.avail_h()) && h >= 2.0 {
            out.push(Target::new("drop area", "lane", left, top + t, right - left, h));
            // Its part in the headers' column (a right-click there offers New Audio Track and New MIDI Track, #896).
            out.push(Target::new("drop area header", "track", ax, top + t, header_w(), h));
        }
        // Main's header and lane, at the bottom.
        let mh = rows.main_h();
        if main_y < ay + ah && mh > 0.0 {
            let h = mh.min(ay + ah - main_y);
            out.push(Target::new("track:Main", "track", ax + 6.0, main_y + 4.0, 10.0, (h - 8.0).clamp(1.0, 10.0)));
            out.push(Target::new("lane:Main", "lane", left, main_y, right - left, h));
        }
        // The bar lines on the ruler: a press at a bar number moves the playhead there.
        let song = self.song_now(cx);
        let bars = match song.as_ref().and_then(|s| s.tempo.as_ref()) { Some(m) => crate::ruler::Bars::of_map(m), None => crate::ruler::Bars::steady(BEATS_PER_BAR) };
        let (b0, b1) = (v.x_beats, v.x_beats + ((right - left) as f64 / v.ppb));
        // The loop band along the ruler's foot (a press there starts a loop, a drag on its brace moves it).
        out.push(Target::new("ruler:loop", "ruler", left, ay + RULER_H - crate::looping::LOOP_BAND, right - left, crate::looping::LOOP_BAND));
        for (beat, bar) in bars.bar_lines(b0, b1) {
            let x = x_of(beat);
            if x < left || x >= right { continue; }
            // The bar numbers' row, above the loop band along its foot.
            out.push(Target::new(format!("bar:{}", bar + 1), "bar", x + 2.0, ay + RULER_H * 0.5 + 1.0, 2.0, RULER_H * 0.25));
        }
        out
    }

    /// The window x of bar `bar` (from 1), `beats` quarter notes into it: `@lane:Keys|9.3` is bar 9's third beat.
    pub(crate) fn x_of_bar(&self, bar: i64, beats: f64, cx: &App) -> f32 {
        let (ax, ..) = self.area.get();
        let song = self.song_now(cx);
        let bars = match song.as_ref().and_then(|s| s.tempo.as_ref()) { Some(m) => crate::ruler::Bars::of_map(m), None => crate::ruler::Bars::steady(BEATS_PER_BAR) };
        // The bar's first beat: the bar lines from the start up to it.
        let far = (bar.max(1) as f64 + 2.0) * 16.0;
        let at = bars.bar_lines(0.0, far).into_iter().find(|(_, b)| *b == bar - 1).map(|(beat, _)| beat).unwrap_or((bar - 1) as f64 * BEATS_PER_BAR);
        ax + self.view.lanes_x() + ((at + beats - self.view.x_beats) * self.view.ppb) as f32
    }

    /// The bar (from 1) and quarter notes into it at window x: `x_of_bar`'s inverse, for naming a point.
    pub(crate) fn bar_at_x(&self, x: f32, cx: &App) -> (i64, f64) {
        let (ax, ..) = self.area.get();
        let beat = self.view.x_beats + ((x - ax - self.view.lanes_x()) / self.view.ppb as f32) as f64;
        let song = self.song_now(cx);
        let bars = match song.as_ref().and_then(|s| s.tempo.as_ref()) { Some(m) => crate::ruler::Bars::of_map(m), None => crate::ruler::Bars::steady(BEATS_PER_BAR) };
        let lines = bars.bar_lines(0.0, beat.max(0.0) + 1e-9);
        match lines.last() { Some((b0, bar)) => (bar + 1, beat - b0), None => (1, beat) }
    }
}
